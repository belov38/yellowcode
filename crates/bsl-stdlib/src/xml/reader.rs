use super::read_settings::{ReadSettings, ReadSettingsObject};
use super::{NS_XSI, NsContext, parse_error, types, xml_error};
use crate::binary::{read_stream, stream_of};
use crate::bind::{arg_i64, arg_str, arg_value, msg, type_mismatch};
use crate::collections::{
    ctor_not_implemented, method_name, not_implemented, property_name, property_ru,
};
use crate::enums::enum_value;
use crate::globals::reserve_units;
use bsl_lib::xml::{XmlAttr, XmlError, XmlEvent, XmlReader, decode_xml_bytes_partial};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx,
    TypeImpl, Value,
};
use std::any::Any;
use std::cell::{Cell, RefCell, RefMut};
use std::rc::Rc;
use std::sync::Arc;

const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

pub(crate) struct XmlReaderState {
    r: XmlReader,
    cur: Option<XmlEvent>,
    before: (u32, u32),
    pub(crate) ignore_whitespace: bool,
    stray: Option<(String, String)>,
    deferred: Option<XmlError>,
    ahead_checked: bool,
    broken: bool,
    attr: Option<usize>,
    open_attrs: Vec<Vec<XmlAttr>>,
    end_attrs: Vec<XmlAttr>,
    open_empty: Vec<bool>,
    end_empty: bool,
    pub(crate) settings: ReadSettings,
    decl: Option<(String, Option<String>, Option<bool>)>,
    failed_ahead: Option<XmlError>,
    encoding: String,
    pending: Option<XmlEvent>,
    started: bool,
}

const AHEAD_CHARS: usize = 4096;

pub(crate) struct SimpleText {
    pub text: String,
    pub prefix_ns: Option<String>,
}

fn is_declaration(a: &XmlAttr) -> bool {
    a.ns == XMLNS_NS || a.qname == "xmlns" || a.qname.starts_with("xmlns:")
}

impl XmlReaderState {
    fn new(text: String, deferred: Option<XmlError>, ignore_whitespace: bool) -> XmlReaderState {
        XmlReaderState {
            r: XmlReader::new(text),
            cur: None,
            before: (1, 1),
            ignore_whitespace,
            stray: None,
            deferred,
            ahead_checked: false,
            broken: false,
            attr: None,
            open_attrs: Vec::new(),
            end_attrs: Vec::new(),
            open_empty: Vec::new(),
            end_empty: false,
            settings: ReadSettings::of_source(),
            decl: None,
            failed_ahead: None,
            encoding: "UTF-8".into(),
            pending: None,
            started: false,
        }
    }

    fn merge(&mut self, e: XmlError) -> XmlError {
        match &self.deferred {
            Some(d) if (e.line, e.col) >= (d.line, d.col) => self.deferred.take().unwrap_or(e),
            _ => e,
        }
    }

    fn check_ahead(&mut self) -> Option<XmlError> {
        self.ahead_checked = true;
        match self.r.check_ahead(AHEAD_CHARS) {
            Err(e) => Some(self.merge(e)),
            Ok(true) => self.deferred.take(),
            Ok(false) => None,
        }
    }

    fn next_event(&mut self, ex: &mut Execution) -> CallResult<Option<XmlEvent>> {
        ex.charge(1)?;
        if let Some(e) = self.pending.take() {
            return Ok(Some(e));
        }
        match self.next_raw() {
            Ok(e) => Ok(e),
            Err(e) => {
                self.broken = true;
                self.cur = None;
                self.attr = None;
                Err(parse_error(ex, &e).into())
            }
        }
    }

    fn next_raw(&mut self) -> Result<Option<XmlEvent>, XmlError> {
        if let Some(e) = self.failed_ahead.take() {
            return Err(e);
        }
        if self.broken {
            return Ok(None);
        }
        if !self.ahead_checked
            && let Some(e) = self.check_ahead()
        {
            return Err(e);
        }
        match self.r.next() {
            Ok(Some(e)) => {
                self.attr = None;
                match &e {
                    XmlEvent::Start { attrs, empty, .. } => {
                        self.open_attrs.push(attrs.clone());
                        self.open_empty.push(*empty);
                    }
                    XmlEvent::End { .. } => {
                        self.end_attrs = self.open_attrs.pop().unwrap_or_default();
                        self.end_empty = self.open_empty.pop().unwrap_or(false);
                    }
                    XmlEvent::Declaration {
                        version,
                        encoding,
                        standalone,
                    } => self.decl = Some((version.clone(), encoding.clone(), *standalone)),
                    _ => {}
                }
                Ok(Some(e))
            }
            Ok(None) => match self.deferred.take() {
                Some(d) => Err(d),
                None => Ok(None),
            },
            Err(e) => Err(self.merge(e)),
        }
    }

    pub(crate) fn read(&mut self, ex: &mut Execution) -> CallResult<bool> {
        self.read_nodes(ex, false)
    }

