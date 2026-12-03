use super::model::{Refusal, flag};
use super::wire::esc;
use md_model::{Configuration, MdKind};

pub struct Picture {
    pub id: String,
    pub name: String,
    pub png: Vec<u8>,
    width: u32,
    height: u32,
    choice: bool,
    appearance: bool,
}

fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") || data.get(12..16) != Some(b"IHDR") {
        return None;
    }
    let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

pub fn pictures(c: &Configuration) -> Result<Vec<Picture>, Refusal> {
    let mut out = Vec::new();
    for o in c.of_kind(MdKind::CommonPicture) {
        let Some(p) = o.parts.picture.as_ref() else {
            return Err(Refusal(format!(
                "the common picture {} without its file",
                o.name
            )));
        };
        if p.ext != "png" || p.load_transparent || p.transparent_pixel.is_some() {
            return Err(Refusal(format!(
                "the common picture {} of the form {} (transparent: {})",
                o.name, p.ext, p.load_transparent
            )));
        }
        let (width, height) = png_size(&p.data)
            .ok_or_else(|| Refusal(format!("the common picture {} without its size", o.name)))?;
        out.push(Picture {
            id: o.id.to_string(),
            name: o.name.clone(),
            png: p.data.clone(),
            width,
            height,
            choice: flag(o, "AvailabilityForChoice"),
            appearance: flag(o, "AvailabilityForAppearance"),
        });
    }
    Ok(out)
}

fn bool_text(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

pub fn info_xml(pictures: &[Picture]) -> String {
    let mut items = String::new();
    let mut manifests = String::new();
    for p in pictures {
        let name = esc(&p.name);
        items.push_str(&format!(
            "<item codeInt=\"{name}\" codeRus=\"{name}\" mdPic=\"true\" availabilityForChoice=\"{}\" \
availabilityForAppearance=\"{}\"><descr>{name}</descr><id>0:{}</id></item>",
            bool_text(p.choice),
            bool_text(p.appearance),
            p.id
        ));
        manifests.push_str(&format!(
            "<manifest><pic xmlns:d3p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d3p1:{name}\"/>\
<extended>false</extended><item scale=\"LowDPI\" width=\"{w}\" height=\"{h}\" glyphWidth=\"{w}\" glyphHeight=\"{h}\"/></manifest>",
            w = p.width,
            h = p.height
        ));
    }
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{items}{manifests}</request>"
    )
}

fn base64_lines(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut flat = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) + (u32::from(b[1]) << 8) + u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                let at = (n >> (18 - 6 * i)) & 63;
                flat.push(char::from(
                    ALPHABET.get(at as usize).copied().unwrap_or(b'A'),
                ));
            } else {
                flat.push('=');
            }
        }
    }
    let mut out = String::with_capacity(flat.len() + flat.len() / 32);
    for (n, c) in flat.chars().enumerate() {
        if n > 0 && n % 64 == 0 {
            out.push_str("\r\n");
        }
        out.push(c);
    }
    out
}

pub fn item_xml(p: &Picture) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<pict t=\"false\">{}</pict></request>",
        base64_lines(&p.png)
    )
}
