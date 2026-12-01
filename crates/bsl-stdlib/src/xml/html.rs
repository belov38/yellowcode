use crate::bind::{arg_str, arg_value, is_given, type_mismatch};
use crate::collections::{ctor_not_implemented, method_name, not_implemented, property_name};
use crate::enums::{enum_value, type_by_id};
use bsl_lib::html::{self, DOCUMENT, Doc, HtmlError, Kind};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    TypeIdx, TypeImpl, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const ID_MEMBER: MemberId = MemberId(10_001);
const BASE: u32 = 20_000;

fn element_member(name: &str) -> Option<MemberId> {
    let info = catalog().types().get(usize::from(types().element.0))?;
    let n = name.to_lowercase();
    let same = |ru: &str, en: &str| ru.to_lowercase() == n || en.to_lowercase() == n;
    if let Some(i) = info
        .properties
        .iter()
        .position(|p| same(&p.name_ru, &p.name_en))
    {
        return u32::try_from(i).ok().map(|i| MemberId(BASE + i));
    }
    let j = info
        .methods
        .iter()
        .position(|m| same(&m.name_ru, &m.name_en))?;
    u32::try_from(info.properties.len() + j)
        .ok()
        .map(|k| MemberId(BASE + k))
}

fn has_member(t: TypeIdx, name: &str) -> bool {
    let Some(info) = catalog().types().get(usize::from(t.0)) else {
        return false;
    };
    let n = name.to_lowercase();
    let same = |ru: &str, en: &str| ru.to_lowercase() == n || en.to_lowercase() == n;
    info.properties.iter().any(|p| same(&p.name_ru, &p.name_en))
        || info.methods.iter().any(|m| same(&m.name_ru, &m.name_en))
}

struct Types {
    reader: TypeIdx,
    writer: TypeIdx,
    dom_writer: TypeIdx,
    document: TypeIdx,
    element: TypeIdx,
    text: TypeIdx,
    comment: TypeIdx,
    doctype: TypeIdx,
    node_list: TypeIdx,
    element_list: TypeIdx,
    node_type: TypeIdx,
    walker: TypeIdx,
    by_tag: Vec<(&'static str, TypeIdx)>,
}

#[allow(
    clippy::panic,
    reason = "the embedded catalog has every type listed here"
)]
fn types() -> &'static Types {
    static T: OnceLock<Types> = OnceLock::new();
    T.get_or_init(|| {
        let t = |id: &str| type_by_id(id).unwrap_or_else(|| panic!("catalog type {id}"));
        let by_tag = [
            ("a", "HTMLAnchorElement"),
            ("body", "HTMLBodyElement"),
            ("div", "HTMLDivElement"),
            ("head", "HTMLHeadElement"),
            ("hr", "HTMLHRElement"),
            ("html", "HTMLHtmlElement"),
            ("img", "HTMLImageElement"),
            ("input", "HTMLInputElement"),
            ("link", "HTMLLinkElement"),
            ("meta", "HTMLMetaElement"),
            ("pre", "HTMLPreElement"),
            ("script", "HTMLScriptElement"),
            ("table", "HTMLTableElement"),
            ("td", "HTMLTableCellElement"),
            ("th", "HTMLTableCellElement"),
            ("tr", "HTMLTableRowElement"),
        ]
        .into_iter()
        .map(|(tag, id)| (tag, t(id)))
        .collect();
        Types {
            reader: t("HTMLReader"),
            writer: t("HTMLWriter"),
            dom_writer: t("DOMWriter"),
            document: t("HTMLDocument"),
            element: t("HTMLElement"),
            text: t("DOMText"),
            comment: t("DOMComment"),
            doctype: t("DOMDocumentType"),
            node_list: t("DOMNodeList"),
            element_list: t("DOMElementList"),
            node_type: t("DOMNodeType"),
            walker: t("DOMTreeWalker"),
            by_tag,
        }
    })
}

fn refused(what: &'static str) -> HostError {
    HostError::not_implemented("ДокументHTML", what)
}

fn html_error(e: HtmlError) -> bsl_vm::CallError {
    match e {
        HtmlError::Unobserved(what) => refused(what).into(),
    }
}

struct Reader {
    text: RefCell<Option<String>>,
    read: RefCell<bool>,
}

