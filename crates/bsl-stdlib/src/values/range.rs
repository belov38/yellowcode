use crate::bind::{arg_value, msg};
use crate::collections::{not_implemented, property_name, property_ru, type_name};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeImpl, Value,
};
use std::any::Any;
use std::cmp::Ordering;
use std::rc::Rc;
use std::sync::Arc;

const TYPE_BEGIN: &str = "backend:IDS_ERR_RANGECTOR_TYPEBEGIN";
const UNDEFINED: &str = "backend:IDS_ERR_RANGECTOR_UNDEFINEDPARAMS";
const DIFFERENT: &str = "backend:IDS_ERR_RANGECTOR_DIFFERENTTYPES";
const LEFT_GREATER: &str = "backend:IDS_ERR_RANGECTOR_LEFT_GREATER_THAN_RIGHT";
const MUTABLE: &str = "core85:IDS_VALUE_IS_FILLED_ERROR_DESCR_MUTABLE_TYPE";

fn ty() -> platform_catalog::TypeIdx {
    crate::typedesc::idx("Range")
}

pub(crate) struct Range {
    start: Value,
    end: Value,
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        ty(),
        TypeImpl {
            ctor: Some(Arc::new(|ex, args| {
                if args.len() > 2 {
                    return Err(HostError::not_implemented(
                        "Диапазон",
                        "Новый: больше двух параметров",
                    )
                    .into());
                }
                let start = arg_value(ex, args.first())?;
                let end = arg_value(ex, args.get(1))?;
                new_range(start, end)
            })),
        },
    );
}

fn bound(v: &Value) -> bool {
    matches!(v, Value::Undefined | Value::Number(_) | Value::Date(_))
}

pub(crate) fn new_range(start: Value, end: Value) -> CallResult<Value> {
    if !bound(&start) {
        return Err(HostError::key(TYPE_BEGIN).into());
    }
    if !bound(&end) {
        return Err(HostError::not_implemented("Диапазон", "Новый: тип конца диапазона").into());
    }
    let order = match (&start, &end) {
        (Value::Undefined, Value::Undefined) => return Err(HostError::key(UNDEFINED).into()),
        (Value::Number(a), Value::Number(b)) => a.cmp(b),
        (Value::Date(a), Value::Date(b)) => a.cmp(b),
        (Value::Undefined, _) | (_, Value::Undefined) => Ordering::Less,
        _ => return Err(HostError::key(DIFFERENT).into()),
    };
    if order == Ordering::Greater {
        return Err(HostError::key(LEFT_GREATER).into());
    }
    Ok(Value::Object(Rc::new(Range { start, end })))
}

pub(crate) fn raw_range(start: Value, end: Value) -> Value {
    Value::Object(Rc::new(Range { start, end }))
}

fn of(v: &Value) -> Option<&Range> {
    let o: &dyn Any = v.as_object()?.as_ref();
    o.downcast_ref()
}

pub fn range_bounds(v: &Value) -> Option<(Value, Value)> {
    of(v).map(|r| (r.start.clone(), r.end.clone()))
}

impl HostObject for Range {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(ty())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.value(&self.start)?;
        visit.value(&self.end)?;
        Ok(true)
    }
    fn get(&self, _: &mut Execution, member: MemberId) -> CallResult<Value> {
        match property_name(ty(), member) {
            Some("Begin") => Ok(self.start.clone()),
            Some("End") => Ok(self.end.clone()),
            _ => Err(not_implemented(ty(), member).into()),
        }
    }
    fn set(&self, _: &mut Execution, member: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::key(msg::PROP_NOT_WRITABLE)
            .with_arg(property_ru(ty(), member))
            .raw()
            .into())
    }
    fn call(&self, _: &mut Execution, member: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(ty(), member).into())
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, ty())))
    }
    fn filled_check(&self) -> Option<HostError> {
        Some(HostError::key(MUTABLE))
    }
}
