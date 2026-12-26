use std::any::Any;
use std::sync::Arc;

use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    Value,
};

use super::values::server_value;
use super::{flush_messages, host_data};

fn text_of(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<String> {
    let v = match args.get(i) {
        Some(a) => super::values::arg_value(ex, a)?,
        None => Value::Undefined,
    };
    Ok(ex.present(&v)?.to_string_lossy())
}

pub(super) fn output(ex: &mut Execution, kind: &str, text: String) {
    flush_messages(ex);
    if let Some(d) = host_data(ex) {
        d.bridge
            .borrow_mut()
            .events
            .push(onec_client::ClientEvent::Output {
                kind: kind.to_string(),
                text,
            });
    }
}

pub(super) fn callback_arg(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<Value> {
    let v = match args.get(i) {
        Some(Arg::Omitted) | None => Value::Undefined,
        Some(a) => super::values::arg_value(ex, a)?,
    };
    if matches!(v, Value::Undefined) || super::notify::is_notify(&v) {
        return Ok(v);
    }
    Err(HostError::text(
        &format!("Неверный тип параметра ({})", i + 1),
        &format!("Invalid parameter type ({})", i + 1),
    )
    .into())
}

fn en(ru: &str) -> Option<String> {
    platform_catalog::catalog()
        .find_global_method(ru)
        .map(|m| m.info.name_en.clone())
}

fn add(reg: &mut Registry, ru: &str, f: bsl_vm::GlobalFn) {
    let taken = reg
        .global_fn_names()
        .contains(&bsl_prim::fold_name(ru).to_string());
    if let (Some(en), false) = (en(ru), taken) {
        reg.global_fn(ru, &en, f);
    }
}

fn infobase_url(connection: &str) -> String {
    connection
        .strip_prefix("ws=\"")
        .and_then(|r| r.split_once('"'))
        .map_or_else(String::new, |(url, _)| {
            format!("{}/", url.trim_end_matches('/'))
        })
}

fn predefined_value(ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    let path = text_of(ex, args, 0)?;
    match predefined_of(ex, &path) {
        Some(v) => Ok(v),
        None => Err(super::refused(ex, "ПредопределенноеЗначение", &path).into()),
    }
}

fn predefined_of(ex: &mut Execution, path: &str) -> Option<Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let (Some(kind), Some(name), Some(value), 3) =
        (parts.first(), parts.get(1), parts.get(2), parts.len())
    else {
        return None;
    };
    if !matches!(bsl_prim::fold_name(kind).as_str(), "перечисление" | "enum") {
        return None;
    }
    let value = if bsl_prim::fold_name(value) == "пустаяссылка" {
        ""
    } else {
        value
    };
    let ty = onec_client::value::TypeName::parse(&format!("cfg:EnumRef.{name}"))?;
    let e = onec_client::EnumRef::new(ty, value).ok()?;
    let server = host_data(ex).map(|d| d.types.server)?;
    Some(super::values::to_vm(
        ex,
        &onec_client::Value::EnumRef(e),
        server,
    ))
}

pub(super) fn register(reg: &mut Registry) {
    add(
        reg,
        "ПредопределенноеЗначение",
        Arc::new(|ex, args| predefined_value(ex, args)),
    );
    add(
        reg,
        "Состояние",
        Arc::new(|ex, args| {
            let mut t = text_of(ex, args, 0)?;
            let more = text_of(ex, args, 2)?;
            if !more.is_empty() {
                t = format!("{t} ({more})");
            }
            output(ex, "Состояние", t);
            Ok(Value::Undefined)
        }),
    );
    add(
        reg,
        "ПоказатьОповещениеПользователя",
        Arc::new(|ex, args| {
            let mut t = text_of(ex, args, 0)?;
            let more = text_of(ex, args, 2)?;
            if !more.is_empty() {
                t = format!("{t}: {more}");
            }
            output(ex, "ПоказатьОповещениеПользователя", t);
            Ok(Value::Undefined)
        }),
    );
    add(
        reg,
        "ИмяКомпьютера",
        Arc::new(|ex, _args| {
            let name = host_data(ex).and_then(|d| {
                d.bridge
                    .borrow()
                    .ui
                    .answers
                    .profile
                    .machine
                    .computer_name
                    .clone()
            });
            match name {
                Some(n) => Ok(Value::from(n.as_str())),
                None => Err(super::stop(
                    ex,
                    "ИмяКомпьютера: the profile of the machine of the client gives no name (not implemented)",
                    false,
                )
                .into()),
            }
        }),
    );
    add(
        reg,
        "ОбработкаПрерыванияПользователя",
        Arc::new(|_ex, _args| Ok(Value::Undefined)),
    );
    add(
        reg,
        "ОчиститьСообщения",
        Arc::new(|ex, _args| {
            output(ex, "ОчиститьСообщения", String::new());
            Ok(Value::Undefined)
        }),
    );
    let set_title: bsl_vm::GlobalFn = Arc::new(|ex, args| {
        if matches!(args.first(), None | Some(Arg::Omitted)) {
            return Err(super::stop(
                ex,
                "УстановитьЗаголовокКлиентскогоПриложения without its parameter: ibsrv does not compile it \
                 (Недостаточно фактических параметров), not implemented on this client",
                false,
            )
            .into());
        }
        let t = text_of(ex, args, 0)?;
        if let Some(d) = host_data(ex) {
            d.app_title = Some(t);
        }
        Ok(Value::Undefined)
    });
    let get_title: bsl_vm::GlobalFn =
        Arc::new(|ex, _args| Ok(Value::String(app_title(ex).as_str().into())));
    for name in [
        "УстановитьЗаголовокКлиентскогоПриложения",
        "УстановитьЗаголовокПриложения",
    ] {
        add(reg, name, set_title.clone());
    }
    for name in [
        "ПолучитьЗаголовокКлиентскогоПриложения",
        "ПолучитьЗаголовокПриложения",
    ] {
        add(reg, name, get_title.clone());
    }
    add(
        reg,
        "ПолучитьОкна",
        Arc::new(|ex, _args| {
            let title = app_title(ex);
            super::windows::windows_value(ex, title)
        }),
    );
    add(
        reg,
        "ПолучитьСкоростьКлиентскогоСоединения",
        Arc::new(|_ex, _args| {
            bsl_stdlib::api::system_enum_value("ClientConnectionSpeed", "Normal").ok_or_else(|| {
                HostError::text(
                    "Нет значения СкоростьКлиентскогоСоединения.Обычная",
                    "No value ClientConnectionSpeed.Normal",
                )
                .into()
            })
        }),
    );
    add(
        reg,
        "КаталогПрограммы",
        Arc::new(|_ex, _args| Ok(Value::String("".into()))),
    );
    add(
        reg,
        "СтрокаСоединенияИнформационнойБазы",
        Arc::new(|ex, _args| {
            let c = host_data(ex).map_or_else(String::new, |d| d.connection.clone());
            Ok(Value::String(c.as_str().into()))
        }),
    );
    add(
        reg,
        "ПолучитьНавигационнуюСсылкуИнформационнойБазы",
        Arc::new(|ex, _args| {
            let c = host_data(ex).map_or_else(String::new, |d| d.connection.clone());
            Ok(Value::String(infobase_url(&c).as_str().into()))
        }),
    );
    add(
        reg,
        "ПолучитьИнформациюЭкрановКлиента",
        Arc::new(|_ex, _args| Ok(bsl_stdlib::new_array(Vec::new()))),
    );
    if let Some(m) = platform_catalog::catalog().find_global_method("ПерейтиПоНавигационнойСсылке")
    {
        let en = m.info.name_en.clone();
        reg.global_fn(
            "ПерейтиПоНавигационнойСсылке",
            &en,
            Arc::new(|ex, args| {
                let link = text_of(ex, args, 0)?;
                match app_link_form(&link) {
                    Some(form) => {
                        super::windows::open_form_named(ex, &form)?;
                        Ok(Value::Undefined)
                    }
                    None => Err(bsl_vm::CallError::Exc(super::stop(
                        ex,
                        &format!(
                            "ПерейтиПоНавигационнойСсылке({link}): this link is not implemented on this client"
                        ),
                        false,
                    ))),
                }
            }),
        );
    }
    let launch = "ПараметрЗапуска";
    if let Some(p) = platform_catalog::catalog().find_global_property(launch) {
        let en = p.name_en.clone();
        reg.global_prop(launch, &en, Arc::new(|_ex| Ok(Value::String("".into()))));
    }
    let app = "КлиентскоеПриложение";
    if let Some(p) = platform_catalog::catalog().find_global_property(app) {
        let en = p.name_en.clone();
        reg.global_prop(
            app,
            &en,
            Arc::new(|ex| {
                let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.app);
                Ok(Value::Object(std::rc::Rc::new(ClientApplication { ty })))
            }),
        );
    }
    add(
        reg,
        "УстановитьКраткийЗаголовокПриложения",
        Arc::new(|ex, args| {
            let t = text_of(ex, args, 0)?;
            if let Some(d) = host_data(ex) {
                d.short_title = t;
            }
            Ok(Value::Undefined)
        }),
    );
    add(
        reg,
        "ПолучитьКраткийЗаголовокПриложения",
        Arc::new(|ex, _args| {
            Ok(Value::String(
                host_data(ex)
                    .map_or_else(String::new, |d| d.short_title.clone())
                    .as_str()
                    .into(),
            ))
        }),
    );
    for manager in MANAGERS {
        if let Some(p) = platform_catalog::catalog().find_global_property(manager.name) {
            let en = p.name_en.clone();
            reg.global_prop(
                manager.name,
                &en,
                Arc::new(move |ex| {
                    let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.app);
                    Ok(Value::Object(std::rc::Rc::new(Manager { ty, of: manager })))
                }),
            );
        }
    }
    let history = "ИсторияРаботыПользователя";
    if let Some(p) = platform_catalog::catalog().find_global_property(history) {
        let en = p.name_en.clone();
        reg.global_prop(
            history,
            &en,
            Arc::new(|ex| {
                let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.app);
                Ok(Value::Object(std::rc::Rc::new(WorkHistory { ty })))
            }),
        );
    }
    let notifications = "УведомленияКлиента";
    if let Some(p) = platform_catalog::catalog().find_global_property(notifications) {
        let en = p.name_en.clone();
        reg.global_prop(
            notifications,
            &en,
            Arc::new(|ex| {
                let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.app);
                Ok(Value::Object(std::rc::Rc::new(ClientNotifications { ty })))
            }),
        );
    }
    super::clipboard::register(reg);
    register_job_schedule(reg);
    let library = "БиблиотекаКартинок";
    if let Some(p) = platform_catalog::catalog().find_global_property(library) {
        let en = p.name_en.clone();
        reg.global_prop(
            library,
            &en,
            Arc::new(|ex| {
                let Some(d) = host_data(ex) else {
                    return Err(HostError::text("Нет свойства", "No property").into());
                };
                let ty = d.types.picture;
                let items = d.bridge.borrow_mut().session.picture_library();
                match items {
                    Ok(items) => Ok(Value::Object(std::rc::Rc::new(Pictures { ty, items }))),
                    Err(e) => Err(super::stop(
                        ex,
                        &format!("БиблиотекаКартинок: pictureCollection/info: {e}"),
                        false,
                    )
                    .into()),
                }
            }),
        );
    }
}

