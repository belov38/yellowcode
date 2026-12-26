use crate::Application;
use crate::exclusive::LiveSessionRecord;
use crate::session::{AppKind, ClientConnectionSpeed, call_ctx};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::{any::Any, rc::Rc, sync::Arc};

struct SessionInfo {
    ty: TypeIdx,
    record: LiveSessionRecord,
}

impl HostObject for SessionInfo {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, member: MemberId) -> CallResult<Value> {
        let property = catalog()
            .types()
            .get(usize::from(self.ty.0))
            .and_then(|t| t.properties.get(member.0 as usize));
        match property.map(|p| p.name_en.as_str()) {
            Some("SessionStarted") => session_started_of(ex, self.record.started_at),
            Some("SessionNumber" | "ConnectionNumber") => Ok(Value::Number(
                bsl_prim::Number::from_i64(i64::from(self.record.number)),
            )),
            Some("ComputerName")
                if matches!(
                    self.record.app,
                    AppKind::HttpService | AppKind::ThinClient | AppKind::BackgroundJob
                ) =>
            {
                Ok(Value::from(""))
            }
            Some("User") if self.record.user.no_users => {
                let users = ex.global_property("ПользователиИнформационнойБазы")?;
                Ok(ex.call_method(&users, "ТекущийПользователь", &mut [], true)?)
            }
            Some("ApplicationName") => match self.record.app {
                AppKind::HttpService => Ok(Value::from("HTTPServiceConnection")),
                AppKind::BackgroundJob => Ok(Value::from("BackgroundJob")),
                AppKind::ThinClient => Ok(Value::from("1CV8C")),
                AppKind::Cli => Err(HostError::not_implemented(
                    "InfoBaseSession",
                    "ApplicationName (CLI)",
                )
                .into()),
            },
            _ => Err(HostError::not_implemented(
                "InfoBaseSession",
                property.map_or("?", |p| p.name_en.as_str()),
            )
            .into()),
        }
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
            .raw()
            .into())
    }
    fn call(&self, _: &mut Execution, member: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match crate::meta::member_name(catalog(), self.ty, member) {
            Some((true, _, "GetBackgroundJob")) => background_job(&self.record),
            other => Err(HostError::not_implemented(
                "InfoBaseSession",
                other.map_or("?", |(_, _, en)| en),
            )
            .into()),
        }
    }
}

fn background_job(record: &LiveSessionRecord) -> CallResult<Value> {
    match record.app {
        AppKind::HttpService | AppKind::ThinClient => Ok(Value::Undefined),
        AppKind::BackgroundJob => match record.job.as_ref() {
            Some(r) => crate::bgjobs::object::job_value(r),
            None => Err(HostError::not_implemented("InfoBaseSession", "GetBackgroundJob").into()),
        },
        AppKind::Cli => {
            Err(HostError::not_implemented("InfoBaseSession", "GetBackgroundJob (CLI)").into())
        }
    }
}

fn number(ex: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let context = call_ctx(ex).ok_or_else(outside_call)?;
    Ok(Value::Number(bsl_prim::Number::from_i64(i64::from(
        context.sess.number(),
    ))))
}

pub(crate) fn outside_call() -> HostError {
    HostError::text(
        "internal: session information outside of a call",
        "internal: session information outside of a call",
    )
}

fn run_mode(ex: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    match call_ctx(ex).ok_or_else(outside_call)?.sess.app() {
        AppKind::HttpService | AppKind::BackgroundJob => Ok(Value::Undefined),
        AppKind::Cli => Err(HostError::not_implemented(
            "Глобальный контекст",
            "ТекущийРежимЗапуска (CLI)",
        )
        .into()),
        AppKind::ThinClient => {
            bsl_stdlib::api::system_enum_value("ClientRunMode", "ManagedApplication").ok_or_else(
                || HostError::not_implemented("Глобальный контекст", "ТекущийРежимЗапуска").into(),
            )
        }
    }
}

