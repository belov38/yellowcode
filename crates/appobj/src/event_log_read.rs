use crate::Application;
use crate::errors::{self, keys};
use crate::meta::{arg_value, key_of, type_mismatch};
use crate::model::{MdPath, ObjKind};
use crate::values::refs::{RefValue, as_ref, ref_value};
use bsl_vm::{Arg, CallResult, Category, CategorySet, Execution, HostError, Value};
use evlog::{Event, Level, Meta, TxStatus};
use ibschema::values::RefId;
use platform_catalog::messages::Lang;
use platform_catalog::{TypeIdx, catalog};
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

fn event_presentation(name: &str) -> Option<String> {
    let known = match name {
        "_$Data$_.New" => "Данные. Добавление",
        "_$Data$_.Update" => "Данные. Изменение",
        "_$Data$_.Delete" => "Данные. Удаление",
        "_$Data$_.Post" => "Данные. Проведение",
        "_$Data$_.Unpost" => "Данные. Отмена проведения",
        "_$Session$_.Start" => "Сеанс. Начало",
        "_$Session$_.DataZoneChange" => "Сеанс. Изменение текущей области",
        "_$PerformError$_" => "Ошибка выполнения",
        "_$Transaction$_.Begin" => "Транзакция. Начало",
        "_$Transaction$_.Commit" => "Транзакция. Фиксация",
        "_$Transaction$_.Rollback" => "Транзакция. Отмена",
        _ if name.starts_with("_$") => return None,
        _ => return Some(name.to_string()),
    };
    Some(known.to_string())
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

fn kind_presentation(kind: ObjKind) -> Option<&'static str> {
    Some(match kind {
        ObjKind::Catalog => "Справочник",
        ObjKind::Document => "Документ",
        ObjKind::InformationRegister => "Регистр сведений",
        ObjKind::Constant => "Константа",
        ObjKind::ChartOfCharacteristicTypes => "План видов характеристик",
        _ => return None,
    })
}

