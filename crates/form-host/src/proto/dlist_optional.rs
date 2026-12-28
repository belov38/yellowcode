use super::*;
use std::borrow::Cow;

const CHAINED_AFTER: bsl_prim::CompatMode = bsl_prim::CompatMode::Version(8, 3, 20);

const ALWAYS_FILLED_BEFORE: bsl_prim::CompatMode = bsl_prim::CompatMode::Version(8, 3, 8);

pub(crate) const WHOLE: &str = " {}";

pub(crate) fn source<'a>(
    ex: &bsl_vm::Execution,
    t: &MainTable,
    from: &'a str,
    outer: &[&str],
) -> Cow<'a, str> {
    let Some(own) = t.own.as_ref() else {
        return Cow::Borrowed(from);
    };
    if outer.contains(&WHOLE) {
        return Cow::Borrowed(from);
    }
    let Some(query) = from
        .strip_prefix('(')
        .and_then(|q| q.strip_suffix(')'))
        .filter(|q| q.contains('{'))
    else {
        return Cow::Borrowed(from);
    };
    match self::query(ex, own.auto_fill, query, &asked(outer)) {
        Cow::Owned(q) => Cow::Owned(format!("({q})")),
        Cow::Borrowed(_) => Cow::Borrowed(from),
    }
}

pub(crate) fn query<'a>(
    ex: &bsl_vm::Execution,
    auto_fill: bool,
    text: &'a str,
    used: &[String],
) -> Cow<'a, str> {
    if !text.contains('{') {
        return Cow::Borrowed(text);
    }
    let compat = ex.env().compat();
    dcs_objects::optional::for_columns(
        text,
        used,
        auto_fill || compat < ALWAYS_FILLED_BEFORE,
        compat > CHAINED_AFTER,
    )
    .map_or(Cow::Borrowed(text), Cow::Owned)
}

fn asked(outer: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for text in outer {
        for w in words(text).windows(3) {
            if w[0] == "Т" && w[1] == "." && !out.contains(&w[2]) {
                out.push(w[2].clone());
            }
        }
    }
    out
}

pub(crate) fn for_types<'a>(query: &'a str, unset: &[String]) -> Cow<'a, str> {
    if unset.is_empty() || !query.contains('{') {
        return Cow::Borrowed(query);
    }
    dcs_objects::optional::without_conditions_of(query, unset)
        .map_or(Cow::Borrowed(query), Cow::Owned)
}
