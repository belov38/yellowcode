use crate::Application;
use crate::meta::{arg_value, key_of, type_mismatch};
use crate::model::MdPath;
use crate::read_budget;
use crate::session::call_ctx;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use platform_catalog::messages::Lang;
use platform_catalog::{TypeIdx, catalog};
use std::sync::Arc;

const LEVEL: &str = "УровеньЖурналаРегистрации";
const MODE: &str = "РежимТранзакцииЗаписиЖурналаРегистрации";

fn levels_of(code: u32) -> Option<&'static [&'static str]> {
    Some(match code {
        0 => &["Note", "Information", "Warning", "Error"],
        1 => &["Information", "Warning", "Error"],
        2 => &["Warning", "Error"],
        3 => &["Error"],
        100 => &[],
        _ => return None,
    })
}

fn refusal(function: &str, what: &str) -> HostError {
    HostError::not_implemented("Глобальный контекст", &format!("{function}: {what}"))
}

fn enum_type(name: &str) -> Option<TypeIdx> {
    catalog().find_type(name)
}

fn enum_name(v: &Value, name: &str) -> Option<&'static str> {
    let e = bsl_stdlib::enums::as_enum_value(v)?;
    (Some(e.type_idx()) == enum_type(name)).then(|| e.name_en())
}

fn usage(app: &Application, ex: &mut Execution) -> CallResult<Value> {
    const NAME: &str = "ПолучитьИспользованиеЖурналаРегистрации";
    let code = app
        .options()
        .event_log_level
        .ok_or_else(|| refusal(NAME, "настройки журнала базы не прочитаны"))?;
    let names = levels_of(code).ok_or_else(|| refusal(NAME, &format!("уровень {code}")))?;
    let t = enum_type(LEVEL).ok_or_else(|| refusal(NAME, LEVEL))?;
    let items = names
        .iter()
        .map(|n| bsl_stdlib::enums::enum_value(t, n).ok_or_else(|| refusal(NAME, n)))
        .collect::<Result<Vec<Value>, HostError>>()?;
    read_budget::reserve(ex, 256)?;
    Ok(bsl_stdlib::new_array(items))
}

fn level(v: &Value) -> Option<evlog::Level> {
    Some(match v {
        Value::Undefined => evlog::Level::Note,
        _ => match enum_name(v, LEVEL)? {
            "Information" => evlog::Level::Information,
            "Error" => evlog::Level::Error,
            "Warning" => evlog::Level::Warning,
            "Note" => evlog::Level::Note,
            _ => return None,
        },
    })
}

fn metadata(app: &Application, v: &Value) -> Result<evlog::Meta, HostError> {
    const NAME: &str = "ЗаписьЖурналаРегистрации";
    if matches!(v, Value::Undefined) {
        return Ok(evlog::Meta::None);
    }
    match key_of(v) {
        Some(crate::meta::MdKey::Path(MdPath::Object(obj))) => {
            let def = app.model().obj(obj);
            Ok(evlog::Meta::One(evlog::MetaRef {
                uuid: def.md,
                name: format!("{}.{}", def.kind.name(Lang::Ru), def.name),
            }))
        }
        _ => Err(refusal(NAME, "объект метаданных не объект конфигурации")),
    }
}

fn event_name(ex: &mut Execution, v: &Value) -> CallResult<String> {
    const NAME: &str = "ЗаписьЖурналаРегистрации";
    let name = match v {
        Value::String(s) => s.to_string_lossy(),
        Value::Undefined | Value::Null => return Err(crate::select::value_mismatch(1).into()),
        Value::Number(_) | Value::Bool(_) | Value::Object(_) => ex.present(v)?.to_string_lossy(),
        _ => return Err(refusal(NAME, "имя события этого типа").into()),
    };
    if name.chars().all(char::is_whitespace) {
        return Err(crate::select::value_mismatch(1).into());
    }
    if name.contains("_$") && name.contains("$_") {
        return Err(refusal(NAME, "имя системного события").into());
    }
    Ok(name)
}

