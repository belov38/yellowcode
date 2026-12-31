use appobj::Application;
use appobj::choice_data::{FieldChoice, FieldRequest, Pick, filter_condition, for_field};
use appobj::model::ObjKind;
use bsl_vm::{Arg, Execution, Value};
use md_model::{Configuration, MdKind, Value as MdValue};

use super::query::QueryError;
use super::xml::{PROLOG, escape, escape_text};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}

const REQUEST: &str = "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">";

pub(crate) fn values_list(
    ex: &mut Execution,
    app: &Application,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let text = String::from_utf8_lossy(body);
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(format!("queryValuesList: {e}")))?;
    let root = doc.root_element();
    let child = |name: &str| root.children().find(|c| c.tag_name().name() == name);
    let clsid = child("type")
        .and_then(|n| n.text())
        .ok_or_else(|| QueryError::Request("queryValuesList: no type".into()))?
        .trim()
        .to_lowercase();
    let o = cfg
        .objects
        .iter()
        .find(|o| {
            o.kind == MdKind::Catalog
                && o.generated_types
                    .iter()
                    .any(|t| t.category == "Ref" && t.type_id.to_string() == clsid)
        })
        .ok_or_else(|| unobserved(format!("queryValuesList of the type {clsid}")))?;
    let on = |name: &str| match o.prop(name) {
        Some(MdValue::Bool(b)) => *b,
        Some(MdValue::Text(t)) => t.trim() == "true",
        _ => false,
    };
    let obj = app
        .model()
        .find(ObjKind::Catalog, &o.name)
        .ok_or_else(|| unobserved(format!("queryValuesList of the catalog {}", o.name)))?;
    let request = FieldRequest {
        search: None,
        limit_text: None,
        pick: Pick::FoldersAndItems,
        filter: super::choice::choice_values(ex, child("choiceParams"))?,
        extra: super::choice::choice_values(ex, child("addParams"))?,
        way: None,
    };
    let filter = match for_field(ex, app, obj, request).map_err(super::choice::choice_call_err)? {
        Ok(FieldChoice::List(list)) => {
            let values = handler_values(ex, &o.name, &clsid, &list)?;
            return Ok(format!("{PROLOG}{REQUEST}{values}</request>"));
        }
        Ok(FieldChoice::Nothing) => return Ok(format!("{PROLOG}{REQUEST}</request>")),
        Ok(FieldChoice::Standard {
            search: None,
            filter,
            ..
        }) => filter,
        Ok(FieldChoice::Standard { .. }) => {
            return Err(unobserved(format!(
                "queryValuesList of {}: the handler gave a text to search",
                o.name
            )));
        }
        Err(why) => {
            return Err(unobserved(format!("queryValuesList of {}: {why}", o.name)));
        }
    };
    if on("Hierarchical") && app.model().obj(obj).behavior.hierarchy_folders {
        return Err(unobserved(format!(
            "queryValuesList of the hierarchical catalog {}",
            o.name
        )));
    }
    if !filter.iter().any(|(f, _)| f == "Владелец")
        && matches!(o.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty())
    {
        return Err(unobserved(format!(
            "queryValuesList of the catalog {} with owners",
            o.name
        )));
    }
    let t = super::dlist::main_table(cfg, &format!("Catalog.{}", o.name))?;
    let (cond, params) = filter_condition(&filter);
    let cond = cond
        .strip_prefix(" И ")
        .map(|c| format!("ГДЕ {c} "))
        .unwrap_or_default();
    let q = ex
        .construct_by_name(
            "Запрос",
            &mut [Arg::Val(Value::from(
                format!(
                    "ВЫБРАТЬ РАЗРЕШЕННЫЕ Т.Ссылка КАК Ссылка, Т.ПометкаУдаления КАК Пометка ИЗ Справочник.{} КАК Т \
                     {cond}УПОРЯДОЧИТЬ ПО Т.{}, Т.Ссылка",
                    o.name, t.order
                )
                .as_str(),
            ))],
        )
        .map_err(code)?;
    for (name, v) in params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
            false,
        )
        .map_err(code)?;
    }
    let result = ex
        .call_method(&q, "Выполнить", &mut [], true)
        .map_err(code)?;
    let table = ex
        .call_method(&result, "Выгрузить", &mut [], true)
        .map_err(code)?;
    let n = match ex
        .call_method(&table, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut items: Vec<(String, String, bool)> = Vec::with_capacity(n);
    for i in 0..n {
        let row = ex
            .call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let marked = matches!(
            ex.get_member(&row, "Пометка").map_err(code)?,
            Value::Bool(true)
        );
        let r = ex.get_member(&row, "Ссылка").map_err(code)?;
        let id = super::query::value_text(ex, &r)?.unwrap_or_default();
        let shown = ex.present(&r).map_err(code)?.to_string_lossy();
        items.push((id, shown, marked));
    }
    let shown: Vec<(String, String)> = items
        .iter()
        .map(|(id, p, marked)| (super::choice::item_value(&o.name, id, *marked), p.clone()))
        .collect();
    let mut refs: Vec<(String, String)> = items.into_iter().map(|(id, p, _)| (id, p)).collect();
    refs.sort();
    Ok(answer(&clsid, &shown, refs))
}

