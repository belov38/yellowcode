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

fn report_extension(m: MemberId) -> Option<&'static str> {
    let i = m.0.checked_sub(REPORT_EXTENSION_BASE)? as usize;
    (m != WRITE_MEMBER)
        .then(|| REPORT_EXTENSION.get(i).map(|(ru, _)| *ru))
        .flatten()
}
const MODIFIED: &str = "Модифицированность";
const CURRENT_ITEM: &str = "ТекущийЭлемент";

pub struct ServerFormObject {
    t: TypeIdx,
    attrs: RefCell<Vec<(String, Value)>>,
    items: Value,
    params: Value,
    props: RefCell<Vec<(String, Value)>>,
    described_appearance: bool,
    dates: RefCell<Vec<(String, form_model::DateParts)>>,
    only_dates: RefCell<Vec<String>>,
    string_columns: RefCell<Vec<(String, Vec<String>)>>,
    composite_columns: RefCell<Vec<(String, data::TypedColumns)>>,
    changed: RefCell<AttributeChanges>,
    main_changed: std::cell::Cell<bool>,
    report_form: std::cell::Cell<bool>,
    write_spec: RefCell<Option<WriteSpec>>,
    running: RefCell<Option<bsl_vm::ModuleInstanceRef>>,
    by_code: RefCell<Vec<String>>,
    current: RefCell<Value>,
    current_set: std::cell::Cell<bool>,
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
}

#[derive(Default)]
pub struct AttributeChanges {
    pub added: Vec<AddedAttribute>,
    pub removed: Vec<String>,
}

pub(crate) struct FormParts<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) command_bar: Option<Value>,
    pub(crate) children: Value,
    pub(crate) commands: Value,
    pub(crate) purpose: String,
    pub(crate) described_appearance: bool,
}

impl ServerFormObject {
    pub(crate) fn fo_params(&self) -> Value {
        self.prop("ПараметрыФункциональныхОпцийФормы")
            .unwrap_or(Value::Undefined)
    }

    pub(crate) fn set_fo_params(&self, v: Value) {
        self.put_prop("ПараметрыФункциональныхОпцийФормы", v);
    }

    pub(crate) fn set_report_form(&self) {
        self.report_form.set(true);
    }

    pub(crate) fn set_date_parts(&self, dates: Vec<(String, form_model::DateParts)>) {
        *self.dates.borrow_mut() = dates;
    }

    pub(crate) fn set_only_dates(&self, names: Vec<String>) {
        *self.only_dates.borrow_mut() = names;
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
            string_columns: RefCell::new(Vec::new()),
            composite_columns: RefCell::new(Vec::new()),
            changed: RefCell::new(AttributeChanges::default()),
            main_changed: std::cell::Cell::new(false),
            report_form: std::cell::Cell::new(false),
            write_spec: RefCell::new(None),
            running: RefCell::new(None),
            by_code: RefCell::new(Vec::new()),
            current: RefCell::new(Value::Undefined),
            current_set: std::cell::Cell::new(false),
            items,
            params,
            props: RefCell::new(props),
            described_appearance,
        })
    }

    pub(crate) fn filled_by_code(&self, name: &str) -> bool {
        self.by_code.borrow().iter().any(|n| same(n, name))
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

    fn change_attributes(
        &self,
        ex: &mut Execution,
        added: &Value,
        removed: &Value,
    ) -> CallResult<()> {
        for v in array_values(ex, added)? {
            let Some(a) = crate::attribute::RecordObject::form_attribute(&v) else {
                return Err(HostError::text(
                    "Неверный тип параметра (1)",
                    "Invalid parameter type (1)",
                )
                .into());
            };
            if !a.path().is_empty() {
                return Err(HostError::not_implemented(
                    "ИзменитьРеквизиты",
                    &format!("{}.{}", a.path(), a.name()),
                )
                .into());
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
            let value = default_of(ex, &types)?;
            self.attrs.borrow_mut().push((name.clone(), value));
            self.changed.borrow_mut().added.push(AddedAttribute {
                name,
                types,
                stored: a.stored(),
            });
        }
        for v in array_values(ex, removed)? {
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

    pub(crate) fn title_now(&self) -> String {
        match self.prop("Заголовок") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        }
    }

    pub(crate) fn picture_changed(&self) -> Option<String> {
        self.items
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
            .and_then(|i| i.picture_changed())
    }

    pub(crate) fn items_reordered(&self) -> bool {
        self.items
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>())
            .is_some_and(|i| i.reordered())
    }

    pub(crate) fn last_added_command(&self) -> Option<String> {
        self.prop("Команды")
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
            .and_then(|c| c.added_numbered().last().map(|(_, x)| x.name().to_string()))
    }

    pub(crate) fn added_commands_count(&self) -> usize {
        self.prop("Команды")
            .as_ref()
            .and_then(|v| v.as_object())
            .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
            .map_or(0, |c| c.added_numbered().len())
    }

    pub(crate) fn property(&self, name: &str) -> Option<Value> {
        self.prop(name)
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
                if !self.report_form.get() {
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
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(name) = report_extension(m) {
            return Err(HostError::not_implemented(FORM, name).into());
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
                if self.described_appearance {
                    return Err(HostError::not_implemented(
                        FORM,
                        "УсловноеОформление (оформление описания)",
                    )
                    .into());
                }
                let v = dcs_objects::new_conditional_appearance();
                self.put_prop(APPEARANCE, v.clone());
                Ok(v)
            }
            MODIFIED => {
                Err(HostError::not_implemented(FORM, "Модифицированность (на сервере)").into())
            }
            name => self.prop(name).ok_or_else(|| refuse(self.t, m).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if let Some(name) = report_extension(m) {
            return Err(HostError::not_implemented(FORM, name).into());
        }
        if let Some(i) = own_index(m) {
            let mut a = self.attrs.borrow_mut();
            let v = match (a.get(i), v) {
                (Some((name, _)), Value::Date(d)) => Value::Date(self.fit_date(name, d)),
                (Some((name, _)), Value::Undefined)
                    if self.only_dates.borrow().iter().any(|n| same(n, name)) =>
                {
                    Value::Date(bsl_prim::BslDate::EMPTY)
                }
                (_, v) => v,
            };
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
                if !matches!(args::value(ex, args, 0)?, Value::Undefined) {
                    return Err(
                        HostError::not_implemented(FORM, "ПолучитьРеквизиты: по пути").into(),
                    );
                }
                let list = ex.construct_by_name("Массив", &mut [])?;
                for name in self.attribute_names() {
                    let a = Value::Object(Rc::new(AttributeInfo { name }) as bsl_vm::ObjRef);
                    ex.call_method(&list, "Добавить", &mut [Arg::Val(a)], false)?;
                }
                Ok(list)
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
                let old = self.attribute(&name).ok_or_else(|| no_attribute(&name))?;
                if !data::fill_form(ex, &v, &old)? {
                    let made = data::to_form(ex, &v)?;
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

struct AttributeInfo {
    name: String,
}

impl HostObject for AttributeInfo {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx("РеквизитФормы"))
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = type_idx("РеквизитФормы");
        match member_ru(t, m) {
            Some("Имя") => Ok(Value::from(self.name.as_str())),
            _ => Err(refuse(t, m).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(type_idx("РеквизитФормы"), m).into())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(type_idx("РеквизитФормы"), m).into())
    }
}
