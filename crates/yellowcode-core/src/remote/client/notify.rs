use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    ModuleInstanceRef, ModuleRef, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::TypeIdx;

use super::host_data;

const FIELDS: [&str; 5] = [
    "ИмяПроцедуры",
    "Модуль",
    "ДополнительныеПараметры",
    "ИмяПроцедурыОбработкиОшибки",
    "МодульОбработкиОшибки",
];

fn notify_type() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("ОписаниеОповещения")
}

pub(crate) struct Notify {
    fields: [Value; 5],
}

impl Notify {
    fn procedure(&self) -> String {
        match &self.fields[0] {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        }
    }
}

fn of(v: &Value) -> Option<&Notify> {
    v.as_object()?.as_any().downcast_ref::<Notify>()
}

pub(crate) fn is_notify(v: &Value) -> bool {
    of(v).is_some()
}

pub(crate) fn owner_form(notify: &Value) -> Option<(String, bool)> {
    let module = of(notify)?.fields[1].as_object()?;
    let f = module.as_any().downcast_ref::<super::form::FormObject>()?;
    Some((f.fid().to_string(), f.bridge_alive()))
}

pub(crate) fn is_empty(v: &Value) -> bool {
    of(v).is_some_and(|n| n.procedure().is_empty() && matches!(n.fields[1], Value::Undefined))
}

pub(crate) fn is_client_common_module(module: &Value) -> bool {
    let Some(obj) = module.as_object() else {
        return false;
    };
    let Some(module_type) = platform_catalog::catalog()
        .find_type("ОбщийМодуль")
        .map(TypeId::of_catalog)
    else {
        return false;
    };
    HostObject::type_id(&**obj) == module_type && !super::host::is_server_module(&**obj)
}

pub(crate) fn extra(notify: &Value) -> Value {
    of(notify).map_or(Value::Undefined, |n| n.fields[2].clone())
}

pub(crate) fn error_handler(notify: &Value) -> Option<(String, Value)> {
    let n = of(notify)?;
    match &n.fields[3] {
        Value::String(s) if !s.is_empty() => Some((s.to_string_lossy(), n.fields[4].clone())),
        _ => None,
    }
}

pub(crate) fn instance_of(ex: &mut Execution, module: &Value) -> Option<ModuleInstanceRef> {
    let obj = module.as_object()?;
    if let Some(f) = obj.as_any().downcast_ref::<super::form::FormObject>() {
        if f.bridge_alive() {
            let k = f.index();
            return host_data(ex)?
                .forms
                .iter()
                .find(|(i, _)| *i == k)
                .map(|(_, inst)| inst.clone());
        }
        return super::resolve_host_form_instance(ex, f.fid())
            .ok()
            .flatten()
            .map(|(_, inst)| inst);
    }
    if let Some(c) = obj.as_any().downcast_ref::<super::CommandObject>() {
        return c.instance();
    }
    let made: Vec<(u32, ModuleInstanceRef)> = host_data(ex)?.instances.clone();
    for (m, inst) in made {
        let Ok(Value::Object(v)) = ex.module_value(ModuleRef(m)) else {
            continue;
        };
        if v.equals(&**obj) == Some(true) {
            return Some(inst);
        }
    }
    None
}

pub(crate) fn form_index_of(ex: &mut Execution, module: &Value) -> Option<usize> {
    let f = module
        .as_object()?
        .as_any()
        .downcast_ref::<super::form::FormObject>()?;
    if f.bridge_alive() {
        return Some(f.index());
    }
    super::host_form_index_by_fid(ex, f.fid())
}

pub(crate) fn common_module_of(ex: &mut Execution, notify: &Value) -> Option<u32> {
    let module = of(notify)?.fields[1].clone();
    let obj = module.as_object()?;
    let made: Vec<(u32, ModuleInstanceRef)> = host_data(ex)?.instances.clone();
    made.into_iter().map(|(m, _)| m).find(|m| {
        matches!(ex.module_value(ModuleRef(*m)), Ok(Value::Object(v)) if v.equals(&**obj) == Some(true))
    })
}

pub(crate) fn in_this_execution(ex: &mut Execution, notify: &Value, m: u32) -> Option<Value> {
    let n = of(notify)?;
    let now = match ex.module_value(ModuleRef(m)) {
        Ok(v @ Value::Object(_)) => v,
        _ => return None,
    };
    let mut fields = n.fields.clone();
    let same = match (&n.fields[1], &n.fields[4]) {
        (Value::Object(a), Value::Object(b)) => a.equals(&**b) == Some(true),
        _ => false,
    };
    fields[1] = now.clone();
    if same {
        fields[4] = now;
    }
    Some(Value::Object(Rc::new(Notify { fields })))
}

pub(crate) fn call(
    ex: &mut Execution,
    notify: &Value,
    args: &mut [Arg],
) -> Result<Value, Exception> {
    let Some(n) = of(notify) else {
        return Ok(Value::Undefined);
    };
    let (name, module) = (n.procedure(), n.fields[1].clone());
    if name.is_empty() || matches!(module, Value::Undefined) {
        return Ok(Value::Undefined);
    }
    match instance_of(ex, &module) {
        Some(inst) => ex.call(&inst, &name, args),
        None => ex.call_method(&module, &name, args, false),
    }
}

#[allow(
    dead_code,
    reason = "the answers of dialogs and the close of a form call it (the next commits)"
)]
pub(crate) fn run(ex: &mut Execution, notify: &Value, result: Value) -> Result<Value, Exception> {
    let mut args = [Arg::Val(result), Arg::Val(extra(notify))];
    call(ex, notify, &mut args)
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.is_empty() {
        return Ok(Value::Object(Rc::new(Notify {
            fields: Default::default(),
        })));
    }
    let mut fields: [Value; 5] = Default::default();
    for (slot, a) in fields.iter_mut().zip(args.iter()) {
        *slot = super::values::arg_value(ex, a)?;
    }
    if !matches!(fields[0], Value::String(_)) || !matches!(fields[1], Value::Object(_)) {
        return Err(HostError::text("Неверный тип параметра", "Invalid parameter type").into());
    }
    Ok(Value::Object(Rc::new(Notify { fields })))
}

pub(super) fn register(reg: &mut Registry) {
    if let Some(t) = notify_type() {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(ctor)),
            },
        );
    }
}

fn field_of(name: &str) -> Option<usize> {
    let t = notify_type()?;
    let n = fold_name(name);
    let p = platform_catalog::catalog()
        .type_info(t)
        .properties
        .iter()
        .find(|p| fold_name(&p.name_ru) == n || fold_name(&p.name_en) == n)?;
    FIELDS.iter().position(|f| *f == p.name_ru)
}

impl HostObject for Notify {
    fn type_id(&self) -> TypeId {
        notify_type().map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        field_of(name)
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId)
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.fields
            .get(m.0 as usize)
            .cloned()
            .ok_or_else(|| HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text(
            "Поле объекта недоступно для записи",
            "Object field is read-only",
        )
        .into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::text("Метод объекта не обнаружен", "Object method not found").into())
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("ОписаниеОповещения")))
    }
}
