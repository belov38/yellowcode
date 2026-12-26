use super::fi_codec::{FiWriteError, FiWriter};
use super::{
    bad_char_error, is_ncname, shown_text, split_qname, types, write_error, write_error_in,
    xml_error,
};
use crate::binary::{SharedStream, stream_of, write_stream};
use crate::bind::{
    arg_bool, arg_str, arg_value, is_given, key_error, msg, type_mismatch, with_other,
};
use crate::collections::{
    ctor_not_implemented, method_name, not_implemented, property_name, property_ru,
};
use crate::enums::as_enum_value;
use crate::fs::{fs, fs_error};
use crate::globals::data::encoding_from_value;
use bsl_lib::codec::{self, CodePages, Encoding, EncodingName};
use bsl_lib::xml::{XmlWriteOptions, XmlWriter, xml_invalid_pos};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::TypeIdx;
use std::any::Any;
use std::cell::{RefCell, RefMut};
use std::rc::Rc;
use std::sync::Arc;

const MAX_UNITS: u64 = 1 << 30;

const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    pub encoding: String,
    pub version: String,
    pub indent: bool,
    pub indent_attributes: bool,
    pub indent_chars: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            encoding: "UTF-8".into(),
            version: "1.0".into(),
            indent: true,
            indent_attributes: false,
            indent_chars: "\t".into(),
        }
    }
}

struct SettingsObject(Settings);

impl SettingsObject {
    fn of(v: &Value) -> Option<&Settings> {
        v.as_object()?
            .as_any()
            .downcast_ref::<SettingsObject>()
            .map(|s| &s.0)
    }

    fn new_value(s: Settings) -> Value {
        Value::Object(Rc::new(SettingsObject(s)))
    }
}

fn read_only(t: TypeIdx, m: MemberId) -> bsl_vm::CallError {
    match property_name(t, m) {
        Some(_) => HostError::key(msg::PROP_NOT_WRITABLE)
            .with_arg(property_ru(t, m))
            .raw()
            .into(),
        None => not_implemented(t, m).into(),
    }
}

fn enum_encoding_name(ex: &Execution, name_en: &str) -> String {
    let pages = ex.env().code_pages();
    match name_en {
        "UTF8" => "UTF-8".into(),
        "UTF16" => "UTF-16".into(),
        "ANSI" => pages[0].into(),
        "OEM" => pages[1].into(),
        _ => pages[2].into(),
    }
}

fn encoding_arg(
    ex: &mut Execution,
    v: &Value,
    param: usize,
) -> CallResult<(String, Encoding, bool)> {
    match v {
        Value::String(s) => {
            let (e, bom) = codec::resolve(EncodingName::Named(s.units()), &CodePages::STAND)
                .map_err(|_| xml_error(msg::XML_ENCODING))?;
            Ok((s.to_string_lossy(), e, bom))
        }
        v => {
            let (e, bom) = encoding_from_value(ex, v, param)?;
            let name = match as_enum_value(v) {
                Some(ev) => enum_encoding_name(ex, ev.name_en()),
                None => "UTF-8".into(),
            };
            Ok((name, e, bom))
        }
    }
}

fn settings_ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 5 {
        return Err(ctor_not_implemented(types().settings).into());
    }
    let mut s = Settings::default();
    let enc = arg_value(ex, args.first())?;
    if !matches!(enc, Value::Undefined) {
        s.encoding = encoding_arg(ex, &enc, 1)?.0;
    }
    if is_given(args.get(1)) && !matches!(arg_value(ex, args.get(1))?, Value::Undefined) {
        s.version = arg_str(ex, args.get(1))?.to_string_lossy();
    }
    if is_given(args.get(2)) && !matches!(arg_value(ex, args.get(2))?, Value::Undefined) {
        s.indent = arg_bool(ex, args.get(2))?;
    }
    if is_given(args.get(3)) && !matches!(arg_value(ex, args.get(3))?, Value::Undefined) {
        s.indent_attributes = arg_bool(ex, args.get(3))?;
    }
    if is_given(args.get(4)) && !matches!(arg_value(ex, args.get(4))?, Value::Undefined) {
        let c = arg_str(ex, args.get(4))?.to_string_lossy();
        if !c.chars().all(|ch| matches!(ch, ' ' | '\t' | '\r' | '\n')) {
            let why = platform_catalog::messages::text_key(msg::XML_INDENT_CHARS, ex.lang())
                .unwrap_or_default();
            return Err(with_other(
                key_error(msg::VALUE_MISMATCH, vec!["5".into()], format!(" ({why})")),
                false,
            )
            .into());
        }
        s.indent_chars = c;
    }
    Ok(SettingsObject::new_value(s))
}

impl HostObject for SettingsObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().settings)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::collections::type_name(ex, types().settings)))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().settings;
        let s = &self.0;
        match property_name(t, m) {
            Some("Encoding") => Some(Value::from(s.encoding.as_str())),
            Some("Version") => Some(Value::from(s.version.as_str())),
            Some("Indent") => Some(Value::Bool(s.indent)),
            Some("IndentAttributes") => Some(Value::Bool(s.indent_attributes)),
            Some("IndentChars") => Some(Value::from(s.indent_chars.as_str())),
            _ => None,
        }
        .ok_or_else(|| not_implemented(t, m).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(read_only(types().settings, m))
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(types().settings, m).into())
    }
}

struct FileTarget {
    dest: Dest,
    enc: Encoding,
    bom: bool,
}

enum Dest {
    File(String),
    Stream(SharedStream),
}

