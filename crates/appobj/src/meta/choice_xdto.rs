use super::choice::{new_parameter, parameter_of};
use bsl_lib::xdto::QName;
use bsl_stdlib::{XdtoCodec, XdtoCtx, XdtoData};
use bsl_vm::{Exception, Execution, ObjRef, Value};
use std::sync::Arc;

const APP: &str = "http://v8.1c.ru/8.2/managed-application/core";

struct ParameterCodec;

impl XdtoCodec for ParameterCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some((name, value)) = parameter_of(v) else {
            return Err(s.mismatch(ex));
        };
        let name = s.to_data(ex, &name)?;
        let value = s.to_data(ex, &value)?;
        Ok(XdtoData::Object {
            ty: self.xdto_type(),
            props: vec![
                ("name".to_string(), vec![name]),
                ("value".to_string(), vec![value]),
            ],
        })
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        let XdtoData::Object { props, .. } = d else {
            return Err(s.mismatch(ex));
        };
        let mut of = |ex: &mut Execution, name: &str| -> Result<Value, Exception> {
            let item = props
                .iter()
                .find(|(n, _)| n == name)
                .and_then(|(_, items)| items.first());
            match item {
                Some(d) => s.from_data(ex, d),
                None => Ok(Value::Undefined),
            }
        };
        let name = match of(ex, "name")? {
            Value::Undefined => Value::from(""),
            name => name,
        };
        let value = of(ex, "value")?;
        new_parameter(name, value).map_err(|e| ex.call_error(e))
    }

    fn xdto_type(&self) -> QName {
        QName {
            ns: APP.to_string(),
            name: "ChoiceParameterItem".to_string(),
        }
    }
}

pub(super) fn register() {
    if let Some(t) = platform_catalog::catalog().find_type("ПараметрВыбора") {
        let _ = bsl_stdlib::register_xdto_codec(t, Arc::new(ParameterCodec));
    }
}