fn platform_type() -> &'static str {
    platform_type_of(std::env::consts::OS, std::env::consts::ARCH)
}

fn platform_type_of(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("windows", "x86") => "Windows_x86",
        ("windows", _) => "Windows_x86_64",
        ("macos", _) => "MacOS_x86_64",
        ("linux", "aarch64") => "Linux_ARM64",
        ("linux", "x86") => "Linux_x86",
        _ => "Linux_x86_64",
    }
}

pub(super) fn system_info(ex: &mut Execution, name: &str) -> Option<Value> {
    let machine = host_data(ex)
        .map(|d| d.bridge.borrow().ui.answers.profile.machine.clone())
        .unwrap_or_default();
    match name {
        "PlatformType" => bsl_stdlib::api::system_enum_value(
            "ТипПлатформы",
            machine.platform_type.as_deref().unwrap_or(platform_type()),
        ),
        "ClientID" => host_data(ex).map(|d| bsl_stdlib::values::new_uuid(d.client_id)),
        "RAM" => Some(Value::Number(bsl_prim::Number::from_i64(
            machine
                .ram_mb
                .map_or(0, |mb| i64::try_from(mb).unwrap_or(i64::MAX)),
        ))),
        "OSVersion" => machine.os_version.map(|v| Value::from(v.as_str())),
        "Processor" => machine.processor.map(|v| Value::from(v.as_str())),
        "UserAgentInformation" => Some(Value::from("")),
        _ => None,
    }
}

