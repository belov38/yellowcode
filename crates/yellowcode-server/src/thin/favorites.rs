pub(super) const OBJECT_KEY: &str = "Общее/ИзбранноеРаботыПользователя";
const TYPE: &str = "15e5af96-d31c-4d43-a51e-01b71dc71b50";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Favorite {
    pub url: String,
    pub pres: String,
    pub darling: bool,
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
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

pub(super) fn parse_stored(text: &str) -> Option<Vec<Favorite>> {
    let root = brace::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let [hash, ty, body] = root.as_list()? else {
        return None;
    };
    if hash.text()? != "#" || !ty.text()?.eq_ignore_ascii_case(TYPE) {
        return None;
    }
    let body = body.as_list()?;
    let n: usize = body.first()?.as_atom()?.parse().ok()?;
    let urls: Vec<&str> = body
        .get(1..=n)?
        .iter()
        .map(|u| u.text())
        .collect::<Option<_>>()?;
    let rest = body.get(n + 1..)?;
    let mut triples: Vec<(&str, &str, bool)> = Vec::new();
    if !rest.is_empty() {
        let [version, m, tail @ ..] = rest else {
            return None;
        };
        if version.as_atom()? != "0" {
            return None;
        }
        let m: usize = m.as_atom()?.parse().ok()?;
        if tail.len() != m * 3 {
            return None;
        }
        for t in tail.chunks(3) {
            let [url, pres, flag] = t else {
                return None;
            };
            let darling = match flag.as_atom()? {
                "0" => false,
                "1" => true,
                _ => return None,
            };
            triples.push((url.text()?, pres.text()?, darling));
        }
    }
    Some(
        urls.into_iter()
            .map(|u| {
                let (pres, darling) = triples
                    .iter()
                    .find(|(tu, _, _)| *tu == u)
                    .map_or(("", false), |(_, p, d)| (*p, *d));
                Favorite {
                    url: u.to_string(),
                    pres: pres.to_string(),
                    darling,
                }
            })
            .collect(),
    )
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
                .map(|s| super::unescape_xml(s.trim()))
                .unwrap_or_default()
        };
        let url = field("url");
        if url.is_empty() {
            continue;
        }
        out.push(Favorite {
            url,
            pres: field("pres"),
            darling: field("darling") == "true",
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
