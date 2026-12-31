use std::collections::BTreeSet;

use bsl_prim::fold_name;
use bsl_vm::Execution;
use md_model::MdObject;

use super::dlist::MainTable;
use super::query::QueryError;
use super::rights::ClosedFields;
use super::rows::{FilterNode, FilterValue};

pub(crate) fn closes_something(ex: &mut Execution) -> bool {
    let Some(app) = appobj::application(ex) else {
        return false;
    };
    app.closes_something(ex)
}

pub(crate) fn closed(ex: &mut Execution, text: &str) -> Result<ClosedFields, QueryError> {
    if !closes_something(ex) {
        return Ok(ClosedFields::default());
    }
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let query = ex.construct_by_name("Запрос", &mut []).map_err(code)?;
    let columns = match appobj::query_closed_columns(ex, &query, text) {
        Some(Ok(columns)) => columns,
        Some(Err(e)) => {
            let error = ex.call_error(e);
            eprintln!(
                "yellowcode: the query of a list is not made out for its closed columns: {}",
                super::exc_text(&error)
            );
            if !names_closed(ex, text) {
                return Ok(ClosedFields::default());
            }
            return Err(QueryError::Unobserved(
                "a list whose query is not made out and may give a field closed to its user".into(),
            ));
        }
        None => {
            return Err(QueryError::Unobserved(
                "the columns of the query of a list its user does not see".into(),
            ));
        }
    };
    let closed: BTreeSet<String> = (columns.iter())
        .filter(|(_, closed)| *closed)
        .map(|(name, _)| fold_name(name))
        .collect();
    Ok(ClosedFields::of(closed))
}

fn names_closed(ex: &mut Execution, text: &str) -> bool {
    let Some(app) = appobj::application(ex) else {
        return true;
    };
    let words: BTreeSet<String> = (text.split(|c: char| !(c.is_alphanumeric() || c == '_')))
        .filter(|w| !w.is_empty())
        .flat_map(|w| {
            let standard = super::rights::standard_attr_en(w).map(fold_name);
            std::iter::once(fold_name(w)).chain(standard)
        })
        .collect();
    let every = text.contains('*');
    (app.model().config.objects.iter()).any(|o| {
        let named = words.contains(&fold_name(&o.name));
        let closed = super::rights::closed_fields(&app, ex, o);
        let hit = closed.any_of(&words) || (every && named && !closed.is_empty());
        if hit {
            eprintln!(
                "yellowcode: it names what is closed of {} {}: {}",
                o.kind.as_str(),
                o.name,
                closed.among(&words)
            );
        }
        hit
    })
}

pub(crate) fn of_object(ex: &mut Execution, o: &MdObject) -> ClosedFields {
    let Some(app) = appobj::application(ex) else {
        return ClosedFields::default();
    };
    if !closes_something(ex) {
        return ClosedFields::default();
    }
    super::rights::closed_fields(&app, ex, o)
}

pub(crate) fn closes(ex: &mut Execution, t: &MainTable, path: &str) -> Result<bool, QueryError> {
    if t.closes_path(path) {
        return Ok(true);
    }
    if !path.contains('.') || !closes_something(ex) {
        return Ok(false);
    }
    let prelude = t.own.as_ref().map_or("", |o| o.prelude.as_str());
    let from = super::rows::source_of(t);
    let text = format!("{prelude}ВЫБРАТЬ Вл.{path} КАК П ИЗ {from} КАК Вл");
    Ok(closed(ex, &text)?.has(None, "П"))
}

pub(crate) fn closed_of(ex: &mut Execution, t: &MainTable, paths: &[&str]) -> Vec<bool> {
    let mut out: Vec<bool> = paths.iter().map(|p| t.closes_path(p)).collect();
    if !closes_something(ex) {
        return out;
    }
    let deep: Vec<usize> = (0..paths.len())
        .filter(|&k| !out[k] && paths[k].contains('.'))
        .collect();
    if deep.is_empty() {
        return out;
    }
    let prelude = t.own.as_ref().map_or("", |o| o.prelude.as_str());
    let from = super::rows::source_of(t);
    let columns: Vec<String> = (deep.iter())
        .map(|k| format!("Вл.{} КАК П{k}", paths[*k]))
        .collect();
    let text = format!("{prelude}ВЫБРАТЬ {} ИЗ {from} КАК Вл", columns.join(", "));
    let all = closed(ex, &text);
    for k in deep {
        out[k] = match &all {
            Ok(names) => names.has(None, &format!("П{k}")),
            Err(_) => closes(ex, t, paths[k]).unwrap_or(true),
        };
    }
    out
}

fn hides(
    ex: &mut Execution,
    t: &MainTable,
    path: &str,
    field_of: &dyn Fn(&str) -> Option<String>,
) -> Result<bool, QueryError> {
    match field_of(path) {
        Some(field) => Ok(t.closes_path(path) || closes(ex, t, &field)?),
        None => closes(ex, t, path),
    }
}

pub(crate) fn open_filter(
    ex: &mut Execution,
    t: &MainTable,
    nodes: &[FilterNode],
    field_of: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<FilterNode>, QueryError> {
    let mut out = Vec::new();
    for n in nodes {
        out.push(match n {
            FilterNode::Item { field, right, .. } => {
                let other = match right {
                    FilterValue::Field(other) => hides(ex, t, other, field_of)?,
                    FilterValue::None
                    | FilterValue::One(..)
                    | FilterValue::List(_)
                    | FilterValue::Nested(..) => false,
                };
                if other || hides(ex, t, field, field_of)? {
                    continue;
                }
                n.clone()
            }
            FilterNode::Group { kind, items } => FilterNode::Group {
                kind: kind.clone(),
                items: open_filter(ex, t, items, field_of)?,
            },
            FilterNode::Fixed(items) => FilterNode::Fixed(open_filter(ex, t, items, field_of)?),
        });
    }
    Ok(out)
}
