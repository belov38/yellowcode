use brace::Node;
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec};
use bsl_vm::{Arg, CallError, CallResult, Exception, Execution, ObjRef, Value};

pub(crate) struct SettingsStorage;

pub(crate) struct UserSettingsStorage;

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
    each_text(xml, |text, value| {
        if value {
            out.push_str(text);
        } else {
            out.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
        }
    });
    out.into_bytes()
}

fn read_bytes(bytes: &[u8]) -> Vec<u8> {
    let Ok(xml) = std::str::from_utf8(bytes) else {
        return bytes.to_vec();
    };
    let mut out = String::with_capacity(xml.len());
    each_text(xml, |text, value| {
        if value {
            out.push_str(&text.replace('\r', "&#13;"));
        } else {
            out.push_str(text);
        }
    });
    out.into_bytes()
}

fn each_text(xml: &str, mut piece: impl FnMut(&str, bool)) {
    let mut rest = xml;
    let mut opened = false;
    while let Some(start) = rest.find('<') {
        let (text, tag) = rest.split_at(start);
        piece(text, opened && tag.starts_with("</"));
        let mut quote = None;
        let end = tag.char_indices().find(|(_, c)| {
            match quote {
                Some(q) if q == *c => quote = None,
                None if matches!(c, '"' | '\'') => quote = Some(*c),
                _ => {}
            }
            quote.is_none() && *c == '>'
        });
        let end = end.map_or(tag.len(), |(e, _)| e + 1);
        let (tag, after) = tag.split_at(end);
        opened = !(tag.starts_with("</")
            || tag.starts_with("<?")
            || tag.starts_with("<!")
            || tag.ends_with("/>"));
        piece(tag, false);
        rest = after;
    }
    piece(rest, false);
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
    crate::xml::settings_from_xml(ex, &read_bytes(bytes))
}

fn stored_data(
    ex: &mut Execution,
    items: &[Node],
    r: &mut InternalReader,
) -> Result<Vec<u8>, Exception> {
    let atom = match items {
        [Node::List(body)] => match body.as_slice() {
            [Node::Atom(a)] => a,
            _ => return Err(r.format_error(ex)),
        },
        _ => return Err(r.format_error(ex)),
    };
    if atom.starts_with("#base64:") {
        ex.reserve((atom.len() as u64).saturating_mul(2))?;
        match Node::atom(atom).base64() {
            Some(b) => Ok(b),
            None => Err(r.format_error(ex)),
        }
    } else {
        match atom.parse::<usize>().ok().and_then(|n| r.stream(n)) {
            Some(b) => Ok(b.to_vec()),
            None => Err(r.format_error(ex)),
        }
    }
}

fn data_node(
    ex: &mut Execution,
    bytes: Vec<u8>,
    w: &mut InternalWriter,
) -> Result<Node, Exception> {
    let len = bytes.len() as u64;
    if w.is_storage() {
        ex.reserve(len)?;
        Ok(Node::int(w.attach(bytes).map_or(0, |n| n as i64)))
    } else {
        let text = len.div_ceil(3).saturating_mul(4);
        ex.reserve(text.saturating_mul(2))?;
        w.account(ex, text)?;
        Ok(brace::base64_atom(&bytes, brace::Newline::Lf, false))
    }
}

fn user_settings_body(xml: &str) -> String {
    let end = xml.find('>').unwrap_or(xml.len());
    let (head, rest) = xml.split_at(end);
    format!(
        "{}{rest}",
        head.replacen(" xsi:type=\"UserSettings\"", "", 1)
    )
}

impl ValueCodec for UserSettingsStorage {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let xml = settings_xml(ex, &Value::Object(v.clone()))?;
        let bytes = stored_bytes(&user_settings_body(&xml));
        let data = data_node(ex, bytes, w)?;
        Ok(Some(vec![Node::List(vec![data])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let bytes = stored_data(ex, items, r)?;
        crate::xml::user_settings_from_xml(ex, &read_bytes(&bytes)).map_err(|e| exc(ex, e))
    }
}
