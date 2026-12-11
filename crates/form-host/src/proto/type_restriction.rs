use bsl_vm::{Arg, Execution, Value};

use super::query::QueryError;
use super::xml::{PROLOG, escape};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}

const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) fn type_restriction(ex: &mut Execution, body: &[u8]) -> Result<String, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(format!("queryTypeRestriction: {e}")))?;
    let val = doc
        .root_element()
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "val")
        .ok_or_else(|| QueryError::Request("queryTypeRestriction: no val".into()))?;
    let ty = val.attribute((NS_XSI, "type")).unwrap_or("");
    if !ty.starts_with("cfg:ChartOfCharacteristicTypesRef.") {
        return Err(unobserved(format!(
            "queryTypeRestriction of a value of the type {ty}"
        )));
    }
    let r = super::query::param_value(ex, ty, val.text().unwrap_or("").trim())?;
    let desc = ex.get_member(&r, "ТипЗначения").map_err(code)?;
    let types = ex.call_method(&desc, "Типы", &mut [], true).map_err(code)?;
    let count = match ex
        .call_method(&types, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut out = String::from(PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><tdp>",
    );
    for k in 0..count {
        let t = ex
            .call_method(
                &types,
                "Получить",
                &mut [Arg::Val(Value::from(k as i64))],
                true,
            )
            .map_err(code)?;
        let x = ex.call_global("XMLТип", &mut [Arg::Val(t)]).map_err(code)?;
        let name = match ex.get_member(&x, "ИмяТипа").map_err(code)? {
            Value::String(s) => s.to_string_lossy(),
            _ => {
                return Err(unobserved(
                    "queryTypeRestriction: a type without an XML name",
                ));
            }
        };
        let uri = match ex.get_member(&x, "URIПространстваИмен").map_err(code)? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        let qname = match uri.as_str() {
            "" | "http://v8.1c.ru/8.1/data/enterprise/current-config" => format!("cfg:{name}"),
            "http://www.w3.org/2001/XMLSchema" if name == "boolean" => "xs:boolean".to_string(),
            _ => {
                return Err(unobserved(format!(
                    "queryTypeRestriction: the type {name} of {uri} (its qualifiers were not observed)"
                )));
            }
        };
        out.push_str("<v8:Type>");
        escape(&qname, &mut out);
        out.push_str("</v8:Type>");
    }
    out.push_str("</tdp></request>");
    Ok(out)
}
