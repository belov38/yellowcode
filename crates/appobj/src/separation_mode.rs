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

pub(crate) fn conditionally_off(
    app: &Application,
    ex: &mut Execution,
    ca: &md_model::MdObject,
) -> CallResult<bool> {
    let Some(cond) =
        named_prop(ca, "ConditionalSeparation").and_then(|t| t.strip_prefix("Constant."))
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

pub(crate) fn condition_is_off(
    app: &Application,
    ex: &mut Execution,
    ca: &md_model::MdObject,
) -> CallResult<bool> {
    let Some(cond) =
        named_prop(ca, "ConditionalSeparation").and_then(|t| t.strip_prefix("Constant."))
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
        crate::managers::constants::read_value(
            ex,
            app,
            obj,
            crate::managers::constants::Reader::Service,
        )?,
        Value::Bool(false)
    ))
}

pub(crate) fn guard_separation_on(app: &Application, name: &str, value: &Value) -> CallResult<()> {
    if matches!(value, Value::Bool(false))
        || app
            .users()
            .is_none_or(|users| users.cards().next().is_none())
    {
        return Ok(());
    }
    let target = fold_name(&format!("Constant.{name}"));
    let condition = app
        .model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
        .any(|ca| named_prop(ca, "ConditionalSeparation").is_some_and(|t| fold_name(t) == target));
    if condition {
        return Err(HostError::not_implemented(
            "Константа",
            &format!("{name}: включение разделения данных в базе с пользователями"),
        )
        .into());
    }
    Ok(())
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogSeparator {
    pub uuid: crate::model::Uuid16,
    pub name: String,
    pub usage: (crate::model::Uuid16, String),
    pub value: (crate::model::Uuid16, String),
}

pub(crate) fn session_param_of(ca: &md_model::MdObject, prop: &str) -> Option<String> {
    named_prop(ca, prop)?
        .strip_prefix("SessionParameter.")
        .map(str::to_owned)
}

fn named_prop<'a>(ca: &'a md_model::MdObject, prop: &str) -> Option<&'a str> {
    match ca.prop(prop) {
        Some(md_model::Value::Text(t)) => Some(t.as_str()),
        Some(md_model::Value::Ref(r)) => Some(r.name.as_str()),
        _ => None,
    }
}

pub fn separators_conditionally_off(
    app: &Application,
    ex: &mut Execution,
) -> Result<Vec<LogSeparator>, String> {
    let model = app.model();
    let config = &model.config;
    let param = |name: &str| {
        config
            .objects
            .iter()
            .find(|o| o.kind == MdKind::SessionParameter && fold_name(&o.name) == fold_name(name))
    };
    let param_type = |name: &str| {
        model
            .session_params
            .iter()
            .find(|p| fold_name(&p.name) == fold_name(name))
            .and_then(|p| p.types.single().cloned())
    };
    let mut out = Vec::new();
    for ca in config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
    {
        let name = &ca.name;
        let Some(cond) =
            named_prop(ca, "ConditionalSeparation").and_then(|t| t.strip_prefix("Constant."))
        else {
            return Err(format!(
                "the separator {name} without a conditional separation"
            ));
        };
        let (Some(usage), Some(value)) = (
            session_param_of(ca, "DataSeparationUse"),
            session_param_of(ca, "DataSeparationValue"),
        ) else {
            return Err(format!(
                "the separator {name} without the session parameters of its use and value"
            ));
        };
        if param_type(&usage) != Some(crate::model::TypeAtom::Bool)
            || param_type(&value) != Some(crate::model::TypeAtom::Number)
        {
            return Err(format!(
                "the separator {name}: a value of a type other than a number"
            ));
        }
        let (Some(usage_md), Some(value_md)) = (param(&usage), param(&value)) else {
            return Err(format!("the separator {name}: its session parameters"));
        };
        let Some(obj) = model
            .objects
            .iter()
            .position(|o| {
                o.kind == crate::model::ObjKind::Constant && fold_name(&o.name) == fold_name(cond)
            })
            .and_then(|i| u32::try_from(i).ok())
            .map(crate::model::ObjId)
        else {
            return Err(format!(
                "the separator {name}: the constant {cond} of its condition"
            ));
        };
        match crate::managers::constants::read_value(
            ex,
            app,
            obj,
            crate::managers::constants::Reader::Service,
        ) {
            Ok(Value::Bool(false)) => {}
            Ok(Value::Bool(true)) => {
                return Err(format!(
                    "the data separation by {name} is on (the constant {cond} is Истина)"
                ));
            }
            Ok(_) => {
                return Err(format!(
                    "the constant {cond} of the separator {name}: not a boolean"
                ));
            }
            Err(_) => {
                return Err(format!(
                    "the constant {cond} of the separator {name} does not read"
                ));
            }
        }
        out.push(LogSeparator {
            uuid: ca.id,
            name: name.clone(),
            usage: (usage_md.id, usage_md.name.clone()),
            value: (value_md.id, value_md.name.clone()),
        });
    }
    Ok(out)
}

pub(crate) fn drives_separator(app: &Application, param: &str) -> bool {
    app.model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute)
        .filter(|o| text(o, "DataSeparation") == Some("Separate"))
        .any(|ca| {
            ["DataSeparationUse", "DataSeparationValue"]
                .iter()
                .any(|p| session_param_of(ca, p).is_some_and(|n| fold_name(&n) == fold_name(param)))
        })
}
