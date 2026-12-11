use appobj::Application;
use appobj::choice_data::for_quick_list;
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

pub(crate) fn values_list(
    ex: &mut Execution,
    app: &Application,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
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
    if on("Hierarchical") {
        return Err(unobserved(format!(
            "queryValuesList of the hierarchical catalog {}",
            o.name
        )));
    }
    let filter = super::choice::choice_filter(ex, o, child("choiceParams"))?;
    if filter.is_empty() && matches!(o.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty()) {
        return Err(unobserved(format!(
            "queryValuesList of the catalog {} with owners",
            o.name
        )));
    }
    let obj = app
        .model()
        .find(ObjKind::Catalog, &o.name)
        .ok_or_else(|| unobserved(format!("queryValuesList of the catalog {}", o.name)))?;
    if !filter.is_empty() && super::choice::has_choice_handler(ex, app, obj) {
        return Err(unobserved(format!(
            "queryValuesList of {} with choice parameters and ОбработкаПолученияДанныхВыбора",
            o.name
        )));
    }
    match for_quick_list(ex, app, obj).map_err(|e| unobserved(format!("the choice data: {e:?}")))? {
        Ok(Some(list)) => return handler_list(ex, cfg, &clsid, &list),
        Ok(None) => {}
        Err(why) => {
            return Err(unobserved(format!("queryValuesList of {}: {why}", o.name)));
        }
    }
    let t = super::dlist::main_table(cfg, &format!("Catalog.{}", o.name))?;
    let cond: Vec<String> = filter
        .iter()
        .enumerate()
        .map(|(k, (f, _))| format!("Т.{f} = &П{k}"))
        .collect();
    let cond = if cond.is_empty() {
        String::new()
    } else {
        format!("ГДЕ {} ", cond.join(" И "))
    };
    let q = ex
        .construct_by_name(
            "Запрос",
            &mut [Arg::Val(Value::from(
                format!(
                    "ВЫБРАТЬ Т.Ссылка КАК Ссылка, Т.ПометкаУдаления КАК Пометка ИЗ Справочник.{} КАК Т \
                     {cond}УПОРЯДОЧИТЬ ПО Т.{}, Т.Ссылка",
                    o.name, t.order
                )
                .as_str(),
            ))],
        )
        .map_err(code)?;
    for (k, (_, v)) in filter.iter().enumerate() {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [
                Arg::Val(Value::from(format!("П{k}").as_str())),
                Arg::Val(v.clone()),
            ],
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
    let mut items: Vec<(String, String)> = Vec::with_capacity(n);
    for i in 0..n {
        let row = ex
            .call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        if matches!(
            ex.get_member(&row, "Пометка").map_err(code)?,
            Value::Bool(true)
        ) {
            return Err(unobserved(format!(
                "queryValuesList of the catalog {} with an item marked for deletion",
                o.name
            )));
        }
        let r = ex.get_member(&row, "Ссылка").map_err(code)?;
        let id = super::query::value_text(ex, &r)?.unwrap_or_default();
        let shown = ex.present(&r).map_err(code)?.to_string_lossy();
        items.push((id, shown));
    }
    let ty = format!("cfg:CatalogRef.{}", o.name);
    let shown: Vec<(String, String)> = items
        .iter()
        .map(|(id, p)| {
            let mut v = String::new();
            v.push_str("<v8:value xsi:type=\"");
            escape(&ty, &mut v);
            v.push_str("\">");
            escape(id, &mut v);
            v.push_str("</v8:value>");
            (v, p.clone())
        })
        .collect();
    let mut refs = items;
    refs.sort_by_key(|(id, _)| super::rows::stored_order(id));
    Ok(answer(&clsid, &shown, refs))
}

fn answer(clsid: &str, items: &[(String, String)], refs: Vec<(String, String)>) -> String {
    let mut out = String::from(PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><values><v8:valueType/>",
    );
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

fn handler_list(
    ex: &mut Execution,
    cfg: &Configuration,
    clsid: &str,
    list: &Value,
) -> Result<String, QueryError> {
    let entries = bsl_stdlib::value_list_items(list).unwrap_or_default();
    let mut items = Vec::with_capacity(entries.len());
    let mut refs: Vec<(String, String)> = Vec::new();
    for (value, shown, _) in &entries {
        let mut xml = String::new();
        super::call::write_typed(&mut xml, ex, cfg, "v8:value", value, 3)?;
        let reference = match bsl_stdlib::structure_fields(value) {
            Some(fields) => fields
                .into_iter()
                .find(|(k, _)| k == "Значение")
                .map(|(_, v)| v),
            None => Some(value.clone()),
        };
        if let Some(r) = reference.filter(|r| matches!(r, Value::Object(_)))
            && let Some(id) = super::query::value_text(ex, &r)?
            && !refs.iter().any(|(x, _)| *x == id)
        {
            let p = ex.present(&r).map_err(code)?.to_string_lossy();
            refs.push((id, p));
        }
        items.push((xml, shown.clone()));
    }
    refs.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(answer(clsid, &items, refs))
}
