const KINDS: [&str; 6] = ["m", "f", "g", "b", "d", "t"];

pub(crate) fn in_order(parts: &str) -> String {
    let mut found = match split(parts) {
        Ok(found) => found,
        Err(at) => {
            let part: String = at.chars().take(40).collect();
            eprintln!(
                "yellowcode: the parts of the state of a form stay as they are, not read at: {part}"
            );
            return parts.to_string();
        }
    };
    found.sort_by_key(|(kind, _)| *kind);
    found.into_iter().map(|(_, part)| part).collect()
}

pub(crate) fn dd_in_order(dd: &str) -> String {
    let (Some(from), Some(to)) = (tag_end(dd, 0), dd.rfind("</")) else {
        return dd.to_string();
    };
    if from > to {
        return dd.to_string();
    }
    format!("{}{}{}", &dd[..from], in_order(&dd[from..to]), &dd[to..])
}

pub(crate) fn is_in_order(text: &str) -> bool {
    text.split("<dd>").skip(1).all(|rest| {
        rest.split("</dd>").next().is_some_and(|parts| {
            split(parts).is_ok_and(|parts| parts.is_sorted_by_key(|(kind, _)| *kind))
        })
    })
}

fn tag_end(text: &str, at: usize) -> Option<usize> {
    let mut quote = None;
    for (k, b) in text.as_bytes().iter().enumerate().skip(at) {
        match (quote, b) {
            (Some(q), b) if q == b => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return Some(k + 1),
            _ => {}
        }
    }
    None
}

fn split(parts: &str) -> Result<Vec<(usize, &str)>, &str> {
    let mut out = Vec::new();
    let (mut at, mut start, mut depth, mut kind) = (0, 0, 0usize, 0);
    while at < parts.len() {
        let rest = &parts[at..];
        let open = at + rest.find('<').ok_or(rest)?;
        if depth == 0 && open != at {
            return Err(rest);
        }
        let end = tag_end(parts, open).ok_or(rest)?;
        let tag = &parts[open + 1..end - 1];
        if tag.starts_with('/') {
            depth = depth.checked_sub(1).ok_or(rest)?;
        } else {
            if depth == 0 {
                let name = tag.split([' ', '/']).next().unwrap_or(tag);
                kind = KINDS.iter().position(|k| *k == name).ok_or(rest)?;
                start = open;
            }
            if !tag.ends_with('/') {
                depth += 1;
            }
        }
        if depth == 0 {
            out.push((kind, &parts[start..end]));
        }
        at = end;
    }
    if depth == 0 {
        Ok(out)
    } else {
        Err(&parts[start..])
    }
}
