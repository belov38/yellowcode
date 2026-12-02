use crate::service::wire::Unimplemented;

pub fn decode_path(raw: &str) -> Result<String, Unimplemented> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'%' {
            let pair = bytes
                .get(i + 1..i + 3)
                .and_then(|pair| Some((hex(*pair.first()?)?, hex(*pair.get(1)?)?)))
                .ok_or(Unimplemented("an invalid percent escape in the path"))?;
            out.push((pair.0 << 4) | pair.1);
            i += 3;
        } else {
            out.push(byte);
            i += 1;
        }
    }
    let path =
        String::from_utf8(out).map_err(|_| Unimplemented("a decoded path that is not UTF-8"))?;
    if path.chars().any(char::is_control) {
        return Err(Unimplemented("a control character in the decoded path"));
    }
    Ok(path)
}

pub fn query(raw: &str) -> Result<Vec<(String, String)>, Unimplemented> {
    let mut out = Vec::new();
    for part in raw.split('&').filter(|part| !part.is_empty()) {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        let value = if value == "%" {
            String::new()
        } else {
            decode_query(value)?
        };
        out.push((decode_query(key)?, value));
    }
    Ok(first_of_each(unique_case(out)?))
}

fn decode_query(raw: &str) -> Result<String, Unimplemented> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte != b'%' {
            out.push(byte);
            i += 1;
            continue;
        }
        let (Some(&high), Some(&low)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
            return Err(Unimplemented("an incomplete percent escape in the query"));
        };
        match (hex(high), hex(low)) {
            (Some(high), Some(low)) => out.push((high << 4) | low),
            (None, None) => out.extend_from_slice(&[byte, high, low]),
            _ => {
                return Err(Unimplemented(
                    "a percent escape with one hex digit in the query",
                ));
            }
        }
        i += 3;
    }
    String::from_utf8(out).map_err(|_| Unimplemented("a decoded query parameter that is not UTF-8"))
}

fn unique_case(pairs: Vec<(String, String)>) -> Result<Vec<(String, String)>, Unimplemented> {
    for (n, (key, _)) in pairs.iter().enumerate() {
        let folded = key.to_lowercase();
        if pairs
            .iter()
            .take(n)
            .any(|(seen, _)| !seen.eq_ignore_ascii_case(key) && seen.to_lowercase() == folded)
        {
            return Err(Unimplemented(
                "query keys that differ in the case of a non-ASCII letter",
            ));
        }
    }
    Ok(pairs)
}

fn hex(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

pub fn first_of_each(pairs: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    for (name, value) in pairs {
        if !out.iter().any(|(seen, _)| seen.eq_ignore_ascii_case(&name)) {
            out.push((name, value));
        }
    }
    out
}

pub fn headers(sent: &[(String, String)], peer: &str) -> Vec<(String, String)> {
    let mut out = first_of_each(sent.to_vec());
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("X-Forwarded-For"))
    {
        out.push(("X-Forwarded-For".to_owned(), peer.to_owned()));
    }
    out
}

pub fn encode_segment(root: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for byte in root.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub fn origin(headers: &[(String, String)], port: u16) -> Result<String, Unimplemented> {
    let find = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    };
    let host = match find("X-Forwarded-Host") {
        Some(host) => host.to_owned(),
        None => {
            let host = find("Host").ok_or(Unimplemented("a request without Host"))?;
            strip_port(host).to_owned()
        }
    };
    if host.is_empty() {
        return Err(Unimplemented("an empty host in BaseURL"));
    }
    let scheme = find("X-Forwarded-Proto").unwrap_or("http");
    let port = find("X-Forwarded-Port")
        .map(str::to_owned)
        .unwrap_or_else(|| port.to_string());
    Ok(format!("{scheme}://{host}:{port}"))
}

fn strip_port(host: &str) -> &str {
    if let Some(end) = host.strip_prefix('[').and_then(|h| h.find(']')) {
        return host.get(..end + 2).unwrap_or(host);
    }
    match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}
