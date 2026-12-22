use crate::Application;
use crate::managers::constants;
use crate::meta::arg_value;
use crate::model::{FieldRole, InfoRegWriteMode, ObjId, ObjKind, Periodicity, StdAttr, TypeAtom};
use crate::rights::{DataRead, data_read};
use crate::select::{SelectSpec, select};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use bsl_prim::fold_name;
use bsl_vm::{Arg, CallResult, Category, CategorySet, Execution, HostError, Registry, Value};
use md_model::{MdKind, MdObject, Value as MdValue};
use std::sync::Arc;

fn refused(what: &str) -> HostError {
    HostError::not_implemented(
        "Глобальный контекст",
        &format!("ПолучитьФункциональнуюОпцию: {what}"),
    )
}

fn not_found() -> HostError {
    let mut e = HostError::text(
        "Функциональная опция не найдена",
        "The functional option is not found",
    );
    e.categories = Some(CategorySet::of(&[Category::OtherError]));
    e
}

fn by_separation(
    app: &Application,
    ex: &mut Execution,
    option: &MdObject,
) -> CallResult<Option<Value>> {
    use crate::separation_mode::{conditionally_off, session_param_of};
    let Some(storage) = constant_of(app, option)
        .or_else(|| register_of(app, option).map(|(r, _)| r))
        .or_else(|| attribute_of(app, option).map(|(c, _)| c))
    else {
        return Ok(None);
    };
    let separators: Vec<ibschema::values::Uuid16> = app
        .model()
        .storage_of(storage)
        .and_then(|st| app.store().storage().try_table(st.main))
        .map(|ti| ti.separators.iter().map(|s| s.common_attribute).collect())
        .unwrap_or_default();
    if separators.is_empty() {
        return Ok(None);
    }
    if app.options().area().is_some() {
        return Ok(None);
    }
    let Some(arc) = app.arc() else {
        return Ok(None);
    };
    let mut unused_independent = false;
    for (id, ca) in crate::fo_version::separators_of_configuration(app) {
        if !separators.contains(&id)
            || crate::recordset::text(&ca, "SeparatedDataUse") != Some("Independently")
        {
            continue;
        }
        if conditionally_off(app, ex, &ca)? {
            continue;
        }
        let Some(param) = session_param_of(&ca, "DataSeparationUse") else {
            return Ok(None);
        };
        let used = matches!(
            crate::session::read_session_param(&arc, ex, &param)?,
            Some(Value::Bool(true))
        );
        if !used {
            unused_independent = true;
        }
    }
    if !unused_independent {
        return Ok(None);
    }
    let boolean = if let Some(c) = constant_of(app, option) {
        is_boolean(app, c)
    } else if let Some((reg, resource)) = register_of(app, option) {
        app.model()
            .obj(reg)
            .fields
            .iter()
            .find(|f| f.name == resource)
            .is_some_and(|f| f.types.single() == Some(&TypeAtom::Bool))
    } else if let Some((catalog, field)) = attribute_of(app, option) {
        boolean_attribute(app, catalog, field).is_some()
    } else {
        false
    };
    if boolean {
        Ok(Some(Value::Bool(true)))
    } else {
        Err(refused("хранилище с неиспользуемым разделителем, опция не Булево").into())
    }
}

fn constant_of(app: &Application, option: &MdObject) -> Option<ObjId> {
    let Some(MdValue::Ref(place)) = option.prop("Location") else {
        return None;
    };
    let model = app.model();
    let target = place.id.and_then(|id| model.by_uuid(id)).or_else(|| {
        let (word, name) = place.name.split_once('.')?;
        model.find(ObjKind::from_word(word)?, name)
    })?;
    (model.obj(target).kind == ObjKind::Constant).then_some(target)
}

