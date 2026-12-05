use crate::bind::{arg_str, with_other};
use crate::collections::{ctor_not_implemented, method_name, not_implemented};
use crate::enums::type_by_id;
use bsl_lib::xml::xslt::{Error as XsltErr, Stylesheet, XsltError};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    TypeIdx, TypeImpl, Value,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

#[allow(
    clippy::panic,
    reason = "the embedded catalog has the type XSLTransform"
)]
fn xsl_type() -> TypeIdx {
    static T: OnceLock<TypeIdx> = OnceLock::new();
    *T.get_or_init(|| {
        type_by_id("XSLTransform").unwrap_or_else(|| panic!("catalog type XSLTransform"))
    })
}

const ALIAS_LOAD: MemberId = MemberId(u32::MAX - 10);
const ALIAS_NODE: MemberId = MemberId(u32::MAX - 11);
const ALIAS_FILE: MemberId = MemberId(u32::MAX - 12);

struct ExMeter<'a> {
    ex: &'a mut Execution,
    total: u64,
}

impl bsl_lib::xml::xpath::Meter for ExMeter<'_> {
    type Error = bsl_vm::Exception;
    fn charge(&mut self, units: u64) -> Result<(), Self::Error> {
        self.ex.charge(units)
    }
    fn reserve(&mut self, bytes: u64) -> Result<(), Self::Error> {
        self.total = self.total.saturating_add(bytes);
        self.ex.reserve(self.total)
    }
}

fn refuse(member: &str, what: &str) -> HostError {
    HostError::not_implemented("ПреобразованиеXSL", &format!("{member}: {what}"))
}

