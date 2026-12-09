use super::model::{Refusal, flag};
use super::wire::esc;
use md_model::{Configuration, MdKind};

pub struct Picture {
    pub id: String,
    pub name: String,
    descr: String,
    pub file: Vec<u8>,
    variants: Vec<Variant>,
    choice: bool,
    appearance: bool,
}

struct Variant {
    name: Option<String>,
    scale: &'static str,
    mask: bool,
    width: u32,
    height: u32,
    glyph: u32,
}

fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") || data.get(12..16) != Some(b"IHDR") {
        return None;
    }
    let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

fn attribute<'t>(text: &'t str, tag: &str, name: &str) -> Option<&'t str> {
    let open = text.find(&format!("<{tag}"))?;
    let rest = text.get(open..)?;
    let element = rest.get(..rest.find('>')?)?;
    let at = element.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = element.get(at..)?;
    value.get(..value.find('"')?)
}

fn svg_size(data: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(data).ok()?;
    let w = attribute(text, "svg", "width")?.parse().ok()?;
    let h = attribute(text, "svg", "height")?.parse().ok()?;
    Some((w, h))
}

fn file_size(name: &str, ext: &str, data: &[u8]) -> Result<(u32, u32, u32), Refusal> {
    let (w, h) = match ext {
        "png" => png_size(data),
        "svg" => svg_size(data).filter(|(w, h)| w == h),
        _ => None,
    }
    .ok_or_else(|| Refusal(format!("the common picture {name} of the form {ext}")))?;
    if w < h {
        return Err(Refusal(format!(
            "the common picture {name} of {w}×{h}, higher than wide"
        )));
    }
    Ok((w, h, h))
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(
        data.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?)).ok()
}

struct ZipFile<'d> {
    name: String,
    method: usize,
    raw: &'d [u8],
}

const MAX_UNPACKED: u64 = 1 << 24;

fn zip_files(data: &[u8]) -> Result<Vec<ZipFile<'_>>, &'static str> {
    const BAD: &str = "not a zip package";
    let end = (0..data.len().saturating_sub(21))
        .rev()
        .find(|&at| data.get(at..at + 4) == Some(b"PK\x05\x06"))
        .ok_or(BAD)?;
    let count = u16_at(data, end + 10).ok_or(BAD)?;
    let mut at = u32_at(data, end + 16).ok_or(BAD)?;
    let mut out = Vec::new();
    let mut locals = std::collections::HashSet::new();
    for _ in 0..count {
        if data.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(BAD);
        }
        let method = u16_at(data, at + 10).ok_or(BAD)?;
        let size = u32_at(data, at + 20).ok_or(BAD)?;
        let name_len = u16_at(data, at + 28).ok_or(BAD)?;
        let extra_len = u16_at(data, at + 30).ok_or(BAD)?;
        let comment_len = u16_at(data, at + 32).ok_or(BAD)?;
        let local = u32_at(data, at + 42).ok_or(BAD)?;
        let name = data
            .get(at + 46..at + 46 + name_len)
            .and_then(|n| std::str::from_utf8(n).ok())
            .ok_or(BAD)?
            .to_owned();
        at += 46 + name_len + extra_len + comment_len;
        if !locals.insert(local) {
            return Err("two entries on one file");
        }
        if data.get(local..local + 4) != Some(b"PK\x03\x04") {
            return Err(BAD);
        }
        let start = local
            + 30
            + u16_at(data, local + 26).ok_or(BAD)?
            + u16_at(data, local + 28).ok_or(BAD)?;
        let raw = start
            .checked_add(size)
            .and_then(|e| data.get(start..e))
            .ok_or(BAD)?;
        out.push(ZipFile { name, method, raw });
    }
    Ok(out)
}

struct Unpack {
    left: u64,
}

impl Unpack {
    fn read<'d>(&mut self, f: &ZipFile<'d>) -> Result<std::borrow::Cow<'d, [u8]>, String> {
        match f.method {
            0 => Ok(std::borrow::Cow::Borrowed(f.raw)),
            8 => {
                let out = zraw::inflate(f.raw, self.left)
                    .map_err(|e| format!("the file {} does not unpack ({e})", f.name))?;
                self.left = self.left.saturating_sub(out.len() as u64);
                Ok(std::borrow::Cow::Owned(out))
            }
            m => Err(format!("the file {} packed by the method {m}", f.name)),
        }
    }
}

fn scale(density: &str) -> Option<&'static str> {
    Some(match density {
        "ldpi" | "l" => "LowDPI",
        "mdpi" | "m" => "MediumDPI",
        "hdpi" | "h" => "HighDPI",
        "xdpi" | "x" => "ExtraHighDPI",
        _ => return None,
    })
}

