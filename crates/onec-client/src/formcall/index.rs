use std::collections::HashMap;

use super::{is_ident_char, words};
use crate::write::same_name;

#[derive(Debug, Clone, Default)]
pub(super) struct Index {
    by_name: HashMap<String, usize>,
    procs: Vec<(usize, Option<(usize, usize)>)>,
    pub(super) calls: Vec<Call>,
}

#[derive(Debug, Clone)]
pub(super) struct Call {
    pub(super) at: usize,
    pub(super) len: usize,
    pub(super) open: usize,
    pub(super) kind: CallKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CallKind {
    Own(String),
    Of(String, String),
    Notify,
    Idle,
    Nameless,
}

const STARTS: [&str; 4] = ["процедура", "procedure", "функция", "function"];
const ENDS: [&str; 4] = [
    "конецпроцедуры",
    "endprocedure",
    "конецфункции",
    "endfunction",
];

fn is_one_of(word: &str, of: &[&str]) -> bool {
    of.iter().any(|w| same_name(word, w))
}

pub(super) fn is_this(w: &str) -> bool {
    matches!(w, "этаформа" | "этотобъект" | "thisform" | "thisobject")
}

fn last_word(s: &str) -> Option<&str> {
    let s = s.trim_end();
    let start = s
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)?;
    Some(&s[start..])
}

impl Index {
    pub(super) fn of(text: &str) -> Index {
        let words = words(text);
        let mut index = Index::default();
        let mut whole: Vec<usize> = Vec::new();
        for (i, (_, word)) in words.iter().enumerate() {
            if !is_one_of(word, &STARTS) {
                continue;
            }
            let Some((at, name)) = words.get(i + 1) else {
                continue;
            };
            let place = *index
                .by_name
                .entry(name.to_lowercase())
                .or_insert(index.procs.len());
            if place == index.procs.len() {
                index.procs.push((0, None));
                whole.push(0);
            }
            index.procs[place].0 += 1;
            if let Some(body) = body_after(text, &words, i, at + name.len()) {
                whole[place] += 1;
                index.procs[place].1 = (whole[place] == 1).then_some(body);
            }
        }
        index.calls = words
            .iter()
            .filter_map(|(at, word)| call_at(text, *at, word))
            .collect();
        index
    }

    pub(super) fn proc(&self, folded: &str) -> Option<usize> {
        self.by_name.get(folded).copied()
    }

    pub(super) fn body(&self, proc: usize) -> Option<(usize, usize)> {
        self.procs[proc].1
    }

    pub(super) fn defined(&self, folded: &str) -> usize {
        self.proc(folded).map_or(0, |p| self.procs[p].0)
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.by_name.keys().map(String::as_str)
    }
}

fn body_after(
    text: &str,
    words: &[(usize, &str)],
    i: usize,
    after_name: usize,
) -> Option<(usize, usize)> {
    let after = &text[after_name..];
    let open = after.len() - after.trim_start().len();
    if !after[open..].starts_with('(') {
        return None;
    }
    let mut from = after_name + open + after[open..].find(')')? + 1;
    let rest = &text[from..];
    let lead = rest.len() - rest.trim_start().len();
    let word = &rest[lead..];
    let first = &word[..word.find(|c| !is_ident_char(c)).unwrap_or(word.len())];
    if is_one_of(first, &["экспорт", "export"]) {
        from += lead + first.len();
    }
    words
        .iter()
        .skip(i + 2)
        .find(|(p, w)| *p >= from && is_one_of(w, &ENDS))
        .map(|(end, _)| (from, *end))
}

fn call_at(text: &str, at: usize, word: &str) -> Option<Call> {
    let after = text[at + word.len()..].trim_start();
    if !after.starts_with('(') {
        return None;
    }
    let before = text[..at].trim_end();
    let folded = word.to_lowercase();
    let notify = matches!(folded.as_str(), "описаниеоповещения" | "notifydescription")
        && last_word(before).is_some_and(|w| is_one_of(w, &["новый", "new"]));
    let kind = if notify {
        CallKind::Notify
    } else if let Some(q) = before.strip_suffix('.') {
        match last_word(q).map(str::to_lowercase) {
            None => CallKind::Nameless,
            Some(q) if is_this(&q) => CallKind::Own(folded),
            Some(q) => CallKind::Of(q, folded),
        }
    } else if matches!(
        folded.as_str(),
        "подключитьобработчикожидания" | "attachidlehandler"
    ) {
        CallKind::Idle
    } else {
        CallKind::Own(folded)
    };
    Some(Call {
        at,
        len: word.len(),
        open: text.len() - after.len(),
        kind,
    })
}