fn normalize_line_ends(text: String) -> String {
    if !text.contains('\r') {
        return text;
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn has_internal_subset(text: &str) -> bool {
    let head = text.find("<!DOCTYPE").map(|i| &text[i..]);
    head.is_some_and(|d| {
        d.find('[')
            .is_some_and(|b| d.find('>').is_none_or(|g| b < g))
    })
}

fn engine_error(ex: &Execution, m: &str, e: XsltErr<bsl_vm::Exception>) -> bsl_vm::CallError {
    match e {
        XsltErr::Meter(x) => bsl_vm::CallError::Exc(x),
        XsltErr::Xml(x) => refuse(
            m,
            &format!("ошибка разбора [{},{}] «{}»", x.line, x.col, x.message),
        )
        .into(),
        XsltErr::Xslt(XsltError::Compile(messages)) => {
            let severity =
                platform_catalog::messages::text_key(crate::bind::msg::XML_FATAL, ex.lang())
                    .unwrap_or_default();
            let suffix = format!(": {severity}\n{}", messages.join("\r\n"));
            with_other(
                crate::bind::key_error(crate::bind::msg::XML_PARSE, Vec::new(), suffix),
                false,
            )
            .into()
        }
        XsltErr::Xslt(XsltError::Apply(messages))
            if messages
                .iter()
                .any(|m| m.contains("potential infinite template recursion")) =>
        {
            refuse(m, "рекурсия шаблонов глубже предела libxslt").into()
        }
        XsltErr::Xslt(XsltError::Apply(mut messages)) => {
            messages.push("error: file \n".to_string());
            messages.push("xsltRunStylesheet : run failed\n".to_string());
            let severity =
                platform_catalog::messages::text_key(crate::bind::msg::XML_FATAL, ex.lang())
                    .unwrap_or_default();
            let suffix = format!(": {severity}\n{}", messages.join("\r\n"));
            with_other(
                crate::bind::key_error(crate::bind::msg::XML_PARSE, Vec::new(), suffix),
                false,
            )
            .into()
        }
        XsltErr::Xslt(XsltError::Unsupported(what)) => refuse(m, &what).into(),
    }
}

fn compile(ex: &mut Execution, text: String) -> CallResult<Stylesheet> {
    const M: &str = "ЗагрузитьТаблицуСтилейXSLИзСтроки";
    ex.charge(text.len() as u64 / 16 + 1)?;
    let text = normalize_line_ends(text);
    if has_internal_subset(&text) {
        return Err(refuse(M, "DOCTYPE таблицы стилей").into());
    }
    let mut meter = ExMeter { ex, total: 0 };
    match Stylesheet::compile(text, &mut meter) {
        Ok(s) => Ok(s),
        Err(e) => Err(engine_error(meter.ex, M, e)),
    }
}

fn transform(ex: &mut Execution, sheet: &Stylesheet, text: String) -> CallResult<String> {
    const M: &str = "ПреобразоватьИзСтроки";
    ex.charge(text.len() as u64 / 8 + 1)?;
    let text = normalize_line_ends(text);
    if text.is_empty() {
        let e = bsl_lib::xml::XmlError {
            message: "Document is empty".to_string(),
            line: 1,
            col: 1,
            fatal: true,
        };
        return Err(crate::xml::parse_error(ex, &e).into());
    }
    if has_internal_subset(&text) {
        return Err(refuse(M, "DOCTYPE с внутренним подмножеством").into());
    }
    let mut meter = ExMeter { ex, total: 0 };
    match sheet.transform(text, &mut meter) {
        Ok(s) => Ok(s),
        Err(e) => Err(engine_error(meter.ex, M, e)),
    }
}

struct XslTransform {
    sheet: RefCell<Option<Rc<Stylesheet>>>,
}

impl XslTransform {
    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let text = arg_str(ex, args.first())?.to_string_lossy();
        let sheet = compile(ex, text)?;
        *self.sheet.borrow_mut() = Some(Rc::new(sheet));
        Ok(Value::Undefined)
    }
}

impl HostObject for XslTransform {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(xsl_type())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(xsl_type(), m).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(not_implemented(xsl_type(), m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m {
            ALIAS_LOAD => return self.load(ex, args),
            ALIAS_NODE => {
                return Err(
                    HostError::not_implemented("ПреобразованиеXSL", "ЗагрузитьИзУзла").into(),
                );
            }
            ALIAS_FILE => {
                return Err(
                    HostError::not_implemented("ПреобразованиеXSL", "ЗагрузитьИзФайла").into(),
                );
            }
            _ => {}
        }
        let t = xsl_type();
        match method_name(t, m) {
            Some("LoadXSLStylesheetFromString") => self.load(ex, args),
            Some("Clear") => {
                *self.sheet.borrow_mut() = None;
                Ok(Value::Undefined)
            }
            Some("TransformFromString") => {
                if args.get(1).is_some_and(|a| !matches!(a, Arg::Omitted)) {
                    return Err(HostError::not_implemented(
                        "ПреобразованиеXSL",
                        "ПреобразоватьИзСтроки: в ЗаписьXML",
                    )
                    .into());
                }
                let text = arg_str(ex, args.first())?.to_string_lossy();
                let Some(sheet) = self.sheet.borrow().clone() else {
                    return Err(with_other(
                        HostError::key("bsl:IDS_RTE_CONTEXTCALL")
                            .with_arg("ПреобразоватьИзСтроки")
                            .raw(),
                        false,
                    )
                    .into());
                };
                let result = transform(ex, &sheet, text)?;
                Ok(Value::String(bsl_prim::Str::from(result.as_str())))
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        match bsl_prim::fold_name(name).as_str() {
            "загрузитьизстроки" => Some(ALIAS_LOAD),
            "загрузитьизузла" => Some(ALIAS_NODE),
            "загрузитьизфайла" => Some(ALIAS_FILE),
            _ => None,
        }
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match m {
            ALIAS_LOAD | ALIAS_NODE | ALIAS_FILE => Some(MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(1),
            }),
            _ => None,
        }
    }
}

fn ctor(_ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(ctor_not_implemented(xsl_type()).into());
    }
    Ok(Value::Object(Rc::new(XslTransform {
        sheet: RefCell::new(None),
    })))
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        xsl_type(),
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
}
