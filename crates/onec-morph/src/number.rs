use crate::dict::{Dict, Entry, pos};
use crate::params::{self, Kind, Presentation};
use crate::words::{Tokens, decline, find_head, refused, render, tokens, upper};
use crate::{Error, Native};

const ONES: [&str; 10] = [
    "",
    "ОДИН",
    "ДВА",
    "ТРИ",
    "ЧЕТЫРЕ",
    "ПЯТЬ",
    "ШЕСТЬ",
    "СЕМЬ",
    "ВОСЕМЬ",
    "ДЕВЯТЬ",
];
const TEENS: [&str; 10] = [
    "ДЕСЯТЬ",
    "ОДИННАДЦАТЬ",
    "ДВЕНАДЦАТЬ",
    "ТРИНАДЦАТЬ",
    "ЧЕТЫРНАДЦАТЬ",
    "ПЯТНАДЦАТЬ",
    "ШЕСТНАДЦАТЬ",
    "СЕМНАДЦАТЬ",
    "ВОСЕМНАДЦАТЬ",
    "ДЕВЯТНАДЦАТЬ",
];
const TENS: [&str; 10] = [
    "",
    "",
    "ДВАДЦАТЬ",
    "ТРИДЦАТЬ",
    "СОРОК",
    "ПЯТЬДЕСЯТ",
    "ШЕСТЬДЕСЯТ",
    "СЕМЬДЕСЯТ",
    "ВОСЕМЬДЕСЯТ",
    "ДЕВЯНОСТО",
];
const HUNDREDS: [&str; 10] = [
    "",
    "СТО",
    "ДВЕСТИ",
    "ТРИСТА",
    "ЧЕТЫРЕСТА",
    "ПЯТЬСОТ",
    "ШЕСТЬСОТ",
    "СЕМЬСОТ",
    "ВОСЕМЬСОТ",
    "ДЕВЯТЬСОТ",
];
const SCALES: [&str; 4] = ["", "ТЫСЯЧА", "МИЛЛИОН", "МИЛЛИАРД"];
const COUNT_GEN: [(&str, &str); 2] = [("ГОД", "ЛЕТ"), ("ЧЕЛОВЕК", "ЧЕЛОВЕК")];
const COUNT_GEN_ALWAYS: [&str; 1] = ["ГОД"];
const WEIGHT_UNITS: [&str; 8] = [
    "ГРАММ",
    "ГРАН",
    "КАРАТ",
    "СТОУН",
    "ТОННА",
    "УНЦИЯ",
    "ФУНТ",
    "ЦЕНТНЕР",
];
const PIECE_UNITS: [&str; 6] = ["ДЕСЯТОК", "ДЮЖИНА", "ЕДИНИЦА", "НАБОР", "ПАРА", "ШТУКА"];
const VOWELS: &str = "АЕЁИОУЫЭЮЯ";
const MAX: u128 = 1_000_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Num {
    pub negative: bool,
    pub int: u128,
    pub frac: String,
}

