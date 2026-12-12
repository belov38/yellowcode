mod dom;
mod fi_codec;
mod html;
mod read_settings;
mod reader;
mod schema;
mod writer;
mod xslt;

pub(crate) use reader::{XmlReaderState, reader_live_bytes, xml_reader};
pub(crate) use schema::{export_schema_set, schema_set_packages};
pub(crate) use writer::{XmlWriterState, check_chars, xml_writer};

use crate::bind::{key_error, msg, with_other};
use crate::enums::type_by_id;
use bsl_lib::xml::{XmlError, XmlWriteError};
use bsl_vm::{Execution, HostError, Registry};
use platform_catalog::{TypeIdx, messages::text_key};
use std::sync::OnceLock;

pub(crate) const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
pub(crate) const NS_DATA: &str = "http://v8.1c.ru/data";
pub(crate) const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) struct Types {
    pub writer: TypeIdx,
    pub fi_writer: TypeIdx,
    pub settings: TypeIdx,
    pub reader: TypeIdx,
    pub fi_reader: TypeIdx,
    pub node_type: TypeIdx,
    pub assignment: TypeIdx,
    pub ns_context: TypeIdx,
    pub reader_settings: TypeIdx,
    pub space: TypeIdx,
    pub validation: TypeIdx,
}

#[allow(
    clippy::panic,
    reason = "the embedded catalog has every type listed here"
)]
pub(crate) fn types() -> &'static Types {
    static T: OnceLock<Types> = OnceLock::new();
    T.get_or_init(|| {
        let t = |id: &str| type_by_id(id).unwrap_or_else(|| panic!("catalog type {id}"));
        Types {
            writer: t("XMLWriter"),
            fi_writer: t("FastInfosetWriter"),
            settings: t("XMLWriterSettings"),
            reader: t("XMLReader"),
            fi_reader: t("FastInfosetReader"),
            node_type: t("XMLNodeType"),
            assignment: t("XMLTypeAssignment"),
            ns_context: t("XMLNamespaceContext"),
            reader_settings: t("XMLReaderSettings"),
            space: t("XMLSpace"),
            validation: t("XMLValidationType"),
        }
    })
}

pub(crate) fn xml_error(key: &'static str) -> HostError {
    with_other(HostError::key(key), false)
}

pub(crate) fn bad_char_error(pos: usize, text: &str) -> HostError {
    with_other(
        key_error(
            msg::XML_BAD_CHAR,
            vec![pos.to_string()],
            format!("\n{text}"),
        ),
        false,
    )
}

pub(crate) fn shown_text(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied())
        .map(|c| c.unwrap_or('?'))
        .collect()
}

pub(crate) fn write_error_in(e: XmlWriteError, text: &str) -> HostError {
    match e {
        XmlWriteError::InvalidChar { pos } => bad_char_error(pos.saturating_sub(1), text),
        e => write_error(e),
    }
}

pub(crate) fn write_error(e: XmlWriteError) -> HostError {
    match e {
        XmlWriteError::InvalidChar { pos } => bad_char_error(pos.saturating_sub(1), ""),
        XmlWriteError::Order => xml_error(msg::XML_WRITE_ORDER),
        XmlWriteError::UnboundPrefix => xml_error(msg::XML_NS_MAPPING),
    }
}

pub(crate) fn parse_error(ex: &Execution, e: &XmlError) -> HostError {
    let severity = text_key(
        if e.fatal {
            msg::XML_FATAL
        } else {
            msg::XML_ERROR
        },
        ex.lang(),
    )
    .unwrap_or_default();
    let suffix = format!(":  - [{},{}]\n{}\n{}\n", e.line, e.col, severity, e.message);
    with_other(key_error(msg::XML_PARSE, Vec::new(), suffix), false)
}

pub(crate) fn enum_presentation(
    t: TypeIdx,
    name_en: &str,
    lang: platform_catalog::messages::Lang,
) -> Option<bsl_prim::Str> {
    if t == crate::xdto::types().form {
        let form = match name_en {
            "Attribute" => bsl_lib::xdto::Form::Attribute,
            "Element" => bsl_lib::xdto::Form::Element,
            "Text" => bsl_lib::xdto::Form::Text,
            _ => return None,
        };
        return Some(bsl_prim::Str::from(crate::xdto::form_name(lang, form)));
    }
    if t != types().node_type {
        return None;
    }
    let tail = match name_en {
        "DocumentTypeDefinition" => "DOCUMENTTYPE".to_string(),
        n => n.to_ascii_uppercase(),
    };
    let key = format!("xml2:IDS_XMLNODETYPE_{tail}");
    text_key(&key, lang).map(bsl_prim::Str::from)
}

fn is_name_start(c: char) -> bool {
    matches!(c,
        '_' | 'A'..='Z' | 'a'..='z'
        | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}'
        | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}'
        | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}

fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

pub(crate) fn is_ncname(s: &str) -> bool {
    let mut it = s.chars();
    it.next().is_some_and(is_name_start) && it.all(is_name_char)
}

pub(crate) fn split_qname(s: &str) -> Option<(&str, &str)> {
    match s.split_once(':') {
        None => is_ncname(s).then_some(("", s)),
        Some((p, l)) => (is_ncname(p) && is_ncname(l)).then_some((p, l)),
    }
}

pub(crate) fn register(reg: &mut Registry) {
    writer::register(reg);
    reader::register(reg);
    reg.type_impl(
        types().reader_settings,
        bsl_vm::TypeImpl {
            ctor: Some(std::sync::Arc::new(read_settings::ctor)),
        },
    );
    dom::register(reg);
    html::register(reg);
    schema::register(reg);
    xslt::register(reg);
}

#[derive(Default)]
pub(crate) struct NsContext {
    depth: u64,
    bindings: Vec<(String, String)>,
}

impl NsContext {
    pub(crate) fn of<'a>(
        ex: &mut Execution,
        depth: u64,
        decls: impl DoubleEndedIterator<Item = (&'a str, &'a str)>,
    ) -> bsl_vm::CallResult<NsContext> {
        let mut bindings: Vec<(String, String)> = Vec::new();
        let mut bytes = 0u64;
        for (p, u) in decls.rev() {
            ex.charge(1 + bindings.len() as u64)?;
            if !bindings.iter().any(|(q, _)| q == p) {
                bytes = bytes
                    .saturating_add(std::mem::size_of::<(String, String)>() as u64)
                    .saturating_add(p.len() as u64)
                    .saturating_add(u.len() as u64);
                ex.reserve(bytes.saturating_mul(2))?;
                bindings.push((p.to_string(), u.to_string()));
            }
        }
        Ok(NsContext { depth, bindings })
    }

    pub(crate) fn into_value(self) -> bsl_vm::Value {
        bsl_vm::Value::Object(std::rc::Rc::new(self))
    }

    fn uri(&self, prefix: &str) -> Option<&str> {
        self.bindings
            .iter()
            .find(|(p, _)| p == prefix)
            .map(|(_, u)| u.as_str())
            .filter(|u| !u.is_empty())
    }
}

impl bsl_vm::HostObject for NsContext {
    fn type_id(&self) -> bsl_vm::TypeId {
        bsl_vm::TypeId::of_catalog(types().ns_context)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> bsl_vm::CallResult<Option<bsl_prim::Str>> {
        Ok(Some(crate::collections::type_name(ex, types().ns_context)))
    }

    fn get(&self, _ex: &mut Execution, m: bsl_vm::MemberId) -> bsl_vm::CallResult<bsl_vm::Value> {
        let t = types().ns_context;
        match crate::collections::property_name(t, m) {
            Some("Depth") => Ok(bsl_vm::Value::Number(bsl_prim::Number::from_i64(
                i64::try_from(self.depth).unwrap_or(i64::MAX),
            ))),
            Some("DefaultNamespace") => Ok(bsl_vm::Value::from(self.uri("").unwrap_or_default())),
            _ => Err(crate::collections::not_implemented(t, m).into()),
        }
    }

    fn set(
        &self,
        _ex: &mut Execution,
        m: bsl_vm::MemberId,
        _v: bsl_vm::Value,
    ) -> bsl_vm::CallResult<()> {
        Err(crate::collections::not_implemented(types().ns_context, m).into())
    }

    fn call(
        &self,
        ex: &mut Execution,
        m: bsl_vm::MemberId,
        args: &mut [bsl_vm::Arg],
    ) -> bsl_vm::CallResult<bsl_vm::Value> {
        let t = types().ns_context;
        let s = |v: &str| bsl_vm::Value::from(v);
        match crate::collections::method_name(t, m) {
            Some("LookupNamespaceURI") => {
                let prefix = crate::bind::arg_str(ex, args.first())?.to_string_lossy();
                Ok(self.uri(&prefix).map_or(bsl_vm::Value::Undefined, s))
            }
            Some("NamespaceURIs") => {
                let mut uris: Vec<&str> = Vec::new();
                for (_, u) in &self.bindings {
                    if !u.is_empty() && !uris.contains(&u.as_str()) {
                        uris.push(u);
                    }
                }
                Ok(crate::collections::new_array(
                    uris.into_iter().map(s).collect(),
                ))
            }
            Some("NamespaceMappings") => {
                let pairs = self
                    .bindings
                    .iter()
                    .rev()
                    .map(|(p, u)| (s(p), s(u)))
                    .collect();
                Ok(crate::collections::new_map_of(ex, pairs))
            }
            _ => Err(crate::collections::not_implemented(t, m).into()),
        }
    }
}
