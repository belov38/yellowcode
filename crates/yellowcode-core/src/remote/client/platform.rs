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

pub(super) fn register(reg: &mut Registry) {
    add(
        reg,
        "ПоказатьПредупреждение",
        Arc::new(|ex, args| {
            let callback = callback_arg(ex, args, 0)?;
            let t = text_of(ex, args, 1)?;
            output(ex, "ПоказатьПредупреждение", t);
            if !matches!(callback, Value::Undefined) {
                let extra = super::notify::extra(&callback);
                super::queue::later(ex, callback, vec![extra]);
            }
            Ok(Value::Undefined)
        }),
    );
    add(
        reg,
        "Предупреждение",
        Arc::new(|ex, args| {
            let t = text_of(ex, args, 0)?;
            output(ex, "Предупреждение", t);
            Ok(Value::Undefined)
        }),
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
        "ОчиститьСообщения",
        Arc::new(|ex, _args| {
            output(ex, "ОчиститьСообщения", String::new());
            Ok(Value::Undefined)
        }),
    );
    let library = "БиблиотекаКартинок";
    if let Some(p) = platform_catalog::catalog().find_global_property(library) {
        let en = p.name_en.clone();
        reg.global_prop(
            library,
            &en,
            Arc::new(|ex| {
                let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.picture);
                Ok(Value::Object(std::rc::Rc::new(Pictures { ty })))
            }),
        );
    }
}

struct Pictures {
    ty: TypeId,
}

impl HostObject for Pictures {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, _name: &str) -> Option<MemberId> {
        Some(MemberId(0))
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        let ty = host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.server);
        Ok(server_value(ty, None, "Картинка"))
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Только чтение", "Read only").into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::text("Нет метода", "No method").into())
    }
}
