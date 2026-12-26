use std::rc::Rc;

use bsl_vm::{Exception, Execution, Value};

use crate::data::{self, FormColl, FormStruct};
use crate::names::same;

pub(crate) const FILTER: &str = "Отбор";
const RECORDER: &str = "Регистратор";
const LINE: &str = "НомерСтроки";
const ACTIVE: &str = "Активность";
const PERIOD: &str = "Период";
const KIND: &str = "ВидДвижения";
const ITEM: [&str; 5] = [
    "Значение",
    "Использование",
    "ЗначениеС",
    "ЗначениеПо",
    "ВидСравнения",
];

pub(crate) fn to_form(
    ex: &mut Execution,
    set: &Value,
    given: bool,
) -> Result<Rc<FormColl>, Exception> {
    let table = ex.call_method(set, "Выгрузить", &mut [], true)?;
    let filter = ex.get_member(set, FILTER)?;
    let subordinate = ex.get_member(&filter, RECORDER).is_ok();
    let service = |n: &str| same(n, RECORDER) || same(n, LINE) || same(n, ACTIVE);
    let place = |n: &str| match () {
        () if same(n, RECORDER) => 0,
        () if same(n, ACTIVE) => 1,
        () if same(n, PERIOD) => 2,
        () if same(n, KIND) => 3,
        () => 4,
    };
    let keep = |n: &str| !same(n, LINE) && (subordinate || !service(n));
    let mut columns = data::table_columns(ex, &table)?;
    columns.retain(|(n, _)| keep(n));
    columns.sort_by_key(|(n, _)| place(n));
    let mut types = data::table_types(ex, &table)?;
    types.retain(|(n, _)| keep(n));

    let mut fields = Vec::new();
    let mut items = Vec::new();
    for (name, _) in &columns {
        let Ok(item) = ex.get_member(&filter, name) else {
            continue;
        };
        let ty = types.iter().find(|(n, _)| same(n, name)).map(|(_, t)| t);
        let empty = match ty {
            Some(t) => data::type_default(ex, t)?,
            None => Value::Undefined,
        };
        let used = ex.get_member(&item, "Использование")?;
        let set_here = matches!(used, Value::Bool(true));
        let value = if set_here {
            ex.get_member(&item, "Значение")?
        } else if matches!(empty, Value::Bool(_)) {
            empty.clone()
        } else {
            Value::Undefined
        };
        let comparison =
            bsl_stdlib::api::system_enum_value("ComparisonType", "Равно").unwrap_or_default();
        if given {
            let shown = if set_here {
                value.clone()
            } else {
                empty.clone()
            };
            items.push([
                used.clone(),
                Value::from(name.as_str()),
                comparison.clone(),
                shown,
                empty.clone(),
                empty.clone(),
            ]);
        }
        let values = [value, used, empty.clone(), empty, comparison];
        let one = data::new_struct(
            ITEM.iter().map(|n| n.to_string()).zip(values).collect(),
            None,
        );
        if let Some(t) = ty.and_then(bsl_stdlib::type_description_of) {
            one.type_fields(&["Значение", "ЗначениеС", "ЗначениеПо"], &t);
        }
        fields.push((name.clone(), Value::Object(one)));
    }
    let list = data::new_set(
        [
            "Использование",
            "Имя",
            "ВидСравнения",
            "Значение",
            "ЗначениеС",
            "ЗначениеПо",
        ]
        .iter()
        .map(|n| (n.to_string(), Value::Undefined))
        .collect(),
        fields,
    );
    for item in items {
        let row = list.add(None);
        for (n, v) in [
            "Использование",
            "Имя",
            "ВидСравнения",
            "Значение",
            "ЗначениеС",
            "ЗначениеПо",
        ]
        .iter()
        .zip(item)
        {
            row.put(n, v);
        }
    }

    let made = data::new_set(
        columns.clone(),
        vec![(FILTER.to_string(), Value::Object(list))],
    );
    made.set_column_types(types);
    made.mark_record_set(data::applied_name(ex, set).unwrap_or_default(), subordinate);
    let names: Vec<String> = columns.into_iter().map(|(n, _)| n).collect();
    let records = match &table {
        Value::Object(o) => data::rows_of(ex, o)?,
        _ => return Err(internal(ex)),
    };
    for (k, r) in records.iter().enumerate() {
        let row = made.add(None);
        for n in &names {
            let v = ex.get_member(r, n)?;
            row.put(n, v);
        }
        row.set_source_line(k as i64 + 1);
    }
    made.set_changes(false, if made.len() > 0 { 0 } else { -1 });
    Ok(made)
}

fn internal(ex: &mut Execution) -> Exception {
    ex.error(bsl_vm::HostError::not_implemented(
        "ДанныеФормыСтруктураСКоллекцией",
        "набор записей",
    ))
}

pub(crate) fn filter_of(c: &FormColl) -> Option<Rc<FormColl>> {
    let v = c.member(FILTER)?;
    let Value::Object(o) = v else { return None };
    o.as_any().downcast_ref::<FormColl>()?.shared()
}

pub(crate) fn item_of(filter: &FormColl, name: &str) -> Option<Value> {
    filter.member(name)
}

pub(crate) fn from_form(ex: &mut Execution, c: &FormColl) -> Result<Value, Exception> {
    let applied = c.record_set().unwrap_or_default();
    let Some((class, name)) = applied.split_once('.') else {
        return Err(internal(ex));
    };
    let all = match class {
        "РегистрСведенийНаборЗаписей" => "РегистрыСведений",
        "РегистрНакопленияНаборЗаписей" => "РегистрыНакопления",
        "РегистрБухгалтерииНаборЗаписей" => "РегистрыБухгалтерии",
        "РегистрРасчетаНаборЗаписей" => "РегистрыРасчета",
        _ => return Err(internal(ex)),
    };
    let managers = ex.global_property(all)?;
    let manager = ex.get_member(&managers, name)?;
    let set = ex.call_method(&manager, "СоздатьНаборЗаписей", &mut [], true)?;
    if let Some(filter) = filter_of(c) {
        let target = ex.get_member(&set, FILTER)?;
        for (field, item) in filter.members() {
            let used = ex.get_member(&item, "Использование")?;
            let value = ex.get_member(&item, "Значение")?;
            if matches!(value, Value::Undefined) && !matches!(used, Value::Bool(true)) {
                continue;
            }
            let to = ex.get_member(&target, &field)?;
            ex.set_member(&to, "Значение", value)?;
            ex.set_member(&to, "Использование", used)?;
        }
    }
    for (k, row) in c.rows().iter().enumerate() {
        let r = ex.call_method(&set, "Добавить", &mut [], true)?;
        for (n, v) in row.values() {
            ex.set_member(&r, &n, v)?;
        }
        row.set_source_line(k as i64 + 1);
    }
    Ok(set)
}

pub(crate) fn fill(ex: &mut Execution, v: &Value, target: &FormColl) -> Result<bool, Exception> {
    if data::applied_name(ex, v) != target.record_set() {
        return Ok(false);
    }
    let made = to_form(ex, v, true)?;
    target.take(&made);
    Ok(true)
}

pub(crate) fn data_of(v: &Value) -> Option<&FormColl> {
    v.as_object()?
        .as_any()
        .downcast_ref::<FormColl>()
        .filter(|c| c.record_set().is_some())
}

pub(crate) fn field(item: &Value, name: &str) -> Value {
    item.as_object()
        .and_then(|o| o.as_any().downcast_ref::<FormStruct>())
        .and_then(|s| s.field(name))
        .unwrap_or_default()
}
