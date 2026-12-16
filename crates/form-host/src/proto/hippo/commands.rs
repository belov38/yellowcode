use std::collections::HashMap;
use std::sync::OnceLock;

use super::esc;

const TABLE: &str = include_str!("commands.tsv");
const TEXTS: &str = include_str!("command_texts.tsv");

const STYLE_COLORS: [(&str, &str, &str); 3] = [
    ("txt", "txtClr", "ButtonTextColor"),
    ("bk", "bkClr", "ButtonBackColor"),
    ("brd", "brdClr", "BorderColor"),
];

fn rows(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

pub(super) fn text(key: &str) -> Result<&'static str, String> {
    rows(TEXTS)
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('\t'))
        .ok_or_else(|| format!("no text of the platform resource {key}"))
}

fn none(v: &str) -> Option<&str> {
    (v != "-").then_some(v)
}

fn write(cols: &[&str]) -> Result<String, String> {
    let [
        repres,
        location,
        flags,
        title,
        tooltip,
        shortcut,
        picture,
        colors,
    ] = cols
    else {
        return Err(format!("a row of {} columns", cols.len() + 2));
    };
    let flags: Vec<&str> = none(flags).map_or_else(Vec::new, |f| f.split(',').collect());
    for f in &flags {
        if !matches!(
            *f,
            "default" | "unimportant" | "right" | "sticky" | "history"
        ) {
            return Err(format!("the flag {f}"));
        }
    }
    let has = |f: &str| flags.contains(&f);
    let mut out = String::from("<hlfl:elem xsi:type=\"hlfl:Command\"");
    if has("default") {
        out.push_str(" defBtn=\"true\"");
    }
    if has("unimportant") {
        out.push_str(" important=\"false\"");
    }
    if let Some(r) = none(repres) {
        out.push_str(&format!(" repres=\"{r}\""));
    }
    let location = match *location {
        "both" => "InCommandBarAndInAdditionalSubmenu",
        "submenu" => "InAdditionalSubmenu",
        "bar" => "InCommandBar",
        l => return Err(format!("the location {l}")),
    };
    out.push_str(&format!(" locationInCommandBar=\"{location}\""));
    if has("right") {
        out.push_str(" right=\"true\"");
    }
    if has("sticky") {
        out.push_str(" sticky=\"true\"");
    }
    if has("history") {
        out.push_str(" subMenu=\"true\" tableSearchHistoryCommand=\"true\"");
    }
    out.push('>');
    if let Some(t) = none(tooltip) {
        out.push_str(&format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(text(t)?)));
    }
    if let Some(s) = none(shortcut) {
        let parts: Vec<&str> = s.split('+').collect();
        let (key, mods) = parts.split_last().ok_or("an empty shortcut")?;
        out.push_str("<hlfl:shortCut");
        for m in mods {
            if !matches!(*m, "Alt" | "Ctrl" | "Shift") {
                return Err(format!("the modifier {m}"));
            }
            out.push_str(&format!(" {m}=\"true\""));
        }
        out.push_str(&format!(
            "><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></hlfl:shortCut>",
            esc(key)
        ));
    }
    if let Some(p) = none(picture) {
        let (url, gx) = match p.split_once(';') {
            Some((u, "gx=0")) => (u, " gx=\"0\""),
            Some((_, a)) => return Err(format!("the attribute {a} of a picture")),
            None => (p, ""),
        };
        out.push_str(&format!("<hlfl:pic{gx} url=\"{}\"/>", esc(url)));
    }
    let colors: Vec<&str> = none(colors).map_or_else(Vec::new, |c| c.split(',').collect());
    for c in &colors {
        if !STYLE_COLORS.iter().any(|(w, _, _)| w == c) {
            return Err(format!("the style color {c}"));
        }
    }
    for (word, tag, style) in STYLE_COLORS {
        if colors.contains(&word) {
            out.push_str(&format!(
                "<hlfl:{tag} xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:{style}</hlfl:{tag}>"
            ));
        }
    }
    out.push_str(&format!(
        "<hlfl:e formItem=\"{{item}}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e></hlfl:elem>",
        esc(text(title)?)
    ));
    Ok(out)
}

fn elements() -> &'static HashMap<&'static str, HashMap<&'static str, String>> {
    static ELEMENTS: OnceLock<HashMap<&'static str, HashMap<&'static str, String>>> =
        OnceLock::new();
    ELEMENTS.get_or_init(|| {
        let mut all: HashMap<&'static str, HashMap<&'static str, String>> = HashMap::new();
        for l in rows(TABLE) {
            let cols: Vec<&'static str> = l.split('\t').collect();
            #[allow(
                clippy::panic,
                reason = "a constant table of the build, checked by the tests"
            )]
            let elem = write(cols.get(2..).unwrap_or_default())
                .unwrap_or_else(|e| panic!("the row {l}: {e}"));
            all.entry(cols[0])
                .or_default()
                .insert(cols.get(1).copied().unwrap_or_default(), elem);
        }
        all
    })
}

pub(super) fn element(uuid: &str, word: &str) -> Option<&'static str> {
    elements().get(uuid)?.get(word).map(String::as_str)
}

pub(crate) fn title_and_importance(uuid: &str, word: &str) -> Option<(Option<&'static str>, bool)> {
    rows(TABLE).find_map(|l| {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() < 6 || c[0] != uuid || c[1] != word {
            return None;
        }
        let unimportant = none(c[4]).is_some_and(|f| f.split(',').any(|x| x == "unimportant"));
        let title = none(c[5]).and_then(|k| text(k).ok());
        Some((title, !unimportant))
    })
}

pub(super) fn texts(
    uuid: &str,
) -> Option<(&'static str, Option<&'static str>, Option<&'static str>)> {
    rows(TABLE).find_map(|l| {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() < 8 || c[0] != uuid || c[1] != "bar" {
            return None;
        }
        let title = text(none(c[5])?).ok()?;
        let tooltip = none(c[6]).and_then(|k| text(k).ok());
        Some((title, tooltip, none(c[7])))
    })
}
