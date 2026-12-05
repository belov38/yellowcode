use crate::bind::{arg_value, type_mismatch};
use crate::collections::not_implemented;
use crate::typedesc::idx;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, RetainedMemory, TypeId,
    TypeIdx, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const TYPE: &str = "ФорматированныйДокумент";

pub(super) fn type_idx() -> TypeIdx {
    idx("FormattedDocument")
}

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

pub(crate) struct Document {
    text: RefCell<String>,
}

pub fn is_made_by_code(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.as_any().downcast_ref::<Document>().is_some())
}

pub(super) fn ctor(_: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(refuse("Новый: параметры").into());
    }
    Ok(Value::Object(Rc::new(Document {
        text: RefCell::new(String::new()),
    })))
}

fn member(t: TypeIdx, m: MemberId) -> Option<(bool, &'static str)> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| (false, p.name_ru.as_str())),
        Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.as_str())),
    }
}

impl Document {
    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match ru {
            "УстановитьHTML" => {
                if args.len() > 2 {
                    return Err(refuse("УстановитьHTML: больше двух параметров").into());
                }
                match arg_value(ex, args.first())? {
                    Value::Undefined => {}
                    Value::String(s) if s.is_empty() => {}
                    _ => return Err(refuse("УстановитьHTML: непустой HTML").into()),
                }
                let pictures = arg_value(ex, args.get(1))?;
                if !crate::structure_fields(&pictures).is_some_and(|f| f.is_empty()) {
                    return Err(refuse("УстановитьHTML: картинки не пустая Структура").into());
                }
                self.text.borrow_mut().clear();
                Ok(Value::Undefined)
            }
            "УстановитьФорматированнуюСтроку" => {
                if args.len() > 1 {
                    return Err(
                        refuse("УстановитьФорматированнуюСтроку: больше одного параметра").into(),
                    );
                }
                let v = arg_value(ex, args.first())?;
                match super::formatted::plain_text(&v) {
                    None => Err(type_mismatch(1).into()),
                    Some(None) => {
                        Err(refuse("УстановитьФорматированнуюСтроку: строка с оформлением").into())
                    }
                    Some(Some(text)) => {
                        ex.reserve((text.len() as u64).saturating_mul(2))?;
                        *self.text.borrow_mut() = text;
                        Ok(Value::Undefined)
                    }
                }
            }
            "ПолучитьТекст" if args.iter().all(|a| matches!(a, Arg::Omitted)) => {
                Ok(Value::String(Str::from(self.text.borrow().as_str())))
            }
            _ => Err(refuse(ru).into()),
        }
    }
}

impl HostObject for Document {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.bytes(self.text.borrow().capacity() as u64)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(TYPE)))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(type_idx(), m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(type_idx(), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(type_idx(), m) {
            Some((true, ru)) => self.call_method(ex, ru, args),
            _ => Err(not_implemented(type_idx(), m).into()),
        }
    }
}