struct ClientApplication {
    ty: TypeId,
}

struct WorkHistory {
    ty: TypeId,
}

impl HostObject for WorkHistory {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = bsl_prim::fold_name(name);
        (n == bsl_prim::fold_name("ОчиститьВсе") || n == bsl_prim::fold_name("ClearAll"))
            .then_some(MemberId(0))
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!("ИсторияРаботыПользователя.{name}: not implemented on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Method {
            is_function: false,
            min_args: 0,
            max_args: Some(0),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let cleared = match host_data(ex) {
            Some(d) => d.bridge.borrow_mut().session.clear_history(),
            None => return Err(HostError::text("Нет сеанса", "No session").into()),
        };
        cleared.map_err(|e| {
            super::stop(
                ex,
                &format!("ИсторияРаботыПользователя.ОчиститьВсе: {e}"),
                false,
            )
        })?;
        Ok(Value::Undefined)
    }
}

struct ClientNotifications {
    ty: TypeId,
}

impl HostObject for ClientNotifications {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = bsl_prim::fold_name(name);
        if n == bsl_prim::fold_name("ПодключитьОбработчик")
            || n == bsl_prim::fold_name("AttachHandler")
        {
            return Some(MemberId(0));
        }
        (n == bsl_prim::fold_name("ОтключитьОбработчик")
            || n == bsl_prim::fold_name("DetachHandler"))
        .then_some(MemberId(1))
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!("УведомленияКлиента.{name}: not implemented on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (min, max) = if m.0 == 1 { (1, 1) } else { (2, 2) };
        Some(MemberKind::Method {
            is_function: false,
            min_args: min,
            max_args: Some(max),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let key = match args.first() {
            Some(a) => super::values::arg_value(ex, a)?,
            None => Value::Undefined,
        };
        if m.0 == 1 {
            let key = match &key {
                Value::Undefined => None,
                Value::String(s) => Some(String::from_utf16_lossy(s.units())),
                _ => return Err(bsl_stdlib::bind::type_mismatch(1).into()),
            };
            super::queue::receive_notifications(ex);
            if let Some(d) = host_data(ex) {
                match key.as_deref() {
                    None | Some("") => d.notification_handlers.clear(),
                    Some(k) => d
                        .notification_handlers
                        .retain(|h| h.key.as_deref() != Some(k)),
                }
            }
            return Ok(Value::Undefined);
        }
        if !matches!(key, Value::Undefined | Value::String(_)) {
            return Err(super::stop(
                ex,
                "УведомленияКлиента.ПодключитьОбработчик: a key that is not a string is not implemented on this client",
                false,
            )
            .into());
        }
        let handler = callback_arg(ex, args, 1)?;
        if matches!(handler, Value::Undefined) {
            return Err(HostError::text(
                "Неверный тип параметра (2)",
                "Invalid parameter type (2)",
            )
            .into());
        }
        let registered = match host_data(ex) {
            Some(d) => d
                .bridge
                .borrow_mut()
                .session
                .register_client_notifications(),
            None => return Err(HostError::text("Нет сеанса", "No session").into()),
        };
        registered.map_err(|e| {
            super::stop(
                ex,
                &format!("УведомленияКлиента.ПодключитьОбработчик: {e}"),
                false,
            )
        })?;
        let key = match &key {
            Value::String(s) if !s.units().is_empty() => Some(String::from_utf16_lossy(s.units())),
            _ => None,
        };
        let module = super::notify::common_module_of(ex, &handler);
        super::queue::receive_notifications(ex);
        if let Some(d) = host_data(ex) {
            if key.is_some() {
                d.notification_handlers.retain(|h| h.key != key);
            }
            d.notification_handlers
                .push(crate::remote::client::NotificationHandler {
                    key,
                    notify: handler,
                    module,
                });
        }
        Ok(Value::Undefined)
    }
}

fn app_title(ex: &mut Execution) -> String {
    host_data(ex).map_or_else(String::new, |d| match &d.app_title {
        Some(t) => t.clone(),
        None => d
            .bridge
            .borrow()
            .session
            .conf_caption()
            .unwrap_or_default()
            .to_string(),
    })
}

const CLIENT_APPLICATION: [(&str, &str); 3] = [
    ("ПолучитьЗаголовок", "GetCaption"),
    ("УстановитьЗаголовок", "SetCaption"),
    ("ТекущийВариантИнтерфейса", "CurrentInterfaceVariant"),
];

impl HostObject for ClientApplication {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = bsl_prim::fold_name(name);
        CLIENT_APPLICATION
            .iter()
            .position(|(ru, en)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!("КлиентскоеПриложение.{name}: not implemented on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (function, min, max) = match m.0 {
            0 => (true, 0, 0),
            1 => (false, 1, 1),
            _ => (true, 0, 0),
        };
        Some(MemberKind::Method {
            is_function: function,
            min_args: min,
            max_args: Some(max),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m.0 {
            0 => Ok(Value::String(app_title(ex).as_str().into())),
            1 => {
                let t = text_of(ex, args, 0)?;
                if let Some(d) = host_data(ex) {
                    d.app_title = Some(t);
                }
                Ok(Value::Undefined)
            }
            _ => {
                let variant = match host_data(ex)
                    .and_then(|d| {
                        d.bridge
                            .borrow()
                            .session
                            .interface_variant()
                            .map(str::to_string)
                    })
                    .as_deref()
                {
                    Some(v) if v.starts_with("Version8_5") => "Версия8_5",
                    Some(v) if v.starts_with("Version8_2") => "Версия8_2",
                    _ => "Такси",
                };
                Ok(bsl_stdlib::api::system_enum_value(
                    "ВариантИнтерфейсаКлиентскогоПриложения",
                    variant,
                )
                .unwrap_or(Value::Undefined))
            }
        }
    }
}

struct ManagerOf {
    name: &'static str,
    methods: &'static [(&'static str, &'static str, Gives)],
}

#[derive(Clone, Copy)]
enum Gives {
    Nothing,
    False,
}

const MANAGERS: [&ManagerOf; 3] = [
    &ManagerOf {
        name: "ПанельЗадачОС",
        methods: &[("УстановитьКнопки", "SetButtons", Gives::Nothing)],
    },
    &ManagerOf {
        name: "АгентКлиентскогоПриложения",
        methods: &[],
    },
    &ManagerOf {
        name: "ПрогрессивноеВебПриложение",
        methods: &[("Поддерживается", "Supported", Gives::False)],
    },
];

struct Manager {
    ty: TypeId,
    of: &'static ManagerOf,
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = bsl_prim::fold_name(name);
        self.of
            .methods
            .iter()
            .position(|(ru, en, _)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!("{}.{name}: not implemented on this client", self.of.name),
                false,
            )),
        }
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let gives = usize::try_from(m.0)
            .ok()
            .and_then(|i| self.of.methods.get(i))
            .map_or(Gives::Nothing, |(_, _, g)| *g);
        Ok(match gives {
            Gives::Nothing => Value::Undefined,
            Gives::False => Value::Bool(false),
        })
    }
}

struct Pictures {
    ty: TypeId,
    items: std::sync::Arc<[onec_client::picture_lib::LibPicture]>,
}

impl HostObject for Pictures {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let i = self.items.iter().position(|p| p.is_named(name))?;
        u32::try_from(i).ok().map(MemberId)
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some(p) = usize::try_from(m.0).ok().and_then(|i| self.items.get(i)) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.server);
        Ok(server_value(
            ty,
            Some(onec_client::Value::Picture(p.code.clone())),
            "Картинка",
        ))
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Только чтение", "Read only").into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::text("Нет метода", "No method").into())
    }
}

