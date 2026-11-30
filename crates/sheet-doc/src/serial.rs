use bsl_lib::xdto::QName;
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec, XdtoCodec, XdtoCtx, XdtoData};
use bsl_vm::{Exception, Execution, HostError, ObjRef, Value};

pub(crate) struct Refused;

fn refuse(ex: &mut Execution, what: &str) -> Exception {
    ex.error(HostError::not_implemented("ТабличныйДокумент", what))
}

impl ValueCodec for Refused {
    fn internal_write(
        &self,
        ex: &mut Execution,
        _: &ObjRef,
        _: &mut InternalWriter,
    ) -> Result<Option<Vec<brace::Node>>, Exception> {
        Err(refuse(ex, "внутренняя сериализация"))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        _: &[brace::Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(refuse(ex, "внутренняя сериализация"))
    }
}

impl XdtoCodec for Refused {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        _: &ObjRef,
        _: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        Err(refuse(ex, "сериализация XDTO"))
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        _: &XdtoData,
        _: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        Err(refuse(ex, "сериализация XDTO"))
    }

    fn xdto_type(&self) -> QName {
        QName::new(crate::xml::NS, "SpreadsheetDocument")
    }
}
