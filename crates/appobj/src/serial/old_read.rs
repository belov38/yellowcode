use crate::Application;
use crate::model::{FieldDef, ObjId, ObjKind, StdAttr, TypeAtom};
use crate::objects::ObjectInstance;
use crate::types::Category;
use crate::values::refs::{RefValue, ref_value};
use bsl_vm::{AppXdtoProp, AppXdtoValue, Arg, CallResult, Execution, HostError, TypeId, Value};
use ibschema::values::RefId;

fn refused(app: &Application, obj: ObjId, what: &str) -> HostError {
    let def = app.model().obj(obj);
    let kind = if def.kind == ObjKind::Document {
        "ДокументОбъект"
    } else {
        "СправочникОбъект"
    };
    HostError::not_implemented(
        &format!("{kind}.{}", def.name),
        &format!("ПрочитатьXML: {what}"),
    )
}

fn field_value(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    f: &FieldDef,
    v: &AppXdtoValue,
) -> CallResult<Value> {
    let t = match (v, f.types.single()) {
        (AppXdtoValue::Value { value, typed: true }, _) => return Ok(value.clone()),
        (AppXdtoValue::Text(_), Some(TypeAtom::Bool)) => TypeId::BOOL,
        (AppXdtoValue::Text(_), Some(TypeAtom::Number)) => TypeId::NUMBER,
        (AppXdtoValue::Text(_), Some(TypeAtom::String)) => TypeId::STRING,
        (AppXdtoValue::Text(_), Some(TypeAtom::Date)) => TypeId::DATE,
        (AppXdtoValue::Text(_), Some(TypeAtom::Ref(target))) => app
            .types()
            .and_then(|ty| ty.type_of(*target, Category::Ref))
            .ok_or_else(|| refused(app, obj, &format!("тип поля «{}»", f.name)))?,
        _ => return Err(refused(app, obj, &format!("значение поля «{}»", f.name)).into()),
    };
    let AppXdtoValue::Text(text) = v else {
        return Err(refused(app, obj, &format!("значение поля «{}»", f.name)).into());
    };
    Ok(bsl_stdlib::from_xml_string(ex, t, text)?)
}

fn expected(app: &Application, obj: ObjId) -> Vec<(String, Option<usize>)> {
    let def = app.model().obj(obj);
    let pos = |a: StdAttr| def.fields.iter().position(|f| f.std == Some(a));
    let stds: Vec<StdAttr> = if def.kind == ObjKind::Document {
        vec![
            StdAttr::Ref,
            StdAttr::DeletionMark,
            StdAttr::Date,
            StdAttr::Number,
            StdAttr::Posted,
        ]
    } else {
        let mut v = vec![StdAttr::Ref, StdAttr::DeletionMark];
        if !def.behavior.owners.is_empty() {
            v.push(StdAttr::Owner);
        }
        v.extend([StdAttr::Code, StdAttr::Description]);
        v
    };
    let mut out: Vec<(String, Option<usize>)> = stds
        .into_iter()
        .map(|a| (a.names().1.to_string(), pos(a)))
        .collect();
    out.extend(
        def.fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.std.is_none())
            .map(|(i, f)| (f.name.clone(), Some(i))),
    );
    out.extend(def.tabular.iter().map(|t| (t.name.clone(), None)));
    out
}

