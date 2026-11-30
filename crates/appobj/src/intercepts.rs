use bsl_prim::fold_name;

pub(crate) fn unchanged_part_matches(
    base_text: &str,
    base_method: &str,
    ext_text: &str,
    ext_method: &str,
) -> bool {
    let (Some(base), Some(ext)) = (body(base_text, base_method), body(ext_text, ext_method)) else {
        return false;
    };
    let mut kept = Vec::new();
    let mut inserted = false;
    for line in ext {
        match directive(line).as_deref() {
            Some("вставка" | "insert") => inserted = true,
            Some("конецвставки" | "endinsert") => inserted = false,
            Some("удаление" | "delete" | "конецудаления" | "enddelete") => {}
            _ if !inserted => kept.push(line),
            _ => {}
        }
    }
    let significant = |l: &&str| !l.trim().is_empty();
    kept.into_iter()
        .filter(significant)
        .map(str::trim)
        .eq(base.into_iter().filter(significant).map(str::trim))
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

fn body<'t>(text: &'t str, name: &str) -> Option<Vec<&'t str>> {
    let want = fold_name(name);
    let mut lines = text.lines();
    loop {
        let line = lines.next()?;
        let mut words = line.trim_start().splitn(2, |c: char| c.is_whitespace());
        let head = fold_name(words.next().unwrap_or(""));
        if !matches!(
            head.as_str(),
            "процедура" | "функция" | "procedure" | "function"
        ) {
            continue;
        }
        let rest = words.next().unwrap_or("").trim_start();
        let found: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if fold_name(&found) != want {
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
