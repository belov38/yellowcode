use crate::meta::member_name;
use crate::session::{AppKind, call_ctx};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const ALL_FILES_MASK: &str = "*.*";

#[derive(Clone, Copy)]
enum Kind {
    ClientApplication,
    BinaryDataStorage,
    ExternalStorages,
}

impl Kind {
    fn type_en(self) -> &'static str {
        match self {
            Kind::ClientApplication => "ClientApplication",
            Kind::BinaryDataStorage => "BinaryDataStorageManager",
            Kind::ExternalStorages => "BinaryDataExternalStoragesManager",
        }
    }
}

struct ServerObject {
    ty: TypeIdx,
    kind: Kind,
    interface: Option<Arc<str>>,
}

impl ServerObject {
    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(&catalog().type_info(self.ty).name_ru, member)
    }
}

impl HostObject for ServerObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(self.refuse(&m.0.to_string()).into());
        };
        match (self.kind, en, args.is_empty()) {
            (Kind::ClientApplication, "CurrentInterfaceVariant", true) => {
                let thin = call_ctx(ex).is_some_and(|c| c.sess.app() == AppKind::ThinClient);
                let variant = if thin {
                    let mode = self.interface.as_deref();
                    interface_variant(mode).ok_or_else(|| {
                        self.refuse(&format!(
                            "{ru} (режим совместимости интерфейса {})",
                            mode.unwrap_or("не задан")
                        ))
                    })?
                } else {
                    "Version8_2"
                };
                bsl_stdlib::api::system_enum_value("ClientApplicationInterfaceVariant", variant)
                    .ok_or_else(|| self.refuse(ru).into())
            }
            (Kind::ClientApplication, _, true)
                if ru == "ТипПриложения"
                    && call_ctx(ex).is_some_and(|c| c.sess.app() == AppKind::ThinClient) =>
            {
                bsl_stdlib::api::system_enum_value("ClientApplicationType", "ThinClient")
                    .ok_or_else(|| self.refuse(ru).into())
            }
            (Kind::BinaryDataStorage, "GetBinaryDataStorageAvailability", true) => {
                Ok(Value::Bool(false))
            }
            (Kind::ExternalStorages, "Count", true) => Ok(Value::from(0)),
            _ => Err(self.refuse(ru).into()),
        }
    }
}

fn interface_variant(mode: Option<&str>) -> Option<&'static str> {
    match mode {
        Some("Version8_5" | "Version8_5EnableTaxi") => Some("Version8_5"),
        Some("Taxi" | "TaxiEnableVersion8_2") => Some("Taxi"),
        Some("Version8_2" | "Version8_2EnableTaxi") | None => Some("Version8_2"),
        Some(_) => None,
    }
}

fn server_object(kind: Kind, interface: Option<Arc<str>>) -> Option<Value> {
    let ty = catalog().find_type(kind.type_en())?;
    Some(Value::Object(Rc::new(ServerObject {
        ty,
        kind,
        interface,
    })))
}

fn object_property(reg: &mut Registry, en: &str, kind: Kind, interface: Option<Arc<str>>) {
    let Some(property) = reg.catalog().find_global_property(en) else {
        return;
    };
    let (ru, en) = (property.name_ru.clone(), property.name_en.clone());
    if server_object(kind, None).is_none() {
        return;
    }
    let name = ru.clone();
    reg.global_prop(
        &ru,
        &en,
        Arc::new(move |_| {
            server_object(kind, interface.clone())
                .ok_or_else(|| HostError::not_implemented("Глобальный контекст", &name).into())
        }),
    );
}

fn current_interface_variant(reg: &mut Registry, interface: Option<Arc<str>>) {
    let Some(method) = reg
        .catalog()
        .find_global_method("ТекущийВариантИнтерфейсаКлиентскогоПриложения")
    else {
        return;
    };
    let (ru, en) = (method.info.name_ru.clone(), method.info.name_en.clone());
    let name = ru.clone();
    reg.global_fn(
        &ru,
        &en,
        Arc::new(move |ex, args| {
            let refused = |what: &str| -> bsl_vm::CallError {
                HostError::not_implemented("Глобальный контекст", &format!("{name}{what}")).into()
            };
            if !args.is_empty() {
                return Err(refused(": параметры"));
            }
            let app = call_ctx(ex).map(|c| c.sess.app());
            let variant = match app {
                Some(AppKind::ThinClient) => {
                    let mode = interface.as_deref();
                    interface_variant(mode).ok_or_else(|| {
                        refused(&format!(
                            " (режим совместимости интерфейса {})",
                            mode.unwrap_or("не задан")
                        ))
                    })?
                }
                Some(AppKind::HttpService | AppKind::Cli) => "Version8_2",
                Some(AppKind::BackgroundJob) => return Err(refused(" (фоновое задание)")),
                None => return Err(refused("")),
            };
            bsl_stdlib::api::system_enum_value("ClientApplicationInterfaceVariant", variant)
                .ok_or_else(|| refused(""))
        }),
    );
}

fn constant_function(reg: &mut Registry, en: &str, value: fn() -> Value) {
    let Some(method) = reg.catalog().find_global_method(en) else {
        return;
    };
    let (ru, en) = (method.info.name_ru.clone(), method.info.name_en.clone());
    let name = ru.clone();
    reg.global_fn(
        &ru,
        &en,
        Arc::new(move |_, args| {
            if args.is_empty() {
                Ok(value())
            } else {
                Err(HostError::not_implemented(
                    "Глобальный контекст",
                    &format!("{name}: параметры"),
                )
                .into())
            }
        }),
    );
}

pub(crate) fn register(app: &crate::Application, reg: &mut Registry) {
    let interface: Option<Arc<str>> = app
        .model()
        .config
        .props
        .iter()
        .find(|p| p.name == "InterfaceCompatibilityMode")
        .and_then(|p| match &p.value {
            md_model::Value::Text(t) => Some(Arc::from(t.as_str())),
            _ => None,
        });
    reg.global_fn(
        "ПолучитьИнформациюЭкрановКлиента",
        "GetClientDisplaysInformation",
        Arc::new(|_, _| Ok(Value::Undefined)),
    );
    current_interface_variant(reg, interface.clone());
    object_property(reg, "ClientApplication", Kind::ClientApplication, interface);
    object_property(reg, "BinaryDataStorage", Kind::BinaryDataStorage, None);
    object_property(
        reg,
        "BinaryDataExternalStorages",
        Kind::ExternalStorages,
        None,
    );
    for en in [
        "GetAllFilesMask",
        "GetClientAllFilesMask",
        "GetServerAllFilesMask",
    ] {
        constant_function(reg, en, || Value::from(ALL_FILES_MASK));
    }
}
