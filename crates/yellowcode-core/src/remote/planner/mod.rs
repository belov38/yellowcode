mod spec;
pub mod xml;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use bsl_prim::{BslDate, Number};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, TypeId, Value,
};
use platform_catalog::{TypeIdx, catalog};

pub use spec::Leaf;
use spec::{C, El, K, Lk, Prop};
pub use xml::{ANSWER_PREFIXES, Prefixes, REQUEST_PREFIXES, X, XText};
use xml::{NS_XSI, Writer, wrapped};

const NS_CORE: &str = "http://v8.1c.ru/8.1/data/core";
const NS_UI: &str = "http://v8.1c.ru/8.1/data/ui";

pub trait Leaves {
    fn read(&self, ex: &mut Execution, kind: Leaf, x: &X) -> Result<Value, Exception>;
    fn write(&self, ex: &mut Execution, kind: Leaf, v: &Value) -> Result<X, Exception>;
}

struct Shared {
    leaves: Rc<dyn Leaves>,
    changed: Cell<bool>,
    periods: RefCell<std::rc::Weak<Coll>>,
}

enum Slot {
    X(X),
    Vm(Value),
    Absent,
}

pub(crate) struct Node {
    k: K,
    sh: Rc<Shared>,
    slots: RefCell<Vec<Slot>>,
    colls: Vec<Rc<Coll>>,
    scale: Option<Rc<Node>>,
}

pub(crate) struct Coll {
    c: C,
    sh: Rc<Shared>,
    items: RefCell<Vec<Rc<Node>>>,
}

fn type_idx(name: &str) -> Option<TypeIdx> {
    catalog().find_type(name)
}

fn type_id(name: &str) -> TypeId {
    type_idx(name).map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn member(name: &str, m: MemberId) -> Option<(bool, &'static str)> {
    let info = catalog().types().get(usize::from(type_idx(name)?.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| (false, p.name_ru.as_str())),
        Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.as_str())),
    }
}

fn refuse(what: &str, m: &str) -> HostError {
    HostError::not_implemented(what, m)
}

fn offbound() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::INDEX_OFFBOUND).raw()
}

fn arg(ex: &mut Execution, args: &[Arg], i: usize) -> Result<Value, Exception> {
    match args.get(i) {
        Some(Arg::Val(v)) => Ok(v.clone()),
        Some(Arg::Place(p)) => p.clone().get(ex),
        Some(Arg::Omitted) | None => Ok(Value::Undefined),
    }
}

fn parse_default(def: &str, ns: &str, xml: &str) -> X {
    let src = wrapped(def, &[]);
    let parsed = onec_client::roxmltree::Document::parse(&src)
        .ok()
        .and_then(|d| {
            d.root_element()
                .first_element_child()
                .map(|n| X::from_node(n, false))
        });
    let mut x = parsed.unwrap_or_else(|| X::new("", "d")).renamed(ns, xml);
    x.inherit(ns);
    x
}

fn default_slot(k: K, p: &Prop) -> Slot {
    if p.optional {
        Slot::Absent
    } else {
        Slot::X(parse_default(p.def, k.ns(), p.xml))
    }
}

fn new_coll(c: C, sh: &Rc<Shared>, items: Vec<Rc<Node>>) -> Rc<Coll> {
    Rc::new(Coll {
        c,
        sh: sh.clone(),
        items: RefCell::new(items),
    })
}

impl Node {
    fn fresh(k: K, sh: &Rc<Shared>) -> Rc<Node> {
        Rc::new(Node {
            k,
            sh: sh.clone(),
            slots: RefCell::new(k.props().iter().map(|p| default_slot(k, p)).collect()),
            colls: k
                .colls()
                .iter()
                .map(|&c| {
                    let items = if c == C::Levels {
                        vec![Node::fresh(K::Level, sh)]
                    } else {
                        Vec::new()
                    };
                    new_coll(c, sh, items)
                })
                .collect(),
            scale: (k == K::Planner).then(|| Node::fresh(K::Scale, sh)),
        })
    }

