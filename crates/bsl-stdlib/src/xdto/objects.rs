use super::data::{
    DataList, DataObject, DataValue, FactoryRef, Item, XdtoData, property_type_error,
    value_from_text, value_to_data,
};
use super::factory::factory_value;
use super::types::type_value;
use super::{EProp, args_error, check_structure, is_descendant, object_type, path, types};
use crate::bind::{arg_value, msg, type_mismatch};
use crate::collections::{method_name, not_implemented, property_name};
use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, Value,
};
use std::any::Any;
use std::collections::HashSet;
use std::rc::Rc;

const PROP_BASE: u32 = 0x1000_0000;

fn untyped_refused(what: &str) -> bsl_vm::CallError {
    super::unsupported(&format!("{what} объекта, прочитанного без типа")).into()
}

pub(crate) fn to_item(
    ex: &mut Execution,
    f: &FactoryRef,
    ep: &EProp,
    v: &Value,
) -> CallResult<Option<Item>> {
    let m = &f.model;
    let ty = &ep.prop.ty;
    if matches!(v, Value::Undefined) {
        return Ok(ep.prop.nillable.then_some(Item::Data(XdtoData::Nil)));
    }
    if let Value::Object(o) = v {
        if let Some(obj) = o.as_any().downcast_ref::<DataObject>() {
            if obj.is_untyped() {
                return Err(untyped_refused("Значение свойства из"));
            }
            if !is_descendant(m, &obj.ty, ty) {
                return Err(
                    args_error(msg::XDTO_TWO_TYPES, vec![obj.ty.clark(), ty.clark()]).into(),
                );
            }
            let rc = obj.rc().ok_or_else(|| type_mismatch(2))?;
            return Ok(Some(Item::Obj(rc)));
        }
        if let Some(dv) = o.as_any().downcast_ref::<DataValue>() {
            let d = if is_descendant(m, &dv.ty, ty) || super::data::is_any_simple(ty) {
                XdtoData::Value {
                    projection: None,
                    ty: dv.ty.clone(),
                    lexical: dv.lexical.clone(),
                    value: dv.value.clone(),
                }
            } else {
                value_from_text(ex, m, ty, &dv.lexical, false)?
            };
            return Ok(Some(Item::Data(d)));
        }
    }
    if object_type(m, ty).is_some() && !super::is_any(ty) {
        return Err(property_type_error().into());
    }
    let natural = super::data::is_any_simple(ty)
        .then(|| super::data::natural_type(v))
        .flatten();
    Ok(Some(Item::Data(value_to_data(
        ex,
        m,
        natural.as_ref().unwrap_or(ty),
        v,
    )?)))
}

enum Named {
    Prop(usize),
    Path(String),
}

fn named(o: &DataObject, args: &[Arg], ex: &mut Execution) -> CallResult<Named> {
    let v = arg_value(ex, args.first())?;
    let name = match &v {
        Value::Object(p) => {
            let name = super::types::property_name_of(p).ok_or_else(|| type_mismatch(1))?;
            let at = path::find(o, &name).ok_or_else(|| path::unknown(&name))?;
            return Ok(Named::Prop(at));
        }
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(type_mismatch(1).into()),
    };
    Ok(match path::find(o, &name) {
        Some(i) => Named::Prop(i),
        None => Named::Path(name),
    })
}

fn holder(
    o: &Rc<DataObject>,
    named: Named,
    ex: &mut Execution,
) -> CallResult<(Rc<DataObject>, usize)> {
    let p = match named {
        Named::Prop(i) => return Ok((o.clone(), i)),
        Named::Path(p) => p,
    };
    match path::resolve(ex, o, &p)? {
        path::End::Unknown => Err(path::unknown(&p)),
        path::End::One(_, Some(at)) => Ok((at.object.clone(), at.prop)),
        path::End::One(path::Found::Object(_), None) => Err(path::above(&p)),
        _ => Err(path::unfit(&p)),
    }
}

