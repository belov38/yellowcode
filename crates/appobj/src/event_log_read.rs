use crate::Application;
use crate::errors::{self, keys};
use crate::event_names::event_presentation;
use crate::meta::{arg_value, key_of, type_mismatch};
use crate::model::{MdPath, ObjKind};
use crate::values::refs::{RefValue, as_ref, ref_value};
use bsl_vm::{Arg, CallResult, Category, CategorySet, Execution, HostError, Value};
use evlog::{Event, Level, Meta, TxStatus};
use ibschema::values::RefId;
use platform_catalog::messages::Lang;
use platform_catalog::{TypeIdx, catalog};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const UNLOAD: &str = "ВыгрузитьЖурналРегистрации";
const FILTER_VALUES: &str = "ПолучитьЗначенияОтбораЖурналаРегистрации";
const LEVEL: &str = "УровеньЖурналаРегистрации";
const STATUS: &str = "СтатусТранзакцииЗаписиЖурналаРегистрации";

const COLUMNS: [&str; 21] = [
    "Уровень",
    "Дата",
    "ИмяПриложения",
    "ПредставлениеПриложения",
    "Событие",
    "ПредставлениеСобытия",
    "Пользователь",
    "ИмяПользователя",
    "Компьютер",
    "Метаданные",
    "ПредставлениеМетаданных",
    "Комментарий",
    "Данные",
    "ПредставлениеДанных",
    "СтатусТранзакции",
    "Транзакция",
    "Соединение",
    "Сеанс",
    "РабочийСервер",
    "ОсновнойIPПорт",
    "ВспомогательныйIPПорт",
];

const FILTER_COLUMNS: [&str; 9] = [
    "Пользователь",
    "Компьютер",
    "ИмяПриложения",
    "Событие",
    "Метаданные",
    "РабочийСервер",
    "ОсновнойIPПорт",
    "ВспомогательныйIPПорт",
    "РазделениеДанныхСеанса",
];

fn refusal(function: &str, what: &str) -> HostError {
    HostError::not_implemented("Глобальный контекст", &format!("{function}: {what}"))
}

const APP_PRESENTATIONS: [(&str, &str); 18] = [
    ("1CV8", "Толстый клиент"),
    ("1CV8C", "Тонкий клиент"),
    ("AgentStandardCall", "Стандартный вызов"),
    ("BackgroundJob", "Фоновое задание"),
    ("COMConnection", "COM-соединение"),
    ("COMConsole", "COM-администратор"),
    ("Debugger", "Отладчик"),
    ("Designer", "Конфигуратор"),
    ("JobScheduler", "Планировщик заданий"),
    ("OpenIDProvider", "Провайдер OpenID"),
    ("RAS", "Сервер администрирования"),
    ("SrvrConsole", "Консоль кластера"),
    ("SystemBackgroundJob", "Системное фоновое задание"),
    ("WebClient", "Веб-клиент"),
    ("WebSocket", "WebSocket"),
    ("WSConnection", "WS-соединение"),
    ("HTTPServiceConnection", "Cоединение c HTTP-сервисом"),
    ("MobileClient", "Мобильный клиент"),
];

pub(crate) fn app_presentation(name: &str) -> Option<&'static str> {
    APP_PRESENTATIONS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, p)| *p)
}

fn app_shown(name: &str) -> &str {
    app_presentation(name).unwrap_or(name)
}

type Words = (&'static str, &'static str, &'static str);

const KINDS: [Words; 43] = [
    ("Catalog", "Справочник", "Справочник"),
    ("Document", "Документ", "Документ"),
    ("InformationRegister", "РегистрСведений", "Регистр сведений"),
    (
        "AccumulationRegister",
        "РегистрНакопления",
        "Регистр накопления",
    ),
    ("Constant", "Константа", "Константа"),
    ("SessionParameter", "ПараметрСеанса", "Параметр сеанса"),
    (
        "ScheduledJob",
        "РегламентноеЗадание",
        "Регламентное задание",
    ),
    ("ExchangePlan", "ПланОбмена", "План обмена"),
    ("Enum", "Перечисление", "Перечисление"),
    ("Report", "Отчет", "Отчет"),
    ("DataProcessor", "Обработка", "Обработка"),
    ("DocumentJournal", "ЖурналДокументов", "Журнал документов"),
    ("Sequence", "Последовательность", "Последовательность"),
    ("Task", "Задача", "Задача"),
    ("BusinessProcess", "БизнесПроцесс", "Бизнес-процесс"),
    ("ChartOfAccounts", "ПланСчетов", "План счетов"),
    (
        "AccountingRegister",
        "РегистрБухгалтерии",
        "Регистр бухгалтерии",
    ),
    (
        "ChartOfCalculationTypes",
        "ПланВидовРасчета",
        "План видов расчета",
    ),
    ("CalculationRegister", "РегистрРасчета", "Регистр расчета"),
    (
        "ChartOfCharacteristicTypes",
        "ПланВидовХарактеристик",
        "План видов характеристик",
    ),
    ("CommonModule", "ОбщийМодуль", "Общий модуль"),
    ("DocumentNumerator", "НумераторДокументов", "Нумератор"),
    ("CommonAttribute", "ОбщийРеквизит", "Общий реквизит"),
    (
        "FunctionalOption",
        "ФункциональнаяОпция",
        "Функциональная опция",
    ),
    (
        "FunctionalOptionsParameter",
        "ПараметрФункциональныхОпций",
        "Параметр функциональных опций",
    ),
    ("Subsystem", "Подсистема", "Подсистема"),
    ("Language", "Язык", "Язык"),
    ("Role", "Роль", "Роль"),
    ("FilterCriterion", "КритерийОтбора", "Критерий отбора"),
    (
        "EventSubscription",
        "ПодпискаНаСобытие",
        "Подписка на событие",
    ),
    ("DefinedType", "ОпределяемыйТип", "Определяемый тип"),
    ("SettingsStorage", "ХранилищеНастроек", "Хранилище настроек"),
    ("CommonForm", "ОбщаяФорма", "Общая форма"),
    ("CommonCommand", "ОбщаяКоманда", "Общая команда"),
    ("CommandGroup", "ГруппаКоманд", "Группа команд"),
    ("CommonTemplate", "ОбщийМакет", "Общий макет"),
    ("CommonPicture", "ОбщаяКартинка", "Общая картинка"),
    ("XDTOPackage", "ПакетXDTO", "XDTO пакет"),
    ("WebService", "WebСервис", "Web-сервис"),
    ("HTTPService", "HTTPСервис", "HTTP-сервис"),
    ("WSReference", "WSСсылка", "WS-ссылка"),
    ("StyleItem", "ЭлементСтиля", "Элемент стиля"),
    ("Style", "Стиль", "Стиль"),
];

const PARTS: [Words; 11] = [
    ("Attribute", "Реквизит", "Реквизит"),
    ("TabularSection", "ТабличнаяЧасть", "Табличная часть"),
    ("Form", "Форма", "Форма"),
    ("Command", "Команда", "Команда"),
    ("Dimension", "Измерение", "Измерение"),
    ("Resource", "Ресурс", "Ресурс"),
    ("EnumValue", "ЗначениеПеречисления", "Значение перечисления"),
    ("Column", "Графа", "Графа"),
    ("AccountingFlag", "ПризнакУчета", "Признак учета"),
    (
        "ExtDimensionAccountingFlag",
        "ПризнакУчетаСубконто",
        "Признак учета субконто",
    ),
    (
        "AddressingAttribute",
        "РеквизитАдресации",
        "Реквизит адресации",
    ),
];

const CONFIGURATION: Words = ("Configuration", "Конфигурация", "Конфигурация");

fn words_of(en: &str) -> Option<&'static Words> {
    KINDS.iter().find(|w| w.0 == en)
}