    fn of_xml(k: K, x: &X, sh: &Rc<Shared>) -> Rc<Node> {
        let slots = k
            .props()
            .iter()
            .map(|p| {
                x.kids
                    .iter()
                    .find(|e| e.name == p.xml)
                    .map_or_else(|| default_slot(k, p), |e| Slot::X(e.clone()))
            })
            .collect();
        let colls = k
            .colls()
            .iter()
            .map(|&c| {
                let items = x
                    .kids
                    .iter()
                    .filter(|e| e.name == c.xml())
                    .map(|e| Node::of_xml(c.node(), e, sh))
                    .collect();
                new_coll(c, sh, items)
            })
            .collect();
        let scale = (k == K::Planner).then(|| match x.kid("timeScale") {
            Some(s) => Node::of_xml(K::Scale, s, sh),
            None => Node::fresh(K::Scale, sh),
        });
        Rc::new(Node {
            k,
            sh: sh.clone(),
            slots: RefCell::new(slots),
            colls,
            scale,
        })
    }

    fn coll(&self, c: C) -> Option<&Rc<Coll>> {
        self.colls.iter().find(|x| x.c == c)
    }

    fn put(&self, i: usize, slot: Slot) {
        if let Some(s) = self.slots.borrow_mut().get_mut(i) {
            *s = slot;
        }
    }

    fn slot_x(&self, xml: &str) -> Option<X> {
        let i = self.k.prop(xml)?;
        match self.slots.borrow().get(i) {
            Some(Slot::X(x)) => Some(x.clone()),
            _ => None,
        }
    }

    fn set_text(&self, xml: &str, text: &str) {
        if let Some(i) = self.k.prop(xml) {
            self.put(i, Slot::X(X::with_text(self.k.ns(), xml, text)));
        }
    }

    fn set_x(&self, xml: &str, x: X) {
        if let Some(i) = self.k.prop(xml) {
            self.put(i, Slot::X(x.renamed(self.k.ns(), xml)));
        }
    }

    fn date(&self, ex: &mut Execution, ru: &str) -> Result<BslDate, Exception> {
        let i = self.k.props().iter().position(|p| p.ru == ru);
        match i.map(|i| self.get_prop(ex, i)).transpose()? {
            Some(Value::Date(d)) => Ok(d),
            _ => Ok(BslDate::EMPTY),
        }
    }

    fn formatted(&self) -> bool {
        self.slot_x("textFormatted")
            .is_some_and(|x| x.text.plain() == "true")
    }