fn is_xdto(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.as_any().is::<DataObject>() || o.as_any().is::<DataValue>())
}

impl DataObject {
    fn get_prop(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        let ep = &self.eps[i];
        if ep.is_list() {
            return Ok(match self.rc() {
                Some(owner) => Value::Object(Rc::new(DataList {
                    owner,
                    prop: ep.prop.name.clone(),
                })),
                None => Value::Undefined,
            });
        }
        let set = self
            .props
            .borrow()
            .iter()
            .find(|(n, _)| n == &ep.prop.name)
            .and_then(|(_, items)| items.first().map(Item::to_value));
        if let Some(v) = set {
            return Ok(v);
        }
        match ep.prop.default.as_deref() {
            Some(d) if !super::is_any(&ep.prop.ty) => {
                match value_from_text(ex, &self.factory.model, &ep.prop.ty, d, false)?.take_value()
                {
                    Some((_, _, value)) => Ok(value),
                    None => Ok(Value::Undefined),
                }
            }
            _ => Ok(Value::Undefined),
        }
    }

    fn set_prop(&self, ex: &mut Execution, i: usize, v: &Value) -> CallResult<()> {
        if self.is_untyped() {
            return Err(untyped_refused("Изменение"));
        }
        let ep = self.eps[i].clone();
        if matches!(v, Value::Undefined) && !ep.prop.nillable {
            let body = match ex.lang() {
                platform_catalog::messages::Lang::Ru => {
                    "Свойство не может содержать неопределенное значение"
                }
                platform_catalog::messages::Lang::En => "Property cannot contain undefined value",
            };
            return Err(super::headed(msg::XDTO_TYPE_MISMATCH, body).into());
        }
        let item = to_item(ex, &self.factory, &ep, v)?;
        let mut props = self.props.borrow_mut();
        let pos = props.iter().position(|(n, _)| n == &ep.prop.name);
        match (item, pos) {
            (Some(it), Some(p)) => props[p].1 = vec![it],
            (Some(it), None) => props.push((ep.prop.name.clone(), vec![it])),
            (None, Some(p)) => {
                props.remove(p);
            }
            (None, None) => {}
        }
        Ok(())
    }

    fn validate(&self, ex: &mut Execution) -> CallResult<()> {
        let mut seen: HashSet<*const DataObject> = HashSet::new();
        let mut work: Vec<Rc<DataObject>> = self.rc().into_iter().collect();
        while let Some(o) = work.pop() {
            if !seen.insert(Rc::as_ptr(&o)) {
                continue;
            }
            ex.charge(1)?;
            if o.is_untyped() {
                return Err(untyped_refused("Проверить"));
            }
            let ordered = super::object_type(&o.factory.model, &o.ty).is_none_or(|d| d.ordered);
            check_structure(ex, &o.ty, &o.eps, ordered, &|n| o.count_of(n)).map_err(|b| b.1)?;
            for (_, items) in o.props.borrow().iter() {
                for it in items {
                    if let Item::Obj(c) = it {
                        work.push(c.clone());
                    }
                }
            }
        }
        Ok(())
    }
}

fn retained_factory(
    factory: &FactoryRef,
    visit: &mut dyn bsl_vm::RetainedMemory,
) -> Result<bool, bsl_vm::Exception> {
    if !super::factory::is_platform_model(&factory.model) {
        return Ok(false);
    }
    let Ok(cache) = factory.props.map.try_borrow() else {
        return Ok(false);
    };
    if visit.allocation(
        Rc::as_ptr(factory) as usize,
        bsl_vm::session_shared_bytes::<super::data::Factory>(),
    )? {
        visit.mutable();
        visit.bytes(
            (factory.named_types.capacity() as u64)
                .saturating_mul(std::mem::size_of::<Vec<usize>>() as u64),
        )?;
        for names in &factory.named_types {
            visit.work(1)?;
            visit.bytes(
                (names.capacity() as u64).saturating_mul(std::mem::size_of::<usize>() as u64),
            )?;
        }
        type Entry = (bsl_lib::xdto::QName, std::sync::Arc<Vec<EProp>>);
        let Some(bytes) = bsl_vm::retained_hash_bytes::<Entry>(cache.capacity()) else {
            return Ok(false);
        };
        visit.bytes(bytes)?;
        for (name, props) in cache.iter() {
            visit.work(1)?;
            retained_name(name, visit)?;
            retained_properties(props, visit)?;
        }
    }
    Ok(true)
}

