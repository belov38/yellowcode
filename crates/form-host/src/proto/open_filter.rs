use bsl_vm::{Arg, Exception, Execution, Value};

use super::query::{Param, QueryError, param};

fn failed(e: Exception) -> QueryError {
    QueryError::Unobserved(format!(
        "the filter of the opening of a list: {}",
        super::exc_text(&e)
    ))
}

fn is_of(ex: &mut Execution, v: &Value, ty: &str) -> Result<bool, QueryError> {
    let own = ex
        .call_global("ТипЗнч", &mut [Arg::Val(v.clone())])
        .map_err(failed)?;
    let ty = ex
        .call_global("Тип", &mut [Arg::Val(Value::from(ty))])
        .map_err(failed)?;
    Ok(bsl_vm::ops::equal(&own, &ty))
}

fn count(ex: &mut Execution, v: &Value) -> Result<usize, QueryError> {
    match ex
        .call_method(v, "Количество", &mut [], true)
        .map_err(failed)?
    {
        Value::Number(n) => n.to_string().parse().map_err(|_| {
            QueryError::Unobserved("the number of the values of the filter of the opening".into())
        }),
        _ => Ok(0),
    }
}

fn at(ex: &mut Execution, v: &Value, i: usize) -> Result<Value, QueryError> {
    ex.call_method(v, "Получить", &mut [Arg::Val(Value::from(i as i64))], true)
        .map_err(failed)
}

fn right_of(ex: &mut Execution, v: Value) -> Result<(Value, bool), QueryError> {
    let array = is_of(ex, &v, "Массив")? || is_of(ex, &v, "ФиксированныйМассив")?;
    if !array && !is_of(ex, &v, "СписокЗначений")? {
        return Ok((v, false));
    }
    let n = count(ex, &v)?;
    if n == 1 {
        let one = at(ex, &v, 0)?;
        let one = if array {
            one
        } else {
            ex.get_member(&one, "Значение").map_err(failed)?
        };
        return Ok((one, false));
    }
    if !array {
        return Ok((v, true));
    }
    let list = ex
        .construct_by_name("СписокЗначений", &mut [])
        .map_err(failed)?;
    for i in 0..n {
        let one = at(ex, &v, i)?;
        ex.call_method(&list, "Добавить", &mut [Arg::Val(one)], true)
            .map_err(failed)?;
    }
    Ok((list, true))
}

fn parameter_value(ex: &mut Execution, v: Value) -> Result<Value, QueryError> {
    let (right, several) = right_of(ex, v)?;
    if !several {
        return Ok(right);
    }
    ex.call_method(&right, "ВыгрузитьЗначения", &mut [], true)
        .map_err(failed)
}

pub(super) fn apply(
    ex: &mut Execution,
    list: &Value,
    params: &[(String, Param)],
) -> Result<(), QueryError> {
    let Some((_, Param::Structure(props))) =
        params.iter().find(|(n, _)| n == "Отбор" || n == "Filter")
    else {
        return Ok(());
    };
    if props.is_empty() {
        return Ok(());
    }
    let mut filter = list.clone();
    for m in ["КомпоновщикНастроек", "ФиксированныеНастройки", "Отбор"]
    {
        filter = ex.get_member(&filter, m).map_err(failed)?;
    }
    let available = crate::items::list_fields(list).ok_or_else(|| {
        QueryError::Unobserved("the filter of the opening of a list without its fields".into())
    })?;
    let items = ex.get_member(&filter, "Элементы").map_err(failed)?;
    let comparison = |name: &str| {
        bsl_stdlib::api::system_enum_value("ВидСравненияКомпоновкиДанных", name)
            .ok_or_else(|| QueryError::Unobserved(format!("ВидСравненияКомпоновкиДанных.{name}")))
    };
    let (equal, in_list) = (comparison("Равно")?, comparison("ВСписке")?);
    let mut order: Vec<&(String, Param)> = props.iter().collect();
    order.sort_by_key(|(n, _)| n.to_lowercase());
    for (name, given) in order {
        let field = ex
            .construct_by_name(
                "ПолеКомпоновкиДанных",
                &mut [Arg::Val(Value::from(name.as_str()))],
            )
            .map_err(failed)?;
        let of_query = (available.params.iter())
            .find(|p| super::dlist::same_word(p, name))
            .filter(|_| !available.knows(name));
        if let Some(p) = of_query {
            let value = param(ex, given)?;
            let value = parameter_value(ex, value)?;
            let params = ex.get_member(list, "Параметры").map_err(failed)?;
            ex.call_method(
                &params,
                "УстановитьЗначениеПараметра",
                &mut [Arg::Val(Value::from(p.as_str())), Arg::Val(value)],
                false,
            )
            .map_err(failed)?;
            continue;
        }
        let filters = available
            .filters_by(name)
            .map_err(|e| failed(ex.call_error(e)))?;
        if !filters {
            continue;
        }
        let value = param(ex, given)?;
        let (right, several) = right_of(ex, value)?;
        let mut item = None;
        for i in 0..count(ex, &items)? {
            let own = at(ex, &items, i)?;
            if !is_of(ex, &own, "ЭлементОтбораКомпоновкиДанных")? {
                continue;
            }
            let left = ex.get_member(&own, "ЛевоеЗначение").map_err(failed)?;
            let how = ex.get_member(&own, "ВидСравнения").map_err(failed)?;
            if dcs_objects::field_path(&left)
                .is_some_and(|p| p.to_lowercase() == name.to_lowercase())
                && dcs_objects::enum_lexical(&how) == Some("Equal")
            {
                item = Some(own);
                break;
            }
        }
        let item = match item {
            Some(i) => i,
            None => {
                let ty = ex
                    .call_global(
                        "Тип",
                        &mut [Arg::Val(Value::from("ЭлементОтбораКомпоновкиДанных"))],
                    )
                    .map_err(failed)?;
                let new = ex
                    .call_method(&items, "Добавить", &mut [Arg::Val(ty)], true)
                    .map_err(failed)?;
                ex.set_member(&new, "ЛевоеЗначение", field)
                    .map_err(failed)?;
                new
            }
        };
        ex.set_member(&item, "Использование", Value::Bool(true))
            .map_err(failed)?;
        let how = if several { &in_list } else { &equal };
        ex.set_member(&item, "ВидСравнения", how.clone())
            .map_err(failed)?;
        ex.set_member(&item, "ПравоеЗначение", right)
            .map_err(failed)?;
    }
    Ok(())
}
