use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use crate::Error;

pub const CASES: usize = 6;

pub mod pos {
    pub const ADJECTIVE: u8 = 1;
    pub const NOUN: u8 = 3;
    pub const COLLECTIVE: u8 = 4;
    pub const CARDINAL: u8 = 5;
    pub const NUMERAL_NOUN: u8 = 6;
    pub const ORDINAL: u8 = 7;
    pub const PARTICIPLE: u8 = 8;
    pub const PRONOUN: u8 = 10;
}

#[derive(Debug, Clone)]
pub struct Paradigm {
    pub endings: [String; CASES],
    pub animacy: u8,
    pub gender: u8,
    pub number: u8,
    pub pos: u8,
}

impl Paradigm {
    pub fn indeclinable(&self) -> bool {
        self.endings.iter().all(String::is_empty)
    }

    pub fn singular(&self) -> bool {
        matches!(self.number, 2 | 4)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stem: String,
    pub paradigm: u16,
    pub plural_at: Option<u32>,
    pub plural: bool,
    pub prefix: String,
}

struct Table {
    name: &'static str,
    text: Vec<u8>,
}

fn key_of(line: &[u8]) -> &[u8] {
    match line.iter().position(|&b| b == b':') {
        Some(i) => &line[..i],
        None => line,
    }
}

impl Table {
    fn line_start(&self, at: usize) -> usize {
        self.text[..at]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .iter()
            .position(|&b| b == b'\r' || b == b'\n')
            .map_or(self.text.len(), |i| at + i)
    }

    fn next_line(&self, end: usize) -> usize {
        let mut i = end;
        while i < self.text.len() && (self.text[i] == b'\r' || self.text[i] == b'\n') {
            i += 1;
        }
        i
    }

    fn lines(&self, key: &[u8]) -> Vec<&[u8]> {
        let (mut lo, mut hi) = (0usize, self.text.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let start = self.line_start(mid).max(lo);
            let end = self.line_end(start);
            if key_of(&self.text[start..end]) < key {
                lo = self.next_line(end);
            } else {
                hi = start;
            }
        }
        let mut out = Vec::new();
        let mut at = lo;
        while at < self.text.len() {
            let end = self.line_end(at);
            let line = &self.text[at..end];
            if key_of(line) != key {
                break;
            }
            out.push(line);
            at = self.next_line(end);
        }
        out
    }

    fn contains(&self, key: &[u8]) -> bool {
        !self.lines(key).is_empty()
    }

    fn line_at(&self, at: usize) -> Option<&[u8]> {
        if at >= self.text.len() || (at > 0 && self.text[at - 1] != b'\n') {
            return None;
        }
        Some(&self.text[at..self.line_end(at)])
    }

    fn all_lines(&self) -> impl Iterator<Item = &[u8]> {
        self.text
            .split(|&b| b == b'\n')
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
            .filter(|l| !l.is_empty())
    }
}

pub struct Dict {
    pub(crate) morph: Vec<Paradigm>,
    nom_s: Table,
    nom_p: Table,
    gen_s: Table,
    gen_p: Table,
    names: [Table; 4],
    pub(crate) uncountable: HashSet<String>,
    pub(crate) units_special: HashSet<String>,
    prefixes: Vec<String>,
    pub(crate) ordinal: HashMap<String, [String; 4]>,
    pub(crate) fractional: HashMap<usize, String>,
    pub(crate) anthro: crate::names::Anthro,
}

const CP1251_HIGH: [char; 128] = [
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘', '’',
    '“', '”', '•', '–', '—', '\u{fffd}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{a0}', 'Ў', 'ў',
    'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї', '°', '±', 'І', 'і', 'ґ',
    'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї', 'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З',
    'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П', 'Р', 'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ',
    'Ы', 'Ь', 'Э', 'Ю', 'Я', 'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н',
    'о', 'п', 'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
];

pub(crate) fn from_cp1251(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&c| {
            if c < 0x80 {
                char::from(c)
            } else {
                CP1251_HIGH
                    .get(usize::from(c - 0x80))
                    .copied()
                    .unwrap_or('\u{fffd}')
            }
        })
        .collect()
}

pub(crate) fn to_cp1251(s: &str) -> Option<Vec<u8>> {
    s.chars()
        .map(|ch| {
            if (ch as u32) < 0x80 {
                u8::try_from(ch as u32).ok()
            } else {
                CP1251_HIGH
                    .iter()
                    .position(|&c| c == ch)
                    .and_then(|i| u8::try_from(i + 0x80).ok())
            }
        })
        .collect()
}

pub(crate) fn broken(file: &str, line: &[u8]) -> Error {
    Error::Dictionary(format!("{file}: malformed line {:?}", from_cp1251(line)))
}

pub(crate) fn text_lines(text: &[u8]) -> impl Iterator<Item = String> + '_ {
    text.split(|&b| b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        .filter(|l| !l.is_empty())
        .map(from_cp1251)
}