    fn read_nodes(&mut self, ex: &mut Execution, comments: bool) -> CallResult<bool> {
        loop {
            self.before = self.r.position();
            match self.next_event(ex)? {
                None => {
                    self.cur = None;
                    self.attr = None;
                    return Ok(false);
                }
                Some(XmlEvent::Whitespace(_)) if self.ignore_whitespace => {}
                Some(XmlEvent::Comment(_)) if !comments => {}
                Some(XmlEvent::Declaration { .. }) => {}
                Some(e) => {
                    self.cur = Some(e);
                    return Ok(true);
                }
            }
        }
    }

    fn read_object(&mut self, ex: &mut Execution) -> CallResult<bool> {
        loop {
            if self.pending.is_none() {
                self.before = self.r.position();
            }
            let Some(e) = self.next_event(ex)? else {
                self.cur = None;
                self.attr = None;
                return Ok(false);
            };
            let e = if !self.started
                && !self.settings.ignore_decl
                && !matches!(e, XmlEvent::Declaration { .. })
            {
                self.pending = Some(e);
                XmlEvent::Declaration {
                    version: "1.0".into(),
                    encoding: None,
                    standalone: None,
                }
            } else {
                e
            };
            let st = &self.settings;
            let keep = match &e {
                XmlEvent::Whitespace(_) => st.use_ignorable_whitespace || !self.ignore_whitespace,
                XmlEvent::Comment(_) => !st.ignore_comments,
                XmlEvent::Declaration { .. } => !st.ignore_decl,
                XmlEvent::Doctype(_) => !st.ignore_doctype,
                XmlEvent::Pi { .. } => !st.ignore_pi,
                _ => true,
            };
            if !keep {
                continue;
            }
            let merge = st.cdata_as_text;
            let e = match e {
                XmlEvent::Text(t) | XmlEvent::CData(t) if merge => {
                    let mut text = t;
                    while self.r.at_character_data() {
                        ex.charge(1)?;
                        match self.next_raw() {
                            Ok(Some(
                                XmlEvent::Text(t) | XmlEvent::CData(t) | XmlEvent::Whitespace(t),
                            )) => {
                                ex.reserve(
                                    (text.len() as u64)
                                        .saturating_add(t.len() as u64)
                                        .saturating_mul(2),
                                )?;
                                text.push_str(&t);
                            }
                            Ok(_) => return Err(xml_error(msg::XML_INVALID_DATA).into()),
                            Err(e) => {
                                self.broken = true;
                                self.failed_ahead = Some(e);
                                break;
                            }
                        }
                    }
                    XmlEvent::Text(text)
                }
                e => e,
            };
            self.started = true;
            self.cur = Some(e);
            return Ok(true);
        }
    }

    fn skip_object(&mut self, ex: &mut Execution) -> CallResult<()> {
        let inside_text = matches!(
            self.cur,
            Some(
                XmlEvent::Text(_)
                    | XmlEvent::Whitespace(_)
                    | XmlEvent::CData(_)
                    | XmlEvent::Comment(_)
                    | XmlEvent::Pi { .. }
            )
        ) && !self.open_attrs.is_empty();
        if !inside_text {
            return self.skip(ex);
        }
        let mut depth = 0usize;
        loop {
            match self.next_event(ex)? {
                Some(e @ XmlEvent::End { .. }) if depth == 0 => {
                    self.cur = Some(e);
                    return Ok(());
                }
                Some(XmlEvent::Start { .. }) => depth += 1,
                Some(XmlEvent::End { .. }) => depth -= 1,
                Some(_) => {}
                None => return Err(xml_error(msg::XML_INVALID_DATA).into()),
            }
        }
    }

    pub(crate) fn current_node(&self) -> Option<Result<XmlAttr, XmlEvent>> {
        if let Some(i) = self.attr
            && let Some(a) = self.walk_attributes().get(i)
        {
            return Some(Ok((*a).clone()));
        }
        self.cur.clone().map(Err)
    }

    fn levels(&self) -> impl Iterator<Item = &Vec<XmlAttr>> {
        let end = matches!(self.cur, Some(XmlEvent::End { .. })).then_some(&self.end_attrs);
        self.open_attrs.iter().chain(end)
    }

    fn context(&self, ex: &mut Execution) -> CallResult<NsContext> {
        let decls: Vec<(&str, &str)> = self
            .levels()
            .flatten()
            .filter(|a| is_declaration(a))
            .map(|a| {
                let prefix = a.qname.strip_prefix("xmlns:").unwrap_or("");
                (prefix, a.value.as_str())
            })
            .collect();
        NsContext::of(ex, self.open_attrs.len() as u64, decls.into_iter())
    }

    fn inherited(&self, qname: &str) -> Option<&str> {
        let levels: Vec<&Vec<XmlAttr>> = self.levels().collect();
        levels
            .into_iter()
            .rev()
            .find_map(|l| l.iter().find(|a| a.qname == qname))
            .map(|a| a.value.as_str())
    }

