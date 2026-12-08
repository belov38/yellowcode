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

pub(crate) struct Found {
    pub(crate) target: Value,
    pub(crate) data: Value,
    pub(crate) meta: Value,
    pub(crate) from_list: Option<usize>,
}

fn can_hold(t: &crate::model::TypeSet, obj: ObjId, kind: ObjKind) -> bool {
    use crate::model::TypeAtom;
    t.atoms.iter().any(|a| match a {
        TypeAtom::Ref(o) => *o == obj,
        TypeAtom::AnyRef(None) => true,
        TypeAtom::AnyRef(Some(k)) => *k == kind,
        _ => false,
    })
}

fn meta_value(app: &Application, ex: &mut Execution, obj: ObjId) -> CallResult<Value> {
    let cx = app
        .md_ctx()
        .ok_or_else(|| refuse("УдалитьОбъекты", "метаданные без контекста"))?;
    Ok(crate::meta::value_of(
        &cx,
        ex,
        crate::meta::MdKey::Path(MdPath::Object(obj)),
    ))
}

pub(crate) fn references(
    app: &Arc<Application>,
    ex: &mut Execution,
    targets: &[crate::values::refs::RefValue],
    values: &[Value],
) -> CallResult<Vec<Found>> {
    const F: &str = "УдалитьОбъекты";
    let model = app.model();
    let wanted: Vec<(ObjId, ObjKind)> = {
        let mut w: Vec<(ObjId, ObjKind)> = Vec::new();
        for t in targets {
            if !w.iter().any(|(o, _)| *o == t.obj) {
                w.push((t.obj, model.obj(t.obj).kind));
            }
        }
        w
    };
    let holds = |t: &crate::model::TypeSet| wanted.iter().any(|(o, k)| can_hold(t, *o, *k));
    let list = ex.construct_by_name("Массив", &mut [])?;
    for v in values {
        ex.call_method(&list, "Добавить", &mut [Arg::Val(v.clone())], false)?;
    }
    let mut found: Vec<Found> = Vec::new();
    let mut subordinate: Vec<(String, String)> = Vec::new();
    for def in &model.objects {
        ex.charge(1)?;
        let table = format!("{}.{}", def.kind.name(Lang::Ru), def.name);
        if def.common.iter().any(|f| holds(&f.types)) {
            return Err(refuse(F, &format!("ссылка в общем реквизите ({table})")).into());
        }
        if MARKED_KINDS.contains(&def.kind) {
            let mut sources: Vec<(String, &crate::model::FieldDef)> = def
                .fields
                .iter()
                .filter(|f| f.std != Some(crate::model::StdAttr::Ref))
                .map(|f| (table.clone(), f))
                .collect();
            for tab in &def.tabular {
                for f in tab.fields.iter().filter(|f| {
                    !matches!(
                        f.std,
                        Some(crate::model::StdAttr::Ref | crate::model::StdAttr::LineNumber)
                    )
                }) {
                    sources.push((format!("{table}.{}", tab.name), f));
                }
            }
            for (from, f) in sources {
                if !holds(&f.types) {
                    continue;
                }
                let text = format!(
                    "ВЫБРАТЬ РАЗЛИЧНЫЕ Т.Ссылка КАК Данные, Т.{0} КАК Ссылка ИЗ {from} КАК Т ГДЕ Т.{0} В (&П0)",
                    f.name
                );
                let res = crate::regread::delete_objects_query(
                    ex,
                    &text,
                    vec![("П0".to_string(), list.clone())],
                )?;
                let sel = ex.call_method(&res, "Выбрать", &mut [], true)?;
                while matches!(
                    ex.call_method(&sel, "Следующий", &mut [], true)?,
                    Value::Bool(true)
                ) {
                    let target = ex.get_member(&sel, "Ссылка")?;
                    let data = ex.get_member(&sel, "Данные")?;
                    let same = |a: &Value, b: &Value| {
                        crate::values::refs::as_ref(a) == crate::values::refs::as_ref(b)
                    };
                    if found
                        .iter()
                        .any(|x| same(&x.target, &target) && same(&x.data, &data))
                    {
                        continue;
                    }
                    let from_list = values.iter().position(|v| same(v, &data));
                    let meta = meta_value(app, ex, def.id)?;
                    found.push(Found {
                        target,
                        data,
                        meta,
                        from_list,
                    });
                }
            }
            continue;
        }
        let independent = def.kind == ObjKind::InformationRegister
            && !def
                .fields
                .iter()
                .any(|f| f.std == Some(crate::model::StdAttr::Recorder));
        if independent && def.fields.iter().any(|f| holds(&f.types)) {
            if !def.common.is_empty() {
                return Err(
                    refuse(F, &format!("ключ записи с общими реквизитами ({table})")).into(),
                );
            }
            let keys: Vec<String> = def
                .fields
                .iter()
                .filter(|f| {
                    f.std == Some(crate::model::StdAttr::Period)
                        || (f.std.is_none() && f.role == crate::model::FieldRole::Dimension)
                })
                .map(|f| f.name.clone())
                .collect();
            let select: String = keys
                .iter()
                .enumerate()
                .map(|(i, k)| format!("Т.{k} КАК К{i}, "))
                .collect();
            for f in def.fields.iter().filter(|f| holds(&f.types)) {
                let text = format!(
                    "ВЫБРАТЬ РАЗЛИЧНЫЕ {select}Т.{0} КАК Ссылка ИЗ {table} КАК Т ГДЕ Т.{0} В (&П0)",
                    f.name
                );
                let res = crate::regread::delete_objects_query(
                    ex,
                    &text,
                    vec![("П0".to_string(), list.clone())],
                )?;
                let sel = ex.call_method(&res, "Выбрать", &mut [], true)?;
                while matches!(
                    ex.call_method(&sel, "Следующий", &mut [], true)?,
                    Value::Bool(true)
                ) {
                    let target = ex.get_member(&sel, "Ссылка")?;
                    let mut fields = Vec::with_capacity(keys.len());
                    for (i, k) in keys.iter().enumerate() {
                        fields.push((k.clone(), ex.get_member(&sel, &format!("К{i}"))?));
                    }
                    let structure = bsl_stdlib::new_structure(
                        fields
                            .iter()
                            .map(|(k, v)| (k.as_str(), v.clone()))
                            .collect(),
                    );
                    let data =
                        crate::recordset::create_key(ex, app, def.id, &[Arg::Val(structure)])?;
                    let meta = meta_value(app, ex, def.id)?;
                    found.push(Found {
                        target,
                        data,
                        meta,
                        from_list: None,
                    });
                }
            }
            continue;
        }
        let recorder = def
            .fields
            .iter()
            .any(|f| f.std == Some(crate::model::StdAttr::Recorder));
        if recorder
            && matches!(
                def.kind,
                ObjKind::InformationRegister | ObjKind::AccumulationRegister
            )
        {
            for f in def
                .fields
                .iter()
                .filter(|f| f.std != Some(crate::model::StdAttr::Recorder) && holds(&f.types))
            {
                subordinate.push((table.clone(), f.name.clone()));
            }
            continue;
        }
        let what = match def.kind {
            ObjKind::Constant => def.value.as_ref().is_some_and(|f| holds(&f.types)),
            ObjKind::InformationRegister
            | ObjKind::AccumulationRegister
            | ObjKind::AccountingRegister
            | ObjKind::CalculationRegister
            | ObjKind::Sequence => def.fields.iter().any(|f| holds(&f.types)),
            _ => false,
        };
        if !what {
            continue;
        }
        let fields: Vec<&str> = match def.kind {
            ObjKind::Constant => vec!["Значение"],
            _ => def
                .fields
                .iter()
                .filter(|f| holds(&f.types))
                .map(|f| f.name.as_str())
                .collect(),
        };
        for name in fields {
            let text = format!("ВЫБРАТЬ ПЕРВЫЕ 1 1 КАК А ИЗ {table} КАК Т ГДЕ Т.{name} В (&П0)");
            let res = crate::regread::delete_objects_query(
                ex,
                &text,
                vec![("П0".to_string(), list.clone())],
            )?;
            if matches!(
                ex.call_method(&res, "Пустой", &mut [], true)?,
                Value::Bool(false)
            ) {
                return Err(refuse(F, &format!("ссылка в данных {table}")).into());
            }
        }
    }
    for (table, name) in subordinate {
        let text = format!(
            "ВЫБРАТЬ РАЗЛИЧНЫЕ Т.Регистратор КАК Регистратор, Т.{name} КАК Ссылка ИЗ {table} КАК Т ГДЕ Т.{name} В (&П0)"
        );
        let res = crate::regread::delete_objects_query(
            ex,
            &text,
            vec![("П0".to_string(), list.clone())],
        )?;
        let sel = ex.call_method(&res, "Выбрать", &mut [], true)?;
        while matches!(
            ex.call_method(&sel, "Следующий", &mut [], true)?,
            Value::Bool(true)
        ) {
            let target = crate::values::refs::as_ref(&ex.get_member(&sel, "Ссылка")?);
            let by = crate::values::refs::as_ref(&ex.get_member(&sel, "Регистратор")?);
            let covered = found.iter().any(|x| {
                crate::values::refs::as_ref(&x.target) == target
                    && crate::values::refs::as_ref(&x.data) == by
            });
            if !covered {
                return Err(refuse(F, &format!("ссылка в данных {table}")).into());
            }
        }
    }
    Ok(found)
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
