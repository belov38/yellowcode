use super::dlist::{is_ident, same_word, strip_query_comments, words};

pub(super) fn declared(s: roxmltree::Node<'_, '_>) -> Vec<(String, String)> {
    let kid = |f: roxmltree::Node<'_, '_>, n: &str| {
        f.children()
            .find(|c| c.tag_name().name() == n)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    s.children()
        .filter(|c| c.tag_name().name() == "Field")
        .filter_map(|f| {
            let field = kid(f, "field")?;
            Some((field.clone(), kid(f, "dataPath").unwrap_or(field)))
        })
        .collect()
}

pub(super) fn named(batch: &str, declared: &[(String, String)]) -> String {
    if declared.is_empty() {
        return batch.to_string();
    }
    let text = strip_query_comments(batch);
    let mut out = String::with_capacity(text.len() + 256);
    let mut done = 0;
    let items = select_items(&text);
    let mut used: Vec<String> = (items.iter())
        .filter_map(|(from, to)| alias(&text[*from..*to]))
        .collect();
    for (from, to) in items {
        let item = &text[from..to];
        let Some(name) = field_name(item) else {
            continue;
        };
        if used.iter().any(|u| same_word(u, &name)) {
            continue;
        }
        used.push(name.clone());
        let Some((_, path)) = declared.iter().find(|(f, _)| same_word(f, &name)) else {
            continue;
        };
        let taken = !same_word(path, &name) && used.iter().any(|u| same_word(u, path));
        if words(path).len() != 1 || !is_ident(path) || taken {
            continue;
        }
        used.push(path.clone());
        let end = from + item.trim_end().len();
        out.push_str(&text[done..end]);
        out.push_str(" КАК ");
        out.push_str(path);
        done = end;
    }
    out.push_str(&text[done..]);
    out
}

fn alias(item: &str) -> Option<String> {
    let tokens = words(item);
    let [.., before, last] = tokens.as_slice() else {
        return None;
    };
    let after_value = is_ident(before) || before == ")" || before.ends_with('"');
    (is_ident(last) && after_value && !is_modifier(before) && !same_word(last, "КОНЕЦ"))
        .then(|| last.clone())
}

pub(super) fn renamed_settings<'a>(
    file: &[u8],
    declared: &[(String, String)],
    standard: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<Vec<u8>> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let old: Vec<(&str, &str)> = standard
        .filter(|(en, ru)| en != ru && !declared.iter().any(|(_, path)| same_word(path, en)))
        .filter_map(|(en, ru)| {
            let (_, path) = declared.iter().find(|(f, _)| same_word(f, ru))?;
            Some((en, path.as_str()))
        })
        .collect();
    if old.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(file).ok()?;
    let start = text.len() - text.strip_prefix('\u{feff}').unwrap_or(text).len();
    let doc = xml_tree::parse(&text[start..]).ok()?;
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for t in doc.descendants().filter(|n| n.is_text()) {
        let holder = t.parent_element()?;
        let typed = |ty: &str| ty.rsplit(':').next() == Some("Field");
        if holder.tag_name().name() != "field"
            && !holder.attribute((XSI, "type")).is_some_and(typed)
        {
            continue;
        }
        let name = t.text().unwrap_or("");
        let head = name.split('.').next().unwrap_or("");
        let Some((_, new)) = old.iter().find(|(en, _)| *en == head) else {
            continue;
        };
        let at = start + t.range().start;
        out.push_str(&text[done..at]);
        out.push_str(new);
        done = at + head.len();
    }
    if done == 0 {
        return None;
    }
    out.push_str(&text[done..]);
    Some(out.into_bytes())
}

fn field_name(item: &str) -> Option<String> {
    let tokens = words(item);
    let tokens = match tokens.iter().rposition(|w| is_modifier(w)) {
        Some(i) if same_word(&tokens[i], "ПЕРВЫЕ") || same_word(&tokens[i], "TOP") => {
            tokens.get(i + 2..)?
        }
        Some(i) => &tokens[i + 1..],
        None => &tokens[..],
    };
    match tokens {
        [field] if is_ident(field) => Some(field.clone()),
        [table, dot, field] if dot == "." && is_ident(table) && is_ident(field) => {
            Some(field.clone())
        }
        _ => None,
    }
}

fn is_modifier(w: &str) -> bool {
    [
        "ВЫБРАТЬ",
        "SELECT",
        "РАЗРЕШЕННЫЕ",
        "ALLOWED",
        "РАЗЛИЧНЫЕ",
        "DISTINCT",
        "ПЕРВЫЕ",
        "TOP",
    ]
    .iter()
    .any(|m| same_word(w, m))
}

fn select_items(text: &str) -> Vec<(usize, usize)> {
    let mut items = Vec::new();
    let (mut depth, mut in_str) = (0usize, false);
    let (mut start, mut open) = (0, true);
    let mut word = 0..0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if in_str {
            in_str = c != '"';
            continue;
        }
        if c.is_alphanumeric() || c == '_' {
            if word.end != i {
                word.start = i;
            }
            word.end = i + c.len_utf8();
            let last = chars
                .peek()
                .is_none_or(|(_, n)| !n.is_alphanumeric() && *n != '_');
            let whole = &text[word.clone()];
            if last && depth == 0 && open && ["ИЗ", "FROM"].iter().any(|k| same_word(whole, k)) {
                items.push((start, word.start));
                open = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 && open => {
                items.push((start, i));
                start = i + 1;
            }
            ';' if depth == 0 && !text[i + 1..].trim().is_empty() => {
                items.clear();
                (start, open) = (i + 1, true);
            }
            _ => {}
        }
    }
    items
}
