use appobj::Application;
use appobj::choice_data::{FieldChoice, FieldRequest, Mode, Pick, by_string, for_field};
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
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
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
    let request = FieldRequest {
        search: Some(search),
        limit_text: child("needLimitSearchString").map(|n| text_of(n) == "true"),
        pick,
        filter: choice_values(ex, child("choiceParams"))?,
        extra: choice_values(ex, child("addParams"))?,
        way: match child("inputByStringMode").map(text_of).as_deref() {
            None => None,
            Some("Begin") => Some(Mode::Begin),
            Some("AnyPart") => Some(Mode::AnyPart),
            Some(other) => {
                return Err(unobserved(format!(
                    "querySearchResult inputByStringMode {other}"
                )));
            }
        },
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    match for_field(ex, app, obj, request).map_err(choice_call_err)? {
        Err(why) => {
            return Err(unobserved(format!(
                "querySearchResult of {}: {why}",
                o.name
            )));
        }
        Ok(FieldChoice::Nothing) => {}
        Ok(FieldChoice::List(list)) => {
            out.push_str(&super::quick::handler_values(ex, &o.name, &ty, &list)?);
        }
        Ok(FieldChoice::Standard { search: None, .. }) => {
            return Err(unobserved(format!(
                "querySearchResult of {}: the handler took the text away",
                o.name
            )));
        }
        Ok(FieldChoice::Standard {
            search: Some(search),
            pick,
            filter,
            way,
        }) => {
            let hits = by_string(ex, app, obj, &search, way, pick, &filter, count)
                .map_err(choice_call_err)?;
            if !hits.is_empty() {
                out.push_str(&format!(
                    "<values><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
                    hits.len() - 1
                ));
                for (k, h) in hits.iter().enumerate() {
                    let id = super::query::value_text(ex, &h.value)?.unwrap_or_default();
                    out.push_str("<v8:item>");
                    out.push_str(&item_value(&o.name, &id, h.marked));
                    out.push_str(&format!(
                        "<v8:id xsi:type=\"xs:decimal\">{k}</v8:id>\
<v8:formatPresentationSpecified>true</v8:formatPresentationSpecified><v8:formatPresentation>"
                    ));
                    escape_text(&h.markup, &mut out);
                    out.push_str("</v8:formatPresentation></v8:item>");
                }
                out.push_str("</values>");
            }
        }
    }
    out.push_str("<searchCompleted>true</searchCompleted></request>");
    Ok(out)
}

pub(crate) fn item_value(catalog: &str, id: &str, marked: bool) -> String {
    let (mut ty, mut of) = (String::new(), String::new());
    escape(catalog, &mut ty);
    escape(id, &mut of);
    if marked {
        format!(
            "<v8:value xsi:type=\"v8:Structure\"><v8:Property name=\"Значение\"><v8:Value xsi:type=\"cfg:CatalogRef.{ty}\">{of}\
</v8:Value></v8:Property><v8:Property name=\"ПометкаУдаления\"><v8:Value xsi:type=\"xs:boolean\">true</v8:Value>\
</v8:Property></v8:value>"
        )
    } else {
        format!("<v8:value xsi:type=\"cfg:CatalogRef.{ty}\">{of}</v8:value>")
    }
}

pub(crate) fn enum_list(
    ex: &Execution,
    app: &Application,
    body: &[u8],
    what: &str,
) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let child = |name: &str| {
        r.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
    };
    let ty = child("type")
        .map(text_of)
        .ok_or_else(|| QueryError::Request(format!("{what}: no type")))?;
    let cfg = &app.model().config;
    let of = cfg.objects.iter().find(|o| {
        o.kind == MdKind::Enum
            && o.generated_types
                .iter()
                .any(|g| g.category == "Ref" && g.type_id.to_string() == ty)
    });
    let result = match of {
        None => "",
        Some(o) => {
            let obj = app
                .model()
                .find(appobj::model::ObjKind::Enum, &o.name)
                .ok_or_else(|| unobserved(format!("{what} of the enumeration {}", o.name)))?;
            if has_choice_handler(ex, app, obj) {
                return Err(unobserved(format!(
                    "{what} of the enumeration {} with ОбработкаПолученияДанныхВыбора",
                    o.name
                )));
            }
            if child("generateStd").map(text_of).as_deref() == Some("true") {
                return Err(unobserved(format!("{what} with the list of the server")));
            }
            "<result xsi:type=\"xs:string\">standardListAlways</result>"
        }
    };
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
{result}</request>"
    ))
}

pub(crate) fn choice_values(
    ex: &mut Execution,
    params: Option<roxmltree::Node>,
) -> Result<Vec<(String, bsl_vm::Value)>, QueryError> {
    let mut out = Vec::new();
    for p in params
        .into_iter()
        .flat_map(|c| c.children())
        .filter(|c| c.is_element())
    {
        let name = p.attribute("name").unwrap_or_default().to_string();
        let value = p
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "Value")
            .ok_or_else(|| QueryError::Request(format!("the choice parameter {name}: no value")))?;
        out.push((name, super::call::request_value(ex, value)?));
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