pub(crate) struct Reader<'a> {
    app: &'a Application,
    parts: std::cell::OnceCell<HashMap<crate::model::Uuid16, Shown>>,
    ids: std::cell::OnceCell<HashSet<crate::model::Uuid16>>,
    users: std::cell::OnceCell<Option<HashSet<crate::model::Uuid16>>>,
    tables: std::cell::OnceCell<HashSet<u32>>,
    told: std::cell::RefCell<HashSet<String>>,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(app: &'a Application) -> Reader<'a> {
        Reader {
            app,
            parts: Default::default(),
            ids: Default::default(),
            users: Default::default(),
            tables: Default::default(),
            told: Default::default(),
        }
    }

    fn model_is_whole(&self) -> bool {
        let index = &self.app.model().config.index;
        self.app.extension_model().refusal().is_none()
            && self.app.options().unstored_objects.is_empty()
            && index.too_deep.is_empty()
            && index.skipped.is_empty()
    }

    fn table_is_removed(&self, number: u32) -> bool {
        self.model_is_whole()
            && !self
                .tables
                .get_or_init(|| {
                    let storage = self.app.store().storage();
                    storage
                        .tables()
                        .iter()
                        .filter_map(|t| ibschema::fields::ref_number(&t.logical))
                        .collect()
                })
                .contains(&number)
    }

    fn who(&self, e: &Event) -> Who {
        let users = self.users.get_or_init(|| {
            let config = &self.app.model().config;
            let separated = config.of_kind(md_model::MdKind::CommonAttribute).any(|o| {
                matches!(o.prop("DataSeparation"), Some(md_model::Value::Text(t)) if t == "Separate")
            });
            separated.then(|| {
                let kept = self.app.users().into_iter().flat_map(|u| u.cards());
                kept.map(|c| c.user.uuid).collect()
            })
        });
        who(users.as_ref(), e)
    }

    fn is_there(&self, uuid: crate::model::Uuid16) -> bool {
        self.ids
            .get_or_init(|| ids(&self.app.model().config))
            .contains(&uuid)
    }

    pub(crate) fn object_names(&self, uuid: crate::model::Uuid16) -> Option<(String, String)> {
        let o = self
            .app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.id == uuid)?;
        let (en, ru, _) = words_of(o.kind.as_str())?;
        Some((format!("{ru}.{}", o.name), format!("{en}.{}", o.name)))
    }

    fn tell(&self, what: &str) {
        if self.told.borrow_mut().insert(what.to_string()) {
            eprintln!("yellowcode: the event log: {what}");
        }
    }

    fn part(&self, uuid: crate::model::Uuid16) -> Option<Shown> {
        self.parts
            .get_or_init(|| parts(self.app))
            .get(&uuid)
            .cloned()
    }
}

fn synonym_of(props: &[md_model::Prop], name: &str, code: &str) -> String {
    match props.iter().find(|p| p.name == "Synonym").map(|p| &p.value) {
        Some(md_model::Value::LStr(s)) => crate::types::synonym(s, name, code),
        _ => name.to_string(),
    }
}

fn ids(config: &md_model::Configuration) -> HashSet<crate::model::Uuid16> {
    let index = &config.index;
    let mut out: HashSet<_> = index
        .names
        .keys()
        .chain(index.objs.keys())
        .copied()
        .collect();
    out.extend(index.missing.iter().copied());
    let mut children: Vec<&md_model::Child> = Vec::new();
    let mut external: Vec<&md_model::ExternalObject> = Vec::new();
    let mut objects: Vec<&md_model::MdObject> = config.objects.iter().collect();
    while let Some(o) = objects.pop() {
        out.insert(o.id);
        out.extend(o.forms.iter().chain(&o.templates).map(|s| s.id));
        for r in &o.recalculations {
            out.insert(r.id);
            out.extend(r.dimensions.iter().map(|d| d.id));
        }
        children.extend(&o.children);
        external.extend(&o.external);
        objects.extend(&o.subsystems);
    }
    while let Some(o) = external.pop() {
        out.insert(o.id);
        out.extend(o.forms.iter().chain(&o.templates).map(|s| s.id));
        children.extend(&o.children);
        external.extend(&o.nested);
    }
    while let Some(c) = children.pop() {
        out.insert(c.id);
        children.extend(&c.children);
    }
    out
}

