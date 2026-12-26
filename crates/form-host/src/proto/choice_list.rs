use super::query::QueryError;
use super::xml::escape;
use crate::items::ItemsObject;
use bsl_vm::{Execution, Value};
use form_model::{Item, ItemKind};
use md_model::Configuration;

pub(crate) struct ChoiceList {
    id: i32,
    name: String,
    kind: ItemKind,
    list: String,
    titles: Vec<String>,
}

fn unobserved(what: String) -> QueryError {
    QueryError::Unobserved(what)
}

fn titles(ex: &mut Execution, list: &[(Value, String, bool)]) -> Result<Vec<String>, QueryError> {
    list.iter()
        .map(|(v, shown, _)| {
            if shown.is_empty() {
                super::created::text(ex, "Строка", v)
            } else {
                Ok(shown.clone())
            }
        })
        .collect()
}

pub(crate) fn val_list(ex: &mut Execution, list: &Value) -> Result<String, QueryError> {
    list_as(ex, list, "lf:valList")
}

pub(super) fn list_as(ex: &mut Execution, list: &Value, tag: &str) -> Result<String, QueryError> {
    let mut out = String::new();
    super::query::write_xdto_value(&mut out, ex, list, false)?;
    let body = out
        .strip_prefix("<uo:v")
        .and_then(|b| b.strip_suffix("</uo:v>"))
        .ok_or_else(|| unobserved(format!("the XDTO of a choice list: {out}")))?;
    let ui = if body.contains("v8ui:") && !body.contains(" xmlns:v8ui=") {
        " xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\""
    } else {
        ""
    };
    Ok(format!("<{tag}{ui}{body}</{tag}>"))
}

fn as_loaded(list: &str, count: usize) -> bool {
    let number = |text: &str| text.split('<').next().and_then(|n| n.parse::<i64>().ok());
    let count = i64::try_from(count).unwrap_or(i64::MAX);
    let last = list
        .split("<v8:lastId xsi:type=\"xs:decimal\">")
        .nth(1)
        .and_then(number);
    let ids = list
        .split("<v8:id xsi:type=\"xs:decimal\">")
        .skip(1)
        .filter_map(number);
    last == Some(count - 1) && ids.eq(0..count)
}

pub(crate) fn changed_lists(
    ex: &mut Execution,
    all: &ItemsObject,
    flat: &[(i32, String, ItemKind)],
) -> Result<Vec<ChoiceList>, QueryError> {
    let mut out = Vec::new();
    for (id, name, kind) in flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let Some(value) = it.property("СписокВыбора") else {
            continue;
        };
        let Some(items) = bsl_stdlib::value_list_items(&value) else {
            continue;
        };
        let list = val_list(ex, &value)?;
        let described =
            items.is_empty() && !it.has_described_choices() || it.choice_list_as_described();
        if described && as_loaded(&list, items.len()) {
            continue;
        }
        if !matches!(kind, ItemKind::InputField | ItemKind::RadioButtonField) {
            return Err(unobserved(format!(
                "the choice list of the item {name} of the kind {kind:?} filled on the server"
            )));
        }
        out.push(ChoiceList {
            id: *id,
            name: name.clone(),
            kind: kind.clone(),
            list,
            titles: titles(ex, &items)?,
        });
    }
    Ok(out)
}

pub(crate) fn changes(
    ex: &mut Execution,
    cfg: &Configuration,
    all: &ItemsObject,
    items: &[Item],
    before: &[ChoiceList],
    after: &[ChoiceList],
) -> Result<(String, String), QueryError> {
    let (mut elchs, mut pre) = (String::new(), String::new());
    for l in after {
        let old = before.iter().find(|b| b.id == l.id);
        if old.is_some_and(|b| b.list == l.list) {
            continue;
        }
        let data = match l.kind {
            ItemKind::RadioButtonField => "lf:radioData",
            _ => "lf:inputData",
        };
        elchs.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{}\"><lf:field><{data}>{}</{data}></lf:field></lf:elemcs>",
            l.id, l.list
        ));
        if l.kind != ItemKind::RadioButtonField {
            continue;
        }
        let shown = match old {
            Some(b) => b.titles.clone(),
            None => {
                let described = all
                    .by_name(&l.name)
                    .and_then(|i| i.described_choice_items())
                    .unwrap_or_default();
                titles(ex, &described)?
            }
        };
        if shown == l.titles {
            continue;
        }
        if shown.is_empty() || l.titles.is_empty() {
            return Err(unobserved(format!(
                "the layout of the radio buttons {} whose list the code filled from empty or emptied",
                l.name
            )));
        }
        pre.push_str(&radio_layout(cfg, items, l, shown.len()));
    }
    Ok((elchs, pre))
}

fn radio_layout(cfg: &Configuration, items: &[Item], l: &ChoiceList, old: usize) -> String {
    let props = find(items, &l.name).map(|i| &i.props);
    let tumbler = props.and_then(|p| p.radio_button_type.as_deref()) == Some("Tumbler");
    let max = props
        .and_then(|p| p.columns_count)
        .and_then(|c| usize::try_from(c).ok())
        .unwrap_or(0);
    let columns = |n: usize| {
        if super::hippo::is_v85_iface(cfg) && !tumbler {
            0
        } else {
            n.min(max)
        }
    };
    let mut out = String::from("<hlfl:item name=\"");
    escape(&l.name, &mut out);
    out.push_str(if tumbler {
        "\"><hlfl:elem xsi:type=\"hlfl:Tumbler\""
    } else {
        "\"><hlfl:elem xsi:type=\"hlfl:RadioGroup\""
    });
    let now = columns(l.titles.len());
    if now != columns(old) {
        out.push_str(&format!(" clmnsCnt=\"{now}\""));
    }
    out.push('>');
    out.push_str(if tumbler {
        "<hlfl:items>"
    } else {
        "<hlfl:titles>"
    });
    for t in &l.titles {
        match (tumbler, t.is_empty()) {
            (true, true) => out.push_str("<hlfl:item/>"),
            (true, false) => {
                out.push_str("<hlfl:item title=\"");
                escape(t, &mut out);
                out.push_str("\"/>");
            }
            (false, _) => {
                out.push_str("<hlfl:item>");
                escape(t, &mut out);
                out.push_str("</hlfl:item>");
            }
        }
    }
    out.push_str(if tumbler {
        "</hlfl:items>"
    } else {
        "</hlfl:titles>"
    });
    out.push_str("</hlfl:elem></hlfl:item>");
    out
}

fn find<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
    items.iter().find_map(|i| {
        if i.name == name {
            return Some(i);
        }
        find(&i.children, name).or_else(|| find(&i.parts, name))
    })
}