fn functional_option(app: &Application, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let Value::String(name) = arg_value(ex, args, 0)? else {
        return Err(refused("имя не строка").into());
    };
    let name = fold_name(&name.to_string_lossy());
    let option = app
        .model()
        .config
        .of_kind(MdKind::FunctionalOption)
        .find(|o| fold_name(&o.name) == name)
        .ok_or_else(not_found)?;
    let mut parameters = matches!(args.get(1), Some(Arg::Val(_) | Arg::Place(_)));
    call_ctx(ex).ok_or_else(outside_call)?;
    if let Some(v) = by_separation(app, ex, option)? {
        return Ok(v);
    }
    if parameters && constant_of(app, option).is_some() {
        let given = arg_value(ex, args, 1)?;
        let is = |name: &str| {
            platform_catalog::catalog()
                .find_type(name)
                .is_some_and(|t| given.type_id() == bsl_vm::TypeId::of_catalog(t))
        };
        if matches!(given, Value::Number(_)) || is("ФиксированнаяСтруктура") || is("Соответствие")
        {
            return Err(bsl_stdlib::bind::type_mismatch(2).into());
        }
        if !is("Структура") && !matches!(given, Value::Undefined) {
            return Err(refused("параметры функциональной опции").into());
        }
        parameters = false;
    }
    if let Some((reg, resource)) = register_of(app, option) {
        let given = if parameters {
            Some(arg_value(ex, args, 1)?)
        } else {
            None
        };
        return register_value(app, ex, reg, &resource, given);
    }
    if parameters {
        let Some((catalog, field)) = attribute_of(app, option) else {
            return Err(refused("параметры функциональной опции").into());
        };
        let given = arg_value(ex, args, 1)?;
        return attribute_value(app, ex, catalog, field, &given);
    }
    if let Some(constant) = constant_of(app, option) {
        let privileged_get = matches!(option.prop("PrivilegedGetMode"), Some(MdValue::Bool(true)));
        return match constant_value(ex, app, constant, privileged_get)? {
            Value::Undefined if is_boolean(app, constant) => Ok(Value::Bool(false)),
            Value::Undefined => Err(refused("константа без строки не Булево").into()),
            value => Ok(value),
        };
    }
    if let Some((catalog, field)) = attribute_of(app, option) {
        return any_element(app, ex, catalog, field);
    }
    Err(refused("хранение не в константе").into())
}

fn constant_value(
    ex: &mut Execution,
    app: &Application,
    constant: ObjId,
    privileged_get: bool,
) -> CallResult<Value> {
    if data_read(ex, app, app.model().obj(constant).md)? == DataRead::Allowed {
        return constants::get(ex, app, constant);
    }
    if !privileged_get {
        return Err(refused("константа без права Чтение без привилегированного получения").into());
    }
    if ex.effective_flags().safe_mode {
        return Err(refused("привилегированное получение в безопасном режиме").into());
    }
    constants::read_value(ex, app, constant, true)
}

fn admit_catalog(ex: &mut Execution, app: &Application, catalog: ObjId) -> CallResult<()> {
    if data_read(ex, app, app.model().obj(catalog).md)? == DataRead::Denied {
        return Err(refused("реквизит справочника без права Чтение").into());
    }
    Ok(())
}

fn parameter_uses(app: &Application, catalog: ObjId, key: Option<&str>) -> bool {
    let model = app.model();
    model
        .config
        .of_kind(MdKind::FunctionalOptionsParameter)
        .filter(|p| key.is_none_or(|key| fold_name(&p.name) == fold_name(key)))
        .any(|p| match p.prop("Use") {
            Some(MdValue::RefList(list)) => list.iter().any(|r| {
                r.id.and_then(|id| model.by_uuid(id)).or_else(|| {
                    let (word, name) = r.name.split_once('.')?;
                    model.find(ObjKind::from_word(word)?, name)
                }) == Some(catalog)
            }),
            _ => false,
        })
}

fn boolean_attribute(app: &Application, catalog: ObjId, field: usize) -> Option<String> {
    app.model()
        .obj(catalog)
        .fields
        .get(field)
        .filter(|f| f.types.single() == Some(&TypeAtom::Bool))
        .map(|f| f.name.clone())
}