fn register_job_schedule(reg: &mut Registry) {
    let Some(ty) = platform_catalog::catalog().find_type("РасписаниеРегламентногоЗадания")
    else {
        return;
    };
    reg.type_impl(
        ty,
        bsl_vm::TypeImpl {
            ctor: Some(Arc::new(move |_ex, args| {
                if !args.is_empty() {
                    return Err(HostError::text(
                        "Слишком много фактических параметров",
                        "Too many actual parameters",
                    )
                    .into());
                }
                Ok(Value::Object(std::rc::Rc::new(ClientJobSchedule {
                    ty,
                    value: std::cell::RefCell::new(ClientSchedule::default()),
                })))
            })),
        },
    );
}

#[derive(Clone)]
struct ClientSchedule {
    begin_date: bsl_prim::BslDate,
    end_date: bsl_prim::BslDate,
    begin_time: bsl_prim::BslDate,
    end_time: bsl_prim::BslDate,
    completion_time: bsl_prim::BslDate,
    completion_interval: bsl_prim::Number,
    repeat_period_in_day: bsl_prim::Number,
    repeat_pause: bsl_prim::Number,
    week_days: Vec<Value>,
    week_day_in_month: bsl_prim::Number,
    day_in_month: bsl_prim::Number,
    months: Vec<Value>,
    weeks_period: bsl_prim::Number,
    days_repeat_period: bsl_prim::Number,
    detailed: Vec<Value>,
}

