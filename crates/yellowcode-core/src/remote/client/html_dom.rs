use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_lib::html::{self, DOCUMENT, Doc, Kind};
use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};

use super::stop;

#[derive(Clone)]
pub(crate) struct FieldDom {
    text: String,
    url: Option<String>,
    doc: Rc<RefCell<Doc>>,
    styles: Rc<RefCell<Vec<(usize, String, String)>>>,
}

pub(crate) type FieldDoms = Vec<((String, i64), FieldDom)>;

impl FieldDom {
    pub(crate) fn parse(text: &str) -> Result<FieldDom, String> {
        let doc = html::parse(text).map_err(|e| format!("{e:?}"))?;
        Ok(FieldDom {
            text: text.to_string(),
            url: None,
            doc: Rc::new(RefCell::new(doc)),
            styles: Rc::default(),
        })
    }

    pub(crate) fn parse_with_url(html_body: &str, url: String) -> Result<FieldDom, String> {
        let doc = html::parse(html_body).map_err(|e| format!("{e:?}"))?;
        Ok(FieldDom {
            text: url.clone(),
            url: Some(url),
            doc: Rc::new(RefCell::new(doc)),
            styles: Rc::default(),
        })
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn document(&self, ty: TypeId) -> VmValue {
        self.node(ty, DOCUMENT)
    }

    fn node(&self, ty: TypeId, idx: usize) -> VmValue {
        VmValue::Object(Rc::new(DomNode {
            dom: self.clone(),
            ty,
            idx,
            style: false,
        }))
    }

    pub(crate) fn links(&self) -> Vec<(usize, String)> {
        let d = self.doc.borrow();
        let mut out = Vec::new();
        let mut stack = vec![DOCUMENT];
        while let Some(n) = stack.pop() {
            let Some(node) = d.nodes.get(n) else {
                continue;
            };
            if let Kind::Element { name, attrs } = &node.kind
                && name.eq_ignore_ascii_case("a")
                && attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("href"))
            {
                out.push((n, d.text_content(n).unwrap_or_default()));
            }
            stack.extend(node.children.iter().rev().copied());
        }
        out
    }

    pub(crate) fn anchor(&self, ty: TypeId, n: usize) -> VmValue {
        self.node(ty, n)
    }

    fn base(&self) -> Option<String> {
        let d = self.doc.borrow();
        (0..d.nodes.len())
            .find(|&n| {
                d.element_name(n)
                    .is_some_and(|e| e.eq_ignore_ascii_case("base"))
            })
            .and_then(|n| d.attribute(n, "href").map(str::to_string))
    }

    pub(crate) fn href(&self, n: usize) -> Result<String, String> {
        let raw = self
            .doc
            .borrow()
            .attribute(n, "href")
            .unwrap_or_default()
            .to_string();
        if is_absolute(&raw) {
            return Ok(raw);
        }
        match (raw.starts_with('#'), self.base()) {
            (true, Some(base)) => Ok(format!("{}{raw}", base.split('#').next().unwrap_or(""))),
            _ => Err(format!(
                "href {raw}: a link not resolved against the address of the document (not implemented)"
            )),
        }
    }

    fn protocol(&self, n: usize) -> Result<String, String> {
        let raw = self
            .doc
            .borrow()
            .attribute(n, "href")
            .unwrap_or_default()
            .to_string();
        if is_absolute(&raw) {
            return Ok(protocol(&raw));
        }
        self.href(n).map(|h| protocol(&h))
    }
}

