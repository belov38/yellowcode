use crate::Application;
use crate::meta::arg_value;
use crate::read::field_index;
use crate::values::refs::as_ref;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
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

fn not_a_link(ex: &Execution, v: &Value) -> HostError {
    let type_ru = match v {
        Value::Undefined => return bad_param(String::new()),
        Value::String(_) => "Строка",
        Value::Number(_) => "Число",
        Value::Object(_)
            if bsl_stdlib::structure_fields(v).is_some() && !bsl_stdlib::is_fixed_structure(v) =>
        {
            "Структура"
        }
        _ => return refuse("не ссылка"),
    };
    if ex.lang() != Lang::Ru {
        return refuse("не ссылка");
    }
    bad_param(format!(
        " (Нельзя получить навигационную ссылку от значения типа {type_ru})"
    ))
}

fn navigation_link(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    let v = arg_value(ex, args, 0)?;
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
        return Err(not_a_link(ex, &v).into());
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
