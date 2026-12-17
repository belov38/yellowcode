use appobj::Application;
use appobj::choice_data::{Pick, by_string, for_field};
use appobj::model::ObjKind;
use bsl_vm::Execution;
use md_model::MdKind;

use super::query::QueryError;
use super::xml::{escape, escape_text};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

pub(crate) fn choice_call_err(e: bsl_vm::CallError) -> QueryError {
    match e {
        bsl_vm::CallError::Exc(exc) => {
            let text = super::exc_text(&exc);
            if text.contains("Не реализовано в реплике") {
                unobserved(format!("the choice data: {text}"))
            } else {
                QueryError::Code(text)
            }
        }
        bsl_vm::CallError::Host(h) => unobserved(format!("the choice data: {h:?}")),
    }
}

fn text_of(n: roxmltree::Node) -> String {
    n.text().unwrap_or("").to_string()
}

pub(crate) fn search(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let child = |name: &str| {
        r.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
    };
    let ty = child("type")
        .map(text_of)
        .ok_or_else(|| QueryError::Request("querySearchResult: no type".into()))?;
    let search = child("text").map(text_of).unwrap_or_default();
    let count: usize = child("queryValuesCount")
        .map(text_of)
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| QueryError::Request("querySearchResult: no queryValuesCount".into()))?;
    let choice = child("choiceParams");
    if child("fillFmtdPres").map(text_of).as_deref() != Some("true")
        || child("pres").map(text_of).as_deref() != Some("false")
    {
        return Err(unobserved(
            "querySearchResult without the formatted presentations",
        ));
    }
    let pick = match child("items").map(text_of).as_deref() {
        None | Some("FoldersAndItems") => Pick::FoldersAndItems,
        Some("Folders") => Pick::Folders,
        Some(other) => return Err(unobserved(format!("querySearchResult items {other}"))),
    };
    let cfg = &app.model().config;
    let o = cfg
        .objects
        .iter()
        .find(|o| {
            o.kind == MdKind::Catalog
                && o.generated_types
                    .iter()
                    .any(|g| g.category == "Ref" && g.type_id.to_string() == ty)
        })
        .ok_or_else(|| unobserved(format!("querySearchResult of the type {ty}")))?;
    let obj = app
        .model()
        .find(ObjKind::Catalog, &o.name)
        .ok_or_else(|| unobserved(format!("querySearchResult of the catalog {}", o.name)))?;
    let by_choice = choice_filter(ex, o, choice)?;
    if !by_choice.is_empty() && has_choice_handler(ex, app, obj) {
        return Err(unobserved(format!(
            "querySearchResult of {} with choice parameters and ОбработкаПолученияДанныхВыбора",
            o.name
        )));
    }
    let (search, pick, mut filter) =
        match for_field(ex, app, obj, &search, pick).map_err(choice_call_err)? {
            Ok(p) => p,
            Err(why) => {
                return Err(unobserved(format!(
                    "querySearchResult of {}: {why}",
                    o.name
                )));
            }
        };
    filter.extend(by_choice);
    let hits = by_string(ex, app, obj, &search, pick, &filter, count).map_err(choice_call_err)?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    if !hits.is_empty() {
        out.push_str(&format!(
            "<values><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
            hits.len() - 1
        ));
        for (k, h) in hits.iter().enumerate() {
            let id = super::query::value_text(ex, &h.value)?.unwrap_or_default();
            out.push_str(&format!(
                "<v8:item><v8:value xsi:type=\"cfg:CatalogRef.{}\">",
                o.name
            ));
            escape(&id, &mut out);
            out.push_str(&format!(
                "</v8:value><v8:id xsi:type=\"xs:decimal\">{k}</v8:id>\
<v8:formatPresentationSpecified>true</v8:formatPresentationSpecified><v8:formatPresentation>"
            ));
            escape_text(&h.markup, &mut out);
            out.push_str("</v8:formatPresentation></v8:item>");
        }
        out.push_str("</values>");
    }
    out.push_str("<searchCompleted>true</searchCompleted></request>");
    Ok(out)
}

pub(crate) fn enum_search(app: &Application, body: &[u8]) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let child = |name: &str| {
        r.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
    };
    let ty = child("type")
        .map(text_of)
        .ok_or_else(|| QueryError::Request("queryEnumSearchResult: no type".into()))?;
    if child("choiceParams").is_some_and(|p| p.children().any(|c| c.is_element())) {
        return Err(unobserved("queryEnumSearchResult with choice parameters"));
    }
    if child("fillFmtdPres").map(text_of).as_deref() != Some("true") {
        return Err(unobserved(
            "queryEnumSearchResult without the formatted presentations",
        ));
    }
    let cfg = &app.model().config;
    if !cfg.objects.iter().any(|o| {
        o.kind == MdKind::Enum
            && o.generated_types
                .iter()
                .any(|g| g.category == "Ref" && g.type_id.to_string() == ty)
    }) {
        return Err(unobserved(format!(
            "queryEnumSearchResult of the type {ty}"
        )));
    }
    Ok("<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
        xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
        xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
        <result xsi:type=\"xs:string\">standardListAlways</result></request>"
        .to_string())
}

pub(crate) fn choice_filter(
    ex: &mut Execution,
    o: &md_model::MdObject,
    choice: Option<roxmltree::Node>,
) -> Result<Vec<(String, bsl_vm::Value)>, QueryError> {
    let Some(choice) = choice else {
        return Ok(Vec::new());
    };
    let owned = matches!(o.prop("Owners"), Some(md_model::Value::RefList(l)) if !l.is_empty());
    let mut out = Vec::new();
    for p in choice.children().filter(|c| c.is_element()) {
        let name = p.attribute("name").unwrap_or_default();
        let values: Vec<roxmltree::Node> = p
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "Value")
            .collect();
        let [v] = values.as_slice() else {
            return Err(unobserved(format!(
                "the choice parameter {name} of {} with other than one value",
                o.name
            )));
        };
        if !(owned && name == "Владелец") {
            return Err(unobserved(format!(
                "the choice parameter {name} of {}",
                o.name
            )));
        }
        let ty = v
            .attributes()
            .find(|a| a.name() == "type")
            .map(|a| a.value().trim_start_matches("cfg:").to_string())
            .ok_or_else(|| QueryError::Request(format!("the choice parameter {name}: no type")))?;
        let value = super::call::xml_value(ex, &ty, v.text().unwrap_or_default())?;
        out.push(("Владелец".to_string(), value));
    }
    Ok(out)
}

pub(crate) fn has_choice_handler(
    ex: &Execution,
    app: &Application,
    obj: appobj::model::ObjId,
) -> bool {
    appobj::choice_data::has_handler(ex, app, obj)
}
