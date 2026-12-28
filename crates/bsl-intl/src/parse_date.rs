use crate::calendar::date_from_digits;
use crate::error::LibError;
use crate::locale::Locale;
use crate::parse::is_space;
use crate::present::full_year;
use bsl_prim::BslDate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Field(char),
    Half,
    Space,
    Literal(char),
}

fn parts(loc: &Locale) -> Option<Vec<Part>> {
    let d = loc.data();
    let pattern = d
        .date_time
        .replace("{1}", &full_year(&d.date_patterns[3]))
        .replace("{0}", &d.time_patterns[2]);
    let mut out: Vec<Part> = Vec::new();
    let mut quoted = false;
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                out.push(Part::Literal('\''));
            } else {
                quoted = !quoted;
            }
            continue;
        }
        if quoted || !c.is_ascii_alphabetic() {
            if c.is_whitespace() {
                if out.last() != Some(&Part::Space) {
                    out.push(Part::Space);
                }
            } else {
                out.push(Part::Literal(c));
            }
            continue;
        }
        let mut count = 1;
        while chars.peek() == Some(&c) {
            chars.next();
            count += 1;
        }
        out.push(match c {
            'a' => Part::Half,
            'M' | 'L' if count > 2 => return None,
            'y' | 'M' | 'd' | 'H' | 'h' | 'm' | 's' => Part::Field(c),
            'L' => Part::Field('M'),
            _ => return None,
        });
    }
    Some(out)
}

fn pattern_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}'
    )
}

fn digit(c: char) -> Option<u32> {
    const ZEROS: [u32; 12] = [
        0x30, 0x660, 0x6F0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xE50, 0xED0, 0xF20, 0x17E0, 0xFF10,
    ];
    let u = u32::from(c);
    ZEROS
        .iter()
        .find_map(|z| u.checked_sub(*z).filter(|d| *d < 10))
}

fn day_number(y: i64, m: i64, d: i64, gregorian: bool) -> i64 {
    let a = (14 - m) / 12;
    let (yy, mm) = (y + 4800 - a, m + 12 * a - 3);
    let days = d + (153 * mm + 2) / 5 + 365 * yy + yy.div_euclid(4);
    if gregorian {
        days - yy.div_euclid(100) + yy.div_euclid(400) - 32_045
    } else {
        days - 32_083
    }
}

const CUTOVER: i64 = 2_299_161;

fn from_day_number(j: i64) -> (i64, i64, i64) {
    let (b, c) = if j >= CUTOVER {
        let a = j + 32_044;
        let b = (4 * a + 3).div_euclid(146_097);
        (b, a - (146_097 * b).div_euclid(4))
    } else {
        (0, j + 32_082)
    };
    let d = (4 * c + 3).div_euclid(1461);
    let e = c - (1461 * d).div_euclid(4);
    let m = (5 * e + 2) / 153;
    (
        100 * b + d - 4800 + m / 10,
        m + 3 - 12 * (m / 10),
        e - (153 * m + 2) / 5 + 1,
    )
}

fn by_locale(text: &[char], loc: &Locale) -> Option<BslDate> {
    let mut at = 0;
    let (mut y, mut mo, mut d, mut h, mut mi, mut s) = (1i64, 1i64, 1i64, 0i64, 0i64, 0i64);
    for part in parts(loc)? {
        match part {
            Part::Space => {
                let from = at;
                while text.get(at).is_some_and(|c| c.is_whitespace()) {
                    at += 1;
                }
                if at == from {
                    return None;
                }
            }
            Part::Literal(c) => {
                if text.get(at) != Some(&c) {
                    return None;
                }
                at += 1;
            }
            Part::Half => {
                let rest: String = text.iter().skip(at).collect();
                let rest = rest.to_lowercase();
                let half = loc
                    .data()
                    .am_pm
                    .iter()
                    .position(|t| rest.starts_with(&t.to_lowercase()))?;
                at += loc.data().am_pm[half].chars().count();
                h += 12 * i64::try_from(half).ok()?;
            }
            Part::Field(f) => {
                while text.get(at).copied().is_some_and(pattern_space) {
                    at += 1;
                }
                let minus = text.get(at) == Some(&'-');
                at += usize::from(minus);
                let from = at;
                let mut v = 0i64;
                while let Some(x) = text.get(at).and_then(|c| digit(*c)) {
                    v = (v * 10 + i64::from(x)).min(1_000_000_000_000);
                    at += 1;
                }
                if at == from {
                    return None;
                }
                let v = if minus { -v } else { v };
                match f {
                    'y' => y = v,
                    'M' => mo = v,
                    'd' => d = v,
                    'h' => h = if v == 12 { 0 } else { v },
                    'H' => h = v,
                    'm' => mi = v,
                    _ => s = v,
                }
            }
        }
    }
    if text.iter().skip(at).any(|c| !c.is_whitespace()) {
        return None;
    }
    let ms = ((h * 60 + mi) * 60 + s).wrapping_mul(1000);
    let ms = (ms + (1 << 31)).rem_euclid(1 << 32) - (1 << 31);
    let seconds = ms.div_euclid(1000);
    y += (mo - 1).div_euclid(12);
    mo = (mo - 1).rem_euclid(12) + 1;
    let mut day = day_number(y, mo, 1, true) + d - 1;
    if y < 1582 || day < CUTOVER {
        day = day_number(y, mo, 1, false) + d - 1;
    }
    day += seconds.div_euclid(86_400);
    let left = seconds.rem_euclid(86_400);
    let (mut y, mo, d) = from_day_number(day);
    if y < 1 {
        y = 1 - y;
    }
    let part = |v: i64| u32::try_from(v).ok();
    Some(
        (|| {
            BslDate::from_parts(
                part(y)?,
                part(mo)?,
                part(d)?,
                part(left / 3600)?,
                part(left / 60 % 60)?,
                part(left % 60)?,
            )
        })()
        .unwrap_or(BslDate::EMPTY),
    )
}

pub fn date_from_string(s: &[u16], loc: Option<&Locale>) -> Result<BslDate, LibError> {
    if let (Some(loc), Ok(text)) = (loc, String::from_utf16(s)) {
        let text: Vec<char> = text.chars().collect();
        if let Some(d) = by_locale(&text, loc) {
            return Ok(d);
        }
    }
    let start = s.iter().position(|&u| !is_space(u)).unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|&u| !is_space(u))
        .map_or(start, |p| p + 1);
    date_from_digits(s.get(start..end).unwrap_or_default())
}
