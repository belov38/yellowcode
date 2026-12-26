use bsl_prim::fold_name;

pub(crate) fn unchanged_part_matches(
    base_text: &str,
    base_method: &str,
    ext_text: &str,
    ext_method: &str,
) -> bool {
    match (body(base_text, base_method), body(ext_text, ext_method)) {
        (Some(base), Some(ext)) => same_unchanged(&base, &ext),
        _ => false,
    }
}

fn same_unchanged(base: &[&str], ext: &[&str]) -> bool {
    let mut kept = Vec::new();
    let mut inserted = false;
    for &line in ext {
        match directive(line).as_deref() {
            Some("вставка" | "insert") => inserted = true,
            Some("конецвставки" | "endinsert") => inserted = false,
            Some("удаление" | "delete" | "конецудаления" | "enddelete") => {}
            _ if !inserted => kept.push(line),
            _ => {}
        }
    }
    let significant = |l: &&str| !l.trim().is_empty();
    kept.into_iter().filter(significant).map(str::trim).eq(base
        .iter()
        .copied()
        .filter(significant)
        .map(str::trim))
}

pub fn client_text(base_text: &str, ext_text: &str) -> String {
    let marked = mark_ignored(base_text, ext_text);
    let mut out = String::with_capacity(marked.len());
    let mut deleted = false;
    for line in marked.split_inclusive('\n') {
        let word = directive(line.trim_start_matches('\u{feff}'));
        let own = match word.as_deref() {
            Some("удаление" | "delete") => {
                deleted = true;
                true
            }
            Some("конецудаления" | "enddelete") => {
                deleted = false;
                true
            }
            Some("вставка" | "insert" | "конецвставки" | "endinsert") => true,
            _ => deleted,
        };
        if !own {
            out.push_str(line);
            continue;
        }
        for c in line.chars() {
            match c {
                '\t' | '\r' | '\n' | '\u{feff}' => out.push(c),
                _ => out.extend(std::iter::repeat_n(' ', c.len_utf16())),
            }
        }
    }
    out
}

fn mark_ignored(base_text: &str, ext_text: &str) -> String {
    let mut out = String::with_capacity(ext_text.len());
    let mut block: Option<(usize, &str, Option<String>)> = None;
    for line in ext_text.split_inclusive('\n') {
        let t = line.trim_start_matches('\u{feff}').trim();
        let code = after_annotations(t);
        let annotations = t.strip_suffix(code).unwrap_or(t);
        if annotations.starts_with('&') {
            let end = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
            let (_, _, target) = block.get_or_insert((out.len(), end, None));
            for one in annotations.split('&') {
                let word: String = one.chars().take_while(|c| c.is_alphanumeric()).collect();
                if matches!(
                    fold_name(&word).as_str(),
                    "изменениеиконтроль" | "changeandvalidate"
                ) {
                    *target = one.split('"').nth(1).map(str::to_string);
                }
            }
        }
        if code.is_empty() || code.starts_with("//") || code.starts_with('#') {
        } else if let Some((at, end, Some(target))) = block.take() {
            let own = method_name(code).and_then(|name| body(ext_text, &name));
            match (body(base_text, &target), own) {
                (Some(base), Some(ext)) if !same_unchanged(&base, &ext) => {
                    out.insert_str(at, &format!("&Ignore{end}"));
                }
                (Some(_), Some(_)) => {}
                _ => eprintln!(
                    "yellowcode: a module of an extension: &ИзменениеИКонтроль(\"{target}\"): the method is not found, given to the client as it is"
                ),
            }
        }
        out.push_str(line);
    }
    out
}

fn after_annotations(line: &str) -> &str {
    let mut rest = line.trim_start_matches('\u{feff}').trim_start();
    while let Some(word) = rest.strip_prefix('&') {
        rest = word
            .trim_start_matches(|c: char| c.is_alphanumeric())
            .trim_start();
        if rest.starts_with('(') {
            rest = rest
                .split_once(')')
                .map_or("", |(_, after)| after.trim_start());
        }
    }
    rest
}

fn method_name(line: &str) -> Option<String> {
    let mut words = after_annotations(line)
        .split_whitespace()
        .skip_while(|w| matches!(fold_name(w).as_str(), "асинх" | "async"));
    let head = fold_name(words.next()?);
    if !matches!(
        head.as_str(),
        "процедура" | "функция" | "procedure" | "function"
    ) {
        return None;
    }
    let name: String = words
        .next()?
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

fn directive(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix('#')?;
    let word: String = rest
        .trim_start()
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    Some(fold_name(&word))
}

pub(crate) fn intercepts(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim_start_matches('\u{feff}').trim();
        let annotations = t.strip_suffix(after_annotations(t)).unwrap_or(t);
        annotations.split('&').skip(1).any(|one| {
            let word: String = one.chars().take_while(|c| c.is_alphanumeric()).collect();
            matches!(
                fold_name(&word).as_str(),
                "перед"
                    | "после"
                    | "вместо"
                    | "изменениеиконтроль"
                    | "before"
                    | "after"
                    | "around"
                    | "changeandvalidate"
            )
        })
    })
}

pub(crate) fn declares(text: &str, name: &str) -> bool {
    let want = fold_name(name);
    text.lines()
        .any(|l| method_name(l).is_some_and(|found| fold_name(&found) == want))
}

fn body<'t>(text: &'t str, name: &str) -> Option<Vec<&'t str>> {
    let want = fold_name(name);
    let mut lines = text.lines();
    loop {
        let line = lines.next()?;
        if method_name(line).is_none_or(|found| fold_name(&found) != want) {
            continue;
        }
        let mut closed = line.contains(')');
        while !closed {
            closed = lines.next()?.contains(')');
        }
        let mut out = Vec::new();
        for line in lines.by_ref() {
            let head = fold_name(
                line.trim_start()
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or(""),
            );
            if matches!(
                head.as_str(),
                "конецпроцедуры" | "конецфункции" | "endprocedure" | "endfunction"
            ) {
                return Some(out);
            }
            out.push(line);
        }
        return None;
    }
}