fn is_absolute(href: &str) -> bool {
    href.split_once(':').is_some_and(|(s, _)| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

fn protocol(href: &str) -> String {
    href.split_once(':')
        .map(|(s, _)| format!("{s}:"))
        .unwrap_or_default()
}

fn hash(href: &str) -> String {
    href.find('#')
        .map(|i| href[i..].to_string())
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Member {
    GetElementById,
    GetElementsByTagName,
    QuerySelector,
    QueryCommandSupported,
    GetAttribute,
    InnerHtml,
    InnerText,
    Id,
    Href,
    Hash,
    Protocol,
    ParentElement,
    ParentNode,
    Style,
    Body,
    Url,
    Title,
}

const MEMBERS: &[(&str, Member)] = &[
    ("getelementbyid", Member::GetElementById),
    ("getelementsbytagname", Member::GetElementsByTagName),
    ("queryselector", Member::QuerySelector),
    ("querycommandsupported", Member::QueryCommandSupported),
    ("getattribute", Member::GetAttribute),
    ("innerhtml", Member::InnerHtml),
    ("innertext", Member::InnerText),
    ("id", Member::Id),
    ("href", Member::Href),
    ("hash", Member::Hash),
    ("protocol", Member::Protocol),
    ("parentelement", Member::ParentElement),
    ("parentnode", Member::ParentNode),
    ("style", Member::Style),
    ("body", Member::Body),
    ("url", Member::Url),
    ("title", Member::Title),
];

const STYLE_BASE: u32 = 10_000;

struct DomNode {
    dom: FieldDom,
    ty: TypeId,
    idx: usize,
    style: bool,
}

thread_local! {
    static STYLE_NAMES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn style_id(name: &str) -> MemberId {
    let folded = fold_name(name).to_string();
    STYLE_NAMES.with(|n| {
        let mut n = n.borrow_mut();
        let i = n.iter().position(|x| *x == folded).unwrap_or_else(|| {
            n.push(folded);
            n.len() - 1
        });
        MemberId(STYLE_BASE + u32::try_from(i).unwrap_or(0))
    })
}

fn style_name(m: MemberId) -> Option<String> {
    let i = usize::try_from(m.0.checked_sub(STYLE_BASE)?).ok()?;
    STYLE_NAMES.with(|n| n.borrow().get(i).cloned())
}

fn refuse(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(stop(
        ex,
        &format!(
            "{what}: this member of the document of an HTML document field is not supported on this client (not implemented)"
        ),
        false,
    ))
}

fn text_arg(ex: &mut Execution, v: &VmValue, what: &str) -> CallResult<String> {
    match v {
        VmValue::String(s) => Ok(s.to_string_lossy()),
        _ => Err(refuse(ex, what)),
    }
}

impl DomNode {
    fn member(m: MemberId) -> Option<Member> {
        MEMBERS.get(usize::try_from(m.0).ok()?).map(|(_, x)| *x)
    }

    fn is_element(&self) -> bool {
        matches!(
            self.dom.doc.borrow().nodes.get(self.idx).map(|n| &n.kind),
            Some(Kind::Element { .. })
        )
    }

    fn value(&self, idx: Option<usize>) -> VmValue {
        idx.map_or(VmValue::Undefined, |i| self.dom.node(self.ty, i))
    }

    fn attribute(&self, name: &str) -> Option<String> {
        self.dom
            .doc
            .borrow()
            .attribute(self.idx, name)
            .map(str::to_string)
    }

    fn set_inner_html(&self, ex: &mut Execution, text: &str) -> CallResult<()> {
        let part = html::parse(text).map_err(|e| refuse(ex, &format!("innerHTML: {e:?}")))?;
        let children: Vec<usize> = part
            .body()
            .and_then(|b| part.nodes.get(b))
            .map(|b| b.children.clone())
            .unwrap_or_default();
        let mut d = self.dom.doc.borrow_mut();
        let old = d
            .nodes
            .get_mut(self.idx)
            .map(|n| std::mem::take(&mut n.children))
            .unwrap_or_default();
        for c in old {
            if let Some(n) = d.nodes.get_mut(c) {
                n.parent = None;
            }
        }
        for c in children {
            copy_into(&part, c, &mut d, self.idx);
        }
        Ok(())
    }
}

fn copy_into(from: &Doc, n: usize, to: &mut Doc, parent: usize) {
    let mut work = vec![(n, parent)];
    while let Some((src, dst_parent)) = work.pop() {
        let Some(node) = from.nodes.get(src) else {
            continue;
        };
        to.nodes.push(html::Node {
            kind: node.kind.clone(),
            parent: Some(dst_parent),
            children: Vec::new(),
        });
        let at = to.nodes.len() - 1;
        if let Some(p) = to.nodes.get_mut(dst_parent) {
            p.children.push(at);
        }
        work.extend(node.children.iter().rev().map(|&c| (c, at)));
    }
}

impl HostObject for DomNode {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        if self.style {
            return Ok(Some(style_id(name)));
        }
        let folded = name.to_lowercase();
        match MEMBERS.iter().position(|(n, _)| *n == folded) {
            Some(i) => Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!(
                    "{name}: this member of the document of an HTML document field is not supported on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if self.style {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        Some(match Self::member(m)? {
            Member::GetElementById
            | Member::GetElementsByTagName
            | Member::QuerySelector
            | Member::QueryCommandSupported
            | Member::GetAttribute => MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            },
            _ => MemberKind::Property {
                readable: true,
                writable: true,
            },
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        if self.style {
            let name = style_name(m).unwrap_or_default();
            let v = self
                .dom
                .styles
                .borrow()
                .iter()
                .find(|(n, k, _)| *n == self.idx && *k == name)
                .map(|(_, _, v)| v.clone());
            return match v {
                Some(v) => Ok(VmValue::String(Str::from(v.as_str()))),
                None => Err(refuse(ex, &format!("style.{name} not set by the code"))),
            };
        }
        let Some(x) = Self::member(m) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        if x == Member::Body {
            let body = (self.idx == DOCUMENT)
                .then(|| self.dom.doc.borrow().body())
                .flatten();
            return match body {
                Some(b) => Ok(self.dom.node(self.ty, b)),
                None if self.idx == DOCUMENT => Err(refuse(ex, "body of a document without it")),
                None => Err(refuse(ex, "body of an element")),
            };
        }
        if x == Member::Url && self.idx == DOCUMENT {
            let u = self.dom.url.as_deref().unwrap_or("");
            return Ok(VmValue::String(Str::from(u)));
        }
        if x == Member::Title && self.idx == DOCUMENT {
            let d = self.dom.doc.borrow();
            let title = d
                .elements_by_name(DOCUMENT, "title")
                .into_iter()
                .next()
                .and_then(|n| d.text_content(n).ok())
                .unwrap_or_default();
            return Ok(VmValue::String(Str::from(title.as_str())));
        }
        if !self.is_element()
            && !matches!(
                x,
                Member::GetElementById | Member::GetElementsByTagName | Member::QuerySelector
            )
        {
            return Err(refuse(ex, &format!("{x:?} of the document")));
        }
        let href = || self.attribute("href").unwrap_or_default();
        match x {
            Member::Id => Ok(VmValue::String(Str::from(
                self.attribute("id").unwrap_or_default().as_str(),
            ))),
            Member::Hash => Ok(VmValue::String(Str::from(hash(&href()).as_str()))),
            Member::Protocol => match self.dom.protocol(self.idx) {
                Ok(p) => Ok(VmValue::String(Str::from(p.as_str()))),
                Err(t) => Err(CallError::Exc(stop(ex, &t, false))),
            },
            Member::Href => match self.dom.href(self.idx) {
                Ok(h) => Ok(VmValue::String(Str::from(h.as_str()))),
                Err(t) => Err(CallError::Exc(stop(ex, &t, false))),
            },
            Member::ParentNode => {
                let p = self
                    .dom
                    .doc
                    .borrow()
                    .nodes
                    .get(self.idx)
                    .and_then(|n| n.parent);
                Ok(self.value(p))
            }
            Member::ParentElement => {
                let d = self.dom.doc.borrow();
                let p = d.nodes.get(self.idx).and_then(|n| n.parent).filter(|&p| {
                    matches!(d.nodes.get(p).map(|n| &n.kind), Some(Kind::Element { .. }))
                });
                drop(d);
                Ok(self.value(p))
            }
            Member::Style => Ok(VmValue::Object(Rc::new(DomNode {
                dom: self.dom.clone(),
                ty: self.ty,
                idx: self.idx,
                style: true,
            }))),
            Member::InnerHtml => {
                let d = self.dom.doc.borrow();
                let mut out = String::new();
                if let Some(node) = d.nodes.get(self.idx) {
                    for &c in &node.children {
                        out.push_str(&d.write(c));
                    }
                }
                Ok(VmValue::String(Str::from(out.as_str())))
            }
            Member::InnerText => Err(refuse(ex, &format!("reading {x:?}"))),
            Member::GetElementById
            | Member::GetElementsByTagName
            | Member::QuerySelector
            | Member::QueryCommandSupported
            | Member::GetAttribute
            | Member::Body
            | Member::Url
            | Member::Title => Err(HostError::text("Нет свойства", "No property").into()),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        if self.style {
            let name = style_name(m).unwrap_or_default();
            let v = text_arg(ex, &v, &format!("style.{name} not a string"))?;
            let mut s = self.dom.styles.borrow_mut();
            match s.iter_mut().find(|(n, k, _)| *n == self.idx && *k == name) {
                Some(e) => e.2 = v,
                None => s.push((self.idx, name, v)),
            }
            return Ok(());
        }
        let Some(x) = Self::member(m) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        if !self.is_element() {
            return Err(refuse(ex, &format!("{x:?} of the document")));
        }
        match x {
            Member::InnerHtml => {
                let t = text_arg(ex, &v, "innerHTML not a string")?;
                self.set_inner_html(ex, &t)
            }
            Member::InnerText => {
                let t = text_arg(ex, &v, "innerText not a string")?;
                self.dom
                    .doc
                    .borrow_mut()
                    .set_text_content(self.idx, &t)
                    .map_err(|e| refuse(ex, &format!("innerText: {e:?}")))
            }
            Member::Href | Member::Id => {
                let t = text_arg(ex, &v, &format!("{x:?} not a string"))?;
                let name = if x == Member::Href { "href" } else { "id" };
                self.dom
                    .doc
                    .borrow_mut()
                    .set_attribute(self.idx, name, &t)
                    .map_err(|e| refuse(ex, &format!("{name}: {e:?}")))
            }
            _ => Err(refuse(ex, &format!("writing {x:?}"))),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some(x) = Self::member(m).filter(|_| !self.style) else {
            return Err(refuse(ex, "a method of style"));
        };
        let a = match args.first() {
            Some(Arg::Val(v)) => v.clone(),
            Some(Arg::Place(p)) => p.get(ex)?,
            _ => VmValue::Undefined,
        };
        let t = text_arg(ex, &a, &format!("{x:?} without a string"))?;
        match x {
            Member::GetElementById if self.idx == DOCUMENT => {
                let found = self.dom.doc.borrow().element_by_id(&t);
                Ok(self.value(found))
            }
            Member::GetElementsByTagName if self.idx == DOCUMENT || self.is_element() => {
                let found: Vec<VmValue> = self
                    .dom
                    .doc
                    .borrow()
                    .elements_by_name(self.idx, &t)
                    .into_iter()
                    .map(|i| self.dom.node(self.ty, i))
                    .collect();
                Ok(bsl_stdlib::new_array(found))
            }
            Member::QuerySelector if self.idx == DOCUMENT || self.is_element() => {
                Ok(VmValue::Undefined)
            }
            Member::QueryCommandSupported if self.idx == DOCUMENT => {
                if t.eq_ignore_ascii_case("print") {
                    Ok(VmValue::Bool(true))
                } else {
                    Err(refuse(ex, &format!("queryCommandSupported({t})")))
                }
            }
            Member::GetAttribute if self.is_element() => Ok(match self.attribute(&t) {
                Some(v) => VmValue::String(Str::from(v.as_str())),
                None => VmValue::Null,
            }),
            _ => Err(refuse(ex, &format!("{x:?}"))),
        }
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<DomNode>()?;
        Some(Rc::ptr_eq(&o.dom.doc, &self.dom.doc) && o.idx == self.idx && o.style == self.style)
    }
}

pub(crate) struct ClickData {
    pub(crate) dom: FieldDom,
    pub(crate) ty: TypeId,
    pub(crate) anchor: usize,
}

const CLICK_MEMBERS: &[&str] = &["document", "anchor", "href"];

impl HostObject for ClickData {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        let folded = name.to_lowercase();
        match CLICK_MEMBERS.iter().position(|n| *n == folded) {
            Some(i) => Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!("ДанныеСобытия.{name}: not supported on this client (not implemented)"),
                false,
            )),
        }
    }
    fn member_kind(&self, _: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        match m.0 {
            0 => Ok(self.dom.document(self.ty)),
            1 => Ok(self.dom.anchor(self.ty, self.anchor)),
            2 => match self.dom.href(self.anchor) {
                Ok(h) => Ok(VmValue::String(Str::from(h.as_str()))),
                Err(t) => Err(CallError::Exc(stop(
                    ex,
                    &format!("ДанныеСобытия.Href: {t}"),
                    false,
                ))),
            },
            _ => Err(HostError::text("Нет свойства", "No property").into()),
        }
    }
    fn set(&self, ex: &mut Execution, _: MemberId, _: VmValue) -> CallResult<()> {
        Err(refuse(ex, "ДанныеСобытия written"))
    }
    fn call(&self, ex: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<VmValue> {
        Err(refuse(ex, "a method of ДанныеСобытия"))
    }
}
