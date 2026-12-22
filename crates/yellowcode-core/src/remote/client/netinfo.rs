use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    Value,
};

use super::host_data;
use super::values::arg_value;

const ITEM: &str = "ИнформацияОСетевомАдаптере";

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkAdapter {
    pub name: String,
    pub mac: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub current: Option<bool>,
}

struct Item(NetworkAdapter);

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        platform_catalog::catalog()
            .find_type(ITEM)
            .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = platform_catalog::catalog().find_type(ITEM).and_then(|t| {
            let info = platform_catalog::catalog().type_info(t);
            info.properties.get(m.0 as usize).map(|p| p.name_ru.clone())
        });
        let a = &self.0;
        Ok(match name.as_deref() {
            Some("ИмяАдаптера") => Value::from(a.name.as_str()),
            Some("MACАдрес") => Value::from(a.mac.as_str()),
            Some("ЭтоТекущийАдаптер") => {
                a.current.map_or(Value::Undefined, Value::Bool)
            }
            Some("IPАдрес") => Value::from(a.ip.as_str()),
            _ => return Err(HostError::text("Нет свойства", "No property").into()),
        })
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text(
            "Поле объекта недоступно для записи",
            "The field is read only",
        )
        .into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::text("Метод объекта не обнаружен", "Object method not found").into())
    }
}

fn begin(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let notify = match args.first() {
        Some(a) => arg_value(ex, a)?,
        None => Value::Undefined,
    };
    if !super::notify::is_notify(&notify) {
        return Err(bsl_stdlib::bind::type_mismatch(1).into());
    }
    let adapters = host_data(ex).and_then(|d| {
        d.bridge
            .borrow()
            .ui
            .answers
            .profile
            .machine
            .network_adapters
            .clone()
    });
    let Some(adapters) = adapters else {
        return Err(super::stop(
            ex,
            "НачатьПолучениеИнформацииОСетевыхАдаптерах: the profile of the machine of the client gives no network \
             adapters (not implemented)",
            false,
        )
        .into());
    };
    let items = adapters
        .into_iter()
        .map(|a| Value::Object(Rc::new(Item(a))))
        .collect();
    let extra = super::notify::extra(&notify);
    super::queue::later(ex, notify, vec![bsl_stdlib::new_array(items), extra]);
    Ok(Value::Undefined)
}

pub(super) fn register(reg: &mut Registry) {
    let ru = "НачатьПолучениеИнформацииОСетевыхАдаптерах";
    let Some(m) = platform_catalog::catalog().find_global_method(ru) else {
        return;
    };
    let en = m.info.name_en.clone();
    if !reg.global_fn_names().contains(&fold_name(ru).to_string()) {
        reg.global_fn(ru, &en, Arc::new(begin));
    }
}
