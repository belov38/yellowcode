const DBL_DIG: i32 = 15;
const UPPER: f64 = 1e9;
const LOWER: f64 = 1e-5;
const MAX_FRAC: i32 = 20;

pub fn format_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if n == 0.0 {
        return "0".into();
    }
    if n > f64::from(i32::MIN) && n < f64::from(i32::MAX) && n == n.trunc() {
        return format!("{}", n as i64);
    }
    let abs = n.abs();
    let mut work = if abs > UPPER || abs < LOWER {
        let s = format!("{:.*e}", (DBL_DIG - 1) as usize, n);
        let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let (sign, digits) = match exp.strip_prefix('-') {
            Some(d) => ('-', d),
            None => ('+', exp),
        };
        format!("{mantissa}e{sign}{digits:0>2}")
    } else {
        let integer_place = abs.log10() as i32;
        let fraction_place = if integer_place > 0 {
            DBL_DIG - integer_place - 1
        } else {
            DBL_DIG - integer_place
        };
        format!("{:.*}", fraction_place.max(0) as usize, n)
    };
    let end = work.find('e').unwrap_or(work.len());
    let (body, tail) = work.split_at(end);
    if body.contains('.') {
        let kept = body.trim_end_matches('0');
        let kept = kept.strip_suffix('.').unwrap_or(kept);
        work = format!("{kept}{tail}");
    }
    work
}

fn pow10(e: i32) -> f64 {
    const EXACT: [f64; 23] = [
        1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16,
        1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
    ];
    match usize::try_from(e) {
        Ok(i) if i < EXACT.len() => EXACT[i],
        _ => 10f64.powf(f64::from(e)),
    }
}

fn digits(bytes: &[u8], at: &mut usize) -> Option<f64> {
    let digit = |b: Option<&u8>| b.is_some_and(u8::is_ascii_digit);
    let mut ret = 0.0f64;
    let mut ok = false;
    while digit(bytes.get(*at)) {
        ret = ret * 10.0 + f64::from(bytes[*at] - b'0');
        ok = true;
        *at += 1;
    }
    if bytes.get(*at) == Some(&b'.') {
        *at += 1;
        if !ok && !digit(bytes.get(*at)) {
            return None;
        }
        let mut frac = 0i32;
        while bytes.get(*at) == Some(&b'0') {
            frac = frac.saturating_add(1);
            *at += 1;
        }
        let max = frac.saturating_add(MAX_FRAC);
        let mut fraction = 0.0f64;
        while digit(bytes.get(*at)) && frac < max {
            fraction = fraction * 10.0 + f64::from(bytes[*at] - b'0');
            frac += 1;
            *at += 1;
        }
        fraction /= pow10(frac);
        ret += fraction;
        while digit(bytes.get(*at)) {
            *at += 1;
        }
    } else if !ok {
        return None;
    }
    if matches!(bytes.get(*at), Some(b'e' | b'E')) {
        *at += 1;
        let negative = match bytes.get(*at) {
            Some(b'-') => {
                *at += 1;
                true
            }
            Some(b'+') => {
                *at += 1;
                false
            }
            _ => false,
        };
        let mut exponent = 0i32;
        while digit(bytes.get(*at)) {
            if exponent < 1_000_000 {
                exponent = exponent * 10 + i32::from(bytes[*at] - b'0');
            }
            *at += 1;
        }
        ret *= pow10(if negative { -exponent } else { exponent });
    }
    Some(ret)
}

fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

pub fn parse_number(s: &str) -> f64 {
    let bytes = s.as_bytes();
    let mut at = 0;
    while bytes.get(at).copied().is_some_and(is_blank) {
        at += 1;
    }
    let negative = bytes.get(at) == Some(&b'-');
    if negative {
        at += 1;
    }
    if !matches!(bytes.get(at), Some(b'.' | b'0'..=b'9')) {
        return f64::NAN;
    }
    let Some(value) = digits(bytes, &mut at) else {
        return f64::NAN;
    };
    while bytes.get(at).copied().is_some_and(is_blank) {
        at += 1;
    }
    if at != bytes.len() {
        return f64::NAN;
    }
    if negative { -value } else { value }
}

pub(super) fn lex_number(text: &str, at: &mut usize) -> Option<f64> {
    digits(text.as_bytes(), at)
}
