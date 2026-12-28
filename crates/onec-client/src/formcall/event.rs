use super::handlers::{FormEventChain, HandlerPlace};
use super::{FormError, FormRun, refused};
use crate::write::same_name;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventPlan {
    pub target: String,
    pub item: Option<(i64, String)>,
    pub event_en: Option<&'static str>,
    pub handler: String,
    pub chain: FormEventChain,
    pub page: Option<(i64, String)>,
    pub text: Option<String>,
    pub column: Option<String>,
}

fn names_event(ev: &str, id: &str, en: Option<&str>, ru: Option<&str>) -> bool {
    id.eq_ignore_ascii_case(ev)
        || en.is_some_and(|n| same_name(n, ev))
        || ru.is_some_and(|n| same_name(n, ev))
}

const TEXT_EVENTS: [&str; 2] = ["TextEditEnd", "AutoComplete"];

impl FormRun {
    pub(super) fn event_plan(
        &self,
        target: &str,
        page: Option<&str>,
        text: Option<&str>,
    ) -> Result<EventPlan, FormError> {
        if self.events.is_none() {
            return Err(refused(format!(
                "--event {target}: the events of the form were not read"
            )));
        }
        let (item, ev) = match target.rsplit_once('.') {
            Some((i, e)) => (Some(i.trim()), e.trim()),
            None => (None, target.trim()),
        };
        let of_item = |h: &&super::EventHandler| match (item, &h.item) {
            (None, None) => true,
            (Some(i), Some(n)) => {
                same_name(i, n) || h.path.as_deref().is_some_and(|p| same_name(i, p))
            }
            _ => false,
        };
        let handlers: Vec<&super::EventHandler> =
            self.view.handlers.iter().filter(of_item).collect();
        let found: Vec<&super::EventHandler> = handlers
            .iter()
            .copied()
            .filter(|h| names_event(ev, &h.event_id, h.event_en, h.event))
            .collect();
        let whose = item.map_or_else(|| "the form".to_string(), |i| format!("the item {i}"));
        let h = match found.first().copied() {
            Some(one) => one,
            None => {
                if let Some(plan) = self.selection_in_column(item, ev, page, text) {
                    return plan;
                }
                let events: Vec<&str> = handlers.iter().map(|h| h.event_name()).collect();
                return Err(refused(format!(
                    "--event {target}: {whose} has no handler of the event {ev}; its events with handlers: {}",
                    if events.is_empty() {
                        "none".to_string()
                    } else {
                        events.join(", ")
                    }
                )));
            }
        };
        for entry in &found {
            match &entry.place {
                HandlerPlace::Client => {}
                HandlerPlace::Server => {
                    return Err(refused(format!(
                        "--event {target}: its handler {} runs on the server (an event of the server is not run by \
                         --event; a server method of the form is called by --call)",
                        entry.handler
                    )));
                }
                HandlerPlace::Unknown(r) => {
                    return Err(refused(format!(
                        "--event {target}: its handler {} is not known: {r}",
                        entry.handler
                    )));
                }
            }
        }
        let item_of = match &h.item {
            Some(n) => Some(
                self.find_item(n)
                    .map(|i| (i.id, i.name.clone()))
                    .ok_or_else(|| {
                        refused(format!("--event {target}: the item {n} was not read"))
                    })?,
            ),
            None => None,
        };
        let page_change = h.event_en == Some("OnCurrentPageChange");
        let page = match (page, page_change, &item_of) {
            (None, true, _) => {
                return Err(refused(format!(
                    "--event {target}: the page change needs the new page (--page)"
                )));
            }
            (Some(p), true, Some((group, _))) => {
                let pages: Vec<&super::FormItem> = self
                    .items()
                    .iter()
                    .filter(|i| i.parent == Some(*group) && i.kind.as_deref() == Some("Page"))
                    .collect();
                let found = pages
                    .iter()
                    .find(|i| same_name(&i.name, p))
                    .ok_or_else(|| {
                        let names: Vec<&str> = pages.iter().map(|i| i.name.as_str()).collect();
                        refused(format!(
                            "--page {p}: not a page of {}; its pages: {}",
                            h.item.as_deref().unwrap_or(""),
                            names.join(", ")
                        ))
                    })?;
                Some((found.id, found.name.clone()))
            }
            (Some(p), _, _) => {
                return Err(refused(format!(
                    "--page {p}: the page is given for a page change (ПриСменеСтраницы), not for {target}"
                )));
            }
            (None, _, _) => None,
        };
        let takes_text = h.event_en.is_some_and(|e| TEXT_EVENTS.contains(&e));
        let text = match (text, takes_text) {
            (Some(t), true) => Some(t.to_string()),
            (None, true) => {
                return Err(refused(format!(
                    "--event {target}: the event needs the text typed (--text)"
                )));
            }
            (Some(_), false) => {
                return Err(refused(format!(
                    "--text: the text is given for the end of the input of a text (ОкончаниеВводаТекста, \
                     АвтоПодбор), not for {target}"
                )));
            }
            (None, false) => None,
        };
        let shown = match h.item_shown() {
            Some(i) => format!("{i}.{}", h.event_name()),
            None => h.event_name().to_string(),
        };
        let chain = self
            .item_event_chain(h.item.as_deref(), &h.event_id)
            .cloned()
            .unwrap_or_else(|| FormEventChain {
                slots: found
                    .iter()
                    .map(|entry| {
                        let ct = match entry.call_type.as_deref() {
                            Some("After") => super::handlers::HandlerCallType::After,
                            Some("Override") => super::handlers::HandlerCallType::Override,
                            _ => super::handlers::HandlerCallType::Before,
                        };
                        super::handlers::EventHandlerSlot {
                            handlers: vec![(entry.handler.clone(), ct)],
                        }
                    })
                    .collect(),
            });
        Ok(EventPlan {
            target: shown,
            item: item_of,
            event_en: h.event_en,
            handler: h.handler.clone(),
            chain,
            page,
            text,
            column: None,
        })
    }

    fn selection_in_column(
        &self,
        item: Option<&str>,
        ev: &str,
        page: Option<&str>,
        text: Option<&str>,
    ) -> Option<Result<EventPlan, FormError>> {
        let (table, column) = item?.rsplit_once('.')?;
        let table = self.find_item(table.trim())?;
        let column = self
            .find_item(&format!("{}{}", table.name, column.trim()))
            .or_else(|| self.find_item(column.trim()))?;
        let mut up = column.parent;
        while up != Some(table.id) {
            up = self.item(up?)?.parent;
        }
        self.view.handlers.iter().find(|h| {
            h.item.as_deref().is_some_and(|n| same_name(n, &table.name))
                && h.event_en == Some("Selection")
                && names_event(ev, &h.event_id, h.event_en, h.event)
        })?;
        Some(
            self.event_plan(&format!("{}.{ev}", table.name), page, text)
                .map(|plan| EventPlan {
                    column: Some(column.name.clone()),
                    ..plan
                }),
        )
    }
}
