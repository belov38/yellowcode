use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("glyph_widths.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Face {
    Arial8,
    Arial10,
    Arial10Bold,
}

impl Face {
    fn key(self) -> &'static str {
        match self {
            Face::Arial8 => "arial8",
            Face::Arial10 => "arial10",
            Face::Arial10Bold => "arial10bold",
        }
    }
}

struct Table {
    c: u32,
    glyphs: HashMap<char, u32>,
}

fn tables() -> &'static HashMap<&'static str, Table> {
    static T: OnceLock<HashMap<&'static str, Table>> = OnceLock::new();
    T.get_or_init(|| {
        let mut out: HashMap<&'static str, Table> = HashMap::new();
        for line in DATA.lines().filter(|l| !l.starts_with('#')) {
            let mut p = line.split('\t');
            let (Some(font), Some(key), Some(v)) = (p.next(), p.next(), p.next()) else {
                continue;
            };
            let Ok(v) = v.parse::<u32>() else { continue };
            let t = out.entry(font).or_insert_with(|| Table {
                c: 0,
                glyphs: HashMap::new(),
            });
            if key == "=C" {
                t.c = v;
            } else if let Some(ch) = key.chars().next() {
                t.glyphs.insert(ch, v);
            }
        }
        out
    })
}

pub(crate) fn text_width(face: Face, text: &str) -> u32 {
    let Some(t) = tables().get(face.key()) else {
        return 0;
    };
    let fallback = t.glyphs.get(&'а').copied().unwrap_or(0);
    let space = if face == Face::Arial8 { 4 } else { 5 };
    let mut px: u32 = text
        .chars()
        .map(|ch| match ch {
            ' ' | '\u{a0}' => space,
            _ => t.glyphs.get(&ch).copied().unwrap_or(fallback),
        })
        .sum();
    px = px.saturating_sub(u32::try_from(text.matches("11").count()).unwrap_or(0));
    (11 * px).div_ceil(12) + t.c
}

pub(crate) fn heading_width(text: &str) -> u32 {
    text_width(Face::Arial10, text) + 1
}

pub(crate) fn title_width(face: Face, text: &str) -> u32 {
    text.split(' ')
        .map(|w| text_width(face, w))
        .max()
        .unwrap_or(0)
}
