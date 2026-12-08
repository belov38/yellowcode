use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_stdlib::formatted_html::{self as html, Paragraph};

use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef,
    RetainedMemory, TypeId, Value,
};

use crate::names::type_idx;

pub(crate) struct Opaque {
    name: String,
    document: Option<String>,
    paras: RefCell<Option<Vec<Paragraph>>>,
    plain: std::cell::Cell<bool>,
}

const DOCUMENT_METHODS: [(&str, &str); 3] = [
    ("УстановитьHTML", "SetHTML"),
    ("ПолучитьHTML", "GetHTML"),
    ("ПолучитьТекст", "GetText"),
];
const DOCUMENT_BASE: u32 = 0x4000_0000;

pub(crate) fn value(type_name: &str) -> Value {
    Value::Object(Rc::new(Opaque {
        name: type_name.to_string(),
        document: None,
        paras: RefCell::new(None),
        plain: std::cell::Cell::new(false),
    }) as ObjRef)
}

pub(crate) fn formatted_document(type_name: &str, id: String) -> Value {
    Value::Object(Rc::new(Opaque {
        name: type_name.to_string(),
        document: Some(id),
        paras: RefCell::new(None),
        plain: std::cell::Cell::new(false),
    }) as ObjRef)
}

pub(crate) fn document_paragraphs(v: &Value) -> Option<Vec<Paragraph>> {
    let Value::Object(o) = v else { return None };
    o.as_any()
        .downcast_ref::<Opaque>()
        .filter(|d| d.document.is_some())
        .and_then(|d| d.paras.borrow().clone())
}

pub(crate) fn type_name(v: &Value) -> Option<&str> {
    let Value::Object(o) = v else { return None };
    o.as_any().downcast_ref::<Opaque>().map(|d| d.name.as_str())
}

pub(crate) fn document_id(v: &Value) -> Option<&str> {
    let Value::Object(o) = v else { return None };
    o.as_any()
        .downcast_ref::<Opaque>()
        .and_then(|d| d.document.as_deref())
}

fn member(m: MemberId) -> &'static str {
    crate::names::member_ru(type_idx("Структура"), m).unwrap_or("?")
}

impl Opaque {
    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(&format!("РеквизитФормы<{}>", self.name), what)
    }
}

impl HostObject for Opaque {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx("Структура"))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        if let Some(paras) = self.paras.borrow().as_deref() {
            visit.bytes(html::paragraphs_bytes(paras))?;
        }
        Ok(false)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        if self.document.is_some() {
            let n = bsl_prim::fold_name(name);
            if let Some(i) = DOCUMENT_METHODS
                .iter()
                .position(|(ru, en)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
            {
                return Ok(u32::try_from(i).ok().map(|i| MemberId(DOCUMENT_BASE + i)));
            }
        }
        Err(ex.error(self.refuse(name)))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (min, max) = match m.0.checked_sub(DOCUMENT_BASE)? {
            0 => (1, 2),
            1 => (2, 2),
            2 => (0, 2),
            _ => return None,
        };
        Some(MemberKind::Method {
            is_function: m.0 == DOCUMENT_BASE + 2,
            min_args: min,
            max_args: Some(max),
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.refuse(member(m)).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(self.refuse(member(m)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m.0.checked_sub(DOCUMENT_BASE) {
            Some(0) if self.document.is_some() => {
                let (paras, plain) = html::set_html_args(ex, args)?;
                *self.paras.borrow_mut() = paras;
                self.plain.set(plain);
                Ok(Value::Undefined)
            }
            Some(1) if self.document.is_some() && self.plain.get() => Err(self
                .refuse("ПолучитьHTML документа из текста без тегов")
                .into()),
            Some(1) if self.document.is_some() => {
                let paras = self.paras.borrow().clone();
                match paras {
                    Some(paras) => html::get_html_args(ex, args, &paras),
                    None => Err(self.refuse("ПолучитьHTML пустого документа").into()),
                }
            }
            Some(2)
                if self.document.is_some() && args.iter().any(|a| !matches!(a, Arg::Omitted)) =>
            {
                Err(self.refuse("ПолучитьТекст с закладками").into())
            }
            Some(2) if self.document.is_some() => {
                let text = self
                    .paras
                    .borrow()
                    .as_deref()
                    .map(html::text_of_paragraphs)
                    .unwrap_or_default();
                Ok(Value::String(bsl_prim::Str::from(text.as_str())))
            }
            _ => Err(self.refuse(member(m)).into()),
        }
    }
}