impl HostObject for Reader {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().reader)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(types().reader, m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(types().reader, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().reader;
        match method_name(t, m) {
            Some("SetString") if args.len() == 1 => {
                let Value::String(s) = arg_value(ex, args.first())? else {
                    return Err(not_implemented(t, m).into());
                };
                *self.text.borrow_mut() = Some(s.to_string_lossy());
                *self.read.borrow_mut() = false;
                Ok(Value::Undefined)
            }
            Some("Close") if args.is_empty() => {
                *self.text.borrow_mut() = None;
                Ok(Value::Undefined)
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }
}

pub(super) fn read_html(ex: &mut Execution, v: &Value) -> Option<CallResult<Value>> {
    let r = v.as_object()?.as_any().downcast_ref::<Reader>()?;
    Some((|| {
        let Some(text) = r.text.borrow().clone() else {
            return Err(HostError::not_implemented(
                "ПостроительDOM",
                "чтение ЧтениеHTML без строки",
            )
            .into());
        };
        let doc = if *r.read.borrow() {
            html::exhausted()
        } else {
            ex.reserve((text.len() as u64).saturating_mul(64).saturating_add(4096))?;
            html::parse(&text).map_err(html_error)?
        };
        *r.read.borrow_mut() = true;
        Ok(node_value(&Rc::new(RefCell::new(doc)), DOCUMENT))
    })())
}

struct Writer {
    out: RefCell<Option<String>>,
}

impl HostObject for Writer {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().writer)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(types().writer, m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(types().writer, m).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().writer;
        match method_name(t, m) {
            Some("SetString") if args.is_empty() => {
                *self.out.borrow_mut() = Some(String::new());
                Ok(Value::Undefined)
            }
            Some("Close") if args.is_empty() => Ok(self
                .out
                .borrow_mut()
                .take()
                .map_or(Value::Undefined, |s| Value::from(s.as_str()))),
            _ => Err(not_implemented(t, m).into()),
        }
    }
}

struct DomWriter;

impl HostObject for DomWriter {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().dom_writer)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(types().dom_writer, m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(types().dom_writer, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().dom_writer;
        if method_name(t, m) != Some("Write") || args.len() != 2 {
            return Err(not_implemented(t, m).into());
        }
        let node = arg_value(ex, args.first())?;
        let target = arg_value(ex, args.get(1))?;
        let (Some(n), Some(w)) = (
            as_node(&node),
            target
                .as_object()
                .and_then(|o| o.as_any().downcast_ref::<Writer>()),
        ) else {
            return Err(not_implemented(t, m).into());
        };
        let text = n.doc.borrow().write(n.idx);
        ex.reserve((text.len() as u64).saturating_mul(2))?;
        if let Some(out) = w.out.borrow_mut().as_mut() {
            out.push_str(&text);
        }
        Ok(Value::Undefined)
    }
}

type DocRef = Rc<RefCell<Doc>>;

struct NodeObj {
    doc: DocRef,
    idx: usize,
}

fn node_value(doc: &DocRef, idx: usize) -> Value {
    Value::Object(Rc::new(NodeObj {
        doc: doc.clone(),
        idx,
    }))
}

fn opt_node(doc: &DocRef, idx: Option<usize>) -> Value {
    idx.map_or(Value::Undefined, |i| node_value(doc, i))
}

fn as_node(v: &Value) -> Option<&NodeObj> {
    v.as_object()?.as_any().downcast_ref::<NodeObj>()
}

impl NodeObj {
    fn resolve(&self, m: MemberId) -> (TypeIdx, MemberId) {
        if m.0 >= BASE {
            (types().element, MemberId(m.0 - BASE))
        } else {
            (self.ty(), m)
        }
    }

    fn ty(&self) -> TypeIdx {
        let t = types();
        let d = self.doc.borrow();
        match &d.nodes[self.idx].kind {
            Kind::Document => t.document,
            Kind::Doctype { .. } => t.doctype,
            Kind::Element { name, .. } => t
                .by_tag
                .iter()
                .find(|(tag, _)| tag == name)
                .map_or(t.element, |(_, ty)| *ty),
            Kind::Text(_) | Kind::CData(_) => t.text,
            Kind::Comment(_) => t.comment,
        }
    }

    fn is_element(&self) -> bool {
        matches!(self.doc.borrow().nodes[self.idx].kind, Kind::Element { .. })
    }

    fn arg_node<'v>(&self, v: &'v Value, param: usize) -> CallResult<&'v NodeObj> {
        match as_node(v) {
            Some(n) if Rc::ptr_eq(&n.doc, &self.doc) => Ok(n),
            Some(_) => Err(refused("узел другого документа").into()),
            None => Err(type_mismatch(param).into()),
        }
    }

    fn node_type(&self) -> CallResult<Value> {
        let name = match self.doc.borrow().nodes[self.idx].kind {
            Kind::Document => "Document",
            Kind::Doctype { .. } => "DocumentType",
            Kind::Element { .. } => "Element",
            Kind::Text(_) | Kind::CData(_) => "Text",
            Kind::Comment(_) => "Comment",
        };
        enum_value(types().node_type, name).ok_or_else(|| refused("значение ТипУзлаDOM").into())
    }

    fn attribute_prop(&self, name: &str, element: &str) -> CallResult<Value> {
        let d = self.doc.borrow();
        if d.element_name(self.idx) != Some(element) && element != "*" {
            return Err(refused("свойство элемента другого вида").into());
        }
        match d.attribute(self.idx, name) {
            Some(v) => Ok(Value::from(v)),
            None => Err(refused("свойство отсутствующего атрибута").into()),
        }
    }

    fn set_attribute_prop(&self, ex: &mut Execution, name: &str, v: &Value) -> CallResult<()> {
        let Value::String(s) = v else {
            return Err(refused("значение атрибута не строкой").into());
        };
        let _ = ex;
        self.doc
            .borrow_mut()
            .set_attribute(self.idx, name, &s.to_string_lossy())
            .map_err(html_error)
    }
}

