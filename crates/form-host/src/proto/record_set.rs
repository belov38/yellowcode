use bsl_vm::{Execution, Value};

use super::call::{Before, row_text, write_diff, write_filter_val};
use super::descr::{BOOLEAN, Descr, FieldKind, Structure, VALUE_LIST};
use super::query::{QueryError, value_text, write_collection_of, write_field_value, write_value};
use crate::data::FormColl;
use crate::record_set::{data_of, field, filter_of, item_of};

fn unobserved(what: String) -> QueryError {
    QueryError::Unobserved(what)
}

fn filter_fields(
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
) -> Result<Vec<String>, QueryError> {
    let name = format!("{path}.Filter");
    let st = d
        .structure(&name)
        .ok_or_else(|| unobserved(format!("structure {name}")))?;
    let filter = filter_of(c).ok_or_else(|| unobserved(format!("the filter of {path}")))?;
    let mut out = Vec::with_capacity(st.fields.len());
    for f in &st.fields {
        let field_name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
        let item = item_of(&filter, field_name)
            .ok_or_else(|| unobserved(format!("the item {field_name} of the filter of {path}")))?;
        let FieldKind::Object(sub) = &f.ty else {
            return Err(unobserved(format!(
                "the item {field_name} of the filter of {path}"
            )));
        };
        let parts = d
            .structure(sub)
            .ok_or_else(|| unobserved(format!("structure {sub}")))?;
        out.push(filter_item(ex, parts, &item)?);
    }
    Ok(out)
}

fn filter_item(ex: &mut Execution, parts: &Structure, item: &Value) -> Result<String, QueryError> {
    let mut one = String::from("<uo:v>");
    for part in &parts.fields {
        let name = part
            .name_ru
            .as_deref()
            .or(part.name.as_deref())
            .unwrap_or("");
        let v = field(item, name);
        let FieldKind::Value(ty) = &part.ty else {
            return Err(unobserved(format!(
                "the field {name} of an item of a filter"
            )));
        };
        match name {
            "Значение"
                if ty.ids.iter().any(|t| t == BOOLEAN)
                    && ty.ids.iter().all(|t| t == BOOLEAN || t == VALUE_LIST) =>
            {
                let on = matches!(v, Value::Bool(true));
                one.push_str(&format!("<uo:v>{on}</uo:v>"));
            }
            "Значение" => write_filter_val(&mut one, ex, &v, true)?,
            "ВидСравнения" => {
                let text = value_text(ex, &v)?.unwrap_or_else(|| "Equal".to_string());
                one.push_str(&format!("<uo:v>{text}</uo:v>"));
            }
            _ => write_field_value(&mut one, ex, ty, &v)?,
        }
    }
    one.push_str("</uo:v>");
    Ok(one)
}

fn filter_items(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
    opening: bool,
) -> Result<(), QueryError> {
    let filter = filter_of(c).ok_or_else(|| unobserved(format!("the filter of {path}")))?;
    let rows = filter.rows();
    let (full, last) = (!rows.is_empty(), rows.len() as i64 - 1);
    out.push_str(&format!(
        "<uo:collection count=\"{}\" lastId=\"{last}\" fullChanged=\"{full}\" firstAddedLine=\"-1\"",
        rows.len()
    ));
    if !opening {
        out.push_str(if full {
            "><uo:items/></uo:collection>"
        } else {
            "/>"
        });
        return Ok(());
    }
    let ids: Vec<String> = (0..rows.len()).map(|i| i.to_string()).collect();
    out.push_str(&format!(" ids=\"{}\"", ids.join(" ")));
    if rows.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    let name = format!("{path}.Filter");
    let st = d
        .structure(&name)
        .ok_or_else(|| unobserved(format!("structure {name}")))?;
    for (k, r) in rows.iter().enumerate() {
        out.push_str(&format!("<uo:item index=\"{k}\" id=\"{k}\">"));
        let value = |n: &str| r.value(n).unwrap_or_default();
        let field_name = value_text(ex, &value("Имя"))?.unwrap_or_default();
        let used = matches!(value("Использование"), Value::Bool(true));
        let kind = value_text(ex, &value("ВидСравнения"))?.unwrap_or_else(|| "Equal".to_string());
        out.push_str(&format!("<uo:v>{used}</uo:v>"));
        write_value(out, ex, &value("Имя"))?;
        out.push_str(&format!("<uo:v>{kind}</uo:v>"));
        for n in ["Значение", "ЗначениеС", "ЗначениеПо"] {
            write_filter_val(out, ex, &value(n), true)?;
        }
        let id = st
            .fields
            .iter()
            .find(|f| f.name_ru.as_deref().or(f.name.as_deref()) == Some(field_name.as_str()))
            .map(|f| f.id.as_str())
            .ok_or_else(|| unobserved(format!("the item {field_name} of the filter of {path}")))?;
        out.push_str(&format!("<uo:v>{id}</uo:v></uo:item>"));
    }
    out.push_str("</uo:collection>");
    Ok(())
}

