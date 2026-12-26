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
    pub(crate) back_color: Option<String>,
    pub(crate) text_color: Option<String>,
    pub(crate) font: bool,
    pub(crate) title_font: bool,
    pub(crate) location: Option<String>,
    pub(crate) picture: Option<String>,
    pub(crate) picture_opaque: bool,
    pub(crate) importance: Option<String>,
    pub(crate) default_button: bool,
    pub(crate) header_title: bool,
    pub(crate) behavior: Option<String>,
    pub(crate) collapsed: bool,
    pub(crate) menu_filled: bool,
    pub(crate) row_filter: bool,
    pub(crate) tags: Vec<String>,
    pub(crate) choice: ChoiceSource,
    pub(crate) texts: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ChoiceSource {
    pub(crate) links: Vec<ChoiceLink>,
    pub(crate) params: Vec<(String, ParamValue)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChoiceLink {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) mode: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ParamValue {
    One(ChoiceValue),
    Array(Vec<ChoiceValue>),
}

pub(crate) fn form_size(text: &str) -> (i64, i64) {
    let Ok(doc) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
        return (0, 0);
    };
    let size = |tag: &str| {
        child(doc.root_element(), tag)
            .and_then(|c| c.text())
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0)
    };
    (size("Width"), size("Height"))
}

fn localized(c: roxmltree::Node) -> Option<(String, String)> {
    if c.tag_name().name() != "NonselectedPictureText" {
        return None;
    }
    let mut items = c.children().filter(|i| i.is_element());
    let (item, None) = (items.next()?, items.next()) else {
        return None;
    };
    let text = child(item, "content")?.text().unwrap_or_default();
    Some((c.tag_name().name().to_string(), text.to_string()))
}

pub(crate) fn of_text(text: &str) -> HashMap<String, Extras> {
    let mut out = HashMap::new();
    let Ok(doc) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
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
            tags: item
                .children()
                .filter(|c| c.is_element())
                .map(|c| c.tag_name().name().to_string())
                .collect(),
            texts: item
                .children()
                .filter(|c| c.is_element() && !c.children().any(|x| x.is_element()))
                .filter_map(|c| {
                    let text = c.text()?.trim().to_string();
                    Some((c.tag_name().name().to_string(), text))
                })
                .chain(item.children().filter_map(localized))
                .collect(),
            ..Extras::default()
        };
        let is = |tag: &str, v: &str| {
            child(item, tag)
                .and_then(|c| c.text())
                .is_some_and(|t| t.trim() == v)
        };
        e.header_title = item.tag_name().name() == "ColumnGroup"
            && is("ShowInHeader", "true")
            && !is("ShowTitle", "false");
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
                "Hyperlink" if item.tag_name().name() == "LabelDecoration" => {
                    e.label_hyperlink = c.text().map(|t| t.trim() == "true");
                }
                "LocationInCommandBar" => e.location = c.text().map(|t| t.trim().to_string()),
                "Picture" => {
                    e.picture_opaque = child(c, "LoadTransparent")
                        .and_then(|r| r.text())
                        .is_some_and(|t| t.trim() == "false");
                    e.picture = child(c, "Ref")
                        .and_then(|r| r.text())
                        .map(|t| t.trim().to_string());
                }
                "DefaultButton" => e.default_button = c.text().is_some_and(|t| t.trim() == "true"),
                "BackColor" => e.back_color = c.text().map(|t| t.trim().to_string()),
                "TextColor" => e.text_color = c.text().map(|t| t.trim().to_string()),
                "Font" => e.font = true,
                "TitleFont" => e.title_font = true,
                "Behavior" => e.behavior = c.text().map(|t| t.trim().to_string()),
                "Collapsed" => e.collapsed = c.text().is_some_and(|t| t.trim() == "true"),
                "ChoiceParameterLinks" => e.choice.links = choice_links(c),
                "ChoiceParameters" => e.choice.params = choice_params(c),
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

fn choice_links(links: roxmltree::Node) -> Vec<ChoiceLink> {
    links
        .children()
        .filter(|c| c.is_element())
        .map(|l| {
            let text = |tag: &str| {
                child(l, tag)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            ChoiceLink {
                name: text("Name"),
                path: text("DataPath"),
                mode: text("ValueChange"),
            }
        })
        .collect()
}

fn choice_params(params: roxmltree::Node) -> Vec<(String, ParamValue)> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let kind = |n: roxmltree::Node, end: &str| {
        n.attribute((XSI, "type")).is_some_and(|t| t.ends_with(end))
    };
    let mut out = Vec::new();
    for p in params.children().filter(|c| c.is_element()) {
        let Some(outer) = child(p, "value") else {
            continue;
        };
        let inner = if kind(outer, "FormChoiceListDesTimeValue") {
            child(outer, "Value").unwrap_or(outer)
        } else {
            outer
        };
        let value = if kind(inner, "FixedArray") {
            ParamValue::Array(
                inner
                    .children()
                    .filter(|c| c.is_element())
                    .map(|v| {
                        if kind(v, "FormChoiceListDesTimeValue") {
                            child(v, "Value").unwrap_or(v)
                        } else {
                            v
                        }
                    })
                    .map(typed_value)
                    .collect(),
            )
        } else {
            ParamValue::One(typed_value(inner))
        };
        out.push((p.attribute("name").unwrap_or("").to_string(), value));
    }
    out
}

fn typed_value(v: roxmltree::Node) -> ChoiceValue {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let ty = v.attribute((XSI, "type")).unwrap_or("");
    let raw = v.text().unwrap_or("");
    let text = raw.trim().to_string();
    match ty.rsplit(':').next().unwrap_or(ty) {
        "string" => ChoiceValue::Str(raw.to_string()),
        "decimal" => ChoiceValue::Decimal(text),
        "boolean" => ChoiceValue::Bool(text == "true"),
        "DesignTimeRef" => ChoiceValue::Ref(text),
        _ => ChoiceValue::Other(ty.to_string(), text),
    }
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
    Some(ChoiceItem {
        value: typed_value(v),
        presentation: pres.and_then(lstr),
        checked: child(it, "CheckState")
            .and_then(|c| c.text())
            .is_some_and(|t| t.trim() == "1"),
    })
}
