use bsl_lib::xdto::QName;
use bsl_prim::Str;
use bsl_stdlib::{XdtoCodec, XdtoCtx, XdtoData};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, TypeId,
    TypeIdx, Value,
};
use std::any::Any;
use std::rc::Rc;

const DCSCOR: &str = "http://v8.1c.ru/8.1/data-composition-system/core";

pub(crate) struct DcsId {
    ty: TypeIdx,
    text: String,
}

fn type_idx() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("DataCompositionID")
}

pub(crate) fn new_id(text: &str) -> Value {
    match type_idx() {
        Some(ty) => Value::Object(Rc::new(DcsId {
            ty,
            text: text.to_string(),
        })),
        None => Value::Undefined,
    }
}

pub(crate) fn text_of(v: &Value) -> Option<&str> {
    Some(
        v.as_object()?
            .as_any()
            .downcast_ref::<DcsId>()?
            .text
            .as_str(),
    )
}

fn fold(s: &str) -> String {
    s.to_lowercase()
}

impl HostObject for DcsId {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented("ИдентификаторКомпоновкиДанных", "свойство").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented("ИдентификаторКомпоновкиДанных", "свойство").into())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::not_implemented("ИдентификаторКомпоновкиДанных", "метод").into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.text.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<DcsId>()?;
        Some(fold(&o.text) == fold(&self.text))
    }
    fn boost_hash(&self) -> Option<i32> {
        let mut h: i32 = 0;
        for c in fold(&self.text).chars() {
            h = h.wrapping_mul(31).wrapping_add(c as i32);
        }
        Some(h)
    }
}

pub(crate) struct IdCodec;

impl XdtoCodec for IdCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(id) = v.as_any().downcast_ref::<DcsId>() else {
            return Err(s.mismatch(ex));
        };
        Ok(XdtoData::Value {
            projection: None,
            ty: self.xdto_type(),
            value: Value::from(id.text.as_str()),
            lexical: id.text.clone(),
        })
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        match d {
            XdtoData::Value { lexical, .. } => Ok(new_id(lexical)),
            _ => Err(s.mismatch(ex)),
        }
    }

    fn xdto_type(&self) -> QName {
        QName {
            ns: DCSCOR.to_string(),
            name: "ID".to_string(),
        }
    }
}

pub(crate) fn register() {
    if let Some(t) = type_idx() {
        let _ = bsl_stdlib::register_xdto_codec(t, std::sync::Arc::new(IdCodec));
    }
}