fn scheduled_job_names(app: &Application, uuid: crate::model::Uuid16) -> Option<(String, String)> {
    let model = app.model();
    let o = model
        .config
        .objects
        .iter()
        .find(|o| o.id == uuid && o.kind == md_model::MdKind::ScheduledJob)?;
    let synonym = crate::types::synonym(&o.synonym, &o.name, &model.lang_code);
    Some((
        format!("ScheduledJob.{}", o.name),
        format!("Регламентное задание. {synonym}"),
    ))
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

fn data_element(app: &Application, n: &brace::Node) -> Result<String, HostError> {
    if let Some((obj, id)) = data_ref(app, n) {
        let def = app.model().obj(obj);
        let ty = match def.kind {
            ObjKind::Catalog => "CatalogRef",
            ObjKind::Document => "DocumentRef",
            ObjKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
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
    match data_value(app, n)? {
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
        _ => Err(refusal(UNLOAD, "файл: данные события")),
    }
}

pub(crate) fn metadata_names(app: &Application, m: &Meta) -> Result<(String, String), HostError> {
    match m {
        Meta::None => Ok((String::new(), String::new())),
        Meta::One(r) => {
            let model = app.model();
            if let Some((_, pres)) = scheduled_job_names(app, r.uuid) {
                return Ok((r.name.clone(), pres));
            }
            let def = model
                .objects
                .iter()
                .find(|d| d.md == r.uuid)
                .ok_or_else(|| refusal(UNLOAD, "метаданные события не объект конфигурации"))?;
            let kind = kind_presentation(def.kind).ok_or_else(|| {
                refusal(
                    UNLOAD,
                    &format!("метаданные вида {}", def.kind.name(Lang::Ru)),
                )
            })?;
            let code = &model.lang_code;
            let synonym = crate::types::synonym(&def.synonym, &def.name, code);
            Ok((r.name.clone(), format!("{kind}. {synonym}")))
        }
        Meta::Many(_) => Err(refusal(UNLOAD, "несколько объектов метаданных события")),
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

fn data_value(app: &Application, n: &brace::Node) -> Result<Value, HostError> {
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
        "D" => {
            let t = body.and_then(brace::Node::text).ok_or_else(bad)?;
            let part = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<u32>().ok());
            let d = match (
                part(0, 4),
                part(4, 6),
                part(6, 8),
                part(8, 10),
                part(10, 12),
                part(12, 14),
            ) {
                (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) => {
                    bsl_prim::BslDate::from_parts(y, mo, d, h, mi, s)
                }
                _ => None,
            };
            Value::Date(d.ok_or_else(bad)?)
        }
        "R" => {
            let t = body.and_then(brace::Node::text).ok_or_else(bad)?;
            let (table, hex) = t.split_once(':').ok_or_else(bad)?;
            let obj = table
                .parse::<u32>()
                .ok()
                .and_then(|no| app.model().obj_of_ref_number(no))
                .ok_or_else(bad)?;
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
        "{:02}.{:02}.{:04} {:02}:{:02}:{:02} ({})",
        p.day, p.month, p.year, p.hour, p.minute, p.second, token.0
    )
}

fn row(app: &Application, all: &[Event], e: &Event) -> Result<Vec<Value>, HostError> {
    if e.status == TxStatus::Unfinished {
        return Err(refusal(UNLOAD, "событие незавершённой транзакции"));
    }
    let event_pres = event_presentation(&e.event)
        .ok_or_else(|| refusal(UNLOAD, &format!("событие {}", e.event)))?;
    let app_pres = app_presentation(&e.app)
        .ok_or_else(|| refusal(UNLOAD, &format!("приложение {}", e.app)))?;
    let user = e.user.clone().unwrap_or_else(evlog::UserRef::nobody);
    let (md, md_pres) = metadata_names(app, &e.metadata)?;
    Ok(vec![
        enum_of(LEVEL, level_name(e.level))?,
        Value::Date(e.time),
        Value::from(e.app.as_str()),
        Value::from(app_pres),
        Value::from(e.event.as_str()),
        Value::from(event_pres.as_str()),
        bsl_stdlib::values::new_uuid(*user.uuid.as_bytes()),
        Value::from(user.name.as_str()),
        Value::from(e.computer.as_str()),
        Value::from(md.as_str()),
        Value::from(md_pres.as_str()),
        Value::from(e.comment.as_str()),
        data_value(app, &e.data)?,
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
    Metadata(Vec<String>),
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
        "метаданные" => Cond::Metadata(
            items_of(v)
                .iter()
                .map(|x| match x {
                    Value::String(s) => Ok(s.to_string_lossy()),
                    _ => match key_of(x) {
                        Some(crate::meta::MdKey::Path(MdPath::Object(obj))) => {
                            let def = app.model().obj(obj);
                            Ok(format!("{}.{}", def.kind.name(Lang::Ru), def.name))
                        }
                        _ => Err(refusal(
                            UNLOAD,
                            "отбор Метаданные: значение не объект конфигурации",
                        )),
                    },
                })
                .collect::<Result<_, _>>()?,
        ),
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
        Cond::Metadata(s) => match &e.metadata {
            Meta::One(r) => s
                .iter()
                .any(|x| bsl_prim::fold_name(x) == bsl_prim::fold_name(&r.name)),
            _ => false,
        },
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
        let xml = file_xml(app, &all, &passed)?;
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
    let rows: Vec<Vec<Value>> = passed
        .iter()
        .map(|e| row(app, &all, e))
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

fn file_xml(app: &Application, all: &[Event], events: &[&Event]) -> Result<Vec<u8>, HostError> {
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
        let data = data_element(app, &e.data)?;
        let event_pres = event_presentation(&e.event)
            .ok_or_else(|| refusal(UNLOAD, &format!("событие {}", e.event)))?;
        let app_pres = app_presentation(&e.app)
            .ok_or_else(|| refusal(UNLOAD, &format!("приложение {}", e.app)))?;
        let user = e.user.clone().unwrap_or_else(evlog::UserRef::nobody);
        let (md, md_pres) = match &e.metadata {
            Meta::None => (String::new(), String::new()),
            m => {
                let (_, pres) = metadata_names(app, m)?;
                let Meta::One(r) = m else {
                    return Err(refusal(UNLOAD, "несколько объектов метаданных события"));
                };
                if let Some((name, _)) = scheduled_job_names(app, r.uuid) {
                    (name, pres)
                } else {
                    let model = app.model();
                    let def = model
                        .objects
                        .iter()
                        .find(|d| d.md == r.uuid)
                        .ok_or_else(|| {
                            refusal(UNLOAD, "метаданные события не объект конфигурации")
                        })?;
                    (format!("{}.{}", def.kind.name(Lang::En), def.name), pres)
                }
            }
        };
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
            ("Computer", e.computer.clone()),
            ("Metadata", md),
            ("MetadataPresentation", md_pres),
            ("Comment", e.comment.clone()),
        ] {
            element(&mut s, tag, &value);
        }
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
    let text = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    s.push_str(&format!("\t\t<v8e:{tag}>{text}</v8e:{tag}>\r\n"));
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
    for e in &all {
        if event_presentation(&e.event).is_none() {
            return Err(refusal(FILTER_VALUES, &format!("событие {}", e.event)).into());
        }
    }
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
                for e in &all {
                    let u = e.user.clone().unwrap_or_else(evlog::UserRef::nobody);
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
                    let p = app_presentation(&e.app)
                        .ok_or_else(|| refusal(FILTER_VALUES, &format!("приложение {}", e.app)))?;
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
                    let p = event_presentation(&e.event)
                        .ok_or_else(|| refusal(FILTER_VALUES, &format!("событие {}", e.event)))?;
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
                for e in &all {
                    if matches!(e.metadata, Meta::None) {
                        continue;
                    }
                    let (n, p) = metadata_names(app, &e.metadata)?;
                    add(
                        n.clone(),
                        Value::from(n.as_str()),
                        Value::from(p.as_str()),
                        &mut pairs,
                    );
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
