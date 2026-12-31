use super::object::{info, number, read_only};
use super::props::{design_time_ref, resolve_full};
use super::{MdCtx, MdKey, MdPath, arg_value, fold, no_field, not_implemented, value_of};
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, Value};
use md_model::{Value as Mv, XmlElem};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
struct Desc {
    types: String,
    values: String,
    filter_value: (String, String),
    fields: [String; 9],
}

const FIELDS: [&str; 9] = [
    "полеключа",
    "полеотборавидов",
    "полепутикданным",
    "полеиспользованиямножественныхзначений",
    "полеобъекта",
    "полевида",
    "полезначения",
    "полеключамножественныхзначений",
    "полепорядкамножественныхзначений",
];

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn child<'a>(e: &'a XmlElem, name: &str) -> Option<&'a XmlElem> {
    e.children.iter().find(|c| local(&c.name) == name)
}

fn attr<'a>(e: &'a XmlElem, name: &str) -> Option<&'a str> {
    e.attrs
        .iter()
        .find(|(k, _)| local(k) == name)
        .map(|(_, v)| v.as_str())
}

fn text_of(e: &XmlElem, name: &str) -> Option<String> {
    child(e, name).and_then(|c| c.text.clone())
}

fn parse(e: &XmlElem) -> Option<Vec<Desc>> {
    e.children
        .iter()
        .map(|c| {
            if local(&c.name) != "Characteristic" {
                return None;
            }
            let t = child(c, "CharacteristicTypes")?;
            let v = child(c, "CharacteristicValues")?;
            let fv = child(t, "TypesFilterValue")?;
            Some(Desc {
                types: attr(t, "from")?.to_owned(),
                values: attr(v, "from")?.to_owned(),
                filter_value: (
                    attr(fv, "type").unwrap_or_default().to_owned(),
                    fv.text.clone().unwrap_or_default(),
                ),
                fields: [
                    text_of(t, "KeyField")?,
                    text_of(t, "TypesFilterField")?,
                    text_of(t, "DataPathField")?,
                    text_of(t, "MultipleValuesUseField")?,
                    text_of(v, "ObjectField")?,
                    text_of(v, "TypeField")?,
                    text_of(v, "ValueField")?,
                    text_of(v, "MultipleValuesKeyField")?,
                    text_of(v, "MultipleValuesOrderField")?,
                ],
            })
        })
        .collect()
}

pub(crate) fn characteristics(cx: &Arc<MdCtx>, path: MdPath, ru: &str) -> CallResult<Value> {
    if !matches!(path, MdPath::Object(_)) {
        return Err(not_implemented(ru).into());
    }
    let inf = info(cx, path).ok_or_else(|| no_field(ru))?;
    let items = match inf.props.iter().find(|p| p.name == "Characteristics") {
        Some(p) => match &p.value {
            Mv::Xml(e) => parse(e).ok_or_else(|| not_implemented(ru))?,
            _ => return Err(not_implemented(ru).into()),
        },
        None => return Err(not_implemented(ru).into()),
    };
    Ok(Value::Object(Rc::new(Descs {
        cx: cx.clone(),
        items: items.into_iter().map(Rc::new).collect(),
    })))
}

fn type_of(cx: &MdCtx, ru: &str) -> TypeId {
    cx.catalog
        .find_type(ru)
        .map_or(cx.t_obj, TypeId::of_catalog)
}

fn name_of(cx: &MdCtx, type_ru: &str, m: MemberId) -> Option<String> {
    let t = cx.catalog.find_type(type_ru)?;
    super::member_name(cx.catalog, t, m).map(|(_, ru, _)| fold(ru))
}

struct Descs {
    cx: Arc<MdCtx>,
    items: Vec<Rc<Desc>>,
}

struct DescObj {
    cx: Arc<MdCtx>,
    d: Rc<Desc>,
}

struct Field {
    cx: Arc<MdCtx>,
    name: String,
}

const DESCS: &str = "ОписанияХарактеристик";
const DESC: &str = "ОписаниеХарактеристик";
const FIELD: &str = "Поле";

impl Descs {
    fn item(&self, i: usize) -> Option<Value> {
        self.items.get(i).map(|d| {
            Value::Object(Rc::new(DescObj {
                cx: self.cx.clone(),
                d: d.clone(),
            }))
        })
    }