fn parts(app: &Application) -> HashMap<crate::model::Uuid16, Shown> {
    let model = app.model();
    let code = &model.lang_code;
    let mut out = HashMap::new();
    for o in &model.config.objects {
        let Some(owner) = words_of(o.kind.as_str()) else {
            continue;
        };
        let mut add = |uuid, tag: &str, name: &str, synonym: String| {
            if let Some(part) = PARTS.iter().find(|w| w.0 == tag) {
                let name_ru = format!("{}.{}.{}.{name}", owner.1, o.name, part.1);
                let name_en = format!("{}.{}.{}.{name}", owner.0, o.name, part.0);
                let presentation = format!("{}. {synonym}", part.2);
                out.insert(uuid, Shown::live(name_ru, name_en, presentation));
            }
        };
        for c in &o.children {
            let synonym = crate::types::synonym(&c.synonym, &c.name, code);
            add(c.id, &format!("{:?}", c.tag), &c.name, synonym);
        }
        for f in &o.forms {
            add(f.id, "Form", &f.name, synonym_of(&f.props, &f.name, code));
        }
    }
    out
}

fn data_ref(
    app: &Application,
    n: &brace::Node,
) -> Option<(crate::model::ObjId, ibschema::values::RefId)> {
    if n.at(0).and_then(brace::Node::text) != Some("R") {
        return None;
    }
    let (table, hex) = n.at(1).and_then(brace::Node::text)?.split_once(':')?;
    let obj = app.model().obj_of_ref_number(table.parse::<u32>().ok()?)?;
    let mut id = [0u8; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some((obj, ibschema::values::RefId(id)))
}

fn data_element(reader: &Reader<'_>, n: &brace::Node) -> Result<String, HostError> {
    let app = reader.app;
    if let Some((obj, id)) = data_ref(app, n) {
        if id.0 == [0; 16] {
            return Ok("\t\t<v8e:Data xsi:nil=\"true\"/>\r\n".to_string());
        }
        let def = app.model().obj(obj);
        let ty = match def.kind {
            ObjKind::Catalog => "CatalogRef",
            ObjKind::Document => "DocumentRef",
            ObjKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
            ObjKind::ExchangePlan => "ExchangePlanRef",
            _ => {
                return Err(refusal(UNLOAD, "файл: данные события — ссылка этого вида"));
            }
        };
        return Ok(format!(
            "\t\t<v8e:Data xmlns=\"\" xsi:type=\"{ty}.{}\">{}</v8e:Data>\r\n",
            def.name,
            id.to_uuid()
        ));
    }
    match data_value(reader, n)? {
        Value::Undefined => Ok("\t\t<v8e:Data xsi:nil=\"true\"/>\r\n".to_string()),
        Value::String(s) if s.is_empty() => {
            Ok("\t\t<v8e:Data xsi:type=\"xs:string\"/>\r\n".to_string())
        }
        Value::String(s) => {
            let text = s
                .to_string_lossy()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            Ok(format!(
                "\t\t<v8e:Data xsi:type=\"xs:string\">{text}</v8e:Data>\r\n"
            ))
        }
        Value::Bool(b) => Ok(format!(
            "\t\t<v8e:Data xsi:type=\"xs:boolean\">{b}</v8e:Data>\r\n"
        )),
        Value::Date(d) => {
            let p = d.parts();
            Ok(format!(
                "\t\t<v8e:Data xsi:type=\"xs:dateTime\">{:04}-{:02}-{:02}T{:02}:{:02}:{:02}</v8e:Data>\r\n",
                p.year, p.month, p.day, p.hour, p.minute, p.second
            ))
        }
        Value::Number(n) => Ok(format!(
            "\t\t<v8e:Data xsi:type=\"xs:decimal\">{n}</v8e:Data>\r\n"
        )),
        _ => Err(refusal(UNLOAD, "файл: данные события")),
    }
}

fn russian_name(name: &str) -> String {
    match name.strip_prefix("ScheduledJob.") {
        Some(rest) => format!("РегламентноеЗадание.{rest}"),
        None => name.to_string(),
    }
}

#[derive(Clone)]
pub(crate) struct Shown {
    pub(crate) name: String,
    name_en: String,
    pub(crate) presentation: String,
    filter: (String, String),
}

impl Shown {
    fn live(name: String, name_en: String, presentation: String) -> Shown {
        Shown {
            filter: (name.clone(), presentation.clone()),
            name,
            name_en,
            presentation,
        }
    }
}

fn metadata_shown(reader: &Reader<'_>, r: &evlog::MetaRef) -> Shown {
    let model = reader.app.model();
    let config = &model.config;
    let code = &model.lang_code;
    let name = russian_name(&r.name);
    let as_kept = || {
        reader.tell(&format!("the metadata {name} is shown by its name in the log: its kind was not compared with 1C, or the model does not have it"));
        Shown::live(name.clone(), r.name.clone(), name.clone())
    };
    if let Some(o) = config.objects.iter().find(|o| o.id == r.uuid) {
        let Some((en, ru, kind)) = words_of(o.kind.as_str()) else {
            return as_kept();
        };
        let synonym = crate::types::synonym(&o.synonym, &o.name, code);
        return Shown::live(
            format!("{ru}.{}", o.name),
            format!("{en}.{}", o.name),
            format!("{kind}. {synonym}"),
        );
    }
    if config.id == r.uuid || config.header_id == r.uuid {
        let (en, ru, kind) = CONFIGURATION;
        let own = match config.props.iter().find(|p| p.name == "Name") {
            Some(md_model::Prop {
                value: md_model::Value::Text(t),
                ..
            }) => t.as_str(),
            _ => "",
        };
        let synonym = synonym_of(&config.props, own, code);
        let mut shown = Shown::live(
            format!("{ru}.{own}"),
            format!("{en}.{own}"),
            format!("{kind}. {synonym}"),
        );
        shown.filter.0 = String::new();
        return shown;
    }
    if let Some(part) = reader.part(r.uuid) {
        return part;
    }
    let removed = name
        .split_once('.')
        .filter(|(_, own)| {
            !own.contains('.') && !reader.is_there(r.uuid) && reader.model_is_whole()
        })
        .and_then(|(word, own)| {
            let words = KINDS
                .iter()
                .chain(&PARTS)
                .chain([&CONFIGURATION])
                .find(|w| w.1 == word)?;
            let kind = match words.0 {
                "Attribute" => "Реквизит табличной части",
                _ => words.2,
            };
            Some(format!("{kind}.{own} <Удалено>"))
        });
    let Some(presentation) = removed else {
        return as_kept();
    };
    Shown {
        name: String::new(),
        name_en: String::new(),
        presentation,
        filter: (name.clone(), format!("{name} <Удалено>")),
    }
}

fn path_uuid(app: &Application, path: MdPath) -> Option<crate::model::Uuid16> {
    let model = app.model();
    match path {
        MdPath::Object(o) => Some(model.obj(o).md),
        MdPath::CommonModule(i) => model.common_modules.get(i).map(|m| m.md),
        MdPath::SessionParam(i) => model.session_params.get(i).map(|p| p.md),
        MdPath::Subscription(i) => model.subscriptions.get(i).map(|s| s.md),
        MdPath::Subsystem(k) => model.subsystem(k).map(|o| o.id),
        MdPath::Other(i) => model.config.objects.get(i).map(|o| o.id),
        MdPath::Configuration | MdPath::ConfigurationObject => Some(model.config.id),
        _ => None,
    }
}

pub(crate) fn data_node(app: &Application, v: &Value) -> Result<brace::Node, HostError> {
    Ok(match v {
        Value::Undefined => evlog::data::undefined(),
        Value::Bool(b) => evlog::data::boolean(*b),
        Value::Number(n) => evlog::data::number(&n.to_string()),
        Value::String(s) => evlog::data::string(&s.to_string_lossy()),
        Value::Date(d) => evlog::data::date(*d),
        other => {
            let r = as_ref(other).ok_or_else(|| {
                refusal("ЗаписьЖурналаРегистрации", "данные не ссылка и не примитив")
            })?;
            let table = app
                .model()
                .storage_of(r.obj)
                .and_then(|s| s.ref_number)
                .ok_or_else(|| refusal("ЗаписьЖурналаРегистрации", "ссылка без таблицы"))?;
            let hex: String = r.id.0.iter().map(|b| format!("{b:02x}")).collect();
            evlog::data::reference(table, &hex)
        }
    })
}

pub(crate) fn date_kept(t: &str) -> Option<bsl_prim::BslDate> {
    let part = |a: usize, b: usize| t.get(a..b)?.parse::<u32>().ok();
    bsl_prim::BslDate::from_parts(
        part(0, 4)?,
        part(4, 6)?,
        part(6, 8)?,
        part(8, 10)?,
        part(10, 12)?,
        part(12, 14)?,
    )
}

fn data_kept(reader: &Reader<'_>, e: &Event) -> Option<brace::Node> {
    let tag = e.data.at(0).and_then(brace::Node::text);
    if matches!(tag, Some("U" | "B" | "S" | "N" | "D" | "R")) {
        return None;
    }
    if e.event == "_$InfoBase$_.SetPredefinedDataUpdate" {
        return Some(evlog::data::undefined());
    }
    reader.tell(&format!(
        "the data of the events {} are given as the log keeps them: their structure was not compared with 1C",
        e.event
    ));
    Some(evlog::data::string(&brace::to_text(&e.data)))
}

fn data_value(reader: &Reader<'_>, n: &brace::Node) -> Result<Value, HostError> {
    let app = reader.app;
    let bad = || refusal(UNLOAD, "данные события");
    let tag = n.at(0).and_then(brace::Node::text).ok_or_else(bad)?;
    let body = n.at(1);
    Ok(match tag {
        "U" => Value::Undefined,
        "B" => Value::Bool(body.and_then(brace::Node::as_i64).ok_or_else(bad)? != 0),
        "S" => Value::from(body.and_then(brace::Node::text).ok_or_else(bad)?),
        "N" => Value::Number(
            body.and_then(brace::Node::text)
                .and_then(bsl_prim::Number::parse)
                .ok_or_else(bad)?,
        ),
        "D" => Value::Date(
            body.and_then(brace::Node::text)
                .and_then(date_kept)
                .ok_or_else(bad)?,
        ),
        "R" => {
            let t = body.and_then(brace::Node::text).ok_or_else(bad)?;
            let (table, hex) = t.split_once(':').ok_or_else(bad)?;
            let number = table.parse::<u32>().ok().ok_or_else(bad)?;
            let Some(obj) = app.model().obj_of_ref_number(number) else {
                let text = if reader.table_is_removed(number) {
                    format!("<Объект не найден> ({table}:{hex})")
                } else {
                    format!("{table}:{hex}")
                };
                return Ok(Value::from(text.as_str()));
            };
            let mut id = [0u8; 16];
            for (i, b) in id.iter_mut().enumerate() {
                *b = hex
                    .get(i * 2..i * 2 + 2)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .ok_or_else(bad)?;
            }
            ref_value(app, RefValue { obj, id: RefId(id) })?
        }
        _ => return Err(bad()),
    })
}

fn enum_type(name: &str) -> Result<TypeIdx, HostError> {
    catalog()
        .find_type(name)
        .ok_or_else(|| refusal(UNLOAD, name))
}

fn enum_of(type_name: &str, value: &str) -> Result<Value, HostError> {
    let t = enum_type(type_name)?;
    bsl_stdlib::enums::enum_value(t, value).ok_or_else(|| refusal(UNLOAD, value))
}

fn level_name(l: Level) -> &'static str {
    match l {
        Level::Information => "Information",
        Level::Error => "Error",
        Level::Warning => "Warning",
        Level::Note => "Note",
    }
}