fn answer(clsid: &str, items: &[(String, String)], refs: Vec<(String, String)>) -> String {
    let mut out = String::from(PROLOG);
    out.push_str(REQUEST);
    out.push_str("<values><v8:valueType/>");
    out.push_str(&format!(
        "<v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
        items.len() as i64 - 1
    ));
    for (k, (value, shown)) in items.iter().enumerate() {
        out.push_str("<v8:item>");
        out.push_str(value);
        out.push_str("<v8:presentation>");
        escape_text(shown, &mut out);
        out.push_str(&format!(
            "</v8:presentation><v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
        ));
    }
    out.push_str("</values>");
    if !refs.is_empty() {
        out.push_str(&format!("<rpm><item typeId=\"{clsid}\">"));
        for (id, shown) in &refs {
            out.push_str("<ref id=\"");
            escape(id, &mut out);
            out.push_str("\" valid=\"true\">");
            escape_text(shown, &mut out);
            out.push_str("</ref>");
        }
        out.push_str("</item></rpm>");
    }
    out.push_str("</request>");
    out
}

pub(crate) fn handler_values(
    ex: &mut Execution,
    catalog: &str,
    clsid: &str,
    list: &Value,
) -> Result<String, QueryError> {
    let mut refs: Vec<(String, Option<String>)> = Vec::new();
    for (value, _, _) in bsl_stdlib::value_list_items(list).unwrap_or_default() {
        let reference = match bsl_stdlib::structure_fields(&value) {
            Some(fields) => fields
                .into_iter()
                .find(|(k, _)| k == "Значение")
                .map(|(_, v)| v),
            None => Some(value),
        };
        let Some(r) = reference.filter(|r| matches!(r, Value::Object(_))) else {
            continue;
        };
        let Some(ty) = super::call::config_xml_type(ex, &r)? else {
            continue;
        };
        let Some(id) = super::query::value_text(ex, &r)? else {
            continue;
        };
        if !ty.contains("Ref.") || refs.iter().any(|(x, _)| *x == id) {
            continue;
        }
        let own = ty == format!("cfg:CatalogRef.{catalog}")
            && id != "00000000-0000-0000-0000-000000000000";
        let shown = if own {
            Some(ex.present(&r).map_err(code)?.to_string_lossy())
        } else {
            None
        };
        refs.push((id, shown));
    }
    refs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = super::choice_list::list_as(ex, list, "values")?;
    if !refs.is_empty() {
        out.push_str(&format!("<rpm><item typeId=\"{clsid}\">"));
        for (id, shown) in &refs {
            out.push_str("<ref id=\"");
            escape(id, &mut out);
            match shown {
                Some(p) => {
                    out.push_str("\" valid=\"true\">");
                    escape_text(p, &mut out);
                    out.push_str("</ref>");
                }
                None => out.push_str("\"/>"),
            }
        }
        out.push_str("</item></rpm>");
    }
    Ok(out)
}