pub(crate) struct XmlWriterState {
    w: XmlWriter,
    settings: Settings,
    settings_value: Value,
    depth: u64,
    started: bool,
    root_done: bool,
    tag_open: bool,
    last_text: bool,
    attrs: Vec<(String, String)>,
    generated: u64,
    scopes: Vec<(u64, String, String)>,
    size: u64,
    declared: Option<String>,
    file: Option<FileTarget>,
    fi: Option<Box<FiWriter>>,
    auto_ns: Option<String>,
    doctype: bool,
}

fn kernel_options(s: &Settings) -> XmlWriteOptions {
    XmlWriteOptions {
        indent: s.indent,
        indent_chars: s.indent_chars.clone(),
        newline: "\n".into(),
    }
}

enum Declare<'a> {
    Default,
    Plain,
    Auto,
    Prefix(&'a str),
}

pub(crate) fn check_chars(s: &str) -> CallResult<()> {
    let u: Vec<u16> = s.encode_utf16().collect();
    match xml_invalid_pos(&u, false) {
        0 => Ok(()),
        p => Err(bad_char_error(p as usize - 1, s).into()),
    }
}

fn bad_name() -> bsl_vm::CallError {
    xml_error(msg::XML_BAD_NAME).into()
}

impl XmlWriterState {
    pub(crate) fn retained_prefix_bytes(&self, ex: &mut Execution) -> CallResult<u64> {
        use std::mem::size_of;
        let settings = self
            .settings_value
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<SettingsObject>())
            .ok_or_else(|| HostError::not_implemented("ЗаписьXML", "Учет параметров"))?;
        let mut bytes = self
            .w
            .retained_bytes(|n| ex.charge(n))?
            .ok_or_else(|| ex.out_of_memory())?;
        let strings = [
            &self.settings.encoding,
            &self.settings.version,
            &self.settings.indent_chars,
            &settings.0.encoding,
            &settings.0.version,
            &settings.0.indent_chars,
        ];
        bytes = bytes.saturating_add(
            (size_of::<Self>() + size_of::<SettingsObject>() + 2 * size_of::<usize>()) as u64,
        );
        for s in strings {
            bytes = bytes.saturating_add(s.capacity() as u64);
        }
        if let Some(declared) = &self.declared {
            bytes = bytes.saturating_add(declared.capacity() as u64);
        }
        if let Some(file) = &self.file {
            match &file.dest {
                Dest::File(path) => bytes = bytes.saturating_add(path.capacity() as u64),
                Dest::Stream(_) => {
                    return Err(
                        HostError::not_implemented("ЗаписьXML", "Запись таблицы в поток").into(),
                    );
                }
            }
        }
        bytes = bytes.saturating_add((self.attrs.capacity() as u64).saturating_mul(size_of::<(
            String,
            String,
        )>()
            as u64));
        bytes = bytes.saturating_add((self.scopes.capacity() as u64).saturating_mul(size_of::<(
            u64,
            String,
            String,
        )>()
            as u64));
        ex.charge((self.attrs.len() as u64).saturating_add(self.scopes.len() as u64))?;
        for (a, b) in &self.attrs {
            bytes = bytes
                .saturating_add(a.capacity() as u64)
                .saturating_add(b.capacity() as u64);
        }
        for (_, a, b) in &self.scopes {
            bytes = bytes
                .saturating_add(a.capacity() as u64)
                .saturating_add(b.capacity() as u64);
        }
        if self.fi.is_some() {
            bytes = bytes.saturating_add(self.size.saturating_mul(3));
        }
        if bytes == u64::MAX {
            return Err(ex.out_of_memory().into());
        }
        Ok(bytes)
    }
    fn new(settings: Settings, settings_value: Value, declared: Option<String>) -> XmlWriterState {
        XmlWriterState {
            w: XmlWriter::new(kernel_options(&settings)),
            settings,
            settings_value,
            depth: 0,
            started: false,
            root_done: false,
            tag_open: false,
            last_text: false,
            attrs: Vec::new(),
            generated: 0,
            scopes: Vec::new(),
            size: 0,
            declared,
            file: None,
            fi: None,
            auto_ns: None,
            doctype: false,
        }
    }

    fn for_target(
        settings: Settings,
        settings_value: Value,
        declared: Option<String>,
        file: Option<FileTarget>,
    ) -> CallResult<XmlWriterState> {
        if !matches!(settings.version.as_str(), "1.0" | "1.1") {
            return Err(xml_error(msg::XML_VERSION).into());
        }
        let indent_attributes = settings.indent_attributes;
        let mut st = XmlWriterState::new(settings, settings_value, declared);
        st.w.set_indent_attributes(indent_attributes);
        if file.is_some() {
            st.w.set_newline("\r\n");
        }
        st.file = file;
        Ok(st)
    }

    fn settle(&mut self) -> CallResult<()> {
        let Some(uri) = self.auto_ns.take() else {
            return Ok(());
        };
        if self.tag_open && self.w.prefix_of(&uri).is_none() {
            self.generated += 1;
            let prefix = format!("d{}p{}", self.depth, self.generated);
            self.w.namespace(&prefix, &uri).map_err(write_error)?;
            self.scopes.push((self.depth, prefix, uri));
        }
        Ok(())
    }

    fn doctype(&mut self, ex: &mut Execution, parts: [&str; 4]) -> CallResult<()> {
        if self.doctype || self.depth > 0 || self.root_done || split_qname(parts[0]).is_none() {
            return Err(HostError::not_implemented("ЗаписьXML", "ЗаписатьТипДокумента").into());
        }
        if !parts[1].is_empty() && parts[2].is_empty() {
            return Err(xml_error(msg::XML_SYSTEM_LITERAL).into());
        }
        self.grow(ex, parts.iter().map(|p| p.len() as u64).sum::<u64>() + 32)?;
        let [name, public, system, subset] = parts;
        self.w
            .doctype(name, public, system, subset)
            .map_err(write_error)?;
        self.started = true;
        self.doctype = true;
        Ok(())
    }

    fn find_prefix(&self, uri: &str) -> Option<&str> {
        self.scopes
            .iter()
            .rev()
            .find(|(_, p, u)| u == uri && self.lookup_uri(p) == Some(uri))
            .map(|(_, p, _)| p.as_str())
    }

    fn copy_attribute(&mut self, ex: &mut Execution, a: &bsl_lib::xml::XmlAttr) -> CallResult<()> {
        if a.ns.is_empty() {
            return self.attribute(ex, &a.local, None, &a.value);
        }
        if !a.prefix.is_empty() && self.lookup_uri(&a.prefix) != Some(a.ns.as_str()) {
            self.namespace(ex, &a.prefix, &a.ns)?;
        }
        self.attribute(ex, &a.local, Some(&a.ns), &a.value)
    }

    pub(crate) fn namespace_pending(&self) -> bool {
        self.tag_open && self.auto_ns.is_some()
    }

    fn context(&self, ex: &mut Execution) -> CallResult<super::NsContext> {
        super::NsContext::of(
            ex,
            self.depth,
            self.scopes.iter().map(|(_, p, u)| (p.as_str(), u.as_str())),
        )
    }

    fn new_fi() -> XmlWriterState {
        let settings = Settings {
            indent: false,
            ..Settings::default()
        };
        let value = SettingsObject::new_value(settings.clone());
        let mut st = XmlWriterState::new(settings, value, None);
        st.fi = Some(Box::new(FiWriter::new()));
        st
    }

    fn fi_grow(&mut self, ex: &mut Execution, n: usize) -> CallResult<()> {
        self.grow(ex, (n as u64).saturating_mul(4).saturating_add(256))
    }

    pub(crate) fn is_fast_infoset(&self) -> bool {
        self.fi.is_some()
    }

    pub(crate) fn depth(&self) -> u64 {
        if let Some(f) = &self.fi {
            return f.depth() as u64;
        }
        self.depth
    }

    #[allow(dead_code)]
    pub(crate) fn kernel(&mut self) -> &mut XmlWriter {
        self.started = true;
        &mut self.w
    }

    pub(crate) fn lookup_uri(&self, prefix: &str) -> Option<&str> {
        if let Some(f) = &self.fi {
            return f.lookup_uri(prefix);
        }
        if prefix == "xml" {
            return Some(NS_XML);
        }
        self.scopes
            .iter()
            .rev()
            .find(|(_, p, _)| p == prefix)
            .map(|(_, _, u)| u.as_str())
    }

    pub(crate) fn declared_here(&self, uri: &str) -> Option<&str> {
        if let Some(f) = &self.fi {
            return f.declared_here(uri);
        }
        let depth = self.depth;
        self.scopes
            .iter()
            .rev()
            .find(|(d, _, u)| *d == depth && u == uri)
            .map(|(_, p, _)| p.as_str())
    }

    pub(crate) fn hidden_default(&self, uri: &str) -> bool {
        self.fi.is_none()
            && self.lookup_uri("") != Some(uri)
            && self.scopes.iter().any(|(_, p, u)| p.is_empty() && u == uri)
    }

    pub(crate) fn prefix_of(&self, uri: &str) -> Option<&str> {
        if let Some(f) = &self.fi {
            return f.prefix_of(uri);
        }
        self.w.prefix_of(uri)
    }

    pub(crate) fn grow(&mut self, ex: &mut Execution, add: u64) -> CallResult<()> {
        let extra = if self.settings.indent {
            self.depth
                .saturating_mul(self.settings.indent_chars.len() as u64)
                .saturating_add(4)
        } else {
            0
        };
        let total = self.size.saturating_add(add).saturating_add(extra);
        if total > MAX_UNITS {
            return Err(ex.out_of_memory().into());
        }
        ex.charge(add.saturating_add(extra) / 64)?;
        ex.reserve(total.saturating_mul(3))?;
        self.size = total;
        Ok(())
    }

    pub(crate) fn declaration(&mut self, ex: &mut Execution) -> CallResult<()> {
        if self.fi.is_some() {
            return Ok(());
        }
        self.grow(ex, 64)?;
        let enc = self.declared.clone();
        let version = self.settings.version.clone();
        self.w
            .declaration_version(&version, enc.as_deref())
            .map_err(write_error)?;
        self.started = true;
        Ok(())
    }

    pub(crate) fn start_element(
        &mut self,
        ex: &mut Execution,
        local: &str,
        ns: Option<&str>,
    ) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, local.len() + ns.map_or(0, str::len))?;
            return self.with_fi(|f| f.start_element(local, ns.unwrap_or_default(), true, None));
        }
        self.begin(ex, local, ns, Declare::Default)
    }

    fn with_fi<T>(
        &mut self,
        op: impl FnOnce(&mut FiWriter) -> Result<T, FiWriteError>,
    ) -> CallResult<T> {
        match self.fi.as_deref_mut() {
            Some(f) => op(f).map_err(fi_error),
            None => Err(no_target().into()),
        }
    }

    fn fi_start(&mut self, ex: &mut Execution, local: &str, ns: Option<&str>) -> CallResult<()> {
        self.fi_grow(ex, local.len() + ns.map_or(0, str::len))?;
        self.with_fi(|f| f.start_element(local, ns.unwrap_or_default(), false, None))
    }

    pub(crate) fn start_element_prefixed(
        &mut self,
        ex: &mut Execution,
        local: &str,
        uri: &str,
        prefix: &str,
    ) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, local.len() + uri.len() + prefix.len())?;
            return self.with_fi(|f| f.start_element(local, uri, false, Some(prefix)));
        }
        if !is_ncname(prefix) {
            return Err(bad_name());
        }
        self.begin(ex, local, Some(uri), Declare::Prefix(prefix))
    }

    pub(crate) fn start_element_full(&mut self, ex: &mut Execution, full: &str) -> CallResult<()> {
        let Some((prefix, local)) = split_qname(full) else {
            if self.fi.is_some() {
                return Err(HostError::not_implemented(
                    "ЗаписьFastInfoset",
                    "ЗаписатьНачалоЭлемента: имя",
                )
                .into());
            }
            return Err(bad_name());
        };
        if self.fi.is_some() {
            self.fi_grow(ex, full.len())?;
            return self.with_fi(|f| f.start_element_full(prefix, local));
        }
        let ns = match prefix {
            "" => self.lookup_uri("").filter(|u| !u.is_empty()),
            p => self.lookup_uri(p),
        }
        .map(str::to_string);
        if !prefix.is_empty() && ns.is_none() {
            return self.begin(ex, full, None, Declare::Plain);
        }
        self.begin(ex, local, ns.as_deref(), Declare::Plain)
    }

    fn begin(
        &mut self,
        ex: &mut Execution,
        local: &str,
        ns: Option<&str>,
        declare: Declare<'_>,
    ) -> CallResult<()> {
        let full_name = matches!(declare, Declare::Plain) && split_qname(local).is_some();
        if !is_ncname(local) && !full_name {
            return Err(bad_name());
        }
        if let Some(u) = ns {
            check_chars(u)?;
        }
        if self.depth == 0 && self.root_done {
            return Err(write_error(bsl_lib::xml::XmlWriteError::Order).into());
        }
        self.grow(ex, (local.len() as u64).saturating_mul(2).saturating_add(8))?;
        self.settle()?;
        let ns = ns.filter(|u| !u.is_empty());
        let auto = match (ns, &declare) {
            (Some(uri), Declare::Auto) if self.w.prefix_of(uri).is_none() => Some(uri.to_string()),
            _ => None,
        };
        let decl = match ns {
            Some(_) if matches!(declare, Declare::Auto) => None,
            Some(uri) if self.w.prefix_of(uri).is_none() => Some((
                match declare {
                    Declare::Prefix(p) => p.to_string(),
                    _ => String::new(),
                },
                uri.to_string(),
            )),
            None if matches!(
                declare,
                Declare::Default | Declare::Prefix(_) | Declare::Auto
            ) && self.lookup_uri("").is_some_and(|u| !u.is_empty()) =>
            {
                Some((String::new(), String::new()))
            }
            _ => None,
        };
        self.w.start_element(local, ns).map_err(write_error)?;
        self.started = true;
        self.depth += 1;
        self.tag_open = true;
        self.last_text = false;
        self.attrs.clear();
        self.generated = 0;
        self.auto_ns = auto;
        if let Some((prefix, uri)) = decl {
            self.w.namespace(&prefix, &uri).map_err(write_error)?;
            self.scopes.push((self.depth, prefix, uri));
        }
        Ok(())
    }

    pub(crate) fn namespace(
        &mut self,
        ex: &mut Execution,
        prefix: &str,
        uri: &str,
    ) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, prefix.len() + uri.len())?;
            return self.with_fi(|f| f.namespace(prefix, uri));
        }
        if !prefix.is_empty() && !is_ncname(prefix) {
            return Err(bad_name());
        }
        check_chars(uri)?;
        if !self.tag_open {
            if self.depth > 0 && !self.last_text {
                return Ok(());
            }
            return Err(write_error(bsl_lib::xml::XmlWriteError::Order).into());
        }
        self.grow(ex, (prefix.len() + uri.len()) as u64 + 10)?;
        self.w.namespace(prefix, uri).map_err(write_error)?;
        self.scopes
            .push((self.depth, prefix.to_string(), uri.to_string()));
        Ok(())
    }

    pub(crate) fn attribute(
        &mut self,
        ex: &mut Execution,
        local: &str,
        ns: Option<&str>,
        value: &str,
    ) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, local.len() + value.len() + ns.map_or(0, str::len))?;
            return self.with_fi(|f| {
                f.attribute(local, ns.unwrap_or_default(), value);
                Ok(())
            });
        }
        if !is_ncname(local) {
            return Err(bad_name());
        }
        check_chars(value)?;
        let ns = ns.filter(|u| !u.is_empty());
        if let Some(u) = ns {
            check_chars(u)?;
        }
        if !self.tag_open {
            if self.depth > 0 && !self.last_text {
                return Ok(());
            }
            return Err(write_error(bsl_lib::xml::XmlWriteError::Order).into());
        }
        let key = (ns.unwrap_or_default().to_string(), local.to_string());
        if self.attrs.contains(&key) {
            return Err(xml_error(msg::XML_DUP_ATTR).into());
        }
        self.grow(ex, (local.len() + value.len()) as u64 + 8)?;
        if let Some(uri) = ns
            && self.w.prefix_of(uri).is_none_or(str::is_empty)
        {
            self.generated += 1;
            let prefix = format!("d{}p{}", self.depth, self.generated);
            self.w.namespace(&prefix, uri).map_err(write_error)?;
            self.scopes.push((self.depth, prefix, uri.to_string()));
        }
        self.w.attribute(local, ns, value).map_err(write_error)?;
        self.attrs.push(key);
        Ok(())
    }

    pub(crate) fn attribute_full(
        &mut self,
        ex: &mut Execution,
        full: &str,
        value: &str,
    ) -> CallResult<()> {
        if full == "xmlns" {
            return self.namespace(ex, "", value);
        }
        if let Some(p) = full.strip_prefix("xmlns:") {
            return self.namespace(ex, p, value);
        }
        let Some((prefix, local)) = split_qname(full) else {
            return Err(bad_name());
        };
        if prefix.is_empty() {
            return self.attribute(ex, local, None, value);
        }
        if self.fi.is_some() && self.lookup_uri(prefix).is_none() {
            return Err(HostError::not_implemented(
                "ЗаписьFastInfoset",
                "ЗаписатьАтрибут: префикс без соответствия",
            )
            .into());
        }
        let uri = self
            .lookup_uri(prefix)
            .ok_or_else(|| xml_error(msg::XML_NS_MAPPING))?
            .to_string();
        self.attribute(ex, local, Some(&uri), value)
    }

    fn content_written(&mut self, text: bool) {
        self.tag_open = false;
        self.last_text = text;
    }

    pub(crate) fn text(&mut self, ex: &mut Execution, s: &str) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, s.len())?;
            return self.with_fi(|f| f.text(s));
        }
        self.grow(ex, (s.len() as u64).saturating_mul(5))?;
        self.settle()?;
        self.w.text(s).map_err(|e| write_error_in(e, s))?;
        if !s.is_empty() {
            self.content_written(true);
        }
        Ok(())
    }

    pub(crate) fn raw(&mut self, ex: &mut Execution, s: &str) -> CallResult<()> {
        if self.fi.is_some() {
            return self.text(ex, s);
        }
        self.grow(ex, s.len() as u64)?;
        self.settle()?;
        self.w.raw(s).map_err(|e| write_error_in(e, s))?;
        if !s.is_empty() {
            self.content_written(true);
        }
        Ok(())
    }

    pub(crate) fn comment(&mut self, ex: &mut Execution, s: &str) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, s.len())?;
            return self.with_fi(|f| f.comment(s));
        }
        check_chars(s)?;
        self.settle()?;
        self.grow(ex, s.len() as u64 + 8)?;
        self.w.comment(s).map_err(|e| write_error_in(e, s))?;
        self.started = true;
        self.content_written(false);
        Ok(())
    }

    pub(crate) fn cdata(&mut self, ex: &mut Execution, s: &str) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, s.len())?;
            return self.with_fi(|f| f.cdata(s));
        }
        self.grow(ex, (s.len() as u64).saturating_mul(2).saturating_add(16))?;
        self.settle()?;
        self.w.cdata(s).map_err(|e| write_error_in(e, s))?;
        self.content_written(true);
        Ok(())
    }

    pub(crate) fn instruction(
        &mut self,
        ex: &mut Execution,
        target: &str,
        data: &str,
    ) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, target.len() + data.len())?;
            return self.with_fi(|f| f.instruction(target, data));
        }
        if !is_ncname(target) {
            return Err(bad_name());
        }
        if target.eq_ignore_ascii_case("xml") {
            return Err(with_other(
                key_error(msg::XML_PI_TARGET, Vec::new(), format!(": {target}")),
                false,
            )
            .into());
        }
        check_chars(data)?;
        self.grow(ex, (target.len() + data.len()) as u64 + 8)?;
        self.settle()?;
        self.w
            .instruction(target, data)
            .map_err(|e| write_error_in(e, data))?;
        self.started = true;
        self.content_written(false);
        Ok(())
    }

    pub(crate) fn end_element(&mut self, ex: &mut Execution) -> CallResult<()> {
        if self.fi.is_some() {
            self.fi_grow(ex, 0)?;
            return self.with_fi(FiWriter::end_element);
        }
        self.grow(ex, 8)?;
        self.settle()?;
        self.w.end_element().map_err(write_error)?;
        let depth = self.depth;
        self.scopes.retain(|(d, _, _)| *d < depth);
        self.depth -= 1;
        self.tag_open = false;
        self.last_text = false;
        if self.depth == 0 {
            self.root_done = true;
        }
        Ok(())
    }

    fn set_indent(&mut self, on: bool) {
        if self.fi.is_some() {
            return;
        }
        self.settings.indent = on;
        self.settings_value = SettingsObject::new_value(self.settings.clone());
        self.w.set_indent(on);
    }
}

