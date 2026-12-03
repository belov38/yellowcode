use crate::Application;
use crate::meta::arg_value;
use crate::model::{MdPath, ObjId, ObjKind};
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use platform_catalog::messages::Lang;
use std::collections::HashSet;
use std::sync::Arc;

const MARKED_KINDS: [ObjKind; 8] = [
    ObjKind::Catalog,
    ObjKind::Document,
    ObjKind::ChartOfCharacteristicTypes,
    ObjKind::ChartOfAccounts,
    ObjKind::ChartOfCalculationTypes,
    ObjKind::ExchangePlan,
    ObjKind::BusinessProcess,
    ObjKind::Task,
];

const COLUMNS: [&str; 3] = ["Ссылка", "Данные", "Метаданные"];

fn refuse(function: &str, what: &str) -> HostError {
    HostError::not_implemented("Глобальный контекст", &format!("{function}: {what}"))
}

fn absent(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<bool> {
    Ok(matches!(arg_value(ex, args, i)?, Value::Undefined))
}

fn find_by_ref(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const F: &str = "НайтиПоСсылкам";
    let list = arg_value(ex, args, 0)?;
    if matches!(list, Value::Undefined) {
        return Err(crate::meta::type_mismatch(1).into());
    }
    let Some(items) = bsl_stdlib::array_items(&list) else {
        return Err(refuse(F, "список ссылок не массив").into());
    };
    for item in &items {
        if matches!(item, Value::Undefined) {
            return Err(crate::select::value_mismatch(1).into());
        }
    }
    if let Some(item) = items.first() {
        let what = if crate::values::refs::as_ref(item).is_some() {
            "поиск ссылок"
        } else {
            "элемент списка не ссылка"
        };
        return Err(refuse(F, what).into());
    }
    for i in 1..4 {
        if !absent(ex, args, i)? {
            return Err(refuse(F, &format!("параметр номер {}", i + 1)).into());
        }
    }
    let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
    let cols = ex.get_member(&table, "Колонки")?;
    for name in COLUMNS {
        ex.call_method(&cols, "Добавить", &mut [Arg::Val(Value::from(name))], false)?;
    }
    Ok(table)
}

fn listed_objects(app: &Application, list: &Value, what: &str) -> Result<Vec<ObjId>, HostError> {
    const F: &str = "НайтиПомеченныеНаУдаление";
    let items =
        bsl_stdlib::array_items(list).ok_or_else(|| refuse(F, &format!("{what} не массив")))?;
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        let path = match item {
            Value::String(s) => app.model().find_full_name(&s.to_string_lossy()),
            v => match crate::meta::key_of(v) {
                Some(crate::meta::MdKey::Path(p)) => Some(p),
                _ => return Err(refuse(F, &format!("{what}: элемент не объект метаданных"))),
            },
        };
        match path {
            Some(MdPath::Object(obj)) => out.push(obj),
            _ => return Err(refuse(F, &format!("{what}: не объект метаданных"))),
        }
    }
    Ok(out)
}

fn find_marked(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    const F: &str = "НайтиПомеченныеНаУдаление";
    if !absent(ex, args, 0)? {
        return Err(refuse(F, "область поиска").into());
    }
    let include = arg_value(ex, args, 1)?;
    let exclude = arg_value(ex, args, 2)?;
    let (include, exclude) = if matches!(exclude, Value::Undefined) {
        (None, HashSet::new())
    } else {
        let include = match include {
            Value::Undefined => None,
            v => Some(listed_objects(app, &v, "включаемые объекты")?),
        };
        let exclude: HashSet<ObjId> = listed_objects(app, &exclude, "исключаемые объекты")?
            .into_iter()
            .collect();
        (include, exclude)
    };
    let model = app.model();
    let mut objects: Vec<ObjId> = Vec::new();
    for kind in MARKED_KINDS {
        for def in model.of_kind(kind) {
            let wanted = include.as_ref().is_none_or(|l| l.contains(&def.id));
            if wanted && !exclude.contains(&def.id) {
                objects.push(def.id);
            }
        }
    }
    let result = ex.construct_by_name("Массив", &mut [])?;
    for obj in objects {
        let def = model.obj(obj);
        let text = format!(
            "ВЫБРАТЬ Т.Ссылка КАК Ссылка ИЗ {}.{} КАК Т ГДЕ Т.ПометкаУдаления",
            def.kind.name(Lang::Ru),
            def.name
        );
        let res = crate::regread::find_marked_query(ex, &text)?;
        let sel = ex.call_method(&res, "Выбрать", &mut [], true)?;
        while matches!(
            ex.call_method(&sel, "Следующий", &mut [], true)?,
            Value::Bool(true)
        ) {
            let r = ex.get_member(&sel, "Ссылка")?;
            ex.call_method(&result, "Добавить", &mut [Arg::Val(r)], false)?;
        }
    }
    Ok(result)
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    reg.global_fn("НайтиПоСсылкам", "FindByRef", Arc::new(find_by_ref));
    let app = app.clone();
    reg.global_fn(
        "НайтиПомеченныеНаУдаление",
        "FindMarkedForDeletion",
        Arc::new(move |ex, args| find_marked(&app, ex, args)),
    );
}
