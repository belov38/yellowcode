use super::props::{design_time_value, parse_date};
use super::{MdCtx, arg_value, member_name, not_implemented};
use crate::model::{FieldDef, ObjId, StdAttr};
use bsl_prim::{Number, Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeImpl, Value,
};
use md_model::{Prop, Value as Mv, XmlElem};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const PARAMETER: &str = "ПараметрВыбора";
const LINK: &str = "СвязьПараметраВыбора";
const LINK_MODE: &str = "РежимИзмененияСвязанногоЗначения";

pub(super) type Owner = (ObjId, Option<usize>);

pub(super) fn property(
    cx: &MdCtx,
    ex: &mut Execution,
    owner: Option<Owner>,
    en: &str,
    ru: &str,
    prop: Option<&Prop>,
) -> Option<CallResult<Value>> {
    let links = match en {
        "ChoiceParameters" => false,
        "ChoiceParameterLinks" => true,
        _ => return None,
    };
    let items = match prop.map(|p| &p.value) {
        None => &[][..],
        Some(Mv::Xml(e)) => &e.children,
        Some(_) => return Some(Err(not_implemented(ru).into())),
    };
    Some(if links {
        links_of(cx, ex, owner, ru, items)
    } else {
        parameters_of(cx, ex, ru, items)
    })
}

fn local(e: &XmlElem) -> &str {
    e.name.rsplit(':').next().unwrap_or_default()
}

fn attr<'a>(e: &'a XmlElem, name: &str) -> Option<&'a str> {
    e.attrs
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

fn fixed(ex: &mut Execution, items: Vec<Value>) -> CallResult<Value> {
    let array = bsl_stdlib::new_array(items);
    Ok(bsl_stdlib::api::new_fixed_array(ex, &array)?)
}

fn parameters_of(cx: &MdCtx, ex: &mut Execution, ru: &str, items: &[XmlElem]) -> CallResult<Value> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        ex.charge(1)?;
        let (Some(name), [value]) = (attr(item, "name"), item.children.as_slice()) else {
            return Err(not_implemented(ru).into());
        };
        let value = value_of(cx, ex, value, ru, true)?;
        out.push(new_item(
            PARAMETER,
            vec![("Имя", Value::from(name)), ("Значение", value)],
        )?);
    }
    fixed(ex, out)
}

fn value_of(
    cx: &MdCtx,
    ex: &mut Execution,
    e: &XmlElem,
    ru: &str,
    nested: bool,
) -> CallResult<Value> {
    if attr(e, "xsi:nil") == Some("true") {
        return Ok(Value::Undefined);
    }
    let text = e.text.as_deref().unwrap_or_default();
    let ty = attr(e, "xsi:type").unwrap_or_default();
    let refused = || not_implemented(&format!("{ru}: {ty}"));
    Ok(match ty {
        "xs:boolean" => match text.trim() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => return Err(refused().into()),
        },
        "xs:string" => Value::from(text),
        "xs:decimal" => Value::Number(Number::parse(text.trim()).ok_or_else(refused)?),
        "xs:dateTime" => parse_date(text.trim()).ok_or_else(refused)?,
        "xr:DesignTimeRef" => design_time_value(&cx.app, ex, text.trim())?
            .ok_or_else(|| not_implemented(&format!("{ru}: {text}")))?,
        "v8:FixedArray" if nested => {
            let mut out = Vec::with_capacity(e.children.len());
            for child in &e.children {
                ex.charge(1)?;
                out.push(value_of(cx, ex, child, ru, false)?);
            }
            fixed(ex, out)?
        }
        _ => return Err(refused().into()),
    })
}

fn links_of(
    cx: &MdCtx,
    ex: &mut Execution,
    owner: Option<Owner>,
    ru: &str,
    items: &[XmlElem],
) -> CallResult<Value> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        ex.charge(1)?;
        let text = |tag: &str| {
            item.children
                .iter()
                .find(|c| local(c) == tag)
                .map(|c| c.text.as_deref().unwrap_or_default())
        };
        let (Some(name), Some(path), Some(mode)) =
            (text("Name"), text("DataPath"), text("ValueChange"))
        else {
            return Err(not_implemented(ru).into());
        };
        let owner = owner.ok_or_else(|| not_implemented(ru))?;
        let Some(path) = data_path(cx, owner, path.trim(), ru)? else {
            continue;
        };
        let mode = bsl_stdlib::api::system_enum_value(LINK_MODE, mode)
            .ok_or_else(|| not_implemented(ru))?;
        out.push(new_item(
            LINK,
            vec![
                ("Имя", Value::from(name)),
                ("ПутьКДанным", Value::from(path.as_str())),
                ("ИзменениеЗначения", mode),
            ],
        )?);
    }
    fixed(ex, out)
}

fn data_path(cx: &MdCtx, owner: Owner, path: &str, ru: &str) -> CallResult<Option<String>> {
    if path.is_empty() {
        return Ok(Some(String::new()));
    }
    let seg: Vec<&str> = path.split('.').collect();
    let (Some(head), Some(rest)) = (seg.get(..2), seg.get(2..)) else {
        return Err(not_implemented(&format!("{ru}: {path}")).into());
    };
    let (obj, tab) = owner;
    let own = cx.model().find_full_name(&head.join("."));
    if !matches!(own, Some(super::MdPath::Object(o)) if o == obj) {
        return Ok(None);
    }
    let def = cx.model().obj(obj);
    Ok(match rest {
        [kind, name] => named(&def.fields, kind, name),
        ["TabularSection", section, kind, name] => tab
            .and_then(|t| def.tabular.get(t))
            .filter(|t| fold_name(&t.name) == fold_name(section))
            .and_then(|t| named(&t.fields, kind, name).map(|f| format!("{}.{f}", t.name))),
        _ => return Err(not_implemented(&format!("{ru}: {path}")).into()),
    })
}