fn retained_name(
    name: &bsl_lib::xdto::QName,
    visit: &mut dyn bsl_vm::RetainedMemory,
) -> Result<(), bsl_vm::Exception> {
    visit.bytes(name.ns.capacity() as u64)?;
    visit.bytes(name.name.capacity() as u64)
}

fn retained_properties(
    props: &std::sync::Arc<Vec<EProp>>,
    visit: &mut dyn bsl_vm::RetainedMemory,
) -> Result<(), bsl_vm::Exception> {
    if visit.allocation(
        std::sync::Arc::as_ptr(props) as usize,
        bsl_vm::session_shared_bytes::<Vec<EProp>>(),
    )? {
        visit
            .bytes((props.capacity() as u64).saturating_mul(std::mem::size_of::<EProp>() as u64))?;
        for ep in props.iter() {
            visit.work(1)?;
            retained_name(&ep.prop.ty, visit)?;
            for text in [
                Some(&ep.owner_ns),
                Some(&ep.prop.name),
                ep.prop.default.as_ref(),
                ep.prop.local_name.as_ref(),
                ep.prop.fixed.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                visit.bytes(text.capacity() as u64)?;
            }
        }
    }
    Ok(())
}

impl HostObject for DataObject {
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        let Ok(props) = self.props.try_borrow() else {
            return Ok(false);
        };
        if !retained_factory(&self.factory, visit)? {
            return Ok(false);
        }
        visit.mutable();
        retained_name(&self.ty, visit)?;
        retained_properties(&self.eps, visit)?;
        visit.bytes(
            (props.capacity() as u64)
                .saturating_mul(std::mem::size_of::<(String, Vec<Item>)>() as u64),
        )?;
        for (name, items) in props.iter() {
            visit.work(1)?;
            visit.bytes(name.capacity() as u64)?;
            visit.bytes(
                (items.capacity() as u64).saturating_mul(std::mem::size_of::<Item>() as u64),
            )?;
            for item in items {
                visit.work(1)?;
                match item {
                    Item::Obj(object) => visit.value(&Value::Object(object.clone()))?,
                    Item::Data(XdtoData::Nil) => (),
                    Item::Data(XdtoData::Value {
                        projection,
                        ty,
                        lexical,
                        value,
                    }) => {
                        retained_name(ty, visit)?;
                        visit.bytes(lexical.capacity() as u64)?;
                        if let Some(super::data::ScalarProjection::Read { source_text, .. }) =
                            projection
                        {
                            visit.bytes(source_text.capacity() as u64)?;
                        }
                        visit.value(value)?;
                    }
                    Item::Data(XdtoData::Object { .. }) => return Ok(false),
                }
            }
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().object)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::collections::type_name(ex, types().object)))
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let at = self
            .eps
            .iter()
            .position(|p| p.prop.name == name)
            .or_else(|| {
                let f = fold_name(name);
                self.eps.iter().position(|p| fold_name(&p.prop.name) == f)
            })?;
        Some(MemberId(PROP_BASE + at as u32))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let i = m.0.checked_sub(PROP_BASE)? as usize;
        (i < self.eps.len()).then_some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }

    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        let n = self.eps.len() as u64;
        let bytes = self.eps.iter().fold(0u64, |acc, ep| {
            acc.saturating_add((ep.prop.name.len() as u64).saturating_mul(2))
        });
        ex.charge(n)?;
        let live = retained
            .saturating_add(bytes)
            .saturating_add(n.saturating_mul(std::mem::size_of::<Str>() as u64));
        ex.reserve(live)?;
        let mut names = crate::collections::vec_with_capacity(ex, n)?;
        names.extend(self.eps.iter().map(|ep| Str::from(ep.prop.name.as_str())));
        Ok(Some(names))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match m.0.checked_sub(PROP_BASE) {
            Some(i) if (i as usize) < self.eps.len() => self.get_prop(ex, i as usize),
            _ => Err(not_implemented(types().object, m).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match m.0.checked_sub(PROP_BASE) {
            Some(i) if (i as usize) < self.eps.len() => self.set_prop(ex, i as usize, &v),
            _ => Err(not_implemented(types().object, m).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().object;
        let args: &[Arg] = args;
        match method_name(t, m) {
            Some(get @ ("Get" | "GetXDTO")) => {
                let me = self.rc().ok_or_else(|| type_mismatch(1))?;
                let found = match named(self, args, ex)? {
                    Named::Prop(i) => {
                        if let Some(ep) = self.eps.get(i).filter(|p| p.is_list()) {
                            return Err(path::list_mismatch(ep, true));
                        }
                        path::single(ex, self, i)?
                    }
                    Named::Path(p) => match path::resolve(ex, &me, &p)? {
                        path::End::Unknown => return Err(path::unknown(&p)),
                        path::End::One(f, _) => f,
                        path::End::List(all, _) => {
                            all.into_iter().next().map_or(path::Found::Empty, |f| f.0)
                        }
                    },
                };
                Ok(match found {
                    path::Found::Empty => Value::Undefined,
                    path::Found::Object(o) => Value::Object(o),
                    path::Found::Value { value, .. } if get == "Get" => value,
                    path::Found::Value { ty, lexical, value } => {
                        Value::Object(Rc::new(DataValue {
                            factory: self.factory.clone(),
                            ty,
                            lexical,
                            value,
                        }))
                    }
                })
            }
            Some("GetList") => {
                let me = self.rc().ok_or_else(|| type_mismatch(1))?;
                match named(self, args, ex)? {
                    Named::Prop(i) => match self.eps.get(i) {
                        Some(ep) if !ep.is_list() => Err(path::list_mismatch(ep, false)),
                        _ => self.get_prop(ex, i),
                    },
                    Named::Path(p) => match path::resolve(ex, &me, &p)? {
                        path::End::Unknown => Err(path::unknown(&p)),
                        path::End::List(_, Some(at)) => at.object.get_prop(ex, at.prop),
                        path::End::List(_, None) => Err(super::unsupported(&format!(
                            "список XDTO по пути с условием или через список: {p}"
                        ))
                        .into()),
                        path::End::One(..) => Err(path::unfit(&p)),
                    },
                }
            }
            Some("Set") => {
                let me = self.rc().ok_or_else(|| type_mismatch(1))?;
                let v = arg_value(ex, args.get(1))?;
                let name = named(self, args, ex)?;
                if matches!(v, Value::Undefined) || is_xdto(&v) {
                    let (o, i) = holder(&me, name, ex)?;
                    if !Rc::ptr_eq(&o, &me) && o.eps.get(i).is_some_and(EProp::is_list) {
                        return Err(super::unsupported(
                            "Установить по пути к элементу списка XDTO",
                        )
                        .into());
                    }
                    o.set_prop(ex, i, &v)?;
                    return Ok(Value::Undefined);
                }
                let (o, i) = match (name, arg_value(ex, args.first())?) {
                    (Named::Prop(i), Value::Object(_)) => (me.clone(), i),
                    (_, Value::String(s)) => {
                        let p = s.to_string_lossy();
                        match path::resolve(ex, &me, &p)? {
                            path::End::One(_, Some(at)) => (at.object.clone(), at.prop),
                            path::End::One(_, None) => return Err(path::above(&p)),
                            _ => return Err(path::unknown(&p)),
                        }
                    }
                    _ => return Err(type_mismatch(1).into()),
                };
                if let Some(ep) = o.eps.get(i) {
                    let of_objects = object_type(&o.factory.model, &ep.prop.ty).is_some()
                        && !super::is_any(&ep.prop.ty);
                    if of_objects || ep.is_list() {
                        return Err(path::not_settable(ex, ep, of_objects));
                    }
                }
                o.set_prop(ex, i, &v)?;
                Ok(Value::Undefined)
            }
            Some("IsSet") => {
                let me = self.rc().ok_or_else(|| type_mismatch(1))?;
                let name = named(self, args, ex)?;
                let (o, i) = holder(&me, name, ex)?;
                let set = o.eps.get(i).is_some_and(|p| o.count_of(&p.prop.name) > 0);
                Ok(Value::Bool(set))
            }
            Some("Unset") => {
                if self.is_untyped() {
                    return Err(untyped_refused("Изменение"));
                }
                let me = self.rc().ok_or_else(|| type_mismatch(1))?;
                let name = named(self, args, ex)?;
                let (o, i) = holder(&me, name, ex)?;
                if let Some(ep) = o.eps.get(i) {
                    o.props.borrow_mut().retain(|(n, _)| n != &ep.prop.name);
                }
                Ok(Value::Undefined)
            }
            Some("Add") => {
                if self.is_untyped() {
                    return Err(untyped_refused("Изменение"));
                }
                let v = arg_value(ex, args.get(1))?;
                if !is_xdto(&v) && !matches!(v, Value::Undefined) {
                    return Err(type_mismatch(2).into());
                }
                let i = match named(self, args, ex)? {
                    Named::Prop(i) => i,
                    Named::Path(p) => return Err(path::unknown(&p)),
                };
                let ep = self.eps[i].clone();
                let item = to_item(ex, &self.factory, &ep, &v)?;
                if let Some(it) = item {
                    let mut props = self.props.borrow_mut();
                    match props.iter_mut().find(|(n, _)| n == &ep.prop.name) {
                        Some((_, items)) => items.push(it),
                        None => props.push((ep.prop.name.clone(), vec![it])),
                    }
                }
                Ok(Value::Undefined)
            }
            Some("Validate") => {
                self.validate(ex)?;
                Ok(Value::Undefined)
            }
            Some("Type") => Ok(type_value(&self.factory, &self.ty)),
            Some("Properties") => Ok(super::types::object_properties(self)),
            Some("Factory") => Ok(factory_value(self.factory.clone())),
            _ => Err(not_implemented(t, m).into()),
        }
    }
}

impl HostObject for DataValue {
    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        Err(super::unsupported("ЗаполнитьЗначенияСвойств из значения XDTO").into())
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().value)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::collections::type_name(ex, types().value)))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().value;
        match property_name(t, m) {
            Some("Value") => Ok(self.value.clone()),
            Some("LexicalValue") => Ok(Value::from(self.lexical.as_str())),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().value;
        match crate::collections::property_ru(t, m) {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let t = types().value;
        match method_name(t, m) {
            Some("Type") => Ok(type_value(&self.factory, &self.ty)),
            Some("Factory") => Ok(factory_value(self.factory.clone())),
            _ => Err(not_implemented(t, m).into()),
        }
    }
}

