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
    let text = form_text(cfg, &o.form_id)?;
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

fn form_text(cfg: &md_model::Configuration, form_id: &str) -> Option<String> {
    let role = super::query::common_of_role(cfg, form_id);
    let form_id = role.as_deref().unwrap_or(form_id);
    let (id, _, _) = super::elements::locate(cfg, form_id).ok()?;
    super::descr::form_xml_text(cfg, id)
}

fn call_err(e: bsl_vm::CallError) -> QueryError {
    match e {
        bsl_vm::CallError::Exc(e) => code(e),
        bsl_vm::CallError::Host(h) => unobserved(format!("{h:?}")),
    }
}

fn is_details_data(v: &Value) -> bool {
    platform_catalog::catalog()
        .find_type("DataCompositionDetailsData")
        .is_some_and(|t| v.type_id() == bsl_vm::TypeId::of_catalog(t))
}

fn put_details(
    ex: &mut Execution,
    o: &Opened,
    name: &str,
    details: Value,
) -> Result<(), QueryError> {
    let uuid = ex
        .construct_by_name("УникальныйИдентификатор", &mut [])
        .map_err(code)?;
    let address = ex
        .call_global(
            "ПоместитьВоВременноеХранилище",
            &mut [Arg::Val(details), Arg::Val(uuid)],
        )
        .map_err(code)?;
    o.form.form.set_attribute(name, address);
    Ok(())
}

fn run(
    ex: &mut Execution,
    cfg: &md_model::Configuration,
    o: &Opened,
    skip_if_missing_required: bool,
    direct: bool,
) -> Result<Option<Value>, QueryError> {
    let text = form_text(cfg, &o.form_id).unwrap_or_default();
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
    let document = o
        .form
        .form
        .attribute(&result)
        .ok_or_else(|| unobserved(format!("the attribute {result}")))?;
    if skip_if_missing_required {
        let composer = ex
            .get_member(&report, "КомпоновщикНастроек")
            .map_err(code)?;
        let settings = ex
            .call_method(&composer, "ПолучитьНастройки", &mut [], true)
            .map_err(code)?;
        let schema = ex
            .get_member(&report, "СхемаКомпоновкиДанных")
            .map_err(code)?;
        if missing_required_parameter(ex, &schema, &settings)? {
            return Ok(None);
        }
    }
    if !o.form.compose_fill_check(ex, &report).map_err(code)? {
        return Ok(None);
    }
    let handled =
        appobj::objects::report_handles(&report, appobj::objects::ReportEvent::OnComposeResult)
            || appobj::objects::report_handles(
                &report,
                appobj::objects::ReportEvent::ResultCompositionProcessing,
            );
    if !handled {
        return standard_composition(
            ex,
            o,
            &report,
            &result,
            Doc::Attribute(document),
            details_attr,
            direct,
        );
    }
    let document = target(ex, o, &result, document)?;
    let first_details = if details_attr.is_some() {
        Value::Undefined
    } else {
        Value::Null
    };
    let places = [
        bsl_vm::Place::temp(document.clone()),
        bsl_vm::Place::temp(first_details.clone()),
        bsl_vm::Place::temp(Value::Bool(true)),
    ];
    let read = |p: &bsl_vm::Place| p.temp_value().unwrap_or_default();
    appobj::objects::report_event(
        ex,
        &report,
        appobj::objects::ReportEvent::OnComposeResult,
        &places,
    )
    .map_err(call_err)?;
    let mut given = Some(read(&places[1])).filter(is_details_data);
    let mut standard = !matches!(read(&places[2]), Value::Bool(false));
    if standard {
        let places = if direct {
            places
        } else {
            [
                bsl_vm::Place::temp(document.clone()),
                bsl_vm::Place::temp(Value::Undefined),
                bsl_vm::Place::temp(Value::Bool(true)),
            ]
        };
        if appobj::objects::report_event(
            ex,
            &report,
            appobj::objects::ReportEvent::ResultCompositionProcessing,
            &places,
        )
        .map_err(call_err)?
        {
            let d = Some(read(&places[1])).filter(is_details_data);
            given = if direct { d } else { d.or(given) };
            standard = !matches!(read(&places[2]), Value::Bool(false));
        }
    }
    if !standard {
        if let Some(name) = &details_attr {
            match given {
                Some(d) => put_details(ex, o, name, d)?,
                None if !direct => put_details(ex, o, name, Value::Undefined)?,
                None => {}
            }
        }
        return Ok(Some(document));
    }
    standard_composition(
        ex,
        o,
        &report,
        &result,
        Doc::Prepared(document),
        details_attr,
        direct,
    )
}

fn target(
    ex: &mut Execution,
    o: &Opened,
    result: &str,
    document: Value,
) -> Result<Value, QueryError> {
    if sheet_doc::is_document(&document) {
        ex.call_method(&document, "Очистить", &mut [], false)
            .map_err(code)?;
        Ok(document)
    } else {
        let d = ex
            .construct_by_name("ТабличныйДокумент", &mut [])
            .map_err(code)?;
        o.form.form.set_attribute(result, d.clone());
        Ok(d)
    }
}

enum Doc {
    Prepared(Value),
    Attribute(Value),
}

fn standard_composition(
    ex: &mut Execution,
    o: &Opened,
    report: &Value,
    result: &str,
    document: Doc,
    details_attr: Option<String>,
    direct: bool,
) -> Result<Option<Value>, QueryError> {
    let composer = ex.get_member(report, "КомпоновщикНастроек").map_err(code)?;
    let settings = ex
        .call_method(&composer, "ПолучитьНастройки", &mut [], true)
        .map_err(code)?;
    let schema = ex
        .get_member(report, "СхемаКомпоновкиДанных")
        .map_err(code)?;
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
    let document = match document {
        Doc::Prepared(d) => d,
        Doc::Attribute(d) => target(ex, o, result, d)?,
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
        put_details(ex, o, &name, details)?;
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