impl HostObject for NodeObj {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(self.idx as i32)
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<NodeObj>()?;
        Some(Rc::ptr_eq(&o.doc, &self.doc) && o.idx == self.idx)
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if !self.is_element() {
            return None;
        }
        let n = name.to_lowercase();
        if n == "идентификатор" || n == "id" {
            return Some(ID_MEMBER);
        }
        let ty = self.ty();
        if ty == types().element || has_member(ty, name) {
            return None;
        }
        element_member(name)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == ID_MEMBER {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        if m.0 < BASE {
            return None;
        }
        let (t, m) = self.resolve(m);
        if property_name(t, m).is_some() {
            Some(MemberKind::Property {
                readable: true,
                writable: true,
            })
        } else {
            Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: None,
            })
        }
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m == ID_MEMBER {
            return self.attribute_prop("id", "*");
        }
        let (ty, m) = self.resolve(m);
        let doc = &self.doc;
        let d = doc.borrow();
        let node = &d.nodes[self.idx];
        match property_name(ty, m) {
            Some("NodeName") => Ok(Value::from(d.name(self.idx).as_str())),
            Some("NodeType") => {
                drop(d);
                self.node_type()
            }
            Some("TextContent") => Ok(Value::from(
                d.text_content(self.idx).map_err(html_error)?.as_str(),
            )),
            Some("ChildNodes") => Ok(Value::Object(Rc::new(NodeList {
                doc: doc.clone(),
                items: Items::Children(self.idx),
            }))),
            Some("FirstChild") => Ok(opt_node(doc, node.children.first().copied())),
            Some("LastChild") => Ok(opt_node(doc, node.children.last().copied())),
            Some("ParentNode") => Ok(opt_node(doc, node.parent)),
            Some("NextSibling") => Ok(opt_node(doc, d.sibling(self.idx, true))),
            Some("PreviousSibling") => Ok(opt_node(doc, d.sibling(self.idx, false))),
            Some("DocumentElement") if self.idx == DOCUMENT => {
                Ok(opt_node(doc, d.document_element()))
            }
            Some("Body") if self.idx == DOCUMENT => match d.body() {
                Some(b) => Ok(node_value(doc, b)),
                None => Err(refused("Тело документа без body").into()),
            },
            Some("Src") => {
                drop(d);
                self.attribute_prop("src", "img")
            }
            Some("Href") => {
                drop(d);
                self.attribute_prop("href", "a")
            }
            _ => Err(not_implemented(ty, m).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if m == ID_MEMBER {
            return self.set_attribute_prop(ex, "id", &v);
        }
        let (ty, m) = self.resolve(m);
        let el = self.doc.borrow().element_name(self.idx).map(str::to_string);
        match (property_name(ty, m), el.as_deref()) {
            (Some("TextContent"), _) => {
                let Value::String(s) = &v else {
                    return Err(refused("текстовое содержимое не строкой").into());
                };
                self.doc
                    .borrow_mut()
                    .set_text_content(self.idx, &s.to_string_lossy())
                    .map_err(html_error)
            }
            (Some("Src"), Some("img")) => self.set_attribute_prop(ex, "src", &v),
            (Some("Href"), Some("a")) => self.set_attribute_prop(ex, "href", &v),
            _ => Err(not_implemented(ty, m).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let (ty, m) = self.resolve(m);
        let doc = &self.doc;
        let is_doc = self.idx == DOCUMENT;
        let name = method_name(ty, m);
        match (name, args.len()) {
            (Some("CreateElement"), 1) if is_doc => {
                let tag = arg_str(ex, args.first())?.to_string_lossy();
                let e = doc.borrow_mut().create_element(&tag).map_err(html_error)?;
                Ok(node_value(doc, e))
            }
            (Some("CreateTextNode"), 1) if is_doc => {
                let text = arg_str(ex, args.first())?.to_string_lossy();
                ex.reserve((text.len() as u64).saturating_mul(2))?;
                let t = doc.borrow_mut().create_text(&text);
                Ok(node_value(doc, t))
            }
            (Some("GetElementById"), 1) if is_doc => {
                let id = arg_str(ex, args.first())?.to_string_lossy();
                match doc.borrow().element_by_id(&id) {
                    Some(e) => Ok(node_value(doc, e)),
                    None => Err(refused("элемент с идентификатором, которого нет").into()),
                }
            }
            (Some("GetElementByTagName"), 1) if is_doc || self.is_element() => {
                let tag = arg_str(ex, args.first())?.to_string_lossy();
                let items = doc.borrow().elements_by_name(self.idx, &tag);
                Ok(Value::Object(Rc::new(NodeList {
                    doc: doc.clone(),
                    items: Items::Fixed(items),
                })))
            }
            (Some("SetAttribute"), 2) if self.is_element() => {
                let k = arg_str(ex, args.first())?.to_string_lossy();
                let v = arg_str(ex, args.get(1))?.to_string_lossy();
                doc.borrow_mut()
                    .set_attribute(self.idx, &k, &v)
                    .map_err(html_error)?;
                Ok(Value::Undefined)
            }
            (Some("GetAttribute"), 1) if self.is_element() => {
                let k = arg_str(ex, args.first())?.to_string_lossy();
                Ok(doc
                    .borrow()
                    .attribute(self.idx, &k)
                    .map_or(Value::Undefined, Value::from))
            }
            (Some("HasAttribute"), 1) if self.is_element() => {
                let k = arg_str(ex, args.first())?.to_string_lossy();
                Ok(Value::Bool(doc.borrow().attribute(self.idx, &k).is_some()))
            }
            (Some("AppendChild"), 1) => {
                let v = arg_value(ex, args.first())?;
                let c = self.arg_node(&v, 1)?;
                doc.borrow_mut()
                    .append_child(self.idx, c.idx)
                    .map_err(html_error)?;
                Ok(v.clone())
            }
            (Some("InsertBefore"), 2) => {
                let v = arg_value(ex, args.first())?;
                let c = self.arg_node(&v, 1)?;
                let before = arg_value(ex, args.get(1))?;
                let b = self.arg_node(&before, 2)?;
                doc.borrow_mut()
                    .insert_before(self.idx, c.idx, b.idx)
                    .map_err(html_error)?;
                Ok(v.clone())
            }
            (Some("RemoveChild"), 1) => {
                let v = arg_value(ex, args.first())?;
                let c = self.arg_node(&v, 1)?;
                doc.borrow_mut()
                    .remove_child(self.idx, c.idx)
                    .map_err(html_error)?;
                Ok(v.clone())
            }
            _ => Err(not_implemented(ty, m).into()),
        }
    }
}

enum Items {
    Children(usize),
    Fixed(Vec<usize>),
}

struct NodeList {
    doc: DocRef,
    items: Items,
}

impl NodeList {
    fn ty(&self) -> TypeIdx {
        match self.items {
            Items::Children(_) => types().node_list,
            Items::Fixed(_) => types().element_list,
        }
    }

    fn items(&self) -> Vec<usize> {
        match &self.items {
            Items::Children(p) => self.doc.borrow().nodes[*p].children.clone(),
            Items::Fixed(v) => v.clone(),
        }
    }
}

impl HostObject for NodeList {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(self.ty(), m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(self.ty(), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = self.ty();
        match (method_name(t, m), args.len()) {
            (Some("Count"), 0) => Ok(Value::from(self.items().len() as i64)),
            (Some("Item"), 1) => {
                let i = crate::bind::arg_i64(ex, args.first(), 1)?;
                match usize::try_from(i)
                    .ok()
                    .and_then(|i| self.items().get(i).copied())
                {
                    Some(n) => Ok(node_value(&self.doc, n)),
                    None => Err(refused("элемент списка вне его границ").into()),
                }
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.items().len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        match self.items().get(i) {
            Some(&n) => Ok(node_value(&self.doc, n)),
            None => Err(refused("элемент списка вне его границ").into()),
        }
    }
}

struct Walker {
    doc: DocRef,
    cur: RefCell<usize>,
}

impl Walker {
    fn next(&self) -> Option<usize> {
        let d = self.doc.borrow();
        let cur = *self.cur.borrow();
        if let Some(&c) = d.nodes[cur].children.first() {
            return Some(c);
        }
        let mut n = cur;
        while n != DOCUMENT {
            if let Some(s) = d.sibling(n, true) {
                return Some(s);
            }
            n = d.nodes[n].parent?;
        }
        None
    }
}

impl HostObject for Walker {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().walker)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().walker;
        match property_name(t, m) {
            Some("CurrentNode") => Ok(node_value(&self.doc, *self.cur.borrow())),
            _ => Err(not_implemented(t, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(types().walker, m).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().walker;
        match (method_name(t, m), args.len()) {
            (Some("NextNode"), 0) => match self.next() {
                Some(n) => {
                    *self.cur.borrow_mut() = n;
                    Ok(node_value(&self.doc, n))
                }
                None => Ok(Value::Undefined),
            },
            _ => Err(not_implemented(t, m).into()),
        }
    }
}

fn no_args(ty: TypeIdx, args: &[Arg]) -> CallResult<()> {
    if args.iter().any(|a| is_given(Some(a))) {
        return Err(ctor_not_implemented(ty).into());
    }
    Ok(())
}

pub(super) fn register(reg: &mut Registry) {
    let t = types();
    reg.type_impl(
        t.reader,
        TypeImpl {
            ctor: Some(Arc::new(|_, args| {
                no_args(types().reader, args)?;
                Ok(Value::Object(Rc::new(Reader {
                    text: RefCell::new(None),
                    read: RefCell::new(false),
                })))
            })),
        },
    );
    reg.type_impl(
        t.writer,
        TypeImpl {
            ctor: Some(Arc::new(|_, args| {
                no_args(types().writer, args)?;
                Ok(Value::Object(Rc::new(Writer {
                    out: RefCell::new(None),
                })))
            })),
        },
    );
    reg.type_impl(
        t.walker,
        TypeImpl {
            ctor: Some(Arc::new(|ex, args| {
                let walker = types().walker;
                if args.len() != 1 {
                    return Err(ctor_not_implemented(walker).into());
                }
                let v = arg_value(ex, args.first())?;
                match as_node(&v) {
                    Some(n) if n.idx == DOCUMENT => Ok(Value::Object(Rc::new(Walker {
                        doc: n.doc.clone(),
                        cur: RefCell::new(DOCUMENT),
                    }))),
                    _ => Err(ctor_not_implemented(walker).into()),
                }
            })),
        },
    );
    reg.type_impl(
        t.dom_writer,
        TypeImpl {
            ctor: Some(Arc::new(|_, args| {
                no_args(types().dom_writer, args)?;
                Ok(Value::Object(Rc::new(DomWriter)))
            })),
        },
    );
}
