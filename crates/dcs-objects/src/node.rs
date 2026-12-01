use crate::spec::{self, Init, Spec};
use bsl_prim::Str;
use bsl_stdlib::bind::{arg_i64, arg_value, msg, type_mismatch};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, ObjRef, TypeId, TypeIdx, Value,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub(crate) struct Node {
    me: Weak<Node>,
    ty: TypeIdx,
    spec: &'static Spec,
    props: RefCell<Vec<(&'static str, Value)>>,
    items: RefCell<Vec<Value>>,
    parent: RefCell<Weak<Node>>,
}

fn catalog_type(id: &str) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(id)
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = platform_catalog::catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_en.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_en.as_str())
    }
}

fn type_name(t: TypeIdx) -> &'static str {
    platform_catalog::catalog().type_info(t).name_ru.as_str()
}

fn range() -> HostError {
    HostError::key(msg::RANGE)
}

pub(crate) fn construct(id: &'static str) -> CallResult<Value> {
    build(id, None)
        .map(Value::Object)
        .ok_or_else(|| HostError::not_implemented(id, "Новый").into())
}

pub fn new_settings() -> Value {
    build("DataCompositionSettings", None).map_or(Value::Undefined, Value::Object)
}

pub fn new_conditional_appearance() -> Value {
    build("DataCompositionConditionalAppearance", None).map_or(Value::Undefined, Value::Object)
}

pub fn new_filter() -> Value {
    build("DataCompositionFilter", None).map_or(Value::Undefined, Value::Object)
}

fn build(id: &str, parent: Option<&Rc<Node>>) -> Option<ObjRef> {
    let spec = spec::find(id)?;
    let ty = catalog_type(spec.id)?;
    let node = Rc::new_cyclic(|me| Node {
        me: me.clone(),
        ty,
        spec,
        props: RefCell::new(Vec::new()),
        items: RefCell::new(Vec::new()),
        parent: RefCell::new(parent.map_or_else(Weak::new, Rc::downgrade)),
    });
    let mut props = Vec::with_capacity(spec.props.len());
    for p in spec.props {
        props.push((p.en, initial(&p.init, &node)));
    }
    *node.props.borrow_mut() = props;
    if !spec.predefined.is_empty() {
        let coll = node.get_prop("Items").and_then(|v| rc_of(&v));
        if let Some(coll) = coll {
            for name in spec.predefined {
                if let Some(item) = build("DataCompositionParameterValue", Some(&coll)) {
                    if let Some(n) = item.as_any().downcast_ref::<Node>() {
                        n.put("Parameter", crate::field::new_parameter(name));
                    }
                    coll.items.borrow_mut().push(Value::Object(item));
                }
            }
        }
    }
    Some(node)
}

fn initial(init: &Init, owner: &Rc<Node>) -> Value {
    match init {
        Init::Bool(b) => Value::Bool(*b),
        Init::Str(s) => Value::from(*s),
        Init::Undef => Value::Undefined,
        Init::Num(n) => Value::from(*n),
        Init::Field => crate::field::new_field(""),
        Init::Param => Value::Undefined,
        Init::Enum(t, v) => catalog_type(t)
            .and_then(|t| bsl_stdlib::enums::enum_value(t, v))
            .unwrap_or(Value::Undefined),
        Init::Child(id) => build(id, Some(owner)).map_or(Value::Undefined, Value::Object),
        Init::Structure => bsl_stdlib::new_structure(vec![]),
    }
}

fn node_of(v: &Value) -> Option<&Node> {
    v.as_object()?.as_any().downcast_ref::<Node>()
}

fn rc_of(v: &Value) -> Option<Rc<Node>> {
    node_of(v)?.me.upgrade()
}

