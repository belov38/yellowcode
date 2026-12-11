use md_model::{Configuration, MdKind, Value};

pub(crate) fn style_entries(cfg: &Configuration) -> String {
    let mut items = String::new();
    for o in cfg.of_kind(MdKind::StyleItem) {
        let kind = match o.prop("Type") {
            Some(Value::Text(t)) => t.as_str(),
            _ => continue,
        };
        let value = match (kind, o.prop("Value")) {
            ("Color", Some(Value::Text(v))) => color(v),
            ("Color", Some(Value::Xml(x))) => x.text.as_deref().and_then(color),
            ("Font", Some(Value::Xml(x))) => font(&x.attrs),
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

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