fn parse_line(file: &str, line: &[u8]) -> Result<(String, u16, Option<u32>), Error> {
    let mut f = line.split(|&b| b == b':');
    let _form = f.next();
    let stem = f.next().ok_or_else(|| broken(file, line))?;
    let paradigm = f
        .next()
        .and_then(|p| std::str::from_utf8(p).ok())
        .and_then(|p| p.parse().ok())
        .ok_or_else(|| broken(file, line))?;
    let plural_at = match f.next() {
        None | Some(b"") => None,
        Some(o) => Some(
            std::str::from_utf8(o)
                .ok()
                .and_then(|o| o.parse().ok())
                .ok_or_else(|| broken(file, line))?,
        ),
    };
    Ok((from_cp1251(stem), paradigm, plural_at))
}

impl Dict {
    pub fn open(path: &Path) -> Result<Dict, Error> {
        let file = std::fs::File::open(path)
            .map_err(|e| Error::Dictionary(format!("{}: {e}", path.display())))?;
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|e| Error::Dictionary(format!("{}: {e}", path.display())))?;
        let mut read = |name: &str| -> Result<Vec<u8>, Error> {
            let mut f = zip
                .by_name(&format!("{name}.dict"))
                .map_err(|e| Error::Dictionary(format!("{name}.dict: {e}")))?;
            let mut buf = Vec::with_capacity(usize::try_from(f.size()).unwrap_or(0));
            f.read_to_end(&mut buf)
                .map_err(|e| Error::Dictionary(format!("{name}.dict: {e}")))?;
            buf.iter_mut().for_each(|b| *b ^= 0x65);
            buf.shrink_to_fit();
            Ok(buf)
        };
        Dict::from_files(&mut read)
    }

    pub(crate) fn from_files(
        read: &mut dyn FnMut(&str) -> Result<Vec<u8>, Error>,
    ) -> Result<Dict, Error> {
        let morph_text = read("words_morphology")?;
        let mut morph = Vec::new();
        for line in morph_text
            .split(|&b| b == b'\n')
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        {
            if line.is_empty() {
                continue;
            }
            let text = from_cp1251(line);
            let f: Vec<&str> = text.split(':').collect();
            let [e0, e1, e2, e3, e4, e5, a, g, n, _, p] = f.as_slice() else {
                return Err(broken("words_morphology", line));
            };
            let digit = |s: &str| {
                s.parse::<u8>()
                    .map_err(|_| broken("words_morphology", line))
            };
            morph.push(Paradigm {
                endings: [e0, e1, e2, e3, e4, e5].map(|s| s.to_string()),
                animacy: digit(a)?,
                gender: digit(g)?,
                number: digit(n)?,
                pos: digit(p)?,
            });
        }
        let mut table = |name: &'static str| -> Result<Table, Error> {
            Ok(Table {
                name,
                text: read(name)?,
            })
        };
        let nom_s = table("words_nominative_single")?;
        let nom_p = table("words_nominative_plural")?;
        let gen_s = table("words_genitive_single")?;
        let gen_p = table("words_genitive_plural")?;
        let names = [
            table("anthroponyms_masculine_first_names")?,
            table("anthroponyms_feminine_first_names")?,
            table("anthroponyms_nominative")?,
            table("toponyms_nominative")?,
        ];
        let set = |text: Vec<u8>| -> HashSet<String> { text_lines(&text).collect() };
        let uncountable = set(read("words_nouns_uncountable")?);
        let units_special = set(read("words_units_special")?);
        let mut prefixes: Vec<String> = set(read("words_prefixes")?).into_iter().collect();
        prefixes.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
        let mut ordinal = HashMap::new();
        for ln in text_lines(&read("words_presentations_numerals_ordinal")?) {
            let f: Vec<&str> = ln.split(':').collect();
            let [k, m, w, n, p] = f.as_slice() else {
                return Err(broken(
                    "words_presentations_numerals_ordinal",
                    ln.as_bytes(),
                ));
            };
            ordinal
                .entry(k.to_string())
                .or_insert_with(|| [m, w, n, p].map(|s| s.to_string()));
        }
        let mut fractional = HashMap::new();
        for ln in text_lines(&read("words_presentations_numerals_fractional")?) {
            let mut f = ln.split(':');
            let k: usize = f
                .next()
                .and_then(|k| k.parse().ok())
                .ok_or_else(|| broken("words_presentations_numerals_fractional", ln.as_bytes()))?;
            let one = f
                .next()
                .ok_or_else(|| broken("words_presentations_numerals_fractional", ln.as_bytes()))?;
            fractional.insert(k, one.to_string());
        }
        let anthro = crate::names::Anthro::load(read)?;
        let dict = Dict {
            anthro,
            morph,
            nom_s,
            nom_p,
            gen_s,
            gen_p,
            names,
            uncountable,
            units_special,
            prefixes,
            ordinal,
            fractional,
        };
        dict.check()?;
        Ok(dict)
    }

    fn check(&self) -> Result<(), Error> {
        let n = self.morph.len();
        for t in [&self.nom_s, &self.nom_p, &self.gen_s, &self.gen_p] {
            let mut prev: &[u8] = &[];
            for line in t.all_lines() {
                let (_, paradigm, _) = parse_line(t.name, line)?;
                if usize::from(paradigm) >= n {
                    return Err(Error::Dictionary(format!(
                        "{}: a paradigm number out of words_morphology",
                        t.name
                    )));
                }
                if key_of(line) < prev {
                    return Err(Error::Dictionary(format!("{}: lines not sorted", t.name)));
                }
                prev = key_of(line);
            }
        }
        for t in &self.names {
            let mut prev: &[u8] = &[];
            for line in t.all_lines() {
                if key_of(line) < prev {
                    return Err(Error::Dictionary(format!("{}: lines not sorted", t.name)));
                }
                prev = key_of(line);
            }
        }
        Ok(())
    }

    pub fn resident_bytes(&self) -> u64 {
        let tables: usize = [&self.nom_s, &self.nom_p, &self.gen_s, &self.gen_p]
            .into_iter()
            .chain(self.names.iter())
            .map(|t| t.text.capacity())
            .sum();
        let small = self.morph.len() * 160
            + (self.uncountable.len() + self.units_special.len() + self.prefixes.len()) * 64
            + (self.ordinal.len() + self.fractional.len()) * 256
            + self.anthro.resident_bytes();
        u64::try_from(tables + small).unwrap_or(u64::MAX)
    }

    pub fn paradigm(&self, e: &Entry) -> &Paradigm {
        self.morph
            .get(usize::from(e.paradigm))
            .or_else(|| self.morph.first())
            .unwrap_or(&EMPTY)
    }

    pub fn is_name(&self, up: &str) -> bool {
        to_cp1251(up).is_some_and(|k| self.names.iter().any(|t| t.contains(&k)))
    }

    pub(crate) fn first_name(&self, up: &str) -> (bool, bool) {
        let Some(k) = to_cp1251(up) else {
            return (false, false);
        };
        let [m, f, ..] = &self.names;
        (m.contains(&k), f.contains(&k))
    }

    pub fn entries(&self, up: &str) -> Vec<Entry> {
        let direct = self.lookup(up, "");
        if !direct.is_empty() || self.is_genitive(up) {
            return direct;
        }
        for p in &self.prefixes {
            let Some(rest) = up.strip_prefix(p.as_str()) else {
                continue;
            };
            if rest.is_empty() {
                continue;
            }
            let sub = self.lookup(rest, p);
            if sub.is_empty() && self.is_genitive(rest) {
                return Vec::new();
            }
            if !sub.is_empty() {
                return sub;
            }
        }
        Vec::new()
    }

    fn lookup(&self, up: &str, prefix: &str) -> Vec<Entry> {
        let Some(key) = to_cp1251(up) else {
            return Vec::new();
        };
        let mut v = Vec::new();
        for (t, plural) in [(&self.nom_p, true), (&self.nom_s, false)] {
            for line in t.lines(&key) {
                if let Ok((stem, paradigm, plural_at)) = parse_line(t.name, line) {
                    v.push(Entry {
                        stem: format!("{prefix}{stem}"),
                        paradigm,
                        plural_at: if plural { None } else { plural_at },
                        plural,
                        prefix: prefix.to_string(),
                    });
                }
            }
        }
        v
    }

    fn genitive(&self, up: &str) -> Vec<u16> {
        let Some(key) = to_cp1251(up) else {
            return Vec::new();
        };
        [&self.gen_s, &self.gen_p]
            .into_iter()
            .flat_map(|t| {
                t.lines(&key)
                    .into_iter()
                    .filter_map(|l| parse_line(t.name, l).ok().map(|r| r.1))
            })
            .collect()
    }

    pub fn is_genitive(&self, up: &str) -> bool {
        to_cp1251(up).is_some_and(|k| self.gen_s.contains(&k) || self.gen_p.contains(&k))
    }

    pub fn genitive_has(&self, up: &str, pos: &[u8]) -> bool {
        self.genitive(up).iter().any(|p| {
            self.morph
                .get(usize::from(*p))
                .is_some_and(|m| pos.contains(&m.pos))
        })
    }

    pub fn plural_of(&self, e: &Entry) -> Option<Entry> {
        if e.plural {
            return Some(e.clone());
        }
        let line = self.nom_p.line_at(usize::try_from(e.plural_at?).ok()?)?;
        let (stem, paradigm, _) = parse_line(self.nom_p.name, line).ok()?;
        Some(Entry {
            stem: format!("{}{}", e.prefix, stem),
            paradigm,
            plural_at: None,
            plural: true,
            prefix: e.prefix.clone(),
        })
    }
}

static EMPTY: Paradigm = Paradigm {
    endings: [
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    ],
    animacy: 0,
    gender: 0,
    number: 0,
    pos: 0,
};
