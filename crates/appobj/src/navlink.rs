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

fn navigation_link(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    let v = arg_value(ex, args, 0)?;
    let r = as_ref(&v).ok_or_else(|| refuse("не ссылка"))?;
    if r.is_empty() {
        return Err(refuse("пустая ссылка").into());
    }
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