fn fi_error(e: FiWriteError) -> bsl_vm::CallError {
    match e {
        FiWriteError::Ends => xml_error(msg::FI_ENDS).into(),
        FiWriteError::Unsupported(what) => {
            HostError::not_implemented("ЗаписьFastInfoset", what).into()
        }
    }
}

pub(crate) struct XmlWriterObject {
    ty: TypeIdx,
    st: RefCell<Option<XmlWriterState>>,
}

fn no_target() -> HostError {
    xml_error(msg::XML_NO_TARGET)
}

fn state_of(w: &XmlWriterObject) -> CallResult<RefMut<'_, XmlWriterState>> {
    let g = w.st.try_borrow_mut().map_err(|_| no_target())?;
    RefMut::filter_map(g, Option::as_mut).map_err(|_| no_target().into())
}

pub(crate) fn xml_writer<'a>(
    _ex: &mut Execution,
    v: &'a Value,
) -> CallResult<RefMut<'a, XmlWriterState>> {
    let Some(w) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<XmlWriterObject>())
    else {
        return Err(type_mismatch(1).into());
    };
    state_of(w)
}

impl XmlWriterObject {
    fn settings_arg(
        ex: &mut Execution,
        a: Option<&Arg>,
        param: usize,
    ) -> CallResult<(Settings, Value, Encoding, bool)> {
        let v = arg_value(ex, a)?;
        if let Some(s) = SettingsObject::of(&v) {
            let (_, enc, bom) = encoding_arg(ex, &Value::from(s.encoding.as_str()), param)?;
            return Ok((s.clone(), v.clone(), enc, bom));
        }
        let (name, enc, bom) = match v {
            Value::Undefined => ("UTF-8".to_string(), Encoding::Utf8, true),
            v => encoding_arg(ex, &v, param)?,
        };
        let s = Settings {
            encoding: name,
            ..Settings::default()
        };
        Ok((s.clone(), SettingsObject::new_value(s), enc, bom))
    }

