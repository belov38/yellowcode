use super::query::QueryError;
use bsl_vm::{Arg, Execution, Value};
use dcs_objects::{CellDetails, FieldKind, FieldValue};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!(
        "dcs?cmd=startDetailsProcessingExecute: {}",
        what.into()
    ))
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(crate::proto::exc_text(&e))
}

pub(crate) fn start(
    ex: &mut Execution,
    body: &[u8],
    fallback: &dyn Fn(&str) -> Option<Value>,
) -> Result<String, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(format!("startDetailsProcessingExecute: {e}")))?;
    let root = doc.root_element();
    let all = |name: &str| -> Vec<String> {
        root.children()
            .filter(|n| n.tag_name().name() == name)
            .filter_map(|n| n.text().map(str::to_string))
            .collect()
    };
    let address = all("detailsInformation")
        .into_iter()
        .next()
        .ok_or_else(|| {
            QueryError::Request("startDetailsProcessingExecute without the details".into())
        })?;
    let id: u32 = all("detailsID")
        .first()
        .and_then(|s| s.trim().parse().ok())
        .ok_or_else(|| {
            QueryError::Request("startDetailsProcessingExecute without the cell".into())
        })?;
    let many = all("multipleDetailsID");
    if many.len() > 1 || many.first().is_some_and(|m| m.trim() != id.to_string()) {
        return Err(unobserved("several cells"));
    }
    if !all("availableActions").is_empty() {
        return Err(unobserved("the actions given by the code"));
    }
    let details = ex
        .call_global(
            "ПолучитьИзВременногоХранилища",
            &mut [Arg::Val(Value::from(address.as_str()))],
        )
        .map_err(code)?;
    let details = match dcs_objects::cell_details(&details, id) {
        Some(_) => details,
        None => match fallback(all("fop").first().map_or("", |f| f.trim())) {
            Some(address) => ex
                .call_global("ПолучитьИзВременногоХранилища", &mut [Arg::Val(address)])
                .map_err(code)?,
            None => details,
        },
    };
    let cell = dcs_objects::cell_details(&details, id)
        .ok_or_else(|| unobserved(format!("the cell {id} the output did not describe")))?;
    menu(ex, &cell)
}

pub(crate) fn typed(ex: &mut Execution, v: &Value) -> Result<(String, String), QueryError> {
    let failed = |e: bsl_vm::Exception| QueryError::Code(crate::proto::exc_text(&e));
    let t = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .map_err(failed)?;
    if matches!(t, Value::Undefined) {
        return Err(unobserved("a value without an XML type"));
    }
    let name = ex.get_member(&t, "ИмяТипа").map_err(failed)?;
    let ns = ex.get_member(&t, "URIПространстваИмен").map_err(failed)?;
    let name = ex.present(&name).map_err(failed)?.to_string_lossy();
    let ns = ex.present(&ns).map_err(failed)?.to_string_lossy();
    let prefix = match ns.as_str() {
        "http://v8.1c.ru/8.1/data/enterprise/current-config" => "cfg",
        "http://www.w3.org/2001/XMLSchema" => "xs",
        "" if name.contains('.') => "cfg",
        other => {
            let shown = ex
                .present(v)
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            return Err(unobserved(format!(
                "a value of the namespace «{other}» (the type «{name}», «{shown}»)"
            )));
        }
    };
    let text = ex
        .call_global("XMLСтрока", &mut [Arg::Val(v.clone())])
        .map_err(failed)?;
    let text = ex.present(&text).map_err(failed)?.to_string_lossy();
    Ok((format!("{prefix}:{name}"), text))
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    super::xml::escape_text(s, &mut out);
    out
}

fn opens(xml_type: &str) -> bool {
    xml_type.starts_with("cfg:")
}

fn comparison(f: &FieldValue, ty: &str, text: &str) -> String {
    format!(
        "<parameterValue xsi:type=\"dcsset:FilterItemComparison\"><dcsset:left xsi:type=\"dcscor:Field\">{}</dcsset:left>\
<dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type=\"{ty}\">{}</dcsset:right></parameterValue>",
        esc(&f.path),
        esc(text)
    )
}

fn item(id: u32, text: &str, rest: &str) -> String {
    format!(
        "<subMenu><id>{id}</id><text>{}</text>{rest}</subMenu>",
        esc(text)
    )
}

const SEPARATOR: &str = "<subMenu><id>0</id><text/></subMenu>";

