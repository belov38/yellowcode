use crate::Application;
use brace::Guid;
use bsl_vm::{Arg, Execution, Value};
use md_model::{MdKind, Value as MdValue};
use query::SourceField;
use query_ir::schema::QuerySchema;
use query_ir::{QFieldId, QTableId};
use std::collections::{HashMap, HashSet};

pub(super) struct OffSet {
    off: HashSet<Guid>,
}

impl OffSet {
    pub(super) fn new(app: &Application, ex: &mut Execution) -> OffSet {
        let model = app.model();
        let mut cover: HashMap<Guid, bool> = HashMap::new();
        for o in model.config.of_kind(MdKind::FunctionalOption) {
            let Some(MdValue::RefList(content)) = o.prop("Content") else {
                continue;
            };
            if content.is_empty() {
                continue;
            }
            let on = option_on(app, ex, &o.name, o.prop("Location"));
            for r in content.iter() {
                if let Some(id) = r.id {
                    let e = cover.entry(id).or_insert(false);
                    *e |= on;
                }
            }
        }
        OffSet {
            off: cover
                .into_iter()
                .filter_map(|(id, on)| (!on).then_some(id))
                .collect(),
        }
    }

    fn is_off(&self, id: Option<Guid>) -> bool {
        id.is_some_and(|g| self.off.contains(&g))
    }

    fn table_off(&self, schema: &QuerySchema, mut t: QTableId) -> bool {
        for _ in 0..8 {
            let q = schema.table(t);
            if self.is_off(q.object) {
                return true;
            }
            match q.owner {
                Some(o) => t = o,
                None => return false,
            }
        }
        false
    }

    fn field_off(&self, schema: &QuerySchema, t: QTableId, f: QFieldId) -> bool {
        if self.table_off(schema, t) {
            return true;
        }
        let Some(field) = schema.field(t, f) else {
            return false;
        };
        if self.is_off(field.md) {
            return true;
        }
        let ty = &field.ty;
        let primitive =
            ty.boolean || ty.number.is_some() || ty.string.is_some() || ty.date.is_some();
        !primitive
            && !ty.refs.is_empty()
            && ty.others.is_empty()
            && ty
                .refs
                .iter()
                .all(|r| self.off.contains(&schema.ref_info(*r).object))
    }

    pub(super) fn source_off(&self, schema: &QuerySchema, s: &SourceField) -> bool {
        self.field_off(schema, s.table, s.field)
            || s.derefs.iter().any(|step| {
                !step.is_empty() && step.iter().all(|(t, f)| self.field_off(schema, *t, *f))
            })
    }
}

fn option_on(
    app: &Application,
    ex: &mut Execution,
    name: &str,
    location: Option<&MdValue>,
) -> bool {
    let Some(MdValue::Ref(place)) = location else {
        return true;
    };
    let model = app.model();
    let constant = place
        .id
        .and_then(|id| model.by_uuid(id))
        .map(|o| model.obj(o).kind == crate::model::ObjKind::Constant)
        .unwrap_or_else(|| place.name.starts_with("Constant."));
    if !constant {
        return true;
    }
    !matches!(
        ex.call_global(
            "ПолучитьФункциональнуюОпцию",
            &mut [Arg::Val(Value::from(name))]
        ),
        Ok(Value::Bool(false))
    )
}
