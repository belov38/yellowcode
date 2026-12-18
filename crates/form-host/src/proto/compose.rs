use bsl_vm::{Arg, Execution, Value};

use super::query::{Opened, QueryError};

pub(crate) const COMPOSE: &str = "controller::composeResult";

pub(crate) const STANDARD: &str = "controller::standardSettings";

pub(crate) const DELETE_USER_SETTINGS: &str = "controller::deleteCurrentUserSettings";

pub(crate) const UPDATE_USER_SETTINGS: &str = "controller::updateUserSettingsFormElements";

pub(crate) const SAVE_SELECTED: &str = "controller::saveCurrentSelectedSettings";

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!("controller::composeResult: {}", what.into()))
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}

fn number(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.to_string().parse().ok(),
        _ => None,
    }
}

pub(crate) fn details_address(cfg: &md_model::Configuration, o: &Opened) -> Option<Value> {
    let (id, _, _) = super::elements::locate(cfg, &o.form_id).ok()?;
    let text = super::descr::form_xml_text(cfg, id)?;
    let name = form_prop(&text, "DetailsData")?;
    o.form.form.attribute(&name)
}

fn form_prop(text: &str, name: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(text).ok()?;
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name() == name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

pub(crate) const CHECK: &str = "controller::checkBackgroundExecution";

pub(crate) const CANCEL_BACKGROUND: &str = "controller::cancelBackgroundExecution";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ComposeOutcome {
    Composed,
    Skipped,
}

pub(crate) fn compose(
    ex: &mut Execution,
    cfg: &md_model::Configuration,
    o: &Opened,
    args: &[Value],
) -> Result<ComposeOutcome, QueryError> {
    if args.len() > 5 {
        return Err(unobserved(format!("{} parameters", args.len())));
    }
    let rows = match args.first() {
        None => 0,
        Some(v) => number(v).ok_or_else(|| unobserved(format!("the first rows {v:?}")))?,
    };
    let mode = match args.get(2) {
        None => 0,
        Some(v) => number(v).ok_or_else(|| unobserved(format!("the mode {v:?}")))?,
    };
    if let Some(user) = args.get(3)
        && number(user).is_none()
    {
        return Err(unobserved(format!("the user settings {user:?}")));
    }
    let skip_if_missing_required = match args.get(4) {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(v) => return Err(unobserved(format!("the skip flag {v:?}"))),
    };
    if !matches!(mode, 0..=2) {
        return Ok(ComposeOutcome::Skipped);
    }
    let direct = mode == 2;
    let Some(document) = run(ex, cfg, o, skip_if_missing_required, direct)? else {
        return Ok(ComposeOutcome::Skipped);
    };
    let given = match rows {
        0 => sheet_doc::set_whole(&document),
        n => match u32::try_from(n) {
            Ok(n) => sheet_doc::set_content_rows(&document, n),
            Err(_) => return Err(unobserved(format!("the first rows {n}"))),
        },
    };
    if !given {
        return Err(unobserved("the result of a composition not a document"));
    }
    Ok(ComposeOutcome::Composed)
}

pub(crate) fn standard(
    ex: &mut Execution,
    _cfg: &md_model::Configuration,
    o: &Opened,
    args: usize,
) -> Result<(), QueryError> {
    if args != 0 {
        return Err(unobserved(format!(
            "standardSettings with {args} parameters"
        )));
    }
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("a form without a main attribute"))?;
    let data = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    let report = crate::data::from_form(ex, &data)
        .map_err(code)?
        .ok_or_else(|| unobserved("the main attribute is no object"))?;
    let schema = ex
        .get_member(&report, "СхемаКомпоновкиДанных")
        .map_err(code)?;
    let variants = ex.get_member(&schema, "ВариантыНастроек").map_err(code)?;
    let first = ex
        .call_method(
            &variants,
            "Получить",
            &mut [Arg::Val(Value::from(0i64))],
            true,
        )
        .map_err(|_| unobserved("a main schema without variants"))?;
    let settings = ex.get_member(&first, "Настройки").map_err(code)?;
    let composer = ex.get_member(&data, "КомпоновщикНастроек").map_err(code)?;
    ex.call_method(
        &composer,
        "ЗагрузитьНастройки",
        &mut [Arg::Val(settings)],
        false,
    )
    .map_err(code)?;
    Ok(())
}

