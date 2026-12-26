use super::{ObjectInstance, StdAttr};
use crate::Application;
use crate::model::{FieldDef, ObjId};
use bsl_prim::Number;
use bsl_vm::{CallResult, Execution, HostError, Value};
use md_model::{Prop, TypedValue, Value as Mv};
use std::sync::Arc;

#[derive(Default)]
struct Declared<'a> {
    from_data: Option<bool>,
    value: Option<&'a TypedValue>,
}

fn declared(props: &[Prop]) -> Declared<'_> {
    let find = |name: &str| props.iter().find(|p| p.name == name).map(|p| &p.value);
    Declared {
        from_data: match find("FillFromFillingValue") {
            Some(Mv::Bool(b)) => Some(*b),
            Some(Mv::Text(t)) => Some(t == "true"),
            _ => None,
        },
        value: match find("FillValue") {
            Some(Mv::Typed(t)) => Some(t),
            _ => None,
        },
    }
}

impl ObjectInstance {
    pub(super) fn fill_fields(&self, ex: &mut Execution, data: &Value) -> CallResult<()> {
        fill_into(ex, &self.app, self.obj, data, self)
    }
}

pub(crate) trait Filled {
    fn now(&self, ex: &mut Execution, i: usize) -> CallResult<Option<Value>>;
    fn put(&self, ex: &mut Execution, i: usize, v: Value) -> CallResult<()>;
    fn unseen(&self, what: &str) -> HostError;
}

impl Filled for ObjectInstance {
    fn now(&self, ex: &mut Execution, i: usize) -> CallResult<Option<Value>> {
        if self.hidden(i) {
            return Ok(None);
        }
        self.attr(ex, i).map(Some)
    }
    fn put(&self, ex: &mut Execution, i: usize, v: Value) -> CallResult<()> {
        self.assign(ex, i, v)
    }
    fn unseen(&self, what: &str) -> HostError {
        self.not_implemented(what)
    }
}

pub(crate) fn fill_into(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    data: &Value,
    filled: &dyn Filled,
) -> CallResult<()> {
    let given = bsl_stdlib::structure_fields(data).is_some();
    let model = app.model();
    let def = model.obj(obj);
    let md = model.config.object(def.md);
    for (i, f) in def.fields.iter().enumerate() {
        let en = f.std.map_or(f.name.as_str(), |s| s.names().1);
        let ru = f.std.map_or(f.name.as_str(), |s| s.names().0);
        let of = match f.std {
            Some(_) => md
                .and_then(|m| m.standard_attributes().iter().find(|s| s.name == en))
                .map(|s| declared(&s.props)),
            None => {
                f.md.and_then(|id| md?.children.iter().find(|c| c.id == id))
                    .map(|c| declared(&c.props))
            }
        }
        .unwrap_or_default();
        let fill = match of.value {
            Some(t) => fill_value(ex, app, f, t, filled)?,
            None if f.std.is_none() && string_of_several(f) => Value::from(""),
            None => Value::Undefined,
        };
        let from_data = of
            .from_data
            .unwrap_or(matches!(f.std, Some(StdAttr::Owner | StdAttr::Parent)));
        let key = (given && from_data)
            .then(|| {
                bsl_stdlib::structure_get(data, en).or_else(|| bsl_stdlib::structure_get(data, ru))
            })
            .flatten();
        let is_key = key.is_some();
        let value = key.unwrap_or(fill);
        if matches!(value, Value::Undefined) || !fillable(f) {
            continue;
        }
        let Some(now) = filled.now(ex, i)? else {
            continue;
        };
        let td = crate::values::typedesc::description_of(app, ex, &f.types)?;
        let empty = bsl_stdlib::cast_value(ex, &td, Value::Undefined)?;
        let cast = bsl_stdlib::cast_value(ex, &td, value.clone())?;
        if bsl_vm::ops::equal(&cast, &empty) || (!is_key && cast.type_id() != value.type_id()) {
            continue;
        }
        if bsl_vm::ops::equal(&now, &empty) {
            filled.put(ex, i, cast)?;
        }
    }
    Ok(())
}

