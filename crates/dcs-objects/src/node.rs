use crate::spec::{self, Init, Preset, Spec};
use bsl_prim::Str;
use bsl_stdlib::bind::{arg_i64, arg_value, msg, type_mismatch};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef,
    TypeId, TypeIdx, Value,
};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

mod restore;

pub(crate) struct Node {
    me: Weak<Node>,
    ty: TypeIdx,
    spec: &'static Spec,
    props: RefCell<Vec<(&'static str, Value)>>,
    items: RefCell<Vec<Value>>,
    parent: RefCell<Weak<Node>>,
    user: Cell<bool>,
    iid: Cell<i32>,
    notifications: Cell<u32>,
    tracked_structures: RefCell<Vec<(&'static str, ObjRef)>>,
    main: RefCell<Option<Rc<Node>>>,
    fresh: Cell<bool>,
}

struct TrackedStructure {
    inner: ObjRef,
    owner: Weak<Node>,
}

impl TrackedStructure {
    fn make_value(owner: &Rc<Node>, prop_name: &'static str) -> Value {
        let s = bsl_stdlib::new_structure(vec![]);
        let Value::Object(inner) = s else {
            return s;
        };
        owner
            .tracked_structures
            .borrow_mut()
            .push((prop_name, inner.clone()));
        Value::Object(Rc::new(Self {
            inner,
            owner: Rc::downgrade(owner),
        }))
    }

    fn notify(&self) {
        if let Some(o) = self.owner.upgrade() {
            o.notify();
        }
    }
}

impl HostObject for TrackedStructure {
    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        self.inner.property_names(ex, retained)
    }
    fn type_id(&self) -> TypeId {
        HostObject::type_id(&*self.inner)
    }
    fn as_any(&self) -> &dyn Any {
        self.inner.as_any()
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.inner.get(ex, m)
    }
    fn get_with_retained(
        &self,
        ex: &mut Execution,
        m: MemberId,
        retained: u64,
    ) -> CallResult<Value> {
        self.inner.get_with_retained(ex, m, retained)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.inner.set(ex, m, v)?;
        self.notify();
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let res = self.inner.call(ex, m, args)?;
        if let Some(ty) = catalog_type("Structure")
            && matches!(member(ty, m, true), "Insert" | "Delete" | "Clear")
        {
            self.notify();
        }
        Ok(res)
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.inner.find_member(name)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        self.inner.find_member_guarded(ex, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        self.inner.member_kind(m)
    }
    fn lacks_property(&self, name: &str) -> bool {
        self.inner.lacks_property(name)
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.inner.index_get(ex, key)
    }
    fn index_check(&self, ex: &mut Execution, key: &Value) -> CallResult<()> {
        self.inner.index_check(ex, key)
    }
    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        self.inner.index_set(ex, key, v)?;
        self.notify();
        Ok(())
    }
    fn iter_len(&self, ex: &mut Execution) -> Option<usize> {
        self.inner.iter_len(ex)
    }
    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.inner.iter_get(ex, i)
    }
    fn iter_keys(&self, ex: &mut Execution) -> CallResult<Option<Vec<Value>>> {
        self.inner.iter_keys(ex)
    }
    fn iter_value(&self, ex: &mut Execution, key: &Value) -> CallResult<Option<Value>> {
        self.inner.iter_value(ex, key)
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        self.inner.presentation(ex)
    }
    fn boost_hash(&self) -> Option<i32> {
        self.inner.boost_hash()
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        self.inner.equals(other)
    }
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
    let node = build(id, None).ok_or_else(|| HostError::not_implemented(id, "Новый"))?;
    if let Some(n) = node.as_any().downcast_ref::<Node>() {
        match id {
            "DataCompositionSettings" => n.put(AVAILABLE_EMPTY, Value::Bool(true)),
            "DataCompositionSettingsComposer" => {
                if let Some(s) = n.child("Settings") {
                    s.put(AVAILABLE_EMPTY, Value::Bool(true));
                }
            }
            _ => {}
        }
    }
    Ok(Value::Object(node))
}

pub fn new_settings() -> Value {
    build("DataCompositionSettings", None).map_or(Value::Undefined, Value::Object)
}

pub fn new_conditional_appearance() -> Value {
    build("DataCompositionConditionalAppearance", None).map_or(Value::Undefined, Value::Object)
}

pub fn settings_with_appearance(appearance: &Value) -> Option<Value> {
    let src = rc_of(appearance).filter(|n| n.key() == "DataCompositionConditionalAppearance")?;
    let settings = Value::Object(build("DataCompositionSettings", None)?);
    let holder = rc_of(&settings)?;
    let copy = src.deep_copy(Some(&holder));
    holder.put("ConditionalAppearance", Value::Object(copy));
    Some(settings)
}

pub fn new_list_composer(ids: &[(&str, &str)]) -> Value {
    let Some(o) = build("DataCompositionSettingsComposer", None) else {
        return Value::Undefined;
    };
    let composer = Value::Object(o);
    if let Some(n) = node_of(&composer) {
        if let Some(settings) = n.child("Settings") {
            for (part, id) in ids {
                if let Some(p) = settings.child(part).filter(|_| !id.is_empty()) {
                    p.put("UserSettingID", Value::from(*id));
                }
            }
        }
        n.put("UserSettings", Value::Undefined);
        n.put(LIST_USER_IDS, Value::from(""));
    }
    composer
}

const LIST_USER_IDS: &str = "\u{1}listUserIds";

fn setting_ids(settings: &Node) -> Vec<String> {
    unique_user_setting_sources(settings)
        .iter()
        .filter_map(|s| user_id(s))
        .map(|id| bsl_prim::fold_name(&id))
        .collect()
}

fn add_new_user_settings(
    composer: &Rc<Node>,
    settings: &Rc<Node>,
    user: &Rc<Node>,
) -> CallResult<()> {
    let Some(Value::String(known)) = composer.get_prop(LIST_USER_IDS) else {
        return Ok(());
    };
    let known = known.to_string_lossy();
    let ids = setting_ids(settings);
    if ids.iter().all(|id| known.lines().any(|k| k == id)) {
        return Ok(());
    }
    let full = user_settings(settings, composer)?;
    let (Some(to), Some(from)) = (user.child("Items"), full.child("Items")) else {
        return Ok(());
    };
    let key = |n: &Node| user_id(n).map(|id| bsl_prim::fold_name(&id));
    let mut had = to.items_rc();
    let mut items = Vec::new();
    for new in from.items_rc() {
        let id = key(&new);
        if let Some(k) = had.iter().position(|h| key(h) == id) {
            items.push(had.remove(k));
        } else if id.is_some_and(|id| !known.lines().any(|k| k == id)) {
            let copy = new.deep_copy(Some(&to));
            copy.set_user(true);
            items.push(copy);
        }
    }
    items.extend(had);
    *to.items.borrow_mut() = items.into_iter().map(|n| Value::Object(n)).collect();
    composer.put(LIST_USER_IDS, Value::from(ids.join("\n").as_str()));
    Ok(())
}

pub fn load_list_settings(ex: &mut Execution, composer: &Value, xml: &[u8]) -> CallResult<()> {
    let from = crate::xml::settings_from_xml(ex, xml)?;
    let from = rc_of(&from);
    let settings = node_of(composer).and_then(|n| n.child("Settings"));
    let (Some(from), Some(settings)) = (from, settings) else {
        return Err(refuse("настройки описания динамического списка").into());
    };
    for part in ["Filter", "Order"] {
        let (Some(given), Some(own)) = (from.child(part), settings.child(part)) else {
            continue;
        };
        if let Some(mode) = given.get_prop("ViewMode") {
            own.put("ViewMode", mode);
        }
        let (Some(items), Some(to)) = (given.child("Items"), own.child("Items")) else {
            return Err(refuse("настройки описания динамического списка").into());
        };
        for it in items.items_rc() {
            let copy = it.deep_copy(Some(&to));
            to.items.borrow_mut().push(Value::Object(copy));
        }
    }
    Ok(())
}

const LIST_PARAMS: &str = "\u{1}listParams";

struct ListParams(Rc<Vec<String>>);

impl HostObject for ListParams {
    fn type_id(&self) -> bsl_vm::TypeId {
        bsl_vm::TypeId::UNDEFINED
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented(COMPOSER, "параметры запроса списка").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented(COMPOSER, "параметры запроса списка").into())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::not_implemented(COMPOSER, "параметры запроса списка").into())
    }
}

fn list_param_names(v: &Value) -> Option<Rc<Vec<String>>> {
    let o = v.as_object()?;
    o.as_any().downcast_ref::<ListParams>().map(|p| p.0.clone())
}

pub fn set_list_parameters(composer: &Value, names: Vec<String>) {
    if let Some(n) = node_of(composer) {
        n.put(
            LIST_PARAMS,
            Value::Object(Rc::new(ListParams(Rc::new(names)))),
        );
    }
}

const FIELDS_HOST: &str = "\u{1}fieldsHost";

pub fn set_fields_host(composer: &Value, host: Rc<dyn crate::host_fields::FieldsHost>) {
    if let (Some(n), Some(h)) = (node_of(composer), crate::host_fields::HostHolder::new(host)) {
        n.put(FIELDS_HOST, Value::Object(Rc::new(h)));
    }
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
        user: Cell::new(false),
        iid: Cell::new(0),
        notifications: Cell::new(0),
        tracked_structures: RefCell::new(Vec::new()),
        main: RefCell::new(None),
        fresh: Cell::new(false),
    });
    let mut props = Vec::with_capacity(spec.props.len());
    for p in spec.props {
        props.push((p.en, initial(p.en, &p.init, &node)));
    }
    *node.props.borrow_mut() = props;
    if let Some(user) = node.child("UserSettings") {
        user.fresh.set(true);
    }
    if !spec.predefined.is_empty() {
        let coll = node.get_prop("Items").and_then(|v| rc_of(&v));
        if let Some(coll) = coll {
            let elem = if spec.preset_item.is_empty() {
                "DataCompositionParameterValue"
            } else {
                spec.preset_item
            };
            for (i, name) in spec.predefined.iter().enumerate() {
                if let Some(item) = build(elem, Some(&coll)) {
                    if let Some(n) = item.as_any().downcast_ref::<Node>() {
                        n.put("Parameter", crate::field::new_parameter(name));
                        let preset = match spec.presets.get(i) {
                            Some(Preset::Num(v)) => Some(Value::from(*v)),
                            Some(Preset::Str(v)) => Some(Value::from(*v)),
                            Some(Preset::Bool(v)) => Some(Value::Bool(*v)),
                            Some(Preset::Unknown) => {
                                n.put(VALUE_UNKNOWN, Value::Bool(true));
                                None
                            }
                            None => None,
                        };
                        if let Some(v) = preset {
                            n.put("Value", v.clone());
                            n.put(INITIAL_VALUE, v);
                        }
                        n.iid.set(i32::try_from(i + 1).unwrap_or(i32::MAX));
                    }
                    coll.items.borrow_mut().push(Value::Object(item));
                }
            }
        }
    }
    if spec.id == SCHEMA {
        node.own_variant();
    }
    Some(node)
}

fn initial(prop_name: &'static str, init: &Init, owner: &Rc<Node>) -> Value {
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
        Init::Structure => TrackedStructure::make_value(owner, prop_name),
        Init::Types => Value::Undefined,
        Init::Flag(b) => Value::Bool(*b),
    }
}

fn node_of(v: &Value) -> Option<&Node> {
    v.as_object()?.as_any().downcast_ref::<Node>()
}

pub(crate) fn rc_of(v: &Value) -> Option<Rc<Node>> {
    node_of(v)?.me.upgrade()
}

impl Node {
    fn notify(&self) {
        let mut cur = self.me.upgrade();
        let mut root = None;
        while let Some(n) = cur {
            let parent = n.parent.borrow().upgrade();
            if let Some(p) = &parent
                && p.spec.id == COMPOSER_ID
            {
                for (part, flag) in DIRTY_PARTS {
                    if p.child(part).is_some_and(|c| Rc::ptr_eq(&c, &n)) {
                        p.put(flag, Value::Bool(true));
                    }
                }
            }
            root = Some(n);
            cur = parent;
        }
        if let Some(root) = root {
            root.notifications
                .set(root.notifications.get().saturating_add(1));
        }
    }

