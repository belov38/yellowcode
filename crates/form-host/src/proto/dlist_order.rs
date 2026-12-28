use super::dlist::ListAttr;
use crate::proto::query::{QueryError, settings_item_text, settings_x};
use yellowcode_core::remote::planner::X;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ListOrder {
    pub(crate) id: String,
    pub(crate) shown: Vec<(String, bool)>,
    pub(crate) hidden: Vec<(String, bool)>,
}

type Item = (String, bool, bool, bool);

pub(crate) fn of_description(attr: &ListAttr, gone: &[String]) -> ListOrder {
    let items = described(attr)
        .into_iter()
        .filter(|(f, ..)| !gone.contains(&super::dlist::gone_key("order", f)))
        .collect();
    of_items(order_id(attr), items)
}

fn order_id(attr: &ListAttr) -> String {
    (attr.list_settings.iter().find(|s| s.name == "order"))
        .and_then(|s| s.user_id.clone())
        .unwrap_or_default()
}

fn described(attr: &ListAttr) -> Vec<Item> {
    (attr.order_items.iter().enumerate())
        .filter(|(_, (ty, ..))| ty == "OrderItemField")
        .map(|(k, (_, field, dir))| {
            (
                field.clone(),
                dir == "Desc",
                !attr.order_unused.contains(&k),
                attr.order_hidden.contains(&k),
            )
        })
        .collect()
}

fn of_items(id: String, items: Vec<Item>) -> ListOrder {
    let mut out = ListOrder {
        id,
        ..ListOrder::default()
    };
    for (field, desc, used, hidden) in items {
        if used {
            let to = if hidden && !out.id.is_empty() {
                &mut out.hidden
            } else {
                &mut out.shown
            };
            to.push((field, desc));
        }
    }
    out
}

pub(crate) struct ChangedOrder {
    pub(crate) settings: String,
    pub(crate) user: Option<String>,
    pub(crate) rows: ListOrder,
}

fn read(items: &[X]) -> Vec<Item> {
    let text = |x: &X, tag: &str| {
        (x.kids.iter().find(|k| k.name == tag))
            .map(|k| k.text.plain().trim().to_string())
            .unwrap_or_default()
    };
    (items.iter())
        .map(|i| {
            (
                text(i, "field"),
                text(i, "orderType") == "Desc",
                text(i, "use") != "false",
                text(i, "viewMode") == "Inaccessible",
            )
        })
        .filter(|(field, ..)| !field.is_empty())
        .collect()
}

fn written(items: &[X]) -> String {
    let text: String = items.iter().map(settings_item_text).collect();
    super::dlist::numbered_items(&text)
}

pub(crate) fn changed(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
    list: &bsl_vm::Value,
) -> Result<Option<ChangedOrder>, QueryError> {
    let Some(composer) = crate::items::list_composer(list) else {
        return Ok(None);
    };
    let off = crate::items::list_table_off(list) == Some(true);
    if off || !crate::items::list_settings_changed(list) {
        return Ok(None);
    }
    let items_of = |x: &X| -> Vec<X> {
        x.kids
            .iter()
            .filter(|k| k.name == "item")
            .cloned()
            .collect()
    };
    let settings = settings_x(ex, &composer, "Настройки")?;
    let now = (settings.kids.iter().find(|k| k.name == "order"))
        .map(&items_of)
        .unwrap_or_default();
    let users = settings_x(ex, &composer, "ПользовательскиеНастройки")?;
    let user = (users.kids.iter())
        .find(|k| {
            k.attrs
                .iter()
                .any(|(_, n, v)| n == "type" && v.plain().rsplit(':').next() == Some("Order"))
        })
        .map(items_of);
    let gone = crate::items::list_gone(list);
    let mut was = described(attr);
    if was.is_empty() {
        let auto = crate::items::list_auto_order(list);
        was = auto.into_iter().map(|f| (f, false, true, false)).collect();
    }
    was.retain(|(f, ..)| !gone.contains(&super::dlist::gone_key("order", f)));
    let items = read(&now);
    let id = order_id(attr);
    let same_user = user.as_ref().is_none_or(|u| {
        let shown: Vec<Item> = was.iter().filter(|i| !i.3).cloned().collect();
        read(u) == shown
    });
    if items == was && same_user {
        return Ok(None);
    }
    let mut rows = of_items(id, items);
    if let Some(u) = user.as_ref().filter(|_| !rows.id.is_empty()) {
        rows.shown = of_items(String::new(), read(u)).shown;
    }
    Ok(Some(ChangedOrder {
        settings: written(&now),
        user: user.as_deref().map(written),
        rows,
    }))
}

pub(crate) fn apply(
    settings: &mut String,
    o: &ChangedOrder,
    loaded: bool,
) -> Result<(), QueryError> {
    let refused =
        || super::dlist::unobserved("the order the code of a dynamic list left in its settings");
    let end = settings.find("</dcsset:settings>").ok_or_else(refused)?;
    put(
        settings,
        0..end,
        "<dcsset:order>",
        "</dcsset:order>",
        &o.settings,
    )
    .ok_or_else(refused)?;
    let Some(user) = o.user.as_ref().filter(|_| !loaded) else {
        return Ok(());
    };
    let from = settings.find("<dcsset:userSettings").ok_or_else(refused)?;
    let open = "<dcsset:item xsi:type=\"dcsset:Order\">";
    let all = from..settings.len();
    put(settings, all, open, "<dcsset:userSettingID>", user).ok_or_else(refused)
}

fn put(
    text: &mut String,
    within: std::ops::Range<usize>,
    open: &str,
    close: &str,
    items: &str,
) -> Option<()> {
    let from = within.start + text.get(within.clone())?.find(open)? + open.len();
    let to = from + text.get(from..)?.find(close)?;
    let last = text.get(from..to)?.rfind("</dcsset:item>");
    let to = last.map_or(from, |k| from + k + "</dcsset:item>".len());
    text.replace_range(from..to, items);
    Some(())
}