impl Default for ClientSchedule {
    fn default() -> Self {
        let zero = bsl_prim::Number::from_i64(0);
        Self {
            begin_date: bsl_prim::BslDate::EMPTY,
            end_date: bsl_prim::BslDate::EMPTY,
            begin_time: bsl_prim::BslDate::EMPTY,
            end_time: bsl_prim::BslDate::EMPTY,
            completion_time: bsl_prim::BslDate::EMPTY,
            completion_interval: zero.clone(),
            repeat_period_in_day: zero.clone(),
            repeat_pause: zero.clone(),
            week_days: Vec::new(),
            week_day_in_month: zero.clone(),
            day_in_month: zero.clone(),
            months: Vec::new(),
            weeks_period: bsl_prim::Number::from_i64(1),
            days_repeat_period: zero,
            detailed: Vec::new(),
        }
    }
}

struct ClientJobSchedule {
    ty: platform_catalog::TypeIdx,
    value: std::cell::RefCell<ClientSchedule>,
}

impl ClientJobSchedule {
    fn member_name(&self, m: MemberId) -> Option<(bool, &'static str, &'static str)> {
        let info = platform_catalog::catalog().type_info(self.ty);
        let i = m.0 as usize;
        match info.properties.get(i) {
            Some(p) => Some((false, p.name_ru.as_str(), p.name_en.as_str())),
            None => info
                .methods
                .get(i - info.properties.len())
                .map(|m| (true, m.name_ru.as_str(), m.name_en.as_str())),
        }
    }
}