pub(crate) fn check(
    ex: &mut Execution,
    cfg: &md_model::Configuration,
    o: &Opened,
    args: usize,
) -> Result<(), QueryError> {
    if args != 0 {
        return Err(unobserved(format!(
            "checkBackgroundExecution with {args} parameters"
        )));
    }
    run(ex, cfg, o, false, false).map(|_| ())
}

fn missing_required_parameter(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
) -> Result<bool, QueryError> {
    let params = ex.get_member(schema, "Параметры").map_err(code)?;
    let p_count = match ex
        .call_method(&params, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    if p_count == 0 {
        return Ok(false);
    }
    let dp = ex.get_member(settings, "ПараметрыДанных").map_err(code)?;
    let dp_items = ex.get_member(&dp, "Элементы").map_err(code)?;
    let dp_count = match ex
        .call_method(&dp_items, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    let mut given: Vec<(String, Value)> = Vec::new();
    for i in 0..dp_count {
        let item = ex
            .call_method(&dp_items, "Получить", &mut [Arg::Val(Value::from(i))], true)
            .map_err(code)?;
        let param = ex.get_member(&item, "Параметр").map_err(code)?;
        let pname = ex.present(&param).map_err(code)?.to_string_lossy();
        let val = ex.get_member(&item, "Значение").map_err(code)?;
        given.push((bsl_prim::fold_name(&pname), val));
    }
    for i in 0..p_count {
        let p = ex
            .call_method(&params, "Получить", &mut [Arg::Val(Value::from(i))], true)
            .map_err(code)?;
        if !matches!(
            ex.get_member(&p, "ЗапрещатьНезаполненныеЗначения")
                .map_err(code)?,
            Value::Bool(true)
        ) {
            continue;
        }
        let use_val = ex.get_member(&p, "Использование").map_err(code)?;
        let use_str = ex.present(&use_val).map_err(code)?.to_string_lossy();
        if !matches!(use_str.as_ref(), "Всегда" | "Always") {
            continue;
        }
        let name = ex.get_member(&p, "Имя").map_err(code)?;
        let name = bsl_prim::fold_name(&ex.present(&name).map_err(code)?.to_string_lossy());
        let val = given
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or(Value::Undefined);
        let filled = ex
            .call_global("ЗначениеЗаполнено", &mut [Arg::Val(val)])
            .map_err(code)?;
        if !matches!(filled, Value::Bool(true)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn run(
    ex: &mut Execution,
    cfg: &md_model::Configuration,
    o: &Opened,
    skip_if_missing_required: bool,
    direct: bool,
) -> Result<Option<Value>, QueryError> {
    let (id, _, _) = super::elements::locate(cfg, &o.form_id)
        .map_err(|_| unobserved("the form is not found"))?;
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let result = form_prop(&text, "ReportResult")
        .ok_or_else(|| unobserved("a form without the attribute of its result"))?;
    let details_attr = form_prop(&text, "DetailsData");
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("a form without a main attribute"))?;
    let data = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    let report = crate::data::from_form(ex, &data)
        .map_err(code)?
        .ok_or_else(|| unobserved("the main attribute is no object"))?;
    let meta = ex
        .call_method(&report, "Метаданные", &mut [], true)
        .map_err(code)?;
    let name = ex.get_member(&meta, "Имя").map_err(code)?;
    let name = ex.present(&name).map_err(code)?.to_string_lossy();
    if handles_composition(cfg, &name) {
        return Err(unobserved(format!(
            "the report {name} whose object module has ПриКомпоновкеРезультата"
        )));
    }
    let document = o
        .form
        .form
        .attribute(&result)
        .ok_or_else(|| unobserved(format!("the attribute {result}")))?;
    let composer = ex
        .get_member(&report, "КомпоновщикНастроек")
        .map_err(code)?;
    let settings = ex
        .call_method(&composer, "ПолучитьНастройки", &mut [], true)
        .map_err(code)?;
    let schema = ex
        .get_member(&report, "СхемаКомпоновкиДанных")
        .map_err(code)?;
    if skip_if_missing_required && missing_required_parameter(ex, &schema, &settings)? {
        return Ok(None);
    }
    let details = ex
        .construct_by_name("ДанныеРасшифровкиКомпоновкиДанных", &mut [])
        .map_err(code)?;
    let template_composer = ex
        .construct_by_name("КомпоновщикМакетаКомпоновкиДанных", &mut [])
        .map_err(code)?;
    let template = ex
        .call_method(
            &template_composer,
            "Выполнить",
            &mut [
                Arg::Val(schema),
                Arg::Val(settings),
                Arg::Val(details.clone()),
            ],
            true,
        )
        .map_err(|e| {
            if !direct && parameter_not_set(&e) {
                QueryError::Raised(unknown_report_error())
            } else {
                code(e)
            }
        })?;
    let processor = ex
        .construct_by_name("ПроцессорКомпоновкиДанных", &mut [])
        .map_err(code)?;
    ex.call_method(
        &processor,
        "Инициализировать",
        &mut [
            Arg::Val(template),
            Arg::Val(Value::Undefined),
            Arg::Val(details.clone()),
            Arg::Val(Value::Bool(true)),
        ],
        false,
    )
    .map_err(code)?;
    let document = if sheet_doc::is_document(&document) {
        ex.call_method(&document, "Очистить", &mut [], false)
            .map_err(code)?;
        document
    } else {
        let d = ex
            .construct_by_name("ТабличныйДокумент", &mut [])
            .map_err(code)?;
        o.form.form.set_attribute(&result, d.clone());
        d
    };
    let output = ex
        .construct_by_name(
            "ПроцессорВыводаРезультатаКомпоновкиДанныхВТабличныйДокумент",
            &mut [],
        )
        .map_err(code)?;
    ex.call_method(
        &output,
        "УстановитьДокумент",
        &mut [Arg::Val(document.clone())],
        false,
    )
    .map_err(code)?;
    ex.call_method(&output, "Вывести", &mut [Arg::Val(processor)], false)
        .map_err(code)?;
    if let Some(name) = details_attr {
        let uuid = ex
            .construct_by_name("УникальныйИдентификатор", &mut [])
            .map_err(code)?;
        let address = ex
            .call_global(
                "ПоместитьВоВременноеХранилище",
                &mut [Arg::Val(details), Arg::Val(uuid)],
            )
            .map_err(code)?;
        o.form.form.set_attribute(&name, address);
    }
    Ok(Some(document))
}

fn parameter_not_set(e: &bsl_vm::Exception) -> bool {
    let bsl_vm::Exception::Catchable(i) = e else {
        return false;
    };
    let mut c = i.cause.clone();
    while let Some(x) = c {
        let t = x.description.to_string_lossy();
        if t.starts_with("Не установлено значение параметра \"")
            || t.starts_with("Parameter value not specified \"")
        {
            return true;
        }
        c = x.cause.clone();
    }
    false
}

pub(crate) fn unknown_report_error() -> String {
    const INNER: &str = "b551bbc2-5f36-402b-bf62-ffc41825cb6b";
    const TEXT: &str = "Неизвестная ошибка при выполнении отчета";
    const NONE: &str = "00000000-0000-0000-0000-000000000000";
    const CATEGORY: &str = "00000000000000000000000000";
    let data = format!(
        "\u{feff}{{\r\n{{{INNER},\"{TEXT}\",\r\n{{{NONE}}},\"\",\"{CATEGORY}\",{NONE}}},1}}"
    );
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-35\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\"/>\
<inner xmlns=\"http://v8.1c.ru/8.1/data/core\" xsi:type=\"Exception\" clsid=\"",
    );
    out.push_str(INNER);
    out.push_str("\"><descr>");
    out.push_str(TEXT);
    out.push_str("</descr><data>");
    out.push_str(&super::dlist::base64_lines(data.as_bytes()));
    out.push_str(&format!(
        "</data><category>{CATEGORY}</category><creationStack/></inner>\
<lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category xmlns=\"http://v8.1c.ru/8.1/data/core\">{CATEGORY}</category>\
<creationStack xmlns=\"http://v8.1c.ru/8.1/data/core\"/></exception>"
    ));
    out
}

pub(crate) fn handles_composition(cfg: &md_model::Configuration, name: &str) -> bool {
    let Some(o) = cfg
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::Report && o.name == name)
    else {
        return false;
    };
    let Some(m) = o
        .modules
        .iter()
        .find(|m| m.kind == md_model::ModuleKind::ObjectModule)
    else {
        return false;
    };
    declares_handler(&String::from_utf8_lossy(&m.source))
}

fn declares_handler(text: &str) -> bool {
    let words: Vec<String> = text
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(bsl_prim::fold_name)
        .collect();
    let proc_ = [
        bsl_prim::fold_name("Процедура"),
        bsl_prim::fold_name("Procedure"),
    ];
    let handler = [
        bsl_prim::fold_name("ПриКомпоновкеРезультата"),
        bsl_prim::fold_name("OnComposeResult"),
    ];
    words
        .windows(2)
        .any(|w| proc_.contains(&w[0]) && handler.contains(&w[1]))
}
