use appobj::Application;
use bsl_vm::{Arg, Execution, Value};

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const HISTORY_PREFIX: &str = "urn:form:md:23:";
pub(crate) const HISTORY_KIND: &str = "23";
pub(crate) const HISTORY_FORM_ID: &str = "urn:form:sys:cc60aa57-a0cc-471c-a23d-80a0e52c2cc5";
const MOD_CTX: &str = "urn:module:sysform:cc60aa57-a0cc-471c-a23d-80a0e52c2cc5@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:cc60aa57-a0cc-471c-a23d-80a0e52c2cc5@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const CONFVER: &str = "{CONFVER}";
const FORM_COMMAND_GROUPS: &str = "{FORM_COMMAND_GROUPS}";
const FIRST_GROUP_ID: u32 = 201;

const ELEMENTS: &str = include_str!("sysform_history/elements.xml");
const LAYOUTER: &str = include_str!("sysform_history/layouter.xml");
const DESCR: &str = include_str!("sysform_history/descr.xml");
pub(crate) const ROWS_PICTURE: &[u8] = include_bytes!("sysform_history/rows_pict.png");

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="Отбор" id="1"/>
<Attribute name="Версии" id="2"/>
</Attributes>
</Form>"#;

const CLIENT_MODULE_CTX: &str = "\u{feff}&НаКлиенте\r\n\
Процедура НеРеализовано(Что)\r\n\
\tВызватьИсключение \"Не реализовано в реплике: История изменений: \" + Что;\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Функция ВерсияВыбрана()\r\n\
\tЕсли Элементы.Версии.ТекущиеДанные = Неопределено Тогда\r\n\
\t\tПоказатьПредупреждение(, \"Выберите версию\");\r\n\
\t\tВозврат Ложь;\r\n\
\tКонецЕсли;\r\n\
\tВозврат Истина;\r\n\
КонецФункции\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура Обновить(Команда)\r\n\
\tВерсии.Очистить();\r\n\
\tВыбратьВерсии();\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ОтключитьОтбор(Команда)\r\n\
\tНеРеализовано(\"Отключить отбор\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура УстановитьОтбор(Команда)\r\n\
\tНеРеализовано(\"Установить отбор\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ОткрытьВерсию(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Открыть версию\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ВерсииВыбор(Элемент, ВыбраннаяСтрока, Поле, СтандартнаяОбработка)\r\n\
\tСтандартнаяОбработка = Ложь;\r\n\
\tНеРеализовано(\"Открыть версию\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура СравнитьВерсии(Команда)\r\n\
\tВыделено = Элементы.Версии.ВыделенныеСтроки.Количество();\r\n\
\tЕсли Выделено = 0 Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tЕсли Выделено <> 2 Тогда\r\n\
\t\tПоказатьПредупреждение(, \"Выберите две версии для сравнения\");\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Сравнить версии\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура СравнитьСТекущей(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tЕсли Элементы.Версии.ТекущиеДанные.НомерВерсии = ПолучитьНомерТекущейВерсии() Тогда\r\n\
\t\tПоказатьПредупреждение(, \"Версия является текущей\");\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Сравнить с текущей\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура СравнитьСПредыдущей(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Сравнить с предыдущей\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ПерейтиНаВерсию(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Перейти на версию\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ВерсииКомментарийПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"Комментарий версии\");\r\n\
КонецПроцедуры\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

const COMMANDS: &str = "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ОтключитьОтбор\" currentRowUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"ОтключитьОтбор\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"Обновить\" currentRowUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"Обновить\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"3:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"УстановитьОтбор\" currentRowUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"УстановитьОтбор\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"4:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ПерейтиНаВерсию\"><lf:handlers><lf:handler handlerName=\"ПерейтиНаВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ОткрытьВерсию\"><lf:handlers><lf:handler handlerName=\"ОткрытьВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"6:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьВерсии\"><lf:handlers><lf:handler handlerName=\"СравнитьВерсии\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"7:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСТекущей\"><lf:handlers><lf:handler handlerName=\"СравнитьСТекущей\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"8:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСПредыдущей\"><lf:handlers><lf:handler handlerName=\"СравнитьСПредыдущей\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"9:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ОткрытьВерсиюV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"ОткрытьВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"10:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ПерейтиНаВерсиюV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"ПерейтиНаВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"11:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьВерсииV85\" currentRowUse=\"DontUse\" associatedTableElementId=\"3\" selectedRowsUse=\"Use\"><lf:handlers><lf:handler handlerName=\"СравнитьВерсии\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"12:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСПредыдущейV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"СравнитьСПредыдущей\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"13:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСТекущейV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"СравнитьСТекущей\" callType=\"Before\"/></lf:handlers></command>";

