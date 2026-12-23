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
    pub user_settings_key: Value,
    pub user_settings_presentation: String,
    pub variant_modified: bool,
    pub user_settings_modified: bool,
    pub form_type: Value,
    pub view_mode: Value,
    pub auto_show: Value,
    pub view_application: Value,
    pub quick_items: Option<QuickItemsState>,
}

fn report_extension(m: MemberId) -> Option<&'static str> {
    let i = m.0.checked_sub(REPORT_EXTENSION_BASE)? as usize;
    (m != WRITE_MEMBER)
        .then(|| REPORT_EXTENSION.get(i).map(|(ru, _)| *ru))
        .flatten()
}
const MODIFIED: &str = "Модифицированность";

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

pub struct ServerFormObject {
    t: TypeIdx,
    attrs: RefCell<Vec<(String, Value)>>,
    items: Value,
    params: Value,
    props: RefCell<Vec<(String, Value)>>,
    described_appearance: Option<String>,
    dates: RefCell<Vec<(String, form_model::DateParts)>>,
    only_dates: RefCell<Vec<String>>,
    only_numbers: RefCell<Vec<String>>,
    untyped: RefCell<Vec<String>>,
    plain_types: RefCell<Vec<(String, form_model::TypeDesc)>>,
    string_columns: RefCell<Vec<(String, Vec<String>)>>,
    composite_columns: RefCell<Vec<(String, data::TypedColumns)>>,
    changed: RefCell<AttributeChanges>,
    main_changed: std::cell::Cell<bool>,
    created: std::cell::Cell<bool>,
    report: RefCell<Option<ReportExtension>>,
    write_spec: RefCell<Option<WriteSpec>>,
    running: RefCell<Option<bsl_vm::ModuleInstanceRef>>,
    running_ext: RefCell<Vec<bsl_vm::ModuleInstanceRef>>,
    fill_attrs: RefCell<Vec<FormFillAttr>>,
    form_events: RefCell<Vec<(String, String)>>,
    form_ext_events: RefCell<Vec<Vec<(String, String, u8)>>>,
    by_code: RefCell<Vec<String>>,
    current: RefCell<Value>,
    current_set: std::cell::Cell<bool>,
    described_attrs: RefCell<Vec<DescribedAttribute>>,
    list_user: RefCell<Vec<crate::proto::list_quick::ListUser>>,
}

#[derive(Clone)]
pub(crate) struct DescribedAttribute {
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) saved: bool,
    pub(crate) children: AttributeChildren,
    pub(crate) ty: form_model::TypeDesc,
}

#[derive(Clone)]
pub(crate) enum AttributeChildren {
    Leaf,
    Columns(Vec<(String, String, bool)>),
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
    events: Vec<(String, String)>,
    options: Vec<String>,
    record_checks: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct AddedAttribute {
    pub name: String,
    pub types: Value,
    pub stored: bool,
    pub title: String,
}

#[derive(Clone)]
pub struct AddedColumn {
    pub path: String,
    pub name: String,
    pub types: Value,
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
    pub(crate) purpose: String,
    pub(crate) described_appearance: Option<String>,
}

impl ServerFormObject {
    pub(crate) fn fo_params(&self) -> Value {
        self.prop("ПараметрыФункциональныхОпцийФормы")
            .unwrap_or(Value::Undefined)
    }