    fn get_prop(&self, ex: &mut Execution, i: usize) -> Result<Value, Exception> {
        let Some(p) = self.k.props().get(i) else {
            return Ok(Value::Undefined);
        };
        let slot = match self.slots.borrow().get(i) {
            Some(Slot::Vm(v)) => return Ok(v.clone()),
            Some(Slot::Absent) | None => None,
            Some(Slot::X(x)) => Some(x.clone()),
        };
        let Some(x) = slot else {
            return match p.lk {
                Lk::Ui(Leaf::Picture) => ex.construct_by_name("Картинка", &mut []),
                _ => Ok(Value::Undefined),
            };
        };
        let text = x.text.plain().to_string();
        Ok(match p.lk {
            Lk::Bool => Value::Bool(text == "true"),
            Lk::Num => Value::Number(Number::parse(&text).unwrap_or_else(|| Number::from_i64(0))),
            Lk::Date => Value::Date(parse_date(&text)),
            Lk::Str => Value::from(text.as_str()),
            Lk::Bwa => match text.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => Value::Undefined,
            },
            Lk::Enum(t) => type_idx(t)
                .and_then(|t| bsl_stdlib::enums::enum_value(t, &text))
                .unwrap_or(Value::Undefined),
            Lk::Fmt => Value::from(format_value(&x).as_str()),
            Lk::Text if self.formatted() => self.sh.leaves.read(ex, Leaf::Formatted, &x)?,
            Lk::Text => Value::from(text.as_str()),
            Lk::Ui(l) => self.sh.leaves.read(ex, l, &x)?,
            Lk::Id | Lk::Raw => {
                return Err(ex.error(refuse(self.k.type_ru(), p.xml)));
            }
        })
    }

    fn set_prop(&self, ex: &mut Execution, i: usize, v: Value) -> Result<(), Exception> {
        let Some(p) = self.k.props().get(i) else {
            return Ok(());
        };
        let ns = self.k.ns();
        let text = |t: &str| Slot::X(X::with_text(ns, p.xml, t));
        let slot = match (p.lk, &v) {
            (Lk::Bool, Value::Bool(b)) => text(&b.to_string()),
            (Lk::Num, Value::Number(n)) => text(&n.to_string()),
            (Lk::Date, Value::Date(d)) => text(&d.to_xml_string()),
            (Lk::Str, _) => text(&present(ex, &v)?),
            (Lk::Bwa, Value::Undefined) => text("auto"),
            (Lk::Bwa, Value::Bool(b)) => text(&b.to_string()),
            (Lk::Enum(t), _) => match enum_name(&v, t) {
                Some(n) => text(&n),
                None => return Err(mismatch(ex, p.ru)),
            },
            (Lk::Fmt, _) => {
                let s = present(ex, &v)?;
                let mut x = self.slot_x(p.xml).unwrap_or_else(|| X::new(ns, p.xml));
                set_format(&mut x, &s);
                Slot::X(x)
            }
            (Lk::Text, Value::String(_)) => {
                self.set_text("textFormatted", "false");
                Slot::Vm(v.clone())
            }
            (Lk::Text, Value::Object(_)) if v.type_id() == type_id("ФорматированнаяСтрока") =>
            {
                self.set_text("textFormatted", "true");
                Slot::Vm(v.clone())
            }
            (Lk::Ui(_), _) => Slot::Vm(v.clone()),
            _ => return Err(mismatch(ex, p.ru)),
        };
        self.put(i, slot);
        self.sh.changed.set(true);
        Ok(())
    }

    fn to_x(&self, ex: &mut Execution, ns: &str, name: &str) -> Result<X, Exception> {
        let mut out = X::new(ns, name);
        for el in self.k.layout() {
            match *el {
                El::Prop(xml) => {
                    let Some(i) = self.k.prop(xml) else { continue };
                    let Some(lk) = self.k.props().get(i).map(|p| p.lk) else {
                        continue;
                    };
                    let slot = match self.slots.borrow().get(i) {
                        Some(Slot::X(x)) => Some(Ok(x.clone())),
                        Some(Slot::Vm(v)) => Some(Err(v.clone())),
                        Some(Slot::Absent) | None => None,
                    };
                    let x = match slot {
                        None => continue,
                        Some(Ok(x)) => x,
                        Some(Err(v)) => match (lk, &v) {
                            (Lk::Text, Value::String(s)) => {
                                X::with_text("", "", &s.to_string_lossy())
                            }
                            (Lk::Text, _) => self.sh.leaves.write(ex, Leaf::Formatted, &v)?,
                            (Lk::Ui(l), _) => self.sh.leaves.write(ex, l, &v)?,
                            _ => X::with_text("", "", &present(ex, &v)?),
                        },
                    };
                    out.kids.push(x.renamed(self.k.ns(), xml));
                }
                El::Coll(c) => {
                    let items: Vec<Rc<Node>> = self
                        .coll(c)
                        .map(|c| c.items.borrow().clone())
                        .unwrap_or_default();
                    for n in items {
                        out.kids.push(n.to_x(ex, self.k.ns(), c.xml())?);
                    }
                }
                El::Scale => {
                    if let Some(s) = &self.scale {
                        out.kids.push(s.to_x(ex, self.k.ns(), "timeScale")?);
                    }
                }
            }
        }
        Ok(out)
    }
}

fn mismatch(ex: &mut Execution, name: &str) -> Exception {
    ex.error(
        HostError::key(bsl_stdlib::bind::msg::PROPERTY_TYPE_MISMATCH)
            .with_arg(name)
            .raw(),
    )
}

fn enum_name(v: &Value, t: &str) -> Option<String> {
    let e = bsl_stdlib::enums::as_enum_value(v)?;
    if Some(e.type_idx()) != type_idx(t) {
        return None;
    }
    let info = catalog().types().get(usize::from(e.type_idx().0))?;
    info.values.get(e.index()).map(|val| val.name_en.clone())
}

fn present(ex: &mut Execution, v: &Value) -> Result<String, Exception> {
    Ok(
        match ex.call_global("Строка", &mut [Arg::Val(v.clone())])? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        },
    )
}

fn parse_date(t: &str) -> BslDate {
    let num = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<u32>().ok());
    match (
        num(0, 4),
        num(5, 7),
        num(8, 10),
        num(11, 13),
        num(14, 16),
        num(17, 19),
    ) {
        (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) => {
            BslDate::from_parts(y, mo, d, h, mi, s).unwrap_or(BslDate::EMPTY)
        }
        _ => BslDate::EMPTY,
    }
}