impl Node {
    fn get_prop(&self, en: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, v)| v.clone())
    }

    fn put(&self, en: &'static str, v: Value) {
        let mut props = self.props.borrow_mut();
        match props.iter_mut().find(|(n, _)| *n == en) {
            Some(slot) => slot.1 = v,
            None => props.push((en, v)),
        }
    }

    fn items(&self) -> Vec<Value> {
        self.items.borrow().clone()
    }

    fn parent_value(&self) -> Value {
        let Some(coll) = self.parent.borrow().upgrade() else {
            return Value::Undefined;
        };
        let Some(owner) = coll.parent.borrow().upgrade() else {
            return Value::Undefined;
        };
        if owner.spec.element {
            Value::Object(owner)
        } else {
            Value::Undefined
        }
    }

    fn index_arg(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<usize> {
        let v = arg_value(ex, a)?;
        match &v {
            Value::Number(_) => {
                usize::try_from(arg_i64(ex, Some(&Arg::Val(v)), 1)?).map_err(|_| range().into())
            }
            Value::Object(_) => self
                .items
                .borrow()
                .iter()
                .position(|x| same(x, &v))
                .ok_or_else(|| range().into()),
            _ => Err(type_mismatch(1).into()),
        }
    }

    fn add(
        self: &Rc<Self>,
        ex: &mut Execution,
        ty_arg: Option<&Arg>,
        at: Option<usize>,
    ) -> CallResult<Value> {
        let Some(items) = self.spec.items else {
            return Err(HostError::not_implemented(type_name(self.ty), "Добавить").into());
        };
        let id = match ty_arg {
            None => None,
            Some(a) => match arg_value(ex, Some(a))? {
                Value::Undefined => None,
                Value::Type(t) => {
                    let found = items
                        .elems
                        .iter()
                        .find(|id| catalog_type(id).map(TypeId::of_catalog) == Some(t));
                    match found {
                        Some(id) => Some(*id),
                        None => {
                            return Err(HostError::text(
                                "Коллекция не может содержать элементы данного типа",
                                "Collection cannot contain items of this type",
                            )
                            .into());
                        }
                    }
                }
                _ => return Err(type_mismatch(1).into()),
            },
        };
        let id = match id.or(items.default) {
            Some(id) => id,
            None => {
                return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into());
            }
        };
        let obj =
            build(id, Some(self)).ok_or_else(|| HostError::not_implemented(id, "Добавить"))?;
        let v = Value::Object(obj);
        let mut list = self.items.borrow_mut();
        match at {
            Some(i) if i <= list.len() => list.insert(i, v.clone()),
            Some(_) => return Err(range().into()),
            None => list.push(v.clone()),
        }
        Ok(v)
    }

    fn find_param(&self, name: &str) -> Option<Value> {
        let key = bsl_prim::fold_name(name);
        let coll = self.get_prop("Items")?;
        let coll = node_of(&coll)?;
        coll.items().into_iter().find(|it| {
            node_of(it)
                .and_then(|n| n.get_prop("Parameter"))
                .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                .is_some_and(|p| bsl_prim::fold_name(&p) == key)
        })
    }

    fn param_name(ex: &mut Execution, a: Option<&Arg>) -> CallResult<String> {
        let v = arg_value(ex, a)?;
        match &v {
            Value::String(s) => Ok(s.to_string_lossy()),
            _ => crate::field::path_of(&v, crate::field::Kind::Parameter)
                .ok_or_else(|| type_mismatch(1).into()),
        }
    }

    fn deep_copy(&self, parent: Option<&Rc<Node>>) -> Rc<Node> {
        let node = Rc::new_cyclic(|me| Node {
            me: me.clone(),
            ty: self.ty,
            spec: self.spec,
            props: RefCell::new(Vec::new()),
            items: RefCell::new(Vec::new()),
            parent: RefCell::new(parent.map_or_else(Weak::new, Rc::downgrade)),
        });
        let props: Vec<(&'static str, Value)> = self
            .props
            .borrow()
            .iter()
            .map(|(n, v)| match node_of(v) {
                Some(child) => (*n, Value::Object(child.deep_copy(Some(&node)))),
                None => (*n, v.clone()),
            })
            .collect();
        *node.props.borrow_mut() = props;
        let items: Vec<Value> = self
            .items
            .borrow()
            .iter()
            .map(|v| match node_of(v) {
                Some(child) => Value::Object(child.deep_copy(Some(&node))),
                None => v.clone(),
            })
            .collect();
        *node.items.borrow_mut() = items;
        node
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a.as_object(), b.as_object()) {
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

impl HostObject for Node {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        if en == "Parent" && self.spec.element {
            return Ok(self.parent_value());
        }
        self.get_prop(en)
            .ok_or_else(|| HostError::not_implemented(type_name(self.ty), en).into())
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let en = member(self.ty, m, false);
        match self.spec.props.iter().find(|p| p.en == en) {
            Some(p) => {
                let v = match p.init {
                    Init::Bool(_) => {
                        Value::Bool(bsl_stdlib::bind::arg_bool(ex, Some(&Arg::Val(v)))?)
                    }
                    _ => v,
                };
                self.put(p.en, v);
                Ok(())
            }
            _ => Err(HostError::not_implemented(type_name(self.ty), en).into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        let me = self
            .me
            .upgrade()
            .ok_or_else(|| HostError::not_implemented(type_name(self.ty), en))?;
        if self.spec.items.is_some() {
            match en {
                "Count" => {
                    return Ok(Value::from(
                        i64::try_from(self.items.borrow().len()).unwrap_or(i64::MAX),
                    ));
                }
                "Get" => {
                    let i = self.index_arg(ex, args.first())?;
                    return self
                        .items
                        .borrow()
                        .get(i)
                        .cloned()
                        .ok_or_else(|| range().into());
                }
                "IndexOf" => {
                    let v = arg_value(ex, args.first())?;
                    let pos = self.items.borrow().iter().position(|x| same(x, &v));
                    return Ok(Value::from(
                        pos.and_then(|p| i64::try_from(p).ok()).unwrap_or(-1),
                    ));
                }
                "Add" => return me.add(ex, args.first(), None),
                "Insert" => {
                    let i = usize::try_from(arg_i64(ex, args.first(), 1)?).map_err(|_| range())?;
                    return me.add(ex, args.get(1), Some(i));
                }
                "Delete" => {
                    let i = self.index_arg(ex, args.first())?;
                    let mut list = self.items.borrow_mut();
                    if i >= list.len() {
                        return Err(range().into());
                    }
                    list.remove(i);
                    return Ok(Value::Undefined);
                }
                "Find" if self.spec.find.is_some() => {
                    let key = self.spec.find.unwrap_or_default();
                    let want = match arg_value(ex, args.first())? {
                        Value::String(w) => bsl_prim::fold_name(&w.to_string_lossy()),
                        _ => return Ok(Value::Undefined),
                    };
                    let found = self.items.borrow().iter().find(|it| {
                        node_of(it).and_then(|n| n.get_prop(key)).is_some_and(|v| {
                            matches!(&v, Value::String(s) if bsl_prim::fold_name(&s.to_string_lossy()) == want)
                        })
                    }).cloned();
                    return Ok(found.unwrap_or(Value::Undefined));
                }
                "Clear" => {
                    self.items.borrow_mut().clear();
                    return Ok(Value::Undefined);
                }
                "Move" => {
                    let i = self.index_arg(ex, args.first())?;
                    let off = arg_i64(ex, args.get(1), 2)?;
                    let mut list = self.items.borrow_mut();
                    let to = i64::try_from(i)
                        .ok()
                        .and_then(|i| i.checked_add(off))
                        .and_then(|t| usize::try_from(t).ok())
                        .filter(|t| *t < list.len())
                        .ok_or_else(range)?;
                    let v = list.remove(i);
                    list.insert(to, v);
                    return Ok(Value::Undefined);
                }
                _ => {}
            }
        }
        if !self.spec.methods.contains(&en) {
            return Err(HostError::not_implemented(type_name(self.ty), en).into());
        }
        match en {
            "SetParameterValue" => {
                let name = Self::param_name(ex, args.first())?;
                let value = arg_value(ex, args.get(1))?;
                match self.find_param(&name) {
                    Some(item) => {
                        if let Some(n) = node_of(&item) {
                            n.put("Value", value);
                            n.put("Use", Value::Bool(true));
                        }
                        Ok(Value::Undefined)
                    }
                    None => Err(HostError::not_implemented(
                        type_name(self.ty),
                        "УстановитьЗначениеПараметра: нет параметра",
                    )
                    .into()),
                }
            }
            "FindParameterValue" => {
                let name = Self::param_name(ex, args.first())?;
                Ok(self.find_param(&name).unwrap_or(Value::Undefined))
            }
            "LoadSettings" => {
                let v = arg_value(ex, args.first())?;
                let src = rc_of(&v)
                    .filter(|n| n.spec.id == "DataCompositionSettings")
                    .ok_or_else(|| type_mismatch(1))?;
                self.put("Settings", Value::Object(src.deep_copy(Some(&me))));
                Ok(Value::Undefined)
            }
            "GetSettings" => {
                let cur = self.get_prop("Settings").and_then(|v| rc_of(&v));
                Ok(cur.map_or(Value::Undefined, |n| Value::Object(n.deep_copy(None))))
            }
            _ => Err(HostError::not_implemented(type_name(self.ty), en).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if self.spec.items.is_none() {
            return Err(HostError::key(msg::INDEX_OFFBOUND).raw().into());
        }
        let i = self.index_arg(ex, Some(&Arg::Val(key.clone())))?;
        self.items
            .borrow()
            .get(i)
            .cloned()
            .ok_or_else(|| range().into())
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        self.spec.items.map(|_| self.items.borrow().len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.items
            .borrow()
            .get(i)
            .cloned()
            .ok_or_else(|| range().into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        if self.spec.items.is_some()
            || matches!(
                self.spec.id,
                "DataCompositionSettings"
                    | "DataCompositionSettingsComposer"
                    | "DataCompositionSchema"
            )
        {
            return Ok(Some(Str::from(type_name(self.ty))));
        }
        Ok(Some(Str::from("")))
    }
}

impl Node {
    pub(crate) fn new_rc(key: &str) -> Option<Rc<Node>> {
        let o = build(key, None)?;
        node_of(&Value::Object(o)).and_then(|n| n.me.upgrade())
    }

    pub(crate) fn child(&self, en: &str) -> Option<Rc<Node>> {
        self.get_prop(en).and_then(|v| rc_of(&v))
    }

    pub(crate) fn assign(&self, en: &'static str, v: Value) {
        self.put(en, v);
    }

    pub(crate) fn key(&self) -> &'static str {
        self.spec.key
    }

    pub(crate) fn spec_methods(&self) -> &'static [&'static str] {
        self.spec.methods
    }

    pub(crate) fn spec_prop(&self, en: &str) -> Option<&'static crate::spec::Prop> {
        self.spec.props.iter().find(|p| p.en == en)
    }

    pub(crate) fn default_elem(&self) -> Option<&'static str> {
        self.spec.items.and_then(|i| i.default)
    }

    pub(crate) fn push_new(self: &Rc<Self>, key: &str) -> Option<Rc<Node>> {
        let o = build(key, Some(self))?;
        let v = Value::Object(o);
        let n = rc_of(&v)?;
        self.items.borrow_mut().push(v);
        Some(n)
    }

    pub(crate) fn param(&self, name: &str) -> Option<Rc<Node>> {
        self.find_param(name).and_then(|v| rc_of(&v))
    }

    pub(crate) fn into_value(self: Rc<Self>) -> Value {
        Value::Object(self)
    }
}

impl Node {
    pub(crate) fn prop_value(&self, en: &str) -> Option<Value> {
        self.get_prop(en)
    }

    pub(crate) fn is_element(&self) -> bool {
        self.spec.element
    }

    pub(crate) fn items_rc(&self) -> Vec<Rc<Node>> {
        self.items().iter().filter_map(rc_of).collect()
    }
}

pub(crate) fn rc_of_obj(o: &ObjRef) -> Option<Rc<Node>> {
    o.as_any().downcast_ref::<Node>()?.me.upgrade()
}
