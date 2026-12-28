use bsl_prim::Str;
use bsl_vm::{ErrorInfo, StackEntry, Value};
use roxmltree::Node;
use std::rc::Rc;

pub(super) fn read(n: Node) -> Result<Value, String> {
    let given = n.children().rfind(|c| c.is_element());
    let mut chain = Vec::new();
    let mut next = given;
    while let Some(e) = next {
        chain.push(link(e)?);
        next = cause_of(e);
    }
    let mut info = None;
    while let Some(mut outer) = chain.pop() {
        outer.cause = info.take();
        info = Some(Rc::new(outer));
    }
    Ok(bsl_vm::error_info_value(info.unwrap_or_else(|| {
        Rc::new(ErrorInfo::new(Str::new(), Default::default()))
    })))
}

fn line_of(n: Node) -> Result<u32, String> {
    match n.attribute("line") {
        None | Some("") => Ok(0),
        Some(l) => l
            .parse()
            .map_err(|_| format!("the line {l} of an error a client gives back")),
    }
}

fn cause_of<'a, 'i>(e: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    let mut next = child(e, "inner");
    while let Some(i) = next {
        if !text(i, "descr").is_empty() {
            return next;
        }
        next = child(i, "inner");
    }
    None
}

fn link(e: Node) -> Result<ErrorInfo, String> {
    let attribute = |name: &str| e.attribute(name).unwrap_or("");
    let own = child(e, "message").is_some();
    let description = text(e, if own { "message" } else { "descr" });
    let categories = text(e, "category");
    let set = appobj::raised::categories_of(&categories)
        .ok_or_else(|| format!("the categories {categories} of an error a client gives back"))?;
    let mut info = ErrorInfo::new(Str::from(description), set);
    info.module_name = Str::from(attribute("module"));
    info.line = line_of(e)?;
    info.source_line = Str::from(text(e, "source"));
    info.code = Str::from(text(e, "code"));
    info.additional = Value::from(text(e, "additionalInfo").as_str());
    info.key = appobj::raised::message_of(attribute("reason"));
    info.stack = e
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "stackTraceElement")
        .map(|f| {
            Ok(StackEntry {
                module_name: Str::from(f.attribute("module").unwrap_or("")),
                line: line_of(f)?,
                source_line: Str::from(text(f, "source")),
            })
        })
        .collect::<Result<_, String>>()?;
    info.stack.reverse();
    Ok(info)
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn text(n: Node, name: &str) -> String {
    child(n, name)
        .map(|c| {
            c.descendants()
                .filter_map(|t| t.is_text().then(|| t.text()).flatten())
                .collect()
        })
        .unwrap_or_default()
}
