use bsl_vm::{Arg, Execution, Value};
use md_model::{Configuration, MdKind, Value as MdValue};

use super::query::QueryError;
use super::xml::{PROLOG, escape};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}

pub(crate) fn values_list(
    ex: &mut Execution,
    cfg: &Configuration,
    body: &[u8],
) -> Result<String, QueryError> {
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
    if child("choiceParams").is_some_and(|c| c.children().any(|x| x.is_element())) {
        return Err(unobserved("queryValuesList with choice parameters"));
    }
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
    if !on("QuickChoice") {
        return Err(unobserved(format!(
            "queryValuesList of the catalog {} without quick choice",
            o.name
        )));
    }
    if on("Hierarchical") {
        return Err(unobserved(format!(
            "queryValuesList of the hierarchical catalog {}",
            o.name
        )));
    }
    if matches!(o.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty()) {
        return Err(unobserved(format!(
            "queryValuesList of the catalog {} with owners",
            o.name
        )));
    }
    let t = super::dlist::main_table(cfg, &format!("Catalog.{}", o.name))?;
    let q = ex
        .construct_by_name(
            "Запрос",
            &mut [Arg::Val(Value::from(
                format!(
                    "ВЫБРАТЬ Т.Ссылка КАК Ссылка, Т.ПометкаУдаления КАК Пометка ИЗ Справочник.{} КАК Т \
                     УПОРЯДОЧИТЬ ПО Т.{}, Т.Ссылка",
                    o.name, t.order
                )
                .as_str(),
            ))],
        )
        .map_err(code)?;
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
    for (k, (id, shown)) in items.iter().enumerate() {
        out.push_str("<v8:item><v8:value xsi:type=\"");
        escape(&ty, &mut out);
        out.push_str("\">");
        escape(id, &mut out);
        out.push_str("</v8:value><v8:presentation>");
        escape(shown, &mut out);
        out.push_str(&format!(
            "</v8:presentation><v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
        ));
    }
    out.push_str("</values>");
    if !items.is_empty() {
        let mut refs = items.clone();
        refs.sort_by_key(|(id, _)| super::rows::stored_order(id));
        out.push_str(&format!("<rpm><item typeId=\"{clsid}\">"));
        for (id, shown) in &refs {
            out.push_str("<ref id=\"");
            escape(id, &mut out);
            out.push_str("\" valid=\"true\">");
            escape(shown, &mut out);
            out.push_str("</ref>");
        }
        out.push_str("</item></rpm>");
    }
    out.push_str("</request>");
    Ok(out)
}