fn fill_value(
    ex: &mut Execution,
    app: &Arc<Application>,
    f: &FieldDef,
    t: &TypedValue,
    filled: &dyn Filled,
) -> CallResult<Value> {
    let value = value_of(app, ex, t)?;
    value.ok_or_else(|| {
        filled
            .unseen(&format!("Заполнить: значение заполнения {}", f.name))
            .into()
    })
}

fn value_of(
    app: &Arc<Application>,
    ex: &mut Execution,
    t: &TypedValue,
) -> CallResult<Option<Value>> {
    Ok(match t {
        TypedValue::Nil => Some(Value::Undefined),
        TypedValue::Bool(b) => Some(Value::Bool(*b)),
        TypedValue::Str(s) => Some(Value::from(s.as_str())),
        TypedValue::Number(n) => Number::parse(n.trim()).map(Value::Number),
        TypedValue::Date(d) => crate::meta::parse_date(d.trim()),
        TypedValue::DesignTimeRef(r) => crate::meta::design_time_value(app, ex, r.trim())?,
        TypedValue::EmptyTypeDescription | TypedValue::FixedArray(_) => None,
    })
}

fn string_of_several(f: &FieldDef) -> bool {
    f.types.single().is_none() && f.types.atoms.contains(&crate::model::TypeAtom::String)
}

pub(crate) enum OfNew {
    Value(Value),
    Predefined(ObjId, String),
    Unread(String),
}

pub(crate) fn of_new_record(
    app: &Arc<Application>,
    ex: &mut Execution,
    md: Option<&md_model::MdObject>,
    f: &FieldDef,
    empty: Value,
) -> CallResult<OfNew> {
    let props = match f.std {
        None => {
            f.md.and_then(|id| md?.children.iter().find(|c| c.id == id))
                .map(|c| &c.props)
        }
        Some(s) => md
            .and_then(|m| (m.standard_attributes().iter()).find(|a| a.name == s.names().1))
            .map(|a| &a.props),
    };
    let Some(props) = props else {
        return Ok(OfNew::Value(empty));
    };
    let Some(t) = declared(props).value else {
        return Ok(OfNew::Value(if f.std.is_none() && string_of_several(f) {
            Value::from("")
        } else {
            empty
        }));
    };
    if let TypedValue::DesignTimeRef(r) = t
        && let Some((obj, item)) = crate::meta::predefined_of(app, r.trim())
    {
        if matches!(f.types.single(), Some(crate::model::TypeAtom::AnyRef(_))) {
            return Ok(OfNew::Value(empty));
        }
        return Ok(OfNew::Predefined(obj, item));
    }
    let Some(value) = value_of(app, ex, t)? else {
        return Ok(OfNew::Unread(format!("{t:?}")));
    };
    if matches!(value, Value::Undefined) {
        return Ok(OfNew::Value(empty));
    }
    Ok(OfNew::Value(of_the_type(app, ex, f, value, empty)?))
}

pub(crate) fn of_the_type(
    app: &Arc<Application>,
    ex: &mut Execution,
    f: &FieldDef,
    value: Value,
    empty: Value,
) -> CallResult<Value> {
    let td = crate::values::typedesc::description_of(app, ex, &f.types)?;
    let cast = bsl_stdlib::cast_value(ex, &td, value.clone())?;
    Ok(if cast.type_id() == value.type_id() {
        cast
    } else {
        empty
    })
}

fn fillable(f: &FieldDef) -> bool {
    match f.std {
        None => true,
        Some(s) => matches!(
            s,
            StdAttr::Code
                | StdAttr::Description
                | StdAttr::Parent
                | StdAttr::Owner
                | StdAttr::DeletionMark
                | StdAttr::Date
                | StdAttr::Number
        ),
    }
}