fn write_event(app: &Application, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    let name = arg_value(ex, args, 0)?;
    let event = event_name(ex, &name)?;
    let level = level(&arg_value(ex, args, 1)?).ok_or_else(|| type_mismatch(2))?;
    let metadata = metadata(app, &arg_value(ex, args, 2)?)?;
    let value = arg_value(ex, args, 3)?;
    let data = crate::event_log_read::data_node(app, &value)?;
    let data_presentation = if crate::values::refs::as_ref(&value).is_some() {
        ex.present(&value)?.to_string_lossy()
    } else {
        String::new()
    };
    let comment = match arg_value(ex, args, 4)? {
        Value::Undefined => String::new(),
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(type_mismatch(5).into()),
    };
    let mode = arg_value(ex, args, 5)?;
    let transactional = match enum_name(&mode, MODE) {
        _ if matches!(mode, Value::Undefined) => false,
        Some("Transactional") => true,
        Some(_) => false,
        None => return Err(type_mismatch(6).into()),
    };
    let token = if transactional {
        crate::txn::CallTxn::of_call(ex).and_then(|t| t.event_token())
    } else {
        None
    };
    let text = [&event, &comment, &data_presentation]
        .iter()
        .fold(1024u64, |n, s| {
            n.saturating_add((s.len() as u64).saturating_mul(2))
        });
    read_budget::reserve(ex, text)?;
    let e = new_event(app, ex, level, event)?;
    app.event_sink().write(evlog::Event {
        comment,
        metadata,
        data,
        data_presentation,
        txn: token,
        ..e
    });
    Ok(Value::Undefined)
}

pub(crate) fn new_event(
    app: &Application,
    ex: &mut Execution,
    level: evlog::Level,
    event: String,
) -> CallResult<evlog::Event> {
    let time = match ex.call_global("ТекущаяДата", &mut [])? {
        Value::Date(d) => d,
        _ => ex.env().now_utc(),
    };
    let (user, number, computer, app_name) = match call_ctx(ex) {
        Some(c) => {
            let u = c.sess.user();
            let user = Some(if u.no_users {
                evlog::UserRef::nobody()
            } else {
                evlog::UserRef {
                    uuid: u.uuid,
                    name: u.name.clone(),
                }
            });
            let app_name = crate::log_events::app_name(c.sess.app());
            (
                user,
                c.sess.number(),
                c.sess.computer().to_string(),
                app_name,
            )
        }
        None => (None, 0, String::new(), ""),
    };
    Ok(evlog::Event {
        time,
        level,
        status: evlog::TxStatus::None,
        txn: None,
        user,
        computer,
        app: app_name.to_string(),
        connection: number,
        session: number,
        event,
        comment: String::new(),
        metadata: evlog::Meta::None,
        data: evlog::data::undefined(),
        data_presentation: String::new(),
        server: app.options().server_name.clone(),
        main_port: 0,
        aux_port: 0,
        separators: Vec::new(),
    })
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let on_usage = app.clone();
    reg.global_fn(
        "ПолучитьИспользованиеЖурналаРегистрации",
        "GetEventLogUsing",
        Arc::new(move |ex, _| usage(&on_usage, ex)),
    );
    let on_write = app.clone();
    reg.global_fn(
        "ЗаписьЖурналаРегистрации",
        "WriteLogEvent",
        Arc::new(move |ex, args| write_event(&on_write, ex, args)),
    );
}

pub(crate) fn data_event(
    ex: &mut Execution,
    app: &Application,
    event: &str,
    obj: crate::model::ObjId,
    data: Option<Value>,
    presentation: Option<String>,
) -> CallResult<()> {
    let def = app.model().obj(obj);
    let metadata = evlog::Meta::One(evlog::MetaRef {
        uuid: def.md,
        name: format!("{}.{}", def.kind.name(Lang::Ru), def.name),
    });
    let (node, presentation) = match &data {
        Some(v) => (
            crate::event_log_read::data_node(app, v)?,
            match presentation {
                Some(p) => p,
                None => ex.present(v)?.to_string_lossy(),
            },
        ),
        None => (evlog::data::undefined(), String::new()),
    };
    let token = crate::txn::CallTxn::of_call(ex).and_then(|t| t.log_token());
    let e = new_event(app, ex, evlog::Level::Information, event.to_string())?;
    app.event_sink().write(evlog::Event {
        metadata,
        data: node,
        data_presentation: presentation,
        txn: token,
        ..e
    });
    Ok(())
}