fn format_value(x: &X) -> String {
    let content = |i: &X| i.kid("content").map(|c| c.text.plain().to_string());
    let lang = |i: &X| i.kid("lang").map(|c| c.text.plain().to_string());
    x.kids
        .iter()
        .find(|i| lang(i).as_deref() == Some("#"))
        .or_else(|| x.kids.first())
        .and_then(content)
        .unwrap_or_default()
}

fn set_format(x: &mut X, value: &str) {
    let is_hash = |i: &X| i.kid("lang").is_some_and(|l| l.text.plain() == "#");
    if let Some(i) = x.kids.iter_mut().find(|i| is_hash(i))
        && let Some(c) = i.kids.iter_mut().find(|c| c.name == "content")
    {
        c.text = XText::Plain(value.to_string());
        return;
    }
    let mut item = X::new(NS_CORE, "item");
    item.kids.push(X::with_text(NS_CORE, "lang", "#"));
    item.kids.push(X::with_text(NS_CORE, "content", value));
    x.kids.insert(0, item);
}

fn node_value(n: &Rc<Node>) -> Value {
    Value::Object(n.clone() as ObjRef)
}

fn coll_value(c: &Rc<Coll>) -> Value {
    Value::Object(c.clone() as ObjRef)
}

impl HostObject for Node {
    fn type_id(&self) -> TypeId {
        type_id(self.k.type_ru())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some((false, name)) = member(self.k.type_ru(), m) else {
            return Err(refuse(self.k.type_ru(), "?").into());
        };
        if let Some(c) = self.k.colls().iter().find(|c| c.prop_ru() == name)
            && let Some(c) = self.coll(*c)
        {
            return Ok(coll_value(c));
        }
        if name == "ШкалаВремени"
            && let Some(s) = &self.scale
        {
            return Ok(node_value(s));
        }
        match self.k.props().iter().position(|p| p.ru == name) {
            Some(i) => Ok(self.get_prop(ex, i)?),
            None => Err(refuse(self.k.type_ru(), name).into()),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, name)) = member(self.k.type_ru(), m) else {
            return Err(refuse(self.k.type_ru(), "?").into());
        };
        match self.k.props().iter().position(|p| p.ru == name) {
            Some(i) if self.k.props().get(i).is_some_and(|p| !p.ro) => Ok(self.set_prop(ex, i, v)?),
            Some(_) => Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
                .with_arg(name)
                .raw()
                .into()),
            None => Err(refuse(self.k.type_ru(), name).into()),
        }
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let name = member(self.k.type_ru(), m).map_or("?", |(_, n)| n);
        Err(refuse(self.k.type_ru(), name).into())
    }
}

impl Coll {
    fn len(&self) -> usize {
        self.items.borrow().len()
    }

    fn node(&self, i: usize) -> Result<Value, HostError> {
        self.items
            .borrow()
            .get(i)
            .map(node_value)
            .ok_or_else(offbound)
    }

    fn at(&self, v: &Value) -> Result<usize, HostError> {
        let n = match v {
            Value::Number(n) => n.to_i64(),
            _ => None,
        };
        match n.and_then(|n| usize::try_from(n).ok()) {
            Some(i) if i < self.len() => Ok(i),
            _ => Err(offbound()),
        }
    }

    fn index_of(&self, v: &Value) -> Option<usize> {
        let n = v.as_object()?.as_any().downcast_ref::<Node>()?;
        self.items
            .borrow()
            .iter()
            .position(|x| std::ptr::eq(x.as_ref(), n))
    }

    fn position(&self, v: &Value) -> Result<usize, HostError> {
        if matches!(v, Value::Object(_)) {
            return self.index_of(v).ok_or_else(|| {
                HostError::key(bsl_stdlib::bind::msg::VALUE_MISMATCH)
                    .with_arg("1")
                    .raw()
            });
        }
        self.at(v)
    }

