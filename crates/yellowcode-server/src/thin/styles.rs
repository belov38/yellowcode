use md_model::{Configuration, MdKind, Value};

use super::model::Interface;

pub(crate) fn style_entries(cfg: &Configuration, interface: Interface) -> String {
    let v85 = interface == Interface::Version85EnableTaxi;
    let mut items = String::new();
    for o in cfg.of_kind(MdKind::StyleItem) {
        let kind = match o.prop("Type") {
            Some(Value::Text(t)) => t.as_str(),
            _ => continue,
        };
        let value = match (kind, o.prop("Value"), v85) {
            ("Color", Some(Value::Text(v)), false) => color(v),
            ("Color", Some(Value::Xml(x)), false) => x.text.as_deref().and_then(color),
            ("Font", Some(Value::Xml(x)), false) => font(&x.attrs),
            ("Color", Some(Value::Text(v)), true) => color85(v),
            ("Color", Some(Value::Xml(x)), true) => x.text.as_deref().and_then(color85),
            ("Font", Some(Value::Xml(x)), true) => font85(&x.attrs),
            _ => None,
        };
        let Some(value) = value else {
            continue;
        };
        let description = o
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or(o.name.as_str(), |(_, t)| t.as_str());
        items.push_str(&format!(
            "<app:styleEntries uuid=\"0:{}\" code=\"{}\" description=\"{}\" kind=\"{}\">{value}</app:styleEntries>",
            o.id,
            esc(&o.name),
            esc(description),
            kind.to_ascii_lowercase()
        ));
    }
    if items.is_empty() {
        "<app:styleEntries/>".to_string()
    } else {
        format!("<app:styleEntries>{items}</app:styleEntries>")
    }
}

const PLATFORM_COLORS: &[(&str, &str)] = &[("SpecialTextColor", "#FF0000")];

fn color(v: &str) -> Option<String> {
    if let Some(name) = v.strip_prefix("style:") {
        let rgb = PLATFORM_COLORS.iter().find(|(n, _)| *n == name)?.1;
        return color(rgb);
    }
    if v.starts_with('#') {
        return Some(format!(
            "<app:value xsi:type=\"v8ui:Color\">{}</app:value>",
            esc(v)
        ));
    }
    let name = v.strip_prefix("web:")?;
    Some(format!(
        "<app:value xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xsi:type=\"v8ui:Color\">d4p1:{}</app:value>",
        esc(name)
    ))
}

fn font(attrs: &[(String, String)]) -> Option<String> {
    let get = |n: &str| attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    if get("ref") != Some("style:NormalTextFont") || get("kind") != Some("StyleItem") {
        return None;
    }
    let mut out =
        String::from("<app:value xsi:type=\"v8ui:Font\" faceName=\"Arial\" height=\"10\"");
    for n in ["bold", "italic", "underline", "strikeout"] {
        if let Some(v) = get(n) {
            out.push_str(&format!(" {n}=\"{}\"", esc(v)));
        }
    }
    out.push_str(" kind=\"Absolute\"");
    if let Some(v) = get("scale") {
        out.push_str(&format!(" scale=\"{}\"", esc(v)));
    }
    out.push_str("/>");
    Some(out)
}

const PLATFORM_COLORS_85: &[(&str, &str)] = &[
    ("SpecialTextColor", "#@16795138"),
    ("FormTextColor", "#@16800267"),
    ("NavigationColor", "#FBED9E"),
];

fn color85(v: &str) -> Option<String> {
    if let Some(name) = v.strip_prefix("style:") {
        let rgb = PLATFORM_COLORS_85.iter().find(|(n, _)| *n == name)?.1;
        return color(rgb);
    }
    if let Some(name) = v.strip_prefix("pal:") {
        return Some(format!(
            "<app:value xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xsi:type=\"v8ui:Color\">d4p1:{}</app:value>",
            esc(name)
        ));
    }
    color(v)
}

const PLATFORM_FONTS_85: &[(&str, &str, u32, u32)] = &[
    ("NormalTextFont", "Roboto", 9, 133),
    ("LargeTextFont", "Roboto", 10, 150),
    ("ExtraLargeTextFont", "Roboto", 14, 171),
    ("TextLevel2", "Roboto", 10, 150),
    ("TextLevel3", "Roboto", 9, 133),
    ("TitleLevel2", "Roboto", 12, 162),
    ("TitleLevel3", "Roboto Medium", 10, 150),
    ("TitleLevel5", "Roboto Medium", 8, 112),
    ("SubtitleLevel1", "Roboto", 8, 112),
];

fn font85(attrs: &[(String, String)]) -> Option<String> {
    let get = |n: &str| attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    let flags = |out: &mut String| {
        for n in ["bold", "italic", "underline", "strikeout"] {
            out.push_str(&format!(" {n}=\"{}\"", esc(get(n).unwrap_or("false"))));
        }
    };
    let scale = get("scale").unwrap_or("100");
    match (get("kind"), get("ref")) {
        (Some("Absolute"), None) => {
            let mut out = String::from("<app:value xsi:type=\"v8ui:Font\"");
            for (k, v) in attrs.iter().filter(|(k, _)| !k.ends_with("type")) {
                out.push_str(&format!(" {k}=\"{}\"", esc(v)));
            }
            out.push_str("/>");
            Some(out)
        }
        (Some("StyleItem"), Some("style:TextFont")) if get("height").is_none() => {
            let mut out = String::from(
                "<app:value xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xsi:type=\"v8ui:Font\" \
ref=\"sys:DefaultGUIFont\"",
            );
            flags(&mut out);
            out.push_str(&format!(" kind=\"WindowsFont\" scale=\"{}\"/>", esc(scale)));
            Some(out)
        }
        (Some("StyleItem"), Some(r)) => {
            let name = r.strip_prefix("style:")?;
            let (_, face, height, line) = PLATFORM_FONTS_85.iter().find(|(n, ..)| *n == name)?;
            let height = get("height").map_or_else(|| height.to_string(), str::to_owned);
            let mut out = format!(
                "<app:value xsi:type=\"v8ui:Font\" faceName=\"{face}\" height=\"{}\"",
                esc(&height)
            );
            flags(&mut out);
            out.push_str(&format!(
                " kind=\"Absolute\" scale=\"{}\" lineHeight=\"{line}\"/>",
                esc(scale)
            ));
            Some(out)
        }
        _ => None,
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