fn any_element(
    app: &Application,
    ex: &mut Execution,
    catalog: ObjId,
    field: usize,
) -> CallResult<Value> {
    let Some(attribute) = boolean_attribute(app, catalog, field) else {
        return Err(refused("реквизит не Булево").into());
    };
    admit_catalog(ex, app, catalog)?;
    let selection = select(ex, app, catalog, SelectSpec::default())?;
    let mut any = false;
    while matches!(
        ex.call_method(&selection, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        any |= matches!(ex.get_member(&selection, &attribute)?, Value::Bool(true));
    }
    Ok(Value::Bool(any))
}

fn attribute_of(app: &Application, option: &MdObject) -> Option<(ObjId, usize)> {
    let Some(MdValue::Ref(place)) = option.prop("Location") else {
        return None;
    };
    let words: Vec<&str> = place.name.split('.').collect();
    let [word, object, "Attribute", attribute] = words.as_slice() else {
        return None;
    };
    let model = app.model();
    let catalog = model.find(ObjKind::from_word(word)?, object)?;
    let def = model.obj(catalog);
    if def.kind != ObjKind::Catalog {
        return None;
    }
    let field = def.fields.iter().position(|f| {
        f.std.is_none()
            && match (place.id, f.md) {
                (Some(id), Some(md)) => id == md,
                _ => fold_name(&f.name) == fold_name(attribute),
            }
    })?;
    Some((catalog, field))
}

fn attribute_value(
    app: &Application,
    ex: &mut Execution,
    catalog: ObjId,
    field: usize,
    given: &Value,
) -> CallResult<Value> {
    let plain = platform_catalog::catalog()
        .find_type("Структура")
        .is_some_and(|t| given.type_id() == bsl_vm::TypeId::of_catalog(t));
    let Some(pairs) = bsl_stdlib::structure_fields(given).filter(|_| plain) else {
        return Err(refused("параметры функциональной опции").into());
    };
    let chosen = pairs.into_iter().find(|(key, value)| {
        crate::values::refs::as_ref(value).is_some() && parameter_uses(app, catalog, Some(key))
    });
    let Some((_, value)) = chosen else {
        return any_element(app, ex, catalog, field);
    };
    let Some(r) = crate::values::refs::as_ref(&value) else {
        return any_element(app, ex, catalog, field);
    };
    if r.is_empty() || r.obj != catalog {
        return Ok(Value::Bool(false));
    }
    let Some(name) = app
        .model()
        .obj(catalog)
        .fields
        .get(field)
        .map(|f| f.name.clone())
    else {
        return Err(refused("реквизит не найден").into());
    };
    admit_catalog(ex, app, catalog)?;
    ex.get_member(&value, &name).map_err(Into::into)
}

fn register_of(app: &Application, option: &MdObject) -> Option<(ObjId, String)> {
    let Some(MdValue::Ref(place)) = option.prop("Location") else {
        return None;
    };
    let words: Vec<&str> = place.name.split('.').collect();
    let [word, register, "Resource", resource] = words.as_slice() else {
        return None;
    };
    let model = app.model();
    let reg = model.find(ObjKind::from_word(word)?, register)?;
    let def = model.obj(reg);
    if def.kind != ObjKind::InformationRegister {
        return None;
    }
    let field = def.fields.iter().find(|f| {
        f.role == FieldRole::Resource
            && match (place.id, f.md) {
                (Some(id), Some(md)) => id == md,
                _ => fold_name(&f.name) == fold_name(resource),
            }
    })?;
    Some((reg, field.name.clone()))
}

fn register_parameters(app: &Application, reg: ObjId) -> Option<Vec<(String, String)>> {
    let model = app.model();
    let def = model.obj(reg);
    let mut out = Vec::new();
    for p in model.config.of_kind(MdKind::FunctionalOptionsParameter) {
        let Some(MdValue::RefList(list)) = p.prop("Use") else {
            continue;
        };
        for r in list {
            let words: Vec<&str> = r.name.split('.').collect();
            let names_reg = match words.as_slice() {
                [kind, name, ..] => {
                    ObjKind::from_word(kind).and_then(|k| model.find(k, name)) == Some(reg)
                }
                _ => false,
            };
            if !names_reg {
                continue;
            }
            let [_, _, "Dimension", dim] = words.as_slice() else {
                return None;
            };
            let field = def
                .fields
                .iter()
                .find(|f| f.role == FieldRole::Dimension && fold_name(&f.name) == fold_name(dim))?;
            out.push((fold_name(&p.name), field.name.clone()));
        }
    }
    Some(out)
}

fn register_value(
    app: &Application,
    ex: &mut Execution,
    reg: ObjId,
    resource: &str,
    given: Option<Value>,
) -> CallResult<Value> {
    let model = app.model();
    let def = model.obj(reg);
    if def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate) {
        return Err(refused("регистр подчинённый регистратору").into());
    }
    let periodic = !matches!(
        def.behavior.periodicity,
        None | Some(Periodicity::Nonperiodical)
    );
    let Some(field) = def.fields.iter().find(|f| f.name == resource) else {
        return Err(refused("ресурс не найден").into());
    };
    let boolean = field.types.single() == Some(&TypeAtom::Bool);
    let params = register_parameters(app, reg)
        .ok_or_else(|| refused("параметр функциональных опций не на измерении"))?;
    let mut filter: Vec<(String, Value)> = Vec::new();
    let mut bound = None;
    match given {
        None | Some(Value::Undefined) => {}
        Some(v) => {
            let is = |name: &str| {
                platform_catalog::catalog()
                    .find_type(name)
                    .is_some_and(|t| v.type_id() == bsl_vm::TypeId::of_catalog(t))
            };
            if is("ФиксированнаяСтруктура") {
                return Err(bsl_stdlib::bind::type_mismatch(2).into());
            }
            if !is("Структура") {
                return Err(refused("параметры функциональной опции").into());
            }
            for (key, value) in bsl_stdlib::structure_fields(&v).unwrap_or_default() {
                if let Some((_, dim)) = params.iter().find(|(p, _)| *p == fold_name(&key)) {
                    filter.push((dim.clone(), value));
                } else if periodic
                    && !is_option_parameter(app, &key)
                    && ["период", "period"].contains(&fold_name(&key).as_str())
                {
                    bound = slice_bound(&value)?;
                }
            }
        }
    }
    if !boolean {
        let dims: Vec<&str> = def
            .fields
            .iter()
            .filter(|f| f.role == FieldRole::Dimension)
            .map(|f| f.name.as_str())
            .collect();
        if !dims
            .iter()
            .all(|d| filter.iter().any(|(f, _)| fold_name(f) == fold_name(d)))
        {
            return Err(refused("не заданы все параметры функциональной опции не Булево").into());
        }
    }
    if data_read(ex, app, def.md)? == DataRead::Denied {
        return Err(refused("регистр без права Чтение").into());
    }
    if periodic {
        return slice_value(app, ex, reg, resource, &filter, bound.as_ref());
    }
    let selection = select(ex, app, reg, SelectSpec::default())?;
    let mut any = false;
    while matches!(
        ex.call_method(&selection, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut matches = true;
        for (dim, value) in &filter {
            let got = ex.get_member(&selection, dim)?;
            if !bsl_vm::ops::equal(&got, value) {
                matches = false;
                break;
            }
        }
        if !matches {
            continue;
        }
        if !boolean {
            return Ok(ex.get_member(&selection, resource)?);
        }
        match ex.get_member(&selection, resource)? {
            Value::Bool(b) => any |= b,
            _ => return Err(refused("ресурс не Булево").into()),
        }
    }
    Ok(Value::Bool(any))
}

fn slice_bound(value: &Value) -> CallResult<Option<Value>> {
    match value {
        Value::Undefined => Ok(None),
        Value::Date(d) if *d == bsl_prim::BslDate::EMPTY => Ok(None),
        Value::Date(_) => Ok(Some(value.clone())),
        _ => Err(refused("период среза в параметрах, не дата").into()),
    }
}

fn slice_value(
    app: &Application,
    ex: &mut Execution,
    reg: ObjId,
    resource: &str,
    filter: &[(String, Value)],
    bound: Option<&Value>,
) -> CallResult<Value> {
    let model = app.model();
    let def = model.obj(reg);
    let dims: Vec<String> = def
        .fields
        .iter()
        .filter(|f| f.role == FieldRole::Dimension)
        .map(|f| f.name.clone())
        .collect();
    let period = def
        .fields
        .iter()
        .find(|f| f.std == Some(StdAttr::Period))
        .map(|f| f.name.clone())
        .ok_or_else(|| refused("регистр без периода"))?;
    let exact = dims
        .iter()
        .all(|d| filter.iter().any(|(f, _)| fold_name(f) == fold_name(d)));
    let all_records = !exact && app.modules().compat() < bsl_prim::CompatMode::Version(8, 3, 13);
    let mut last: Vec<(Vec<Value>, Value, Value)> = Vec::new();
    let mut any = false;
    let selection = select(ex, app, reg, SelectSpec::default())?;
    while matches!(
        ex.call_method(&selection, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut matches = true;
        for (dim, value) in filter {
            let got = ex.get_member(&selection, dim)?;
            if !bsl_vm::ops::equal(&got, value) {
                matches = false;
                break;
            }
        }
        if !matches {
            continue;
        }
        let at = ex.get_member(&selection, &period)?;
        if let Some(bound) = bound
            && bsl_vm::ops::compare(ex, bsl_vm::ops::CmpOp::Gt, &at, bound)?
        {
            continue;
        }
        let value = ex.get_member(&selection, resource)?;
        if all_records {
            match value {
                Value::Bool(b) => any |= b,
                _ => return Err(refused("ресурс не Булево").into()),
            }
            continue;
        }
        let key: Vec<Value> = dims
            .iter()
            .map(|d| ex.get_member(&selection, d))
            .collect::<Result<_, _>>()?;
        let known = last
            .iter()
            .position(|(k, _, _)| k.iter().zip(&key).all(|(a, b)| bsl_vm::ops::equal(a, b)));
        match known {
            Some(i) => {
                let later = match last.get(i) {
                    Some((_, before, _)) => {
                        bsl_vm::ops::compare(ex, bsl_vm::ops::CmpOp::Gt, &at, before)?
                    }
                    None => false,
                };
                if later && let Some(entry) = last.get_mut(i) {
                    entry.1 = at;
                    entry.2 = value;
                }
            }
            None => last.push((key, at, value)),
        }
    }
    if all_records {
        return Ok(Value::Bool(any));
    }
    if exact {
        return Ok(last
            .into_iter()
            .next()
            .map_or(Value::Bool(false), |(_, _, v)| v));
    }
    let mut any = false;
    for (_, _, value) in last {
        match value {
            Value::Bool(b) => any |= b,
            _ => return Err(refused("ресурс не Булево").into()),
        }
    }
    Ok(Value::Bool(any))
}

fn is_option_parameter(app: &Application, name: &str) -> bool {
    let folded = fold_name(name);
    app.model()
        .config
        .of_kind(MdKind::FunctionalOptionsParameter)
        .any(|p| fold_name(&p.name) == folded)
}

fn is_boolean(app: &Application, constant: ObjId) -> bool {
    app.model()
        .obj(constant)
        .value
        .as_ref()
        .is_some_and(|field| field.types.single() == Some(&TypeAtom::Bool))
}

pub(crate) fn unchecked_fields(
    app: &Application,
    ex: &mut Execution,
    obj: ObjId,
    fields: &[usize],
) -> CallResult<Vec<usize>> {
    let model = app.model();
    let def = model.obj(obj);
    let Some(md) = model.config.object(def.md) else {
        return Ok(Vec::new());
    };
    let prefix = format!("{}.{}.Attribute.", md.kind.as_str(), md.name);
    let mut out = Vec::new();
    for &i in fields {
        let Some(f) = def.fields.get(i).filter(|f| f.std.is_none()) else {
            continue;
        };
        let covering: Vec<&MdObject> = model
            .config
            .of_kind(MdKind::FunctionalOption)
            .filter(|o| match o.prop("Content") {
                Some(MdValue::RefList(r)) => r.iter().any(|x| match (x.id, f.md) {
                    (Some(id), Some(m)) => id == m,
                    _ => x
                        .name
                        .strip_prefix(&prefix)
                        .is_some_and(|a| fold_name(a) == fold_name(&f.name)),
                }),
                _ => false,
            })
            .collect();
        if covering.is_empty() {
            continue;
        }
        let mut all_off = true;
        for o in covering {
            if constant_of(app, o).is_none() {
                all_off = false;
                break;
            }
            let v = functional_option(app, ex, &mut [Arg::Val(Value::from(o.name.as_str()))])?;
            if !matches!(v, Value::Bool(false)) {
                all_off = false;
                break;
            }
        }
        if all_off {
            out.push(i);
        }
    }
    Ok(out)
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let app = app.clone();
    reg.global_fn(
        "ПолучитьФункциональнуюОпцию",
        "GetFunctionalOption",
        Arc::new(move |ex, args| functional_option(&app, ex, args)),
    );
}
