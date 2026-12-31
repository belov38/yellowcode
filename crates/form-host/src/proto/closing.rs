use std::collections::{BTreeMap, BTreeSet};

use bsl_syntax::{Kw, SourceText, TokenKind};

#[derive(Default)]
struct Method {
    export: bool,
    params: bool,
    names: BTreeSet<String>,
    strings: BTreeSet<String>,
    calls: BTreeSet<String>,
}

pub(crate) fn of_closing_alone(
    source: &[u8],
    closing: &[String],
    handlers: &[String],
    method: &str,
    whoever: bool,
) -> bool {
    let module = methods(source);
    let closing: Vec<String> = closing.iter().map(|h| h.to_lowercase()).collect();
    let first = method.to_lowercase();
    if !module.contains_key(&first) || closing.contains(&first) {
        return false;
    }
    let mut seen = BTreeSet::from([first.clone()]);
    let mut next = vec![first.clone()];
    while let Some(at) = next.pop() {
        if whoever && closing.contains(&at) {
            continue;
        }
        let mut called = false;
        for (name, _) in module.iter().filter(|(_, m)| m.names.contains(&at)) {
            called |= *name != at;
            if seen.insert(name.clone()) {
                next.push(name.clone());
            }
        }
        if closing.contains(&at) {
            continue;
        }
        let bound = handlers.iter().any(|h| h.to_lowercase() == at);
        let answers = whoever
            && at != first
            && module
                .iter()
                .filter(|(_, m)| m.names.contains(&at))
                .all(|(name, m)| closing.contains(name) && m.strings.contains(&at));
        if answers && called && !bound {
            continue;
        }
        let other = at != first && module.get(&at).is_some_and(|m| m.params);
        if !called || bound || other || module.get(&at).is_none_or(|m| m.export) {
            return false;
        }
    }
    closing.iter().any(|h| seen.contains(h))
}

pub(crate) fn writes(source: &[u8], closing: &[String], server: &[String]) -> bool {
    let module = methods(source);
    let server: BTreeSet<String> = server.iter().map(|m| m.to_lowercase()).collect();
    let mut next: Vec<String> = closing.iter().map(|h| h.to_lowercase()).collect();
    let mut seen: BTreeSet<String> = next.iter().cloned().collect();
    while let Some(at) = next.pop() {
        let Some(m) = module.get(&at) else {
            continue;
        };
        if m.calls.contains("записать") || m.calls.contains("write") {
            return true;
        }
        for name in &m.calls {
            if module.contains_key(name) && !server.contains(name) && seen.insert(name.clone()) {
                next.push(name.clone());
            }
        }
    }
    false
}

fn methods(source: &[u8]) -> BTreeMap<String, Method> {
    let src = SourceText::from_module_utf8("", source);
    let lexed = bsl_syntax::tokenize(&src);
    let tokens = &lexed.tokens;
    let mut found: BTreeMap<String, Method> = BTreeMap::new();
    let mut at = String::new();
    for (k, t) in tokens.iter().enumerate() {
        match t.kind {
            TokenKind::Kw(Kw::Procedure | Kw::Function) => {
                let Some(name) = tokens.get(k + 1) else {
                    continue;
                };
                at = src.text(name.span).to_lowercase();
                let end = tokens
                    .iter()
                    .skip(k)
                    .position(|t| t.kind == TokenKind::RParen)
                    .map_or(tokens.len(), |n| k + n);
                found.insert(
                    at.clone(),
                    Method {
                        export: tokens
                            .get(end + 1)
                            .is_some_and(|t| t.kind == TokenKind::Kw(Kw::Export)),
                        params: end > k + 3,
                        names: BTreeSet::new(),
                        strings: BTreeSet::new(),
                        calls: BTreeSet::new(),
                    },
                );
            }
            TokenKind::Kw(Kw::EndProcedure | Kw::EndFunction) => at.clear(),
            TokenKind::Ident => {
                let name = src.text(t.span).to_lowercase();
                let declared = k
                    .checked_sub(1)
                    .and_then(|k| tokens.get(k))
                    .is_some_and(|t| matches!(t.kind, TokenKind::Kw(Kw::Procedure | Kw::Function)));
                if !declared {
                    let before = |n: usize| k.checked_sub(n).and_then(|k| tokens.get(k));
                    let of_another = before(1).is_some_and(|t| t.kind == TokenKind::Dot)
                        && !before(2).is_some_and(|t| {
                            ["этаформа", "этотобъект", "thisform", "thisobject"]
                                .contains(&src.text(t.span).to_lowercase().as_str())
                                && !before(3).is_some_and(|t| t.kind == TokenKind::Dot)
                        });
                    let called = tokens
                        .get(k + 1)
                        .is_some_and(|t| t.kind == TokenKind::LParen);
                    let m = found.entry(at.clone()).or_default();
                    if called && !of_another {
                        m.calls.insert(name.clone());
                    }
                    m.strings.remove(&name);
                    m.names.insert(name);
                }
            }
            TokenKind::Str(n) => {
                if let Some(s) = lexed.strings.get(n as usize) {
                    let name = String::from_utf16_lossy(s).trim().to_lowercase();
                    let m = found.entry(at.clone()).or_default();
                    if m.names.insert(name.clone()) {
                        m.strings.insert(name);
                    }
                }
            }
            _ => {}
        }
    }
    found
}
