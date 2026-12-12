use crate::Fail;
use crate::xml::esc;

const BOM: &[u8] = b"\xef\xbb\xbf";

fn with_bom(bytes: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(bytes.len() + 3);
    if !bytes.starts_with(BOM) {
        b.extend_from_slice(BOM);
    }
    b.extend_from_slice(bytes);
    b
}

pub(crate) fn page(bytes: &[u8]) -> Result<Vec<u8>, Fail> {
    std::str::from_utf8(bytes).map_err(|_| Fail::rule("page: not UTF-8"))?;
    let b = with_bom(bytes);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    Ok(out)
}

pub(crate) fn text_template(bytes: &[u8]) -> Result<Vec<u8>, Fail> {
    std::str::from_utf8(bytes).map_err(|_| Fail::rule("text template: not UTF-8"))?;
    Ok(with_bom(bytes))
}

pub(crate) fn pages_xml(langs: &[String]) -> Vec<u8> {
    let mut s = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Help xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">\r\n",
    );
    for l in langs {
        s.push_str(&format!("\t<Page>{}</Page>\r\n", esc(l)));
    }
    s.push_str("</Help>");
    s.into_bytes()
}

pub(crate) fn picture_xml(file: &str, pixel: Option<(String, String)>) -> Vec<u8> {
    let mut s = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<ExtPicture xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">\r\n\t<Picture>\r\n",
    );
    s.push_str(&format!("\t\t<xr:Abs>{}</xr:Abs>\r\n", esc(file)));
    match pixel {
        Some((x, y)) => {
            s.push_str("\t\t<xr:LoadTransparent>true</xr:LoadTransparent>\r\n");
            s.push_str(&format!(
                "\t\t<xr:TransparentPixel x=\"{}\" y=\"{}\"/>\r\n",
                crate::xml::esc_attr(&x),
                crate::xml::esc_attr(&y)
            ));
        }
        None => s.push_str("\t\t<xr:LoadTransparent>false</xr:LoadTransparent>\r\n"),
    }
    s.push_str("\t</Picture>\r\n</ExtPicture>");
    s.into_bytes()
}

pub(crate) fn transparent_pixel(mdo: &[u8]) -> Result<Option<(String, String)>, Fail> {
    let text = std::str::from_utf8(mdo).map_err(|_| Fail::rule("picture: not UTF-8"))?;
    let text = text.trim_start_matches('\u{feff}');
    crate::depth_within(text, crate::MAX_DEPTH).map_err(Fail)?;
    let doc = roxmltree::Document::parse(text).map_err(|e| Fail(format!("picture: {e}")))?;
    let Some(px) = doc
        .root_element()
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "transparentPixel")
    else {
        return Ok(None);
    };
    let mut xy = (None, None);
    for c in px.children().filter(|c| c.is_element()) {
        let v = c
            .text()
            .unwrap_or_default()
            .trim()
            .parse::<u32>()
            .map_err(|_| Fail::rule("picture: transparent pixel"))?
            .to_string();
        match c.tag_name().name() {
            "x" => xy.0 = Some(v),
            "y" => xy.1 = Some(v),
            _ => return Err(Fail::rule("picture: transparent pixel")),
        }
    }
    Ok(Some((
        xy.0.unwrap_or_else(|| "0".into()),
        xy.1.unwrap_or_else(|| "0".into()),
    )))
}

pub(crate) fn htmldoc_langs(bytes: &[u8]) -> Result<Vec<String>, Fail> {
    let text = std::str::from_utf8(bytes).map_err(|_| Fail::rule("htmldoc: not UTF-8"))?;
    let text = text.trim_start_matches('\u{feff}');
    crate::depth_within(text, crate::MAX_DEPTH).map_err(Fail)?;
    let doc = roxmltree::Document::parse(text).map_err(|e| Fail(format!("htmldoc: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "HtmlDocument" {
        return Err(Fail::rule("htmldoc root"));
    }
    let mut langs = Vec::new();
    for c in root.children().filter(|c| c.is_element()) {
        if c.tag_name().name() != "pages"
            || c.children().any(|z| z.is_element())
            || c.attributes().any(|a| a.name() != "lang")
        {
            return Err(Fail::rule("htmldoc shape"));
        }
        langs.push(c.attribute("lang").unwrap_or_default().to_string());
    }
    langs.sort();
    Ok(langs)
}

fn is_b64_line(l: &str) -> bool {
    !l.is_empty()
        && l.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
}

fn element_name(tag: &str) -> &str {
    let t = tag.trim_start_matches('<');
    &t[..t
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(t.len())]
}

fn is_base64(seg: &str) -> bool {
    let ls: Vec<&str> = seg.split("\r\n").collect();
    ls.len() > 1
        && ls.iter().all(|l| is_b64_line(l))
        && ls[..ls.len() - 1].iter().all(|l| l.len() == ls[0].len())
}

const CURRENT_CONFIG: &str = "=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">";

pub(crate) fn xml_template(bytes: &[u8]) -> Result<Vec<u8>, Fail> {
    let text = std::str::from_utf8(bytes).map_err(|_| Fail::rule("template: not UTF-8"))?;
    let text = text.trim_start_matches('\u{feff}');
    crate::depth_within(text, crate::MAX_DEPTH).map_err(Fail)?;
    if text.contains("<![CDATA[") || text.contains("<!--") {
        return Err(Fail::rule("template: CDATA or comment"));
    }
    let doc = roxmltree::Document::parse(text).map_err(|e| Fail(format!("template: {e}")))?;
    if doc.descendants().any(|n| n.is_pi()) {
        return Err(Fail::rule("template: processing instruction"));
    }
    if !text.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n") {
        return Err(Fail::rule("template: declaration or line breaks"));
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if rest.starts_with('<') {
            let mut quote = None;
            let mut end = None;
            for (i, ch) in rest.char_indices() {
                match (quote, ch) {
                    (None, '"' | '\'') => quote = Some(ch),
                    (Some(q), c) if c == q => quote = None,
                    (None, '>') => {
                        end = Some(i);
                        break;
                    }
                    _ => {}
                }
            }
            let end = end.ok_or_else(|| Fail::rule("template markup"))?;
            out.push_str(&rest[..=end]);
            rest = &rest[end + 1..];
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            let seg = &rest[..end];
            let last = out.rfind('<').map(|i| &out[i..]).unwrap_or_default();
            let leaf = !last.starts_with("</")
                && !last.starts_with("<?")
                && !last.ends_with("/>")
                && rest[end..].starts_with("</");
            if !leaf {
                if !seg
                    .bytes()
                    .all(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
                {
                    return Err(Fail::rule("template: text between elements"));
                }
                out.push_str(seg);
            } else if element_name(last) == "picture" && is_base64(seg) {
                out.push_str(seg);
            } else {
                let seg = seg.replace("\r\n", "\n");
                let renamed = last
                    .strip_prefix("<v8:TypeSet xmlns:")
                    .and_then(|t| t.strip_suffix(CURRENT_CONFIG))
                    .filter(|p| !p.contains(['"', ' ', '>']))
                    .filter(|p| seg == format!("{p}:AnyRef"))
                    .map(|p| format!("{p}:AnyIBRef"));
                if renamed.is_none() && seg.ends_with(":AnyRef") {
                    return Err(Fail::rule("template: AnyRef in another shape"));
                }
                out.push_str(renamed.as_deref().unwrap_or(&seg));
            }
            rest = &rest[end..];
        }
    }
    let body = out.trim_end_matches(['\r', '\n']);
    Ok(with_bom(body.as_bytes()))
}