impl HostObject for ClientJobSchedule {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let s = self.value.borrow();
        let v = match self.member_name(m) {
            Some((false, _, "BeginDate")) => Value::Date(s.begin_date),
            Some((false, _, "EndDate")) => Value::Date(s.end_date),
            Some((false, _, "BeginTime")) => Value::Date(s.begin_time),
            Some((false, _, "EndTime")) => Value::Date(s.end_time),
            Some((false, _, "CompletionTime")) => Value::Date(s.completion_time),
            Some((false, _, "CompletionInterval")) => Value::Number(s.completion_interval.clone()),
            Some((false, _, "RepeatPeriodInDay")) => Value::Number(s.repeat_period_in_day.clone()),
            Some((false, _, "RepeatPause")) => Value::Number(s.repeat_pause.clone()),
            Some((false, _, "WeekDayInMonth")) => Value::Number(s.week_day_in_month.clone()),
            Some((false, _, "DayInMonth")) => Value::Number(s.day_in_month.clone()),
            Some((false, _, "WeeksPeriod")) => Value::Number(s.weeks_period.clone()),
            Some((false, _, "DaysRepeatPeriod")) => Value::Number(s.days_repeat_period.clone()),
            Some((false, _, "WeekDays")) => bsl_stdlib::new_array(s.week_days.clone()),
            Some((false, _, "Months")) => bsl_stdlib::new_array(s.months.clone()),
            Some((false, _, "DetailedDailySchedules")) => bsl_stdlib::new_array(s.detailed.clone()),
            Some((_, ru, _)) => {
                return Err(
                    HostError::not_implemented("РасписаниеРегламентногоЗадания", ru).into(),
                );
            }
            None => return Err(HostError::text("Нет свойства", "No property").into()),
        };
        Ok(v)
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, ru, en)) = self.member_name(m) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        let take_date = |v: Value| match v {
            Value::Date(d) => Ok(d),
            _ => Err(HostError::not_implemented(
                "РасписаниеРегламентногоЗадания",
                &format!("{ru}: значение не Дата"),
            )),
        };
        let take_number = |v: Value| match v {
            Value::Number(n) => Ok(n),
            _ => Err(HostError::not_implemented(
                "РасписаниеРегламентногоЗадания",
                &format!("{ru}: значение не Число"),
            )),
        };
        let take_array = |v: &Value| {
            bsl_stdlib::array_items(v).ok_or_else(|| {
                HostError::not_implemented(
                    "РасписаниеРегламентногоЗадания",
                    &format!("{ru}: значение не Массив"),
                )
            })
        };
        let mut s = self.value.borrow_mut();
        match en {
            "BeginDate" => s.begin_date = take_date(v)?,
            "EndDate" => s.end_date = take_date(v)?,
            "BeginTime" => s.begin_time = take_date(v)?,
            "EndTime" => s.end_time = take_date(v)?,
            "CompletionTime" => s.completion_time = take_date(v)?,
            "CompletionInterval" => s.completion_interval = take_number(v)?,
            "RepeatPeriodInDay" => s.repeat_period_in_day = take_number(v)?,
            "RepeatPause" => s.repeat_pause = take_number(v)?,
            "WeekDayInMonth" => s.week_day_in_month = take_number(v)?,
            "DayInMonth" => s.day_in_month = take_number(v)?,
            "WeeksPeriod" => s.weeks_period = take_number(v)?,
            "DaysRepeatPeriod" => s.days_repeat_period = take_number(v)?,
            "WeekDays" => s.week_days = take_array(&v)?,
            "Months" => s.months = take_array(&v)?,
            "DetailedDailySchedules" => s.detailed = take_array(&v)?,
            _ => {
                return Err(
                    HostError::not_implemented("РасписаниеРегламентногоЗадания", ru).into(),
                );
            }
        }
        Ok(())
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        match self.member_name(m) {
            Some((_, ru, _)) => {
                Err(HostError::not_implemented("РасписаниеРегламентногоЗадания", ru).into())
            }
            None => Err(HostError::text("Метод не найден", "Method not found").into()),
        }
    }
}

fn app_link_form(link: &str) -> Option<String> {
    let name = link.strip_prefix("e1cib/app/")?;
    let (kind, object) = name.split_once('.')?;
    let simple = !object.is_empty() && !object.contains(['.', '?', '/', '#']);
    (kind == "Обработка" && simple).then(|| format!("{name}.Форма"))
}