    pub(crate) fn end_tag_position(&self) -> (u32, u32) {
        match &self.cur {
            Some(XmlEvent::End { prefix, .. }) if !prefix.is_empty() => {
                let (line, col) = self.before;
                (line, col + 2 + prefix.chars().count() as u32)
            }
            _ => self.r.position(),
        }
    }

    pub(crate) fn read_tree(
        &mut self,
        ex: &mut Execution,
    ) -> CallResult<bsl_lib::xdto::XmlElement> {
        if self.cur.is_some() {
            return Err(xml_error(msg::XML_INVALID_DATA).into());
        }
        let tree = match bsl_lib::xdto::read_tree(&mut self.r) {
            Ok(t) => t,
            Err(e) => {
                let e = self.merge(e);
                self.broken = true;
                return Err(parse_error(ex, &e).into());
            }
        };
        match self.deferred.take() {
            Some(d) => Err(parse_error(ex, &d).into()),
            None => Ok(tree),
        }
    }

    fn event_bytes<E>(
        mut total: Option<u64>,
        event: Option<&XmlEvent>,
        charge: &mut impl FnMut(u64) -> Result<(), E>,
    ) -> Result<Option<u64>, E> {
        fn add(total: Option<u64>, bytes: usize) -> Option<u64> {
            total?.checked_add(u64::try_from(bytes).ok()?)
        }
        match event {
            None => {}
            Some(XmlEvent::Declaration {
                version, encoding, ..
            }) => {
                total = add(total, version.capacity());
                total = add(total, encoding.as_ref().map_or(0, String::capacity));
            }
            Some(XmlEvent::Start {
                qname,
                prefix,
                local,
                ns,
                attrs,
                ..
            }) => {
                for text in [qname, prefix, local, ns] {
                    total = add(total, text.capacity());
                }
                total = add(
                    total,
                    attrs
                        .capacity()
                        .saturating_mul(std::mem::size_of::<XmlAttr>()),
                );
                charge(attrs.len() as u64)?;
                for a in attrs {
                    for text in [&a.qname, &a.prefix, &a.local, &a.ns, &a.value] {
                        total = add(total, text.capacity());
                    }
                }
            }
            Some(XmlEvent::End {
                qname,
                prefix,
                local,
                ns,
            }) => {
                for text in [qname, prefix, local, ns] {
                    total = add(total, text.capacity());
                }
            }
            Some(
                XmlEvent::Text(text)
                | XmlEvent::Whitespace(text)
                | XmlEvent::CData(text)
                | XmlEvent::Comment(text)
                | XmlEvent::Doctype(text),
            ) => total = add(total, text.capacity()),
            Some(XmlEvent::Pi { target, data }) => {
                total = add(total, target.capacity());
                total = add(total, data.capacity());
            }
        }
        Ok(total)
    }

    pub(crate) fn retained_bytes<E>(
        &self,
        mut charge: impl FnMut(u64) -> Result<(), E>,
    ) -> Result<Option<u64>, E> {
        fn add(total: Option<u64>, bytes: usize) -> Option<u64> {
            total?.checked_add(u64::try_from(bytes).ok()?)
        }
        let mut total = self.r.retained_bytes(&mut charge)?;
        for event in [&self.cur, &self.pending] {
            total = Self::event_bytes(total, event.as_ref(), &mut charge)?;
        }
        for attrs in self
            .open_attrs
            .iter()
            .chain(std::iter::once(&self.end_attrs))
        {
            total = add(
                total,
                attrs
                    .capacity()
                    .saturating_mul(std::mem::size_of::<XmlAttr>()),
            );
            charge(attrs.len() as u64)?;
            for a in attrs {
                for text in [&a.qname, &a.prefix, &a.local, &a.ns, &a.value] {
                    total = add(total, text.capacity());
                }
            }
        }
        total = add(
            total,
            self.open_attrs
                .capacity()
                .saturating_mul(std::mem::size_of::<Vec<XmlAttr>>()),
        );
        if let Some((ns, local)) = &self.stray {
            total = add(total, ns.capacity());
            total = add(total, local.capacity());
        }
        if let Some(deferred) = &self.deferred {
            total = add(total, deferred.message.capacity());
        }
        if let Some(failed) = &self.failed_ahead {
            total = add(total, failed.message.capacity());
        }
        total = add(total, self.open_empty.capacity());
        if let Some((version, encoding, _)) = &self.decl {
            total = add(total, version.capacity());
            total = add(total, encoding.as_ref().map_or(0, String::capacity));
        }
        total = add(total, self.encoding.capacity());
        total = add(total, self.settings.version.capacity());
        total = add(total, self.settings.lang.capacity());
        Ok(total)
    }

    pub(crate) fn node(&self) -> Option<&XmlEvent> {
        self.cur.as_ref()
    }

    pub(crate) fn at_start(&self) -> bool {
        matches!(self.cur, Some(XmlEvent::Start { .. }))
    }

    pub(crate) fn lookup_namespace(&self, prefix: &str) -> Option<&str> {
        self.r.lookup_namespace(prefix)
    }