fn client_connection_speed(ex: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let sess = &call_ctx(ex).ok_or_else(outside_call)?.sess;
    let value = match sess.app() {
        AppKind::HttpService | AppKind::BackgroundJob => "Normal",
        AppKind::ThinClient => match sess.client_speed {
            ClientConnectionSpeed::Normal => "Normal",
            ClientConnectionSpeed::Low => "Low",
            ClientConnectionSpeed::Unknown => return Ok(Value::Undefined),
        },
        AppKind::Cli => return Err(refused_speed("ПолучитьСкоростьКлиентскогоСоединения (CLI)")),
    };
    bsl_stdlib::api::system_enum_value("ClientConnectionSpeed", value)
        .ok_or_else(|| refused_speed("ПолучитьСкоростьКлиентскогоСоединения"))
}

fn refused_speed(what: &str) -> bsl_vm::CallError {
    HostError::not_implemented("Глобальный контекст", what).into()
}

fn session_started_of(ex: &mut Execution, started: bsl_prim::BslDate) -> CallResult<Value> {
    if started == bsl_prim::BslDate::EMPTY {
        return Err(HostError::not_implemented(
            "InfoBaseSession",
            "SessionStarted (момент начала сеанса не задан)",
        )
        .into());
    }
    Ok(Value::Date(local_time(started, local_offset(ex)?)))
}

pub(crate) fn local_offset(ex: &mut Execution) -> CallResult<i64> {
    let (Value::Date(local), Value::Date(utc)) = (
        ex.call_global("ТекущаяДата", &mut [])?,
        ex.call_global("ТекущаяУниверсальнаяДата", &mut [])?,
    ) else {
        return Err(HostError::text("internal: ТекущаяДата", "internal: CurrentDate").into());
    };
    Ok(local.whole_seconds() - utc.whole_seconds())
}

pub(crate) fn local_time(utc: bsl_prim::BslDate, offset: i64) -> bsl_prim::BslDate {
    utc.trunc_seconds()
        .add_seconds(&bsl_prim::Number::from_i64(offset))
}

fn refused(name: &str, what: &str) -> HostError {
    HostError::not_implemented("Глобальный контекст", &format!("{name} ({what})"))
}

fn set_safe_mode_disabled(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const NAME: &str = "УстановитьОтключениеБезопасногоРежима";
    let value = match args.first() {
        None | Some(Arg::Omitted) => return Err(refused(NAME, "без параметра").into()),
        Some(Arg::Val(v)) => v.clone(),
        Some(Arg::Place(p)) => p.get(ex)?,
    };
    let Value::Bool(disabled) = value else {
        return Err(refused(NAME, "параметр не Булево").into());
    };
    let sess = &mut call_ctx(ex).ok_or_else(outside_call)?.sess;
    let was = std::mem::replace(&mut sess.safe_mode_disabled, disabled);
    if was && !disabled {
        crate::events::flag_taken_back(ex)?;
    }
    Ok(Value::Undefined)
}

fn get_safe_mode_disabled(ex: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let flag = call_ctx(ex)
        .ok_or_else(outside_call)?
        .sess
        .safe_mode_disabled;
    Ok(Value::Bool(flag && !ex.effective_flags().safe_mode))
}

fn external_resources_mode(ex: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let code = match ex
        .env()
        .ib_regional_settings()
        .as_ref()
        .and_then(|s| s.values.get("LocaleCode"))
    {
        Some(bsl_vm::SharedValue::String(code)) => String::from_utf16_lossy(code),
        _ => ex.env().ib_locale().to_string(),
    };
    Ok(Value::from(external_mode_of(&code)))
}

fn external_mode_of(code: &str) -> &'static str {
    let mut parts = code.split(['_', '-']);
    let language = parts.next().unwrap_or_default();
    let country = parts.next().unwrap_or_default();
    if language.eq_ignore_ascii_case("uk") || country.eq_ignore_ascii_case("UA") {
        "A"
    } else {
        "D"
    }
}

