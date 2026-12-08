use appobj::Application;
use bsl_vm::{Execution, Value};
use md_model::MdKind;

use super::query::QueryError;
use super::xml::{PROLOG, escape};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

pub(crate) fn trdata(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg = &app.model().config;
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let items: Vec<_> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .collect();
    let [item] = items.as_slice() else {
        return Err(unobserved("misc/trdata of other than one item"));
    };
    let field = |name: &str| {
        item.children()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
            .map(str::trim)
            .ok_or_else(|| QueryError::Request(format!("misc/trdata: no {name}")))
    };
    let (path, clsid, object) = (field("path")?, field("type")?, field("ref")?);
    let attr = path
        .strip_prefix("0:")
        .ok_or_else(|| unobserved(format!("misc/trdata of the path {path}")))?;
    let o = cfg
        .objects
        .iter()
        .find(|o| {
            matches!(o.kind, MdKind::Catalog | MdKind::Document)
                && o.generated_types
                    .iter()
                    .any(|g| g.category == "Ref" && g.type_id.to_string() == clsid)
        })
        .ok_or_else(|| unobserved(format!("misc/trdata of the type {clsid}")))?;
    let a = o
        .attributes()
        .find(|a| a.id.to_string().eq_ignore_ascii_case(attr))
        .ok_or_else(|| unobserved(format!("misc/trdata of the attribute {attr}")))?;
    let type_name = super::call::ref_type_name(cfg, clsid)
        .ok_or_else(|| unobserved(format!("misc/trdata of the type {clsid}")))?;
    let r = super::call::xml_value(ex, &type_name, object)?;
    let v = ex
        .get_member(&r, &a.name)
        .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
    let Value::String(s) = v else {
        return Err(unobserved(format!(
            "misc/trdata of an attribute not a string ({})",
            a.name
        )));
    };
    let mut out = String::from(PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><data><item><value xsi:type=\"xs:string\">",
    );
    escape(&s.to_string_lossy(), &mut out);
    out.push_str("</value></item></data></response>");
    Ok(out)
}