    fn walk_attributes(&self) -> Vec<&XmlAttr> {
        let attrs: &[XmlAttr] = match &self.cur {
            Some(XmlEvent::Start { attrs, .. }) => attrs,
            Some(XmlEvent::End { .. }) => &self.end_attrs,
            _ => &[],
        };
        let mut walk: Vec<&XmlAttr> = attrs.iter().filter(|a| is_declaration(a)).collect();
        walk.extend(attrs.iter().filter(|a| !is_declaration(a)));
        walk
    }

    pub(crate) fn read_attribute(&mut self) -> bool {
        let next = self.attr.map_or(0, |i| i + 1);
        if next < self.walk_attributes().len() {
            self.attr = Some(next);
            true
        } else {
            false
        }
    }

    pub(crate) fn on_attribute(&self) -> bool {
        self.attr.is_some()
    }

    fn cursor_attribute(&self) -> Option<(&str, &str, &str, &str, &str)> {
        let a = *self.walk_attributes().get(self.attr?)?;
        if is_declaration(a) {
            let local = a.qname.strip_prefix("xmlns:").unwrap_or("xmlns");
            let prefix = if a.qname == "xmlns" { "" } else { "xmlns" };
            return Some((&a.qname, prefix, local, XMLNS_NS, &a.value));
        }
        Some((&a.qname, &a.prefix, &a.local, &a.ns, &a.value))
    }

