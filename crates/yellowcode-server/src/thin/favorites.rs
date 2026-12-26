pub(super) const OBJECT_KEY: &str = "Общее/ИзбранноеРаботыПользователя";
const TYPE: &str = "15e5af96-d31c-4d43-a51e-01b71dc71b50";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Favorite {
    pub url: String,
    pub pres: String,
    pub darling: bool,
}

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '"' {
            out.push_str("\"\"");
        } else if c == '\n' {
            out.push_str("\r\n");
        } else if u32::from(c) > 0xFFFF {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\"\\{u:04x}"));
            }
        } else {
            out.push(c);
        }
    }
    out.push('"');
    out
}

pub(super) fn stored_text(items: &[Favorite]) -> String {
    let n = items.len();
    let mut out = format!("{{\"#\",{TYPE},\r\n{{{n}");
    for i in items {
        out.push(',');
        out.push_str(&quoted(&i.url));
    }
    out.push_str(&format!(",0,{n}"));
    for i in items {
        out.push_str(&format!(
            ",{},{},{}",
            quoted(&i.url),
            quoted(&i.pres),
            u8::from(i.darling)
        ));
    }
    out.push_str("}\r\n}");
    out
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unread;

pub(super) fn parse_stored(text: &str) -> Result<Vec<Favorite>, Unread> {
    let mut r = Reader {
        units: text.trim_start_matches('\u{feff}').encode_utf16().collect(),
        at: 0,
    };
    r.blanks();
    if r.at == r.units.len() {
        return Ok(Vec::new());
    }
    r.sign(b'{').ok_or(Unread)?;
    match r.string().ok_or(Unread)?.as_str() {
        "U" => r.sign(b'}').map(|()| Vec::new()).ok_or(Unread),
        "#" => {
            r.sign(b',').ok_or(Unread)?;
            let ty = r.word().ok_or(Unread)?;
            if ty.eq_ignore_ascii_case(TYPE) {
                r.favorites().ok_or(Unread)
            } else {
                let whole = brace::Guid::parse(&ty).is_some();
                whole.then(Vec::new).ok_or(Unread)
            }
        }
        _ => Err(Unread),
    }
}

struct Reader {
    units: Vec<u16>,
    at: usize,
}

impl Reader {
    fn favorites(&mut self) -> Option<Vec<Favorite>> {
        self.sign(b',')?;
        self.sign(b'{')?;
        let mut items: Vec<Favorite> = Vec::new();
        for _ in 0..self.number()? {
            self.sign(b',')?;
            items.push(Favorite {
                url: self.string()?,
                pres: String::new(),
                darling: false,
            });
        }
        if self.sign(b',').is_none() {
            self.sign(b'}')?;
            return Some(items);
        }
        self.number()?;
        self.sign(b',')?;
        for _ in 0..self.number()? {
            self.sign(b',')?;
            let url = self.string()?;
            self.sign(b',')?;
            let pres = self.string()?;
            self.sign(b',')?;
            let item = Favorite {
                darling: self.number()? != 0,
                url,
                pres,
            };
            match items.iter_mut().rev().find(|i| i.url == item.url) {
                Some(kept) => *kept = item,
                None => items.push(item),
            }
        }
        Some(items)
    }

    fn blanks(&mut self) {
        while matches!(self.units.get(self.at), Some(9 | 10 | 13 | 32)) {
            self.at += 1;
        }
    }

    fn sign(&mut self, c: u8) -> Option<()> {
        self.blanks();
        (self.units.get(self.at) == Some(&u16::from(c))).then(|| self.at += 1)
    }

    fn word(&mut self) -> Option<String> {
        self.blanks();
        let rest = self.units.get(self.at..)?;
        let end = |u: &u16| b",{}\"".iter().any(|c| u16::from(*c) == *u);
        let n = rest.iter().position(end)?;
        let word = String::from_utf16(rest.get(..n)?).ok()?;
        self.at += n;
        Some(word.trim().to_string())
    }

    fn number(&mut self) -> Option<usize> {
        self.word()?.parse().ok()
    }

    fn string(&mut self) -> Option<String> {
        const QUOTE: u16 = b'"' as u16;
        self.sign(b'"')?;
        let mut out = Vec::new();
        loop {
            let u = *self.units.get(self.at)?;
            self.at += 1;
            if u != QUOTE {
                out.push(u);
                continue;
            }
            match self.units.get(self.at) {
                Some(&QUOTE) => {
                    out.push(QUOTE);
                    self.at += 1;
                }
                Some(&b) if b == u16::from(b'\\') => {
                    let hex = self.units.get(self.at + 1..self.at + 5)?;
                    let hex = String::from_utf16(hex).ok()?;
                    out.push(u16::from_str_radix(&hex, 16).ok()?);
                    self.at += 5;
                }
                _ => return String::from_utf16(&out).ok(),
            }
        }
    }
}

pub(super) fn parse_posted(body: &[u8]) -> Vec<Favorite> {
    let text = String::from_utf8_lossy(body);
    let mut out = Vec::new();
    for chunk in text.split("<item").skip(1) {
        if !chunk.starts_with('>') && !chunk.starts_with(' ') {
            continue;
        }
        let Some((_, inner)) = chunk.split_once('>') else {
            continue;
        };
        let Some(inner) = inner.split("</item>").next() else {
            continue;
        };
        let field = |name: &str| {
            super::xml_tag_text(inner, name)
                .map(super::unescape_xml)
                .unwrap_or_default()
        };
        let url = field("url").trim().to_string();
        if url.is_empty() {
            continue;
        }
        out.push(Favorite {
            url,
            pres: field("pres"),
            darling: field("darling").trim() == "true",
        });
    }
    out
}

pub(super) fn answer(items: &[Favorite]) -> String {
    let mut out = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for i in items {
        out.push_str("<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\"><url>");
        out.push_str(&super::esc(&i.url));
        out.push_str("</url>");
        if !i.pres.is_empty() {
            out.push_str("<pres>");
            out.push_str(&super::esc(&i.pres));
            out.push_str("</pres>");
        }
        if i.darling {
            out.push_str("<darling>true</darling>");
        }
        out.push_str("</item>");
    }
    out.push_str("</response>");
    out
}