impl DataList {
    fn ep(&self) -> Option<EProp> {
        self.owner
            .eps
            .iter()
            .find(|p| p.prop.name == self.prop)
            .cloned()
    }

    fn len(&self) -> usize {
        self.owner.count_of(&self.prop)
    }

    fn index(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<usize> {
        let n = crate::bind::arg_i64(ex, a, 1)?;
        usize::try_from(n)
            .ok()
            .filter(|&i| i < self.len())
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }

    fn insert(&self, ex: &mut Execution, at: Option<usize>, v: &Value) -> CallResult<()> {
        let ep = self.ep().ok_or_else(|| type_mismatch(1))?;
        let item = to_item(ex, &self.owner.factory, &ep, v)?;
        let Some(it) = item else {
            return Ok(());
        };
        let mut props = self.owner.props.borrow_mut();
        let pos = props.iter().position(|(n, _)| n == &self.prop);
        let items = match pos {
            Some(p) => &mut props[p].1,
            None => {
                props.push((self.prop.clone(), Vec::new()));
                let last = props.len() - 1;
                &mut props[last].1
            }
        };
        match at {
            Some(i) if i <= items.len() => items.insert(i, it),
            _ => items.push(it),
        }
        Ok(())
    }
}

impl HostObject for DataList {
    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        Err(super::unsupported("ЗаполнитьЗначенияСвойств из списка XDTO").into())
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().list)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::collections::type_name(ex, types().list)))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().list;
        match property_name(t, m) {
            Some("Owner") => Ok(Value::Object(self.owner.clone())),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(not_implemented(types().list, m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().list;
        let args: &[Arg] = args;
        let name = method_name(t, m);
        if self.owner.is_untyped()
            && matches!(name, Some("Add" | "Insert" | "Set" | "Clear" | "Delete"))
        {
            return Err(untyped_refused("Изменение"));
        }
        match name {
            Some("Add") => {
                let v = arg_value(ex, args.first())?;
                self.insert(ex, None, &v)?;
                Ok(Value::Undefined)
            }
            Some("Insert") => {
                let i = crate::bind::arg_i64(ex, args.first(), 1)?;
                let v = arg_value(ex, args.get(1))?;
                let at = usize::try_from(i)
                    .ok()
                    .filter(|&i| i <= self.len())
                    .ok_or_else(|| HostError::key(msg::RANGE))?;
                self.insert(ex, Some(at), &v)?;
                Ok(Value::Undefined)
            }
            Some("Count") => Ok(Value::from(self.len() as i64)),
            Some("Get") => {
                let i = self.index(ex, args.first())?;
                Ok(self.item_value(i))
            }
            Some("Set") => {
                let i = self.index(ex, args.first())?;
                let v = arg_value(ex, args.get(1))?;
                let ep = self.ep().ok_or_else(|| type_mismatch(1))?;
                if let Some(it) = to_item(ex, &self.owner.factory, &ep, &v)? {
                    let mut props = self.owner.props.borrow_mut();
                    if let Some((_, items)) = props.iter_mut().find(|(n, _)| n == &self.prop)
                        && i < items.len()
                    {
                        items[i] = it;
                    }
                }
                Ok(Value::Undefined)
            }
            Some("Clear") => {
                self.owner
                    .props
                    .borrow_mut()
                    .retain(|(n, _)| n != &self.prop);
                Ok(Value::Undefined)
            }
            Some("Delete") => {
                let i = if args.is_empty() || !crate::bind::is_given(args.first()) {
                    self.len().checked_sub(1)
                } else {
                    Some(self.index(ex, args.first())?)
                };
                let mut props = self.owner.props.borrow_mut();
                let mut removed = Value::Undefined;
                if let Some(i) = i
                    && let Some((_, items)) = props.iter_mut().find(|(n, _)| n == &self.prop)
                    && i < items.len()
                {
                    removed = items.remove(i).to_value();
                }
                Ok(removed)
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.len())
    }

    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        Ok(self.item_value(i))
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = crate::bind::to_number(ex, key)?.trunc_to_i64_saturating();
        let i = usize::try_from(i)
            .ok()
            .filter(|&i| i < self.len())
            .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).raw())?;
        Ok(self.item_value(i))
    }
}

impl DataList {
    fn item_value(&self, i: usize) -> Value {
        self.owner
            .props
            .borrow()
            .iter()
            .find(|(n, _)| n == &self.prop)
            .and_then(|(_, items)| items.get(i))
            .map_or(Value::Undefined, Item::to_value)
    }
}