    pub(crate) fn node_type(&self) -> &'static str {
        if self.attr.is_some() && self.end_empty && matches!(self.cur, Some(XmlEvent::End { .. })) {
            return "EndElement";
        }
        if self.attr.is_some() {
            return "Attribute";
        }
        match &self.cur {
            None => "None",
            Some(XmlEvent::Declaration { .. }) => "XMLDeclaration",
            Some(XmlEvent::Start { .. }) => "StartElement",
            Some(XmlEvent::End { .. }) => "EndElement",
            Some(XmlEvent::Whitespace(_)) if self.settings.use_ignorable_whitespace => "Whitespace",
            Some(XmlEvent::CData(_)) if !self.settings.cdata_as_text => "CDATASection",
            Some(XmlEvent::Text(_) | XmlEvent::Whitespace(_) | XmlEvent::CData(_)) => "Text",
            Some(XmlEvent::Comment(_)) => "Comment",
            Some(XmlEvent::Pi { .. }) => "ProcessingInstruction",
            Some(XmlEvent::Doctype(_)) => "DocumentTypeDefinition",
        }
    }

    pub(crate) fn all_attributes(&self) -> Vec<&XmlAttr> {
        match &self.cur {
            Some(XmlEvent::Start { attrs, .. }) => attrs.iter().collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn attributes(&self) -> Vec<&XmlAttr> {
        match &self.cur {
            Some(XmlEvent::Start { attrs, .. }) => {
                attrs.iter().filter(|a| !is_declaration(a)).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn attribute_in(&self, ns: &str, local: &str) -> Option<&str> {
        self.attributes()
            .into_iter()
            .find(|a| a.ns == ns && a.local == local)
            .map(|a| a.value.as_str())
    }

    pub(crate) fn xsi_type(&self) -> Option<(String, String)> {
        let v = self.attribute_in(NS_XSI, "type")?.trim();
        let (prefix, local) = v.split_once(':').unwrap_or(("", v));
        let ns = self.lookup_namespace(prefix).unwrap_or_default();
        Some((ns.to_string(), local.to_string()))
    }

    pub(crate) fn xsi_type_text(&self) -> Option<(String, bool)> {
        let v = self.attribute_in(NS_XSI, "type")?.trim();
        let prefix = v.split_once(':').map_or("", |(p, _)| p);
        Some((v.to_string(), self.lookup_namespace(prefix).is_some()))
    }

    pub(crate) fn position_after_element(&mut self, ex: &mut Execution) -> CallResult<(u32, u32)> {
        self.skip(ex)?;
        Ok(self.r.position())
    }

    pub(crate) fn is_nil(&self) -> bool {
        self.attribute_in(NS_XSI, "nil")
            .is_some_and(|v| matches!(v.trim(), "true" | "1"))
    }

    pub(crate) fn read_simple(
        &mut self,
        ex: &mut Execution,
        qname: bool,
    ) -> CallResult<SimpleText> {
        let mut text = String::new();
        let mut prefix_ns = None;
        loop {
            let Some(e) = self.next_event(ex)? else {
                return Err(xml_error(msg::XML_INVALID_DATA).into());
            };
            match e {
                XmlEvent::Text(s) | XmlEvent::Whitespace(s) | XmlEvent::CData(s) => {
                    ex.reserve(
                        (text.len() as u64)
                            .saturating_add(s.len() as u64)
                            .saturating_mul(2),
                    )?;
                    text.push_str(&s);
                    if qname {
                        let t = text.trim();
                        let p = t.split_once(':').map_or("", |(p, _)| p);
                        prefix_ns = self.r.lookup_namespace(p).map(str::to_string);
                    }
                }
                XmlEvent::Comment(_) | XmlEvent::Pi { .. } => {}
                XmlEvent::End { .. } => break,
                other => {
                    if let XmlEvent::Start { ns, local, .. } = &other {
                        self.stray = Some((ns.clone(), local.clone()));
                    }
                    return Err(xml_error(msg::XML_INVALID_DATA).into());
                }
            }
        }
        self.read(ex)?;
        Ok(SimpleText { text, prefix_ns })
    }

    pub(crate) fn stray_child(&self) -> Option<&(String, String)> {
        self.stray.as_ref()
    }

    pub(crate) fn skip(&mut self, ex: &mut Execution) -> CallResult<()> {
        if !self.at_start() {
            return Ok(());
        }
        let mut depth = 1usize;
        while depth > 0 {
            match self.next_event(ex)? {
                Some(e) => {
                    match &e {
                        XmlEvent::Start { .. } => depth += 1,
                        XmlEvent::End { .. } => depth -= 1,
                        _ => {}
                    }
                    self.cur = Some(e);
                }
                None => return Err(xml_error(msg::XML_INVALID_DATA).into()),
            }
        }
        Ok(())
    }

    pub(crate) fn move_to_content(
        &mut self,
        ex: &mut Execution,
        whitespace: bool,
    ) -> CallResult<()> {
        loop {
            let content = match &self.cur {
                Some(
                    XmlEvent::Start { .. }
                    | XmlEvent::End { .. }
                    | XmlEvent::Text(_)
                    | XmlEvent::CData(_),
                ) => true,
                Some(XmlEvent::Whitespace(_)) => whitespace,
                _ => false,
            };
            if content || !self.read(ex)? {
                return Ok(());
            }
        }
    }

    fn name(&self) -> String {
        if let Some((name, ..)) = self.cursor_attribute() {
            return name.to_string();
        }
        match &self.cur {
            Some(XmlEvent::Start { qname, .. } | XmlEvent::End { qname, .. }) => qname.clone(),
            Some(XmlEvent::Pi { target, .. }) => target.clone(),
            Some(XmlEvent::Text(_) | XmlEvent::Whitespace(_) | XmlEvent::CData(_)) => {
                "#text".into()
            }
            Some(XmlEvent::Comment(_)) => "#comment".into(),
            Some(XmlEvent::Declaration { .. }) => String::new(),
            Some(XmlEvent::Doctype(s)) => s.split_whitespace().next().unwrap_or_default().into(),
            _ => String::new(),
        }
    }

    fn value(&self) -> String {
        if let Some((.., value)) = self.cursor_attribute() {
            return value.to_string();
        }
        match &self.cur {
            Some(
                XmlEvent::Text(s)
                | XmlEvent::Whitespace(s)
                | XmlEvent::CData(s)
                | XmlEvent::Comment(s),
            ) => s.clone(),
            Some(XmlEvent::Pi { data, .. }) => data.clone(),
            Some(XmlEvent::Doctype(s)) => s
                .split_once('[')
                .and_then(|(_, r)| r.rsplit_once(']'))
                .map(|(sub, _)| sub.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }
}

pub(crate) struct XmlReaderObject {
    ty: TypeIdx,
    st: RefCell<Option<XmlReaderState>>,
    rootless: Cell<bool>,
    ignore_whitespace: Cell<bool>,
}

fn declared_encoding(text: &str) -> Option<String> {
    let head = text.trim_start_matches('\u{FEFF}');
    let decl = head.strip_prefix("<?xml")?.split("?>").next()?;
    let rest = &decl[decl.find("encoding")? + "encoding".len()..];
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let q = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let rest = &rest[1..];
    Some(rest[..rest.find(q)?].to_string())
}

fn no_source() -> HostError {
    xml_error(msg::XML_NO_SOURCE)
}

fn state_of(r: &XmlReaderObject) -> CallResult<RefMut<'_, XmlReaderState>> {
    let g = r.st.try_borrow_mut().map_err(|_| no_source())?;
    RefMut::filter_map(g, Option::as_mut).map_err(|_| no_source().into())
}

pub(crate) fn xml_reader<'a>(
    _ex: &mut Execution,
    v: &'a Value,
) -> CallResult<RefMut<'a, XmlReaderState>> {
    let Some(r) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<XmlReaderObject>())
    else {
        return Err(type_mismatch(1).into());
    };
    state_of(r)
}

pub(crate) fn reader_live_bytes(
    ex: &mut Execution,
    v: &Value,
) -> Result<Option<u64>, bsl_vm::Exception> {
    let Some(reader) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<XmlReaderObject>())
    else {
        return Ok(None);
    };
    let Ok(state) = reader.st.try_borrow() else {
        return Ok(None);
    };
    match &*state {
        Some(state) => state.retained_bytes(|units| ex.charge(units)),
        None => Ok(Some(0)),
    }
}

impl XmlReaderObject {
    fn fast(&self) -> bool {
        self.ty == types().fi_reader
    }

    fn open_text(&self, text: String, deferred: Option<XmlError>) -> CallResult<()> {
        self.open_with(text, deferred, None, "UTF-8".into())
    }

    fn open_with(
        &self,
        text: String,
        deferred: Option<XmlError>,
        settings: Option<ReadSettings>,
        encoding: String,
    ) -> CallResult<()> {
        if let Some(s) = &settings {
            self.ignore_whitespace.set(s.ignore_whitespace);
        }
        let mut st = XmlReaderState::new(text, deferred, self.ignore_whitespace.get());
        st.settings = settings.unwrap_or_else(ReadSettings::of_source);
        st.encoding = encoding;
        *self.st.try_borrow_mut().map_err(|_| no_source())? = Some(st);
        self.rootless.set(false);
        Ok(())
    }

    fn open_fast_infoset(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        if args.is_empty() {
            return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").raw().into());
        }
        let v = arg_value(ex, args.first())?;
        let Some(bytes) = crate::values::binary_data_bytes(&v) else {
            return Err(type_mismatch(1).into());
        };
        let mut refused = None;
        let mut total = 0u64;
        let decoded = super::fi_codec::decode(bytes, &mut |n| {
            let n = u64::try_from(n).unwrap_or(u64::MAX);
            total = total.saturating_add(n);
            match ex
                .charge(n / 64)
                .and_then(|()| ex.reserve(total.saturating_mul(2)))
            {
                Ok(()) => true,
                Err(e) => {
                    refused = Some(e);
                    false
                }
            }
        });
        let doc = match decoded {
            Ok(d) => d,
            Err(super::fi_codec::FiError::Budget) => {
                return Err(match refused {
                    Some(e) => e.into(),
                    None => no_source().into(),
                });
            }
            Err(super::fi_codec::FiError::NotFastInfoset) => {
                return Err(xml_error(msg::FI_NOT_DOCUMENT).into());
            }
            Err(super::fi_codec::FiError::Unsupported(what)) => {
                return Err(HostError::not_implemented(
                    "ЧтениеFastInfoset",
                    &format!("УстановитьДвоичныеДанные: {what}"),
                )
                .into());
            }
        };
        reserve_units(ex, doc.text.len(), 4)?;
        self.open_text(doc.text, None)?;
        self.rootless.set(!doc.has_root);
        Ok(())
    }

    fn open_file(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let path = arg_str(ex, args.first())?.to_string_lossy();
        let settings = settings_arg(ex, args.get(1))?;
        let bytes = crate::text::read_file(ex, &path)?;
        self.open_bytes(ex, bytes, settings)
    }

    fn open_bytes(
        &self,
        ex: &mut Execution,
        bytes: Vec<u8>,
        settings: Option<ReadSettings>,
    ) -> CallResult<()> {
        reserve_units(ex, bytes.len(), 4)?;
        let (text, deferred) = decode_xml_bytes_partial(&bytes);
        drop(bytes);
        let encoding = declared_encoding(&text).unwrap_or_else(|| "UTF-8".into());
        self.open_with(text, deferred, settings, encoding)
    }

    fn open_stream(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        let first = arg_value(ex, args.first())?;
        let Some(s) = stream_of(&first) else {
            return Err(type_mismatch(1).into());
        };
        let settings = settings_arg(ex, args.get(1))?;
        let bytes = read_stream(ex, &s, u64::MAX)?;
        self.open_bytes(ex, bytes, settings)
    }

    fn with_state<T>(&self, f: impl FnOnce(&mut XmlReaderState) -> CallResult<T>) -> CallResult<T> {
        let mut g = state_of(self)?;
        f(&mut g)
    }
}

fn settings_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<ReadSettings>> {
    let v = arg_value(ex, a)?;
    if matches!(v, Value::Undefined) {
        return Ok(None);
    }
    match ReadSettingsObject::of(&v) {
        Some(s) => Ok(Some(s.clone())),
        None => Err(type_mismatch(2).into()),
    }
}

fn find_attribute<'a>(
    ex: &mut Execution,
    st: &'a XmlReaderState,
    args: &[Arg],
) -> CallResult<Option<&'a XmlAttr>> {
    let attrs = st.all_attributes();
    let first = arg_value(ex, args.first())?;
    if let Value::Number(_) = first {
        let i = arg_i64(ex, args.first(), 1)?;
        return Ok(usize::try_from(i).ok().and_then(|i| attrs.get(i)).copied());
    }
    let name = arg_str(ex, args.first())?.to_string_lossy();
    if args.len() >= 2 {
        let uri = arg_str(ex, args.get(1))?.to_string_lossy();
        return Ok(attrs.into_iter().find(|a| a.local == name && a.ns == uri));
    }
    Ok(attrs.into_iter().find(|a| a.qname == name))
}

