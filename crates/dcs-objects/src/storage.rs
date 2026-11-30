use brace::Node;
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec};
use bsl_vm::{Arg, CallError, CallResult, Exception, Execution, ObjRef, Value};

pub(crate) struct SettingsStorage;

const DECL: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n";

fn exc(ex: &mut Execution, e: CallError) -> Exception {
    match e {
        CallError::Exc(e) => e,
        CallError::Host(h) => ex.error(h),
    }
}

fn settings_xml(ex: &mut Execution, v: &Value) -> Result<String, Exception> {
    let w = ex.construct_by_name("ЗаписьXML", &mut [])?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)?;
    let s = ex.global_property("СериализаторXDTO")?;
    ex.call_method(
        &s,
        "ЗаписатьXML",
        &mut [Arg::Val(w.clone()), Arg::Val(v.clone())],
        false,
    )?;
    let text = ex.call_method(&w, "Закрыть", &mut [], true)?;
    match text {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Ok(String::new()),
    }
}

fn stored_bytes(xml: &str) -> Vec<u8> {
    let mut out = String::from(DECL);
    out.push_str(&xml.replace("\r\n", "\n").replace('\n', "\r\n"));
    out.into_bytes()
}

impl ValueCodec for SettingsStorage {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let xml = settings_xml(ex, &Value::Object(v.clone()))?;
        let bytes = stored_bytes(&xml);
        let len = bytes.len() as u64;
        let data = if w.is_storage() {
            ex.reserve(len)?;
            Node::int(w.attach(bytes).map_or(0, |n| n as i64))
        } else {
            let text = len.div_ceil(3).saturating_mul(4);
            ex.reserve(text.saturating_mul(2))?;
            w.account(ex, text)?;
            brace::base64_atom(&bytes, brace::Newline::Lf, false)
        };
        Ok(Some(vec![Node::List(vec![data])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let atom = match items {
            [Node::List(body)] => match body.as_slice() {
                [Node::Atom(a)] => a,
                _ => return Err(r.format_error(ex)),
            },
            _ => return Err(r.format_error(ex)),
        };
        let bytes = if atom.starts_with("#base64:") {
            ex.reserve((atom.len() as u64).saturating_mul(2))?;
            match Node::atom(atom).base64() {
                Some(b) => b,
                None => return Err(r.format_error(ex)),
            }
        } else {
            match atom.parse::<usize>().ok().and_then(|n| r.stream(n)) {
                Some(b) => b.to_vec(),
                None => return Err(r.format_error(ex)),
            }
        };
        read(ex, &bytes).map_err(|e| exc(ex, e))
    }
}

fn read(ex: &mut Execution, bytes: &[u8]) -> CallResult<Value> {
    crate::xml::settings_from_xml(ex, bytes)
}
