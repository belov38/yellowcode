use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("appearance_templates.txt");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Font {
    pub height: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

impl Font {
    pub(crate) fn xml(&self) -> String {
        let h = if self.height == 0 { 8 } else { self.height };
        format!(
            "<font faceName=\"Arial\" height=\"{h}\" bold=\"{}\" italic=\"{}\" underline=\"{}\" strikeout=\"{}\" \
kind=\"Absolute\" scale=\"100\"/>",
            self.bold, self.italic, self.underline, self.strikeout
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub font: Option<Font>,
    pub back: Option<String>,
    pub text: Option<String>,
    pub border: Option<String>,
    pub line: u32,
    pub quick: bool,
}

#[derive(Debug)]
pub(crate) struct Template {
    pub name: &'static str,
    areas: HashMap<(&'static str, u32), Style>,
}

impl Template {
    pub(crate) fn style(&self, area: &str, level: u32) -> Option<&Style> {
        self.areas
            .iter()
            .find(|((a, l), _)| *a == area && *l == level)
            .map(|(_, s)| s)
    }
}

fn parse() -> HashMap<&'static str, Template> {
    let mut out: HashMap<&'static str, Template> = HashMap::new();
    for line in DATA.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let (Some(name), Some(area), Some(level), params) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let level: u32 = level.parse().unwrap_or(0);
        let mut s = Style::default();
        for p in params.unwrap_or("").split(';').filter(|p| !p.is_empty()) {
            let Some((k, v)) = p.split_once('=') else {
                continue;
            };
            match k {
                "BackColor" => s.back = Some(v.to_string()),
                "TextColor" => s.text = Some(v.to_string()),
                "BorderColor" => s.border = Some(v.to_string()),
                "BorderStyle" => s.line = v.parse().unwrap_or(0),
                "ColumnSizeChangeMode" => s.quick = v == "QuickChange",
                "Font" => {
                    let f: Vec<&str> = v.split(',').collect();
                    let flag = |i: usize| f.get(i) == Some(&"1");
                    s.font = Some(Font {
                        height: f.first().and_then(|h| h.parse().ok()).unwrap_or(0),
                        bold: flag(1),
                        italic: flag(2),
                        underline: flag(3),
                        strikeout: flag(4),
                    });
                }
                _ => {}
            }
        }
        out.entry(name)
            .or_insert_with(|| Template {
                name,
                areas: HashMap::new(),
            })
            .areas
            .insert((area, level), s);
    }
    out
}

fn templates() -> &'static HashMap<&'static str, Template> {
    static T: OnceLock<HashMap<&'static str, Template>> = OnceLock::new();
    T.get_or_init(parse)
}

pub(crate) fn by_name(name: &str) -> Result<&'static Template, String> {
    let key = match name.trim() {
        "Antique" | "Античный" => "Antique",
        "Arctic" | "Арктика" | "Gaudy" | "Яркий" | "Green" | "Зеленый" | "Зелёный" | "Sea"
        | "Море" => {
            return Err(format!("МакетОформления {name}"));
        }
        _ => "Main",
    };
    templates()
        .get(key)
        .ok_or_else(|| format!("МакетОформления {name}"))
}