    fn make(&self, ex: &mut Execution, args: &[Arg], from: usize) -> Result<Rc<Node>, Exception> {
        let k = self.c.node();
        let n = Node::fresh(k, &self.sh);
        match self.c {
            C::Items | C::Intervals | C::Periods => {
                for (i, xml) in [(0, "begin"), (1, "end")] {
                    if let Value::Date(d) = arg(ex, args, from + i)? {
                        n.set_text(xml, &d.to_xml_string());
                    }
                }
                if self.c == C::Items {
                    let id = ex.construct_by_name("УникальныйИдентификатор", &mut [])?;
                    let id = present(ex, &id)?;
                    n.set_text("id", &id);
                }
            }
            C::Dimensions | C::DimItems => {
                let v = arg(ex, args, from)?;
                if let Some(i) = k.prop("value") {
                    n.put(i, Slot::Vm(v));
                }
            }
            C::Actions => {
                let (v, t, pic) = (
                    arg(ex, args, from)?,
                    arg(ex, args, from + 1)?,
                    arg(ex, args, from + 2)?,
                );
                if let Some(i) = k.prop("value") {
                    n.put(i, Slot::Vm(v));
                }
                if !matches!(t, Value::Undefined)
                    && let Some(i) = k.prop("text")
                {
                    n.set_prop(ex, i, t)?;
                }
                let empty = ex.construct_by_name("Картинка", &mut [])?;
                if !matches!(pic, Value::Undefined)
                    && !bsl_vm::ops::equal(&pic, &empty)
                    && let Some(i) = k.prop("picture")
                {
                    n.put(i, Slot::Vm(pic));
                }
            }
            C::Levels => {
                for (xml, def) in spec::ADDED_LEVEL {
                    n.set_x(xml, parse_default(def, k.ns(), xml));
                }
            }
        }
        Ok(n)
    }

    fn find(&self, ex: &mut Execution, v: &Value) -> Result<Value, Exception> {
        let Some(i) = self.c.node().prop("value") else {
            return Err(ex.error(refuse(self.c.type_ru(), "Найти")));
        };
        let items: Vec<Rc<Node>> = self.items.borrow().clone();
        for n in items {
            if bsl_vm::ops::equal(&n.get_prop(ex, i)?, v) {
                return Ok(node_value(&n));
            }
        }
        Ok(Value::Undefined)
    }
}

impl HostObject for Coll {
    fn type_id(&self) -> TypeId {
        type_id(self.c.type_ru())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member(self.c.type_ru(), m).map_or("?", |(_, n)| n);
        Err(refuse(self.c.type_ru(), name).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let name = member(self.c.type_ru(), m).map_or("?", |(_, n)| n);
        Err(refuse(self.c.type_ru(), name).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, name)) = member(self.c.type_ru(), m) else {
            return Err(refuse(self.c.type_ru(), "?").into());
        };
        let v = match name {
            "Количество" => Value::from(self.len() as i64),
            "Получить" => {
                let i = self.at(&arg(ex, args, 0)?)?;
                self.node(i)?
            }
            "Индекс" => {
                let i = self.index_of(&arg(ex, args, 0)?);
                Value::from(i.map_or(-1, |i| i as i64))
            }
            "Найти" => {
                let v = arg(ex, args, 0)?;
                return Ok(self.find(ex, &v)?);
            }
            "Очистить" => {
                self.items.borrow_mut().clear();
                Value::Undefined
            }
            "УдалитьНеиспользуемые" if self.c == C::Items => {
                let periods = self.sh.periods.borrow().upgrade();
                let mut spans = Vec::new();
                for n in periods.iter().flat_map(|c| c.items.borrow().clone()) {
                    spans.push((n.date(ex, "Начало")?, n.date(ex, "Конец")?));
                }
                let items = self.items.borrow().clone();
                let mut kept = Vec::with_capacity(items.len());
                for n in items {
                    let (b, e) = (n.date(ex, "Начало")?, n.date(ex, "Конец")?);
                    if spans.iter().any(|(pb, pe)| b <= *pe && e >= *pb) {
                        kept.push(n);
                    }
                }
                *self.items.borrow_mut() = kept;
                Value::Undefined
            }
            "Удалить" => {
                let i = self.position(&arg(ex, args, 0)?)?;
                self.items.borrow_mut().remove(i);
                Value::Undefined
            }
            "Добавить" => {
                let n = self.make(ex, args, 0)?;
                self.items.borrow_mut().push(n.clone());
                node_value(&n)
            }
            "Вставить" => {
                let at = match arg(ex, args, 0)? {
                    Value::Number(n) => n.to_i64().and_then(|n| usize::try_from(n).ok()),
                    _ => None,
                };
                let at = at.filter(|&i| i <= self.len()).ok_or_else(offbound)?;
                let n = self.make(ex, args, 1)?;
                self.items.borrow_mut().insert(at, n.clone());
                node_value(&n)
            }
            "Сдвинуть" => {
                let i = self.position(&arg(ex, args, 0)?)?;
                let by = match arg(ex, args, 1)? {
                    Value::Number(n) => n.to_i64().unwrap_or(0),
                    _ => 0,
                };
                let to = usize::try_from(i as i64 + by)
                    .ok()
                    .filter(|&t| t < self.len())
                    .ok_or_else(offbound)?;
                let n = self.items.borrow_mut().remove(i);
                self.items.borrow_mut().insert(to, n);
                Value::Undefined
            }
            _ => return Err(refuse(self.c.type_ru(), name).into()),
        };
        if !matches!(name, "Количество" | "Получить" | "Индекс") {
            self.sh.changed.set(true);
        }
        Ok(v)
    }
    fn index_get(&self, _ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = self.at(key)?;
        Ok(self.node(i)?)
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        match self.items.borrow().get(i) {
            Some(n) => Ok(node_value(n)),
            None => Err(offbound().into()),
        }
    }
}

