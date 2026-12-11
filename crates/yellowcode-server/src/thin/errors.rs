use brace::Node;

const CATEGORIES: &[(&str, i64)] = &[
    ("CollaborationSystemError", 8),
    ("AccessViolation", 0),
    ("LocalFileAccessError", 1),
    ("NetworkError", 2),
    ("PrinterError", 3),
    ("ScriptCompileError", 4),
    ("ScriptRuntimeError", 5),
    ("ScriptUseError", 6),
    ("ExceptionRaisedFromScript", 7),
    ("DataCompositionSettingsError", 9),
    ("SessionError", 10),
    ("StoredDataError", 11),
    ("FullTextSearchError", 12),
    ("ExternalDataSourceError", 13),
    ("GotoURLError", 14),
    ("DatabaseCopyError", 15),
    ("NoPermissionToUseFunctionality", 16),
    ("MultimediaToolsError", 17),
    ("DocumentConversionError", 18),
    ("InvalidPassword", 19),
    ("SignatureVerificationError", 20),
    ("ConfigurationError", 21),
    ("DatabaseTablespaceError", 22),
    ("SpeechProcessingError", 23),
    ("ForcedShutdown", 24),
    ("UnsupportedFormat", 25),
    ("OtherError", 27),
    ("AllErrors", 28),
];

pub(crate) const COMMON_SETTINGS_USER: &str = "{7B68B6D9-AEFD-4E05-A294-815BA58217E5}";

const SETTINGS_TYPE: &str = "713f95f7-f3e1-416d-b629-4ef4647e08e7";

pub(crate) fn message_templates(text: &str) -> String {
    let Ok(root) = brace::parse(text) else {
        return String::new();
    };
    let Some(items) = settings_items(&root) else {
        return String::new();
    };
    let mut by_code: Vec<(i64, [(bool, String); 2])> = Vec::new();
    let n = items.get(1).and_then(number).unwrap_or(0);
    for k in 0..usize::try_from(n).unwrap_or(0) {
        let (Some(code), Some(texts)) = (
            items.get(2 + 2 * k).and_then(number),
            items.get(3 + 2 * k).and_then(list),
        ) else {
            return String::new();
        };
        let (Some(a), Some(b)) = (
            texts.get(1).and_then(text_of),
            texts.get(2).and_then(text_of),
        ) else {
            return String::new();
        };
        by_code.push((code, [a, b]));
    }
    let mut out = String::new();
    for (name, code) in CATEGORIES {
        let Some((_, [(fa, ta), (fb, tb)])) = by_code.iter().find(|(c, _)| c == code) else {
            continue;
        };
        out.push_str(&format!(
            "<app:item><app:category>{name}</app:category><app:messageTemplate>\
<app:templateNotRequiresRestartFormatted>{fa}</app:templateNotRequiresRestartFormatted>{}\
<app:templateRequiresRestartFormatted>{fb}</app:templateRequiresRestartFormatted>{}\
</app:messageTemplate></app:item>",
            element("app:templateNotRequiresRestart", ta),
            element("app:templateRequiresRestart", tb),
        ));
    }
    if out.is_empty() {
        out
    } else {
        format!("<app:messageTemplates>{out}</app:messageTemplates>")
    }
}

fn settings_items(root: &Node) -> Option<&[Node]> {
    let outer = list(root)?;
    let typed = outer.first().and_then(list).unwrap_or(outer);
    let ty = typed.get(1).and_then(atom)?;
    if ty != SETTINGS_TYPE {
        return None;
    }
    let settings = typed.get(2).and_then(list)?;
    settings.get(8).and_then(list)
}

fn text_of(n: &Node) -> Option<(bool, String)> {
    let t = list(n)?;
    let formatted = t.get(2).and_then(number)? == 1;
    let value = list(t.get(1)?)?;
    if value.get(1).and_then(number)? == 0 {
        return Some((formatted, String::new()));
    }
    let s = list(value.get(2)?)?;
    let string = s.get(1).and_then(string)?;
    Some((formatted, string))
}

fn element(name: &str, text: &str) -> String {
    if text.is_empty() {
        return format!("<{name}/>");
    }
    let mut out = format!("<{name}>");
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out.push_str(&format!("</{name}>"));
    out
}

fn list(n: &Node) -> Option<&[Node]> {
    match n {
        Node::List(items) => Some(items),
        _ => None,
    }
}

fn atom(n: &Node) -> Option<&str> {
    match n {
        Node::Atom(a) => Some(a.as_str()),
        _ => None,
    }
}

fn number(n: &Node) -> Option<i64> {
    atom(n)?.trim().parse().ok()
}

fn string(n: &Node) -> Option<String> {
    match n {
        Node::Str(s) => Some(s.clone()),
        _ => None,
    }
}