pub(crate) fn is_history_key(key: &str) -> bool {
    key.get(..HISTORY_PREFIX.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(HISTORY_PREFIX))
}

pub(crate) fn is_history_id(id: &str) -> bool {
    id.eq_ignore_ascii_case(HISTORY_FORM_ID)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    pub(crate) number: u64,
    pub(crate) date: String,
    pub(crate) user: String,
    pub(crate) comment: String,
    pub(crate) kind: u8,
}

fn kind_picture(kind: u8) -> &'static str {
    if kind == 0 {
        "CreateListItem"
    } else {
        "Change"
    }
}

fn data_xml(body: &[u8]) -> Result<(String, String), QueryError> {
    let text = String::from_utf8_lossy(body);
    let at = text.find("<name>Данные</name>").ok_or_else(|| {
        QueryError::Unobserved("the history of a form without the parameter Данные".into())
    })?;
    let rest = &text[at..];
    let open = rest
        .find("<val ")
        .ok_or_else(|| QueryError::Request("Данные without a value".into()))?;
    let rest = &rest[open..];
    let head_end = rest
        .find('>')
        .ok_or_else(|| QueryError::Request("Данные: an unclosed value".into()))?;
    let head = &rest[..head_end];
    let ty = head
        .split("xsi:type=\"")
        .nth(1)
        .and_then(|t| t.split('"').next())
        .ok_or_else(|| QueryError::Unobserved("Данные without a type".into()))?;
    let inner_end = rest
        .find("</val>")
        .ok_or_else(|| QueryError::Request("Данные: an unclosed value".into()))?;
    Ok((ty.to_string(), rest[head_end + 1..inner_end].to_string()))
}

const COLUMNS: &str = "НомерВерсии,Дата,ИмяПользователя,Комментарий,ВидИзмененияДанных,Узел";