fn as_collection(text: &str) -> Option<String> {
    let rest = text.strip_prefix("<uo:v")?;
    Some(match rest.strip_suffix("</uo:v>") {
        Some(inner) => format!("<uo:collection{inner}</uo:collection>"),
        None => format!("<uo:collection{rest}"),
    })
}

pub(super) fn write_opening(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    v: &Value,
) -> Result<(), QueryError> {
    let c = data_of(v).ok_or_else(|| unobserved(format!("the record set {path}")))?;
    out.push_str("<uo:v><uo:structure><uo:v><uo:structure>");
    for f in filter_fields(ex, d, path, c)? {
        out.push_str(&f);
    }
    out.push_str("</uo:structure>");
    filter_items(out, ex, d, path, c, true)?;
    out.push_str("</uo:v></uo:structure>");
    let mut rows = String::new();
    write_collection_of(&mut rows, ex, d, path, v, c.changes().full)?;
    let rows = as_collection(&rows).ok_or_else(|| unobserved(format!("the records of {path}")))?;
    out.push_str(&rows);
    out.push_str("</uo:v>");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn write_changes(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    v: &Value,
    before: Option<&Before>,
    record: &mut Before,
    counters: &mut (u64, u64),
) -> Result<(), QueryError> {
    let c = data_of(v).ok_or_else(|| unobserved(format!("the record set {path}")))?;
    let mut filter: Vec<(i64, String)> = filter_fields(ex, d, path, c)?
        .into_iter()
        .enumerate()
        .map(|(k, t)| (k as i64, t))
        .collect();
    let fields = filter.len();
    let mut items = String::new();
    filter_items(&mut items, ex, d, path, c, true)?;
    filter.push((-1, items));
    let key = format!("{path}.Filter");
    let now = row_text(ex, d, path, c)?;
    record.colls.push((key.clone(), filter.clone()));
    record.colls.push((path.to_string(), now.clone()));
    record.clears.push((path.to_string(), c.changes().clears));
    let Some(b) = before else {
        for (id, t) in filter.iter().chain(&now) {
            out.push_str(&format!("<r id=\"{id}\">{t}</r>"));
        }
        return Ok(());
    };
    let kept = |p: &str| {
        b.colls
            .iter()
            .find(|(q, _)| q == p)
            .map(|(_, r)| r.clone())
            .unwrap_or_default()
    };
    let was = kept(&key);
    if was.last() != filter.last() {
        return Err(unobserved(format!(
            "the record set {path} given anew by a call"
        )));
    }
    let changed: Vec<usize> = (0..fields)
        .filter(|k| was.get(*k) != filter.get(*k))
        .collect();
    out.push_str("<uo:v>");
    if changed.is_empty() {
        out.push_str("<uo:structure fields=\"\"/>");
    } else {
        out.push_str("<uo:structure><uo:v>");
        if changed.len() == fields {
            out.push_str("<uo:structure>");
        } else {
            let at: Vec<String> = changed.iter().map(usize::to_string).collect();
            out.push_str(&format!("<uo:structure fields=\"{}\">", at.join(" ")));
        }
        for (_, t) in changed.iter().filter_map(|k| filter.get(*k)) {
            out.push_str(t);
        }
        out.push_str("</uo:structure>");
        filter_items(out, ex, d, path, c, false)?;
        out.push_str("</uo:v></uo:structure>");
    }
    let old = kept(path);
    let made = b
        .swaps
        .iter()
        .find(|(p, _)| p == path)
        .map(|(_, s)| s.as_slice());
    let cleared = b
        .clears
        .iter()
        .find(|(p, _)| p == path)
        .is_some_and(|(_, n)| c.changes().clears > *n);
    let mut rows = String::new();
    write_diff(
        &mut rows, ex, d, path, c, &old, &now, made, cleared, counters,
    )?;
    let rows = as_collection(&rows).ok_or_else(|| unobserved(format!("the records of {path}")))?;
    out.push_str(&rows);
    out.push_str("</uo:v>");
    Ok(())
}
