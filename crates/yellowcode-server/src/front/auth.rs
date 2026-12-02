#[derive(Debug, PartialEq, Eq)]
pub enum Basic {
    Absent,
    Malformed,
    Given(String, String),
}

pub fn basic(headers: &[(String, String)]) -> Basic {
    let Some(value) = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("Authorization"))
        .map(|(_, value)| value.as_str())
    else {
        return Basic::Absent;
    };
    let Some((scheme, token)) = value.split_once(' ') else {
        return Basic::Malformed;
    };
    if !scheme.eq_ignore_ascii_case("Basic") || token.is_empty() {
        return Basic::Malformed;
    }
    let Some(bytes) = decode(token) else {
        return Basic::Malformed;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Basic::Malformed;
    };
    match text.split_once(':') {
        Some((name, password)) => Basic::Given(name.to_owned(), password.to_owned()),
        None => Basic::Malformed,
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn value(byte: u8) -> Option<u32> {
    ALPHABET
        .iter()
        .position(|&b| b == byte)
        .and_then(|n| u32::try_from(n).ok())
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let quads = bytes.chunks(4).count();
    for (n, quad) in bytes.chunks(4).enumerate() {
        let pad = quad.iter().rev().take_while(|&&b| b == b'=').count();
        if pad > 2 || (pad > 0 && n + 1 != quads) {
            return None;
        }
        let mut word = 0u32;
        for &b in quad.get(..4 - pad)? {
            word = (word << 6) | value(b)?;
        }
        word <<= 6 * pad as u32;
        let [_, a, b, c] = word.to_be_bytes();
        out.extend_from_slice([a, b, c].get(..3 - pad)?);
    }
    Some(out)
}

pub fn encode_unpadded(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut word = 0u32;
        for (i, &b) in chunk.iter().enumerate() {
            word |= u32::from(b) << (16 - 8 * i);
        }
        for i in 0..=chunk.len() {
            let index = (word >> (18 - 6 * i)) & 63;
            if let Some(&c) = ALPHABET.get(index as usize) {
                out.push(char::from(c));
            }
        }
    }
    out
}

pub fn decode_unpadded(text: &str) -> Option<Vec<u8>> {
    if text.contains('=') {
        return None;
    }
    let mut padded = text.to_owned();
    match text.len() % 4 {
        0 => {}
        2 => padded.push_str("=="),
        3 => padded.push('='),
        _ => return None,
    }
    decode(&padded)
}
