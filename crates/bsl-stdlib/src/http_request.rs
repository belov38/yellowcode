use crate::bind::arg_value;
use crate::collections::{is_fixed_map, map_pairs, new_map, not_implemented, type_name};
use crate::typedesc::idx;
use crate::values::{binary_data_bytes, new_binary_data};
use bsl_lib::codec::{self, Encoding, EncodingName};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeIdx, TypeImpl, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "HTTPЗапрос";

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

pub(crate) fn register(reg: &mut Registry) {
    reg.type_impl(
        idx("HTTPRequest"),
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
}

struct Body {
    bytes: Vec<u8>,
    utf8_text: Option<Str>,
}

struct Request {
    address: Str,
    headers: Value,
    body: RefCell<Option<Body>>,
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 2 {
        return Err(refuse("Новый: больше двух параметров").into());
    }
    let address = match arg_value(ex, args.first())? {
        Value::String(s) => s,
        Value::Undefined if args.is_empty() => Str::from(""),
        _ => return Err(refuse("Новый: адрес ресурса не строка или пропущен").into()),
    };
    let headers = match arg_value(ex, args.get(1))? {
        Value::Undefined => new_map(),
        v if map_pairs(&v).is_some() && !is_fixed_map(&v) => v,
        _ => return Err(refuse("Новый: заголовки не Соответствие").into()),
    };
    Ok(Value::Object(Rc::new(Request {
        address,
        headers,
        body: RefCell::new(None),
    })))
}

fn body_encoding(
    ex: &mut Execution,
    enc: Option<&Arg>,
    bom: Option<&Arg>,
) -> CallResult<(Encoding, bool)> {
    let e = arg_value(ex, enc)?;
    let b = arg_value(ex, bom)?;
    let utf8 = crate::enums::as_enum_value(&e)
        .is_some_and(|v| v.type_idx() == idx("TextEncoding") && v.name_en() == "UTF8");
    let use_bom = crate::enums::as_enum_value(&b)
        .is_some_and(|v| v.type_idx() == idx("ByteOrderMarkUse") && v.name_en() == "Use");
    match (&e, &b) {
        (Value::Undefined, Value::Undefined) => Ok((Encoding::Utf8, false)),
        (Value::String(s), Value::Undefined) if s.to_string_lossy() == "windows-1251" => {
            codec::resolve(EncodingName::Named(s.units()), &codec::CodePages::STAND)
                .map(|(e, _)| (e, false))
                .map_err(|_| {
                    refuse("УстановитьТелоИзСтроки: кодировка и BOM вне наблюдений").into()
                })
        }
        _ if utf8 && use_bom => Ok((Encoding::Utf8, true)),
        _ => Err(refuse("УстановитьТелоИзСтроки: кодировка и BOM вне наблюдений").into()),
    }
}

impl Request {
    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match ru {
            "УстановитьТелоИзСтроки" => {
                if args.len() > 3 {
                    return Err(refuse("УстановитьТелоИзСтроки: больше трёх параметров").into());
                }
                let text = match arg_value(ex, args.first())? {
                    Value::String(s) => s,
                    _ => return Err(refuse("УстановитьТелоИзСтроки: тело не строка").into()),
                };
                let (enc, bom) = body_encoding(ex, args.get(1), args.get(2))?;
                let bytes = codec::string_to_bytes(text.units(), enc, bom);
                let utf8_text = (enc == Encoding::Utf8 && !bom).then_some(text);
                *self.body.borrow_mut() = Some(Body { bytes, utf8_text });
                Ok(Value::Undefined)
            }
            "УстановитьТелоИзДвоичныхДанных" => {
                if args.len() > 1 {
                    return Err(
                        refuse("УстановитьТелоИзДвоичныхДанных: больше одного параметра").into(),
                    );
                }
                let v = arg_value(ex, args.first())?;
                let Some(b) = binary_data_bytes(&v) else {
                    return Err(refuse("УстановитьТелоИзДвоичныхДанных: не ДвоичныеДанные").into());
                };
                *self.body.borrow_mut() = Some(Body {
                    bytes: b.to_vec(),
                    utf8_text: None,
                });
                Ok(Value::Undefined)
            }
            "ПолучитьТелоКакСтроку" if args.is_empty() => {
                match self.body.borrow().as_ref() {
                    None => Ok(Value::Undefined),
                    Some(Body {
                        utf8_text: Some(s), ..
                    }) => Ok(Value::String(s.clone())),
                    Some(_) => Err(refuse("ПолучитьТелоКакСтроку: тело не из строки UTF-8").into()),
                }
            }
            "ПолучитьТелоКакДвоичныеДанные" if args.is_empty() => {
                match self.body.borrow().as_ref() {
                    None => Ok(Value::Undefined),
                    Some(b) => Ok(new_binary_data(b.bytes.clone())),
                }
            }
            _ => Err(refuse(ru).into()),
        }
    }
}

fn member(t: TypeIdx, m: MemberId) -> Option<(bool, &'static str)> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| (false, p.name_ru.as_str())),
        Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.as_str())),
    }
}

impl HostObject for Request {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.string(&self.address)?;
        visit.value(&self.headers)?;
        if let Some(b) = self.body.borrow().as_ref() {
            visit.bytes(b.bytes.len() as u64)?;
            if let Some(s) = &b.utf8_text {
                visit.string(s)?;
            }
        }
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(idx("HTTPRequest"))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, idx("HTTPRequest"))))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = idx("HTTPRequest");
        match member(t, m) {
            Some((false, "АдресРесурса")) => Ok(Value::String(self.address.clone())),
            Some((false, "Заголовки")) => Ok(self.headers.clone()),
            _ => Err(not_implemented(t, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(idx("HTTPRequest"), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = idx("HTTPRequest");
        match member(t, m) {
            Some((true, ru)) => self.call_method(ex, ru, args),
            _ => Err(not_implemented(t, m).into()),
        }
    }
}