    fn get_prop(&self, en: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, v)| v.clone())
    }

    fn put(&self, en: &'static str, v: Value) {
        let mut props = self.props.borrow_mut();
        if en == "Value" {
            props.retain(|(n, _)| {
                *n != VALUE_UNKNOWN && *n != EMPTY_UNKNOWN && *n != crate::xml::VALUE_RAW
            });
        }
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

    pub(crate) fn own_variant(&self) {
        let Some(variants) = self.child("SettingVariants") else {
            return;
        };
        if !variants.items.borrow().is_empty() {
            return;
        }
        if let Some(own) = build("DataCompositionSettingsVariant", Some(&variants)) {
            let own = Value::Object(own);
            if let Some(n) = node_of(&own) {
                n.put("Name", Value::from("Основной"));
                n.put("Presentation", Value::from("Основной"));
            }
            variants.items.borrow_mut().push(own);
        }
    }

    pub(crate) fn drop_items(&self) {
        self.items.borrow_mut().clear();
    }

    fn find_variant(&self, key: Value) -> CallResult<Value> {
        let want = match &key {
            Value::String(s) => s.to_string_lossy(),
            v => match bsl_stdlib::values::uuid_bytes(v) {
                Some(b) => bsl_stdlib::values::uuid_string(&b),
                None => return Ok(Value::Undefined),
            },
        };
        let want = bsl_prim::fold_name(&want);
        let items = self.items.borrow();
        let found = items.iter().rev().find(|it| {
            node_of(it).and_then(|n| n.get_prop("Name")).is_some_and(
                |v| matches!(&v, Value::String(s) if bsl_prim::fold_name(&s.to_string_lossy()) == want),
            )
        });
        Ok(found.cloned().unwrap_or(Value::Undefined))
    }

    fn assign_iid(&self, item: &Node) {
        let cur = item.iid.get();
        let list = self.items.borrow();
        let taken = cur <= 0
            || list
                .iter()
                .any(|v| node_of(v).is_some_and(|n| n.iid.get() == cur));
        if taken {
            let max_id = list
                .iter()
                .filter_map(|v| node_of(v).map(|n| n.iid.get()))
                .max()
                .unwrap_or(0);
            item.iid.set(max_id.saturating_add(1).max(1));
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
        if let Some(n) = obj.as_any().downcast_ref::<Node>() {
            self.assign_iid(n);
        }
        let v = Value::Object(obj);
        let mut list = self.items.borrow_mut();
        match at {
            Some(i) if i <= list.len() => list.insert(i, v.clone()),
            Some(_) => return Err(range().into()),
            None => list.push(v.clone()),
        }
        drop(list);
        self.notify();
        Ok(v)
    }

    fn find_param(&self, name: &str) -> Option<Value> {
        let coll = self.get_prop("Items")?;
        let coll = node_of(&coll)?;
        if let Some((top, _)) = name.split_once('.') {
            let top_key = bsl_prim::fold_name(top);
            let parent = coll.items().into_iter().find(|it| {
                node_of(it)
                    .and_then(|n| n.get_prop("Parameter"))
                    .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                    .is_some_and(|p| {
                        bsl_prim::fold_name(&p) == top_key || spec::output_param_matches(&p, top)
                    })
            })?;
            let nested = node_of(&parent)?.child(NESTED_VALUES)?;
            let full_key = bsl_prim::fold_name(name);
            return nested.items().into_iter().find(|it| {
                node_of(it)
                    .and_then(|n| n.get_prop("Parameter"))
                    .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                    .is_some_and(|p| {
                        bsl_prim::fold_name(&p) == full_key || spec::output_param_matches(&p, name)
                    })
            });
        }
        let key = bsl_prim::fold_name(name);
        coll.items().into_iter().find(|it| {
            node_of(it)
                .and_then(|n| n.get_prop("Parameter"))
                .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                .is_some_and(|p| {
                    bsl_prim::fold_name(&p) == key || spec::output_param_matches(&p, name)
                })
        })
    }

    fn host_root(&self) -> Option<Value> {
        let settings = self.parent.borrow().upgrade()?;
        let field_use = [
            ("SelectionAvailableFields", 0u8),
            ("FilterAvailableFields", 2),
        ]
        .into_iter()
        .find(|(p, _)| {
            settings
                .child(p)
                .is_some_and(|c| std::ptr::eq(Rc::as_ptr(&c), self))
        })
        .map(|(_, u)| u)?;
        let mut cur = settings.parent.borrow().upgrade();
        while let Some(n) = cur {
            if let Some(Value::Object(o)) = n.get_prop(FIELDS_HOST)
                && let Some(h) = o.as_any().downcast_ref::<crate::host_fields::HostHolder>()
            {
                return h.root(field_use);
            }
            cur = n.parent.borrow().upgrade();
        }
        None
    }

    fn available_empty(&self) -> bool {
        self.parent
            .borrow()
            .upgrade()
            .is_some_and(|s| s.get_prop(AVAILABLE_EMPTY).is_some())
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
            user: Cell::new(false),
            iid: Cell::new(self.iid.get()),
            notifications: Cell::new(0),
            tracked_structures: RefCell::new(Vec::new()),
            main: RefCell::new(None),
            fresh: Cell::new(self.fresh.get()),
        });
        let tracked = self.tracked_structures.borrow();
        let props: Vec<(&'static str, Value)> = self
            .props
            .borrow()
            .iter()
            .filter(|(n, _)| *n != AVAILABLE_EMPTY)
            .map(|(n, v)| match node_of(v) {
                Some(_) if *n == AVAIL_SOURCE => (*n, v.clone()),
                Some(child) => (*n, Value::Object(child.deep_copy(Some(&node)))),
                None => {
                    if let Some((_, inner)) = tracked.iter().find(|(k, _)| k == n) {
                        node.tracked_structures
                            .borrow_mut()
                            .push((*n, inner.clone()));
                        (
                            *n,
                            Value::Object(Rc::new(TrackedStructure {
                                inner: inner.clone(),
                                owner: Rc::downgrade(&node),
                            })),
                        )
                    } else {
                        (*n, v.clone())
                    }
                }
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
    fn find_member(&self, name: &str) -> Option<MemberId> {
        if !spec::NAMED_ITEMS.contains(&self.spec.key) {
            return None;
        }
        let key = bsl_prim::fold_name(name);
        if self.spec.id == VARIANTS && FIND_NAMES.iter().any(|n| bsl_prim::fold_name(n) == key) {
            return Some(FIND_VARIANT);
        }
        self.items
            .borrow()
            .iter()
            .position(|it| {
                node_of(it).and_then(|n| n.get_prop("Name")).is_some_and(
                    |v| matches!(&v, Value::String(s) if bsl_prim::fold_name(&s.to_string_lossy()) == key),
                )
            })
            .and_then(|i| u32::try_from(i).ok())
            .and_then(|i| NAMED_BASE.checked_add(i))
            .map(MemberId)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m == FIND_VARIANT {
            return Some(MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            });
        }
        (m.0 >= NAMED_BASE).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(i) = m.0.checked_sub(NAMED_BASE) {
            return usize::try_from(i)
                .ok()
                .and_then(|i| self.items.borrow().get(i).cloned())
                .ok_or_else(|| range().into());
        }
        let en = match member(self.ty, m, false) {
            "Elements" if self.spec.id == "DataCompositionEditParameters" => "Items",
            en => en,
        };
        if self.user.get() {
            self.user_member(m, en, false)?;
        }
        if self
            .spec_prop(en)
            .is_some_and(|p| matches!(p.init, Init::Types))
            && matches!(self.get_prop(en), Some(Value::Undefined))
        {
            if self.get_prop(crate::xml::TYPES_UNREAD).is_some() {
                return Err(HostError::not_implemented(
                    type_name(self.ty),
                    "ТипЗначения: тип поля из макета не прочитан",
                )
                .into());
            }
            let td = bsl_stdlib::TypeDescription::new(&[], None, None, None, None, ex.runtime());
            let v = bsl_stdlib::new_type_description(td);
            self.put(en, v.clone());
            return Ok(v);
        }
        if en == "Parent" && self.spec.element {
            return Ok(self.parent_value());
        }
        if en == "DefaultSettings"
            && self.spec.id == SCHEMA
            && let Some(first) = self
                .child("SettingVariants")
                .and_then(|v| v.items.borrow().first().and_then(rc_of))
            && let Some(settings) = first.get_prop("Settings")
        {
            return Ok(settings);
        }
        if en == "NestedParameterValues"
            && matches!(
                self.spec.key,
                "DataCompositionSettingsParameterValue"
                    | "OutputParameterValue"
                    | "DataCompositionParameterValue"
            )
            && let Some(me) = self.me.upgrade()
            && let Some(nested) = me.nested_values()
        {
            return Ok(nested.into_value());
        }
        if en == "Items" && self.spec.id == AVAILABLE_FIELDS && !self.available_empty() {
            if let Some(root) = self.host_root() {
                return Ok(root);
            }
            return Err(refuse("ДоступныеПоля: доступные поля по схеме").into());
        }
        if en == "FilterAvailableFields" && self.spec.id == "DataCompositionFilter" {
            if self.user.get() {
                return match self.user_source() {
                    Some(source) => source.get(ex, m),
                    None => Ok(Value::Undefined),
                };
            }
            let mut cur = self.parent.borrow().upgrade();
            while let Some(n) = cur {
                if n.spec.id == "DataCompositionSettings"
                    && let Some(af) = n.get_prop("FilterAvailableFields")
                {
                    return Ok(af);
                }
                cur = n.parent.borrow().upgrade();
            }
            if self.parent.borrow().upgrade().is_none() {
                return Ok(Value::Undefined);
            }
        }
        if en == "AvailableParameters"
            && matches!(
                self.spec.id,
                "DataCompositionOutputParameterValues"
                    | "DataCompositionTableOutputParameterValues"
                    | "DataCompositionTableGroupOutputParameterValues"
                    | "DataCompositionChartOutputParameterValues"
                    | "DataCompositionChartGroupOutputParameterValues"
                    | "DataCompositionAppearance"
            )
        {
            return Ok(crate::avail::output_available_parameters(
                self.spec.predefined,
            ));
        }
        if en == "AvailableParameters" && self.spec.id == "DataCompositionDataParameterValues" {
            let settings = self.parent.borrow().upgrade();
            if let Some(schema) = settings.as_ref().and_then(|s| s.source_schema()) {
                return Ok(crate::avail::available_parameters(&schema));
            }
            if settings
                .as_ref()
                .is_some_and(|s| s.get_prop(AVAILABLE_EMPTY).is_some())
            {
                return Ok(Value::Undefined);
            }
            let composer = settings.and_then(|s| s.parent.borrow().upgrade());
            if let Some(names) = composer
                .as_ref()
                .and_then(|c| c.get_prop(LIST_PARAMS))
                .and_then(|v| list_param_names(&v))
            {
                return Ok(crate::avail::list_available_parameters(names));
            }
            return Err(
                refuse("ДоступныеПараметры: настройки без источника доступных настроек").into(),
            );
        }
        if en == "Value" && self.get_prop(VALUE_UNKNOWN).is_some() {
            let name = self
                .get_prop("Parameter")
                .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                .unwrap_or_default();
            return Err(HostError::not_implemented(
                type_name(self.ty),
                &format!("Значение параметра {name} в новом объекте"),
            )
            .into());
        }
        if en == "UserSettings"
            && (matches!(self.get_prop(en), Some(Value::Undefined))
                || self.child(en).is_some_and(|u| u.fresh.get()))
        {
            let me = self
                .me
                .upgrade()
                .ok_or_else(|| HostError::not_implemented(type_name(self.ty), en))?;
            let settings = self
                .child("Settings")
                .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
            let user = Value::Object(user_settings(&settings, &me)?);
            self.put("UserSettings", user.clone());
            if self.get_prop(LIST_USER_IDS).is_some() {
                let ids = setting_ids(&settings).join("\n");
                self.put(LIST_USER_IDS, Value::from(ids.as_str()));
            }
            return Ok(user);
        }
        if en == "UserSettings"
            && let (Some(me), Some(settings)) = (self.me.upgrade(), self.child("Settings"))
            && let Some(user) = self.get_prop(en).and_then(|u| rc_of(&u))
        {
            add_new_user_settings(&me, &settings, &user)?;
        }
        self.get_prop(en)
            .ok_or_else(|| HostError::not_implemented(type_name(self.ty), en).into())
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let en = member(self.ty, m, false);
        if self.user.get() {
            self.user_member(m, en, true)?;
        }
        match self.spec.props.iter().find(|p| p.en == en) {
            Some(p) => {
                let v = match p.init {
                    Init::Bool(_) => {
                        Value::Bool(bsl_stdlib::bind::arg_bool(ex, Some(&Arg::Val(v)))?)
                    }
                    Init::Flag(_) if !matches!(v, Value::Bool(_)) => {
                        return Err(HostError::key(PROPERTY_TYPE_MISMATCH).into());
                    }
                    Init::Types if bsl_stdlib::type_description_of(&v).is_none() => {
                        return Err(HostError::key(PROPERTY_TYPE_MISMATCH).into());
                    }
                    Init::Str(_)
                        if spec::STRING_ONLY.contains(&self.spec.key)
                            && !matches!(v, Value::String(_)) =>
                    {
                        return Err(HostError::key(PROPERTY_TYPE_MISMATCH).into());
                    }
                    _ => v,
                };
                let check_change = p.en == "UserSettingID"
                    || (p.en == "ViewMode" && self.spec.id != "DataCompositionOrderItem");
                let changed = !check_change
                    || !self
                        .get_prop(p.en)
                        .is_some_and(|old| bsl_vm::ops::equal(&old, &v));
                self.put(p.en, v);
                if changed {
                    self.notify();
                }
                Ok(())
            }
            _ => Err(HostError::not_implemented(type_name(self.ty), en).into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m == FIND_VARIANT {
            return self.find_variant(arg_value(ex, args.first())?);
        }
        let en = member(self.ty, m, true);
        let me = self
            .me
            .upgrade()
            .ok_or_else(|| HostError::not_implemented(type_name(self.ty), en))?;
        if self.spec.id == USER_ITEMS
            && matches!(en, "Add" | "Insert" | "Delete" | "Clear" | "Move")
        {
            return Err(HostError::not_implemented(type_name(self.ty), en).into());
        }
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
                    if spec::NAMED_ITEMS.contains(&self.spec.key)
                        && node_of(&v).is_none_or(|n| n.spec.id == SCHEMA)
                    {
                        return Err(type_mismatch(1).into());
                    }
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
                    drop(list);
                    self.notify();
                    return Ok(Value::Undefined);
                }
                "Find" if self.spec.id == PARAM_VALUES => {
                    if args.is_empty() {
                        return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into());
                    }
                    let v = arg_value(ex, args.first())?;
                    let name = match &v {
                        Value::String(s) => Some(s.to_string_lossy()),
                        _ => crate::field::path_of(&v, crate::field::Kind::Parameter),
                    };
                    let found = name.and_then(|name| param_in(&self.items(), &name));
                    return Ok(found.unwrap_or(Value::Undefined));
                }
                "Find" if self.spec.id == USER_ITEMS => {
                    if args.is_empty() {
                        return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into());
                    }
                    let want = match arg_value(ex, args.first())? {
                        Value::String(w) => w.to_string_lossy(),
                        Value::Undefined | Value::Null => String::new(),
                        v @ (Value::Bool(_) | Value::Number(_) | Value::Date(_)) => {
                            match ex.call_global("Строка", &mut [Arg::Val(v)])? {
                                Value::String(w) => w.to_string_lossy(),
                                _ => String::new(),
                            }
                        }
                        _ => {
                            return Err(HostError::not_implemented(
                                type_name(self.ty),
                                "Найти: идентификатор не строкой, числом, датой или булевым",
                            )
                            .into());
                        }
                    };
                    let want = bsl_prim::fold_name(&want);
                    let found = self
                        .items
                        .borrow()
                        .iter()
                        .rev()
                        .find(|it| {
                            node_of(it)
                                .and_then(user_id)
                                .is_some_and(|id| bsl_prim::fold_name(&id) == want)
                        })
                        .cloned();
                    return Ok(found.unwrap_or(Value::Undefined));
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
                    self.notify();
                    return Ok(Value::Undefined);
                }
                "Move" if spec::NAMED_ITEMS.contains(&self.spec.key) => {
                    let v = arg_value(ex, args.first())?;
                    if node_of(&v).is_none() {
                        return Err(type_mismatch(1).into());
                    }
                    let i = self.index_arg(ex, Some(&Arg::Val(v)))?;
                    let off = arg_i64(ex, args.get(1), 2)?;
                    let mut list = self.items.borrow_mut();
                    let last = i64::try_from(list.len().saturating_sub(1)).unwrap_or(i64::MAX);
                    let to = i64::try_from(i).unwrap_or(0).saturating_add(off);
                    let to = usize::try_from(to.clamp(0, last)).unwrap_or(0);
                    let v = list.remove(i);
                    list.insert(to, v);
                    drop(list);
                    self.notify();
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
                    drop(list);
                    self.notify();
                    return Ok(Value::Undefined);
                }
                _ => {}
            }
        }
        if !self.spec.methods.contains(&en) {
            return Err(HostError::not_implemented(type_name(self.ty), en).into());
        }
        match en {
            "GetIDByObject" => me.get_id_by_object(ex, args.first()),
            "GetObjectByID" => me.get_object_by_id(ex, args.first()),
            "GetMainSettingsByUserSettingID" => me.main_settings_by_id(ex, args.first()),
            "HasItemSelection" => has_item_selection(ex, args.first()),
            "HasItemFilter" => has_item_filter(ex, args.first()),
            "HasItemOrder" => has_item_order(ex, args.first()),
            "HasItemConditionalAppearance" => has_item_conditional_appearance(ex, args.first()),
            "HasItemOutputParameters" => has_item_output_parameters(ex, args.first()),
            "SetParameterValue" => {
                let name = Self::param_name(ex, args.first())?;
                let value = arg_value(ex, args.get(1))?;
                match self.find_param(&name) {
                    Some(item) => {
                        if let Some(n) = node_of(&item) {
                            n.put("Value", value);
                            n.notify();
                            n.put("Use", Value::Bool(true));
                            n.notify();
                        }
                        Ok(Value::Undefined)
                    }
                    None if matches!(
                        self.spec.id,
                        "DataCompositionDataParameterValues" | "DataCompositionEditParameters"
                    ) =>
                    {
                        Err(HostError::text(PARAM_NOT_FOUND.0, PARAM_NOT_FOUND.1).into())
                    }
                    None => Err(HostError::not_implemented(
                        type_name(self.ty),
                        "УстановитьЗначениеПараметра: нет параметра",
                    )
                    .into()),
                }
            }
            "SetAvailableValues" => {
                if args.is_empty() || matches!(args.first(), Some(Arg::Omitted)) {
                    return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into());
                }
                if args.len() > 1 {
                    return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").into());
                }
                let v = arg_value(ex, args.first())?;
                let stored = match &v {
                    Value::Undefined => Value::Undefined,
                    _ => {
                        let items =
                            bsl_stdlib::value_list_items(&v).ok_or_else(|| type_mismatch(1))?;
                        let ty = ex.get_member(&v, "ТипЗначения")?;
                        let types = ex.call_method(&ty, "Типы", &mut [], true)?;
                        let n = ex.call_method(&types, "Количество", &mut [], true)?;
                        if !bsl_vm::ops::equal(&n, &Value::from(0)) {
                            return Err(refuse(
                                "УстановитьДоступныеЗначения: список с типом значения",
                            )
                            .into());
                        }
                        for i in 0..items.len() {
                            let i = i64::try_from(i).unwrap_or(i64::MAX);
                            let item = ex.call_method(
                                &v,
                                "Получить",
                                &mut [Arg::Val(Value::from(i))],
                                true,
                            )?;
                            if !matches!(ex.get_member(&item, "Картинка")?, Value::Undefined)
                            {
                                return Err(refuse(
                                    "УстановитьДоступныеЗначения: элемент с картинкой",
                                )
                                .into());
                            }
                        }
                        bsl_stdlib::new_value_list(
                            items.into_iter().map(|(v, p, _)| (v, p, false)).collect(),
                        )
                    }
                };
                self.put(AVAILABLE_VALUES, stored);
                Ok(Value::Undefined)
            }
            "GetAvailableValues" => {
                if self.get_prop(AVAILABLE_UNREAD).is_some() {
                    return Err(refuse(
                        "ПолучитьДоступныеЗначения: доступные значения из макета не прочитаны",
                    )
                    .into());
                }
                match self.get_prop(AVAILABLE_VALUES) {
                    Some(list) => Ok(bsl_stdlib::value_list_items(&list)
                        .map_or(Value::Undefined, bsl_stdlib::new_value_list)),
                    None => Ok(Value::Undefined),
                }
            }
            "FindField" if self.available_empty() => Ok(Value::Undefined),
            "FindField" => {
                let settings = self.parent.borrow().upgrade();
                let schema = settings.as_ref().and_then(|s| s.source_schema());
                let (Some(settings), Some(schema)) = (settings, schema) else {
                    return Err(refuse("ДоступныеПоля.НайтиПоле: доступные поля по схеме").into());
                };
                let use_ = [
                    ("SelectionAvailableFields", crate::avail::Use::Selection),
                    ("FilterAvailableFields", crate::avail::Use::Filter),
                    ("OrderAvailableFields", crate::avail::Use::Order),
                    ("GroupAvailableFields", crate::avail::Use::Group),
                ]
                .into_iter()
                .find(|(p, _)| settings.child(p).is_some_and(|c| Rc::ptr_eq(&c, &me)))
                .map(|(_, u)| u)
                .ok_or_else(|| refuse("ДоступныеПоля.НайтиПоле: доступные поля по схеме"))?;
                let v = arg_value(ex, args.first())?;
                let Some(path) = crate::field::path_of(&v, crate::field::Kind::Field) else {
                    return Err(refuse("ДоступныеПоля.НайтиПоле: не поле компоновки данных").into());
                };
                crate::avail::find_field(ex, &schema, use_, &path)
            }
            "FindParameterValue" => {
                if self.spec.id == "DataCompositionEditParameters"
                    && matches!(arg_value(ex, args.first())?, Value::String(_))
                {
                    return Err(type_mismatch(1).into());
                }
                let name = Self::param_name(ex, args.first())?;
                Ok(self.find_param(&name).unwrap_or(Value::Undefined))
            }
            "LoadSettings" => {
                let v = arg_value(ex, args.first())?;
                let src = rc_of(&v)
                    .filter(|n| n.spec.id == "DataCompositionSettings")
                    .ok_or_else(|| type_mismatch(1))?;
                let copy = src.deep_copy(Some(&me));
                if let Some(source) = self.get_prop(SOURCE_PROP) {
                    add_schema_params(ex, &copy, &source);
                    copy.put(AVAIL_SOURCE, source);
                }
                self.put("Settings", Value::Object(copy));
                self.put("UserSettings", Value::Undefined);
                self.put(LOADED, Value::Bool(true));
                self.put(DIRTY_SETTINGS, Value::Bool(true));
                self.put(DIRTY_USER, Value::Bool(true));
                self.notify();
                Ok(Value::Undefined)
            }
            "Refresh" => {
                let mode = match args.first() {
                    None | Some(Arg::Omitted) => "Full",
                    Some(a) => {
                        let v = arg_value(ex, Some(a))?;
                        match v.as_object().and_then(|o| {
                            o.as_any()
                                .downcast_ref::<bsl_stdlib::enums::EnumValue>()
                                .filter(|e| {
                                    platform_catalog::catalog().type_info(e.type_idx()).name_en
                                        == "DataCompositionSettingsRefreshMethod"
                                })
                                .map(|e| e.name_en())
                        }) {
                            Some(m) => m,
                            None => return Err(type_mismatch(1).into()),
                        }
                    }
                };
                let schema = self
                    .get_prop(SOURCE_PROP)
                    .and_then(|v| rc_of(&v))
                    .and_then(|src| src.child(SCHEMA_PROP));
                let (Some(schema), Some(settings)) = (schema, self.child("Settings")) else {
                    return Ok(Value::Undefined);
                };
                let compat = ex.env().compat();
                let from_8_3_13 = !crate::compose::before(compat, (8, 3, 13));
                let restore_mode = match mode {
                    "CheckAvailability" => restore::Mode::Remove,
                    _ => restore::Mode::Disable,
                };
                let user_too = restore_mode != restore::Mode::Disable || from_8_3_13;
                let probe = settings.deep_copy(None);
                let probe_mode = if user_too
                    && restore_mode == restore::Mode::Disable
                    && self.child("UserSettings").is_some_and(|u| has_content(&u))
                {
                    restore::Mode::RemoveUnknown
                } else {
                    restore_mode
                };
                let user_item = restore::restore(ex, &probe, &schema, probe_mode)?.user_item;
                if user_too && user_item {
                    return Err(refuse(
                        "Восстановить: элемент с пользовательской настройкой над недоступным полем",
                    )
                    .into());
                }
                if restore::restore(ex, &settings, &schema, restore_mode)?.changed {
                    self.put(DIRTY_SETTINGS, Value::Bool(true));
                }
                if user_too && let Some(user) = self.child("UserSettings") {
                    let user_mode = if restore_mode == restore::Mode::Remove {
                        restore::Mode::Remove
                    } else {
                        restore::Mode::RemoveUnknown
                    };
                    if user_mode == restore::Mode::RemoveUnknown {
                        let ids: Vec<String> = user
                            .child("Items")
                            .map(|c| c.items_rc())
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|n| user_id(n))
                            .map(|id| bsl_prim::fold_name(&id))
                            .collect();
                        let paired: Vec<Rc<Node>> = user_setting_sources(&settings)
                            .into_iter()
                            .filter(|n| {
                                user_id(n).is_some_and(|id| ids.contains(&bsl_prim::fold_name(&id)))
                            })
                            .collect();
                        if restore::restore_each(ex, &paired, &schema, user_mode, true)? {
                            self.put(DIRTY_SETTINGS, Value::Bool(true));
                        }
                    }
                    if restore::restore_user(ex, &user, &schema, user_mode)? {
                        self.put(DIRTY_USER, Value::Bool(true));
                    }
                }
                self.notify();
                Ok(Value::Undefined)
            }
            "LoadFixedSettings" => {
                let v = arg_value(ex, args.first())?;
                let src = rc_of(&v)
                    .filter(|n| n.spec.id == "DataCompositionSettings")
                    .ok_or_else(|| type_mismatch(1))?;
                let copy = src.deep_copy(Some(&me));
                self.put("FixedSettings", Value::Object(copy));
                self.put(DIRTY_FIXED, Value::Bool(true));
                self.notify();
                Ok(Value::Undefined)
            }
            "GetSettings" => {
                let Some(cur) = self.get_prop("Settings").and_then(|v| rc_of(&v)) else {
                    return Ok(Value::Undefined);
                };
                let copy = cur.deep_copy(None);
                if let Some(user) = self.child("UserSettings") {
                    apply_user_settings(&copy, &user)?;
                }
                if let Some(fixed) = self
                    .child("FixedSettings")
                    .and_then(|f| f.child("Filter"))
                    .and_then(|f| f.child("Items"))
                    && let Some(dest) = copy.child("Filter").and_then(|f| f.child("Items"))
                {
                    for it in fixed.items() {
                        if let Some(n) = node_of(&it)
                            && !matches!(n.get_prop("Use"), Some(Value::Bool(false)))
                        {
                            dest.items
                                .borrow_mut()
                                .push(Value::Object(n.deep_copy(Some(&dest))));
                        }
                    }
                }
                Ok(Value::Object(copy))
            }
            "Initialize" => {
                let v = arg_value(ex, args.first())?;
                if !rc_of(&v).is_some_and(|n| n.spec.id == SOURCE) {
                    return Err(
                        refuse("Инициализировать: не источник доступных настроек схемы").into(),
                    );
                }
                if let Some(settings) = self.child("Settings") {
                    settings
                        .props
                        .borrow_mut()
                        .retain(|(n, _)| *n != AVAILABLE_EMPTY);
                }
                if let Some(settings) = self.child("Settings") {
                    add_schema_params(ex, &settings, &v);
                    settings.put(AVAIL_SOURCE, v.clone());
                }
                if !self.child("UserSettings").is_some_and(|u| has_content(&u)) {
                    self.put("UserSettings", Value::Undefined);
                }
                self.put(SOURCE_PROP, v);
                self.put(DIRTY_SOURCE, Value::Bool(true));
                Ok(Value::Undefined)
            }
            "LoadUserSettings" => {
                let v = arg_value(ex, args.first())?;
                if self.get_prop("UserSettings").is_some_and(|u| same(&u, &v)) {
                    return Ok(Value::Undefined);
                }
                let Some(src) = rc_of(&v).filter(|n| n.spec.id == "DataCompositionUserSettings")
                else {
                    return Err(refuse(
                        "ЗагрузитьПользовательскиеНастройки: не пользовательские настройки",
                    )
                    .into());
                };
                let settings = self
                    .child("Settings")
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                let me = self
                    .me
                    .upgrade()
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                let own = user_settings(&settings, &me)?;
                let items_of =
                    |n: &Rc<Node>| n.child("Items").map(|c| c.items_rc()).unwrap_or_default();
                let own_items = items_of(&own);
                let id_of = |n: &Rc<Node>| user_id(n).map(|id| bsl_prim::fold_name(&id));
                let alike = |a: &Rc<Node>, b: &Rc<Node>| {
                    id_of(a) == id_of(b)
                        && a.spec.id == b.spec.id
                        && ["LeftValue", "Parameter"].into_iter().all(|p| {
                            match (a.get_prop(p), b.get_prop(p)) {
                                (Some(x), Some(y)) => bsl_vm::ops::equal(&x, &y),
                                (x, y) => x.is_none() && y.is_none(),
                            }
                        })
                };
                let made = self.child("UserSettings").filter(|u| {
                    let items = items_of(u);
                    !u.fresh.get()
                        && items.len() == own_items.len()
                        && items.iter().zip(&own_items).all(|(a, b)| alike(a, b))
                });
                let dest = match made {
                    Some(u) => u,
                    None => {
                        self.put("UserSettings", Value::Object(own.clone()));
                        own.clone()
                    }
                };
                let dest_items = items_of(&dest);
                let src_items = items_of(&src);
                if let Some(fields) = src
                    .get_prop("AdditionalProperties")
                    .and_then(|v| bsl_stdlib::structure_fields(&v))
                {
                    dest.put(
                        "AdditionalProperties",
                        bsl_stdlib::new_structure(
                            fields
                                .iter()
                                .map(|(k, v)| (k.as_str(), v.clone()))
                                .collect(),
                        ),
                    );
                }
                for (t, own) in dest_items.iter().zip(&own_items) {
                    let id = id_of(t);
                    let u = src_items
                        .iter()
                        .find(|u| id.is_some() && id_of(u) == id)
                        .unwrap_or(own);
                    if Rc::ptr_eq(t, u) {
                        continue;
                    }
                    if t.spec_prop("Use").is_some()
                        && let Some(used) = u.get_prop("Use")
                    {
                        t.put("Use", used);
                    }
                    match t.spec.id {
                        "DataCompositionSettingsParameterValue" => {
                            if let Some(val) = u.get_prop("Value") {
                                t.put("Value", val);
                            }
                            for mark in [crate::xml::VALUE_RAW, VALUE_UNKNOWN] {
                                match u.get_prop(mark) {
                                    Some(m) => t.put(mark, m),
                                    None => t.props.borrow_mut().retain(|(n, _)| *n != mark),
                                }
                            }
                        }
                        "DataCompositionFilterItem" => {
                            if let Some(ct) = u.get_prop("ComparisonType") {
                                t.put("ComparisonType", ct);
                            }
                            if let Some(rv) = u.get_prop("RightValue") {
                                t.put("RightValue", rv);
                            }
                            for mark in [crate::xml::VALUE_RAW, VALUE_UNKNOWN] {
                                match u.get_prop(mark) {
                                    Some(m) => t.put(mark, m),
                                    None => t.props.borrow_mut().retain(|(n, _)| *n != mark),
                                }
                            }
                        }
                        _ => take_content(t, u),
                    }
                }
                self.notify();
                Ok(Value::Undefined)
            }
            _ => Err(HostError::not_implemented(type_name(self.ty), en).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if self.spec.items.is_none() {
            let Value::String(name) = key else {
                return Err(HostError::key(NOT_INDEXED).raw().into());
            };
            let me = self
                .me
                .upgrade()
                .ok_or_else(|| HostError::not_implemented(type_name(self.ty), "[Имя]"))?;
            return ex
                .get_member(&Value::Object(me), &name.to_string_lossy())
                .map_err(CallError::Exc);
        }
        if let Value::String(name) = key
            && self.spec.id == VARIANTS
        {
            let me = self
                .me
                .upgrade()
                .ok_or_else(|| HostError::not_implemented(type_name(self.ty), "[Имя]"))?;
            return ex
                .get_member(&Value::Object(me), &name.to_string_lossy())
                .map_err(CallError::Exc);
        }
        if let Value::Number(_) = key
            && arg_i64(ex, Some(&Arg::Val(key.clone())), 1)? < 0
        {
            return Err(HostError::key(msg::INDEX_OFFBOUND).into());
        }
        let i = self.index_arg(ex, Some(&Arg::Val(key.clone())))?;
        self.items
            .borrow()
            .get(i)
            .cloned()
            .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).into())
    }
    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let Value::String(name) = key.clone() else {
            return Err(HostError::key(NOT_INDEXED).raw().into());
        };
        if self.spec.items.is_some() {
            return Err(HostError::key(NOT_INDEXED).raw().into());
        };
        let me = self
            .me
            .upgrade()
            .ok_or_else(|| HostError::not_implemented(type_name(self.ty), "[Имя]"))?;
        ex.set_member(&Value::Object(me), &name.to_string_lossy(), v)
            .map_err(CallError::Exc)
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
    fn is_empty_value(&self) -> bool {
        self.spec.id == "DataCompositionTypeLink"
            && self
                .get_prop("Field")
                .and_then(|f| crate::field::path_of(&f, crate::field::Kind::Field))
                .is_none_or(|p| p.is_empty())
            && self
                .get_prop("LinkItem")
                .is_none_or(|n| bsl_vm::ops::equal(&n, &Value::from(0)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        if self.spec.items.is_some() || self.user.get() {
            return Ok(Some(Str::from(type_name(self.ty))));
        }
        if matches!(
            self.spec.id,
            "DataCompositionFilter"
                | "DataCompositionOrder"
                | "DataCompositionSelectedFields"
                | "DataCompositionGroupFields"
                | "DataCompositionConditionalAppearance"
                | "DataCompositionAppearanceFields"
                | "DataCompositionAppearance"
                | "DataCompositionEditParameters"
                | "DataCompositionDataParameterValues"
                | "DataCompositionOutputParameterValues"
                | "DataCompositionTableOutputParameterValues"
                | "DataCompositionTableGroupOutputParameterValues"
                | "DataCompositionChartOutputParameterValues"
                | "DataCompositionChartGroupOutputParameterValues"
                | "DataCompositionTemplateParameterValues"
        ) {
            return Ok(Some(Str::from("")));
        }
        if self.spec.id == "DataCompositionTypeLink" {
            let path = self
                .get_prop("Field")
                .and_then(|f| crate::field::path_of(&f, crate::field::Kind::Field))
                .unwrap_or_default();
            let item = match self.get_prop("LinkItem") {
                Some(Value::Number(n)) if n != bsl_prim::Number::from_i64(0) => format!(", {n}"),
                _ => String::new(),
            };
            return Ok(Some(Str::from(format!("{path}{item}").as_str())));
        }
        Ok(Some(Str::from(type_name(self.ty))))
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

    pub(crate) fn set_tracked_structure(
        self: &Rc<Node>,
        prop_name: &'static str,
        structure: Value,
    ) {
        let Value::Object(inner) = structure else {
            self.put(prop_name, structure);
            return;
        };
        let mut tracked = self.tracked_structures.borrow_mut();
        match tracked.iter_mut().find(|(k, _)| *k == prop_name) {
            Some(slot) => slot.1 = inner.clone(),
            None => tracked.push((prop_name, inner.clone())),
        }
        drop(tracked);
        self.put(
            prop_name,
            Value::Object(Rc::new(TrackedStructure {
                inner,
                owner: Rc::downgrade(self),
            })),
        );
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

    pub(crate) fn nested_values(self: &Rc<Self>) -> Option<Rc<Node>> {
        if let Some(c) = self.child(NESTED_VALUES) {
            return Some(c);
        }
        let o = build("OutputParameterValueCollection", Some(self))?;
        let v = Value::Object(o);
        let c = rc_of(&v)?;
        self.put(NESTED_VALUES, v);
        Some(c)
    }

    pub(crate) fn pop_item(&self) {
        self.items.borrow_mut().pop();
    }

    pub(crate) fn default_elem(&self) -> Option<&'static str> {
        self.spec.items.and_then(|i| i.default)
    }

    pub(crate) fn push_new(self: &Rc<Self>, key: &str) -> Option<Rc<Node>> {
        let o = build(key, Some(self))?;
        let v = Value::Object(o);
        let n = rc_of(&v)?;
        self.assign_iid(&n);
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

    pub(crate) fn source_schema(&self) -> Option<Rc<Node>> {
        self.child(AVAIL_SOURCE)?.child(SCHEMA_PROP)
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

const USER_ITEMS: &str = "DataCompositionUserSettingsItemCollection";
const SOURCE: &str = "DataCompositionAvailableSettingsSource";
const COMPOSER: &str = "КомпоновщикНастроекКомпоновкиДанных";
const LOADED: &str = "#loaded";
pub(crate) const SOURCE_PROP: &str = "#source";
const AVAIL_SOURCE: &str = "\u{0}available settings source";
const PARAM_VALUES: &str = "DataCompositionParameterValueCollection";
const AVAILABLE_FIELDS: &str = "DataCompositionAvailableFields";
const AVAILABLE_EMPTY: &str = "\u{0}available fields empty";
const NOT_INDEXED: &str = "bsl:IDS_RTE_NOTINDEXED";
pub(crate) const AVAILABLE_VALUES: &str = "\u{0}available values";
pub(crate) const AVAILABLE_UNREAD: &str = "\u{0}available values unread";
const NAMED_BASE: u32 = 0x4000_0000;
const VARIANTS: &str = "DataCompositionSettingsVariants";
const SCHEMA: &str = "DataCompositionSchema";
const FIND_VARIANT: MemberId = MemberId(NAMED_BASE - 1);
const FIND_NAMES: [&str; 2] = ["Найти", "Find"];
pub(crate) const VALUE_UNKNOWN: &str = "\u{0}value unknown";
pub(crate) const INITIAL_VALUE: &str = "\u{0}initial value";
const EMPTY_UNKNOWN: &str = "\u{0}empty value unknown";
pub(crate) const NESTED_VALUES: &str = "\u{0}nested parameter values";
pub(crate) const NESTED_RAW: &str = "\u{0}nested parameter raw values";
const WRONG_SOURCE: (&str, &str) = (
    "Неправильные параметры источника доступных настроек",
    "Wrong parameters of available settings source",
);
const PROPERTY_TYPE_MISMATCH: &str = "core85:IDS_PROPERTY_TYPE_MISMATCH";
const PARAM_NOT_FOUND: (&str, &str) = (
    "Параметр с указанным именем не найден",
    "Parameter with this name not found",
);
pub(crate) const SCHEMA_PROP: &str = "#schema";
const ADDRESS_PROP: &str = "#address";
const COMPOSER_ID: &str = "DataCompositionSettingsComposer";
const DIRTY_SETTINGS: &str = "#dirty_settings";
const DIRTY_USER: &str = "#dirty_user";
const DIRTY_FIXED: &str = "#dirty_fixed";
const DIRTY_SOURCE: &str = "#dirty_source";
const DIRTY_PARTS: [(&str, &str); 3] = [
    ("Settings", DIRTY_SETTINGS),
    ("UserSettings", DIRTY_USER),
    ("FixedSettings", DIRTY_FIXED),
];

fn refuse(why: &str) -> HostError {
    HostError::not_implemented(COMPOSER, why)
}

fn prop_names(t: TypeIdx, m: MemberId) -> (&'static str, &'static str) {
    let info = platform_catalog::catalog().type_info(t);
    usize::try_from(m.0)
        .ok()
        .and_then(|i| info.properties.get(i))
        .map_or(("", ""), |p| (p.name_ru.as_str(), p.name_en.as_str()))
}

pub(crate) fn construct_source(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let mut schema = arg_value(ex, args.first())?;
    if matches!(schema, Value::Undefined) {
        return Err(HostError::text(WRONG_SOURCE.0, WRONG_SOURCE.1).into());
    }
    let mut address = None;
    if let Value::String(s) = &schema
        && s.to_string_lossy().starts_with("e1cib/tempstorage/")
    {
        address = Some(schema.clone());
        schema = ex
            .call_global(
                "ПолучитьИзВременногоХранилища",
                &mut [Arg::Val(schema.clone())],
            )
            .map_err(CallError::Exc)?;
    }
    if !rc_of(&schema).is_some_and(|n| n.spec.id == "DataCompositionSchema") {
        return Err(HostError::not_implemented(
            "ИсточникДоступныхНастроекКомпоновкиДанных",
            "Новый: не схема компоновки данных",
        )
        .into());
    }
    let o = build(SOURCE, None).ok_or_else(|| HostError::not_implemented(SOURCE, "Новый"))?;
    let v = Value::Object(o);
    if let Some(n) = node_of(&v) {
        n.put(SCHEMA_PROP, schema);
        if let Some(a) = address {
            n.put(ADDRESS_PROP, a);
        }
    }
    Ok(v)
}

fn param_in(items: &[Value], name: &str) -> Option<Value> {
    let named = |name: &str| {
        let key = bsl_prim::fold_name(name);
        items
            .iter()
            .find(|it| {
                node_of(it)
                    .and_then(|n| n.get_prop("Parameter"))
                    .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                    .is_some_and(|p| bsl_prim::fold_name(&p) == key)
            })
            .cloned()
    };
    named(name).or_else(|| {
        APPEARANCE_EN
            .iter()
            .find(|(en, _)| en.eq_ignore_ascii_case(name))
            .and_then(|(_, ru)| named(ru))
    })
}

const APPEARANCE_EN: &[(&str, &str)] = &[
    ("TextColor", "ЦветТекста"),
    ("BackColor", "ЦветФона"),
    ("Font", "Шрифт"),
    ("Text", "Текст"),
    ("Visible", "Видимость"),
    ("Enabled", "Доступность"),
    ("ReadOnly", "ТолькоПросмотр"),
    ("Show", "Отображать"),
    ("Format", "Формат"),
    ("MarkIncomplete", "ОтметкаНезаполненного"),
    ("Picture", "Картинка"),
];

fn add_schema_params(ex: &mut Execution, settings: &Rc<Node>, source: &Value) {
    let Some(schema) = node_of(source).and_then(|s| s.child(SCHEMA_PROP)) else {
        return;
    };
    let Some(params) = schema.child("Parameters") else {
        return;
    };
    let mut empty = crate::avail::Empty::new(&schema, too_deep(&Value::Object(schema.clone())));
    let Some(items) = settings
        .child("DataParameters")
        .and_then(|values| values.child("Items"))
    else {
        return;
    };
    let old = items.items();
    let mut out = Vec::with_capacity(old.len());
    for p in params.items_rc() {
        let Some(Value::String(name)) = p.get_prop("Name") else {
            continue;
        };
        let name = name.to_string_lossy();
        if let Some(it) = param_in(&old, &name) {
            if matches!(p.get_prop("ValueListAllowed"), Some(Value::Bool(true)))
                && let Some(n) = node_of(&it)
                && n.get_prop(crate::xml::VALUE_RAW).is_none()
                && let Some(list) = as_list(n.get_prop("Value"))
            {
                n.put("Value", list);
            }
            out.push(it);
            continue;
        }
        let Some(o) = build("DataCompositionSettingsParameterValue", Some(&items)) else {
            continue;
        };
        let v = Value::Object(o);
        if let Some(n) = node_of(&v) {
            n.put("Parameter", crate::field::new_parameter(&name));
            let value = match p.get_prop("Value") {
                None | Some(Value::Undefined | Value::Null) => empty.of(ex, &p),
                v if matches!(p.get_prop("ValueListAllowed"), Some(Value::Bool(true))) => {
                    as_list(v.clone()).or(v)
                }
                v => v,
            };
            let known = value.is_some();
            let value = value.unwrap_or(Value::Undefined);
            let initial = match bsl_stdlib::value_list_items(&value) {
                Some(items) => bsl_stdlib::new_value_list(items),
                None => value.clone(),
            };
            n.put("Value", value);
            n.put(INITIAL_VALUE, initial);
            if !known {
                n.put(EMPTY_UNKNOWN, Value::Bool(true));
            }
        }
        out.push(v);
    }
    for it in old {
        if !out.iter().any(|o| same(o, &it)) {
            out.push(it);
        }
    }
    *items.items.borrow_mut() = out;
}

pub(crate) fn empty_unknown(item: &Value) -> bool {
    node_of(item).is_some_and(|n| n.get_prop(EMPTY_UNKNOWN).is_some())
}

pub(crate) fn as_list(value: Option<Value>) -> Option<Value> {
    match value {
        None | Some(Value::Undefined | Value::Null) => Some(bsl_stdlib::new_value_list(Vec::new())),
        Some(v) if bsl_stdlib::value_list_items(&v).is_some() => None,
        Some(v) => Some(bsl_stdlib::new_value_list(vec![(v, String::new(), false)])),
    }
}

const MAX_NODE_DEPTH: usize = 1024;

pub(crate) fn too_deep(root: &Value) -> bool {
    let Some(root) = rc_of(root) else {
        return false;
    };
    let mut rest = vec![(root, 0)];
    while let Some((n, depth)) = rest.pop() {
        if depth > MAX_NODE_DEPTH {
            return true;
        }
        for v in n.items.borrow().iter() {
            rest.extend(rc_of(v).map(|c| (c, depth + 1)));
        }
        for (name, v) in n.props.borrow().iter() {
            if *name != AVAIL_SOURCE {
                rest.extend(rc_of(v).map(|c| (c, depth + 1)));
            }
        }
    }
    false
}

pub(crate) fn without_fields_off(
    ex: &mut Execution,
    schema: &Value,
    settings: Value,
) -> CallResult<Value> {
    let (Some(schema), Some(own)) = (rc_of(schema), rc_of(&settings)) else {
        return Ok(settings);
    };
    let copy = own.deep_copy(None);
    if restore::restore(ex, &copy, &schema, restore::Mode::Remove)?.changed {
        return Ok(Value::Object(copy));
    }
    Ok(settings)
}

pub(crate) fn has_source(settings: &Value) -> bool {
    node_of(settings).is_some_and(|n| n.get_prop(AVAIL_SOURCE).is_some())
}

pub(crate) fn is_initial(value: &Value, initial: &Value) -> bool {
    match (
        bsl_stdlib::value_list_items(value),
        bsl_stdlib::value_list_items(initial),
    ) {
        (Some(a), Some(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(&b)
                    .all(|((v, p, c), (w, q, d))| bsl_vm::ops::equal(v, w) && p == q && c == d)
        }
        _ => bsl_vm::ops::equal(value, initial),
    }
}

fn user_id(n: &Node) -> Option<String> {
    match n.get_prop("UserSettingID") {
        Some(Value::String(s)) => Some(s.to_string_lossy()).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn is_used(n: &Node) -> bool {
    !matches!(n.get_prop("Use"), Some(Value::Bool(false)))
}

pub(crate) fn user_setting_sources(settings: &Node) -> Vec<Rc<Node>> {
    let mut out = Vec::new();
    if let Some(coll) = settings
        .child("DataParameters")
        .and_then(|c| c.child("Items"))
    {
        param_sources(&coll, &mut out);
    }
    if let Some(c) = settings.child("Selection").filter(|c| user_id(c).is_some()) {
        out.push(c);
    }
    if let Some(filter) = settings.child("Filter") {
        if let Some(coll) = filter.child("Items") {
            filter_sources(&coll, &mut out);
        }
        if user_id(&filter).is_some() {
            out.push(filter);
        }
    }
    if let Some(c) = settings.child("Order").filter(|c| user_id(c).is_some()) {
        out.push(c);
    }
    if let Some(ca) = settings.child("ConditionalAppearance") {
        if let Some(coll) = ca.child("Items") {
            out.extend(coll.items_rc().into_iter().filter(|n| {
                n.spec.id == "DataCompositionConditionalAppearanceItem" && user_id(n).is_some()
            }));
        }
        if user_id(&ca).is_some() {
            out.push(ca);
        }
    }
    if let Some(coll) = settings
        .child("OutputParameters")
        .and_then(|c| c.child("Items"))
    {
        param_sources(&coll, &mut out);
    }
    if let Some(structure) = settings.child("Structure") {
        structure_collection_sources(&structure, &mut out);
    }
    out
}

pub(crate) fn unique_user_setting_sources(settings: &Node) -> Vec<Rc<Node>> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for s in user_setting_sources(settings) {
        if let Some(id) = user_id(&s) {
            let key = bsl_prim::fold_name(&id);
            if !seen.contains(&key) {
                seen.push(key);
                out.push(s);
            }
        }
    }
    out
}

fn param_sources(coll: &Rc<Node>, out: &mut Vec<Rc<Node>>) {
    for it in coll.items_rc() {
        if matches!(
            it.spec.key,
            "DataCompositionSettingsParameterValue" | "OutputParameterValue"
        ) && user_id(&it).is_some()
        {
            out.push(it.clone());
        }
        if let Some(nested) = it.child(NESTED_VALUES) {
            param_sources(&nested, out);
        }
    }
}

fn filter_sources(coll: &Rc<Node>, out: &mut Vec<Rc<Node>>) {
    for it in coll.items_rc() {
        if matches!(
            it.spec.id,
            "DataCompositionFilterItem" | "DataCompositionFilterItemGroup"
        ) && user_id(&it).is_some()
        {
            out.push(it.clone());
        }
        if it.spec.id == "DataCompositionFilterItemGroup"
            && (user_id(&it).is_some() || is_used(&it))
            && let Some(items) = it.child("Items")
        {
            filter_sources(&items, out);
        }
    }
}

fn structure_collection_sources(coll: &Rc<Node>, out: &mut Vec<Rc<Node>>) {
    if user_id(coll).is_some() {
        out.push(coll.clone());
    }
    for it in coll.items_rc() {
        let has_id = user_id(&it).is_some();
        if matches!(
            it.spec.id,
            "DataCompositionGroup"
                | "DataCompositionTableGroup"
                | "DataCompositionChartGroup"
                | "DataCompositionTable"
                | "DataCompositionChart"
        ) && has_id
        {
            out.push(it.clone());
        }
        if !has_id && !is_used(&it) {
            continue;
        }
        if let Some(c) = it.child("Selection").filter(|c| user_id(c).is_some()) {
            out.push(c);
        }
        if matches!(
            it.spec.id,
            "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup"
        ) {
            if let Some(filter) = it.child("Filter") {
                if let Some(items) = filter.child("Items") {
                    filter_sources(&items, out);
                }
                if user_id(&filter).is_some() {
                    out.push(filter);
                }
            }
            if let Some(c) = it.child("Order").filter(|c| user_id(c).is_some()) {
                out.push(c);
            }
        }
        if let Some(ca) = it.child("ConditionalAppearance") {
            if let Some(items) = ca.child("Items") {
                out.extend(items.items_rc().into_iter().filter(|n| {
                    n.spec.id == "DataCompositionConditionalAppearanceItem" && user_id(n).is_some()
                }));
            }
            if user_id(&ca).is_some() {
                out.push(ca);
            }
        }
        if let Some(op) = it.child("OutputParameters").and_then(|c| c.child("Items")) {
            param_sources(&op, out);
        }
        match it.spec.id {
            "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup" => {
                if let Some(sub) = it.child("Structure") {
                    structure_collection_sources(&sub, out);
                }
            }
            "DataCompositionTable" => {
                for prop in ["Rows", "Columns"] {
                    if let Some(sub) = it.child(prop) {
                        structure_collection_sources(&sub, out);
                    }
                }
            }
            "DataCompositionChart" => {
                for prop in ["Points", "Series"] {
                    if let Some(sub) = it.child(prop) {
                        structure_collection_sources(&sub, out);
                    }
                }
            }
            _ => {}
        }
    }
}

fn with_user_setting_id(n: &Rc<Node>, out: &mut Vec<Rc<Node>>) {
    let has_id = user_id(n).is_some();
    if has_id {
        out.push(n.clone());
    }
    if !has_id
        && !is_used(n)
        && matches!(
            n.spec.id,
            "DataCompositionGroup"
                | "DataCompositionTableGroup"
                | "DataCompositionChartGroup"
                | "DataCompositionTable"
                | "DataCompositionChart"
                | "DataCompositionFilterItemGroup"
        )
    {
        return;
    }
    let children: Vec<Rc<Node>> = n
        .props
        .borrow()
        .iter()
        .filter(|(name, _)| *name != AVAIL_SOURCE)
        .filter_map(|(_, v)| rc_of(v))
        .chain(n.items_rc())
        .collect();
    for c in &children {
        with_user_setting_id(c, out);
    }
}

fn nested_with_id(n: &Rc<Node>, id: &str, out: &mut Vec<Rc<Node>>) {
    let Some(items) = n.child("Items") else {
        return;
    };
    for it in items.items_rc() {
        if user_id(&it).as_deref() == Some(id) {
            out.push(it.clone());
        }
        nested_with_id(&it, id, out);
    }
}

fn main_with_id(n: &Rc<Node>, key: &str, schema: Option<&Node>, out: &mut Vec<Rc<Node>>) {
    let id = user_id(n);
    if n.spec.key == "DataCompositionSettingsParameterValue"
        && let Some(name) = n
            .get_prop("Parameter")
            .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
        && let Some(schema) = schema
        && crate::avail::hidden_param(schema, &name)
    {
        return;
    }
    if id.as_deref().is_some_and(|i| bsl_prim::fold_name(i) == key) {
        out.push(n.clone());
    }
    let (parts, skipped): (&[&str], bool) = match n.spec.id {
        "DataCompositionSettings" => (
            &[
                "DataParameters",
                "Selection",
                "Filter",
                "Order",
                "ConditionalAppearance",
                "OutputParameters",
                "Structure",
            ],
            false,
        ),
        "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup" => (
            &[
                "Selection",
                "Filter",
                "Order",
                "ConditionalAppearance",
                "OutputParameters",
                "Structure",
            ],
            true,
        ),
        "DataCompositionTable" => (
            &[
                "Selection",
                "ConditionalAppearance",
                "OutputParameters",
                "Rows",
                "Columns",
            ],
            true,
        ),
        "DataCompositionChart" => (
            &[
                "Selection",
                "ConditionalAppearance",
                "OutputParameters",
                "Points",
                "Series",
            ],
            true,
        ),
        "DataCompositionFilterItemGroup" => (&["Items"], true),
        "DataCompositionConditionalAppearanceItem" => (&[], false),
        _ => (&["Items", NESTED_VALUES], false),
    };
    if skipped && id.is_none() && !is_used(n) {
        return;
    }
    for part in parts {
        if let Some(c) = n.child(part) {
            main_with_id(&c, key, schema, out);
        }
    }
    for it in n.items_rc() {
        main_with_id(&it, key, schema, out);
    }
}

fn user_settings(settings: &Rc<Node>, composer: &Rc<Node>) -> CallResult<Rc<Node>> {
    let all_sources = user_setting_sources(settings);
    let mut all = Vec::new();
    with_user_setting_id(settings, &mut all);
    if let Some(other) = all
        .iter()
        .find(|n| !all_sources.iter().any(|s| Rc::ptr_eq(s, n)))
    {
        return Err(refuse(&format!(
            "ЗагрузитьНастройки: пользовательская настройка {}",
            type_name(other.ty)
        ))
        .into());
    }
    let schema = composer
        .get_prop(SOURCE_PROP)
        .and_then(|v| rc_of(&v))
        .and_then(|src| src.child(SCHEMA_PROP));
    let hidden = |n: &Node| {
        n.spec.key == "DataCompositionSettingsParameterValue"
            && n.get_prop("Parameter")
                .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                .zip(schema.as_ref())
                .is_some_and(|(name, schema)| crate::avail::hidden_param(schema, &name))
    };
    let mut sources = unique_user_setting_sources(settings);
    sources.retain(|s| !hidden(s));
    let user = build("DataCompositionUserSettings", Some(composer))
        .and_then(|o| rc_of_obj(&o))
        .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
    *user.main.borrow_mut() = Some(settings.clone());
    let coll = user
        .child("Items")
        .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
    let auto = catalog_type("DataCompositionSettingsItemViewMode")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, "Auto"))
        .unwrap_or(Value::Undefined);
    for s in &sources {
        let copy = match s.spec.key {
            "DataCompositionChart" => {
                let item = build("DataCompositionChart", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                item.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                if let Some(u) = s.get_prop("Use") {
                    item.put("Use", u);
                }
                item
            }
            "DataCompositionTable" => {
                let item = build("DataCompositionTable", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                item.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                if let Some(u) = s.get_prop("Use") {
                    item.put("Use", u);
                }
                item
            }
            "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup" => {
                let group = build("DataCompositionGroup", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                group.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                if let Some(u) = s.get_prop("Use") {
                    group.put("Use", u);
                }
                group
            }
            "DataCompositionSettingsParameterValue" | "OutputParameterValue" => {
                let item = build("DataCompositionSettingsParameterValue", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                item.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                if let Some(u) = s.get_prop("Use") {
                    item.put("Use", u);
                }
                if let Some(p) = s.get_prop("Parameter") {
                    let param = if s.spec.key == "OutputParameterValue"
                        && let Some(name) = crate::field::path_of(&p, crate::field::Kind::Parameter)
                        && let Some(en) = spec::output_param_en(&name)
                    {
                        crate::field::new_parameter(en)
                    } else {
                        p
                    };
                    item.put("Parameter", param);
                }
                if let Some(v) = s.get_prop("Value") {
                    item.put("Value", v);
                }
                if let Some(unknown) = s.get_prop(VALUE_UNKNOWN) {
                    item.put(VALUE_UNKNOWN, unknown);
                }
                if let Some(raw) = s.get_prop(crate::xml::VALUE_RAW) {
                    item.put(crate::xml::VALUE_RAW, raw);
                }
                item
            }
            "DataCompositionFilterItemGroup" => {
                let item = build("DataCompositionFilterItemGroup", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                item.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                if let Some(u) = s.get_prop("Use") {
                    item.put("Use", u);
                }
                item
            }
            "DataCompositionConditionalAppearanceItem" => {
                let item = build("DataCompositionConditionalAppearanceItem", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                item.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                if let Some(u) = s.get_prop("Use") {
                    item.put("Use", u);
                }
                if let Some(a) = s.child("Appearance") {
                    item.put("Appearance", Value::Object(a.deep_copy(Some(&item))));
                }
                item
            }
            "DataCompositionSettingStructureItemCollection"
            | "DataCompositionTableStructureItemCollection"
            | "DataCompositionChartStructureItemCollection" => {
                let copy = build("DataCompositionSettingStructureItemCollection", Some(&coll))
                    .and_then(|o| rc_of_obj(&o))
                    .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
                copy.put(
                    "UserSettingID",
                    s.get_prop("UserSettingID").unwrap_or(Value::Undefined),
                );
                flat_groups(s, &copy)?;
                copy
            }
            _ => s.deep_copy(Some(&coll)),
        };
        if is_content(&copy)
            && let Some(items) = copy.child("Items")
        {
            items.items.borrow_mut().retain(|v| !stays(v));
        }
        copy.user.set(true);
        if copy.spec_prop("ViewMode").is_some() {
            copy.put("ViewMode", auto.clone());
        }
        coll.items.borrow_mut().push(Value::Object(copy));
    }
    Ok(user)
}

fn is_group(n: &Node) -> bool {
    matches!(
        n.spec.id,
        "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup"
    )
}

fn group_fields(g: &Node) -> Vec<Rc<Node>> {
    g.child("GroupFields")
        .and_then(|f| f.child("Items"))
        .map(|c| c.items_rc())
        .unwrap_or_default()
}

fn state_of(n: &Node) -> &'static str {
    n.get_prop("State")
        .and_then(|v| bsl_stdlib::enums::as_enum_value(&v).map(|e| e.name_en()))
        .unwrap_or("Enabled")
}

fn is_deleted(n: &Node) -> bool {
    state_of(n) == "DeletedByUser"
}

fn chain_group(coll: &Rc<Node>) -> Option<Rc<Node>> {
    let items = coll.items_rc();
    let [one] = items.as_slice() else {
        return None;
    };
    let nested = one
        .child("Structure")
        .is_some_and(|c| user_id(&c).is_some());
    (is_group(one)
        && is_used(one)
        && user_id(one).is_none()
        && !nested
        && group_fields(one).iter().any(|f| is_used(f)))
    .then(|| one.clone())
}

fn chain_groups(from: &Rc<Node>) -> Vec<Rc<Node>> {
    let mut out = Vec::new();
    let mut next = chain_group(from);
    while let Some(g) = next {
        next = g.child("Structure").and_then(|c| chain_group(&c));
        if !is_deleted(&g) {
            out.push(g);
        }
    }
    out
}

fn flat_groups(from: &Rc<Node>, to: &Rc<Node>) -> CallResult<()> {
    for it in chain_groups(from) {
        let group = build("DataCompositionGroup", Some(to))
            .and_then(|o| rc_of_obj(&o))
            .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
        for prop in ["Name", "ViewMode", "State"] {
            if let Some(v) = it.get_prop(prop) {
                group.put(prop, v);
            }
        }
        for part in ["Selection", "Filter", "Order", "ConditionalAppearance"] {
            if let (Some(src), Some(dst)) = (it.child(part), group.child(part))
                && user_id(&src).is_some()
                && let Some(id) = src.get_prop("UserSettingID")
            {
                dst.put("UserSettingID", id);
            }
        }
        if let Some(dst) = group.child("GroupFields").and_then(|g| g.child("Items")) {
            for f in group_fields(&it) {
                let c = f.deep_copy(Some(&dst));
                dst.items.borrow_mut().push(Value::Object(c));
            }
        }
        to.items.borrow_mut().push(Value::Object(group));
    }
    Ok(())
}

pub(crate) fn without_deleted_groups(settings: &Value) -> Value {
    fn parts(n: &Node) -> impl Iterator<Item = Rc<Node>> + '_ {
        ["Structure", "Rows", "Columns", "Points", "Series"]
            .into_iter()
            .filter_map(|p| n.child(p))
    }
    fn any(coll: &Node) -> bool {
        coll.items_rc()
            .iter()
            .any(|it| state_of(it) != "Enabled" || parts(it).any(|c| any(&c)))
    }
    fn lift(coll: &Rc<Node>) {
        for it in coll.items_rc() {
            for c in parts(&it) {
                lift(&c);
            }
        }
        let items = std::mem::take(&mut *coll.items.borrow_mut());
        for v in items {
            match rc_of(&v).filter(|n| state_of(n) != "Enabled") {
                Some(n) => {
                    if let Some(inner) = n.child("Structure") {
                        move_items(&inner, coll);
                    }
                }
                None => coll.items.borrow_mut().push(v),
            }
        }
    }
    let Some(root) = rc_of(settings).and_then(|n| n.child("Structure")) else {
        return settings.clone();
    };
    if !any(&root) {
        return settings.clone();
    }
    let Some(copy) = rc_of(settings).map(|n| n.deep_copy(None)) else {
        return settings.clone();
    };
    if let Some(root) = copy.child("Structure") {
        lift(&root);
    }
    Value::Object(copy)
}

pub fn apply_user_settings_xml(ex: &mut Execution, composer: &Value, xml: &str) -> CallResult<()> {
    let user = ex.get_member(composer, "ПользовательскиеНастройки")?;
    let Some(user) = user.as_object().and_then(rc_of_obj) else {
        return Err(refuse("ПользовательскиеНастройки").into());
    };
    let items = user
        .child("Items")
        .map(|c| c.items_rc())
        .unwrap_or_default();
    let given = crate::xml::user_settings_from_xml(ex, xml.as_bytes())?;
    if let Some(extra) = rc_of(&given)
        .filter(|_| xml.contains("additionalProperties"))
        .and_then(|n| n.prop_value("AdditionalProperties"))
    {
        user.set_tracked_structure("AdditionalProperties", extra);
    }
    let given = rc_of(&given)
        .and_then(|n| n.child("Items"))
        .map(|c| c.items_rc())
        .unwrap_or_default();
    for u in crate::xml::user_items(ex, xml)? {
        let Some(t) = items
            .iter()
            .find(|t| user_id(t).as_deref() == Some(u.id.as_str()))
        else {
            return Err(refuse(&format!(
                "пользовательская настройка {} ({}) клиента",
                u.id, u.kind
            ))
            .into());
        };
        if t.spec_prop("Use").is_some() {
            t.put("Use", Value::Bool(u.used));
        }
        match t.spec.id {
            "DataCompositionSettingsParameterValue" => {
                if let Some(v) = u.value {
                    t.put("Value", v);
                }
            }
            "DataCompositionFilterItem" => {
                if let Some(c) = &u.comparison
                    && let Some(v) = catalog_type("DataCompositionComparisonType")
                        .and_then(|ty| bsl_stdlib::enums::enum_value(ty, c))
                {
                    t.put("ComparisonType", v);
                }
                let mut rights = u.rights;
                match rights.len() {
                    0 => {}
                    1 => t.put("RightValue", rights.remove(0)),
                    _ => {
                        let list = rights
                            .into_iter()
                            .map(|v| (v, String::new(), false))
                            .collect();
                        t.put("RightValue", bsl_stdlib::new_value_list(list));
                    }
                }
            }
            _ => {
                if let Some(g) = given
                    .iter()
                    .find(|g| user_id(g).as_deref() == Some(u.id.as_str()))
                {
                    take_content(t, g);
                }
            }
        }
    }
    Ok(())
}

pub fn is_settings(v: &Value) -> bool {
    rc_of(v).is_some_and(|n| n.spec.id == "DataCompositionSettings")
}

pub fn restore_variant_settings(
    ex: &mut Execution,
    composer: &Value,
    settings: &Value,
) -> CallResult<Value> {
    let Some(comp) = rc_of(composer).filter(|n| n.spec.id == "DataCompositionSettingsComposer")
    else {
        return Ok(settings.clone());
    };
    let Some(s) = rc_of(settings).filter(|n| n.spec.id == "DataCompositionSettings") else {
        return Ok(settings.clone());
    };
    let Some(schema) = comp
        .get_prop(SOURCE_PROP)
        .and_then(|v| rc_of(&v))
        .and_then(|src| src.child(SCHEMA_PROP))
    else {
        return Ok(settings.clone());
    };
    let copy = s.deep_copy(None);
    restore::restore(ex, &copy, &schema, restore::Mode::Remove)?;
    Ok(Value::Object(copy))
}

pub fn is_user_settings(v: &Value) -> bool {
    rc_of(v).is_some_and(|n| n.spec.id == "DataCompositionUserSettings")
}

pub fn clear_user_settings(composer: &Value) {
    if let Some(n) = rc_of(composer).filter(|n| n.spec.id == "DataCompositionSettingsComposer") {
        n.put("UserSettings", Value::Undefined);
    }
}

pub fn clear_fixed_settings(composer: &Value) {
    if let Some(n) = rc_of(composer).filter(|n| n.spec.id == "DataCompositionSettingsComposer")
        && let Some(empty) = build("DataCompositionSettings", Some(&n))
    {
        n.put("FixedSettings", Value::Object(empty));
    }
}

pub fn composer_notifications(composer: &Value) -> u32 {
    node_of(composer)
        .filter(|n| n.spec.id == "DataCompositionSettingsComposer")
        .map_or(0, |n| n.notifications.get())
}

pub fn new_data_set_fields() -> Value {
    build("DataCompositionSchemaDataSetFields", None).map_or(Value::Undefined, Value::Object)
}

pub fn data_set_fields_notifications(fields: &Value) -> u32 {
    node_of(fields).map_or(0, |n| n.notifications.get())
}

pub fn data_set_fields_matter(fields: &Value) -> bool {
    let Some(n) = node_of(fields) else {
        return false;
    };
    let items: Vec<Rc<Node>> = n.items.borrow().iter().filter_map(rc_of).collect();
    items.iter().any(|f| {
        let named = matches!(f.get_prop("Field"), Some(Value::String(s)) if !s.to_string_lossy().is_empty());
        let restricted = ["UseRestriction", "AttributeUseRestriction"].iter().any(|r| {
            f.child(r).is_some_and(|r| {
                ["Field", "Condition", "Group", "Order"]
                    .iter()
                    .any(|p| matches!(r.get_prop(p), Some(Value::Bool(true))))
            })
        });
        named || restricted
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComposerChanges {
    pub settings: bool,
    pub user_settings: bool,
    pub fixed_settings: bool,
    pub source: Option<Option<String>>,
    pub user_settings_empty: bool,
}

pub fn composer_changes(composer: &Value) -> Option<ComposerChanges> {
    let n = node_of(composer).filter(|n| n.spec.id == COMPOSER_ID)?;
    let flag = |f: &str| matches!(n.get_prop(f), Some(Value::Bool(true)));
    let source = flag(DIRTY_SOURCE).then(|| {
        n.get_prop(SOURCE_PROP)
            .and_then(|s| rc_of(&s))
            .and_then(|s| s.get_prop(ADDRESS_PROP))
            .and_then(|a| match a {
                Value::String(s) => Some(s.to_string_lossy()),
                _ => None,
            })
    });
    Some(ComposerChanges {
        settings: flag(DIRTY_SETTINGS),
        user_settings: flag(DIRTY_USER),
        fixed_settings: flag(DIRTY_FIXED),
        source,
        user_settings_empty: matches!(n.get_prop("UserSettings"), None | Some(Value::Undefined)),
    })
}

pub fn reset_composer_changes(composer: &Value) {
    if let Some(n) = node_of(composer).filter(|n| n.spec.id == COMPOSER_ID) {
        for f in [DIRTY_SETTINGS, DIRTY_USER, DIRTY_FIXED, DIRTY_SOURCE] {
            n.props.borrow_mut().retain(|(k, _)| *k != f);
        }
    }
}

pub fn reset_composer_notifications(composer: &Value) {
    set_composer_notifications(composer, 0);
}

pub fn set_composer_notifications(composer: &Value, count: u32) {
    if let Some(n) = node_of(composer).filter(|n| n.spec.id == "DataCompositionSettingsComposer") {
        n.notifications.set(count);
    }
}

impl Node {
    pub(crate) fn is_user(&self) -> bool {
        self.user.get()
    }

    pub(crate) fn set_user(&self, v: bool) {
        self.user.set(v);
    }
}

fn holds_user_id(v: &Value) -> bool {
    rc_of(v).is_some_and(|n| {
        user_id(&n).is_some()
            || n.child("Items")
                .is_some_and(|c| c.items.borrow().iter().any(holds_user_id))
    })
}

fn has_content(user: &Rc<Node>) -> bool {
    user.child("Items")
        .is_some_and(|c| !c.items.borrow().is_empty())
        || user
            .get_prop("AdditionalProperties")
            .and_then(|v| bsl_stdlib::structure_fields(&v))
            .is_some_and(|f| !f.is_empty())
}

fn is_presented(n: &Node) -> bool {
    match n.get_prop("Presentation") {
        None | Some(Value::Undefined) => false,
        Some(Value::String(p)) => !p.is_empty(),
        Some(_) => true,
    }
}

fn is_hidden(n: &Node) -> bool {
    n.get_prop("ViewMode").is_some_and(|v| {
        bsl_stdlib::enums::as_enum_value(&v).is_some_and(|e| e.name_en() == "Inaccessible")
    })
}

fn stays(v: &Value) -> bool {
    holds_user_id(v) || rc_of(v).is_some_and(|n| is_hidden(&n))
}

fn is_content(n: &Node) -> bool {
    matches!(
        n.spec.id,
        "DataCompositionFilter"
            | "DataCompositionOrder"
            | "DataCompositionSelectedFields"
            | "DataCompositionConditionalAppearance"
    )
}

fn content_of(n: &Rc<Node>) -> Rc<Node> {
    n.child("Items").unwrap_or_else(|| n.clone())
}

fn take_content(t: &Rc<Node>, u: &Rc<Node>) {
    if t.spec.id == "DataCompositionConditionalAppearanceItem" && t.spec.id == u.spec.id {
        if let Some(a) = u.child("Appearance") {
            t.put("Appearance", Value::Object(a.deep_copy(Some(t))));
        }
        return;
    }
    if !(is_content(t) || t.spec.id == "DataCompositionSettingStructureItemCollection")
        || t.spec.id != u.spec.id
    {
        return;
    }
    let (to, from) = (content_of(t), content_of(u));
    let beside: Vec<String> = match t.parent.borrow().upgrade() {
        Some(set) if t.spec.id == "DataCompositionConditionalAppearance" => set
            .items_rc()
            .iter()
            .filter_map(|n| user_id(n))
            .map(|id| bsl_prim::fold_name(&id))
            .collect(),
        _ => Vec::new(),
    };
    let copies: Vec<Value> = from
        .items_rc()
        .iter()
        .filter(|it| !user_id(it).is_some_and(|id| beside.contains(&bsl_prim::fold_name(&id))))
        .map(|it| Value::Object(it.deep_copy(Some(&to))))
        .collect();
    *to.items.borrow_mut() = copies;
}

fn clear_user_ids(n: &Rc<Node>) {
    if n.spec_prop("UserSettingID").is_some() {
        n.put("UserSettingID", Value::from(""));
    }
    if n.spec_prop("UserSettingPresentation").is_some() {
        n.put("UserSettingPresentation", Value::from(""));
    }
    if is_hidden(n)
        && let Some(quick) = catalog_type("DataCompositionSettingsItemViewMode")
            .and_then(|t| bsl_stdlib::enums::enum_value(t, "QuickAccess"))
    {
        n.put("ViewMode", quick);
    }
    if let Some(items) = n.child("Items") {
        for it in items.items_rc() {
            clear_user_ids(&it);
        }
    }
}

fn take_user_content(t: &Rc<Node>, u: &Rc<Node>) {
    let (Some(to), Some(from)) = (t.child("Items"), u.child("Items")) else {
        return;
    };
    to.items.borrow_mut().retain(stays);
    let kept = to.items_rc();
    let own: Vec<String> = kept
        .iter()
        .filter_map(|n| user_id(n))
        .map(|id| bsl_prim::fold_name(&id))
        .collect();
    let hidden = t.spec.id != "DataCompositionFilter" && kept.iter().any(|n| is_hidden(n));
    let twice = |n: &Rc<Node>| {
        (hidden && is_hidden(n))
            || (t.spec.id == "DataCompositionConditionalAppearance"
                && user_id(n).is_some_and(|id| own.contains(&bsl_prim::fold_name(&id))))
    };
    let mut given = Vec::new();
    for it in from.items_rc() {
        if twice(&it) {
            continue;
        }
        let c = it.deep_copy(Some(&to));
        clear_user_ids(&c);
        given.push(Value::Object(c));
    }
    let mut items = to.items.borrow_mut();
    if t.spec.id == "DataCompositionOrder" {
        given.append(&mut items);
        *items = given;
    } else {
        items.append(&mut given);
    }
}

fn group_key(g: &Node) -> CallResult<Option<Vec<String>>> {
    let fields = group_fields(g);
    let used = fields.iter().filter(|f| is_used(f)).count();
    if used == 0 {
        return Ok(None);
    }
    fields
        .iter()
        .map(|f| {
            f.get_prop("Field")
                .and_then(|v| crate::field::path_of(&v, crate::field::Kind::Field))
                .map(|p| bsl_prim::fold_name(&p))
                .ok_or_else(|| changed_structure("элемент группировки не поле").into())
        })
        .collect::<CallResult<Vec<_>>>()
        .map(|mut key| {
            key.sort();
            Some(key)
        })
}

fn changed_structure(why: &str) -> HostError {
    refuse(&format!(
        "ПолучитьНастройки: группировки изменены в пользовательских настройках, {why}"
    ))
}

fn move_items(from: &Rc<Node>, to: &Rc<Node>) {
    let items = std::mem::take(&mut *from.items.borrow_mut());
    for v in items {
        if let Some(n) = rc_of(&v) {
            *n.parent.borrow_mut() = Rc::downgrade(to);
        }
        to.items.borrow_mut().push(v);
    }
}

fn same_fields(a: &Rc<Node>, b: &Rc<Node>) -> bool {
    let path = |f: &Rc<Node>| {
        f.get_prop("Field")
            .and_then(|v| crate::field::path_of(&v, crate::field::Kind::Field))
            .map(|p| bsl_prim::fold_name(&p))
    };
    let (a, b) = (group_fields(a), group_fields(b));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(x, y)| path(x) == path(y) && is_used(x) == is_used(y))
}

fn same_grouping(a: &Node, b: &Node) -> bool {
    let bound = |f: &Node, p: &str| match f.get_prop(p) {
        None | Some(Value::Undefined) => Some(bsl_prim::BslDate::EMPTY),
        Some(Value::Date(d)) => Some(d),
        Some(_) => None,
    };
    let kind = |f: &Node, p: &str| {
        f.get_prop(p)
            .and_then(|v| bsl_stdlib::enums::as_enum_value(&v).map(|e| e.name_en()))
    };
    let (x, y) = (group_fields(a), group_fields(b));
    x.iter().zip(&y).all(|(x, y)| {
        ["GroupType", "AdditionType"]
            .iter()
            .all(|p| kind(x, p) == kind(y, p))
            && ["BeginOfPeriod", "EndOfPeriod"]
                .iter()
                .all(|p| bound(x, p).is_some() && bound(x, p) == bound(y, p))
    })
}

fn same_groups(a: &[Rc<Node>], b: &[Rc<Node>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_fields(x, y))
}

fn has_deleted_groups(from: &Rc<Node>) -> bool {
    let mut next = chain_group(from);
    while let Some(g) = next {
        if is_deleted(&g) {
            return true;
        }
        next = g.child("Structure").and_then(|c| chain_group(&c));
    }
    false
}

fn changed_groups(t: &Rc<Node>, u: &Rc<Node>) -> CallResult<Option<Vec<Rc<Node>>>> {
    let made = build("DataCompositionSettingStructureItemCollection", None)
        .and_then(|o| rc_of_obj(&o))
        .ok_or_else(|| refuse("ПользовательскиеНастройки"))?;
    flat_groups(t, &made)?;
    let now: Vec<_> = content_of(u)
        .items_rc()
        .into_iter()
        .filter(|g| !group_fields(g).is_empty())
        .collect();
    let was = made.items_rc();
    let same = same_groups(&was, &now)
        && was
            .iter()
            .zip(&now)
            .all(|(a, b)| same_grouping(a, b) && state_of(a) == state_of(b))
        && !has_deleted_groups(t);
    Ok((!same).then_some(now))
}

fn group_for(g: &Rc<Node>, of: &Rc<Node>) -> CallResult<Rc<Node>> {
    let id = match of.spec.id {
        "DataCompositionTableStructureItemCollection" => "DataCompositionTableGroup",
        "DataCompositionChartStructureItemCollection" => "DataCompositionChartGroup",
        _ => "DataCompositionGroup",
    };
    let make = |id: &'static str, parent: &Rc<Node>| {
        build(id, Some(parent))
            .and_then(|o| rc_of_obj(&o))
            .ok_or_else(|| changed_structure("группировка"))
    };
    let group = make(id, of)?;
    take_group_fields(&group, g);
    group.put("State", item_state(state_of(g))?);
    for (part, auto) in [
        ("Order", "DataCompositionAutoOrderItem"),
        ("Selection", "DataCompositionAutoSelectedField"),
    ] {
        if let Some(items) = group.child(part).and_then(|p| p.child("Items")) {
            let it = make(auto, &items)?;
            items.items.borrow_mut().push(Value::Object(it));
        }
    }
    Ok(group)
}

fn item_state(en: &str) -> CallResult<Value> {
    Ok(catalog_type("DataCompositionSettingsItemState")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, en))
        .ok_or_else(|| changed_structure("состояние"))?)
}

fn take_group_fields(to: &Rc<Node>, from: &Rc<Node>) {
    let Some(items) = to.child("GroupFields").and_then(|f| f.child("Items")) else {
        return;
    };
    let fields = group_fields(from)
        .into_iter()
        .map(|f| {
            let c = f.deep_copy(Some(&items));
            c.set_user(false);
            Value::Object(c)
        })
        .collect();
    *items.items.borrow_mut() = fields;
}

fn take_user_structure(t: &Rc<Node>, now: &[Rc<Node>]) -> CallResult<()> {
    let mut left = chain_groups(t);
    let mut level = t.clone();
    for g in now {
        if !is_group(g) {
            return Err(changed_structure("элемент не группировка").into());
        }
        let Some(key) = group_key(g)? else {
            continue;
        };
        let mut at = level.clone();
        let mut found = None;
        while let Some(one) = chain_group(&at) {
            if group_key(&one)?.as_ref() == Some(&key) {
                found = Some((at, one));
                break;
            }
            let Some(inner) = one.child("Structure") else {
                break;
            };
            at = inner;
        }
        let group = match found {
            Some((at, one)) => {
                left.retain(|n| !Rc::ptr_eq(n, &one));
                at.items.borrow_mut().clear();
                if let Some(inner) = one.child("Structure") {
                    move_items(&inner, &at);
                }
                take_group_fields(&one, g);
                one.put("State", item_state(state_of(g))?);
                one
            }
            None => group_for(g, &level)?,
        };
        let inner = group
            .child("Structure")
            .ok_or_else(|| changed_structure("группировка без структуры"))?;
        move_items(&level, &inner);
        *group.parent.borrow_mut() = Rc::downgrade(&level);
        level.items.borrow_mut().push(Value::Object(group.clone()));
        level = inner;
    }
    let deleted = item_state("DeletedByUser")?;
    for g in left {
        g.put("State", deleted.clone());
    }
    Ok(())
}

pub fn copy_of_settings(v: &Value) -> Option<Value> {
    node_of(v).map(|n| {
        let copy = n.deep_copy(None);
        copy_user_marks(n, &copy);
        Value::Object(copy)
    })
}

fn copy_user_marks(from: &Node, to: &Node) {
    to.user.set(from.user.get());
    for (a, b) in from.items.borrow().iter().zip(to.items.borrow().iter()) {
        if let (Some(a), Some(b)) = (node_of(a), node_of(b)) {
            copy_user_marks(a, b);
        }
    }
    for (name, a) in from
        .props
        .borrow()
        .iter()
        .filter(|(n, _)| *n != AVAIL_SOURCE)
    {
        if let (Some(a), Some(b)) = (node_of(a), to.child(name)) {
            copy_user_marks(a, &b);
        }
    }
}

fn apply_user_settings(copy: &Node, user: &Node) -> CallResult<()> {
    let targets = user_setting_sources(copy);
    let mut contents = Vec::new();
    let mut structures = Vec::new();
    let items = user
        .child("Items")
        .map(|c| c.items_rc())
        .unwrap_or_default();
    for u in &items {
        let Some(id) = user_id(u) else {
            continue;
        };
        let id_key = bsl_prim::fold_name(&id);
        for t in targets
            .iter()
            .filter(|t| user_id(t).is_some_and(|tid| bsl_prim::fold_name(&tid) == id_key))
        {
            if t.spec.id == u.spec.id && is_content(t) {
                contents.push((t.clone(), u.clone()));
            }
            if u.spec.id == "DataCompositionSettingStructureItemCollection" {
                structures.push((t.clone(), u.clone()));
            }
            let value = match t.spec.key {
                "DataCompositionFilterItem" => "RightValue",
                "DataCompositionSettingsParameterValue" | "OutputParameterValue" => "Value",
                "DataCompositionGroup"
                | "DataCompositionTableGroup"
                | "DataCompositionChartGroup"
                | "DataCompositionChart"
                | "DataCompositionTable"
                | "DataCompositionFilterItemGroup" => {
                    if let Some(v) = u.get_prop("Use") {
                        t.put("Use", v);
                    }
                    continue;
                }
                "DataCompositionConditionalAppearanceItem" => {
                    if let Some(v) = u.get_prop("Use") {
                        t.put("Use", v);
                    }
                    if !is_presented(t)
                        && let Some(a) = u.child("Appearance")
                    {
                        t.put("Appearance", Value::Object(a.deep_copy(Some(t))));
                    }
                    continue;
                }
                _ => {
                    let used = |n: &Node| matches!(n.get_prop("Use"), Some(Value::Bool(true)));
                    if used(u) != used(t) {
                        return Err(refuse(
                            "ПолучитьНастройки: Использование пользовательской настройки условного оформления",
                        )
                        .into());
                    }
                    continue;
                }
            };
            if let Some(v) = u.get_prop("Use") {
                t.put("Use", v);
            }
            if t.spec.id == "DataCompositionFilterItem" && is_presented(t) {
                continue;
            }
            if let Some(v) = u.get_prop(value) {
                t.put(value, v);
            }
            if t.spec.id == "DataCompositionFilterItem"
                && let Some(ct) = u.get_prop("ComparisonType")
            {
                t.put("ComparisonType", ct);
            }
        }
    }
    for (t, u) in contents {
        take_user_content(&t, &u);
    }
    let mut changed = Vec::new();
    for (t, u) in structures {
        if let Some(now) = changed_groups(&t, &u)? {
            changed.push((t, now));
        }
    }
    for (t, now) in changed {
        take_user_structure(&t, &now)?;
    }
    Ok(())
}

impl Node {
    fn user_member(&self, m: MemberId, en: &str, write: bool) -> CallResult<()> {
        let not_for_user = || {
            let (ru, en_name) = prop_names(self.ty, m);
            Err(HostError::text(
                &format!(
                    "Свойство \"{ru}\" не поддерживается элементом коллекции пользовательских настроек компоновки данных."
                ),
                &format!(
                    "The data composition user settings collection item does not support the \"{en_name}\" property"
                ),
            )
            .into())
        };
        if en == "UserSettingPresentation" {
            return not_for_user();
        }
        let forbidden = match self.spec.id {
            "DataCompositionChart" => matches!(
                en,
                "Name"
                    | "ID"
                    | "Selection"
                    | "ConditionalAppearance"
                    | "OutputParameters"
                    | "Parent"
                    | "Points"
                    | "Series"
            ),
            "DataCompositionTable" => matches!(
                en,
                "Name"
                    | "ID"
                    | "Selection"
                    | "ConditionalAppearance"
                    | "OutputParameters"
                    | "Parent"
                    | "Rows"
                    | "Columns"
            ),
            "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup" => {
                matches!(
                    en,
                    "State"
                        | "Name"
                        | "ID"
                        | "Filter"
                        | "GroupFields"
                        | "Selection"
                        | "Order"
                        | "ConditionalAppearance"
                        | "OutputParameters"
                        | "Parent"
                        | "Structure"
                )
            }
            "DataCompositionSettingsParameterValue" => {
                matches!(en, "NestedParameterValues" | "Parent") || (en == "Parameter" && write)
            }
            "DataCompositionFilterItem" => {
                matches!(en, "LeftValue" | "Parent" | "Presentation" | "Application")
            }
            "DataCompositionConditionalAppearanceItem" => {
                matches!(en, "Fields" | "Filter" | "Presentation") || en.starts_with("UseIn")
            }
            _ => false,
        };
        if forbidden {
            return not_for_user();
        }
        match en {
            "Use" | "RightValue" | "Value" | "UserSettingID" | "ViewMode" => Ok(()),
            "FilterAvailableFields" if !write && self.spec.id == "DataCompositionFilter" => Ok(()),
            "Items"
                if !write
                    && matches!(
                        self.spec.id,
                        "DataCompositionFilter"
                            | "DataCompositionOrder"
                            | "DataCompositionSelectedFields"
                            | "DataCompositionConditionalAppearance"
                    ) =>
            {
                Ok(())
            }
            "ComparisonType" | "Parameter" if !write => Ok(()),
            "Appearance"
                if !write && self.spec.id == "DataCompositionConditionalAppearanceItem" =>
            {
                Ok(())
            }
            _ => Err(HostError::not_implemented(
                type_name(self.ty),
                &format!("{en}: элемент пользовательских настроек"),
            )
            .into()),
        }
    }

    fn user_source(&self) -> Option<Rc<Node>> {
        let id = bsl_prim::fold_name(&user_id(self)?);
        let mut cur = self.parent.borrow().upgrade();
        while let Some(n) = cur {
            if n.spec.id == "DataCompositionSettingsComposer" {
                let settings = n.child("Settings")?;
                return unique_user_setting_sources(&settings)
                    .into_iter()
                    .find(|s| user_id(s).is_some_and(|i| bsl_prim::fold_name(&i) == id));
            }
            cur = n.parent.borrow().upgrade();
        }
        None
    }

    fn get_id_by_object(
        self: &Rc<Self>,
        ex: &mut Execution,
        arg: Option<&Arg>,
    ) -> CallResult<Value> {
        let v = arg_value(ex, arg)?;
        if self.spec.id == "DataCompositionUserSettings" {
            return Ok(node_of(&v)
                .filter(|n| n.spec.props.iter().any(|p| p.en == "UserSettingID"))
                .and_then(|n| n.get_prop("UserSettingID"))
                .map(|id| match id {
                    Value::String(s) => crate::id::new_id(&s.to_string_lossy()),
                    _ => crate::id::new_id(""),
                })
                .unwrap_or(Value::Undefined));
        }
        let target = rc_of(&v).ok_or_else(|| type_mismatch(1))?;
        let path = match self.spec.id {
            "DataCompositionSettings" => find_settings_path(self, &target),
            "DataCompositionFilter" | "DataCompositionSelectedFields" => {
                if Rc::ptr_eq(self, &target) {
                    Some(String::new())
                } else {
                    self.child("Items")
                        .and_then(|c| find_tree_iid_path(&c, &target))
                }
            }
            "DataCompositionOrder"
            | "DataCompositionConditionalAppearance"
            | "DataCompositionGroupFields" => {
                if Rc::ptr_eq(self, &target) {
                    Some(String::new())
                } else {
                    self.child("Items").and_then(|c| {
                        c.items_rc()
                            .into_iter()
                            .find(|it| Rc::ptr_eq(it, &target))
                            .map(|it| it.iid.get().to_string())
                    })
                }
            }
            "DataCompositionDataParameterValues"
            | "DataCompositionOutputParameterValues"
            | "DataCompositionTableOutputParameterValues"
            | "DataCompositionTableGroupOutputParameterValues"
            | "DataCompositionChartOutputParameterValues"
            | "DataCompositionChartGroupOutputParameterValues"
            | "DataCompositionAppearance"
            | "DataCompositionEditParameters" => {
                if Rc::ptr_eq(self, &target) {
                    Some(String::new())
                } else {
                    self.child("Items")
                        .and_then(|c| find_param_path(&c, &target))
                }
            }
            _ => None,
        };
        Ok(path.map_or(Value::Undefined, |p| crate::id::new_id(&p)))
    }

    fn main_settings_by_id(
        self: &Rc<Self>,
        ex: &mut Execution,
        arg: Option<&Arg>,
    ) -> CallResult<Value> {
        let v = arg_value(ex, arg)?;
        let id = match crate::id::text_of(&v) {
            Some(t) => t.to_string(),
            None => bsl_stdlib::bind::arg_str(ex, Some(&Arg::Val(v)))?.to_string_lossy(),
        };
        let mut found = Vec::new();
        if !id.is_empty() {
            if let Some(items) = self.child("Items") {
                for top in items.items_rc() {
                    nested_with_id(&top, &id, &mut found);
                }
            }
            let main = self.main.borrow().clone().or_else(|| {
                let composer = self.parent.borrow().upgrade()?;
                composer
                    .child("UserSettings")
                    .filter(|u| Rc::ptr_eq(u, self))?;
                composer.child("Settings")
            });
            if let Some(main) = main {
                let schema = main
                    .get_prop(AVAIL_SOURCE)
                    .and_then(|s| rc_of(&s))
                    .and_then(|s| s.child(SCHEMA_PROP));
                let key = bsl_prim::fold_name(&id);
                main_with_id(&main, &key, schema.as_deref(), &mut found);
            }
        }
        Ok(bsl_stdlib::new_array(
            found.into_iter().map(|n| n.into_value()).collect(),
        ))
    }

    fn get_object_by_id(
        self: &Rc<Self>,
        ex: &mut Execution,
        arg: Option<&Arg>,
    ) -> CallResult<Value> {
        let v = arg_value(ex, arg)?;
        if self.spec.id == "DataCompositionUserSettings" {
            let Some(text) = crate::id::text_of(&v) else {
                return Err(HostError::not_implemented(
                    type_name(self.ty),
                    "ПолучитьОбъектПоИдентификатору: не идентификатор",
                )
                .into());
            };
            let found = self
                .child("Items")
                .map(|c| c.items_rc())
                .unwrap_or_default()
                .into_iter()
                .find(|it| {
                    matches!(it.get_prop("UserSettingID"), Some(Value::String(s)) if s.to_string_lossy() == text)
                });
            return match found {
                Some(it) => Ok(it.into_value()),
                None => Err(HostError::not_implemented(
                    type_name(self.ty),
                    "ПолучитьОбъектПоИдентификатору: нет элемента пользовательских настроек",
                )
                .into()),
            };
        }
        let Some(text) = crate::id::text_of(&v) else {
            return Err(type_mismatch(1).into());
        };
        let mut segs: Vec<&str> = text.split('/').collect();
        if segs.last() == Some(&"") {
            segs.pop();
        }
        match self.spec.id {
            "DataCompositionSettings" => {
                if segs.is_empty() {
                    return Ok(self.clone().into_value());
                }
                resolve_settings_path(self, &segs)
            }
            "DataCompositionFilter" | "DataCompositionSelectedFields" => {
                if segs.is_empty() {
                    return Ok(self.clone().into_value());
                }
                resolve_iid_path(self, &segs, true)
            }
            "DataCompositionOrder"
            | "DataCompositionConditionalAppearance"
            | "DataCompositionGroupFields" => {
                if segs.is_empty() {
                    return Ok(self.clone().into_value());
                }
                resolve_iid_path(self, &segs, false)
            }
            "DataCompositionDataParameterValues"
            | "DataCompositionOutputParameterValues"
            | "DataCompositionTableOutputParameterValues"
            | "DataCompositionTableGroupOutputParameterValues"
            | "DataCompositionChartOutputParameterValues"
            | "DataCompositionChartGroupOutputParameterValues"
            | "DataCompositionAppearance"
            | "DataCompositionEditParameters" => {
                if segs.is_empty() {
                    return Ok(self.clone().into_value());
                }
                let [name] = segs.as_slice() else {
                    return Err(dcs_path_error().into());
                };
                self.find_param(name).ok_or_else(|| dcs_path_error().into())
            }
            _ => Err(dcs_path_error().into()),
        }
    }
}

fn dcs_path_error() -> HostError {
    HostError::text("Ошибка в пути к данным", "Data path error")
}

fn prepend_seg(seg: &str, rest: String) -> String {
    if rest.is_empty() {
        seg.to_string()
    } else {
        format!("{seg}/{rest}")
    }
}

fn is_structure_collection(id: &str) -> bool {
    matches!(
        id,
        "DataCompositionSettingStructureItemCollection"
            | "DataCompositionTableStructureItemCollection"
            | "DataCompositionChartStructureItemCollection"
    )
}

fn find_settings_path(cur: &Rc<Node>, target: &Rc<Node>) -> Option<String> {
    if Rc::ptr_eq(cur, target) {
        return Some(String::new());
    }
    match cur.spec.id {
        "DataCompositionTable" => {
            for (prop, prefix) in [("Rows", "row"), ("Columns", "column")] {
                if let Some(coll) = cur.child(prop)
                    && let Some(sub) = find_settings_path(&coll, target)
                {
                    return Some(prepend_seg(prefix, sub));
                }
            }
            None
        }
        "DataCompositionChart" => {
            for (prop, prefix) in [("Points", "point"), ("Series", "series")] {
                if let Some(coll) = cur.child(prop)
                    && let Some(sub) = find_settings_path(&coll, target)
                {
                    return Some(prepend_seg(prefix, sub));
                }
            }
            None
        }
        _ => {
            let is_coll = is_structure_collection(cur.spec.id);
            let children = if is_coll {
                cur.clone()
            } else if matches!(
                cur.spec.id,
                "DataCompositionSettings"
                    | "DataCompositionGroup"
                    | "DataCompositionTableGroup"
                    | "DataCompositionChartGroup"
            ) {
                cur.child("Structure")?
            } else {
                return None;
            };
            for child in children.items_rc() {
                if let Some(sub) = find_settings_path(&child, target) {
                    let seg = child.iid.get().to_string();
                    let path = prepend_seg(&seg, sub);
                    return Some(if is_coll {
                        path
                    } else {
                        prepend_seg("item", path)
                    });
                }
            }
            None
        }
    }
}

fn resolve_settings_path(root: &Rc<Node>, segs: &[&str]) -> CallResult<Value> {
    let mut cur = root.clone();
    let last = segs.len().saturating_sub(1);
    for (i, &seg) in segs.iter().enumerate() {
        let is_last = i == last;
        if is_structure_collection(cur.spec.id) {
            let Ok(id) = seg.parse::<i32>() else {
                return Err(dcs_path_error().into());
            };
            let Some(found) = cur.items_rc().into_iter().find(|it| it.iid.get() == id) else {
                return Err(dcs_path_error().into());
            };
            cur = found;
            continue;
        }
        if matches!(
            seg,
            "userSettingID" | "userSettingPresentation" | "viewMode"
        ) && cur
            .spec_prop(match seg {
                "userSettingID" => "UserSettingID",
                "userSettingPresentation" => "UserSettingPresentation",
                _ => "ViewMode",
            })
            .is_some()
        {
            if is_last {
                return Ok(Value::Undefined);
            }
            return Err(dcs_path_error().into());
        }
        let next_prop: Option<&str> = match cur.spec.id {
            "DataCompositionSettings" => match seg {
                "selection" => Some("Selection"),
                "filter" => Some("Filter"),
                "dataParameters" => Some("DataParameters"),
                "order" => Some("Order"),
                "conditionalAppearance" => Some("ConditionalAppearance"),
                "outputParameters" => Some("OutputParameters"),
                "item" => Some("Structure"),
                _ => None,
            },
            "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup" => {
                match seg {
                    "use" | "name" | "id" => {
                        return if is_last {
                            Ok(Value::Undefined)
                        } else {
                            Err(dcs_path_error().into())
                        };
                    }
                    "groupItems" => Some("GroupFields"),
                    "filter" => Some("Filter"),
                    "order" => Some("Order"),
                    "selection" => Some("Selection"),
                    "conditionalAppearance" => Some("ConditionalAppearance"),
                    "outputParameters" => Some("OutputParameters"),
                    "item" => Some("Structure"),
                    _ => None,
                }
            }
            "DataCompositionTable" => match seg {
                "use" | "name" | "id" => {
                    return if is_last {
                        Ok(Value::Undefined)
                    } else {
                        Err(dcs_path_error().into())
                    };
                }
                "row" => Some("Rows"),
                "column" => Some("Columns"),
                "selection" => Some("Selection"),
                "conditionalAppearance" => Some("ConditionalAppearance"),
                "outputParameters" => Some("OutputParameters"),
                _ => None,
            },
            "DataCompositionChart" => match seg {
                "use" | "name" | "id" => {
                    return if is_last {
                        Ok(Value::Undefined)
                    } else {
                        Err(dcs_path_error().into())
                    };
                }
                "point" => Some("Points"),
                "series" => Some("Series"),
                "selection" => Some("Selection"),
                "conditionalAppearance" => Some("ConditionalAppearance"),
                "outputParameters" => Some("OutputParameters"),
                _ => None,
            },
            _ => None,
        };
        let Some(prop) = next_prop else {
            return Err(dcs_path_error().into());
        };
        let Some(child) = cur.child(prop) else {
            return Err(dcs_path_error().into());
        };
        cur = child;
    }
    Ok(cur.into_value())
}

fn find_tree_iid_path(coll: &Rc<Node>, target: &Rc<Node>) -> Option<String> {
    for it in coll.items_rc() {
        if Rc::ptr_eq(&it, target) {
            return Some(it.iid.get().to_string());
        }
        if let Some(sub_coll) = it.child("Items")
            && let Some(sub) = find_tree_iid_path(&sub_coll, target)
        {
            return Some(prepend_seg(&it.iid.get().to_string(), sub));
        }
    }
    None
}

fn resolve_iid_path(root: &Rc<Node>, segs: &[&str], tree: bool) -> CallResult<Value> {
    if !tree && segs.len() > 1 {
        return Err(dcs_path_error().into());
    }
    let mut cur = root.clone();
    for seg in segs {
        let Ok(id) = seg.parse::<i32>() else {
            return Err(dcs_path_error().into());
        };
        let Some(coll) = cur.child("Items") else {
            return Err(dcs_path_error().into());
        };
        let Some(found) = coll.items_rc().into_iter().find(|it| it.iid.get() == id) else {
            return Err(dcs_path_error().into());
        };
        cur = found;
    }
    Ok(cur.into_value())
}

fn find_param_path(coll: &Rc<Node>, target: &Rc<Node>) -> Option<String> {
    for it in coll.items_rc() {
        if Rc::ptr_eq(&it, target) {
            let name = it
                .get_prop("Parameter")
                .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                .unwrap_or_default();
            return Some(name.to_uppercase());
        }
        if let Some(nested) = it.child(NESTED_VALUES)
            && let Some(sub) = find_param_path(&nested, target)
        {
            return Some(sub);
        }
    }
    None
}

fn has_item_selection(ex: &mut Execution, arg: Option<&Arg>) -> CallResult<Value> {
    let v = arg_value(ex, arg)?;
    let target = rc_of(&v).ok_or_else(|| type_mismatch(1))?;
    let (is_settings_or_table, supported) = match target.spec.id {
        "DataCompositionSettings" | "DataCompositionTable" => (true, true),
        "DataCompositionGroup"
        | "DataCompositionTableGroup"
        | "DataCompositionChartGroup"
        | "DataCompositionChart" => (false, true),
        _ => (false, false),
    };
    if !supported {
        return Ok(Value::Bool(false));
    }
    let items = target
        .child("Selection")
        .and_then(|s| s.child("Items"))
        .map(|c| c.items_rc())
        .unwrap_or_default();
    let res = match items.as_slice() {
        [] => !is_settings_or_table,
        [only] => !(only.spec.id == "DataCompositionAutoSelectedField" && is_used(only)),
        _ => true,
    };
    Ok(Value::Bool(res))
}

fn has_item_filter(ex: &mut Execution, arg: Option<&Arg>) -> CallResult<Value> {
    let v = arg_value(ex, arg)?;
    let target = rc_of(&v).ok_or_else(|| type_mismatch(1))?;
    if !matches!(
        target.spec.id,
        "DataCompositionSettings"
            | "DataCompositionGroup"
            | "DataCompositionTableGroup"
            | "DataCompositionChartGroup"
    ) {
        return Ok(Value::Bool(false));
    }
    let count = target
        .child("Filter")
        .and_then(|f| f.child("Items"))
        .map(|c| c.items.borrow().len())
        .unwrap_or(0);
    Ok(Value::Bool(count != 0))
}

fn has_item_order(ex: &mut Execution, arg: Option<&Arg>) -> CallResult<Value> {
    let v = arg_value(ex, arg)?;
    let target = rc_of(&v).ok_or_else(|| type_mismatch(1))?;
    let (is_settings, supported) = match target.spec.id {
        "DataCompositionSettings" => (true, true),
        "DataCompositionGroup" | "DataCompositionTableGroup" | "DataCompositionChartGroup" => {
            (false, true)
        }
        _ => (false, false),
    };
    if !supported {
        return Ok(Value::Bool(false));
    }
    let items = target
        .child("Order")
        .and_then(|o| o.child("Items"))
        .map(|c| c.items_rc())
        .unwrap_or_default();
    let res = match items.as_slice() {
        [] => !is_settings,
        [only] => !(only.spec.id == "DataCompositionAutoOrderItem" && is_used(only)),
        _ => true,
    };
    Ok(Value::Bool(res))
}

fn has_item_conditional_appearance(ex: &mut Execution, arg: Option<&Arg>) -> CallResult<Value> {
    let v = arg_value(ex, arg)?;
    let target = rc_of(&v).ok_or_else(|| type_mismatch(1))?;
    if !matches!(
        target.spec.id,
        "DataCompositionSettings"
            | "DataCompositionGroup"
            | "DataCompositionTableGroup"
            | "DataCompositionChartGroup"
            | "DataCompositionTable"
            | "DataCompositionChart"
    ) {
        return Ok(Value::Bool(false));
    }
    let count = target
        .child("ConditionalAppearance")
        .and_then(|ca| ca.child("Items"))
        .map(|c| c.items.borrow().len())
        .unwrap_or(0);
    Ok(Value::Bool(count != 0))
}

fn has_item_output_parameters(ex: &mut Execution, arg: Option<&Arg>) -> CallResult<Value> {
    let v = arg_value(ex, arg)?;
    let target = rc_of(&v).ok_or_else(|| type_mismatch(1))?;
    if !matches!(
        target.spec.id,
        "DataCompositionSettings"
            | "DataCompositionGroup"
            | "DataCompositionTableGroup"
            | "DataCompositionChartGroup"
            | "DataCompositionTable"
            | "DataCompositionChart"
    ) {
        return Ok(Value::Bool(false));
    }
    let Some(items) = target
        .child("OutputParameters")
        .and_then(|op| op.child("Items"))
    else {
        return Ok(Value::Bool(false));
    };
    Ok(Value::Bool(output_params_non_default(&items)))
}

fn output_params_non_default(coll: &Rc<Node>) -> bool {
    let auto = catalog_type("DataCompositionSettingsItemViewMode")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, "Auto"));
    for it in coll.items_rc() {
        if user_id(&it).is_some() {
            return true;
        }
        if matches!(it.get_prop("UserSettingPresentation"), Some(Value::String(s)) if !s.is_empty())
        {
            return true;
        }
        if let (Some(vm), Some(a)) = (it.get_prop("ViewMode"), auto.as_ref())
            && !bsl_vm::ops::equal(&vm, a)
        {
            return true;
        }
        if matches!(it.get_prop("Use"), Some(Value::Bool(true))) {
            return true;
        }
        if let Some(val) = it.get_prop("Value")
            && !matches!(val, Value::Undefined)
        {
            let is_initial = it
                .get_prop(INITIAL_VALUE)
                .is_some_and(|init| bsl_vm::ops::equal(&val, &init));
            if !is_initial {
                return true;
            }
        }
        if let Some(nested) = it.child(NESTED_VALUES)
            && output_params_non_default(&nested)
        {
            return true;
        }
    }
    false
}
