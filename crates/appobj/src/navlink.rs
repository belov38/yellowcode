use crate::Application;
use crate::meta::arg_value;
use crate::read::field_index;
use crate::values::refs::as_ref;
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, Registry, Value};
use platform_catalog::catalog;
use platform_catalog::messages::Lang;
use std::fmt::Write;
use std::sync::Arc;

fn refuse(what: &str) -> HostError {
    HostError::not_implemented("ПолучитьНавигационнуюСсылку", what)
}

fn bad_param(suffix: String) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec!["1".to_string()],
        suffix,
    });
    e
}

fn not_a_link(ex: &mut Execution, v: &Value) -> CallResult<HostError> {
    if matches!(v, Value::Undefined) {
        return Ok(bad_param(String::new()));
    }
    if ex.lang() != Lang::Ru {
        return Ok(refuse("не ссылка"));
    }
    let of_form = v.as_object().is_some_and(|o| {
        ex.runtime()
            .types()
            .catalog_type(HostObject::type_id(&**o))
            .is_some_and(|t| catalog().type_info(t).name_ru.starts_with("ДанныеФормы"))
    });
    let type_ru = if of_form {
        String::new()
    } else {
        let ty = ex.call_global("ТипЗнч", &mut [Arg::Val(v.clone())])?;
        ex.present(&ty)?.to_string_lossy()
    };
    Ok(bad_param(format!(
        " (Нельзя получить навигационную ссылку от значения типа {type_ru})"
    )))
}

fn metadata_link(
    app: &Application,
    ex: &mut Execution,
    v: &Value,
    p: crate::meta::MdPath,
) -> CallResult<Value> {
    use crate::meta::MdPath;
    use crate::model::ObjKind;
    use md_model::MdKind;
    let model = app.model();
    match p {
        MdPath::Object(id) => {
            let def = model.obj(id);
            if matches!(
                def.kind,
                ObjKind::Catalog
                    | ObjKind::Document
                    | ObjKind::InformationRegister
                    | ObjKind::AccumulationRegister
            ) {
                let link = format!("e1cib/list/{}.{}", def.kind.name(Lang::Ru), def.name);
                return Ok(Value::from(link.as_str()));
            }
            if matches!(def.kind, ObjKind::DataProcessor | ObjKind::Report) {
                let link = format!("e1cib/app/{}.{}", def.kind.name(Lang::Ru), def.name);
                return Ok(Value::from(link.as_str()));
            }
            return Err(refuse("объект метаданных").into());
        }
        MdPath::Other(i) => match model.config.objects.get(i) {
            Some(o) if o.kind == MdKind::CommonCommand => {
                let link = format!("e1cib/command/ОбщаяКоманда.{}", o.name);
                return Ok(Value::from(link.as_str()));
            }
            Some(o) if matches!(o.kind, MdKind::CommonForm | MdKind::Role) => {}
            _ => return Err(refuse("объект метаданных").into()),
        },
        MdPath::Subsystem(_)
        | MdPath::Field(..)
        | MdPath::Form(..)
        | MdPath::CommonModule(_)
        | MdPath::Configuration => {}
        _ => return Err(refuse("объект метаданных").into()),
    }
    if ex.lang() != Lang::Ru {
        return Err(refuse("объект метаданных").into());
    }
    let name = ex.call_method(v, "ПолноеИмя", &mut [], true)?;
    let name = ex.present(&name)?.to_string_lossy();
    Err(bad_param(format!(
        " (Нельзя получить навигационную ссылку на объект метаданных {name})"
    ))
    .into())
}

fn with_parameters(ex: &mut Execution, args: &[Arg], link: String) -> CallResult<Value> {
    let given = |i: usize| args.get(i).is_some_and(|a| !matches!(a, Arg::Omitted));
    let parameters = if given(2) {
        arg_value(ex, args, 2)?
    } else {
        Value::Undefined
    };
    if !matches!(parameters, Value::Undefined) {
        if !given(1) {
            if ex.lang() != Lang::Ru {
                return Err(refuse("не указано представление").into());
            }
            return Err(HostError::text(
                "Ошибка получения навигационной ссылки. Не указано представление навигационной ссылки.",
                "",
            )
            .into());
        }
        if bsl_stdlib::structure_fields(&parameters).is_none() {
            return Ok(Value::from(""));
        }
        let id = ex.construct_by_name("УникальныйИдентификатор", &mut [])?;
        let id = ex.present(&id)?.to_string_lossy();
        return Ok(Value::from(format!("{link}?extdata={id}").as_str()));
    }
    let variant = if given(1) && link.starts_with("e1cib/app/Отчет.") {
        arg_value(ex, args, 1)?
    } else {
        Value::Undefined
    };
    match variant {
        Value::Undefined => Ok(Value::from(link.as_str())),
        Value::String(s) if s.is_empty() => Ok(Value::from(link.as_str())),
        Value::String(s) if s.to_string_lossy().chars().all(char::is_alphanumeric) => Ok(
            Value::from(format!("{link}?vrn={}", s.to_string_lossy()).as_str()),
        ),
        _ => Err(refuse("вариант отчета с особыми знаками").into()),
    }
}

fn navigation_link(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    let v = arg_value(ex, args, 0)?;
    let v = if crate::objects::is_reference_object(&v) {
        ex.get_member(&v, "Ссылка")?
    } else {
        v
    };
    let Some(r) = as_ref(&v) else {
        if let Some(link) = crate::recordset::RecordKey::navigation_link(&v) {
            let link = link?;
            if args.len() < 2 {
                return Ok(Value::from(link.as_str()));
            }
            let name = match arg_value(ex, args, 1)? {
                Value::String(s) => s.to_string_lossy(),
                Value::Number(_) => return Err(crate::meta::type_mismatch(2).into()),
                _ => return Err(refuse("ключ записи: имя реквизита не строка").into()),
            };
            if name.is_empty() {
                return Ok(Value::from(link.as_str()));
            }
            let link = match link.split_once('?') {
                Some((path, query)) => format!("{path}.{name}?{query}"),
                None => format!("{link}.{name}"),
            };
            return Ok(Value::from(link.as_str()));
        }
        if let Some((crate::meta::MdKey::Path(p), of)) = crate::meta::key_with_app(&v) {
            let of = of.clone();
            let Value::String(link) = metadata_link(&of, ex, &v, p)? else {
                return Err(refuse("объект метаданных").into());
            };
            return with_parameters(ex, args, link.to_string_lossy());
        }
        return Err(not_a_link(ex, &v)?.into());
    };
    let model = app.model();
    let def = model.obj(r.obj);
    let mut link = format!("e1cib/data/{}.{}", def.kind.name(Lang::Ru), def.name);
    if args.len() > 1 {
        let Value::String(attr) = arg_value(ex, args, 1)? else {
            return Err(refuse("имя реквизита не строка").into());
        };
        let attr = attr.to_string_lossy();
        let i = field_index(def, &attr).ok_or_else(|| refuse(&format!("реквизит {attr}")))?;
        let name = def.fields.get(i).map_or(attr.as_str(), |f| f.name.as_str());
        link.push('.');
        link.push_str(name);
    }
    link.push_str("?ref=");
    for b in r.id.0 {
        let _ = write!(link, "{b:02x}");
    }
    Ok(Value::from(link.as_str()))
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let app = app.clone();
    reg.global_fn(
        "ПолучитьНавигационнуюСсылку",
        "GetURL",
        Arc::new(move |ex, args| navigation_link(&app, ex, args)),
    );
}
