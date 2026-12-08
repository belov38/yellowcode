use crate::answer::{AnswerError, NS_WS, Reader, Unrecognized, is, read};
use crate::value::{Uuid, Value};
use crate::xml::escape_text;

pub(crate) fn build_request(path: &str, clsid: Uuid, object: Uuid) -> Vec<u8> {
    let mut r = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><item><path>",
    );
    r.push_str(&escape_text(path));
    r.push_str(&format!(
        "</path><type>{clsid}</type><ref>{object}</ref></item></request>"
    ));
    r.into_bytes()
}

pub(crate) fn parse_answer(
    body: &[u8],
    unrecognized: &mut Vec<Unrecognized>,
) -> Result<Value, AnswerError> {
    read("trdata", body, NS_WS, &[], unrecognized, answer)
}

fn answer(r: &Reader) -> Result<Value, AnswerError> {
    let data = r.one(NS_WS, "data")?.ok_or_else(|| r.missing("data"))?;
    let items: Vec<_> = data.children().filter(|n| n.is_element()).collect();
    let [item] = items.as_slice() else {
        return Err(r.bad("data (not one item)", &items.len().to_string()));
    };
    if !is(*item, NS_WS, "item") {
        return Err(r.bad("data item", item.tag_name().name()));
    }
    let value = item
        .children()
        .find(|n| is(*n, NS_WS, "value"))
        .ok_or_else(|| r.missing("item value"))?;
    crate::xml::typed_value(value, None).map_err(|e| r.bad("item value", &e.to_string()))
}