fn status_name(s: TxStatus) -> &'static str {
    match s {
        TxStatus::None => "NotApplicable",
        TxStatus::Unfinished => "Unfinished",
        TxStatus::Committed => "Committed",
        TxStatus::RolledBack => "RolledBack",
    }
}

fn enum_value_name(v: &Value, name: &str) -> Option<&'static str> {
    let e = bsl_stdlib::enums::as_enum_value(v)?;
    (Some(e.type_idx()) == catalog().find_type(name)).then(|| e.name_en())
}

fn events(app: &Application, function: &str) -> Result<Vec<Event>, HostError> {
    app.event_sink()
        .events()
        .ok_or_else(|| refusal(function, "журнал приложения не хранится"))
}

fn transaction_text(all: &[Event], e: &Event) -> String {
    let Some(token) = e.txn.filter(|_| e.status != TxStatus::None) else {
        return String::new();
    };
    let begin = all
        .iter()
        .find(|x| x.txn == Some(token) && x.event == "_$Transaction$_.Begin")
        .map_or(e.time, |b| b.time);
    let p = begin.parts();
    format!(
        "{:02}.{:02}.{:04} {}:{:02}:{:02} ({})",
        p.day, p.month, p.year, p.hour, p.minute, p.second, token.0
    )
}

struct Who {
    uuid: crate::model::Uuid16,
    name: String,
    computer: String,
    hidden: bool,
}

