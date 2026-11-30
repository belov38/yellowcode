use crate::Application;
use crate::recordset::text;
use bsl_prim::fold_name;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use md_model::MdKind;
use std::sync::Arc;

const GLOBAL: &str = "Глобальный контекст";
const SET: &str = "УстановитьБезопасныйРежимРазделенияДанных";
const GET: &str = "БезопасныйРежимРазделенияДанных";
const BAD_NAME: &str = "backend:IDS_ERR_BADSPRNAME";
const NOT_ACTIVE: &str = "backend:IDS_ERR_DSSAFENOTACTIVE";
const COND_CHANGE: &str = "backend:IDS_DATASEP_CANNOTCONDCHANGE";

fn refusal(what: &str) -> HostError {
    HostError::not_implemented(GLOBAL, what)
}

fn separator_name(app: &Application, name: &str) -> Option<String> {
    let folded = fold_name(name);
    app.model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
        .find(|o| fold_name(&o.name) == folded)
        .map(|o| o.name.clone())
}

fn with_arg(key: &'static str, arg: &str) -> HostError {
    let mut e = HostError::key(key);
    if let bsl_vm::MsgRef::Key(k) = &mut e.msg {
        k.args.push(arg.to_string());
    }
    e
}

fn name_arg(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<String> {
    let v = crate::meta::arg_value(ex, args, 0)?;
    let name = match &v {
        Value::String(s) => s.to_string_lossy(),
        other => ex.present(other)?.to_string_lossy(),
    };
    separator_name(app, &name).ok_or_else(|| with_arg(BAD_NAME, &name).into())
}

fn set(app: &Application, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let key = name_arg(app, ex, args)?;
    let enabled = match crate::meta::arg_value(ex, args, 1)? {
        Value::Bool(b) => b,
        Value::Number(n) => !n.is_zero(),
        Value::String(s) => match bsl_vm::ops::string_to_bool(s.units()) {
            Some(b) => b,
            None => return Err(refusal(&format!("{SET}: режим строкой")).into()),
        },
        _ => return Err(refusal(&format!("{SET}: тип режима")).into()),
    };
    if !ex.set_separation_safe_mode(&key, enabled)? {
        return Err(with_arg(NOT_ACTIVE, &key).into());
    }
    Ok(Value::Undefined)
}

fn get(app: &Application, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let key = name_arg(app, ex, args)?;
    Ok(Value::Bool(ex.separation_safe_mode(&key)))
}

pub(crate) fn guard_session_param(
    app: &Application,
    ex: &mut Execution,
    param: &str,
) -> CallResult<()> {
    let target = format!("SessionParameter.{param}");
    let folded = fold_name(&target);
    for ca in app
        .model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
    {
        let drives = ["DataSeparationValue", "DataSeparationUse"]
            .iter()
            .any(|p| text(ca, p).is_some_and(|t| fold_name(t) == folded));
        if drives && ex.separation_safe_mode(&ca.name) && !conditionally_off(app, ex, ca)? {
            return Err(refusal(&format!(
                "{SET}: запись параметра сеанса разделителя {} в безопасном режиме",
                ca.name
            ))
            .into());
        }
    }
    Ok(())
}

fn conditionally_off(
    app: &Application,
    ex: &mut Execution,
    ca: &md_model::MdObject,
) -> CallResult<bool> {
    let Some(cond) = text(ca, "ConditionalSeparation").and_then(|t| t.strip_prefix("Constant."))
    else {
        return Ok(false);
    };
    let model = app.model();
    let Some(obj) = model
        .objects
        .iter()
        .position(|o| {
            o.kind == crate::model::ObjKind::Constant && fold_name(&o.name) == fold_name(cond)
        })
        .and_then(|i| u32::try_from(i).ok())
        .map(crate::model::ObjId)
    else {
        return Ok(false);
    };
    Ok(matches!(
        crate::managers::constants::get(ex, app, obj)?,
        Value::Bool(false)
    ))
}

pub(crate) fn guard_conditional_constant(
    app: &Application,
    ex: &Execution,
    name: &str,
) -> CallResult<()> {
    let target = fold_name(&format!("Constant.{name}"));
    for ca in app
        .model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
    {
        let conditional = text(ca, "ConditionalSeparation").is_some_and(|t| fold_name(t) == target);
        if conditional && ex.separation_safe_mode(&ca.name) {
            let access = crate::rights::access_violation();
            let lang_text = |lang| {
                let inner = platform_catalog::messages::render_key(
                    COND_CHANGE,
                    std::slice::from_ref(&ca.name),
                    "",
                    lang,
                )
                .unwrap_or_default();
                let head = crate::errors::render(crate::errors::keys::DB_ACCESS, &[], lang);
                format!("{head} - '{inner}'")
            };
            let mut e = HostError::text(
                &lang_text(platform_catalog::messages::Lang::Ru),
                &lang_text(platform_catalog::messages::Lang::En),
            );
            e.categories = access.categories;
            return Err(e.into());
        }
    }
    Ok(())
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let a = app.clone();
    reg.global_fn(
        SET,
        "SetDataSeparationSafeMode",
        Arc::new(move |ex, args| set(&a, ex, args)),
    );
    let a = app.clone();
    reg.global_fn(
        GET,
        "DataSeparationSafeMode",
        Arc::new(move |ex, args| get(&a, ex, args)),
    );
}