    fn position(&self, v: &Value) -> Option<usize> {
        let Value::Object(o) = v else { return None };
        let d = o.as_any().downcast_ref::<DescObj>()?;
        self.items.iter().position(|x| Rc::ptr_eq(x, &d.d))
    }
}

pub(super) fn has(v: &dyn std::any::Any) -> bool {
    v.is::<Descs>() || v.is::<DescObj>() || v.is::<Field>()
}

impl HostObject for Descs {
    fn type_id(&self) -> TypeId {
        type_of(&self.cx, DESCS)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(no_field(&m.0.to_string()).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(read_only(&m.0.to_string()).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match name_of(&self.cx, DESCS, m).as_deref() {
            Some("количество") => Ok(number(self.items.len())),
            Some("получить") => {
                let v = arg_value(ex, args, 0)?;
                let Value::Number(n) = &v else {
                    return Err(super::props::type_mismatch(1).into());
                };
                let range = || HostError::key(bsl_stdlib::bind::msg::RANGE);
                let i = usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| range())?;
                self.item(i).ok_or_else(|| range().into())
            }
            Some("индекс") => {
                let v = arg_value(ex, args, 0)?;
                Ok(match self.position(&v) {
                    Some(i) => number(i),
                    None => Value::from(-1_i64),
                })
            }
            _ => Err(not_implemented(&m.0.to_string()).into()),
        }
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i).ok_or_else(|| no_field(&i.to_string()).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("")))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Descs>()
                .is_some_and(|o| o.items == self.items),
        )
    }
}

fn field_name(cx: &MdCtx, full: &str) -> Option<String> {
    let seg: Vec<&str> = full.split('.').collect();
    let model = cx.model();
    if let [kind, name, role, std] = seg.as_slice()
        && role.eq_ignore_ascii_case("StandardAttribute")
    {
        let Some(MdPath::Object(o)) = resolve_full(cx, &format!("{kind}.{name}")) else {
            return None;
        };
        return model
            .obj(o)
            .fields
            .iter()
            .find(|f| f.std.is_some_and(|s| s.names().1.eq_ignore_ascii_case(std)))
            .map(|f| f.name.clone());
    }
    match resolve_full(cx, full)? {
        MdPath::Field(o, None, i) => model.obj(o).fields.get(i).map(|f| f.name.clone()),
        _ => None,
    }
}

impl HostObject for DescObj {
    fn type_id(&self) -> TypeId {
        type_of(&self.cx, DESC)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some(name) = name_of(&self.cx, DESC, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        let d = &self.d;
        match name.as_str() {
            "видыхарактеристик" | "значенияхарактеристик" => {
                let full = if name == "видыхарактеристик" {
                    &d.types
                } else {
                    &d.values
                };
                let p = resolve_full(&self.cx, full).ok_or_else(|| not_implemented(&name))?;
                Ok(value_of(&self.cx, ex, MdKey::Path(p)))
            }
            "значениеотборавидов" => {
                let (ty, text) = &d.filter_value;
                if local(ty) != "DesignTimeRef" {
                    return Err(not_implemented(&name).into());
                }
                design_time_ref(&self.cx.app, ex, text)?
                    .ok_or_else(|| not_implemented(&name).into())
            }
            f => {
                let i = FIELDS
                    .iter()
                    .position(|x| *x == f)
                    .ok_or_else(|| not_implemented(&name))?;
                let full = d.fields.get(i).ok_or_else(|| not_implemented(&name))?;
                let field = field_name(&self.cx, full).ok_or_else(|| not_implemented(&name))?;
                Ok(Value::Object(Rc::new(Field {
                    cx: self.cx.clone(),
                    name: field,
                })))
            }
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(read_only(&m.0.to_string()).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(&m.0.to_string()).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(DESC)))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<DescObj>()
                .is_some_and(|o| o.d == self.d),
        )
    }
}

impl HostObject for Field {
    fn type_id(&self) -> TypeId {
        type_of(&self.cx, FIELD)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match name_of(&self.cx, FIELD, m).as_deref() {
            Some("имя") => Ok(Value::from(self.name.as_str())),
            _ => Err(no_field(&m.0.to_string()).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(read_only(&m.0.to_string()).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(&m.0.to_string()).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.name.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Field>()
                .is_some_and(|o| o.name == self.name),
        )
    }
}