impl Who {
    fn hides_data_of(&self, e: &Event) -> bool {
        self.hidden && (e.event == "_$Session$_.Authentication" || e.event.starts_with("_$User$_."))
    }
}

fn who(users: Option<&HashSet<crate::model::Uuid16>>, e: &Event) -> Who {
    let nil = crate::model::Uuid16::from_bytes([0; 16]);
    if e.user.is_none() && e.event == "_$Session$_.AuthenticationError" {
        return Who {
            uuid: nil,
            name: String::new(),
            computer: e.computer.clone(),
            hidden: false,
        };
    }
    let user = e.user.clone().unwrap_or_else(evlog::UserRef::nobody);
    if users.is_some_and(|u| !u.contains(&user.uuid)) {
        return Who {
            uuid: nil,
            name: String::new(),
            computer: String::new(),
            hidden: true,
        };
    }
    Who {
        uuid: user.uuid,
        name: user.name,
        computer: e.computer.clone(),
        hidden: false,
    }
}

fn metadata_of(e: &Event) -> &[evlog::MetaRef] {
    match &e.metadata {
        Meta::None => &[],
        Meta::One(m) => std::slice::from_ref(m),
        Meta::Many(all) => all,
    }
}

fn row(reader: &Reader<'_>, all: &[Event], e: &Event) -> Result<Vec<Value>, HostError> {
    let event_pres = event_presentation(&e.event);
    let app_pres = app_shown(&e.app);
    let user = reader.who(e);
    let of_event = metadata_of(e);
    let shown = of_event.iter().map(|m| metadata_shown(reader, m));
    let shown = shown.map(|m| {
        (
            Value::from(m.name.as_str()),
            Value::from(m.presentation.as_str()),
        )
    });
    let (md, md_pres) = if e.event.starts_with("_$Access$_.") || matches!(e.metadata, Meta::Many(_))
    {
        let (names, presentations) = shown.unzip();
        (
            bsl_stdlib::new_array(names),
            bsl_stdlib::new_array(presentations),
        )
    } else {
        shown
            .into_iter()
            .next()
            .unwrap_or_else(|| (Value::from(""), Value::from("")))
    };
    let data = match crate::event_log_structure::read(reader, &e.event, &e.data) {
        _ if user.hides_data_of(e) => Value::Undefined,
        Some(s) => s.value,
        None => data_value(reader, data_kept(reader, e).as_ref().unwrap_or(&e.data))?,
    };
    Ok(vec![
        enum_of(LEVEL, level_name(e.level))?,
        Value::Date(e.time),
        Value::from(e.app.as_str()),
        Value::from(app_pres),
        Value::from(e.event.as_str()),
        Value::from(event_pres.as_str()),
        bsl_stdlib::values::new_uuid(*user.uuid.as_bytes()),
        Value::from(user.name.as_str()),
        Value::from(user.computer.as_str()),
        md,
        md_pres,
        Value::from(e.comment.as_str()),
        data,
        Value::from(e.data_presentation.as_str()),
        enum_of(STATUS, status_name(e.status))?,
        Value::from(transaction_text(all, e).as_str()),
        Value::Number(bsl_prim::Number::from(e.connection)),
        Value::Number(bsl_prim::Number::from(e.session)),
        Value::from(e.server.as_str()),
        Value::Number(bsl_prim::Number::from(e.main_port)),
        Value::Number(bsl_prim::Number::from(e.aux_port)),
    ])
}

fn items_of(v: &Value) -> Vec<Value> {
    if let Some(items) = bsl_stdlib::array_items(v) {
        return items;
    }
    if let Some(items) = bsl_stdlib::value_list_items(v) {
        return items.into_iter().map(|(v, _, _)| v).collect();
    }
    vec![v.clone()]
}

enum Cond {
    Session(Vec<u32>),
    Event(Vec<String>),
    Level(Vec<Level>),
    Status(Vec<TxStatus>),
    App(Vec<String>),
    User(Vec<String>),
    Metadata(Vec<String>, Vec<crate::model::Uuid16>),
    Data(brace::Node),
    Comment(String),
    From(bsl_prim::BslDate),
    To(bsl_prim::BslDate),
}

fn strings(key: &str, v: &Value) -> Result<Vec<String>, HostError> {
    items_of(v)
        .into_iter()
        .map(|x| match x {
            Value::String(s) => Ok(s.to_string_lossy()),
            _ => Err(refusal(UNLOAD, &format!("отбор {key}: значение не строка"))),
        })
        .collect()
}