pub(crate) fn register(app: &Application, reg: &mut Registry) {
    reg.global_fn("ТекущийРежимЗапуска", "CurrentRunMode", Arc::new(run_mode));
    reg.global_fn(
        "ПолучитьРежимВнешнихРесурсов",
        "GetExternalResourcesMode",
        Arc::new(external_resources_mode),
    );
    reg.global_fn(
        "ПолучитьСкоростьКлиентскогоСоединения",
        "GetClientConnectionSpeed",
        Arc::new(client_connection_speed),
    );
    reg.global_fn(
        "УстановитьОтключениеБезопасногоРежима",
        "SetSafeModeDisabled",
        Arc::new(set_safe_mode_disabled),
    );
    reg.global_fn(
        "ПолучитьОтключениеБезопасногоРежима",
        "GetSafeModeDisabled",
        Arc::new(get_safe_mode_disabled),
    );
    let connection_string = app.options().connection_string.clone();
    reg.global_fn(
        "СтрокаСоединенияИнформационнойБазы",
        "InfoBaseConnectionString",
        Arc::new(move |_, _| match &connection_string {
            Some(text) => Ok(Value::from(text.as_str())),
            None => Err(HostError::not_implemented(
                "Глобальный контекст",
                "СтрокаСоединенияИнформационнойБазы",
            )
            .into()),
        }),
    );
    reg.global_fn(
        "ПредставлениеПриложения",
        "ApplicationPresentation",
        Arc::new(|ex, args| {
            let v = bsl_stdlib::bind::arg_value(ex, args.first())?;
            let Value::String(name) = &v else {
                return Err(bsl_stdlib::bind::type_mismatch(1).into());
            };
            Ok(
                crate::event_log_read::app_presentation(&name.to_string_lossy())
                    .map_or(v.clone(), Value::from),
            )
        }),
    );
    reg.global_fn(
        "НомерСеансаИнформационнойБазы",
        "InfoBaseSessionNumber",
        Arc::new(number),
    );
    reg.global_fn(
        "НомерСоединенияИнформационнойБазы",
        "InfoBaseConnectionNumber",
        Arc::new(number),
    );
    let Some(ty) = catalog().find_type("InfoBaseSession") else {
        return;
    };
    let app_ref = app.me();
    reg.global_fn(
        "ПолучитьСеансыИнформационнойБазы",
        "GetInfoBaseSessions",
        Arc::new(move |ex, _| {
            let privileged = ex.effective_flags().privileged;
            let ctx = call_ctx(ex).ok_or_else(outside_call)?;
            let user = ctx.sess.user();
            if !user.no_users && !privileged {
                let app = app_ref.upgrade().ok_or_else(|| {
                    refused("ПолучитьСеансыИнформационнойБазы", "приложение недоступно")
                })?;
                let has = |name: &str| {
                    md_model::parts::Right::from_name(name).is_some_and(|r| {
                        app.has_right(user, crate::RightTarget::Configuration, crate::Right(r))
                    })
                };
                match (has("ActiveUsers"), has("Administration")) {
                    (true, true) => {}
                    (false, _) => return Err(crate::users::access_denied().into()),
                    (true, false) => {
                        return Err(refused(
                            "ПолучитьСеансыИнформационнойБазы",
                            "сеанс с правом АктивныеПользователи без Администрирования",
                        )
                        .into());
                    }
                }
            }
            if ctx.sess.presence.is_none() {
                return Err(refused(
                    "ПолучитьСеансыИнформационнойБазы",
                    "сеанс без учёта в приложении",
                )
                .into());
            }
            let Some(records) = app_ref.upgrade().map(|a| a.live_session_records()) else {
                return Err(
                    refused("ПолучитьСеансыИнформационнойБазы", "приложение недоступно").into(),
                );
            };
            let items = records
                .into_iter()
                .map(|record| Value::Object(Rc::new(SessionInfo { ty, record })))
                .collect();
            Ok(bsl_stdlib::new_array(items))
        }),
    );
    reg.global_fn(
        "ПолучитьТекущийСеансИнформационнойБазы",
        "GetCurrentInfoBaseSession",
        Arc::new(move |ex, _| {
            let sess = &call_ctx(ex).ok_or_else(outside_call)?.sess;
            let record = LiveSessionRecord {
                number: sess.number(),
                app: sess.app(),
                user: sess.user().clone(),
                started_at: sess.started_at(),
                job: sess.job.clone(),
                computer: sess.computer().to_string(),
            };
            Ok(Value::Object(Rc::new(SessionInfo { ty, record })))
        }),
    );
}
