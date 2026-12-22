use super::{ObjectInstance, StdAttr};
use crate::model::FieldDef;
use bsl_prim::Number;
use bsl_vm::{CallResult, Execution, Value};
use md_model::{Prop, TypedValue, Value as Mv};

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
        let given = bsl_stdlib::structure_fields(data).is_some();
        let model = self.app.model();
        let def = model.obj(self.obj);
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
                Some(t) => self.fill_value(ex, f, t)?,
                None => Value::Undefined,
            };
            let from_data = of
                .from_data
                .unwrap_or(matches!(f.std, Some(StdAttr::Owner | StdAttr::Parent)));
            let key = (given && from_data)
                .then(|| {
                    bsl_stdlib::structure_get(data, en)
                        .or_else(|| bsl_stdlib::structure_get(data, ru))
                })
                .flatten();
            let is_key = key.is_some();
            let value = key.unwrap_or(fill);
            if matches!(value, Value::Undefined) || self.hidden(i) || !fillable(f) {
                continue;
            }
            let td = crate::values::typedesc::description_of(&self.app, ex, &f.types)?;
            let empty = bsl_stdlib::cast_value(ex, &td, Value::Undefined)?;
            let cast = bsl_stdlib::cast_value(ex, &td, value.clone())?;
            if bsl_vm::ops::equal(&cast, &empty) || (!is_key && cast.type_id() != value.type_id()) {
                continue;
            }
            if bsl_vm::ops::equal(&self.attr(ex, i)?, &empty) {
                self.assign(ex, i, cast)?;
            }
        }
        Ok(())
    }

    fn fill_value(&self, ex: &mut Execution, f: &FieldDef, t: &TypedValue) -> CallResult<Value> {
        let value = match t {
            TypedValue::Nil => Some(Value::Undefined),
            TypedValue::Bool(b) => Some(Value::Bool(*b)),
            TypedValue::Str(s) => Some(Value::from(s.as_str())),
            TypedValue::Number(n) => Number::parse(n.trim()).map(Value::Number),
            TypedValue::Date(d) => crate::meta::parse_date(d.trim()),
            TypedValue::DesignTimeRef(r) => {
                crate::meta::design_time_value(&self.app, ex, r.trim())?
            }
            TypedValue::EmptyTypeDescription | TypedValue::FixedArray(_) => None,
        };
        value.ok_or_else(|| {
            self.not_implemented(&format!("Заполнить: значение заполнения {}", f.name))
                .into()
        })
    }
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
