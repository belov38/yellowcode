use crate::meta::member_name;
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

    fn call(&self, _: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(self.refuse(&m.0.to_string()).into());
        };
        match (self.kind, en, args.is_empty()) {
            (Kind::ClientApplication, "CurrentInterfaceVariant", true) => {
                bsl_stdlib::api::system_enum_value(
                    "ClientApplicationInterfaceVariant",
                    "Version8_2",
                )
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

fn server_object(kind: Kind) -> Option<Value> {
    let ty = catalog().find_type(kind.type_en())?;
    Some(Value::Object(Rc::new(ServerObject { ty, kind })))
}

fn object_property(reg: &mut Registry, en: &str, kind: Kind) {
    let Some(property) = reg.catalog().find_global_property(en) else {
        return;
    };
    let (ru, en) = (property.name_ru.clone(), property.name_en.clone());
    if server_object(kind).is_none() {
        return;
    }
    let name = ru.clone();
    reg.global_prop(
        &ru,
        &en,
        Arc::new(move |_| {
            server_object(kind)
                .ok_or_else(|| HostError::not_implemented("Глобальный контекст", &name).into())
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

pub(crate) fn register(reg: &mut Registry) {
    reg.global_fn(
        "ПолучитьИнформациюЭкрановКлиента",
        "GetClientDisplaysInformation",
        Arc::new(|_, _| Ok(Value::Undefined)),
    );
    object_property(reg, "ClientApplication", Kind::ClientApplication);
    object_property(reg, "BinaryDataStorage", Kind::BinaryDataStorage);
    object_property(reg, "BinaryDataExternalStorages", Kind::ExternalStorages);
    for en in [
        "GetAllFilesMask",
        "GetClientAllFilesMask",
        "GetServerAllFilesMask",
    ] {
        constant_function(reg, en, || Value::from(ALL_FILES_MASK));
    }
}
