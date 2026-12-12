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
    let empty = matches!(
        ex.call_method(&r, "Пустая", &mut [], true).map_err(code)?,
        Value::Bool(true)
    );
    let desc = if empty {
        let chart = ty.trim_start_matches("cfg:ChartOfCharacteristicTypesRef.");
        let md = ex.global_property("Метаданные").map_err(code)?;
        let charts = ex
            .get_member(&md, "ПланыВидовХарактеристик")
            .map_err(code)?;
        let o = ex.get_member(&charts, chart).map_err(code)?;
        ex.get_member(&o, "Тип").map_err(code)?
    } else {
        ex.get_member(&r, "ТипЗначения").map_err(code)?
    };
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
    let mut primitives: Vec<String> = Vec::new();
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
            "http://www.w3.org/2001/XMLSchema"
                if matches!(name.as_str(), "boolean" | "string" | "dateTime" | "decimal") =>
            {
                format!("xs:{name}")
            }
            _ => {
                return Err(unobserved(format!(
                    "queryTypeRestriction: the type {name} of {uri} (its qualifiers were not observed)"
                )));
            }
        };
        out.push_str("<v8:Type>");
        escape(&qname, &mut out);
        out.push_str("</v8:Type>");
        primitives.push(qname);
    }
    let xml = |ex: &mut Execution, v: Value| -> Result<String, QueryError> {
        match ex
            .call_global("XMLСтрока", &mut [Arg::Val(v)])
            .map_err(code)?
        {
            Value::String(s) => Ok(s.to_string_lossy()),
            _ => Err(unobserved(
                "queryTypeRestriction: a qualifier without its XML",
            )),
        }
    };
    let member = |ex: &mut Execution, of: &Value, name: &str| -> Result<String, QueryError> {
        let v = ex.get_member(of, name).map_err(code)?;
        xml(ex, v)
    };
    let word = |ex: &mut Execution, of: &Value, name: &str| -> Result<String, QueryError> {
        let v = ex.get_member(of, name).map_err(code)?;
        let shown = ex.present(&v).map_err(code)?.to_string_lossy();
        Ok(match shown.as_str() {
            "Любой" => "Any",
            "Неотрицательный" => "Nonnegative",
            "Переменная" => "Variable",
            "Фиксированная" => "Fixed",
            "Дата" => "Date",
            "ДатаВремя" | "Дата и время" => "DateTime",
            "Время" => "Time",
            _ => {
                return Err(unobserved(format!(
                    "queryTypeRestriction: the value {shown} of {name}"
                )));
            }
        }
        .to_string())
    };
    if primitives.iter().any(|t| t == "xs:decimal") {
        let q = ex.get_member(&desc, "КвалификаторыЧисла").map_err(code)?;
        out.push_str("<v8:NumberQualifiers><v8:Digits>");
        out.push_str(&member(ex, &q, "Разрядность")?);
        out.push_str("</v8:Digits><v8:FractionDigits>");
        out.push_str(&member(ex, &q, "РазрядностьДробнойЧасти")?);
        out.push_str("</v8:FractionDigits><v8:AllowedSign>");
        out.push_str(&word(ex, &q, "ДопустимыйЗнак")?);
        out.push_str("</v8:AllowedSign></v8:NumberQualifiers>");
    }
    if primitives.iter().any(|t| t == "xs:string") {
        let q = ex.get_member(&desc, "КвалификаторыСтроки").map_err(code)?;
        out.push_str("<v8:StringQualifiers><v8:Length>");
        out.push_str(&member(ex, &q, "Длина")?);
        out.push_str("</v8:Length><v8:AllowedLength>");
        out.push_str(&word(ex, &q, "ДопустимаяДлина")?);
        out.push_str("</v8:AllowedLength></v8:StringQualifiers>");
    }
    if primitives.iter().any(|t| t == "xs:dateTime") {
        let q = ex.get_member(&desc, "КвалификаторыДаты").map_err(code)?;
        out.push_str("<v8:DateQualifiers><v8:DateFractions>");
        out.push_str(&word(ex, &q, "ЧастиДаты")?);
        out.push_str("</v8:DateFractions></v8:DateQualifiers>");
    }
    out.push_str("</tdp></request>");
    Ok(out)
}
