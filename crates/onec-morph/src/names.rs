use std::collections::{HashMap, HashSet};

use crate::Error;
use crate::dict::{CASES, Dict, broken, text_lines};
use crate::params::Gender;
use crate::words::{Tokens, match_case, refused, tokens, upper, word_forms};

const VOWELS: &str = "АЕЁИОУЫЭЮЯ";
const SOFT_K: &str = "ЗЛНСТ";
const VELAR_HUSH: &str = "ГКХЖШЧЩ";
const HUSH: &str = "ЖШЧЩЦ";
const OK_BOTH_FROM: usize = 8;
const MAX_PARTS: usize = 3;
const MAX_VARIANTS: usize = 64;

fn is_vowel(c: Option<char>) -> bool {
    c.is_some_and(|c| VOWELS.contains(c))
}

fn has(set: &str, c: Option<char>) -> bool {
    c.is_some_and(|c| set.contains(c))
}

type Rule = [String; CASES];

struct NameParadigm {
    endings: [String; CASES],
    gender: u8,
    foreign: bool,
}

pub(crate) struct Anthro {
    morph: Vec<NameParadigm>,
    listed: HashMap<String, Vec<(String, usize)>>,
    base: [Vec<Rule>; 2],
    extended: [Vec<Rule>; 2],
    middle_endings: [Vec<String>; 2],
    surname_endings: [Vec<String>; 2],
    particles: HashSet<String>,
}

fn gi(g: Gender) -> usize {
    match g {
        Gender::Masculine => 0,
        Gender::Feminine => 1,
    }
}

fn list_of(
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Error>,
    name: &str,
) -> Result<Vec<String>, Error> {
    Ok(text_lines(&read(name)?).collect())
}

fn rules_of(
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Error>,
    name: &str,
) -> Result<Vec<Rule>, Error> {
    text_lines(&read(name)?)
        .map(|ln| {
            let f: Vec<&str> = ln.split(':').collect();
            let [a, b, c, d, e, g] = f.as_slice() else {
                return Err(broken(name, ln.as_bytes()));
            };
            Ok([a, b, c, d, e, g].map(|s| s.to_string()))
        })
        .collect()
}

impl Anthro {
    pub(crate) fn load(
        read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Error>,
    ) -> Result<Anthro, Error> {
        const MORPH: &str = "anthroponyms_morphology";
        const LISTED: &str = "anthroponyms_nominative";
        let mut morph = Vec::new();
        for ln in list_of(read, MORPH)? {
            let f: Vec<&str> = ln.split(':').collect();
            let [e0, e1, e2, e3, e4, e5, _, g, _, foreign, _] = f.as_slice() else {
                return Err(broken(MORPH, ln.as_bytes()));
            };
            morph.push(NameParadigm {
                endings: [e0, e1, e2, e3, e4, e5].map(|s| s.to_string()),
                gender: g.parse().map_err(|_| broken(MORPH, ln.as_bytes()))?,
                foreign: *foreign == "1",
            });
        }
        let mut listed: HashMap<String, Vec<(String, usize)>> = HashMap::new();
        for ln in list_of(read, LISTED)? {
            let f: Vec<&str> = ln.split(':').collect();
            let [form, stem, p] = f.as_slice() else {
                return Err(broken(LISTED, ln.as_bytes()));
            };
            let p: usize = p
                .parse()
                .ok()
                .filter(|p| *p < morph.len())
                .ok_or_else(|| broken(LISTED, ln.as_bytes()))?;
            listed
                .entry(form.to_string())
                .or_default()
                .push((stem.to_string(), p));
        }
        let mut particles = HashSet::new();
        for f in [
            "anthroponyms_particles",
            "anthroponyms_masculine_particles",
            "anthroponyms_feminine_particles",
            "toponyms_particles",
        ] {
            particles.extend(list_of(read, f)?);
        }
        Ok(Anthro {
            morph,
            listed,
            base: [
                rules_of(read, "anthroponyms_rules_masculine_base")?,
                rules_of(read, "anthroponyms_rules_feminine_base")?,
            ],
            extended: [
                rules_of(read, "anthroponyms_rules_masculine_extended")?,
                rules_of(read, "anthroponyms_rules_feminine_extended")?,
            ],
            middle_endings: [
                list_of(read, "anthroponyms_masculine_endings_middle_names")?,
                list_of(read, "anthroponyms_feminine_endings_middle_names")?,
            ],
            surname_endings: [
                list_of(read, "anthroponyms_masculine_endings_second_names")?,
                list_of(read, "anthroponyms_feminine_endings_second_names")?,
            ],
            particles,
        })
    }