fn versions(ex: &mut Execution, data: &Value) -> Result<Vec<Version>, QueryError> {
    let failed = |e: bsl_vm::Exception| {
        QueryError::Unobserved(format!(
            "the versions of the history: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let filter = ex.construct_by_name("Структура", &mut []).map_err(failed)?;
    ex.call_method(
        &filter,
        "Вставить",
        &mut [Arg::Val(Value::from("Данные")), Arg::Val(data.clone())],
        false,
    )
    .map_err(failed)?;
    let manager = ex.global_property("ИсторияДанных").map_err(failed)?;
    let table = ex
        .call_method(
            &manager,
            "ВыбратьВерсии",
            &mut [Arg::Val(filter), Arg::Val(Value::from(COLUMNS))],
            true,
        )
        .map_err(failed)?;
    let rows = ex
        .call_method(&table, "Количество", &mut [], true)
        .map_err(failed)?;
    let count = match rows {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let row = ex
            .call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(failed)?;
        let mut get = |name: &str| ex.get_member(&row, name);
        let number = get("НомерВерсии").map_err(failed)?;
        let date = get("Дата").map_err(failed)?;
        let user = get("ИмяПользователя").map_err(failed)?;
        let comment = get("Комментарий").map_err(failed)?;
        let kind = get("ВидИзмененияДанных").map_err(failed)?;
        let node = get("Узел").map_err(failed)?;
        if !matches!(node, Value::Undefined) {
            return Err(QueryError::Unobserved(
                "the history of a version of another node".into(),
            ));
        }
        let kind_text = ex.present(&kind).map_err(failed)?.to_string_lossy();
        let kind = match kind_text.as_str() {
            "Добавление" => 0,
            "Изменение" => 1,
            other => {
                return Err(QueryError::Unobserved(format!(
                    "the history of a version of the kind {other}"
                )));
            }
        };
        let xml_text = |ex: &mut Execution, v: Value| {
            ex.call_global("XMLСтрока", &mut [Arg::Val(v)])
                .map(|t| match t {
                    Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                })
                .map_err(failed)
        };
        let number = xml_text(ex, number)?
            .parse::<u64>()
            .map_err(|_| QueryError::Unobserved("the number of a version".into()))?;
        let date = xml_text(ex, date)?;
        let user = xml_text(ex, user)?;
        let comment = xml_text(ex, comment)?;
        out.push(Version {
            number,
            date,
            user,
            comment,
            kind,
        });
    }
    out.sort_by_key(|v| std::cmp::Reverse(v.number));
    Ok(out)
}

fn presentation(
    app: &Application,
    ex: &mut Execution,
    ty: &str,
    data: &Value,
) -> Result<String, QueryError> {
    let failed = |e: bsl_vm::Exception| QueryError::Unobserved(crate::proto::exc_text(&e));
    let Some(register) = ty.strip_prefix("cfg:InformationRegisterRecordKey.") else {
        return Ok(ex.present(data).map_err(failed)?.to_string_lossy());
    };
    let object = app
        .model()
        .config
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::InformationRegister && o.name == register);
    let periodicity = object
        .and_then(|o| match o.prop("InformationRegisterPeriodicity") {
            Some(md_model::Value::Text(t)) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_default();

    let fields = crate::data::record_key_fields(ex, data)
        .ok_or_else(|| QueryError::Unobserved(format!("the history of a value of the type {ty}")))?
        .map_err(failed)?;
    let mut parts = Vec::with_capacity(fields.len());
    for (en, ru, value, _) in fields {
        let text = if en == "Period" {
            if periodicity != "Day" {
                return Err(QueryError::Unobserved(format!(
                    "the title of the history of a register of the periodicity {periodicity}"
                )));
            }
            match ex.call_global(
                "Формат",
                &mut [Arg::Val(value), Arg::Val(Value::from("ДЛФ=D"))],
            ) {
                Ok(Value::String(t)) => t.to_string_lossy(),
                Ok(_) => String::new(),
                Err(e) => return Err(failed(e)),
            }
        } else {
            ex.present(&value).map_err(failed)?.to_string_lossy()
        };
        let label = if en == "Period" {
            ru
        } else {
            dimension_label(object, &ru)
        };
        parts.push(format!("{label}={text}"));
    }
    Ok(parts.join(";"))
}

fn dimension_label(register: Option<&md_model::MdObject>, name: &str) -> String {
    register
        .and_then(|o| {
            o.children
                .iter()
                .find(|c| c.tag == md_model::ChildTag::Dimension && c.name == name)
        })
        .and_then(|c| {
            c.synonym
                .0
                .iter()
                .find(|(lang, t)| lang == "ru" && !t.is_empty())
                .map(|(_, t)| t.clone())
        })
        .unwrap_or_else(|| name.to_string())
}

const CALL_NS: &str = "xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

fn object_of(ty: &str) -> Option<(&'static str, &str, bool)> {
    let (word, object) = ty.strip_prefix("cfg:")?.split_once('.')?;
    match word {
        "CatalogRef" => Some(("Справочник", object, false)),
        "DocumentRef" => Some(("Документ", object, false)),
        "InformationRegisterRecordKey" => Some(("РегистрСведений", object, true)),
        _ => None,
    }
}

pub(crate) fn write_versions_added(
    out: &mut String,
    filter: &str,
    versions: &[Version],
    (sin, seq, last_id): (u64, u64, u64),
) {
    let n = versions.len() as u64;
    let start = last_id + 1;
    out.push_str(&format!(
        "<pchs sinDesc=\"0\" sin=\"{}\" seq=\"{}\"><uo:structure>{filter}<uo:v count=\"{n}\" lastId=\"{}\" \
fullChanged=\"true\" firstAddedLine=\"0\">",
        sin + 1,
        seq + n,
        last_id + n
    ));
    if n > 0 {
        out.push_str(&format!(
            "<uo:operations><uo:addRange index1=\"0\" index2=\"{}\" startId=\"{start}\"/></uo:operations><uo:items>",
            n - 1
        ));
        for (i, v) in versions.iter().enumerate() {
            out.push_str(&format!(
                "<uo:item index=\"{i}\" id=\"{}\"><uo:structure><uo:v>{}</uo:v>",
                start + i as u64,
                v.number
            ));
            str_val(out, &v.date);
            str_val(out, &v.user);
            str_val(out, &v.comment);
            out.push_str(&format!(
                "<uo:v>{}</uo:v><uo:v>Это приложение</uo:v><uo:v xmlns:d8p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" \
ref=\"d8p1:{}\"/></uo:structure></uo:item>",
                v.kind,
                kind_picture(v.kind)
            ));
        }
        out.push_str("</uo:items>");
    }
    let numbers: u64 = versions.iter().map(|v| v.number).sum();
    let kinds: u64 = versions.iter().map(|v| u64::from(v.kind)).sum();
    out.push_str(&format!(
        "<uo:column id=\"1\" total=\"{numbers}\"/><uo:column id=\"5\" total=\"{kinds}\"/></uo:v></uo:structure></pchs>"
    ));
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

pub(crate) fn call(
    app: &Application,
    ex: &mut Execution,
    text: &str,
    method: &str,
) -> Result<String, QueryError> {
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let raw = |n: roxmltree::Node<'_, '_>| doc.input_text()[n.range()].to_string();
    let data = child(root, "prms")
        .and_then(|p| child(p, "data"))
        .and_then(|d| d.children().find(|c| c.is_element()))
        .ok_or_else(|| QueryError::Unobserved("a call of the history without Данные".into()))?;
    let ty = data
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .unwrap_or("")
        .to_string();
    let (word, object, record) = object_of(&ty).ok_or_else(|| {
        QueryError::Unobserved(format!("the history of a value of the type {ty}"))
    })?;
    let cfg = &app.model().config;
    let value = super::query::typed_value(cfg, ex, data)?;
    let prm = child(root, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    let params: Vec<roxmltree::Node<'_, '_>> = prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .collect();
    let param_text = |i: usize| {
        params
            .get(i)
            .and_then(|p| p.text())
            .unwrap_or("")
            .to_string()
    };
    let mut pchs = "<pchs/>".to_string();
    let ret = match method {
        "ПолучитьНомерТекущейВерсии" => {
            let current = versions(ex, &value)?
                .first()
                .map(|v| v.number)
                .ok_or_else(|| {
                    QueryError::Unobserved("the current version of data without versions".into())
                })?;
            format!("<m:ret xsi:type=\"xs:decimal\">{current}</m:ret>")
        }
        "ПолучитьНомерПредыдущейВерсии" => {
            let of = param_text(0)
                .parse::<u64>()
                .map_err(|_| QueryError::Request("the number of a version".into()))?;
            let previous = versions(ex, &value)?
                .into_iter()
                .map(|v| v.number)
                .filter(|n| *n < of)
                .max()
                .ok_or_else(|| QueryError::Unobserved("the version before the first one".into()))?;
            format!("<m:ret xsi:type=\"xs:decimal\">{previous}</m:ret>")
        }
        "ПолучитьИмяФормыПоМетаданным" => {
            let mut t = String::new();
            escape(&format!("{word}.{object}.{}", param_text(0)), &mut t);
            format!("<m:ret xsi:type=\"xs:string\">{t}</m:ret>")
        }
        "ПолучитьИмяФормыПереходаНаВерсию" if !record => {
            let mut t = String::new();
            escape(&format!("{word}.{object}.ФормаОбъекта"), &mut t);
            format!("<m:ret xsi:type=\"xs:string\">{t}</m:ret>")
        }
        "ВыбратьВерсии" => {
            let client = child(root, "pchs").ok_or_else(|| {
                QueryError::Unobserved("ВыбратьВерсии without the cleared rows".into())
            })?;
            let attr = |n: roxmltree::Node<'_, '_>, a: &str| {
                n.attribute(a).and_then(|v| v.parse::<u64>().ok())
            };
            let structure = child(client, "structure").ok_or_else(|| {
                QueryError::Unobserved("ВыбратьВерсии without the cleared rows".into())
            })?;
            let parts: Vec<roxmltree::Node<'_, '_>> =
                structure.children().filter(|c| c.is_element()).collect();
            let [filter, rows] = parts.as_slice() else {
                return Err(QueryError::Unobserved(
                    "ВыбратьВерсии with other changes of the form".into(),
                ));
            };
            let cleared = child(*rows, "operations")
                .is_some_and(|o| o.children().any(|c| c.tag_name().name() == "clear"));
            let (Some(sin), Some(seq), Some(last)) = (
                attr(client, "sin"),
                attr(client, "seq"),
                attr(*rows, "lastId"),
            ) else {
                return Err(QueryError::Request("ВыбратьВерсии: the counters".into()));
            };
            if !cleared {
                return Err(QueryError::Unobserved(
                    "ВыбратьВерсии without the rows cleared by the client".into(),
                ));
            }
            let list = versions(ex, &value)?;
            let mut p = String::new();
            write_versions_added(&mut p, &raw(*filter), &list, (sin, seq, last));
            pchs = p;
            String::new()
        }
        other => {
            return Err(QueryError::Unobserved(format!(
                "the method {other} of the history of the data"
            )));
        }
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!("<request {CALL_NS}>"));
    for tag in ["id", "fid", "fover"] {
        if let Some(n) = child(root, tag) {
            leaf(&mut out, tag, &[], n.text().unwrap_or(""));
        }
    }
    out.push_str(&format!(
        "<prm xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{method}\""
    ));
    if ret.is_empty() && params.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        out.push_str(&ret);
        for p in &params {
            out.push_str(&raw(*p));
        }
        out.push_str("</prm>");
    }
    out.push_str(&pchs);
    if let Some(dd) = child(root, "dd") {
        out.push_str(&raw(dd));
    }
    out.push_str("</request>");
    Ok(out)
}

fn str_val(out: &mut String, s: &str) {
    if s.is_empty() {
        out.push_str("<uo:v/>");
    } else {
        out.push_str("<uo:v>");
        escape(s, out);
        out.push_str("</uo:v>");
    }
}

pub(crate) fn write_versions(out: &mut String, versions: &[Version]) {
    let n = versions.len();
    let ids: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    out.push_str(&format!(
        "<uo:v count=\"{n}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"0\" ids=\"{}\">",
        n.saturating_sub(1),
        ids.join(" ")
    ));
    for (i, v) in versions.iter().enumerate() {
        out.push_str(&format!(
            "<uo:item index=\"{i}\" id=\"{i}\"><uo:v>{}</uo:v>",
            v.number
        ));
        str_val(out, &v.date);
        str_val(out, &v.user);
        str_val(out, &v.comment);
        out.push_str(&format!(
            "<uo:v>{}</uo:v><uo:v>Это приложение</uo:v><uo:v t=\"false\" ref=\"v8ui:{}\"/></uo:item>",
            v.kind,
            kind_picture(v.kind)
        ));
    }
    let numbers: u64 = versions.iter().map(|v| v.number).sum();
    let kinds: u64 = versions.iter().map(|v| u64::from(v.kind)).sum();
    out.push_str(&format!(
        "<uo:column id=\"1\" total=\"{numbers}\"/><uo:column id=\"5\" total=\"{kinds}\"/></uo:v>"
    ));
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    alt_id: &str,
    data: &Value,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let (ty, inner) = data_xml(body)?;
    let shown = presentation(app, ex, &ty, data)?;
    let title = format!("{shown} (История изменений)");
    let versions = versions(ex, data)?;
    let fid = uuid_of(format!("fid:{HISTORY_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "DataHistoryChangeHistoryRuForm", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("DataHistoryChangeHistoryRuForm: {e}")))?;
    let open_params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &open_params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let (word, object) = ty
        .strip_prefix("cfg:")
        .and_then(|t| t.split_once('.'))
        .ok_or_else(|| {
            QueryError::Unobserved(format!("the history of a value of the type {ty}"))
        })?;
    let (en, ru) = match word {
        "CatalogRef" => ("Catalog", "Справочник"),
        "DocumentRef" => ("Document", "Документ"),
        "InformationRegisterRecordKey" => ("InformationRegister", "РегистрСведений"),
        _ => {
            return Err(QueryError::Unobserved(format!(
                "the history of a value of the type {ty}"
            )));
        }
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:uo=\"{NS_UO}\" xmlns:v8=\"{NS_V8}\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\">"
    ));
    leaf(&mut out, "id", &[], HISTORY_FORM_ID);
    leaf(&mut out, "altId", &[], alt_id);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "DataHistoryChangeHistoryRuForm");
    leaf(&mut out, "name", &[], "DataHistoryChangeHistoryRuForm");
    leaf(
        &mut out,
        "name",
        &[],
        &format!("{en}.{object}.DataHistoryChangeHistoryForm"),
    );
    leaf(
        &mut out,
        "name",
        &[],
        &format!("{ru}.{object}.ФормаИсторииИзмененийИсторииДанных"),
    );
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/DataHistoryChangeHistoryRuForm.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("<methods><srvMtd>");
    for (tag, name, params) in [
        ("proc", "ПриСозданииНаСервере", Some(2)),
        ("proc", "ВыбратьВерсии", None),
        ("proc", "ОбновитьДоступностьОтключенияОтбора", None),
        ("func", "ПолучитьИмяФормыПереходаНаВерсию", None),
        ("func", "ПолучитьИмяФормыПоМетаданным", Some(1)),
        ("func", "ПолучитьНомерПредыдущейВерсии", Some(1)),
        ("func", "ПолучитьНомерТекущейВерсии", None),
        ("func", "ПолучитьПредставлениеДанных", Some(2)),
    ] {
        let p = params
            .map(|n| format!(" params=\"{n}\""))
            .unwrap_or_default();
        out.push_str(&format!(
            "<{tag} xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{name}\"{p}/>"
        ));
    }
    out.push_str(
        "</srvMtd><srvWOCMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"ЗаписатьКомментарий\" params=\"3\"/></srvWOCMtd></methods></moduleIds>",
    );
    out.push_str("<elchs><lf:elemcs type=\"3\" id=\"0\"><lf:main>");
    leaf(&mut out, "lf:title", &[], &title);
    out.push_str(
        "</lf:main></lf:elemcs><lf:elemcs type=\"3\" id=\"48\"><lf:button enabled=\"false\"/></lf:elemcs></elchs>",
    );
    out.push_str("<property id=\"1\"/><property id=\"2\"/>");
    out.push_str(COMMANDS);
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str(
        "<props><uo:v xsi:type=\"v8:Structure\"><v8:Property name=\"Данные\"><v8:Value xsi:type=\"",
    );
    escape(&ty, &mut out);
    out.push_str("\">");
    out.push_str(&inner);
    out.push_str("</v8:Value></v8:Property></uo:v>");
    write_versions(&mut out, &versions);
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"><uo:field id=\"0\" name=\"Данные\"><uo:type/></uo:field></uo:structure>\
</descriptions><type>parameters</type><data><uo:v xsi:type=\"",
    );
    escape(&ty, &mut out);
    out.push_str("\">");
    out.push_str(&inner);
    out.push_str("</uo:v></data></prms>");
    out.push_str("<cd><t id=\"3\"><ccn>universalCollection</ccn></t></cd><dd><m ce=\"3\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(
        "<wokey>DataHistoryChangeHistoryRuForm/Такси/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>",
    );
    out.push_str(
        "<hippo><key>26FBCD53D97E8891741AD02FF5C86674C300000000000000</key><pre><hlfl:item name=\"ФормаОтключитьОтбор\">\
<hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e enabled=\"false\"/></hlfl:elem></hlfl:item></pre><post>\
<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e>",
    );
    leaf(&mut out, "hlfl:title", &[], &title);
    out.push_str("</hlfl:e></hlfl:elem></hlfl:item></post></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        opening_ce: None,
        fid,
        form_id: HISTORY_FORM_ID.into(),
        form,
        descr: history_descr(),
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        spec_items: spec.desc.items,
        created_base: None,
        events: Vec::new(),
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (vec!["ПриСозданииНаСервере".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

fn history_descr() -> Descr {
    let field = |id: &str, name: &str, ty: FieldType| Field {
        id: id.into(),
        name: Some(name.into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Value(ty),
    };
    let text = || FieldType {
        ids: vec![STRING.into()],
        length: Some(0),
        ..FieldType::default()
    };
    let number = || FieldType {
        ids: vec![NUMBER.into()],
        ..FieldType::default()
    };
    Descr {
        structures: vec![
            Structure {
                name: "root".into(),
                fields: vec![
                    field("1", "Отбор", FieldType::default()),
                    Field {
                        id: "2".into(),
                        name: Some("Версии".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Object("root.Версии".into()),
                    },
                ],
            },
            Structure {
                name: "root.Версии.item".into(),
                fields: vec![
                    field("1", "НомерВерсии", number()),
                    field("2", "Дата", FieldType::default()),
                    field("3", "ИмяПользователя", text()),
                    field("4", "Комментарий", text()),
                    field("5", "ВидИзмененияДанных", number()),
                    field("6", "Узел", text()),
                    field("7", "КартинкаИзмененияДанных", FieldType::default()),
                ],
            },
        ],
        collections: Vec::new(),
        trees: Vec::new(),
    }
}

fn with_confver(text: &str, tokens: &Tokens) -> String {
    text.replace(CONFVER, &tokens.confver)
}

fn command_groups(cfg: &md_model::Configuration) -> String {
    let mut out = String::new();
    let mut id = FIRST_GROUP_ID;
    for g in cfg.objects.iter().filter(|o| {
        o.kind == md_model::MdKind::CommandGroup
            && matches!(o.prop("Category"), Some(md_model::Value::Text(c)) if c == "FormCommandBar")
    }) {
        let name = format!("Форма{}", g.name);
        let title = g
            .synonym
            .0
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| g.synonym.0.first())
            .map(|(_, t)| t.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(&g.name);
        out.push_str(&format!(
            "<lf:group id=\"{id}\" name=\"{0}\" org=\"AutoGenerated\" kind=\"Popup\"><lf:title>",
            escape_attr(&name)
        ));
        escape(title, &mut out);
        out.push_str(&format!(
            "</lf:title><lf:predefined><lf:extTooltipRef id=\"{}\" name=\"{}РасширеннаяПодсказка\"/></lf:predefined>\
<lf:subMenuData><lf:cmdGroups>0:{}</lf:cmdGroups></lf:subMenuData></lf:group>",
            id + 1,
            escape_attr(&name),
            g.id
        ));
        id += 2;
    }
    out
}

fn escape_attr(s: &str) -> String {
    let mut out = String::new();
    escape(s, &mut out);
    out.replace('"', "&quot;")
}

pub(crate) fn elements(
    form_id: &str,
    tokens: &Tokens,
    cfg: &md_model::Configuration,
) -> Option<String> {
    is_history_id(form_id)
        .then(|| with_confver(ELEMENTS, tokens).replace(FORM_COMMAND_GROUPS, &command_groups(cfg)))
}

pub(crate) fn layouter(form_id: &str, tokens: &Tokens) -> Option<String> {
    is_history_id(form_id).then(|| with_confver(LAYOUTER, tokens))
}

pub(crate) fn describe(form_id: &str) -> Option<String> {
    is_history_id(form_id).then(|| DESCR.to_string())
}

pub(crate) fn rows_picture(path: &str) -> Option<&'static [u8]> {
    let q = path.split_once('?')?.1;
    let has = |k: &str, v: &str| {
        q.split('&').any(|kv| {
            kv.split_once('=')
                .is_some_and(|(a, b)| a == k && b.eq_ignore_ascii_case(v))
        })
    };
    (has("form", HISTORY_FORM_ID)
        && has("field", "3:02023637-7868-4a5f-8576-835a76e0c9ba")
        && has("prop", "rowsPict"))
    .then_some(ROWS_PICTURE)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(MOD_CTX) {
        Some(CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else {
        None
    }
}