pub(crate) fn records_written(
    ex: &mut Execution,
    app: &Application,
    reg: crate::model::ObjId,
    recorder: Option<crate::values::refs::RefValue>,
) -> CallResult<()> {
    let data = match recorder {
        Some(r) => Some(crate::values::refs::ref_value(app, r)?),
        None => None,
    };
    data_event(ex, app, "_$Data$_.Update", reg, data, Some(String::new()))
}

pub(crate) fn job_written(
    ex: &mut Execution,
    app: &Application,
    md: crate::model::Uuid16,
    name: &str,
    event: &str,
    description: &str,
) -> CallResult<()> {
    let metadata = evlog::Meta::One(evlog::MetaRef {
        uuid: md,
        name: format!("ScheduledJob.{name}"),
    });
    let node = crate::event_log_read::data_node(app, &Value::from(description))?;
    let token = crate::txn::CallTxn::of_call(ex).and_then(|t| t.log_token());
    let e = new_event(app, ex, evlog::Level::Information, event.to_string())?;
    app.event_sink().write(evlog::Event {
        metadata,
        data: node,
        data_presentation: format!("{name}:{description}"),
        txn: token,
        ..e
    });
    Ok(())
}

pub(crate) fn object_written(
    ex: &mut Execution,
    app: &Application,
    obj: crate::model::ObjId,
    r: Option<crate::values::refs::RefValue>,
    presentation: String,
    is_new: bool,
    op: Option<crate::write_hooks::DocWrite>,
) -> CallResult<()> {
    use crate::write_hooks::DocWrite;
    let data = match r {
        Some(r) => Some(crate::values::refs::ref_value(app, r)?),
        None => None,
    };
    let written = if is_new {
        "_$Data$_.New"
    } else {
        "_$Data$_.Update"
    };
    let names: &[&str] = match op {
        None | Some(DocWrite::Write) => &[written],
        Some(DocWrite::Post) => &[written, "_$Data$_.Post"],
        Some(DocWrite::Unpost | DocWrite::Mark(true)) => &["_$Data$_.Update", "_$Data$_.Unpost"],
        Some(DocWrite::Mark(false)) => &["_$Data$_.Update"],
    };
    for name in names {
        data_event(ex, app, name, obj, data.clone(), Some(presentation.clone()))?;
    }
    Ok(())
}

pub(crate) fn server_started(app: &Application, time: bsl_prim::BslDate, host: &str) {
    app.event_sink().write(evlog::Event {
        time,
        level: evlog::Level::Information,
        status: evlog::TxStatus::None,
        txn: None,
        user: None,
        computer: host.to_string(),
        app: "BackgroundJob".to_string(),
        connection: 0,
        session: 4,
        event: "_$Session$_.Start".to_string(),
        comment: String::new(),
        metadata: evlog::Meta::None,
        data: evlog::data::undefined(),
        data_presentation: String::new(),
        server: host.to_string(),
        main_port: 0,
        aux_port: 0,
        separators: Vec::new(),
    });
}

pub(crate) fn client_error(
    app: &Application,
    time: bsl_prim::BslDate,
    host: &str,
    session: u32,
    comment: &str,
) {
    app.event_sink().write(evlog::Event {
        time,
        level: evlog::Level::Error,
        status: evlog::TxStatus::None,
        txn: None,
        user: None,
        computer: host.to_string(),
        app: "1CV8C".to_string(),
        connection: 0,
        session,
        event: "_$PerformError$_".to_string(),
        comment: comment.to_string(),
        metadata: evlog::Meta::None,
        data: evlog::data::undefined(),
        data_presentation: String::new(),
        server: host.to_string(),
        main_port: 0,
        aux_port: 0,
        separators: Vec::new(),
    });
}
