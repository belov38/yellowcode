pub(crate) fn refusal(text: &str) -> Option<&'static str> {
    if let Some(code) = text
        .strip_prefix("<!--strict338:")
        .and_then(|rest| rest.strip_suffix("-->"))
    {
        return ENTRY_CODES
            .iter()
            .copied()
            .find(|c| c.strip_prefix("strict338:") == Some(code));
    }
    let head = form_head(text);
    let customizable_off = head.contains("<Customizable>false</Customizable>");
    if customizable_off
        && (text.contains("<CommandName>Form.StandardCommand.CustomizeForm</CommandName>")
            || head.contains("<ExcludedCommand>CustomizeForm</ExcludedCommand>"))
    {
        return Some("strict338:customize-form-off");
    }
    for name in excluded(head) {
        if text.contains(&format!(
            "<CommandName>Form.StandardCommand.{name}</CommandName>"
        )) {
            return Some("strict338:excluded-command-button");
        }
    }
    if head.contains("<ReportFormType>") && !head.contains("<AutoShowState>") {
        return Some("strict338:report-auto-show-state");
    }
    if items(text).any(|b| {
        b.contains("<MarkRequiredComplete>")
            && [
                "<FooterHorizontalAlign>",
                "<HeaderHorizontalAlign>",
                "<AutoCellHeight>",
            ]
            .iter()
            .any(|p| b.contains(p))
    }) {
        return Some("strict338:mark-required-order");
    }
    if items(text).any(|b| {
        b.starts_with("<ColumnGroup ")
            && b.contains("<ToolTip>")
            && b.contains("<ToolTipRepresentation>")
    }) {
        return Some("strict338:column-group-tooltip-order");
    }
    if head.contains("\n\t<GroupList>") && head.contains("\n\t<ShowCommandBar>") {
        return Some("strict338:group-list-order");
    }
    if excluded(head).any(|name| name == "Choose") {
        return Some("strict338:form-choose-excluded");
    }
    if main_attribute_type(text).is_none_or(|t| t == "cfg:DynamicList")
        && form_events(text).any(|e| WRITE_EVENTS.contains(&e))
    {
        return Some("strict338:object-event-without-object");
    }
    if unresolved_list_field(text) {
        return Some("strict338:list-field-unresolved");
    }
    None
}

fn unresolved_list_field(text: &str) -> bool {
    let lists: Vec<(&str, bool)> = text
        .split("<Attribute name=\"")
        .skip(1)
        .filter_map(|rest| {
            let (name, body) = rest.split_once('"')?;
            let body = body.split("</Attribute>").next()?;
            body.contains("<Settings xsi:type=\"DynamicList\">")
                .then(|| {
                    (
                        name,
                        body.contains("<ManualQuery>true</ManualQuery>")
                            || body.contains("<MainTable>FilterCriterion."),
                    )
                })
        })
        .collect();
    text.split(">~").skip(1).any(|rest| {
        let path = rest.split('<').next().unwrap_or_default();
        path.ends_with(".DefaultPicture")
            || lists
                .iter()
                .any(|(name, unresolved)| *unresolved && path.split('.').next() == Some(*name))
    })
}

const ENTRY_CODES: [&str; 1] = ["strict338:checkbox-tooltip-color"];

const WRITE_EVENTS: [&str; 6] = [
    "BeforeWrite",
    "AfterWrite",
    "BeforeWriteAtServer",
    "OnWriteAtServer",
    "AfterWriteAtServer",
    "OnReadAtServer",
];

fn form_events(text: &str) -> impl Iterator<Item = &str> {
    let block = text
        .split_once("\n\t<Events>")
        .and_then(|(_, rest)| rest.split_once("\n\t</Events>"))
        .map_or("", |(b, _)| b);
    block
        .split("<Event name=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
}

pub(crate) fn entry_refusal(entry: &brace::Node) -> Option<&'static str> {
    let mut stack = vec![entry];
    while let Some(n) = stack.pop() {
        let Some(l) = n.as_list() else {
            continue;
        };
        let mut i = 0;
        while let Some(e) = l.get(i) {
            if let Some(class) = e.text().and_then(super::decode::class_of)
                && let Some(next) = l.get(i + 1)
                && super::decode::is_item(next)
                && let Some(it) =
                    super::decode::Item::parse_in(next, Some(class), &super::variant::V4_59)
                && checkbox_tooltip_colored(&it)
            {
                return Some("strict338:checkbox-tooltip-color");
            }
            stack.push(e);
            i += 1;
        }
    }
    None
}

fn checkbox_tooltip_colored(it: &super::decode::Item) -> bool {
    let mut all = Vec::new();
    it.walk(&mut all);
    all.into_iter().any(|x| {
        x.class == Some("Field")
            && x.body.get(5).and_then(brace::Node::text) == Some("3")
            && x.nested.iter().any(|(_, n)| {
                n.class.is_none()
                    && n.version == "12"
                    && n.body
                        .get(14)
                        .is_some_and(|c| brace::to_compact(c) != "{4,4,{0},4}")
            })
    })
}

fn form_head(text: &str) -> &str {
    let end = ["<AutoCommandBar", "<ChildItems>", "<Attributes>"]
        .iter()
        .filter_map(|m| text.find(m))
        .min()
        .unwrap_or(text.len());
    text.get(..end).unwrap_or(text)
}

fn excluded(head: &str) -> impl Iterator<Item = &str> {
    head.split("<ExcludedCommand>")
        .skip(1)
        .filter_map(|s| s.split("</ExcludedCommand>").next())
}

fn main_attribute_type(text: &str) -> Option<&str> {
    let at = text.find("<MainAttribute>true</MainAttribute>")?;
    let head = text.get(..at)?;
    let attr = head.get(head.rfind("<Attribute name=")?..)?;
    let ty = attr.split_once("<v8:Type>")?.1;
    ty.split_once("</v8:Type>").map(|(t, _)| t)
}

fn items(text: &str) -> impl Iterator<Item = &str> {
    let starts: Vec<usize> = text
        .match_indices(" id=\"")
        .filter_map(|(at, _)| text.get(..at)?.rfind('<'))
        .collect();
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .copied()
        .chain(std::iter::once(text.len()))
        .collect();
    starts
        .into_iter()
        .zip(ends)
        .filter_map(move |(a, b)| text.get(a..b))
}
