use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, TypeId, Value,
};

use bsl_prim::Str;

use crate::names::type_id;

const TYPE: &str = "ДанныеФормыСтруктура";
const OTHER: &str = "ФормаКлиентскогоПриложения";

pub(super) struct Unread {
    key: String,
    raw: String,
    form_data: bool,
    written: Cell<bool>,
}

pub(super) fn value(key: &str, n: roxmltree::Node, declared: &str) -> Value {
    let source = &n.document().input_text()[n.range()];
    let name = source
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(source.len());
    let head = &source[..source.find('>').unwrap_or(source.len())];
    let own: String = (n.namespaces())
        .filter_map(|ns| Some((ns.name()?, ns.uri())))
        .filter(|(prefix, _)| source.contains(&format!("{prefix}:")))
        .map(|(prefix, uri)| format!(" xmlns:{prefix}=\"{uri}\""))
        .filter(|d| !declared.contains(d.trim_start()) && !head.contains(d.trim_start()))
        .collect();
    let form_data = n
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .is_some_and(|t| t.ends_with(":FormDataStructure"));
    Value::Object(Rc::new(Unread {
        key: key.to_string(),
        raw: format!("{}{own}{}", &source[..name], &source[name..]),
        form_data,
        written: Cell::new(false),
    }) as ObjRef)
}

#[doc(hidden)]
pub fn sample(key: &str) -> Value {
    Value::Object(Rc::new(Unread {
        key: key.to_string(),
        raw: "<v8:Value/>".to_string(),
        form_data: false,
        written: Cell::new(false),
    }) as ObjRef)
}

pub(crate) fn object_written(v: &Value) {
    if let Value::Object(o) = v
        && let Some(u) = o.as_any().downcast_ref::<Unread>()
    {
        u.written.set(true);
    } else if let Some(fields) = bsl_stdlib::structure_fields(v) {
        fields.iter().for_each(|(_, v)| object_written(v));
    } else if let Some(items) = bsl_stdlib::array_items(v) {
        items.iter().for_each(object_written);
    } else if let Some(pairs) = bsl_stdlib::map_pairs(v) {
        for (k, v) in &pairs {
            object_written(k);
            object_written(v);
        }
    }
}

pub(super) fn element(v: &Value, tag: &str) -> Option<String> {
    let Value::Object(o) = v else { return None };
    let raw = &o.as_any().downcast_ref::<Unread>()?.raw;
    let end = raw.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?;
    let was = &raw[1..end];
    let body = &raw[end..];
    Some(match body.strip_suffix(&format!("</{was}>")) {
        Some(body) => format!("<{tag}{body}</{tag}>"),
        None => format!("<{tag}{body}"),
    })
}

impl Unread {
    fn refused(&self) -> HostError {
        let state = if self.written.get() {
            "объект уже записан"
        } else {
            "объект не записан"
        };
        HostError::not_implemented(
            "ПараметрыЗаписи",
            &format!(
                "{}: значение клиента этого типа не читается, {state}",
                self.key
            ),
        )
    }
}

impl HostObject for Unread {
    fn type_id(&self) -> TypeId {
        type_id(if self.form_data { TYPE } else { OTHER })
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        Err(self.refused().into())
    }
    fn find_member(&self, _name: &str) -> Option<MemberId> {
        Some(MemberId(u32::MAX))
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(self.refused().into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(self.refused().into())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(self.refused().into())
    }
    fn index_get(&self, _ex: &mut Execution, _key: &Value) -> CallResult<Value> {
        Err(self.refused().into())
    }
    fn index_set(&self, _ex: &mut Execution, _key: &Value, _v: Value) -> CallResult<()> {
        Err(self.refused().into())
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(1)
    }
    fn iter_get(&self, _ex: &mut Execution, _i: usize) -> CallResult<Value> {
        Err(self.refused().into())
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        if self.form_data {
            return Ok(Some(Str::from(TYPE)));
        }
        Err(self.refused().into())
    }
    fn filled_check(&self) -> Option<HostError> {
        Some(self.refused())
    }
    fn cast_check(&self) -> Option<HostError> {
        Some(self.refused())
    }
    fn type_check(&self) -> Option<HostError> {
        (!self.form_data).then(|| self.refused())
    }
    fn charge_equals(
        &self,
        ex: &mut Execution,
        _other: &dyn HostObject,
    ) -> Result<bool, Exception> {
        if self.form_data {
            return Ok(true);
        }
        Err(ex.error(self.refused()))
    }
}