fn shared(leaves: Rc<dyn Leaves>) -> Rc<Shared> {
    Rc::new(Shared {
        leaves,
        changed: Cell::new(false),
        periods: RefCell::new(std::rc::Weak::new()),
    })
}

fn planner_value(p: &Rc<Node>) -> Value {
    if let Some(c) = p.coll(C::Periods) {
        *p.sh.periods.borrow_mut() = Rc::downgrade(c);
    }
    node_value(p)
}

pub fn new(leaves: Rc<dyn Leaves>, today: BslDate) -> Value {
    let sh = shared(leaves);
    let p = Node::fresh(K::Planner, &sh);
    let day = today.to_xml_string();
    let day = day.get(..10).unwrap_or("0001-01-01");
    let period = Node::fresh(K::Period, &sh);
    period.set_text("begin", &format!("{day}T00:00:00"));
    period.set_text("end", &format!("{day}T23:59:59"));
    if let Some(c) = p.coll(C::Periods) {
        c.items.borrow_mut().push(period);
    }
    planner_value(&p)
}

pub fn register(reg: &mut bsl_vm::Registry, leaves: fn() -> Rc<dyn Leaves>) {
    let Some(t) = type_idx("Планировщик") else {
        return;
    };
    reg.type_impl(
        t,
        bsl_vm::TypeImpl {
            ctor: Some(std::sync::Arc::new(
                move |ex: &mut Execution, _: &mut [Arg]| {
                    let today = match ex.call_global("ТекущаяДатаСеанса", &mut [])?
                    {
                        Value::Date(d) => d,
                        _ => BslDate::EMPTY,
                    };
                    Ok(new(leaves(), today))
                },
            )),
        },
    );
}

pub fn from_xml(leaves: Rc<dyn Leaves>, v: onec_client::roxmltree::Node) -> Value {
    let x = X::from_node(v, true);
    planner_value(&Node::of_xml(K::Planner, &x, &shared(leaves)))
}

pub fn type_guid() -> Option<String> {
    let g = catalog()
        .types()
        .get(usize::from(type_idx("Планировщик")?.0))?
        .guid?;
    let h: String = g.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        h.get(0..8)?,
        h.get(8..12)?,
        h.get(12..16)?,
        h.get(16..20)?,
        h.get(20..32)?
    ))
}

fn planner(v: &Value) -> Option<&Node> {
    let n = v.as_object()?.as_any().downcast_ref::<Node>()?;
    (n.k == K::Planner).then_some(n)
}

pub fn is_planner(v: &Value) -> bool {
    planner(v).is_some()
}

pub fn take_changed(v: &Value) -> bool {
    planner(v).is_some_and(|n| n.sh.changed.replace(false))
}

pub fn is_changed(v: &Value) -> bool {
    planner(v).is_some_and(|n| n.sh.changed.get())
}

pub fn mark_changed(v: &Value) {
    if let Some(n) = planner(v) {
        n.sh.changed.set(true);
    }
}

pub fn write(ex: &mut Execution, v: &Value, root: Prefixes) -> Result<Option<String>, Exception> {
    write_with(ex, v, root, None)
}

