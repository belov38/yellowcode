use bsl_prim::Str;
use bsl_stdlib::bind::{arg_value, type_mismatch};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use std::any::Any;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Field,
    Parameter,
}

pub(crate) struct PathValue {
    ty: TypeIdx,
    kind: Kind,
    path: Str,
}

fn type_of(kind: Kind) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(match kind {
        Kind::Field => "DataCompositionField",
        Kind::Parameter => "DataCompositionParameter",
    })
}

fn make(kind: Kind, path: Str) -> Value {
    match type_of(kind) {
        Some(ty) => Value::Object(Rc::new(PathValue { ty, kind, path })),
        None => Value::Undefined,
    }
}

pub fn new_field(path: &str) -> Value {
    make(Kind::Field, Str::from(path))
}

pub fn new_parameter(name: &str) -> Value {
    make(Kind::Parameter, Str::from(name))
}

pub fn field_path(v: &Value) -> Option<String> {
    path_of(v, Kind::Field)
}

pub(crate) fn path_of(v: &Value, kind: Kind) -> Option<String> {
    let p = v.as_object()?.as_any().downcast_ref::<PathValue>()?;
    (p.kind == kind).then(|| p.path.to_string_lossy())
}

fn arg_path(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Str> {
    match a {
        None => Ok(Str::from("")),
        Some(a) => match arg_value(ex, Some(a))? {
            Value::Undefined => Ok(Str::from("")),
            Value::String(s) => Ok(s),
            _ => Err(type_mismatch(1).into()),
        },
    }
}

fn field_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Str> {
    let Some(a) = a else {
        return Ok(Str::from(""));
    };
    match arg_value(ex, Some(a))? {
        Value::Undefined => Ok(Str::from("")),
        Value::String(s) => Ok(s),
        Value::Number(_) | Value::Date(_) => Err(bsl_vm::HostError::not_implemented(
            "ПолеКомпоновкиДанных",
            "конструктор: число или дата",
        )
        .into()),
        v => Ok(ex.present(&v)?),
    }
}

pub(crate) fn construct_field(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let p = field_arg(ex, args.first())?;
    Ok(make(Kind::Field, p))
}

pub(crate) fn construct_parameter(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let p = arg_path(ex, args.first())?;
    Ok(make(Kind::Parameter, p))
}

impl PathValue {
    fn type_name(&self) -> &'static str {
        platform_catalog::catalog()
            .type_info(self.ty)
            .name_ru
            .as_str()
    }
}

impl HostObject for PathValue {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented(self.type_name(), "свойство").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented(self.type_name(), "свойство").into())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::not_implemented(self.type_name(), "метод").into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(self.path.clone()))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<PathValue>()?;
        Some(o.kind == self.kind && o.path == self.path)
    }
    fn boost_hash(&self) -> Option<i32> {
        let mut h: i32 = 0;
        for u in self.path.units() {
            h = h.wrapping_mul(31).wrapping_add(i32::from(*u));
        }
        Some(h)
    }
    fn is_empty_value(&self) -> bool {
        self.path.units().is_empty()
    }
}

pub const BALANCE_PERIODS: [(&str, &str); 10] = [
    ("ПериодСекунда", "Период, секунда"),
    ("ПериодМинута", "Период, минута"),
    ("ПериодЧас", "Период, час"),
    ("ПериодДень", "Период, день"),
    ("ПериодНеделя", "Период, неделя"),
    ("ПериодДекада", "Период, декада"),
    ("ПериодМесяц", "Период, месяц"),
    ("ПериодКвартал", "Период, квартал"),
    ("ПериодПолугодие", "Период, полугодие"),
    ("ПериодГод", "Период, год"),
];

pub(crate) const TYPE_ALIAS: bsl_vm::MemberId = bsl_vm::MemberId(u32::MAX - 1);

pub(crate) fn find_type_alias(name: &str) -> Option<bsl_vm::MemberId> {
    let key = bsl_prim::fold_name(name);
    ["Тип", "Type"]
        .iter()
        .any(|n| bsl_prim::fold_name(n) == key)
        .then_some(TYPE_ALIAS)
}

pub(crate) fn type_alias_kind(m: bsl_vm::MemberId) -> Option<bsl_vm::MemberKind> {
    (m == TYPE_ALIAS).then_some(bsl_vm::MemberKind::Property {
        readable: true,
        writable: false,
    })
}