    pub(crate) fn set_fo_params(&self, v: Value) {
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

    pub(crate) fn set_plain_types(&self, types: Vec<(String, form_model::TypeDesc)>) {
        *self.plain_types.borrow_mut() = types;
    }

    fn cast_plain(&self, ex: &mut Execution, name: &str, v: Value) -> CallResult<Value> {
        let ty = self
            .plain_types
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, t)| t.clone());
        let Some(ty) = ty else {
            return Ok(v);
        };
        let Some(td) = crate::open::type_description(ex, &ty)? else {
            return Ok(v);
        };
        if !matches!(v, Value::Undefined) {
            let t = ex.call_global("ТипЗнч", &mut [Arg::Val(v.clone())])?;
            if matches!(
                ex.call_method(&td, "СодержитТип", &mut [Arg::Val(t)], true)?,
                Value::Bool(true)
            ) {
                return Ok(v);
            }
        }
        Ok(ex.call_method(&td, "ПривестиЗначение", &mut [Arg::Val(v)], true)?)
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
            purpose,
            described_appearance,
        } = parts;
        let mut props = vec![
            ("Заголовок".into(), Value::from(title)),
            ("ТолькоПросмотр".into(), Value::Bool(false)),
            ("КлючУникальности".into(), Value::Undefined),
            ("ВладелецФормы".into(), Value::Undefined),
            ("ЗакрыватьПриВыборе".into(), Value::Bool(true)),
            ("ЗакрыватьПриЗакрытииВладельца".into(), Value::Bool(false)),
            ("УникальныйИдентификатор".into(), uuid),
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
            created: std::cell::Cell::new(false),
            report: RefCell::new(None),
            write_spec: RefCell::new(None),
            running: RefCell::new(None),
            running_ext: RefCell::new(Vec::new()),
            fill_attrs: RefCell::new(Vec::new()),
            form_events: RefCell::new(Vec::new()),
            form_ext_events: RefCell::new(Vec::new()),
            by_code: RefCell::new(Vec::new()),
            current: RefCell::new(Value::Undefined),
            current_set: std::cell::Cell::new(false),
            described_attrs: RefCell::new(Vec::new()),
            list_user: RefCell::new(Vec::new()),
            items,
            params,
            props: RefCell::new(props),
            described_appearance,
        })
    }

    pub(crate) fn set_described_attributes(&self, attrs: Vec<DescribedAttribute>) {
        *self.described_attrs.borrow_mut() = attrs;
    }

    fn get_attributes(&self, ex: &mut Execution, path: &str) -> CallResult<Value> {
        let invalid = || -> bsl_vm::CallError { bad_first_param().into() };
        let unseen = |what: &str| -> bsl_vm::CallError {
            HostError::not_implemented(FORM, &format!("ПолучитьРеквизиты: {what}")).into()
        };
        let mut out: Vec<(String, String, String, bool, AttributeType)> = Vec::new();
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
                return Err(unseen(&format!("реквизит {path}, добавленный кодом")));
            };
            match (&d.children, column) {
                (AttributeChildren::Leaf, None) => {}
                (AttributeChildren::Columns(cols), None) => {
                    for (name, title, _) in cols {
                        let ty = AttributeType::Unknown;
                        out.push((name.clone(), path.to_string(), title.clone(), false, ty));
                    }
                }
                (AttributeChildren::Columns(cols), Some(c)) => {
                    match cols.iter().find(|(n, _, _)| same(n, c)) {
                        Some((_, _, true)) => {}
                        Some(_) => return Err(unseen(&format!("колонка {path}"))),
                        None => return Err(invalid()),
                    }
                }
                (AttributeChildren::Unseen(kind), _) => {
                    return Err(unseen(&format!("{kind} {head}")));
                }
                (AttributeChildren::Leaf, Some(_)) => return Err(unseen(&format!("путь {path}"))),
            }
        }
        let list = ex.construct_by_name("Массив", &mut [])?;
        for (name, path, title, saved, ty) in out {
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

    pub(crate) fn filled_by_code(&self, name: &str) -> bool {
        self.by_code.borrow().iter().any(|n| same(n, name))
    }

    pub(crate) fn set_created(&self) {
        self.created.set(true);
    }

    pub(crate) fn main_changed(&self, written: bool) {
        self.main_changed.set(!written);
    }

    pub(crate) fn set_write_spec(
        &self,
        main: &str,
        events: Vec<(String, String)>,
        options: Vec<String>,
        record_checks: Vec<(String, String)>,
    ) {
        *self.write_spec.borrow_mut() = Some(WriteSpec {
            main: main.to_string(),
            events,
            options,
            record_checks,
        });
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

    pub(crate) fn set_running(
        &self,
        inst: Option<bsl_vm::ModuleInstanceRef>,
    ) -> Option<bsl_vm::ModuleInstanceRef> {
        std::mem::replace(&mut *self.running.borrow_mut(), inst)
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

    pub(crate) fn fill_attrs(&self) -> Vec<FormFillAttr> {
        self.fill_attrs.borrow().clone()
    }

    pub(crate) fn set_form_events(
        &self,
        events: Vec<(String, String)>,
        ext_events: Vec<Vec<(String, String, u8)>>,
    ) {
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
        if !args.is_empty() {
            return Err(HostError::not_implemented(FORM, "Записать (с параметрами записи)").into());
        }
        let spec = self.write_spec.borrow().clone();
        let inst = self.running.borrow().clone();
        let (Some(WriteSpec { main, events, .. }), Some(inst)) = (spec, inst) else {
            return Err(
                HostError::not_implemented(FORM, "Записать (вне серверного метода формы)").into(),
            );
        };
        let ev = crate::WriteEvents {
            events: &events,
            command: false,
        };
        match crate::open::write_form(ex, self, Some(inst), &main, None, &ev)? {
            crate::WriteOutcome::Written(_) => {
                self.main_changed(true);
                Ok(Value::Bool(true))
            }
            crate::WriteOutcome::NotFilled | crate::WriteOutcome::Cancelled => {
                Ok(Value::Bool(false))
            }
        }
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

    fn change_attributes(
        &self,
        ex: &mut Execution,
        added: &Value,
        removed: &Value,
    ) -> CallResult<()> {
        {
            let mut c = self.changed.borrow_mut();
            if c.uo_first.is_none() {
                c.uo_first = Some(crate::data::uo_ops().wrapping_sub(c.uo_base));
            }
        }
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
        items.sort_by_key(|a| !a.path().is_empty());
        for a in items {
            if !a.path().is_empty() {
                self.add_column(ex, a)?;
                continue;
            }
            let name = a.name();
            if self.attribute(&name).is_some() {
                return Err(HostError::text(
                    &format!("Неуникальное имя реквизита формы ({name})"),
                    &format!("The name of the form attribute is not unique ({name})"),
                )
                .into());
            }
            let types = a.types();
            let mut value = default_of(ex, &types)?;
            if data::is_value_table(&value) {
                value = data::to_form(ex, &value)?;
            }
            self.attrs.borrow_mut().push((name.clone(), value));
            self.changed.borrow_mut().added.push(AddedAttribute {
                name,
                types,
                stored: a.stored(),
                title: a.title(),
            });
        }
        for v in removed {
            let name = match v {
                Value::String(s) => s.to_string_lossy(),
                _ => {
                    return Err(HostError::text(
                        "Неверный тип параметра (2)",
                        "Invalid parameter type (2)",
                    )
                    .into());
                }
            };
            let mut attrs = self.attrs.borrow_mut();
            let Some(i) = attrs.iter().position(|(n, _)| same(n, &name)) else {
                drop(attrs);
                return Err(no_attribute(&name));
            };
            let old = attrs.remove(i);
            drop(attrs);
            drop(old);
            let mut changed = self.changed.borrow_mut();
            match changed.added.iter().position(|a| same(&a.name, &name)) {
                Some(j) => {
                    changed.added.remove(j);
                }
                None => changed.removed.push(name),
            }
        }
        Ok(())
    }

    fn add_column(&self, ex: &mut Execution, a: &crate::attribute::RecordObject) -> CallResult<()> {
        let path = a.path();
        let name = a.name();
        if path.contains('.') {
            return Err(
                HostError::not_implemented("ИзменитьРеквизиты", &format!("{path}.{name}")).into(),
            );
        }
        let attr = self.attribute(&path);
        let coll = attr
            .as_ref()
            .and_then(Value::as_object)
            .and_then(|o| o.as_any().downcast_ref::<crate::data::FormColl>());
        let Some(coll) = coll else {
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
        if coll.has_column(&name) {
            return Err(HostError::text(
                &format!("Неуникальное имя реквизита. Имя: \"{name}\""),
                &format!("The attribute name is not unique. Name: \"{name}\""),
            )
            .into());
        }
        let types = a.types();
        let value = default_of(ex, &types)?;
        coll.add_column(&name, value);
        self.changed
            .borrow_mut()
            .columns
            .push(AddedColumn { path, name, types });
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

    fn put_prop(&self, name: &str, v: Value) {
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

    fn prop(&self, name: &str) -> Option<Value> {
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
                if self.report.borrow().is_none() {
                    return None;
                }
                REPORT_EXTENSION
                    .iter()
                    .position(|(ru, en)| same(name, ru) || same(name, en))
                    .map(|i| MemberId(REPORT_EXTENSION_BASE + i as u32))
            })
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
        if m == WRITE_MEMBER {
            return Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(1),
            });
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
        if let Some(i) = own_index(m) {
            return self
                .attrs
                .borrow()
                .get(i)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| refuse(self.t, m).into());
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
            MODIFIED if !self.created.get() && !self.main_changed.get() => Ok(Value::Bool(false)),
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
        if let Some(i) = own_index(m) {
            let name = self.attrs.borrow().get(i).map(|x| x.0.clone());
            let v = match (name.as_deref(), v) {
                (Some(name), Value::Date(d)) => Value::Date(self.fit_date(name, d)),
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
            return match v {
                Value::Bool(false) if !self.main_changed.get() => Ok(()),
                _ => {
                    Err(HostError::not_implemented(FORM, "Модифицированность (на сервере)").into())
                }
            };
        }
        let v = if name == PURPOSE_KEY || name == WINDOW_KEY {
            match v {
                Value::String(_) => v,
                Value::Undefined | Value::Null => Value::from(""),
                Value::Bool(_) | Value::Number(_) | Value::Date(_) => {
                    ex.call_global("Строка", &mut [Arg::Val(v)])?
                }
                _ => {
                    return Err(HostError::not_implemented(
                        FORM,
                        &format!("{name}: значение не строкой, числом, датой или булевым"),
                    )
                    .into());
                }
            }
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
                    Some(v) => Ok(v),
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
                self.put_prop("ПараметрыФункциональныхОпцийФормы", v);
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
            _ => Err(refuse(self.t, m).into()),
        }
    }
    fn index_get(&self, _ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let name = match key {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        self.attribute(&name).ok_or_else(|| no_attribute(&name))
    }
    fn index_set(&self, _ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let name = match key {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        if self.put_attr(&name, v) {
            Ok(())
        } else {
            Err(no_attribute(&name))
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(match self.prop("Заголовок") {
            Some(Value::String(s)) => Some(s),
            _ => None,
        })
    }
}

fn bad_first_param() -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec!["1".to_string()],
        suffix: String::new(),
    });
    e
}

enum AttributeType {
    Described(form_model::TypeDesc),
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
                AttributeType::Described(ty) if ty.types.is_empty() => {
                    Ok(ex.construct_by_name("ОписаниеТипов", &mut [])?)
                }
                AttributeType::Described(ty) => match crate::open::type_description(ex, ty)? {
                    Some(v) => Ok(v),
                    None => Err(HostError::not_implemented(
                        "РеквизитФормы",
                        &format!("ТипЗначения: тип {}", ty.types.join(", ")),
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