pub fn write_at(
    ex: &mut Execution,
    v: &Value,
    root: Prefixes,
    depth: usize,
) -> Result<Option<String>, Exception> {
    write_with(ex, v, root, Some(depth))
}

fn write_with(
    ex: &mut Execution,
    v: &Value,
    root: Prefixes,
    depth: Option<usize>,
) -> Result<Option<String>, Exception> {
    let Some(n) = planner(v) else {
        return Ok(None);
    };
    let x = n.to_x(ex, spec::NS_PLANNER, "Planner")?;
    let mut out = String::new();
    let mut w = match depth {
        Some(d) => Writer::at_depth(&mut out, root, d),
        None => Writer::new(&mut out, root),
    };
    for k in &x.kids {
        w.element(k, "");
    }
    Ok(Some(out))
}

pub struct VmLeaves;

fn xdto_type(kind: Leaf) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        Leaf::Color => (NS_UI, "Color"),
        Leaf::Font => (NS_UI, "Font"),
        Leaf::Border => (NS_UI, "Border"),
        Leaf::Line => (NS_UI, "Line"),
        Leaf::Picture => (NS_UI, "Picture"),
        Leaf::Formatted => (NS_UI, "FormattedString"),
        Leaf::Map => (NS_CORE, "FixedMap"),
        Leaf::Any => return None,
    })
}

fn nil(x: &X) -> bool {
    x.xsi("nil").is_some_and(|n| n.plain() == "true")
}

impl Leaves for VmLeaves {
    fn read(&self, ex: &mut Execution, kind: Leaf, x: &X) -> Result<Value, Exception> {
        if nil(x) {
            return Ok(Value::Undefined);
        }
        let mut e = x.clone().renamed("", "v");
        if let Some((ns, name)) = xdto_type(kind) {
            e.attrs.retain(|(ns, n, _)| !(ns == NS_XSI && n == "type"));
            e.attrs.insert(
                0,
                (
                    NS_XSI.into(),
                    "type".into(),
                    XText::QName(ns.into(), name.into()),
                ),
            );
        }
        let mut text = String::new();
        Writer::new(&mut text, &[("xsi", NS_XSI)]).element(&e, "");
        let doc = text.replacen("<v", &format!("<v xmlns:xsi=\"{NS_XSI}\""), 1);
        let r = ex.construct_by_name("ЧтениеXML", &mut [])?;
        ex.call_method(
            &r,
            "УстановитьСтроку",
            &mut [Arg::Val(Value::from(doc.as_str()))],
            false,
        )?;
        let ser = ex.global_property("СериализаторXDTO")?;
        ex.call_method(&ser, "ПрочитатьXML", &mut [Arg::Val(r)], true)
    }

    fn write(&self, ex: &mut Execution, kind: Leaf, v: &Value) -> Result<X, Exception> {
        if kind == Leaf::Any && matches!(v, Value::Undefined) {
            let mut x = X::new("", "value");
            x.attrs
                .push((NS_XSI.into(), "nil".into(), XText::Plain("true".into())));
            return Ok(x);
        }
        let w = ex.construct_by_name("ЗаписьXML", &mut [])?;
        ex.call_method(&w, "УстановитьСтроку", &mut [], false)?;
        let ser = ex.global_property("СериализаторXDTO")?;
        let mut args = vec![Arg::Val(w.clone()), Arg::Val(v.clone())];
        if kind == Leaf::Any {
            let explicit = bsl_stdlib::api::system_enum_value("НазначениеТипаXML", "Явное")
                .ok_or_else(|| ex.error(refuse("НазначениеТипаXML", "Явное")))?;
            args.push(Arg::Val(explicit));
        }
        ex.call_method(&ser, "ЗаписатьXML", &mut args, false)?;
        let text = match ex.call_method(&w, "Закрыть", &mut [], true)? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        let doc = onec_client::roxmltree::Document::parse(&text).map_err(|e| {
            ex.error(HostError::text(
                &format!("XML значения планировщика: {e}"),
                &format!("the XML of a value of a planner: {e}"),
            ))
        })?;
        let mut x = X::from_node(doc.root_element(), true);
        if kind != Leaf::Any {
            x.attrs.retain(|(ns, n, _)| !(ns == NS_XSI && n == "type"));
        }
        Ok(x)
    }
}
