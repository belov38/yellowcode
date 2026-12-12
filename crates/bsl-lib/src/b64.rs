use base64::Engine;
use base64::engine::general_purpose::STANDARD;

pub fn base64_string(b: &[u8]) -> String {
    let plain = STANDARD.encode(b);
    let mut out = String::with_capacity(plain.len() + plain.len() / 32);
    let mut n = 0usize;
    for c in plain.chars() {
        if n == 64 {
            out.push_str("\r\n");
            n = 0;
        }
        out.push(c);
        n += 1;
    }
    out
}

pub fn base64_plain(b: &[u8]) -> String {
    STANDARD.encode(b)
}

fn sextet(u: u16) -> Option<u8> {
    match u {
        0x41..=0x5A => Some((u - 0x41) as u8),
        0x61..=0x7A => Some((u - 0x61 + 26) as u8),
        0x30..=0x39 => Some((u - 0x30 + 52) as u8),
        0x2B => Some(62),
        0x2F => Some(63),
        _ => None,
    }
}

fn scan(text: impl IntoIterator<Item = u16>) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut group = [0u8; 4];
    let mut n = 0usize;
    let mut need = 0usize;
    let mut padded = false;
    for u in text {
        if matches!(u, 0x0A | 0x0D) {
            continue;
        }
        if need > 0 {
            if u != 0x3D {
                return None;
            }
            need -= 1;
            if need == 0 {
                let acc = group[..n]
                    .iter()
                    .fold(0u32, |a, &s| (a << 6) | u32::from(s))
                    << (6 * (4 - n));
                out.extend_from_slice(&acc.to_be_bytes()[1..n]);
                n = 0;
                padded = true;
            }
            continue;
        }
        if let Some(v) = sextet(u) {
            if padded {
                return None;
            }
            group[n] = v;
            n += 1;
            if n == 4 {
                let acc = group.iter().fold(0u32, |a, &s| (a << 6) | u32::from(s));
                out.extend_from_slice(&acc.to_be_bytes()[1..]);
                n = 0;
            }
            continue;
        }
        if u == 0x3D && !padded && n >= 2 {
            need = 4 - n - 1;
            if need == 0 {
                let acc = group[..n]
                    .iter()
                    .fold(0u32, |a, &s| (a << 6) | u32::from(s))
                    << 6;
                out.extend_from_slice(&acc.to_be_bytes()[1..n]);
                n = 0;
                padded = true;
            }
            continue;
        }
        if u == 0x3D && padded {
            continue;
        }
        return (n == 0).then_some(out);
    }
    (n == 0 && need == 0).then_some(out)
}

pub fn base64_scan(text: impl IntoIterator<Item = u16>) -> Vec<u8> {
    scan(text).unwrap_or_default()
}

pub fn base64_value_global(s: &[u16]) -> Option<Vec<u8>> {
    scan(s.iter().copied())
}

pub fn base64_value(s: &[u16]) -> Option<Vec<u8>> {
    let mut sym: Vec<u16> = Vec::with_capacity(s.len());
    for &u in s {
        if matches!(u, 0x20 | 0x09 | 0x0A | 0x0D) {
            continue;
        }
        sym.push(u);
    }
    let pad = sym.iter().rev().take_while(|&&u| u == 0x3D).count();
    let body = &sym[..sym.len() - pad];
    if pad > 2 || body.iter().any(|&u| sextet(u).is_none()) {
        return Some(Vec::new());
    }
    if !sym.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for chunk in body.chunks(4) {
        let mut acc = 0u32;
        for &u in chunk {
            acc = (acc << 6) | u32::from(sextet(u).unwrap_or(0));
        }
        acc <<= 6 * (4 - chunk.len()) as u32;
        let bytes = acc.to_be_bytes();
        let n = chunk.len() * 6 / 8;
        out.extend_from_slice(&bytes[1..1 + n]);
    }
    Some(out)
}