fn named(fields: &[FieldDef], kind: &str, name: &str) -> Option<String> {
    let want = fold_name(name);
    fields
        .iter()
        .find(|f| match f.std {
            Some(std) => kind == "StandardAttribute" && fold_name(std.names().1) == want,
            None => kind != "StandardAttribute" && fold_name(&f.name) == want,
        })
        .map(|f| f.name.clone())
}

pub(super) fn std_property<'a>(
    cx: &'a MdCtx,
    owner: Owner,
    std: Option<StdAttr>,
    en: &str,
) -> Option<&'a Prop> {
    let def = cx.model().obj(owner.0);
    let md = cx
        .cfg_index
        .get(&def.md)
        .and_then(|i| cx.model().config.objects.get(*i))?;
    let declared = match owner.1 {
        None => md.standard_attributes(),
        Some(t) => {
            let id = def.tabular.get(t)?.md;
            match md
                .children
                .iter()
                .find(|c| c.id == id)?
                .prop("StandardAttributes")
            {
                Some(Mv::StandardAttributes(v)) => v,
                _ => return None,
            }
        }
    };
    let want = fold_name(std?.names().1);
    declared
        .iter()
        .find(|a| fold_name(&a.name) == want)
        .and_then(|a| a.props.iter().find(|p| p.name == en))
}

fn type_of(name: &str) -> CallResult<TypeIdx> {
    catalog()
        .find_type(name)
        .ok_or_else(|| HostError::not_implemented(name, "Новый").into())
}

struct Item {
    ty: TypeIdx,
    link: bool,
    props: Vec<(&'static str, Value)>,
}

fn new_item(name: &'static str, props: Vec<(&'static str, Value)>) -> CallResult<Value> {
    Ok(Value::Object(Rc::new(Item {
        ty: type_of(name)?,
        link: name == LINK,
        props,
    })))
}

pub(super) fn new_parameter(name: Value, value: Value) -> CallResult<Value> {
    new_item(PARAMETER, vec![("Имя", name), ("Значение", value)])
}

pub(super) fn parameter_of(o: &bsl_vm::ObjRef) -> Option<(Value, Value)> {
    let item = o.as_any().downcast_ref::<Item>().filter(|i| !i.link)?;
    match item.props.as_slice() {
        [(_, name), (_, value)] => Some((name.clone(), value.clone())),
        _ => None,
    }
}

impl Item {
    fn same(&self, name: &str, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::String(x), Value::String(y)) if self.link && name != "ИзменениеЗначения" => {
                fold_name(&x.to_string_lossy()) == fold_name(&y.to_string_lossy())
            }
            _ => bsl_vm::ops::equal(a, b),
        }
    }
}

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        for (_, v) in &self.props {
            visit.value(v)?;
        }
        Ok(true)
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_name(catalog(), self.ty, m).map_or("", |n| n.1);
        self.props
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| not_implemented(name).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_name(catalog(), self.ty, m).map_or("", |n| n.1);
        Err(super::object::read_only(name).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let name = member_name(catalog(), self.ty, m).map_or("", |n| n.1);
        Err(not_implemented(name).into())
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let id = HostObject::type_id(self);
        Ok(Some(Str::from(
            ex.runtime().types().name(id, ex.script_variant()),
        )))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<Item>()?;
        Some(
            self.ty == other.ty
                && self
                    .props
                    .iter()
                    .zip(&other.props)
                    .all(|((n, a), (_, b))| self.same(n, a, b)),
        )
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(0)
    }
}

fn as_text(ex: &mut Execution, v: Value) -> CallResult<Value> {
    match v {
        Value::Number(_) => Ok(ex.call_global("Строка", &mut [Arg::Val(v)])?),
        v => Ok(v),
    }
}

pub(super) fn register(reg: &mut Registry) {
    super::choice_xdto::register();
    for name in [PARAMETER, LINK] {
        let Some(ty) = catalog().find_type(name) else {
            continue;
        };
        let ctor = move |ex: &mut Execution, args: &mut [Arg]| -> CallResult<Value> {
            let text = |v: &Value, n: usize| match v {
                Value::String(_) => Ok(()),
                _ => Err(HostError::text(
                    &format!("Неверный тип параметра ({n})"),
                    &format!("Invalid parameter type ({n})"),
                )),
            };
            let first = arg_value(ex, args, 0)?;
            let first = as_text(ex, first)?;
            text(&first, 1)?;
            let second = arg_value(ex, args, 1)?;
            if name == PARAMETER {
                return new_item(name, vec![("Имя", first), ("Значение", second)]);
            }
            let second = as_text(ex, second)?;
            text(&second, 2)?;
            let mode = match args.get(2) {
                None | Some(Arg::Omitted) => {
                    bsl_stdlib::api::system_enum_value(LINK_MODE, "Clear").unwrap_or_default()
                }
                Some(_) => arg_value(ex, args, 2)?,
            };
            let modes = ["Clear", "DontChange"]
                .map(|m| bsl_stdlib::api::system_enum_value(LINK_MODE, m).unwrap_or_default());
            if !modes.iter().any(|m| bsl_vm::ops::equal(m, &mode)) {
                return Err(super::type_mismatch(3).into());
            }
            new_item(
                name,
                vec![
                    ("Имя", first),
                    ("ПутьКДанным", second),
                    ("ИзменениеЗначения", mode),
                ],
            )
        };
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(ctor)),
            },
        );
    }
}
