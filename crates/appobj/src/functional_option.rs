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
    if !parameter_uses(app, catalog, None) {
        return Err(refused("реквизит справочника без параметра функциональных опций").into());
    }
    admit_catalog(ex, app, catalog)?;
    let std_name = |attr: StdAttr| {
        app.model()
            .obj(catalog)
            .fields
            .iter()
            .any(|f| f.std == Some(attr))
            .then(|| attr.names().0)
    };
    let folder = std_name(StdAttr::IsFolder);
    let mark = std_name(StdAttr::DeletionMark);
    let selection = select(ex, app, catalog, SelectSpec::default())?;
    let (mut seen, mut any) = (false, false);
    while matches!(
        ex.call_method(&selection, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        seen = true;
        if let Some(name) = folder
            && matches!(ex.get_member(&selection, name)?, Value::Bool(true))
        {
            return Err(refused("без параметров: группа справочника").into());
        }
        if let Some(name) = mark
            && matches!(ex.get_member(&selection, name)?, Value::Bool(true))
        {
            return Err(refused("без параметров: элемент помечен на удаление").into());
        }
        match ex.get_member(&selection, &attribute)? {
            Value::Bool(b) => any |= b,
            _ => return Err(refused("реквизит не Булево").into()),
        }
    }
    if !seen {
        return Err(refused("без параметров: справочник пуст").into());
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
    let pairs = bsl_stdlib::structure_fields(given).filter(|_| plain);
    let Some([(key, value)]) = pairs.as_deref() else {
        return Err(refused("параметры функциональной опции").into());
    };
    if !parameter_uses(app, catalog, Some(key)) {
        return Err(refused("параметры функциональной опции").into());
    }
    let def = app.model().obj(catalog);
    let Some(r) = crate::values::refs::as_ref(value).filter(|r| r.obj == catalog) else {
        return Err(refused(&format!("параметр {key} не ссылка Catalog.{}", def.name)).into());
    };
    if r.is_empty() {
        return Ok(Value::Bool(false));
    }
    let Some(name) = boolean_attribute(app, catalog, field) else {
        return Err(refused("реквизит не Булево").into());
    };
    admit_catalog(ex, app, catalog)?;
    ex.get_member(value, &name).map_err(Into::into)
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
    if !matches!(
        def.behavior.periodicity,
        None | Some(Periodicity::Nonperiodical)
    ) || def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate)
    {
        return Err(refused("регистр периодический или подчинённый регистратору").into());
    }
    let Some(field) = def.fields.iter().find(|f| f.name == resource) else {
        return Err(refused("ресурс не найден").into());
    };
    let boolean = field.types.single() == Some(&TypeAtom::Bool);
    let params = register_parameters(app, reg)
        .ok_or_else(|| refused("параметр функциональных опций не на измерении"))?;
    let mut filter: Vec<(String, Value)> = Vec::new();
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