fn attribute_at<'a>(
    ex: &mut Execution,
    st: &'a XmlReaderState,
    a: Option<&Arg>,
) -> CallResult<Option<&'a XmlAttr>> {
    let i = arg_i64(ex, a, 1)?;
    Ok(st
        .all_attributes()
        .into_iter()
        .nth(usize::try_from(i).unwrap_or(usize::MAX)))
}

impl HostObject for XmlReaderObject {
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
        let Some(name) = property_name(t, m) else {
            return Err(not_implemented(t, m).into());
        };
        if name == "IgnoreWhitespace" {
            return Ok(Value::Bool(self.ignore_whitespace.get()));
        }
        let st = self.st.try_borrow().map_err(|_| no_source())?;
        let st = st.as_ref();
        if !self.fast() {
            let text = |s: &str| Ok(Value::from(s));
            match (name, st) {
                ("Settings", _) => {
                    return ReadSettingsObject::new_value(
                        ex,
                        st.map_or_else(ReadSettings::default, |s| s.settings.clone()),
                    );
                }
                ("NamespaceContext", None) => return Ok(Value::Undefined),
                ("NamespaceContext", Some(s)) => return Ok(s.context(ex)?.into_value()),
                ("XMLVersion" | "XMLEncoding" | "InputEncoding" | "Lang" | "BaseURI", None) => {
                    return text("");
                }
                ("XMLVersion", Some(s)) => {
                    return text(s.decl.as_ref().map_or("1.0", |d| d.0.as_str()));
                }
                ("XMLEncoding" | "InputEncoding", Some(s)) => return text(&s.encoding),
                ("Standalone", _) => {
                    return Ok(Value::Bool(
                        st.and_then(|s| s.decl.as_ref()).and_then(|d| d.2) == Some(true),
                    ));
                }
                ("Lang", Some(s)) => return text(s.inherited("xml:lang").unwrap_or_default()),
                ("Space", _) => {
                    let preserve = st.and_then(|s| s.inherited("xml:space")) == Some("preserve");
                    return enum_value(
                        types().space,
                        if preserve { "Preserve" } else { "Default" },
                    )
                    .ok_or_else(|| not_implemented(t, m).into());
                }
                ("BaseURI", Some(_)) => return text(""),
                ("IsDefaultAttribute", _) => {
                    return Ok(if st.is_some_and(XmlReaderState::on_attribute) {
                        Value::Bool(false)
                    } else {
                        Value::Undefined
                    });
                }
                _ => {}
            }
        }
        let text = |s: &str| Ok(Value::String(Str::from(s)));
        let on_attr = st.and_then(XmlReaderState::cursor_attribute);
        let (ns, prefix, local) = match st.and_then(|s| s.node()) {
            _ if on_attr.is_some() => on_attr.map_or(("", "", ""), |(_, p, l, n, _)| (n, p, l)),
            Some(XmlEvent::Start {
                ns, prefix, local, ..
            })
            | Some(XmlEvent::End {
                ns, prefix, local, ..
            }) => (ns.as_str(), prefix.as_str(), local.as_str()),
            Some(XmlEvent::Text(_) | XmlEvent::Whitespace(_) | XmlEvent::CData(_)) => {
                ("", "", "#text")
            }
            _ => ("", "", ""),
        };
        let kind = st.map_or("None", XmlReaderState::node_type);
        let nameless = self.fast()
            && on_attr.is_none()
            && matches!(
                st.and_then(|s| s.node()),
                Some(
                    XmlEvent::Text(_)
                        | XmlEvent::Whitespace(_)
                        | XmlEvent::CData(_)
                        | XmlEvent::Comment(_)
                )
            );
        let local = if nameless { "" } else { local };
        match name {
            "NodeType" => {
                let kind = if self.fast()
                    && on_attr.is_none()
                    && matches!(st.and_then(|s| s.node()), Some(XmlEvent::CData(_)))
                {
                    "CDATASection"
                } else {
                    kind
                };
                enum_value(types().node_type, kind).ok_or_else(|| not_implemented(t, m).into())
            }
            "Name" if nameless => text(""),
            "Name"
                if self.fast()
                    && matches!(st.and_then(|s| s.node()), Some(XmlEvent::End { .. })) =>
            {
                text(local)
            }
            "Name" => text(&st.map(XmlReaderState::name).unwrap_or_default()),
            "LocalName" => text(local),
            "Prefix" => text(prefix),
            "NamespaceURI" => text(ns),
            "Value" => {
                let v = st.map(XmlReaderState::value).unwrap_or_default();
                ex.charge(v.len() as u64 / 64)?;
                text(&v)
            }
            "HasValue" => Ok(Value::Bool(matches!(kind, "Text" | "Attribute"))),
            "HasName" => Ok(Value::Bool(matches!(
                kind,
                "Attribute"
                    | "StartElement"
                    | "EndElement"
                    | "ProcessingInstruction"
                    | "XMLDeclaration"
                    | "DocumentTypeDefinition"
            ))),
            "IsWhitespace" => Ok(Value::Bool(matches!(
                st.and_then(|s| s.node()),
                Some(XmlEvent::Whitespace(_))
            ))),
            "IsCharacters" => Ok(Value::Bool(kind == "Text")),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let t = self.ty;
        match property_name(t, m) {
            Some("IgnoreWhitespace") => {
                let on = bsl_vm::ops::to_bool(ex, &v)?;
                self.ignore_whitespace.set(on);
                if let Ok(mut g) = self.st.try_borrow_mut()
                    && let Some(s) = g.as_mut()
                {
                    s.ignore_whitespace = on;
                }
                Ok(())
            }
            Some(_) => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(property_ru(t, m))
                .raw()
                .into()),
            None => Err(not_implemented(t, m).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = self.ty;
        let Some(name) = method_name(t, m) else {
            return Err(not_implemented(t, m).into());
        };
        let args: &[Arg] = args;
        if self.fast() {
            match name {
                "SetBinaryData" => {
                    self.open_fast_infoset(ex, args)?;
                    return Ok(Value::Undefined);
                }
                "OpenFile" | "OpenStream" => return Err(not_implemented(t, m).into()),
                "Read" if matches!(self.st.try_borrow().as_deref(), Ok(None)) => {
                    return Err(xml_error(msg::FI_INDEX_RANGE).into());
                }
                "Read" if self.rootless.get() => {
                    return Err(xml_error(msg::FI_NO_ROOT).into());
                }
                _ => {}
            }
        }
        match name {
            "SetString" => {
                let Value::String(s) = arg_value(ex, args.first())? else {
                    return Err(type_mismatch(1).into());
                };
                let settings = settings_arg(ex, args.get(1))?;
                reserve_units(ex, s.len(), 4)?;
                self.open_with(s.to_string_lossy(), None, settings, "UTF-8".into())?;
            }
            "OpenFile" => self.open_file(ex, args)?,
            "OpenStream" => self.open_stream(ex, args)?,
            "Read" if self.fast() => {
                return Ok(Value::Bool(self.with_state(|s| s.read_nodes(ex, true))?));
            }
            "Read" if matches!(self.st.try_borrow().as_deref(), Ok(None)) => {
                return Ok(Value::Bool(false));
            }
            "Read" => return Ok(Value::Bool(self.with_state(|s| s.read_object(ex))?)),
            "FirstAttribute" => {
                return Ok(Value::Bool(self.with_state(|s| {
                    s.attr = None;
                    Ok(s.read_attribute())
                })?));
            }
            "NextAttribute" => {
                return Ok(Value::Bool(self.with_state(|s| Ok(s.read_attribute()))?));
            }
            "ReadAttribute" => {
                return Ok(Value::Bool(self.with_state(|s| Ok(s.read_attribute()))?));
            }
            "MoveToContent" => {
                let ws = !matches!(arg_value(ex, args.first())?, Value::Undefined)
                    && crate::bind::arg_bool(ex, args.first())?;
                let kind = self.with_state(|s| {
                    if s.on_attribute() {
                        s.read(ex)?;
                    }
                    s.move_to_content(ex, ws)?;
                    Ok(s.node_type())
                })?;
                return enum_value(types().node_type, kind)
                    .ok_or_else(|| not_implemented(t, m).into());
            }
            "Skip" if self.fast() => self.with_state(|s| s.skip(ex))?,
            "Skip" => self.with_state(|s| s.skip_object(ex))?,
            "AttributeValue"
            | "GetAttribute"
            | "AttributeName"
            | "AttributeLocalName"
            | "AttributePrefix"
            | "AttributeNamespaceURI"
                if matches!(self.st.try_borrow().as_deref(), Ok(None)) =>
            {
                return Ok(Value::from(""));
            }
            "Close" => {
                if let Ok(mut g) = self.st.try_borrow_mut() {
                    *g = None;
                }
                self.rootless.set(false);
            }
            "AttributeCount" => {
                let n = self.with_state(|s| Ok(s.all_attributes().len()))?;
                return Ok(Value::Number(bsl_prim::Number::from_i64(n as i64)));
            }
            "AttributeValue" | "GetAttribute" => {
                let st = state_of(self)?;
                return Ok(match find_attribute(ex, &st, args)? {
                    Some(a) => Value::from(a.value.as_str()),
                    None => Value::Undefined,
                });
            }
            "AttributeName"
            | "AttributeLocalName"
            | "AttributePrefix"
            | "AttributeNamespaceURI" => {
                let st = state_of(self)?;
                let Some(a) = attribute_at(ex, &st, args.first())? else {
                    return Ok(Value::Undefined);
                };
                let s = match name {
                    "AttributeName" => &a.qname,
                    "AttributeLocalName" => &a.local,
                    "AttributePrefix" => &a.prefix,
                    _ => &a.ns,
                };
                return Ok(Value::from(s.as_str()));
            }
            _ => return Err(not_implemented(t, m).into()),
        }
        Ok(Value::Undefined)
    }
}

fn new_reader(ty: TypeIdx, args: &[Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(ctor_not_implemented(ty).into());
    }
    Ok(Value::Object(Rc::new(XmlReaderObject {
        ty,
        st: RefCell::new(None),
        rootless: Cell::new(false),
        ignore_whitespace: Cell::new(ty == types().reader),
    })))
}

pub(super) fn register(reg: &mut Registry) {
    for ty in [types().reader, types().fi_reader] {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_ex, args| new_reader(ty, args))),
            },
        );
    }
}
