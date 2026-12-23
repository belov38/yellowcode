use std::collections::HashMap;

use form_model::LStr;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ChoiceValue {
    Str(String),
    Decimal(String),
    Bool(bool),
    Ref(String),
    Other(String, String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChoiceItem {
    pub(crate) value: ChoiceValue,
    pub(crate) presentation: Option<LStr>,
    pub(crate) checked: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Extras {
    pub(crate) choices: Vec<ChoiceItem>,
    pub(crate) label_hyperlink: Option<bool>,
    pub(crate) back_color: bool,
    pub(crate) text_color: bool,
    pub(crate) location: Option<String>,
    pub(crate) picture: Option<String>,
    pub(crate) importance: Option<String>,
    pub(crate) default_button: bool,
    pub(crate) behavior: Option<String>,
    pub(crate) collapsed: bool,
    pub(crate) menu_filled: bool,
}

pub(crate) fn of_text(text: &str) -> HashMap<String, Extras> {
    let mut out = HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')) else {
        return out;
    };
    for item in doc.descendants().filter(|n| {
        n.is_element()
            && n.attribute("name").is_some()
            && n.attribute("id").is_some()
            && n.parent_element()
                .is_some_and(|p| p.tag_name().name() == "ChildItems")
    }) {
        let mut e = Extras {
            importance: item.attribute("DisplayImportance").map(str::to_string),
            ..Extras::default()
        };
        for c in item.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "ChoiceList" => {
                    e.choices = c
                        .children()
                        .filter(|i| i.is_element() && i.tag_name().name() == "Item")
                        .filter_map(choice_item)
                        .collect();
                }
                "Hiperlink" if item.tag_name().name() == "LabelField" => {
                    e.label_hyperlink = c.text().map(|t| t.trim() == "true");
                }
                "LocationInCommandBar" => e.location = c.text().map(|t| t.trim().to_string()),
                "Picture" => {
                    e.picture = child(c, "Ref")
                        .and_then(|r| r.text())
                        .map(|t| t.trim().to_string());
                }
                "DefaultButton" => e.default_button = c.text().is_some_and(|t| t.trim() == "true"),
                "Behavior" => e.behavior = c.text().map(|t| t.trim().to_string()),
                "Collapsed" => e.collapsed = c.text().is_some_and(|t| t.trim() == "true"),
                "BackColor" => e.back_color = true,
                "TextColor" => e.text_color = true,
                _ => {}
            }
        }
        if let Some(name) = item.attribute("name") {
            out.insert(name.to_string(), e);
        }
    }
    out
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn lstr(n: roxmltree::Node) -> Option<LStr> {
    let items: Vec<(String, String)> = n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
        .filter_map(|i| {
            let lang = child(i, "lang")?.text().unwrap_or("").to_string();
            let content = child(i, "content")?.text().unwrap_or("").to_string();
            Some((lang, content))
        })
        .collect();
    (!items.is_empty()).then_some(LStr(items))
}

fn choice_item(it: roxmltree::Node) -> Option<ChoiceItem> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let outer = child(it, "Value")?;
    let des_time = outer
        .attribute((XSI, "type"))
        .is_some_and(|t| t.ends_with("FormChoiceListDesTimeValue"));
    let (v, pres) = if des_time {
        (child(outer, "Value")?, child(outer, "Presentation"))
    } else {
        (outer, child(it, "Presentation"))
    };
    let ty = v.attribute((XSI, "type")).unwrap_or("");
    let raw = v.text().unwrap_or("");
    let text = raw.trim().to_string();
    let value = match ty.rsplit(':').next().unwrap_or(ty) {
        "string" => ChoiceValue::Str(raw.to_string()),
        "decimal" => ChoiceValue::Decimal(text),
        "boolean" => ChoiceValue::Bool(text == "true"),
        "DesignTimeRef" => ChoiceValue::Ref(text),
        _ => ChoiceValue::Other(ty.to_string(), text),
    };
    Some(ChoiceItem {
        value,
        presentation: pres.and_then(lstr),
        checked: child(it, "CheckState")
            .and_then(|c| c.text())
            .is_some_and(|t| t.trim() == "1"),
    })
}
