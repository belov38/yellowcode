use std::any::Any;
use std::rc::Rc;

use bsl_prim::{BslDate, Number, Str};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostObject, MemberId, TypeId,
    Value as VmValue,
};
use onec_client::{Array, Date, Decimal, Map, Structure, Value};

pub(super) const SERVER_VALUE_RU: &str = "ЗначениеСервера";
pub(super) const SERVER_VALUE_EN: &str = "ServerValue";

pub(super) struct ServerValue {
    pub(super) ty: TypeId,
    pub(super) value: Option<Value>,
    pub(super) what: String,
}

fn not_here(ex: &mut Execution, what: &str, member: &str) -> Exception {
    let t = format!(
        "{what}.{member}: a value of the server is not looked into on this client (not implemented)"
    );
    super::stop(ex, &t, false)
}

const MAX_DEPTH: usize = 64;

impl HostObject for ServerValue {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        Err(not_here(ex, &self.what, name))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(CallError::Exc(not_here(ex, &self.what, "?")))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(CallError::Exc(not_here(ex, &self.what, "?")))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(CallError::Exc(not_here(ex, &self.what, "?")))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.what.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<ServerValue>()?;
        Some(self.value.is_some() && self.value == other.value)
    }
}

fn what_of(v: &Value) -> String {
    v.type_name()
        .map_or_else(|| "Неопределено".to_string(), |t| t.to_string())
}

pub(super) fn server_value(ty: TypeId, value: Option<Value>, what: &str) -> VmValue {
    VmValue::Object(Rc::new(ServerValue {
        ty,
        value,
        what: what.to_string(),
    }))
}

fn date_to_vm(d: &Date) -> VmValue {
    let t = d.to_string();
    let part = |a: usize, b: usize| t.get(a..b).and_then(|p| p.parse::<u32>().ok());
    let parts = (
        part(0, 4),
        part(5, 7),
        part(8, 10),
        part(11, 13),
        part(14, 16),
        part(17, 19),
    );
    match parts {
        (Some(y), Some(mo), Some(da), Some(h), Some(mi), Some(s)) => {
            VmValue::Date(BslDate::from_parts(y, mo, da, h, mi, s).unwrap_or(BslDate::EMPTY))
        }
        _ => VmValue::Date(BslDate::EMPTY),
    }
}

pub(super) fn to_vm(v: &Value, server: TypeId) -> VmValue {
    match v {
        Value::Undefined => VmValue::Undefined,
        Value::Null => VmValue::Null,
        Value::Bool(b) => VmValue::Bool(*b),
        Value::Number(n) => match Number::parse(n.as_str()) {
            Some(n) => VmValue::Number(n),
            None => server_value(server, Some(v.clone()), "Число"),
        },
        Value::String(s) => VmValue::String(Str::from(s.as_str())),
        Value::Date(d) => date_to_vm(d),
        Value::Array(a) if !a.fixed => {
            bsl_stdlib::new_array(a.items.iter().map(|x| to_vm(x, server)).collect())
        }
        Value::Structure(s) if !s.is_fixed() => bsl_stdlib::new_structure(
            s.props()
                .iter()
                .map(|(k, x)| (k.as_str(), to_vm(x, server)))
                .collect(),
        ),
        other => server_value(server, Some(other.clone()), &what_of(other)),
    }
}

pub(super) fn no_wire(ex: &mut Execution, v: &VmValue) -> String {
    let t = ex
        .runtime()
        .types()
        .presentation(v.type_id(), bsl_vm::Lang::Ru)
        .to_string();
    format!("a value of the type {t} is not sent to the server by this client (not implemented)")
}

pub(super) fn from_vm(ex: &mut Execution, v: &VmValue) -> Result<Value, String> {
    from_vm_at(ex, v, 0)
}

fn from_vm_at(ex: &mut Execution, v: &VmValue, depth: usize) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err(format!(
            "the collections are nested deeper than {MAX_DEPTH} (a collection inside itself?)"
        ));
    }
    let from_vm = |ex: &mut Execution, x: &VmValue| from_vm_at(ex, x, depth + 1);
    Ok(match v {
        VmValue::Undefined => Value::Undefined,
        VmValue::Null => Value::Null,
        VmValue::Bool(b) => Value::Bool(*b),
        VmValue::Number(n) => {
            Value::Number(Decimal::parse(&n.to_xml_string()).map_err(|e| e.to_string())?)
        }
        VmValue::String(s) => Value::String(s.to_string_lossy()),
        VmValue::Date(d) => {
            let t = d.to_xml_string();
            Value::Date(Date::parse(&t).map_err(|e| e.to_string())?)
        }
        VmValue::Object(o) => {
            if let Some(s) = o.as_any().downcast_ref::<ServerValue>() {
                return s.value.clone().ok_or_else(|| {
                    format!(
                        "{}: a value the client did not read is not sent to the server",
                        s.what
                    )
                });
            }
            if let Some(items) = bsl_stdlib::array_items(v) {
                let items = items
                    .iter()
                    .map(|x| from_vm(ex, x))
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(Value::Array(Array::new(items)));
            }
            if let Some(fields) = bsl_stdlib::structure_fields(v) {
                let mut s = Structure::new();
                for (k, x) in fields {
                    let x = from_vm(ex, &x)?;
                    s.insert(&k, x).map_err(|e| e.to_string())?;
                }
                return Ok(Value::Structure(s));
            }
            if let Some(pairs) = bsl_stdlib::map_pairs(v) {
                let mut m = Map::new();
                for (k, x) in pairs {
                    let (k, x) = (from_vm(ex, &k)?, from_vm(ex, &x)?);
                    m.insert(k, x).map_err(|e| e.to_string())?;
                }
                return Ok(Value::Map(m));
            }
            return Err(no_wire(ex, v));
        }
        VmValue::Type(_) => return Err(no_wire(ex, v)),
    })
}

pub(super) fn arg_value(ex: &mut Execution, a: &Arg) -> Result<VmValue, bsl_vm::Exception> {
    match a {
        Arg::Val(v) => Ok(v.clone()),
        Arg::Place(p) => p.clone().get(ex),
        Arg::Omitted => Ok(VmValue::Undefined),
    }
}
