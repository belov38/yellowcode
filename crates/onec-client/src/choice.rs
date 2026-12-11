use roxmltree::Node;

use crate::answer::AnswerError;
use crate::report::ReportError;
use crate::value::Value;
use crate::xml;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub value: Value,
    pub markup: String,
}

fn write_props(tag: &str, params: &[(String, Value)], out: &mut String) -> Result<(), ReportError> {
    if params.is_empty() {
        out.push_str(&format!("<{tag}/>"));
        return Ok(());
    }
    out.push_str(&format!("<{tag}>"));
    for (name, value) in params {
        out.push_str(&format!(
            "<v8:Property name=\"{}\">{}</v8:Property>",
            xml::escape_attr(name),
            xml::value_element("v8:Value", value)?
        ));
    }
    out.push_str(&format!("</{tag}>"));
    Ok(())
}

pub(crate) fn build_request_with(
    clsid: &str,
    folders: bool,
    choice_params: &[(String, Value)],
    add_params: &[(String, Value)],
    text: &str,
    count: usize,
) -> Result<Vec<u8>, ReportError> {
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    r.push_str(&format!("<type>{clsid}</type>"));
    if folders {
        r.push_str("<items>Folders</items>");
    }
    write_props("choiceParams", choice_params, &mut r)?;
    if !add_params.is_empty() {
        write_props("addParams", add_params, &mut r)?;
    }
    r.push_str("<text>");
    for c in text.chars() {
        match c {
            '<' => r.push_str("&lt;"),
            '>' => r.push_str("&gt;"),
            '&' => r.push_str("&amp;"),
            c => r.push(c),
        }
    }
    r.push_str(&format!(
        "</text><queryValuesCount>{count}</queryValuesCount><fillFmtdPres>true</fillFmtdPres><pres>false</pres>\
<needLimitSearchString>true</needLimitSearchString></request>"
    ));
    Ok(r.into_bytes())
}

pub(crate) fn build_values_list_request(
    clsid: &str,
    choice_params: &[(String, Value)],
) -> Result<Vec<u8>, ReportError> {
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    r.push_str(&format!("<type>{clsid}</type>"));
    write_props("choiceParams", choice_params, &mut r)?;
    r.push_str("</request>");
    Ok(r.into_bytes())
}

pub fn parse_values_list_answer(body: &[u8]) -> Result<Vec<(Value, String)>, AnswerError> {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let doc = roxmltree::Document::parse(&text).map_err(|e| AnswerError::Parse {
        answer: "queryValuesList",
        message: e.to_string(),
    })?;
    let root = doc.root_element();
    let Some(values) = root
        .children()
        .find(|c| c.is_element() && local(c) == "values")
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in values
        .children()
        .filter(|c| c.is_element() && local(c) == "item")
    {
        let child = |name: &str| item.children().find(|c| c.is_element() && local(c) == name);
        let v = child("value").ok_or_else(|| AnswerError::Bad {
            answer: "queryValuesList",
            field: "item".to_string(),
            value: "no value".to_string(),
        })?;
        let value = crate::xml::typed_value(v, None).map_err(|e| AnswerError::Bad {
            answer: "queryValuesList",
            field: "value".to_string(),
            value: e.to_string(),
        })?;
        let pres = child("presentation")
            .and_then(|p| p.text())
            .unwrap_or("")
            .to_string();
        out.push((value, pres));
    }
    Ok(out)
}

fn bad(field: &str, value: &str) -> AnswerError {
    AnswerError::Bad {
        answer: "querySearchResult",
        field: field.to_string(),
        value: value.to_string(),
    }
}

fn local<'a>(n: &Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

pub fn parse_answer(body: &[u8]) -> Result<Vec<Hit>, AnswerError> {
    let text = String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body));
    let doc = roxmltree::Document::parse(&text).map_err(|e| AnswerError::Parse {
        answer: "querySearchResult",
        message: e.to_string(),
    })?;
    let root = doc.root_element();
    let completed = root
        .children()
        .find(|c| c.is_element() && local(c) == "searchCompleted")
        .and_then(|c| c.text());
    if completed != Some("true") {
        return Err(bad("searchCompleted", completed.unwrap_or("")));
    }
    let mut out = Vec::new();
    let Some(values) = root
        .children()
        .find(|c| c.is_element() && local(c) == "values")
    else {
        return Ok(out);
    };
    for item in values
        .children()
        .filter(|c| c.is_element() && local(c) == "item")
    {
        let child = |name: &str| item.children().find(|c| c.is_element() && local(c) == name);
        let v = child("value").ok_or_else(|| bad("item", "no value"))?;
        let value = crate::xml::typed_value(v, None).map_err(|e| bad("value", &e.to_string()))?;
        let markup = child("formatPresentation")
            .and_then(|p| p.text())
            .unwrap_or("")
            .to_string();
        out.push(Hit { value, markup });
    }
    Ok(out)
}

pub fn plain(markup: &str) -> String {
    let mut out = String::new();
    let mut it = markup.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '<' if it.peek() == Some(&'<') => {
                it.next();
                out.push('<');
            }
            '<' => {
                for t in it.by_ref() {
                    if t == '>' {
                        break;
                    }
                }
            }
            '>' if it.peek() == Some(&'>') => {
                it.next();
                out.push('>');
            }
            c => out.push(c),
        }
    }
    out
}
