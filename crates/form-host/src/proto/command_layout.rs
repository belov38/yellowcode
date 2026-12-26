use bsl_vm::Value;
use form_model::Item;
use roxmltree::Node;

use super::xml::escape;
use crate::commands::FormCommands;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn text(v: Option<Value>) -> String {
    match v {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn find<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
    items.iter().find_map(|i| {
        (i.name == name)
            .then_some(i)
            .or_else(|| find(&i.children, name))
            .or_else(|| find(&i.parts, name))
    })
}

fn put_title(pre: &mut String, name: &str, title: &str) {
    let (mut n, mut t) = (String::new(), String::new());
    escape(name, &mut n);
    escape(title, &mut t);
    let head = format!("<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Command\"");
    if let Some(at) = pre.find(&head)
        && let Some(end) = pre[at..].find("</hlfl:item>").map(|e| at + e)
        && let Some(e) = pre[at..end].find("<hlfl:e ").map(|e| at + e)
        && let Some(close) = pre[e..end].find("/>").map(|c| e + c)
    {
        pre.replace_range(
            close..close + 2,
            &format!("><hlfl:title>{t}</hlfl:title></hlfl:e>"),
        );
        return;
    }
    pre.push_str(&format!(
        "{head}><hlfl:e><hlfl:title>{t}</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>"
    ));
}

pub(crate) fn retitled(
    commands: &FormCommands,
    items: &[&[Item]],
    elements: &str,
    layout: &str,
    pre: &mut String,
    post: &mut String,
) {
    let (Ok(els), Ok(doc)) = (
        xml_tree::parse(elements.trim_start_matches('\u{feff}')),
        xml_tree::parse(layout.trim_start_matches('\u{feff}')),
    ) else {
        return;
    };
    for node in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "item" && n.attribute("name").is_some())
    {
        let Some(elem) = child(node, "elem") else {
            continue;
        };
        let laid = |a: &roxmltree::Attribute<'_, '_>| a.name() == "type";
        if elem.attributes().find(laid).map(|a| a.value()) != Some("hlfl:Command") {
            continue;
        }
        let (Some(name), Some(e)) = (node.attribute("name"), child(elem, "e")) else {
            continue;
        };
        let button = e.attribute("formItem").unwrap_or(name);
        let Some(command) = items
            .iter()
            .find_map(|i| find(i, button))
            .and_then(|i| i.props.command_name.as_deref())
            .and_then(|c| c.strip_prefix("Form.Command."))
            .and_then(|c| commands.command(c))
            .filter(|c| c.retitled())
        else {
            continue;
        };
        let described = els
            .descendants()
            .find(|n| n.tag_name().name() == "button" && n.attribute("name") == Some(button));
        let own = |what: &str| {
            described.is_some_and(|d| {
                child(d, what).is_some()
                    || (what == "tooltip"
                        && d.children()
                            .filter(|c| c.tag_name().name() == "predefined")
                            .any(|p| child(p, "extTooltip").is_some()))
            })
        };
        if !own("title") {
            let mut title = text(command.prop("Заголовок"));
            if title.is_empty() {
                title = command.name().to_string();
            }
            let title = title.replace("\r\n", " ").replace(['\r', '\n'], " ");
            if child(e, "title").and_then(|t| t.text()).unwrap_or("") != title {
                put_title(pre, name, &title);
            }
        }
        let shown = matches!(
            described.and_then(|d| d.attribute("tooltipRepres")),
            None | Some("Auto" | "Balloon")
        );
        if shown && !own("tooltip") && command.tooltip_set() {
            let tip = text(command.prop("Подсказка"));
            let old = child(elem, "tooltip").and_then(|t| t.text()).unwrap_or("");
            if old != tip {
                let (mut n, mut t) = (String::new(), String::new());
                escape(name, &mut n);
                escape(&tip, &mut t);
                post.push_str(&format!(
                    "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Command\">"
                ));
                if t.is_empty() {
                    post.push_str("<hlfl:tooltip/>");
                } else {
                    post.push_str(&format!("<hlfl:tooltip>{t}</hlfl:tooltip>"));
                }
                post.push_str("</hlfl:elem></hlfl:item>");
            }
        }
    }
}