fn condition(app: &Application, key: &str, v: &Value) -> Result<Option<Cond>, HostError> {
    let folded = bsl_prim::fold_name(key);
    Ok(Some(match folded.as_str() {
        "сеанс" => Cond::Session(
            items_of(v)
                .into_iter()
                .map(|x| match x {
                    Value::Number(n) => u32::try_from(n.trunc_to_i64_saturating())
                        .map_err(|_| refusal(UNLOAD, "отбор Сеанс")),
                    _ => Err(refusal(UNLOAD, "отбор Сеанс: значение не число")),
                })
                .collect::<Result<_, _>>()?,
        ),
        "событие" => Cond::Event(strings(key, v)?),
        "уровень" => Cond::Level(
            items_of(v)
                .iter()
                .map(|x| match enum_value_name(x, LEVEL) {
                    Some("Information") => Ok(Level::Information),
                    Some("Error") => Ok(Level::Error),
                    Some("Warning") => Ok(Level::Warning),
                    Some("Note") => Ok(Level::Note),
                    _ => Err(refusal(UNLOAD, "отбор Уровень: значение не уровень")),
                })
                .collect::<Result<_, _>>()?,
        ),
        "статустранзакции" => Cond::Status(
            items_of(v)
                .iter()
                .map(|x| match enum_value_name(x, STATUS) {
                    Some("Committed") => Ok(TxStatus::Committed),
                    Some("RolledBack") => Ok(TxStatus::RolledBack),
                    Some("Unfinished") => Ok(TxStatus::Unfinished),
                    Some("NotApplicable") => Ok(TxStatus::None),
                    _ => Err(refusal(
                        UNLOAD,
                        "отбор СтатусТранзакции: значение не статус",
                    )),
                })
                .collect::<Result<_, _>>()?,
        ),
        "имяприложения" => Cond::App(strings(key, v)?),
        "пользователь" => Cond::User(strings(key, v)?),
        "метаданные" => {
            let (mut names, mut objects) = (Vec::new(), Vec::new());
            for x in items_of(v) {
                match &x {
                    Value::String(s) => names.push(s.to_string_lossy()),
                    Value::Undefined => return Err(type_mismatch(2)),
                    _ => match key_of(&x) {
                        Some(crate::meta::MdKey::Path(path)) => {
                            objects.push(path_uuid(app, path).ok_or_else(|| {
                                refusal(UNLOAD, "отбор Метаданные: значение не объект конфигурации")
                            })?);
                        }
                        _ => {
                            return Err(refusal(
                                UNLOAD,
                                "отбор Метаданные: значение не объект конфигурации",
                            ));
                        }
                    },
                }
            }
            Cond::Metadata(names, objects)
        }
        "данные" => Cond::Data(data_node(app, v)?),
        "комментарий" => match v {
            Value::String(s) => Cond::Comment(s.to_string_lossy().to_lowercase()),
            _ => return Err(refusal(UNLOAD, "отбор Комментарий: значение не строка")),
        },
        "датаначала" | "датаокончания" => {
            let Value::Date(d) = v else {
                return Err(refusal(UNLOAD, &format!("отбор {key}: значение не дата")));
            };
            if folded == "датаначала" {
                Cond::From(*d)
            } else {
                Cond::To(*d)
            }
        }
        "компьютер"
        | "рабочийсервер"
        | "основнойipпорт"
        | "вспомогательныйipпорт"
        | "транзакция"
        | "представлениеданных"
        | "разделениеданныхсеанса"
        | "соединение" => {
            return Err(refusal(UNLOAD, &format!("отбор {key}")));
        }
        _ => return Ok(None),
    }))
}

fn matches(c: &Cond, e: &Event) -> bool {
    match c {
        Cond::Session(s) => s.contains(&e.session),
        Cond::Event(s) => s.contains(&e.event),
        Cond::Level(s) => s.contains(&e.level),
        Cond::Status(s) => s.contains(&e.status),
        Cond::App(s) => s.contains(&e.app),
        Cond::User(s) => {
            let name = e.user.as_ref().map_or("", |u| u.name.as_str());
            s.iter().any(|x| x == name)
        }
        Cond::Metadata(s, objects) => metadata_of(e).iter().any(|r| {
            let (kept, shown) = (
                bsl_prim::fold_name(&r.name),
                bsl_prim::fold_name(&russian_name(&r.name)),
            );
            objects.contains(&r.uuid)
                || s.iter()
                    .map(|x| bsl_prim::fold_name(x))
                    .any(|x| x == kept || x == shown)
        }),
        Cond::Data(n) => *n == e.data,
        Cond::Comment(s) => e.comment.to_lowercase().contains(s.as_str()),
        Cond::From(d) => e.time >= *d,
        Cond::To(d) => e.time <= *d,
    }
}

fn add_column(ex: &mut Execution, cols: &Value, name: &str) -> CallResult<()> {
    let mut a = [Arg::Val(Value::from(name))];
    ex.call_method(cols, "Добавить", &mut a, false)?;
    Ok(())
}