impl Num {
    pub fn parse(s: &str) -> Option<Num> {
        let (negative, s) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let (i, f) = s.split_once('.').unwrap_or((s, ""));
        if !i.bytes().all(|b| b.is_ascii_digit()) || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let int = i.parse().ok()?;
        let frac = f.trim_end_matches('0').to_string();
        let negative = negative && (int != 0 || !frac.is_empty());
        Some(Num {
            negative,
            int,
            frac,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    One,
    Few,
    Many,
}

fn count_form(n: u128) -> Form {
    if n % 10 == 1 && n % 100 != 11 {
        Form::One
    } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
        Form::Few
    } else {
        Form::Many
    }
}

fn unit_error() -> Error {
    Error::Native(Native::UnitWithNumber)
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

fn num_entry(d: &Dict, w: &str) -> Result<Entry, Error> {
    let all = d.entries(w);
    let pick = all
        .iter()
        .find(|e| {
            matches!(
                d.paradigm(e).pos,
                pos::COLLECTIVE | pos::CARDINAL | pos::NUMERAL_NOUN | pos::NOUN
            )
        })
        .or_else(|| all.first());
    pick.cloned().ok_or_else(|| refused(format!("numeral {w}")))
}

fn plural(d: &Dict, e: &Entry) -> Result<Entry, Error> {
    d.plural_of(e)
        .ok_or_else(|| refused("plural of a numeral word"))
}

fn counted(d: &Dict, w: &str, n: u128, case: usize) -> Result<String, Error> {
    let e = num_entry(d, w)?;
    let f = count_form(n);
    if n == 0 {
        return Ok(decline(d, &plural(d, &e)?, 1));
    }
    if case == 0 || case == 3 {
        let adj = matches!(d.paradigm(&e).pos, pos::ADJECTIVE | pos::ORDINAL);
        return Ok(match f {
            Form::One => decline(d, &e, case),
            Form::Few if !adj => decline(d, &e, 1),
            _ => decline(d, &plural(d, &e)?, 1),
        });
    }
    Ok(if f == Form::One {
        decline(d, &e, case)
    } else {
        decline(d, &plural(d, &e)?, case)
    })
}

fn numeral_words(
    d: &Dict,
    n: u128,
    case: usize,
    gender: u8,
    plural_tantum: bool,
    animate: bool,
) -> Result<Vec<String>, Error> {
    if n == 0 {
        return Ok(vec![decline(d, &num_entry(d, "НОЛЬ")?, case)]);
    }
    let mut groups = Vec::new();
    let mut m = n;
    for k in 0..SCALES.len() {
        if m == 0 {
            break;
        }
        groups.push((m % 1000, k));
        m /= 1000;
    }
    if m > 0 {
        return Err(refused("number too big"));
    }
    let mut out = Vec::new();
    for &(g, k) in groups.iter().rev() {
        if g == 0 {
            continue;
        }
        let gg = match k {
            0 => gender,
            1 => 1,
            _ => 2,
        };
        let (h, t, u) = (
            (g / 100) as usize,
            (g / 10 % 10) as usize,
            (g % 10) as usize,
        );
        let mut words: Vec<Entry> = Vec::new();
        if h > 0 {
            words.push(num_entry(d, HUNDREDS.get(h).copied().unwrap_or(""))?);
        }
        if t == 1 {
            words.push(num_entry(d, TEENS.get(u).copied().unwrap_or(""))?);
        } else {
            if t > 0 {
                words.push(num_entry(d, TENS.get(t).copied().unwrap_or(""))?);
            }
            if u > 0 {
                let w = if k == 0 && plural_tantum && u <= 4 && h == 0 && t == 0 {
                    match u {
                        1 => "ОДНИ",
                        2 => "ДВОЕ",
                        3 => "ТРОЕ",
                        _ => "ЧЕТВЕРО",
                    }
                } else if u == 1 {
                    match gg {
                        1 => "ОДНА",
                        3 => "ОДНО",
                        _ => "ОДИН",
                    }
                } else if u == 2 {
                    if gg == 1 { "ДВЕ" } else { "ДВА" }
                } else {
                    ONES.get(u).copied().unwrap_or("")
                };
                let e = if w == "ОДНИ" {
                    d.entries(w)
                        .into_iter()
                        .next()
                        .ok_or_else(|| refused("ОДНИ"))?
                } else {
                    num_entry(d, w)?
                };
                words.push(e);
            }
        }
        for e in &words {
            let base = e.stem.clone() + &d.paradigm(e).endings[0];
            let c = if animate
                && case == 3
                && k == 0
                && matches!(base.as_str(), "ОДИН" | "ОДНО" | "ОДНИ")
            {
                1
            } else {
                case
            };
            out.push(decline(d, e, c));
        }
        if k > 0 {
            out.push(counted(d, SCALES.get(k).copied().unwrap_or(""), g, case)?);
        }
    }
    Ok(out)
}

fn words_text(v: &[String]) -> String {
    v.join(" ").to_lowercase()
}

struct Head {
    t: Tokens,
    hi: usize,
    he: Entry,
}

fn head_reading(d: &Dict, text: &str) -> Result<Head, Error> {
    let t = tokens(text);
    let (hi, mut ents) = find_head(d, &t).ok_or_else(|| refused("no head noun"))?;
    let tok = |i: usize| t.toks.get(i).map(String::as_str).unwrap_or("");
    if t.words.iter().any(|&i| i > hi) {
        return Err(refused("words after the head of a counted phrase"));
    }
    let mut adjs: Vec<Vec<Entry>> = Vec::new();
    for &i in t.words.iter().filter(|&&i| i != hi) {
        let a: Vec<Entry> = d
            .entries(&upper(tok(i)))
            .into_iter()
            .filter(|e| d.paradigm(e).pos != pos::NOUN)
            .collect();
        if a.is_empty() || a.iter().any(|e| d.paradigm(e).pos != pos::ADJECTIVE) {
            return Err(refused(format!(
                "word before the head of a counted phrase: {}",
                tok(i)
            )));
        }
        if a.iter().all(|e| d.paradigm(e).indeclinable()) {
            return Err(refused(format!(
                "indeclinable adjective in a counted phrase: {}",
                tok(i)
            )));
        }
        adjs.push(a);
    }
    if !adjs.is_empty() {
        ents.retain(|e| {
            let m = d.paradigm(e);
            adjs.iter().all(|a| {
                a.iter().any(|x| {
                    d.paradigm(x).gender == m.gender && d.paradigm(x).singular() == m.singular()
                })
            })
        });
        if ents.is_empty() {
            return Err(refused("adjectives of a counted phrase do not agree"));
        }
    }
    let first_plural = ents.first().map(|e| e.plural).unwrap_or(false);
    let he = ents
        .iter()
        .enumerate()
        .filter(|(_, e)| e.plural == first_plural)
        .min_by_key(|(j, e)| (d.paradigm(e).indeclinable(), e.paradigm, *j))
        .map(|(_, e)| e.clone())
        .ok_or_else(|| refused("no head reading"))?;
    Ok(Head { t, hi, he })
}

fn phrase_in(
    d: &Dict,
    h: &Head,
    case: usize,
    plural_: bool,
    count_gen: bool,
    adj_plural: Option<bool>,
) -> Result<String, Error> {
    let e = if plural_ {
        d.plural_of(&h.he).unwrap_or_else(|| h.he.clone())
    } else {
        h.he.clone()
    };
    let mut hf = decline(d, &e, case);
    let up = upper(h.t.toks.get(h.hi).map(String::as_str).unwrap_or(""));
    if plural_
        && case == 1
        && count_gen
        && let Some((_, f)) = COUNT_GEN.iter().find(|(w, _)| *w == up)
    {
        hf = (*f).to_string();
    }
    Ok(render(d, &h.t, h.hi, &e, &hf, case, plural_, adj_plural)?.0)
}

fn fmt_int(n: u128) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(ch);
    }
    out
}

fn fraction_words(d: &Dict, ip: u128, frac: &str, case: usize) -> Result<Vec<String>, Error> {
    let mut out = numeral_words(d, ip, case, 1, false, false)?;
    out.push(counted(d, "ЦЕЛАЯ", ip, case)?);
    let num: u128 = frac.parse().map_err(|_| refused("fraction digits"))?;
    let den = d
        .fractional
        .get(&frac.len())
        .ok_or_else(|| refused("fraction digits"))?
        .clone();
    out.extend(numeral_words(d, num, case, 1, false, false)?);
    out.push(counted(d, &den, num, case)?);
    Ok(out)
}

fn cardinal(d: &Dict, text: &str, x: &Num, case: usize, words: bool) -> Result<String, Error> {
    let n = x.int;
    if text.is_empty() {
        if !x.frac.is_empty() {
            if !words {
                return Ok(format!("{},{}", fmt_int(n), x.frac));
            }
            return Err(refused("fraction in words without a phrase"));
        }
        return Ok(if words {
            cap(&words_text(&numeral_words(d, n, case, 2, false, false)?))
        } else {
            fmt_int(n)
        });
    }
    let h = head_reading(d, text)?;
    let hm = d.paradigm(&h.he).clone();
    let plural_tantum = h.he.plural;
    if !x.frac.is_empty() {
        let noun = phrase_in(d, &h, 1, plural_tantum, false, None)?;
        if !words {
            return Ok(format!("{},{} {noun}", fmt_int(n), x.frac));
        }
        return Ok(format!(
            "{} {noun}",
            cap(&words_text(&fraction_words(d, n, &x.frac, case)?))
        ));
    }
    let f = count_form(n);
    let up = upper(h.t.toks.get(h.hi).map(String::as_str).unwrap_or(""));
    if plural_tantum {
        if n >= 20 && (1..=4).contains(&(n % 10)) {
            return Err(unit_error());
        }
    } else if (d.uncountable.contains(&up) || hm.number == 2) && f != Form::One {
        return Err(unit_error());
    }
    let animate = hm.animacy == 1;
    let mut case = case;
    if animate && case == 3 && ((2..=4).contains(&n) || plural_tantum && (1..=4).contains(&n)) {
        case = 1;
    }
    let cg = (case == 1 && COUNT_GEN_ALWAYS.contains(&up.as_str()))
        || matches!(n % 10, 0 | 5..=9)
        || n % 100 == 11;
    let scale_last = n >= 1000 && n.is_multiple_of(1000);
    let noun = if scale_last || n == 0 {
        phrase_in(d, &h, 1, true, cg, None)?
    } else if case == 0 || case == 3 {
        match f {
            Form::One => phrase_in(d, &h, case, plural_tantum, false, None)?,
            Form::Few => phrase_in(d, &h, 1, plural_tantum, false, Some(true))?,
            Form::Many => phrase_in(d, &h, 1, true, cg, None)?,
        }
    } else {
        phrase_in(d, &h, case, plural_tantum || f != Form::One, cg, None)?
    };
    if !words {
        return Ok(format!("{} {noun}", fmt_int(n)));
    }
    let g = if plural_tantum { 0 } else { hm.gender };
    Ok(format!(
        "{} {noun}",
        cap(&words_text(&numeral_words(
            d,
            n,
            case,
            g,
            plural_tantum,
            animate
        )?))
    ))
}

fn ordinal(
    d: &Dict,
    text: &str,
    n: u128,
    negative: bool,
    case: usize,
    pres: Presentation,
) -> Result<String, Error> {
    if negative {
        if pres != Presentation::WithEnding {
            return Err(refused("negative ordinal"));
        }
        return Ok(format!("-{}", ordinal(d, text, n, false, case, pres)?));
    }
    if n >= 1000 {
        return Err(refused(
            "ordinal of 1000 and more (the native server crashes)",
        ));
    }
    if text.is_empty() {
        return Err(refused("ordinal without a phrase"));
    }
    let h = head_reading(d, text)?;
    let hm = d.paradigm(&h.he).clone();
    let up = upper(h.t.toks.get(h.hi).map(String::as_str).unwrap_or(""));
    let genders: std::collections::BTreeSet<u8> = d
        .entries(&up)
        .iter()
        .filter(|e| d.paradigm(e).pos == pos::NOUN && !e.plural)
        .map(|e| d.paradigm(e).gender)
        .collect();
    if genders.len() > 1 {
        return Err(refused("ordinal with a noun of two genders"));
    }
    let is_plural = h.he.plural;
    let gidx = if is_plural {
        3
    } else {
        match hm.gender {
            2 => 0,
            1 => 1,
            3 => 2,
            _ => return Err(refused("gender of the head")),
        }
    };
    let (key, lead) = if n == 0 {
        ("0".to_string(), 0)
    } else if n % 100 < 20 && !n.is_multiple_of(100) {
        ((n % 100).to_string(), n - n % 100)
    } else if !n.is_multiple_of(10) {
        ((n % 10).to_string(), n - n % 10)
    } else if !n.is_multiple_of(100) {
        ((n % 100).to_string(), n - n % 100)
    } else {
        (n.to_string(), 0)
    };
    let forms = d
        .ordinal
        .get(&key)
        .ok_or_else(|| refused(format!("ordinal {key}")))?;
    let ow = forms.get(gidx).cloned().unwrap_or_default();
    let all = d.entries(&ow);
    let mut oe = all
        .iter()
        .find(|e| d.paradigm(e).pos != pos::NOUN)
        .or_else(|| all.first())
        .cloned();
    if oe.is_none() {
        oe = analog_entry(d, &ow);
    }
    let oe = oe.ok_or_else(|| refused(format!("ordinal entry {ow}")))?;
    let om = d.paradigm(&oe);
    let mut k = case;
    if case == 3 && om.endings[3] == om.endings[1] {
        k = if hm.animacy == 1 { 1 } else { 0 };
    }
    let of = format!("{}{}", oe.stem, om.endings[k]);
    let noun = phrase_in(d, &h, case, is_plural, false, None)?;
    match pres {
        Presentation::WithEnding => {
            let c: Vec<char> = of.chars().collect();
            let two = c.len() >= 2 && c.get(c.len() - 2).is_some_and(|p| !VOWELS.contains(*p));
            let suf: String = c[c.len().saturating_sub(if two { 2 } else { 1 })..]
                .iter()
                .collect();
            Ok(format!("{n}-{} {noun}", suf.to_lowercase()))
        }
        Presentation::Number => Ok(format!("{n} {noun}")),
        _ => {
            let mut lead_words = Vec::new();
            if lead > 0 {
                let c = if (gidx == 2 || gidx == 3) && matches!(key.as_str(), "1" | "2" | "3") {
                    case
                } else {
                    0
                };
                lead_words = numeral_words(d, lead, c, 2, false, false)?;
            }
            lead_words.push(of);
            Ok(format!("{} {noun}", cap(&words_text(&lead_words))))
        }
    }
}

fn analog_entry(d: &Dict, w: &str) -> Option<Entry> {
    let tail = |s: &str| -> String {
        let c: Vec<char> = s.chars().collect();
        c[c.len().saturating_sub(3)..].iter().collect()
    };
    let mut keys: Vec<&String> = d.ordinal.keys().collect();
    keys.sort();
    for key in keys {
        for f in d.ordinal.get(key).into_iter().flatten() {
            if f == w || tail(f) != tail(w) {
                continue;
            }
            for e in d.entries(f) {
                let m = d.paradigm(&e);
                let nom = &m.endings[0];
                if m.pos != pos::NOUN && f.ends_with(nom.as_str()) && w.ends_with(nom.as_str()) {
                    return Some(Entry {
                        stem: w[..w.len() - nom.len()].to_string(),
                        ..e
                    });
                }
            }
        }
    }
    None
}

fn with_units(
    d: &Dict,
    text: &str,
    x: &Num,
    units: &str,
    case: usize,
    words: bool,
) -> Result<String, Error> {
    let parts: Vec<&str> = units.split(',').map(str::trim).collect();
    if parts.len() > 3 {
        return Err(refused("units with more than three values"));
    }
    let u1 = parts.first().copied().unwrap_or("");
    let u2 = parts.get(1).copied();
    let digits: usize = match parts.get(2) {
        Some(s) => {
            let v: i64 = s.parse().map_err(|_| refused(format!("digits {s}")))?;
            if v <= 0 {
                return Err(Error::Native(Native::FractionDigits));
            }
            usize::try_from(v)
                .ok()
                .filter(|v| *v <= 10)
                .ok_or_else(|| refused(format!("digits {s}")))?
        }
        None => 2,
    };
    let uu = upper(u1);
    if !text.is_empty()
        && PIECE_UNITS.contains(&uu.as_str())
        && text
            .split_whitespace()
            .any(|w| d.uncountable.contains(&upper(w)))
    {
        return Err(Error::Native(Native::UnitWithPhrase));
    }
    let mut out = match u2 {
        None => cardinal(d, u1, x, case, words)?,
        Some(u2) => {
            let n = x.int;
            let padded = format!("{}{}", x.frac, "0".repeat(digits));
            let sub: u128 = padded.get(..digits).unwrap_or("0").parse().unwrap_or(0);
            let int_only = |v: u128| Num {
                negative: false,
                int: v,
                frac: String::new(),
            };
            let mut pieces = Vec::new();
            if n > 0 || sub == 0 {
                pieces.push(cardinal(d, u1, &int_only(n), case, words)?);
            }
            if sub > 0 {
                let mut sp = cardinal(d, u2, &int_only(sub), case, words)?;
                if !pieces.is_empty() && words {
                    sp = lower_first(&sp);
                }
                pieces.push(sp);
            }
            pieces.join(" ")
        }
    };
    if !text.is_empty() {
        let th = head_reading(d, text)?;
        let tup = upper(th.t.toks.get(th.hi).map(String::as_str).unwrap_or(""));
        let countable = !d.uncountable.contains(&tup);
        let measure = d.units_special.contains(&uu) || WEIGHT_UNITS.iter().any(|w| uu.ends_with(w));
        out = format!(
            "{out} {}",
            phrase_in(d, &th, 1, countable && !measure, false, None)?
        );
    }
    Ok(out)
}

pub fn number_declensions(
    d: &Dict,
    text: &str,
    number: &Num,
    units: Option<&str>,
    description: Option<&str>,
    format: Option<&str>,
    number_format: Option<&str>,
) -> Result<Vec<String>, Error> {
    if number_format.is_some_and(|s| !s.is_empty()) {
        return Err(refused("number format string"));
    }
    if number.int >= MAX {
        return Err(refused("number too big"));
    }
    let description: Option<String> = description.map(|s| {
        s.split(';')
            .filter(|p| !matches!(p.split('=').next().map(str::trim), Some("ПЛ" | "GN")))
            .collect::<Vec<_>>()
            .join(";")
    });
    let pd = params::parse(description.as_deref())?;
    let pf = params::parse(format)?;
    let case = pf.case.unwrap_or(0);
    let mut pres = pf.presentation.unwrap_or(Presentation::Auto);
    let kind = pd.kind.unwrap_or(Kind::Cardinal);
    let (mut text, mut units) = (text.to_string(), units.unwrap_or("").to_string());
    if units.is_empty() && text.contains(',') {
        std::mem::swap(&mut text, &mut units);
    }
    if kind == Kind::Ordinal {
        if !number.frac.is_empty() {
            return Err(Error::Native(Native::OrdinalFraction));
        }
        if pres == Presentation::Auto {
            pres = Presentation::WithEnding;
        }
        if !units.is_empty() {
            if units.contains(',') {
                return Err(refused("ordinal with two units"));
            }
            let mut r = ordinal(d, &units, number.int, number.negative, case, pres)?;
            if !text.is_empty() {
                let th = head_reading(d, &text)?;
                r = format!("{r} {}", phrase_in(d, &th, 1, false, false, None)?);
            }
            return Ok(vec![r]);
        }
        return Ok(vec![ordinal(
            d,
            &text,
            number.int,
            number.negative,
            case,
            pres,
        )?]);
    }
    if pres == Presentation::WithEnding {
        return Err(Error::Native(Native::IncompatibleParameters));
    }
    let words = pres == Presentation::Words;
    if number.negative {
        if !number.frac.is_empty() {
            return Err(refused("negative fraction"));
        }
        let r = if units.is_empty() {
            cardinal(d, &text, number, case, words)?
        } else {
            with_units(d, &text, number, &units, case, words)?
        };
        return Ok(vec![if words {
            format!("Минус {}", lower_first(&r))
        } else {
            format!("-{r}")
        }]);
    }
    let r = if units.is_empty() {
        cardinal(d, &text, number, case, words)?
    } else {
        with_units(d, &text, number, &units, case, words)?
    };
    Ok(vec![r])
}
