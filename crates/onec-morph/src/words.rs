use crate::Error;
use crate::dict::{Dict, Entry, Paradigm, pos};

pub(crate) fn refused(why: impl Into<String>) -> Error {
    Error::Refused(why.into())
}

pub(crate) fn upper(s: &str) -> String {
    s.to_uppercase()
}

fn is_upper_word(s: &str) -> bool {
    s.chars().count() > 1
        && s.chars().any(char::is_alphabetic)
        && s.chars().all(|c| !c.is_lowercase())
}

pub(crate) fn match_case(src: &str, out: &str) -> String {
    if is_upper_word(src) {
        return out.to_uppercase();
    }
    let src: Vec<char> = src.chars().collect();
    out.chars()
        .enumerate()
        .flat_map(|(i, ch)| {
            let up = src.get(i).is_some_and(|c| c.is_uppercase());
            let v: Vec<char> = if up {
                ch.to_uppercase().collect()
            } else {
                ch.to_lowercase().collect()
            };
            v
        })
        .collect()
}

fn acc_as_nominative(m: &Paradigm) -> bool {
    if m.animacy != 0 || m.endings[3] != m.endings[1] {
        return false;
    }
    m.pos != pos::PRONOUN || m.gender == 2 || matches!(m.number, 1 | 3)
}

pub(crate) fn decline(d: &Dict, e: &Entry, case: usize) -> String {
    let m = d.paradigm(e);
    let k = if case == 3 && acc_as_nominative(m) {
        0
    } else {
        case
    };
    format!("{}{}", e.stem, m.endings[k])
}

fn word_entries(d: &Dict, up: &str) -> Vec<Entry> {
    let entries = d.entries(up);
    let nouns: Vec<Entry> = entries
        .iter()
        .filter(|e| d.paradigm(e).pos == pos::NOUN)
        .cloned()
        .collect();
    if !nouns.is_empty() {
        return nouns;
    }
    if !entries.is_empty()
        && entries.iter().all(|e| d.paradigm(e).pos != pos::CARDINAL)
        && d.genitive_has(up, &[pos::NOUN, pos::NUMERAL_NOUN])
    {
        return Vec::new();
    }
    entries
}

fn variant_key(e: &Entry, form: &str) -> (std::cmp::Reverse<usize>, usize, bool, u16) {
    (
        std::cmp::Reverse(form.chars().count()),
        e.stem.chars().count(),
        !e.plural,
        e.paradigm,
    )
}

pub(crate) fn word_forms(d: &Dict, w: &str, case: usize) -> Option<Vec<String>> {
    let entries = word_entries(d, &upper(w));
    if entries.is_empty() {
        return None;
    }
    let mut cands: Vec<(_, String)> = entries
        .iter()
        .map(|e| {
            let f = decline(d, e, case);
            (variant_key(e, &f), f)
        })
        .collect();
    cands.sort_by_key(|c| c.0);
    let mut out: Vec<String> = Vec::new();
    for (_, f) in cands {
        if !out.contains(&f) {
            out.push(f);
        }
    }
    Some(out.iter().map(|o| match_case(w, o)).collect())
}

pub(crate) struct Tokens {
    pub toks: Vec<String>,
    pub words: Vec<usize>,
}

pub(crate) fn tokens(text: &str) -> Tokens {
    let mut toks: Vec<String> = Vec::new();
    for ch in text.chars() {
        let space = ch.is_whitespace();
        match toks.last_mut() {
            Some(t) if t.chars().next().is_some_and(char::is_whitespace) == space => t.push(ch),
            _ => toks.push(ch.to_string()),
        }
    }
    let words = toks
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.chars().next().is_some_and(char::is_whitespace))
        .map(|(i, _)| i)
        .collect();
    Tokens { toks, words }
}

fn tok(t: &Tokens, i: usize) -> &str {
    t.toks.get(i).map(String::as_str).unwrap_or("")
}

pub(crate) fn find_head(d: &Dict, t: &Tokens) -> Option<(usize, Vec<Entry>)> {
    let mut cands = Vec::new();
    for &i in &t.words {
        let up = upper(tok(t, i));
        let all = d.entries(&up);
        let nouns: Vec<Entry> = all
            .iter()
            .filter(|e| d.paradigm(e).pos == pos::NOUN)
            .cloned()
            .collect();
        if nouns.is_empty() {
            continue;
        }
        let has_adj = all.iter().any(|e| d.paradigm(e).pos != pos::NOUN);
        cands.push((i, nouns, has_adj, d.is_genitive(&up)));
    }
    cands
        .iter()
        .find(|c| !c.2 && !c.3)
        .or_else(|| cands.first())
        .map(|c| (c.0, c.1.clone()))
}

fn adjectives(d: &Dict, up: &str) -> Vec<Entry> {
    d.entries(up)
        .into_iter()
        .filter(|e| d.paradigm(e).pos != pos::NOUN)
        .collect()
}