fn unload(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    if app.model().config.settings.script_variant != md_model::ScriptVariant::Russian {
        return Err(refusal(UNLOAD, "английский вариант языка").into());
    }
    let table = arg_value(ex, args, 0)?;
    let file = match &table {
        Value::String(s) => Some(s.to_string_lossy()),
        _ => None,
    };
    let is_table = table.as_object().is_some_and(|o| {
        o.as_any()
            .downcast_ref::<bsl_stdlib::collections::ValueTable>()
            .is_some()
    });
    if !is_table && file.is_none() {
        return Err(type_mismatch(1).into());
    }
    let mut conds = Vec::new();
    match arg_value(ex, args, 1)? {
        Value::Undefined => {}
        f => {
            let fields = bsl_stdlib::structure_fields(&f)
                .ok_or_else(|| refusal(UNLOAD, "отбор не структура"))?;
            for (k, v) in fields {
                if let Some(c) = condition(app, &k, &v)? {
                    conds.push(c);
                }
            }
        }
    }
    if file.is_some() && !matches!(arg_value(ex, args, 2)?, Value::Undefined) {
        return Err(refusal(UNLOAD, "колонки при выгрузке в файл").into());
    }
    let wanted: Vec<usize> = match arg_value(ex, args, 2)? {
        Value::Undefined => (0..COLUMNS.len()).collect(),
        Value::String(s) => {
            let names: Vec<String> = s
                .to_string_lossy()
                .split(',')
                .map(|x| bsl_prim::fold_name(x.trim()))
                .filter(|x| !x.is_empty())
                .collect();
            for n in &names {
                if !COLUMNS.iter().any(|c| bsl_prim::fold_name(c) == *n) {
                    return Err(refusal(UNLOAD, &format!("колонка {n}")).into());
                }
            }
            (0..COLUMNS.len())
                .filter(|i| {
                    COLUMNS
                        .get(*i)
                        .is_some_and(|c| names.contains(&bsl_prim::fold_name(c)))
                })
                .collect()
        }
        _ => return Err(type_mismatch(3).into()),
    };
    if !matches!(arg_value(ex, args, 3)?, Value::Undefined) {
        return Err(refusal(UNLOAD, "файл журнала").into());
    }
    let limit = match arg_value(ex, args, 4)? {
        Value::Undefined => 0usize,
        Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating()).unwrap_or(0),
        _ => return Err(type_mismatch(5).into()),
    };
    let all = events(app, UNLOAD)?;
    let mut passed: Vec<&Event> = all
        .iter()
        .filter(|e| conds.iter().all(|c| matches(c, e)))
        .collect();
    if limit > 0 && passed.len() > limit {
        passed = passed.split_off(passed.len() - limit);
    }
    if let Some(path) = file {
        let xml = file_xml(&Reader::new(app), &all, &passed)?;
        crate::read_budget::reserve(ex, xml.len() as u64)?;
        let host = ex.runtime().app().clone();
        host.check(ex, bsl_vm::GuardedOp::File)?;
        let fs = host
            .file_system()
            .ok_or_else(|| refusal(UNLOAD, "файловая система недоступна"))?;
        fs.write(&path, &xml, false)
            .map_err(|_| refusal(UNLOAD, "запись файла не удалась"))?;
        return Ok(Value::Undefined);
    }
    let reader = Reader::new(app);
    let rows: Vec<Vec<Value>> = passed
        .iter()
        .map(|e| row(&reader, &all, e))
        .collect::<Result<_, _>>()?;
    crate::read_budget::reserve(ex, (rows.len() as u64).saturating_mul(4096))?;
    ex.call_method(&table, "Очистить", &mut [], false)?;
    let cols = ex.get_member(&table, "Колонки")?;
    ex.call_method(&cols, "Очистить", &mut [], false)?;
    for &i in &wanted {
        add_column(ex, &cols, COLUMNS.get(i).copied().unwrap_or_default())?;
    }
    for values in rows {
        let r = ex.call_method(&table, "Добавить", &mut [], true)?;
        for &i in &wanted {
            if let (Some(name), Some(v)) = (COLUMNS.get(i), values.get(i)) {
                ex.set_member(&r, name, v.clone())?;
            }
        }
    }
    Ok(Value::Undefined)
}

fn file_xml(reader: &Reader<'_>, all: &[Event], events: &[&Event]) -> Result<Vec<u8>, HostError> {
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<v8e:EventLog xmlns:v8e=\"http://v8.1c.ru/eventLog\" \
                        xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";
    let mut s = String::from("\u{feff}");
    s.push_str(HEAD);
    if events.is_empty() {
        s.push_str("/>");
        return Ok(s.into_bytes());
    }
    s.push_str(">\r\n");
    for e in events {
        let user = reader.who(e);
        let data = match crate::event_log_structure::read(reader, &e.event, &e.data) {
            _ if user.hides_data_of(e) => data_element(reader, &evlog::data::undefined())?,
            Some(s) => s.file,
            None => data_element(reader, data_kept(reader, e).as_ref().unwrap_or(&e.data))?,
        };
        let event_pres = event_presentation(&e.event);
        let app_pres = app_shown(&e.app);
        let metadata: Vec<Shown> = metadata_of(e)
            .iter()
            .map(|m| metadata_shown(reader, m))
            .collect();
        let p = e.time.parts();
        let date = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            p.year, p.month, p.day, p.hour, p.minute, p.second
        );
        s.push_str("\t<v8e:Event>\r\n");
        for (tag, value) in [
            ("Level", level_name(e.level).to_string()),
            ("Date", date),
            ("ApplicationName", e.app.clone()),
            ("ApplicationPresentation", app_pres.to_string()),
            ("Event", e.event.clone()),
            ("EventPresentation", event_pres),
            ("User", user.uuid.to_string()),
            ("UserName", user.name.clone()),
            ("Computer", user.computer.clone()),
        ] {
            element(&mut s, tag, &value);
        }
        for (tag, of) in [
            ("Metadata", (|m| &m.name_en) as fn(&Shown) -> &String),
            ("MetadataPresentation", |m| &m.presentation),
        ] {
            let many = e.event.starts_with("_$Access$_.") || matches!(e.metadata, Meta::Many(_));
            if many && !metadata.is_empty() {
                s.push_str(&format!("\t\t<v8e:{tag}>\r\n"));
                for m in &metadata {
                    let text = escaped(of(m));
                    s.push_str(&format!("\t\t\t<v8e:Item>{text}</v8e:Item>\r\n"));
                }
                s.push_str(&format!("\t\t</v8e:{tag}>\r\n"));
            } else {
                element(&mut s, tag, metadata.first().map_or("", |m| of(m)));
            }
        }
        element(&mut s, "Comment", &e.comment);
        s.push_str(&data);
        for (tag, value) in [
            ("DataPresentation", e.data_presentation.clone()),
            ("TransactionStatus", status_name(e.status).to_string()),
            ("TransactionID", transaction_text(all, e)),
            ("Connection", e.connection.to_string()),
            ("Session", e.session.to_string()),
            ("ServerName", e.server.clone()),
            ("Port", e.main_port.to_string()),
            ("SyncPort", e.aux_port.to_string()),
        ] {
            element(&mut s, tag, &value);
        }
        s.push_str("\t</v8e:Event>\r\n");
    }
    s.push_str("</v8e:EventLog>");
    Ok(s.into_bytes())
}