fn menu(ex: &mut Execution, cell: &CellDetails) -> Result<String, QueryError> {
    let mut next = 11u32;
    let mut new_id = || {
        let n = next;
        next += 1;
        n
    };
    let mut open: Vec<(u32, String, String)> = Vec::new();
    let mut filter: Vec<String> = Vec::new();
    let mut filter_one: Option<String> = None;
    let mut order: Vec<String> = Vec::new();
    let mut group: Vec<String> = Vec::new();
    let mut look: Vec<String> = Vec::new();
    for f in cell.own.iter().chain(&cell.above) {
        let (ty, text) = typed(ex, &f.value)?;
        let shown = format!("{} = {}", f.title, f.text);
        let filterable = f.kind != FieldKind::Resource;
        if opens(&ty) {
            let n = new_id();
            open.push((
                n,
                shown.clone(),
                format!(
                    "<parameter>OpenValue</parameter><parameterValue xsi:type=\"{ty}\">{}</parameterValue>",
                    esc(&text)
                ),
            ));
        }
        if filterable {
            let value = comparison(f, &ty, &text);
            filter.push(item(
                new_id(),
                &shown,
                &format!("<parameter>Filter</parameter>{value}"),
            ));
            filter_one = Some(value);
        }
        order.push(item(
            new_id(),
            &f.title,
            &format!(
                "<parameter>Order</parameter><parameterValue xsi:type=\"dcsset:OrderItemField\"><dcsset:field>{}\
</dcsset:field><dcsset:orderType>Asc</dcsset:orderType></parameterValue>",
                esc(&f.path)
            ),
        ));
        if !cell.restriction.contains(&f.path) {
            group.push(item(
                new_id(),
                &f.title,
                &format!(
                    "<parameter>Group</parameter><parameterValue xsi:type=\"dcscor:Field\">{}</parameterValue>",
                    esc(&f.path)
                ),
            ));
        }
        if filterable {
            let value = comparison(f, &ty, &text);
            look.push(item(
                new_id(),
                &shown,
                &format!("<parameter>ApplyAppearance</parameter>{value}"),
            ));
        }
    }
    let first_free = next;
    let mut out = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    out.push_str(&format!("<firstFreeID>{first_free}</firstFreeID>"));
    out.push_str(
        "<topCommands><id>1</id><text>Расшифровать...</text><parameter>DrillDown</parameter>",
    );
    if !cell.grouped {
        out.push_str("<enable>false</enable>");
    }
    out.push_str("</topCommands>");
    match open.as_slice() {
        [(n, shown, rest)] => out.push_str(&format!(
            "<topCommands><id>{n}</id><text>Открыть \"{}\"</text><description>Открыть значение поля</description>{rest}\
</topCommands>",
            esc(shown)
        )),
        [] => out.push_str(
            "<topCommands><id>2</id><text>Открыть</text><description>Открыть значение поля</description>\
<enable>false</enable></topCommands>",
        ),
        many => {
            out.push_str("<topCommands><id>2</id>");
            for (n, shown, rest) in many.iter().rev() {
                out.push_str(&item(*n, shown, rest));
            }
            out.push_str("<text>Открыть</text><description>Открыть значение поля</description></topCommands>");
        }
    }
    let sub = |out: &mut String, list: &[String]| {
        for i in list {
            out.push_str(i);
        }
        if !list.is_empty() {
            out.push_str(SEPARATOR);
        }
    };
    out.push_str("<topCommands><id>3</id>");
    sub(&mut out, &filter);
    let more_filter = match (&filter_one, filter.len()) {
        (Some(v), 1) => v.clone(),
        _ => String::new(),
    };
    out.push_str(&format!(
        "<subMenu><id>4</id><text>Дополнительно...</text><parameter>Filter</parameter>{more_filter}</subMenu>\
<text>Отфильтровать</text><description>Отфильтровать по значению поля</description></topCommands>"
    ));
    out.push_str("<topCommands><id>5</id>");
    sub(&mut out, &order);
    out.push_str(
        "<subMenu><id>6</id><text>Дополнительно...</text><parameter>Order</parameter></subMenu><text>Упорядочить</text>\
<description>Упорядочить по полю</description></topCommands>",
    );
    out.push_str("<topCommands><id>7</id>");
    sub(&mut out, &group);
    out.push_str(
        "<subMenu><id>8</id><text>Дополнительно...</text><parameter>Group</parameter></subMenu><text>Сгруппировать</text>\
<description>Сгруппировать по полю</description></topCommands>",
    );
    out.push_str("<topCommands><id>9</id>");
    sub(&mut out, &look);
    out.push_str(
        "<subMenu><id>10</id><text>Дополнительно...</text><parameter>ApplyAppearance</parameter></subMenu>\
<text>Оформить</text></topCommands>",
    );
    for f in &cell.restriction {
        out.push_str(&format!(
            "<rectrictionFields>{}</rectrictionFields>",
            esc(f)
        ));
    }
    let main = match cell.own.first().map(|f| f.kind) {
        Some(FieldKind::Resource) => "DrillDown",
        _ => "OpenValue",
    };
    out.push_str(&format!("<mainAction>{main}</mainAction></request>"));
    Ok(out)
}