#[allow(
    clippy::too_many_arguments,
    reason = "the number and case options of the counted phrase are independent"
)]
pub(crate) fn render(
    d: &Dict,
    t: &Tokens,
    hi: usize,
    he: &Entry,
    hf: &str,
    case: usize,
    plural: bool,
    adj_plural: Option<bool>,
) -> Result<(String, bool), Error> {
    let hm = d.paradigm(he);
    let mut parts = t.toks.clone();
    if let Some(p) = parts.get_mut(hi) {
        *p = match_case(tok(t, hi), hf);
    }
    let mut agreed = true;
    let mut targets: Vec<usize> = t.words.iter().copied().filter(|&w| w < hi).collect();
    for &i in t.words.iter().filter(|&&w| w > hi) {
        let up = upper(tok(t, i));
        let adjs = adjectives(d, &up);
        let agrees = adjs.iter().any(|x| d.paradigm(x).gender == hm.gender);
        let is_gen = d.is_genitive(&up);
        if !adjs.is_empty() && (agrees || !is_gen) {
            targets.push(i);
        } else if !is_gen
            && d.entries(&up)
                .iter()
                .any(|e| d.paradigm(e).pos == pos::NOUN)
        {
        } else {
            break;
        }
    }
    let ap = adj_plural.unwrap_or(plural);
    for i in targets {
        let adjs = adjectives(d, &upper(tok(t, i)));
        let agree: Vec<&Entry> = adjs
            .iter()
            .filter(|x| {
                let m = d.paradigm(x);
                m.gender == hm.gender && m.singular() == hm.singular()
            })
            .collect();
        let agreed_here = !agree.is_empty();
        let chosen = if agreed_here {
            agree.first().copied()
        } else {
            agreed = false;
            adjs.first()
        };
        let Some(a) = chosen else { continue };
        let a = if ap {
            d.plural_of(a)
                .ok_or_else(|| refused(format!("plural of {}", tok(t, i))))?
        } else {
            a.clone()
        };
        let m = d.paradigm(&a);
        let mut k = case;
        if case == 3 && m.endings[3] == m.endings[1] && agreed_here {
            k = if hm.animacy == 1 { 1 } else { 0 };
        }
        if let Some(p) = parts.get_mut(i) {
            *p = match_case(tok(t, i), &format!("{}{}", a.stem, m.endings[k]));
        }
    }
    Ok((parts.concat(), agreed))
}

fn phrase_forms(d: &Dict, text: &str, case: usize) -> Result<Vec<String>, Error> {
    let t = tokens(text);
    let Some((hi, hents)) = find_head(d, &t) else {
        return Ok(vec![text.to_string()]);
    };
    if t.words
        .iter()
        .any(|&i| i > hi && tok(&t, i).chars().next().is_some_and(char::is_uppercase))
    {
        return Err(refused("capitalized word after the head"));
    }
    let mut cands: Vec<(_, String, &Entry)> = hents
        .iter()
        .map(|e| {
            let f = decline(d, e, case);
            (variant_key(e, &f), f, e)
        })
        .collect();
    cands.sort_by_key(|c| c.0);
    let mut out = Vec::new();
    let mut fallback = Vec::new();
    for (_, hf, e) in cands {
        let (v, agreed) = render(d, &t, hi, e, &hf, case, false, None)?;
        let target = if agreed { &mut out } else { &mut fallback };
        if !target.contains(&v) {
            target.push(v);
        }
    }
    Ok(if out.is_empty() { fallback } else { out })
}

enum NotWords {
    Refused(String),
    Name,
}

fn name_like(d: &Dict, text: &str) -> Option<NotWords> {
    for w in text.split_whitespace() {
        let first = w.chars().next()?;
        if !first.is_alphabetic() {
            return Some(NotWords::Refused(format!("token {w}")));
        }
        if w.chars()
            .any(|c| !(c.is_alphabetic() || c == '-' || c == '.'))
        {
            return Some(NotWords::Refused(format!("punctuation in {w}")));
        }
        let up = upper(w);
        if w.contains('.') {
            return Some(NotWords::Name);
        }
        if w.contains('-') && d.entries(&up).is_empty() && !d.is_genitive(&up) {
            return Some(NotWords::Name);
        }
        if first.is_uppercase() && (d.is_name(&up) || d.entries(&up).is_empty()) {
            return Some(NotWords::Name);
        }
    }
    None
}

pub fn string_declensions(
    d: &Dict,
    text: &str,
    description: Option<&str>,
    format: Option<&str>,
) -> Result<Vec<String>, Error> {
    let pd = crate::params::parse(description)?;
    let pf = crate::params::parse(format)?;
    let Some(case) = pf.case else {
        return Ok(vec![text.to_string()]);
    };
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let core = text.trim();
    if core.is_empty() {
        return Err(refused("blank string"));
    }
    let name = match (pd.gender, name_like(d, core)) {
        (_, Some(NotWords::Refused(why))) => return Err(refused(why)),
        (Some(_), _) | (None, Some(NotWords::Name)) => true,
        (None, None) => false,
    };
    if name {
        if core != text {
            return Err(refused("white space around a name"));
        }
        return crate::names::name_forms(d, text, pd.gender, case);
    }
    let lead = &text[..text.len() - text.trim_start().len()];
    let trail = &text[text.trim_end().len()..];
    let res = if core.chars().any(char::is_whitespace) {
        phrase_forms(d, core, case)?
    } else {
        let f = word_forms(d, core, case).unwrap_or_else(|| vec![core.to_string()]);
        if f.iter().any(|v| v.contains(' ')) {
            return Err(refused("paradigm with a space"));
        }
        f
    };
    Ok(res
        .into_iter()
        .map(|v| format!("{lead}{v}{trail}"))
        .collect())
}