fn package(name: &str, data: &[u8]) -> Result<Vec<Variant>, Refusal> {
    let bad = |what: &str| Refusal(format!("the package of the common picture {name}: {what}"));
    let files = zip_files(data).map_err(bad)?;
    let mut unpack = Unpack { left: MAX_UNPACKED };
    let mut wanted: Vec<(String, &'static str, bool)> = Vec::new();
    match files.iter().find(|f| f.name == "manifest.xml") {
        Some(manifest) => {
            let manifest = unpack.read(manifest).map_err(|e| bad(&e))?;
            let text = std::str::from_utf8(&manifest).map_err(|_| bad("manifest.xml not text"))?;
            for part in text.split("<PictureVariant").skip(1) {
                let element = part
                    .get(..part.find("/>").ok_or_else(|| bad("manifest.xml"))?)
                    .unwrap_or_default();
                let mut file = None;
                let mut density = None;
                let mut mask = false;
                for attr in element.split_whitespace() {
                    let (key, value) = attr.split_once('=').ok_or_else(|| bad(attr))?;
                    let value = value.trim_matches('"');
                    match key {
                        "name" => file = Some(value.to_owned()),
                        "screenDensity" => density = scale(value),
                        "isTemplate" if value == "true" => mask = true,
                        _ => return Err(bad(&format!("the attribute {attr} of a variant"))),
                    }
                }
                match (file, density) {
                    (Some(f), Some(d)) => wanted.push((f, d, mask)),
                    _ => return Err(bad("a variant without its file or density")),
                }
            }
        }
        None => {
            for f in &files {
                let density = f
                    .name
                    .split('.')
                    .next()
                    .and_then(scale)
                    .ok_or_else(|| bad(&format!("the file {}", f.name)))?;
                wanted.push((f.name.clone(), density, false));
            }
        }
    }
    let mut out = Vec::new();
    for (file, density, mask) in wanted {
        let found = files
            .iter()
            .find(|f| f.name == file)
            .ok_or_else(|| bad(&format!("the variant {file} not in it")))?;
        let content = unpack.read(found).map_err(|e| bad(&e))?;
        let ext = file.rsplit('.').next().unwrap_or_default();
        let (width, height, glyph) = file_size(name, ext, &content)?;
        out.push(Variant {
            name: Some(file),
            scale: density,
            mask,
            width,
            height,
            glyph,
        });
    }
    if out.is_empty() {
        return Err(bad("no variant"));
    }
    Ok(out)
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
        if p.load_transparent || p.transparent_pixel.is_some() {
            return Err(Refusal(format!(
                "the common picture {} of the form {} (transparent: {})",
                o.name, p.ext, p.load_transparent
            )));
        }
        let variants = match p.ext.as_str() {
            "zip" => package(&o.name, &p.data)?,
            ext => {
                let (width, height, glyph) = file_size(&o.name, ext, &p.data)?;
                vec![Variant {
                    name: None,
                    scale: "LowDPI",
                    mask: false,
                    width,
                    height,
                    glyph,
                }]
            }
        };
        let comment = o.comment.trim();
        out.push(Picture {
            id: o.id.to_string(),
            name: o.name.clone(),
            descr: if comment.is_empty() {
                o.name.clone()
            } else {
                comment.to_owned()
            },
            file: p.data.clone(),
            variants,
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
availabilityForAppearance=\"{}\"><descr>{}</descr><id>0:{}</id></item>",
            bool_text(p.choice),
            bool_text(p.appearance),
            esc(&p.descr),
            p.id
        ));
        let variants = variants_xml(p);
        manifests.push_str(&format!(
            "<manifest><pic xmlns:d3p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d3p1:{name}\"/>\
<extended>false</extended>{variants}</manifest>"
        ));
    }
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{items}{manifests}</request>"
    )
}

pub fn variants_xml(p: &Picture) -> String {
    p.variants
        .iter()
        .map(|v| {
                format!(
                    "<item {}scale=\"{}\"{} width=\"{}\" height=\"{}\" glyphWidth=\"{g}\" glyphHeight=\"{g}\"/>",
                    v.name
                        .as_ref()
                        .map(|n| format!("name=\"{}\" ", esc(n)))
                        .unwrap_or_default(),
                    v.scale,
                    if v.mask { " mask=\"true\"" } else { "" },
                    v.width,
                    v.height,
                    g = v.glyph
                )
        })
        .collect()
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
        base64_lines(&p.file)
    )
}

const STD_PICTURES: &str = include_str!("std_pictures.txt");

pub fn std_url(id: &str) -> Option<&'static str> {
    STD_PICTURES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .find(|(u, _)| u.eq_ignore_ascii_case(id))
        .map(|(_, url)| url)
}

pub fn std_item_xml(url: &str) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<pict url=\"{url}\"/></request>"
    )
}
