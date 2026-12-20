use crate::bind::{arg_value, key_error, msg, type_mismatch};
use crate::collections::{not_implemented, property_name, property_ru};
use crate::enums::type_by_id;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::TypeIdx;
use std::any::Any;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

#[allow(
    clippy::panic,
    reason = "the embedded catalog has every type listed here"
)]
pub(crate) fn expanded_name_type() -> TypeIdx {
    static T: OnceLock<TypeIdx> = OnceLock::new();
    *T.get_or_init(|| {
        type_by_id("XMLExpandedName").unwrap_or_else(|| panic!("catalog type XMLExpandedName"))
    })
}

pub(crate) struct XmlExpandedName {
    pub(crate) uri: String,
    pub(crate) local: String,
}

impl XmlExpandedName {
    pub(crate) fn clark(&self) -> String {
        format!("{{{}}}{}", self.uri, self.local)
    }
}

pub(crate) fn new_expanded_name(uri: &str, local: &str) -> Value {
    Value::Object(Rc::new(XmlExpandedName {
        uri: uri.to_string(),
        local: local.to_string(),
    }))
}

impl HostObject for XmlExpandedName {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(expanded_name_type())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.clark().as_str())))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = expanded_name_type();
        match property_name(t, m) {
            Some("NamespaceURI") => Ok(Value::from(self.uri.as_str())),
            Some("LocalName") => Ok(Value::from(self.local.as_str())),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = expanded_name_type();
        match property_name(t, m) {
            Some(_) => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(property_ru(t, m))
                .raw()
                .into()),
            None => Err(not_implemented(t, m).into()),
        }
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(expanded_name_type(), m).into())
    }

    fn boost_hash(&self) -> Option<i32> {
        let hash = |s: &str| bsl_prim::boost_hash::string(&s.encode_utf16().collect::<Vec<u16>>());
        Some(
            hash(&self.local)
                .wrapping_mul(5)
                .wrapping_add(hash(&self.uri)),
        )
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<XmlExpandedName>()?;
        Some(o.uri == self.uri && o.local == self.local)
    }
}

fn string_arg(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<String> {
    match arg_value(ex, args.get(i))? {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Err(type_mismatch(i + 1).into()),
    }
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() != 2 {
        return Err(crate::collections::ctor_not_implemented(expanded_name_type()).into());
    }
    let uri = string_arg(ex, args, 0)?;
    let local = string_arg(ex, args, 1)?;
    if !crate::xml::is_ncname(&local) {
        let suffix = format!(" ({})", crate::xdto::text_for(ex, msg::XML_BAD_NAME, &[]));
        return Err(key_error(msg::VALUE_MISMATCH, vec!["2".to_string()], suffix).into());
    }
    Ok(new_expanded_name(&uri, &local))
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        expanded_name_type(),
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
}
