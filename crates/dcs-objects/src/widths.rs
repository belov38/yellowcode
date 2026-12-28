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

const WIDEST: u32 = 512;

pub(crate) fn count_characters(sheet: &mut sheet_doc::model::Sheet) {
    use sheet_doc::model::{Format, FormatItem};
    let raw = |f: &Format, name: &str| {
        f.items.iter().find_map(|(n, i)| match i {
            FormatItem::Raw(x) if n == name => x
                .split_once('>')
                .and_then(|(_, r)| r.split_once('<'))
                .map(|(v, _)| v.to_string()),
            _ => None,
        })
    };
    let indent = |f: &Format| raw(f, "indent").and_then(|v| v.parse::<u32>().ok());
    let mut areas: Vec<(Option<String>, Vec<Format>)> = Vec::new();
    let mut wide: Vec<(Option<String>, u32, u32)> = Vec::new();
    for (r, row) in &sheet.rows {
        let kind: Vec<Format> = row
            .cells
            .iter()
            .filter_map(|(c, x)| x.fmt.as_ref().map(|f| (*c, f)))
            .filter(|(c, f)| *c == 0 || indent(f).is_some())
            .map(|(_, f)| (**f).clone())
            .collect();
        let big = kind.iter().any(|f| {
            f.items
                .iter()
                .any(|(_, i)| matches!(i, FormatItem::Font(x) if !x.contains("height=\"8\"")))
        });
        if big || kind.is_empty() {
            continue;
        }
        let area = (row.columns_id.clone(), kind);
        if !areas.contains(&area) {
            areas.push(area);
            continue;
        }
        for (c, x) in &row.cells {
            let n = x.text.first().map_or(0, |(_, t)| t.chars().count());
            let merged = sheet
                .merges
                .iter()
                .any(|m| m.row == Some(*r) && m.col == Some(*c) && m.width > 0);
            if n == 0 || merged {
                continue;
            }
            let by = x.fmt.as_ref().and_then(|f| indent(f)).unwrap_or(0);
            let w = 8 * u32::try_from(n).unwrap_or(WIDEST) + 16 + 8 * by;
            match wide
                .iter_mut()
                .find(|(id, col, _)| *id == row.columns_id && col == c)
            {
                Some((_, _, old)) => *old = w.max(*old),
                None => wide.push((row.columns_id.clone(), *c, w)),
            }
        }
    }
    for (id, col, w) in wide {
        for set in sheet.columns.iter_mut().filter(|s| s.id == id) {
            let now = set
                .items
                .get(&col)
                .and_then(|f| raw(f, "width"))
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0);
            let w = w.min(WIDEST);
            if w > now {
                set.items.insert(col, crate::table::width_format(w));
            }
        }
    }
}
