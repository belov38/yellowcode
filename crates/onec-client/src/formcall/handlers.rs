use roxmltree::{Document, Node};

use super::calls::{Commons, calls_in, calls_of, defined_names};
use super::code::Code;
use super::event_names::EVENTS;
use super::items::{FormItem, ITEM_TAGS};
use super::{FormError, NS_LF, ServerMethod, body_of, find_method, shape, words};
use crate::write::same_name;
use crate::xml;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandlerPlace {
    Server,
    Client,
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportHint {
    pub method: String,
    pub attribute: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventHandler {
    pub item: Option<String>,
    pub path: Option<String>,
    pub event_id: String,
    pub event: Option<&'static str>,
    pub event_en: Option<&'static str>,
    pub handler: String,
    pub call_type: Option<String>,
    pub place: HandlerPlace,
    pub calls: Vec<String>,
    pub reports: Vec<ReportHint>,
}

impl EventHandler {
    pub fn event_name(&self) -> &str {
        self.event.unwrap_or(&self.event_id)
    }

    pub fn item_shown(&self) -> Option<&str> {
        self.path.as_deref().or(self.item.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerCallType {
    Before,
    After,
    Override,
}

impl HandlerCallType {
    pub(super) fn parse(raw: Option<&str>) -> Option<Self> {
        match raw {
            None | Some("Before") => Some(Self::Before),
            Some("After") => Some(Self::After),
            Some("Override") => Some(Self::Override),
            Some(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventHandlerSlot {
    pub handlers: Vec<(String, HandlerCallType)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FormEventChain {
    pub slots: Vec<EventHandlerSlot>,
}

impl FormEventChain {
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|s| s.handlers.is_empty())
    }

    pub fn handler_names(&self) -> Vec<&str> {
        self.slots
            .iter()
            .flat_map(|s| s.handlers.iter().map(|(n, _)| n.as_str()))
            .collect()
    }

    pub fn first_handler(&self) -> Option<&str> {
        self.slots
            .iter()
            .flat_map(|s| s.handlers.iter())
            .next()
            .map(|(n, _)| n.as_str())
    }
}

pub(super) struct HandlerContext<'a, 'c, 'f> {
    pub(super) methods: &'a [ServerMethod],
    pub(super) client: Option<&'a str>,
    pub(super) ext_clients: &'a [String],
    pub(super) whole: bool,
    pub(super) commons: Option<&'a mut Commons<'c, 'f>>,
    pub(super) fields: Vec<String>,
    pub(super) sheets: Vec<String>,
}

pub(super) fn event_of(id: &str) -> Option<(&'static str, &'static str)> {
    let id = id.to_ascii_lowercase();
    EVENTS
        .binary_search_by(|(i, _, _)| (*i).cmp(id.as_str()))
        .ok()
        .map(|at| (EVENTS[at].1, EVENTS[at].2))
}

fn local<'a>(n: &Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn item_of(event: Node) -> Option<String> {
    event
        .ancestors()
        .skip(1)
        .filter(|a| a.is_element() && a.tag_name().namespace() == Some(NS_LF))
        .find(|a| ITEM_TAGS.contains(&local(a)) && a.attribute("name").is_some())
        .and_then(|a| a.attribute("name"))
        .map(str::to_string)
}

pub(super) type RawHandler = (Option<String>, String, String, Option<String>);

pub(super) fn read_handlers(body: &[u8]) -> Result<Vec<RawHandler>, FormError> {
    const A: &str = "logForm/elements";
    let text = xml::value_text(body);
    let doc = Document::parse(&text).map_err(|e| shape(A, e.to_string()))?;
    let mut out = Vec::new();
    for e in doc.root_element().descendants().filter(|n| {
        n.is_element() && n.tag_name().namespace() == Some(NS_LF) && local(n) == "event"
    }) {
        if e.ancestors()
            .any(|a| a.is_element() && local(&a) == "navigator")
        {
            continue;
        }
        let Some(id) = e.attribute("id") else {
            continue;
        };
        let item = item_of(e);
        for h in e
            .descendants()
            .filter(|n| n.is_element() && local(n) == "handler")
        {
            let Some(name) = h.attribute("handlerName").filter(|n| !n.is_empty()) else {
                continue;
            };
            let call_type = h
                .attribute("callType")
                .filter(|c| *c != "Before")
                .map(str::to_string);
            out.push((
                item.clone(),
                id.to_ascii_lowercase(),
                name.to_string(),
                call_type,
            ));
        }
    }
    Ok(out)
}

pub(super) fn read_slots(parent: Node) -> FormEventChain {
    let mut slots = Vec::new();
    for hs in parent
        .children()
        .filter(|n| n.is_element() && local(n) == "handlers")
    {
        let mut handlers = Vec::new();
        for h in hs
            .children()
            .filter(|n| n.is_element() && local(n) == "handler")
        {
            let Some(name) = h.attribute("handlerName").filter(|n| !n.is_empty()) else {
                continue;
            };
            let ct =
                HandlerCallType::parse(h.attribute("callType")).unwrap_or(HandlerCallType::Before);
            handlers.push((name.to_string(), ct));
        }
        slots.push(EventHandlerSlot { handlers });
    }
    FormEventChain { slots }
}

pub(super) fn read_event_chains(
    body: &[u8],
) -> Result<Vec<(Option<String>, String, FormEventChain)>, FormError> {
    const A: &str = "logForm/elements";
    let text = xml::value_text(body);
    let doc = Document::parse(&text).map_err(|e| shape(A, e.to_string()))?;
    let mut out = Vec::new();
    for e in doc.root_element().descendants().filter(|n| {
        n.is_element() && n.tag_name().namespace() == Some(NS_LF) && local(n) == "event"
    }) {
        if e.ancestors()
            .any(|a| a.is_element() && local(&a) == "navigator")
        {
            continue;
        }
        let Some(id) = e.attribute("id") else {
            continue;
        };
        let chain = read_slots(e);
        if chain.is_empty() {
            continue;
        }
        out.push((item_of(e), id.to_ascii_lowercase(), chain));
    }
    Ok(out)
}

pub(super) fn handlers_of(
    body: &[u8],
    cx: &mut HandlerContext,
) -> Result<Vec<EventHandler>, FormError> {
    let code = cx.client.map(Code::of);
    let ext_codes: Vec<Code> = cx.ext_clients.iter().map(|s| Code::of(s)).collect();
    let items = super::items::read_elements(body)
        .map(|i| i.list)
        .unwrap_or_default();
    let mut out = Vec::new();
    for (item, event_id, handler, call_type) in read_handlers(body)? {
        let names = event_of(&event_id);
        let (place, calls) = place_of(
            &handler,
            names,
            call_type.is_some(),
            code.as_ref(),
            &ext_codes,
            cx,
        );
        let reports = match (&place, &item, &code) {
            (HandlerPlace::Client, Some(group), Some(code))
                if names.is_some_and(|(en, _)| en == "OnCurrentPageChange") =>
            {
                report_hints(&items, group, code, &handler, cx)
            }
            _ => Vec::new(),
        };
        out.push(EventHandler {
            path: item
                .as_deref()
                .and_then(|i| column_path(&items, i, &cx.fields)),
            item,
            event: names.map(|(_, ru)| ru),
            event_en: names.map(|(en, _)| en),
            event_id,
            handler,
            call_type,
            place,
            calls,
            reports,
        });
    }
    Ok(out)
}

fn place_of(
    handler: &str,
    names: Option<(&str, &str)>,
    extension: bool,
    code: Option<&Code>,
    ext_codes: &[Code],
    cx: &mut HandlerContext,
) -> (HandlerPlace, Vec<String>) {
    if find_method(cx.methods, handler).is_some()
        || names.is_some_and(|(en, _)| en.ends_with("AtServer"))
    {
        return (HandlerPlace::Server, Vec::new());
    }
    for ext_code in ext_codes.iter().rev() {
        if let Some(body) = body_of(&ext_code.text, handler) {
            let calls = calls_of(ext_code, body, cx.methods, cx.commons.as_deref_mut());
            return (HandlerPlace::Client, calls);
        }
    }
    let Some(code) = code else {
        return (
            HandlerPlace::Unknown("the client module was not read".to_string()),
            Vec::new(),
        );
    };
    if let Some(body) = body_of(&code.text, handler) {
        let calls = calls_of(code, body, cx.methods, cx.commons.as_deref_mut());
        return (HandlerPlace::Client, calls);
    }
    let key = handler.to_lowercase();
    let defined = defined_names(&code.text)
        .iter()
        .filter(|n| **n == key)
        .count();
    let mut reason = if defined > 1 {
        "defined more than once in the code the thin client compiles".to_string()
    } else if cx.whole {
        "the form module has no procedure of this name (neither part of it, nor its server methods)"
            .to_string()
    } else {
        "not in the client part of the module (its out-of-context part was not read)".to_string()
    };
    if extension {
        reason.push_str("; a handler of an extension");
    }
    (HandlerPlace::Unknown(reason), Vec::new())
}

fn item_named<'i>(items: &'i [FormItem], name: &str) -> Option<&'i FormItem> {
    items.iter().find(|i| same_name(&i.name, name))
}

fn parent_of<'i>(items: &'i [FormItem], item: &FormItem) -> Option<&'i FormItem> {
    let p = item.parent?;
    items.iter().find(|i| i.id == p)
}

fn column_path(items: &[FormItem], name: &str, fields: &[String]) -> Option<String> {
    let item = item_named(items, name)?;
    let path = item.data_path.as_deref()?;
    let mut up = parent_of(items, item);
    let table = loop {
        let a = up?;
        if a.tag == "table" {
            break a;
        }
        up = parent_of(items, a);
    };
    let rest = path
        .get(table.data_path.as_deref()?.len()..)
        .filter(|r| r.starts_with('.'))?;
    let column = rest.rsplit('.').next().filter(|c| !c.is_empty())?;
    let shown = fields
        .iter()
        .find(|f| same_name(f, column))
        .map_or(item.name.as_str(), String::as_str);
    Some(format!("{}.{shown}", table.name))
}

fn report_hints(
    items: &[FormItem],
    group: &str,
    code: &Code,
    handler: &str,
    cx: &mut HandlerContext,
) -> Vec<ReportHint> {
    let Some(body) = body_of(&code.text, handler) else {
        return Vec::new();
    };
    let from = (body.as_ptr() as usize).saturating_sub(code.text.as_ptr() as usize);
    let to = from + body.len();
    let mut out: Vec<ReportHint> = Vec::new();
    for sheet in items
        .iter()
        .filter(|i| i.kind.as_deref() == Some("SpreadsheetDocumentField"))
    {
        let Some(attribute) = sheet
            .data_path
            .as_deref()
            .and_then(|p| cx.sheets.iter().find(|s| same_name(s, p)))
            .cloned()
        else {
            continue;
        };
        let mut up = parent_of(items, sheet);
        let page = loop {
            let Some(a) = up else { break None };
            let parent = parent_of(items, a);
            if a.kind.as_deref() == Some("Page")
                && parent.is_some_and(|p| same_name(&p.name, group))
            {
                break Some(a);
            }
            up = parent;
        };
        let Some(page) = page else {
            continue;
        };
        let Some((start, end)) = branch_of(code, from, to, &page.name) else {
            continue;
        };
        for m in calls_in(code, start, end, cx.methods, cx.commons.as_deref_mut()) {
            let callable = find_method(cx.methods, &m).is_some_and(|s| s.required == 0);
            if callable
                && !out
                    .iter()
                    .any(|h| same_name(&h.method, &m) && same_name(&h.attribute, &attribute))
            {
                out.push(ReportHint {
                    method: m,
                    attribute: attribute.clone(),
                });
            }
        }
    }
    out
}

fn branch_of(code: &Code, from: usize, to: usize, page: &str) -> Option<(usize, usize)> {
    let text = &code.text;
    let named = code
        .strings_in(from, to)
        .find(|(_, s)| same_name(s.trim(), page))
        .map(|(p, _)| p);
    let by_item = words(&text[from..to])
        .into_iter()
        .map(|(p, w)| (from + p, w))
        .find(|(p, w)| {
            same_name(w, page) && {
                let before = text[..*p].trim_end();
                before.strip_suffix('.').is_some_and(|b| {
                    let b = b.trim_end().to_lowercase();
                    b.ends_with("элементы") || b.ends_with("items")
                })
            }
        })
        .map(|(p, _)| p);
    let at = match (named, by_item) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b)?,
    };
    let rest = words(&text[at..to]);
    let then = rest
        .iter()
        .find(|(_, w)| matches!(w.to_lowercase().as_str(), "тогда" | "then"))?;
    let start = at + then.0 + then.1.len();
    let mut depth = 0usize;
    for (p, w) in words(&text[start..to]) {
        match w.to_lowercase().as_str() {
            "если" | "if" => depth += 1,
            "конецесли" | "endif" if depth > 0 => depth -= 1,
            "иначеесли" | "elsif" | "иначе" | "else" | "конецесли" | "endif" if depth == 0 =>
            {
                return Some((start, start + p));
            }
            _ => {}
        }
    }
    None
}
