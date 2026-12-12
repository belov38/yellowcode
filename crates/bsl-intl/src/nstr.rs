pub fn nstr(s: &[u16], lang: Option<&[u16]>, default_lang: &str) -> String {
    let text: Vec<char> = String::from_utf16_lossy(s).chars().collect();
    let want = match lang {
        Some(l) => String::from_utf16_lossy(l),
        None => default_lang.to_string(),
    }
    .trim()
    .to_lowercase();
    let Some(pairs) = pairs(&text) else {
        return String::new();
    };
    pairs
        .into_iter()
        .find(|(code, _)| code.trim().to_lowercase() == want)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

fn pairs(text: &[char]) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        while i < text.len() && text[i].is_whitespace() {
            i += 1;
        }
        if i >= text.len() {
            break;
        }
        let code_start = i;
        while i < text.len() && text[i] != '=' {
            i += 1;
        }
        if i >= text.len() || text[code_start..i].contains(&';') {
            return None;
        }
        let code: String = text[code_start..i].iter().collect();
        i += 1;
        while i < text.len() && text[i].is_whitespace() {
            i += 1;
        }
        let value = match text.get(i) {
            Some(&quote) if matches!(quote, '\'' | '"') => {
                i += 1;
                let mut value = String::new();
                let mut closed = false;
                while i < text.len() {
                    if text[i] == quote {
                        if text.get(i + 1) == Some(&quote) {
                            value.push(quote);
                            i += 2;
                            continue;
                        }
                        closed = true;
                        i += 1;
                        break;
                    }
                    value.push(text[i]);
                    i += 1;
                }
                if !closed {
                    return None;
                }
                while i < text.len() && text[i].is_whitespace() {
                    i += 1;
                }
                if i < text.len() && text[i] != ';' {
                    return None;
                }
                value
            }
            _ => {
                let start = i;
                while i < text.len() && text[i] != ';' {
                    i += 1;
                }
                let value: String = text[start..i].iter().collect();
                let value = value.trim();
                if value.chars().any(char::is_whitespace) {
                    return None;
                }
                value.to_string()
            }
        };
        out.push((code, value));
        while i < text.len() && text[i] == ';' {
            i += 1;
        }
    }
    Some(out)
}