    pub(crate) fn resident_bytes(&self) -> usize {
        let rules: usize = self
            .base
            .iter()
            .chain(self.extended.iter())
            .map(Vec::len)
            .sum();
        let lists: usize = self
            .middle_endings
            .iter()
            .chain(self.surname_endings.iter())
            .map(Vec::len)
            .sum();
        self.morph.len() * 200
            + self.listed.len() * 96
            + rules * 200
            + (lists + self.particles.len()) * 48
    }

    fn listed_forms(&self, up: &str, case: usize, gender: Option<Gender>) -> Option<Vec<String>> {
        let ents = self.listed.get(up)?;
        let mut out: Vec<String> = Vec::new();
        for (stem, p) in ents {
            let Some(m) = self.morph.get(*p) else {
                continue;
            };
            let want = match gender {
                Some(Gender::Masculine) => Some(2),
                Some(Gender::Feminine) => Some(1),
                None => None,
            };
            if want.is_some_and(|w| w != m.gender) {
                continue;
            }
            let f = format!("{stem}{}", m.endings[case]);
            if !out.contains(&f) {
                out.push(f);
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn listed_foreign(&self, up: &str) -> bool {
        self.listed.get(up).is_some_and(|ents| {
            ents.iter()
                .any(|(_, p)| self.morph.get(*p).is_some_and(|m| m.foreign))
        })
    }

    fn middle_gender(&self, up: &str) -> Option<Gender> {
        [Gender::Masculine, Gender::Feminine].into_iter().find(|g| {
            self.middle_endings[gi(*g)]
                .iter()
                .any(|e| up.ends_with(e.as_str()))
        })
    }

    fn feminine_surname(&self, up: &str) -> bool {
        self.surname_endings[1]
            .iter()
            .any(|e| up.ends_with(e.as_str()))
    }

    fn base_ending(&self, up: &str) -> bool {
        self.base
            .iter()
            .flatten()
            .any(|r| up.ends_with(r[0].as_str()))
    }
}

fn is_surname_rule(r: &Rule) -> bool {
    r[4].ends_with("ЫМ")
        || r[1..].iter().all(|x| *x == r[0])
        || (r[1] == r[2] && r[2] == r[5] && r[1] != r[0])
}

fn rules_for<'a>(
    an: &'a Anthro,
    up: &str,
    g: Gender,
    foreign: bool,
) -> Option<(&'a str, Vec<&'a Rule>)> {
    let base = &an.base[gi(g)];
    let best = base
        .iter()
        .filter(|r| up.ends_with(r[0].as_str()))
        .map(|r| r[0].as_str())
        .fold(None::<&str>, |acc, e| match acc {
            Some(a) if a.chars().count() >= e.chars().count() => Some(a),
            _ => Some(e),
        });
    if let Some(best) = best {
        let mut group: Vec<&Rule> = base.iter().filter(|r| r[0] == best).collect();
        let surname = group.iter().filter(|r| is_surname_rule(r)).count();
        if group.len() > 1 && surname > 0 && surname < group.len() {
            let stem = &up[..up.len() - best.len()];
            let other = foreign || !stem.chars().any(|c| is_vowel(Some(c)));
            group.retain(|r| is_surname_rule(r) != other);
        }
        return Some((best, group));
    }
    let ext = &an.extended[gi(g)];
    let best = ext.iter().find(|r| up.ends_with(r[0].as_str()))?[0].as_str();
    Some((best, ext.iter().filter(|r| r[0] == best).collect()))
}

fn fleeting_ok(end: &str, form: &str, prev: Option<char>) -> bool {
    let (Some(e0), Some(f0)) = (end.chars().next(), form.chars().next()) else {
        return true;
    };
    if !is_vowel(Some(e0)) || f0 == e0 {
        return true;
    }
    let soft = f0 == 'Ь';
    let yot = f0 == 'Й';
    match end.chars().last() {
        Some('К') if end == "ОК" => !soft && !yot,
        Some('К') => soft == has(SOFT_K, prev) && !yot,
        Some('Ц') if prev == Some('Л') => soft,
        Some('Ц') if is_vowel(prev) => yot,
        Some('Ц') => !soft && !yot,
        _ => true,
    }
}

fn letter_ok(end: &str, r: &Rule, prev: Option<char>, word: &str) -> bool {
    match end {
        "А" => {
            let genitive = if has(VELAR_HUSH, prev) { "И" } else { "Ы" };
            r[1] == genitive && (has(HUSH, prev) || r[4] == "ОЙ")
        }
        "Я" => (r[2] == "И") == (prev == Some('И')),
        "Ч" if word.ends_with("ИЧ") => r[4] == "ЧЕМ",
        "ОК" => r[1] == "КА" || word.chars().count() >= OK_BOTH_FROM,
        _ => true,
    }
}

fn indeclinable(end: &str, prev: Option<char>) -> bool {
    match end {
        "А" | "Ь" => prev.is_none() || is_vowel(prev),
        "Й" => !is_vowel(prev),
        _ => false,
    }
}

fn by_rules(up: &str, end: &str, rules: &[&Rule], case: usize) -> Vec<String> {
    let stem = &up[..up.len() - end.len()];
    let prev = stem.chars().last();
    if indeclinable(end, prev) {
        return vec![up.to_string()];
    }
    let mut out: Vec<String> = Vec::new();
    for r in rules {
        if !fleeting_ok(end, &r[1], prev) || !letter_ok(end, r, prev, up) {
            continue;
        }
        let f = format!("{stem}{}", r[case]);
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

fn word_by_rules(
    an: &Anthro,
    up: &str,
    g: Gender,
    case: usize,
    foreign: bool,
    base_only: bool,
) -> Vec<String> {
    match rules_for(an, up, g, foreign) {
        Some((end, rules)) if !(base_only && !an.base[gi(g)].iter().any(|r| r[0] == end)) => {
            by_rules(up, end, &rules, case)
        }
        _ => vec![up.to_string()],
    }
}

fn is_initials(w: &str) -> bool {
    let c: Vec<char> = w.chars().collect();
    !c.is_empty()
        && c.len().is_multiple_of(2)
        && c.chunks(2)
            .all(|p| (p[0].is_alphanumeric() || p[0] == '_') && p[1] == '.')
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Initials,
    Middle,
    First,
    Surname,
}

fn tok(t: &Tokens, i: usize) -> &str {
    t.toks.get(i).map(String::as_str).unwrap_or("")
}

pub(crate) fn name_forms(
    d: &Dict,
    text: &str,
    gender: Option<Gender>,
    case: usize,
) -> Result<Vec<String>, Error> {
    let an = &d.anthro;
    let t = tokens(text);
    let with = |i: usize, f: &str| -> String {
        let mut parts = t.toks.clone();
        if let Some(p) = parts.get_mut(i) {
            *p = f.to_string();
        }
        parts.concat()
    };
    if let (None, [i]) = (gender, t.words.as_slice()) {
        let w = tok(&t, *i);
        let up = upper(w);
        if d.first_name(&up) == (false, false) && (!d.entries(&up).is_empty() || d.is_genitive(&up))
        {
            let forms = word_forms(d, w, case).unwrap_or_else(|| vec![w.to_string()]);
            if forms.iter().any(|v| v.contains(' ')) {
                return Err(refused("paradigm with a space"));
            }
            return Ok(forms.iter().map(|f| with(*i, f)).collect());
        }
    }
    for &i in &t.words {
        let w = tok(&t, i);
        if is_initials(w) {
            continue;
        }
        if !w.chars().next().is_some_and(char::is_uppercase)
            || w.chars().any(|c| !(c.is_alphabetic() || c == '-'))
        {
            return Err(refused(format!("not a capitalized word in a name: {w}")));
        }
        let up = upper(w);
        if up.chars().count() != w.chars().count() {
            return Err(refused(format!("letter case of a name: {w}")));
        }
        let parts: Vec<&str> = up.split('-').collect();
        if parts.len() > MAX_PARTS {
            return Err(refused(format!("too many parts of a name: {w}")));
        }
        if parts.iter().any(|p| an.particles.contains(*p)) {
            return Err(refused(format!("particle in a name: {w}")));
        }
        if parts.len() > 1 && !parts.first().is_some_and(|p| an.base_ending(p)) {
            return Err(refused(format!("hyphenated name: {w}")));
        }
    }
    let mut roles: Vec<(usize, Role)> = Vec::new();
    let mut middle_g = None;
    let mut first_g: Option<Gender> = None;
    for &i in &t.words {
        let w = tok(&t, i);
        let up = upper(w);
        let (m, f) = d.first_name(&up);
        let role = if is_initials(w) {
            Role::Initials
        } else if let Some(mg) = an.middle_gender(&up).filter(|_| t.words.len() > 1) {
            middle_g = middle_g.or(Some(mg));
            Role::Middle
        } else if (m || f) && first_g.is_none() {
            first_g = Some(if m && !f {
                Gender::Masculine
            } else {
                Gender::Feminine
            });
            Role::First
        } else {
            Role::Surname
        };
        roles.push((i, role));
    }
    if roles.iter().filter(|r| r.1 == Role::Surname).count() > 1 {
        return Err(refused("two surnames in a name"));
    }
    if roles.iter().filter(|r| r.1 == Role::Middle).count() > 1 {
        return Err(refused("two middle names in a name"));
    }
    if roles.iter().filter(|r| r.1 == Role::Initials).count() > 2 {
        return Err(refused("more than two words of initials"));
    }
    if gender.is_none() && middle_g.is_some() && first_g.is_some() && middle_g != first_g {
        return Err(refused("first and middle names of different genders"));
    }
    let foreign = roles
        .iter()
        .any(|&(i, r)| r == Role::First && an.listed_foreign(&upper(tok(&t, i))));
    let g = gender.or(first_g).or(middle_g).unwrap_or_else(|| {
        let s = roles
            .iter()
            .find(|r| r.1 == Role::Surname)
            .map(|r| upper(tok(&t, r.0)))
            .unwrap_or_default();
        if an.feminine_surname(&s) {
            Gender::Feminine
        } else {
            Gender::Masculine
        }
    });
    let mut variants: Vec<Vec<String>> = vec![t.toks.clone()];
    for &(i, role) in &roles {
        let w = tok(&t, i);
        let up = upper(w);
        let forms: Vec<String> = match role {
            Role::Initials => vec![w.to_string()],
            Role::Middle => an
                .listed_forms(&up, case, gender)
                .unwrap_or_else(|| word_by_rules(an, &up, g, case, false, false))
                .iter()
                .map(|f| match_case(w, f))
                .collect(),
            Role::First | Role::Surname => {
                let wg = gender.unwrap_or(if role == Role::First {
                    first_g.unwrap_or(g)
                } else {
                    g
                });
                if let Some(forms) = an.listed_forms(&up, case, gender) {
                    forms.iter().map(|f| match_case(w, f)).collect()
                } else {
                    if wg == Gender::Masculine && an.feminine_surname(&up) {
                        return Err(refused("feminine surname of the masculine gender"));
                    }
                    let foreign_sur = foreign && role == Role::Surname && wg == Gender::Masculine;
                    let srcs: Vec<&str> = w.split('-').collect();
                    let mut joined: Vec<String> = vec![String::new()];
                    for (k, src) in srcs.iter().enumerate() {
                        let part: Vec<String> = if src.is_empty() {
                            vec![String::new()]
                        } else {
                            word_by_rules(
                                an,
                                &upper(src),
                                wg,
                                case,
                                foreign_sur,
                                k + 1 < srcs.len(),
                            )
                            .iter()
                            .map(|f| match_case(src, f))
                            .collect()
                        };
                        if joined.len().saturating_mul(part.len()) > MAX_VARIANTS {
                            return Err(refused("too many variants of a name"));
                        }
                        joined = joined
                            .iter()
                            .flat_map(|a| {
                                part.iter().map(move |p| {
                                    if k == 0 {
                                        p.clone()
                                    } else {
                                        format!("{a}-{p}")
                                    }
                                })
                            })
                            .collect();
                    }
                    joined
                }
            }
        };
        let mut forms: Vec<String> = forms.into_iter().fold(Vec::new(), |mut v, f| {
            if !v.contains(&f) {
                v.push(f);
            }
            v
        });
        if gender.is_some() {
            forms.sort_by_key(|f| f.chars().count());
        } else {
            forms.sort_by_key(|f| std::cmp::Reverse(f.chars().count()));
        }
        if variants.len().saturating_mul(forms.len()) > MAX_VARIANTS {
            return Err(refused("too many variants of a name"));
        }
        variants = variants
            .iter()
            .flat_map(|v| {
                forms.iter().map(move |f| {
                    let mut v = v.clone();
                    if let Some(p) = v.get_mut(i) {
                        p.clone_from(f);
                    }
                    v
                })
            })
            .collect();
    }
    let mut out: Vec<String> = Vec::new();
    for v in variants {
        let s = v.concat();
        if !out.contains(&s) {
            out.push(s);
        }
    }
    Ok(out)
}