pub(crate) fn read(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    props: Vec<AppXdtoProp>,
) -> CallResult<Value> {
    let def = app.model().obj(obj);
    if !matches!(def.kind, ObjKind::Document | ObjKind::Catalog) || def.behavior.hierarchical {
        return Err(refused(app, obj, "объект этого вида").into());
    }
    let names = expected(app, obj);
    let order_ok = props.len() == names.len()
        && props
            .iter()
            .zip(&names)
            .all(|(p, (n, _))| p.ns.is_none() && p.name == *n);
    if !order_ok {
        return Err(refused(app, obj, "состав или порядок свойств").into());
    }
    let id = match props.first().map(|p| &p.value) {
        Some(AppXdtoValue::Text(t)) => brace::Guid::parse(t.trim())
            .map(RefId::from_uuid)
            .ok_or_else(|| refused(app, obj, "ссылка"))?,
        _ => return Err(refused(app, obj, "ссылка").into()),
    };
    if id.is_nil() {
        return Err(refused(app, obj, "пустая ссылка").into());
    }
    let r = ref_value(app, RefValue { obj, id })?;
    let mut no_args: [Arg; 0] = [];
    let o = ex.call_method(&r, "ПолучитьОбъект", &mut no_args, true)?;
    if matches!(o, Value::Undefined) {
        return Err(refused(app, obj, "объект, которого нет в базе").into());
    }
    let inst = o
        .as_object()
        .and_then(|x| x.as_any().downcast_ref::<ObjectInstance>())
        .ok_or_else(|| refused(app, obj, "объект"))?;
    for (p, (_, field)) in props.iter().zip(&names).skip(1) {
        match field {
            Some(i) => {
                let f = def
                    .fields
                    .get(*i)
                    .ok_or_else(|| refused(app, obj, "поле"))?;
                let v = field_value(ex, app, obj, f, &p.value)?;
                if f.std == Some(StdAttr::Posted) {
                    let posted = matches!(v, Value::Bool(true));
                    inst.set_posted(posted)?;
                } else if f.std.is_some() && bsl_vm::ops::equal(&inst.attr(ex, *i)?, &v) {
                } else {
                    inst.assign(ex, *i, v)?;
                }
            }
            None => read_section(ex, app, obj, inst, p)?,
        }
    }
    Ok(o.clone())
}

fn read_section(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    inst: &ObjectInstance,
    p: &AppXdtoProp,
) -> CallResult<()> {
    let def = app.model().obj(obj);
    let (k, t) = def
        .tabular
        .iter()
        .enumerate()
        .find(|(_, t)| t.name == p.name)
        .ok_or_else(|| refused(app, obj, "табличная часть"))?;
    let rows: &[AppXdtoProp] = match &p.value {
        AppXdtoValue::Object(rows) => rows,
        AppXdtoValue::Text(s) if s.trim().is_empty() => &[],
        _ => return Err(refused(app, obj, &format!("табличная часть «{}»", t.name)).into()),
    };
    let fields: Vec<&FieldDef> = t
        .fields
        .iter()
        .filter(|f| f.std != Some(StdAttr::LineNumber))
        .collect();
    let mut lines = Vec::with_capacity(rows.len());
    for (n, row) in rows.iter().enumerate() {
        ex.charge(1)?;
        let AppXdtoValue::Object(cells) = &row.value else {
            return Err(refused(app, obj, "строка табличной части").into());
        };
        if row.name != "Row"
            || cells.len() != fields.len()
            || cells.iter().zip(&fields).any(|(c, f)| c.name != f.name)
        {
            return Err(refused(app, obj, "строка табличной части").into());
        }
        let mut line = Vec::with_capacity(t.fields.len());
        let mut cell = cells.iter();
        for f in &t.fields {
            let v = if f.std == Some(StdAttr::LineNumber) {
                Value::Number(bsl_prim::Number::from_i64(
                    i64::try_from(n + 1).unwrap_or(i64::MAX),
                ))
            } else {
                let c = cell
                    .next()
                    .ok_or_else(|| refused(app, obj, "строка табличной части"))?;
                let v = field_value(ex, app, obj, f, &c.value)?;
                crate::values::typedesc::cast_to_field(app, ex, f, v)?
            };
            line.push(v);
        }
        lines.push(line);
    }
    let tab = inst
        .state
        .borrow()
        .tabular
        .get(k)
        .cloned()
        .ok_or_else(|| refused(app, obj, "табличная часть"))?;
    tab.replace(lines);
    Ok(())
}
