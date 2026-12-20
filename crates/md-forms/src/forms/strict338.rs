pub(crate) fn refusal(text: &str) -> Option<&'static str> {
    let head = form_head(text);
    let customizable_off = head.contains("<Customizable>false</Customizable>");
    if customizable_off
        && (text.contains("<CommandName>Form.StandardCommand.CustomizeForm</CommandName>")
            || head.contains("<ExcludedCommand>CustomizeForm</ExcludedCommand>"))
    {
        return Some("strict338:customize-form-off");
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
        !path.ends_with(".DefaultPicture")
            && lists
                .iter()
                .any(|(name, unresolved)| *unresolved && path.split('.').next() == Some(*name))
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