fn element(s: &mut String, tag: &str, value: &str) {
    if value.is_empty() {
        s.push_str(&format!("\t\t<v8e:{tag}/>\r\n"));
        return;
    }
    let text = escaped(value);
    s.push_str(&format!("\t\t<v8e:{tag}>{text}</v8e:{tag}>\r\n"));
}

pub(crate) fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn column_name_error() -> HostError {
    let mut e = HostError::text(
        &errors::render(keys::EVENTLOG_COLUMN_NAME, &[], Lang::Ru),
        &errors::render(keys::EVENTLOG_COLUMN_NAME, &[], Lang::En),
    );
    e.categories = Some(CategorySet::of(&[Category::ScriptUseError]));
    e
}

fn filter_values(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    if app.model().config.settings.script_variant != md_model::ScriptVariant::Russian {
        return Err(refusal(FILTER_VALUES, "английский вариант языка").into());
    }
    let names: Vec<&str> = match arg_value(ex, args, 0)? {
        Value::String(s) => {
            let text = s.to_string_lossy();
            let wanted: Vec<String> = text
                .split(',')
                .map(|x| bsl_prim::fold_name(x.trim()))
                .filter(|x| !x.is_empty())
                .collect();
            if wanted.is_empty() {
                FILTER_COLUMNS.to_vec()
            } else {
                let mut out = Vec::new();
                for w in &wanted {
                    let c = FILTER_COLUMNS
                        .iter()
                        .find(|c| bsl_prim::fold_name(c) == *w)
                        .ok_or_else(column_name_error)?;
                    out.push(*c);
                }
                out
            }
        }
        _ => return Err(type_mismatch(1).into()),
    };
    let all = events(app, FILTER_VALUES)?;
    let mut fields: Vec<(&str, Value)> = Vec::new();
    for name in names {
        let mut pairs: Vec<(Value, Value)> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut add = |key: String, k: Value, v: Value, pairs: &mut Vec<(Value, Value)>| {
            if !seen.contains(&key) {
                seen.push(key);
                pairs.push((k, v));
            }
        };
        let value = match name {
            "Пользователь" => {
                let reader = Reader::new(app);
                for e in &all {
                    let u = reader.who(e);
                    if u.uuid.as_bytes() == &[0; 16] {
                        continue;
                    }
                    add(
                        u.uuid.to_string(),
                        bsl_stdlib::values::new_uuid(*u.uuid.as_bytes()),
                        Value::from(u.name.as_str()),
                        &mut pairs,
                    );
                }
                bsl_stdlib::new_map_of(ex, pairs)
            }
            "ИмяПриложения" => {
                for e in &all {
                    let p = app_shown(&e.app);
                    add(
                        e.app.clone(),
                        Value::from(e.app.as_str()),
                        Value::from(p),
                        &mut pairs,
                    );
                }
                bsl_stdlib::new_map_of(ex, pairs)
            }
            "Событие" => {
                for e in &all {
                    let p = event_presentation(&e.event);
                    add(
                        e.event.clone(),
                        Value::from(e.event.as_str()),
                        Value::from(p.as_str()),
                        &mut pairs,
                    );
                }
                bsl_stdlib::new_map_of(ex, pairs)
            }
            "Метаданные" => {
                let reader = &Reader::new(app);
                for e in &all {
                    for m in metadata_of(e) {
                        let (n, p) = metadata_shown(reader, m).filter;
                        add(
                            n.clone(),
                            Value::from(n.as_str()),
                            Value::from(p.as_str()),
                            &mut pairs,
                        );
                    }
                }
                bsl_stdlib::new_map_of(ex, pairs)
            }
            "РазделениеДанныхСеанса" => {
                if all.iter().any(|e| !e.separators.is_empty()) {
                    return Err(refusal(FILTER_VALUES, "разделение данных сеанса").into());
                }
                bsl_stdlib::new_map()
            }
            "Компьютер" | "РабочийСервер" => {
                let mut out: Vec<String> = Vec::new();
                for e in &all {
                    let v = if name == "Компьютер" {
                        &e.computer
                    } else {
                        &e.server
                    };
                    if !v.is_empty() && !out.contains(v) {
                        out.push(v.clone());
                    }
                }
                bsl_stdlib::new_array(out.iter().map(|s| Value::from(s.as_str())).collect())
            }
            _ => {
                let mut out: Vec<u32> = Vec::new();
                for e in &all {
                    let v = if name == "ОсновнойIPПорт" {
                        e.main_port
                    } else {
                        e.aux_port
                    };
                    if v != 0 && !out.contains(&v) {
                        out.push(v);
                    }
                }
                bsl_stdlib::new_array(
                    out.into_iter()
                        .map(|n| Value::Number(bsl_prim::Number::from(n)))
                        .collect(),
                )
            }
        };
        fields.push((name, value));
    }
    crate::read_budget::reserve(ex, 4096)?;
    Ok(bsl_stdlib::new_structure(fields))
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut bsl_vm::Registry) {
    let on_unload = app.clone();
    reg.global_fn(
        UNLOAD,
        "UnloadEventLog",
        Arc::new(move |ex, args| unload(&on_unload, ex, args)),
    );
    let on_values = app.clone();
    reg.global_fn(
        FILTER_VALUES,
        "GetEventLogFilterValues",
        Arc::new(move |ex, args| filter_values(&on_values, ex, args)),
    );
}