    fn check_not_writing(&self) -> CallResult<()> {
        let g = self.st.try_borrow().map_err(|_| no_target())?;
        if g.as_ref().is_some_and(|s| s.started) {
            return Err(xml_error(msg::XML_WRITING).into());
        }
        Ok(())
    }

    fn set_string(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<()> {
        self.check_not_writing()?;
        let v = arg_value(ex, a)?;
        let given = !matches!(v, Value::Undefined);
        let (s, sv) = match v {
            Value::String(name) => {
                let s = Settings {
                    encoding: name.to_string_lossy(),
                    ..Settings::default()
                };
                (s.clone(), SettingsObject::new_value(s))
            }
            _ => {
                let (s, sv, _, _) = Self::settings_arg(ex, a, 1)?;
                (s, sv)
            }
        };
        let declared = given.then(|| s.encoding.clone());
        *self.st.try_borrow_mut().map_err(|_| no_target())? =
            Some(XmlWriterState::for_target(s, sv, declared, None)?);
        Ok(())
    }

    fn open_file(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        self.check_not_writing()?;
        let path = arg_str(ex, args.first())?.to_string_lossy();
        let (s, sv, enc, default_bom) = Self::settings_arg(ex, args.get(1), 2)?;
        let bom = if matches!(arg_value(ex, args.get(2))?, Value::Undefined) {
            default_bom
        } else {
            arg_bool(ex, args.get(2))?
        };
        let declared = Some(s.encoding.clone());
        let target = FileTarget {
            dest: Dest::File(path.clone()),
            enc,
            bom,
        };
        let st = XmlWriterState::for_target(s, sv, declared, Some(target))?;
        let f = fs(ex, &path)?;
        f.get().write(&path, &[], false).map_err(fs_error)?;
        *self.st.try_borrow_mut().map_err(|_| no_target())? = Some(st);
        Ok(())
    }

    fn open_stream(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        self.check_not_writing()?;
        let first = arg_value(ex, args.first())?;
        let Some(stream) = stream_of(&first) else {
            return Err(type_mismatch(1).into());
        };
        let (s, sv, enc, default_bom) = Self::settings_arg(ex, args.get(1), 2)?;
        let bom = if matches!(arg_value(ex, args.get(2))?, Value::Undefined) {
            default_bom
        } else {
            arg_bool(ex, args.get(2))?
        };
        let declared = Some(s.encoding.clone());
        let target = FileTarget {
            dest: Dest::Stream(stream),
            enc,
            bom,
        };
        let st = XmlWriterState::for_target(s, sv, declared, Some(target))?;
        *self.st.try_borrow_mut().map_err(|_| no_target())? = Some(st);
        Ok(())
    }

    fn close(&self, ex: &mut Execution) -> CallResult<Value> {
        let mut g = self.st.try_borrow_mut().map_err(|_| no_target())?;
        if let Some(st) = g.as_mut() {
            st.settle()?;
            st.w.close_start_tag().map_err(write_error)?;
        }
        let Some(st) = g.take() else {
            return Ok(Value::Undefined);
        };
        drop(g);
        let target = st.file;
        let text = st.w.finish().map_err(write_error)?;
        let n = (text.len() as u64).saturating_mul(4);
        ex.charge(n / 64)?;
        ex.reserve(n)?;
        match target {
            None => Ok(Value::String(Str::from(text.as_str()))),
            Some(t) => {
                let units: Vec<u16> = text.encode_utf16().collect();
                drop(text);
                let bytes = codec::string_to_bytes(&units, t.enc, t.bom);
                match t.dest {
                    Dest::File(path) => {
                        let f = fs(ex, &path)?;
                        f.get().write(&path, &bytes, false).map_err(fs_error)?;
                    }
                    Dest::Stream(s) => write_stream(ex, &s, &bytes)?,
                }
                Ok(Value::String(Str::from("")))
            }
        }
    }
}

fn name_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<String> {
    let s = arg_str(ex, a)?;
    ex.reserve((s.len() as u64).saturating_mul(3))?;
    Ok(s.to_string_lossy())
}

fn text_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<String> {
    let s = arg_str(ex, a)?;
    ex.charge(s.len() as u64 / 64)?;
    match xml_invalid_pos(s.units(), false) {
        0 => {}
        p => return Err(bad_char_error(p as usize - 1, &shown_text(s.units())).into()),
    }
    ex.reserve((s.len() as u64).saturating_mul(3))?;
    Ok(s.to_string_lossy())
}

fn uri_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<String>> {
    let v = arg_value(ex, a)?;
    if matches!(v, Value::Undefined) {
        return Ok(None);
    }
    let s = text_arg(ex, a)?;
    Ok((!s.is_empty()).then_some(s))
}

impl HostObject for XmlWriterObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::collections::type_name(ex, self.ty)))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = self.ty;
        if t == types().fi_writer {
            return Err(not_implemented(t, m).into());
        }
        match property_name(t, m) {
            Some("Indent") => Ok(Value::Bool(state_of(self)?.settings.indent)),
            Some("Settings") => Ok(state_of(self)?.settings_value.clone()),
            Some("NamespaceContext") => {
                Ok(
                    match self.st.try_borrow().map_err(|_| no_target())?.as_ref() {
                        Some(st) => st.context(ex)?,
                        None => super::NsContext::default(),
                    }
                    .into_value(),
                )
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let t = self.ty;
        if t == types().fi_writer {
            return Err(not_implemented(t, m).into());
        }
        match property_name(t, m) {
            Some("Indent") => {
                let on = bsl_vm::ops::to_bool(ex, &v)?;
                state_of(self)?.set_indent(on);
                Ok(())
            }
            _ => Err(read_only(t, m)),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = self.ty;
        let Some(name) = method_name(t, m) else {
            return Err(not_implemented(t, m).into());
        };
        let args: &[Arg] = args;
        if t == types().fi_writer {
            return self.call_fi(ex, m, name, args);
        }
        match name {
            "SetString" => self.set_string(ex, args.first())?,
            "OpenFile" => self.open_file(ex, args)?,
            "OpenStream" => self.open_stream(ex, args)?,
            "Close" => return self.close(ex),
            "WriteXMLDeclaration" => state_of(self)?.declaration(ex)?,
            "WriteStartElement" => {
                if args.len() >= 2 {
                    let local = name_arg(ex, args.first())?;
                    let ns = uri_arg(ex, args.get(1))?;
                    state_of(self)?.begin(ex, &local, ns.as_deref(), Declare::Auto)?;
                } else {
                    let full = name_arg(ex, args.first())?;
                    state_of(self)?.start_element_full(ex, &full)?;
                }
            }
            "WriteEndElement" => state_of(self)?.end_element(ex)?,
            "WriteAttribute" => {
                if args.len() >= 3 {
                    let local = name_arg(ex, args.first())?;
                    let ns = uri_arg(ex, args.get(1))?;
                    let value = text_arg(ex, args.get(2))?;
                    state_of(self)?.attribute(ex, &local, ns.as_deref(), &value)?;
                } else {
                    let full = name_arg(ex, args.first())?;
                    let value = text_arg(ex, args.get(1))?;
                    state_of(self)?.attribute_full(ex, &full, &value)?;
                }
            }
            "WriteNamespaceMapping" => {
                let prefix = name_arg(ex, args.first())?;
                let uri = text_arg(ex, args.get(1))?;
                state_of(self)?.namespace(ex, &prefix, &uri)?;
            }
            "WriteText" => {
                if !matches!(arg_value(ex, args.first())?, Value::String(_)) {
                    return Err(with_other(type_mismatch(1), true).into());
                }
                let s = text_arg(ex, args.first())?;
                state_of(self)?.text(ex, &s)?;
            }
            "WriteRaw" => {
                let s = text_arg(ex, args.first())?;
                state_of(self)?.raw(ex, &s)?;
            }
            "WriteComment" => {
                let s = text_arg(ex, args.first())?;
                state_of(self)?.comment(ex, &s)?;
            }
            "WriteCDATASection" => {
                let s = text_arg(ex, args.first())?;
                state_of(self)?.cdata(ex, &s)?;
            }
            "WriteProcessingInstruction" => {
                let target = name_arg(ex, args.first())?;
                let data = text_arg(ex, args.get(1))?;
                state_of(self)?.instruction(ex, &target, &data)?;
            }
            "WriteDocumentType" => self.write_doctype(ex, args)?,
            "WriteCurrent" => self.write_current(ex, args)?,
            "LookupPrefix" => {
                let uri = text_arg(ex, args.first())?;
                return Ok(state_of(self)?
                    .find_prefix(&uri)
                    .map_or(Value::Undefined, Value::from));
            }
            _ => return Err(not_implemented(t, m).into()),
        }
        Ok(Value::Undefined)
    }
}

impl XmlWriterObject {
    fn write_current(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        use bsl_lib::xml::XmlEvent as E;
        let rv = arg_value(ex, args.first())?;
        let node = super::xml_reader(ex, &rv)?.current_node();
        let mut st = state_of(self)?;
        let unsupported = || HostError::not_implemented("ЗаписьXML", "ЗаписатьТекущий");
        match node {
            None => {}
            Some(Ok(a)) => st.copy_attribute(ex, &a)?,
            Some(Err(E::Start {
                prefix,
                local,
                ns,
                attrs,
                ..
            })) => {
                let ns = (!ns.is_empty()).then_some(ns.as_str());
                let declare = if prefix.is_empty() {
                    Declare::Default
                } else {
                    Declare::Prefix(&prefix)
                };
                st.begin(ex, &local, ns, declare)?;
                for a in &attrs {
                    if a.qname == "xmlns" {
                        st.namespace(ex, "", &a.value)?;
                    } else if let Some(p) = a.qname.strip_prefix("xmlns:") {
                        st.namespace(ex, p, &a.value)?;
                    }
                }
                for a in attrs
                    .iter()
                    .filter(|a| a.qname != "xmlns" && !a.qname.starts_with("xmlns:"))
                {
                    st.copy_attribute(ex, a)?;
                }
            }
            Some(Err(E::End { .. })) => st.end_element(ex)?,
            Some(Err(E::Text(s) | E::Whitespace(s))) => st.text(ex, &s)?,
            Some(Err(E::CData(s))) => st.cdata(ex, &s)?,
            Some(Err(E::Comment(s))) => st.comment(ex, &s)?,
            Some(Err(E::Pi { target, data })) => st.instruction(ex, &target, &data)?,
            Some(Err(E::Declaration {
                version,
                encoding,
                standalone,
            })) => {
                st.grow(
                    ex,
                    96u64
                        .saturating_add(version.len() as u64)
                        .saturating_add(encoding.as_ref().map_or(0, String::len) as u64),
                )?;
                st.w.declaration_standalone(
                    &version,
                    encoding.as_deref(),
                    standalone == Some(true),
                )
                .map_err(write_error)?;
                st.started = true;
            }
            Some(Err(E::Doctype(d))) if is_ncname(&d) || split_qname(&d).is_some() => {
                st.doctype(ex, [&d, "", "", ""])?;
            }
            Some(Err(E::Doctype(_))) => return Err(unsupported().into()),
        }
        Ok(())
    }

    fn write_doctype(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        if args.len() < 3 {
            return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").raw().into());
        }
        if args.len() == 4 && !is_given(args.get(2)) {
            return Err(with_other(type_mismatch(4), true).into());
        }
        let mut parts = Vec::with_capacity(4);
        for a in args.iter().take(4) {
            if !is_given(Some(a)) {
                return Err(HostError::not_implemented("ЗаписьXML", "ЗаписатьТипДокумента").into());
            }
            parts.push(text_arg(ex, Some(a))?);
        }
        if parts.len() == 3 {
            parts.insert(1, String::new());
        }
        let [name, public, system, subset] = [&parts[0], &parts[1], &parts[2], &parts[3]];
        state_of(self)?.doctype(ex, [name, public, system, subset])
    }
}

fn new_writer(ty: TypeIdx, args: &[Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(ctor_not_implemented(ty).into());
    }
    Ok(Value::Object(Rc::new(XmlWriterObject {
        ty,
        st: RefCell::new(None),
    })))
}

fn plain_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<String> {
    let s = arg_str(ex, a)?;
    ex.charge(s.len() as u64 / 64)?;
    ex.reserve((s.len() as u64).saturating_mul(3))?;
    Ok(s.to_string_lossy())
}

fn plain_uri(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<String>> {
    if matches!(arg_value(ex, a)?, Value::Undefined) {
        return Ok(None);
    }
    let s = plain_arg(ex, a)?;
    Ok((!s.is_empty()).then_some(s))
}

impl XmlWriterObject {
    fn call_fi(
        &self,
        ex: &mut Execution,
        m: MemberId,
        name: &str,
        args: &[Arg],
    ) -> CallResult<Value> {
        let t = self.ty;
        match name {
            "SetBinaryData" => {
                if !args.is_empty() {
                    return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").raw().into());
                }
                let mut g = self.st.try_borrow_mut().map_err(|_| no_target())?;
                if g.is_some() {
                    return Err(not_implemented(t, m).into());
                }
                *g = Some(XmlWriterState::new_fi());
                return Ok(Value::Undefined);
            }
            "Close" => {
                let st = self.st.try_borrow_mut().map_err(|_| no_target())?.take();
                let Some(f) = st.and_then(|s| s.fi) else {
                    return Ok(Value::Undefined);
                };
                let bytes = f.finish().map_err(fi_error)?;
                ex.charge(bytes.len() as u64 / 64)?;
                ex.reserve(bytes.len() as u64)?;
                return Ok(crate::values::new_binary_data(bytes));
            }
            "OpenFile" | "OpenStream" | "WriteCurrent" | "LookupPrefix" => {
                return Err(not_implemented(t, m).into());
            }
            _ => {}
        }
        let Ok(mut st) = state_of(self) else {
            return Ok(Value::Undefined);
        };
        match name {
            "WriteXMLDeclaration" => {}
            "WriteStartElement" => {
                if args.len() >= 2 {
                    let local = plain_arg(ex, args.first())?;
                    let ns = plain_uri(ex, args.get(1))?;
                    st.fi_start(ex, &local, ns.as_deref())?;
                } else {
                    let full = plain_arg(ex, args.first())?;
                    if full.contains(':') && split_qname(&full).is_some() {
                        st.start_element_full(ex, &full)?;
                    } else {
                        st.fi_start(ex, &full, None)?;
                    }
                }
            }
            "WriteEndElement" => st.end_element(ex)?,
            "WriteAttribute" => {
                if args.len() >= 3 {
                    let local = plain_arg(ex, args.first())?;
                    let ns = plain_uri(ex, args.get(1))?;
                    let value = plain_arg(ex, args.get(2))?;
                    st.attribute(ex, &local, ns.as_deref(), &value)?;
                } else {
                    let full = plain_arg(ex, args.first())?;
                    let value = plain_arg(ex, args.get(1))?;
                    if split_qname(&full).is_some() {
                        st.attribute_full(ex, &full, &value)?;
                    } else {
                        st.attribute(ex, &full, None, &value)?;
                    }
                }
            }
            "WriteNamespaceMapping" => {
                let prefix = plain_arg(ex, args.first())?;
                let uri = plain_arg(ex, args.get(1))?;
                st.namespace(ex, &prefix, &uri)?;
            }
            "WriteText" | "WriteRaw" => {
                let s = plain_arg(ex, args.first())?;
                st.text(ex, &s)?;
            }
            "WriteComment" => {
                let s = plain_arg(ex, args.first())?;
                st.comment(ex, &s)?;
            }
            "WriteCDATASection" => {
                let s = plain_arg(ex, args.first())?;
                st.cdata(ex, &s)?;
            }
            "WriteProcessingInstruction" => {
                let target = plain_arg(ex, args.first())?;
                let data = plain_arg(ex, args.get(1))?;
                st.instruction(ex, &target, &data)?;
            }
            "WriteEntityReference" => {
                let name = plain_arg(ex, args.first())?;
                st.fi_grow(ex, name.len())?;
                st.with_fi(|f| f.entity(&name))?;
            }
            "WriteDocumentType" => {
                if args.len() < 4 {
                    return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").raw().into());
                }
                for a in args.iter().skip(1) {
                    if !plain_arg(ex, Some(a))?.is_empty() {
                        return Err(not_implemented(t, m).into());
                    }
                }
                st.fi_grow(ex, 0)?;
                st.with_fi(FiWriter::doctype)?;
            }
            _ => return Err(not_implemented(t, m).into()),
        }
        Ok(Value::Undefined)
    }
}

pub(super) fn register(reg: &mut Registry) {
    for ty in [types().writer, types().fi_writer] {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_ex, args| new_writer(ty, args))),
            },
        );
    }
    reg.type_impl(
        types().settings,
        TypeImpl {
            ctor: Some(Arc::new(settings_ctor)),
        },
    );
}
