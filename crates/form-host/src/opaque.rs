use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_stdlib::formatted_html::{self as html, Paragraph};
use platform_catalog::TypeIdx;

use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef,
    RetainedMemory, TypeId, Value,
};

use crate::names::type_idx;

pub(crate) struct Opaque {
    name: String,
    ty: Option<TypeIdx>,
    document: Option<String>,
    paras: html::SharedParagraphs,
    unseen: html::UnseenHtml,
    sheet: RefCell<Option<Value>>,
}

pub(crate) fn sheet(v: &Value) -> Option<Value> {
    let Value::Object(o) = v else { return None };
    o.as_any()
        .downcast_ref::<Opaque>()
        .and_then(|d| d.sheet.borrow().clone())
}

pub(crate) fn made_sheet(ex: &mut Execution, v: &Value) -> Result<Option<Value>, Exception> {
    let Value::Object(o) = v else { return Ok(None) };
    let Some(d) = o.as_any().downcast_ref::<Opaque>() else {
        return Ok(None);
    };
    if !d.is_sheet() {
        return Ok(None);
    }
    d.sheet_doc(ex).map(|o| Some(Value::Object(o)))
}

const DOCUMENT_METHODS: [(&str, &str); 6] = [
    ("УстановитьHTML", "SetHTML"),
    ("ПолучитьHTML", "GetHTML"),
    ("ПолучитьТекст", "GetText"),
    ("Элементы", "Items"),
    ("Добавить", "Add"),
    ("Удалить", "Delete"),
];
const DOCUMENT_BASE: u32 = 0x4000_0000;

pub(crate) fn value(type_name: &str) -> Value {
    Value::Object(Rc::new(Opaque {
        name: type_name.to_string(),
        ty: type_of(type_name),
        document: None,
        paras: Rc::new(RefCell::new(None)),
        unseen: Rc::new(std::cell::Cell::new((None, 0))),
        sheet: RefCell::new(None),
    }) as ObjRef)
}

pub(crate) fn formatted_document(type_name: &str, id: String) -> Value {
    Value::Object(Rc::new(Opaque {
        name: type_name.to_string(),
        ty: type_of(type_name),
        document: Some(id),
        paras: Rc::new(RefCell::new(None)),
        unseen: Rc::new(std::cell::Cell::new((None, 0))),
        sheet: RefCell::new(None),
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

fn type_of(name: &str) -> Option<TypeIdx> {
    let local = name.rsplit(':').next().unwrap_or(name);
    let known = match local {
        "base64Binary" => "ДвоичныеДанные",
        "FlowchartContextType" => "ГрафическаяСхема",
        "SettingsComposer" => "КомпоновщикНастроекКомпоновкиДанных",
        _ => local,
    };
    platform_catalog::catalog().find_type(&bsl_prim::fold_name(known))
}

impl Opaque {
    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(&format!("РеквизитФормы<{}>", self.name), what)
    }

    fn member(&self, m: MemberId) -> &'static str {
        self.ty
            .and_then(|t| crate::names::member_ru(t, m))
            .unwrap_or("?")
    }

    fn document_method(&self, m: MemberId) -> Option<u32> {
        if let Some(i) = m.0.checked_sub(DOCUMENT_BASE) {
            return Some(i);
        }
        self.document.as_ref()?;
        let name = self.member(m);
        let i = DOCUMENT_METHODS.iter().position(|(ru, _)| *ru == name)?;
        u32::try_from(i).ok()
    }

    fn is_sheet(&self) -> bool {
        self.name.rsplit(':').next() == Some("SpreadsheetDocument")
    }

    fn sheet_doc(&self, ex: &mut Execution) -> Result<ObjRef, Exception> {
        if let Some(Value::Object(o)) = self.sheet.borrow().as_ref() {
            return Ok(o.clone());
        }
        let doc = ex.construct_by_name("ТабличныйДокумент", &mut [])?;
        let Value::Object(o) = &doc else {
            return Err(ex.error(self.refuse("ТабличныйДокумент")));
        };
        let o = o.clone();
        *self.sheet.borrow_mut() = Some(doc);
        Ok(o)
    }

    fn made_sheet(&self) -> Option<ObjRef> {
        match self.sheet.borrow().as_ref() {
            Some(Value::Object(o)) => Some(o.clone()),
            _ => None,
        }
    }
}

impl HostObject for Opaque {
    fn type_id(&self) -> TypeId {
        if self.is_sheet() {
            return TypeId::of_catalog(type_idx("ТабличныйДокумент"));
        }
        TypeId::of_catalog(self.ty.unwrap_or_else(|| type_idx("Структура")))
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
        if self.is_sheet() {
            let doc = self.sheet_doc(ex)?;
            return doc.find_member_guarded(ex, name);
        }
        if self.document.is_some() {
            let n = bsl_prim::fold_name(name);
            if let Some(i) = DOCUMENT_METHODS
                .iter()
                .position(|(ru, en)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
            {
                return Ok(u32::try_from(i).ok().map(|i| MemberId(DOCUMENT_BASE + i)));
            }
        }
        if let Some(t) = self.ty
            && platform_catalog::catalog()
                .find_member(t, &bsl_prim::fold_name(name))
                .is_none()
        {
            return Ok(None);
        }
        Err(ex.error(self.refuse(name)))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if let Some(doc) = self.made_sheet() {
            return doc.member_kind(m);
        }
        let (min, max) = match self.document_method(m)? {
            3 => {
                return Some(MemberKind::Property {
                    readable: true,
                    writable: false,
                });
            }
            0 => (1, 2),
            1 => (2, 2),
            2 => (0, 2),
            4 => (1, 2),
            5 => (0, 2),
            _ => return None,
        };
        Some(MemberKind::Method {
            is_function: matches!(self.document_method(m), Some(2 | 4)),
            min_args: min,
            max_args: Some(max),
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if self.is_sheet() {
            return self.sheet_doc(ex)?.get(ex, m);
        }
        if self.document.is_some() && self.document_method(m) == Some(3) {
            return Ok(html::paragraph_items(
                self.paras.clone(),
                self.unseen.clone(),
            ));
        }
        Err(self.refuse(self.member(m)).into())
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if self.is_sheet() {
            return self.sheet_doc(ex)?.set(ex, m, v);
        }
        Err(self.refuse(self.member(m)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if self.is_sheet() {
            return self.sheet_doc(ex)?.call(ex, m, args);
        }
        match self.document_method(m) {
            Some(0) if self.document.is_some() => {
                let (paras, plain) = html::set_html_args(ex, args)?;
                *self.paras.borrow_mut() = paras;
                html::new_epoch(&self.unseen, plain.then_some("из строк текста без тегов"));
                Ok(Value::Undefined)
            }
            Some(1) if self.document.is_some() && self.unseen.get().0.is_some() => Err(self
                .refuse(&format!(
                    "ПолучитьHTML документа {}",
                    self.unseen.get().0.unwrap_or_default()
                ))
                .into()),
            Some(1) if self.document.is_some() => {
                let paras = self.paras.borrow().clone();
                html::get_html_args(ex, args, paras.as_deref().unwrap_or_default())
            }
            Some(4) if self.document.is_some() => html::add_args(ex, args, &self.paras),
            Some(5) if self.document.is_some() => {
                if args.iter().any(|a| !matches!(a, Arg::Omitted)) {
                    return Err(self.refuse("Удалить с закладками").into());
                }
                *self.paras.borrow_mut() = None;
                html::new_epoch(&self.unseen, None);
                Ok(Value::Undefined)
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
            _ => Err(self.refuse(self.member(m)).into()),
        }
    }
}
