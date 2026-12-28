use crate::model::{Area, Cell, Format, FormatItem};
use std::fmt::Write;
use std::rc::Rc;

const PRINT: [&str; 23] = [
    "pageOrientation",
    "scale",
    "collate",
    "copies",
    "perPage",
    "topMargin",
    "leftMargin",
    "bottomMargin",
    "rightMargin",
    "headerSize",
    "footerSize",
    "fitToPage",
    "blackAndWhite",
    "printerName",
    "paper",
    "pageSize",
    "paperSource",
    "pageWidth",
    "pageHeight",
    "printAccuracy",
    "duplexType",
    "pagePlacementAlternation",
    "firstPageNumber",
];

const LENGTHS: [&str; 6] = [
    "topMargin",
    "leftMargin",
    "bottomMargin",
    "rightMargin",
    "headerSize",
    "footerSize",
];

const VIEW: [(&str, &str); 22] = [
    ("currentColumn", "0"),
    ("currentRow", "0"),
    ("scale", "100"),
    ("showGrid", "true"),
    ("showHeaders", "true"),
    ("showNames", "false"),
    ("showGroups", "true"),
    ("showGroupsText", "true"),
    ("showPageBreaks", "false"),
    ("blackAndWhite", "false"),
    ("fixationPointColumn", "0"),
    ("fixationPointRow", "0"),
    ("topFixationPointColumn", "0"),
    ("topFixationPointRow", "0"),
    ("screenBeginPointColumn", "0"),
    ("screenBeginPointRow", "0"),
    ("showNamedRowsAndColumns", "false"),
    ("showNamedRowsAndColumnsText", "false"),
    ("currentLanguage", ""),
    ("showComments", "false"),
    ("fixedColumn", "0"),
    ("fixedRow", "0"),
];

pub(crate) const BANDS: [&str; 6] = [
    "leftHeader",
    "centerHeader",
    "rightHeader",
    "leftFooter",
    "centerFooter",
    "rightFooter",
];

const PAGES: [(&str, i64, i64); 10] = [
    ("A2", 5940, 4200),
    ("A3", 4200, 2970),
    ("A4", 2970, 2100),
    ("A5", 2100, 1480),
    ("A6", 1480, 1050),
    ("B4", 3540, 2500),
    ("B5", 2570, 1820),
    ("Letter", 2794, 2159),
    ("Legal", 3556, 2159),
    ("Executive", 2667, 1842),
];

#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub language: Option<String>,
    pub bands: [Option<Cell>; 6],
    pub name: Option<String>,
    pub print: Option<Vec<(String, String)>>,
    pub print_area: Option<Area>,
    pub repeat_rows: Option<(u32, u32)>,
    pub repeat_columns: Option<(u32, u32)>,
    pub view: Option<Vec<(String, String)>>,
    pub output: Option<String>,
    pub read_only: bool,
    pub protection: bool,
    pub totals: [bool; 2],
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn leaf(out: &mut String, name: &str, text: &str) {
    if text.is_empty() {
        let _ = write!(out, "<{name}/>");
    } else {
        let _ = write!(out, "<{name}>{}</{name}>", esc(text));
    }
}

fn area(out: &mut String, name: &str, kind: &str, rows: (i64, i64), columns: (i64, i64)) {
    let _ = write!(
        out,
        "<{name}><type>{kind}</type><beginRow>{}</beginRow><endRow>{}</endRow><beginColumn>{}</beginColumn>\
<endColumn>{}</endColumn></{name}>",
        rows.0, rows.1, columns.0, columns.1
    );
}

impl Settings {
    pub fn is_new(&self) -> bool {
        let empty = |t: &Option<String>| t.as_deref().is_none_or(str::is_empty);
        self.bands.iter().all(Option::is_none)
            && self.print.as_ref().is_none_or(|l| {
                l.iter()
                    .all(|(n, t)| LENGTHS.contains(&n.as_str()) && t == "1000")
            })
            && self.print_area.is_none()
            && self.repeat_rows.is_none()
            && self.repeat_columns.is_none()
            && self.view.is_none()
            && [&self.language, &self.name, &self.output]
                .into_iter()
                .all(empty)
            && !self.read_only
            && !self.protection
            && self.totals == [false, false]
    }

    pub fn print_text(&self, name: &str) -> Option<&str> {
        self.print
            .as_ref()?
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.as_str())
    }

    pub fn set_print(&mut self, name: &str, text: String) {
        let list = self.print.get_or_insert_with(|| {
            LENGTHS
                .iter()
                .map(|n| ((*n).to_owned(), "1000".to_owned()))
                .collect()
        });
        if let Some(slot) = list.iter_mut().find(|(n, _)| n == name) {
            slot.1 = text;
            return;
        }
        let place = |n: &str| PRINT.iter().position(|p| *p == n).unwrap_or(PRINT.len());
        let at = list
            .iter()
            .position(|(n, _)| place(n) > place(name))
            .unwrap_or(list.len());
        list.insert(at, (name.to_owned(), text));
    }

    pub fn unset_print(&mut self, name: &str) {
        if let Some(list) = &mut self.print {
            list.retain(|(n, _)| n != name);
        }
    }

    pub fn page(&self) -> (i64, i64) {
        let size = self.print_text("pageSize").unwrap_or_default();
        if let Some((_, h, w)) = PAGES.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(size)) {
            return (*h, *w);
        }
        let length = |name: &str, new: i64| {
            self.print_text(name)
                .and_then(tenths)
                .filter(|v| *v > 0)
                .unwrap_or(new)
        };
        (length("pageHeight", 2970), length("pageWidth", 2100))
    }

    pub fn set_page_size(&mut self, size: &str) {
        let (h, w) = self.page();
        self.set_print("pageSize", size.to_owned());
        self.set_print("pageWidth", of_tenths(w));
        self.set_print("pageHeight", of_tenths(h));
    }

    pub fn set_page_side(&mut self, height: bool, value: i64) {
        let (h, w) = self.page();
        let (h, w) = if height { (value, w) } else { (h, value) };
        if self.print_text("pageSize").is_none() {
            self.set_print("pageSize", String::new());
        }
        self.set_print("pageWidth", of_tenths(w));
        self.set_print("pageHeight", of_tenths(h));
    }

    pub fn knows_page(size: &str) -> bool {
        size.is_empty()
            || size.eq_ignore_ascii_case("Custom")
            || PAGES.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(size))
    }

    pub fn view_text(&self, name: &str) -> &str {
        self.view
            .as_ref()
            .and_then(|v| v.iter().find(|(n, _)| n == name))
            .map(|(_, t)| t.as_str())
            .or_else(|| VIEW.iter().find(|(n, _)| *n == name).map(|(_, t)| *t))
            .unwrap_or_default()
    }

    pub fn set_view(&mut self, name: &str, text: &str) {
        let list = self.view.get_or_insert_with(|| {
            VIEW.iter()
                .filter(|(n, _)| !n.starts_with("fixed"))
                .map(|(n, t)| ((*n).to_owned(), (*t).to_owned()))
                .collect()
        });
        list.retain(|(n, _)| n != name || !name.starts_with("fixed"));
        if let Some(slot) = list.iter_mut().find(|(n, _)| n == name) {
            slot.1 = text.to_owned();
        } else if text != "0" {
            let column = name == "fixedColumn";
            let at = list
                .iter()
                .position(|(n, _)| (column && n == "fixedRow") || n == "fixationPointColumn")
                .unwrap_or(list.len());
            list.insert(at, (name.to_owned(), text.to_owned()));
        }
        let new = |(n, t): &(String, String)| VIEW.iter().any(|(m, d)| m == n && d == t);
        if self.view.as_ref().is_some_and(|v| v.iter().all(new)) {
            self.view = None;
        }
    }

    pub(crate) fn take_fixed(&mut self, view: Option<Vec<(String, String)>>) {
        let Some(own) = &mut self.view else {
            self.view = view;
            return;
        };
        own.retain(|(n, _)| !n.starts_with("fixed"));
        let at = own
            .iter()
            .position(|(n, _)| n == "fixationPointColumn")
            .unwrap_or(own.len());
        let fixed = view
            .into_iter()
            .flatten()
            .filter(|(n, _)| n.starts_with("fixed"));
        own.splice(at..at, fixed);
    }

    fn band(top: bool) -> [usize; 3] {
        if top { [0, 1, 2] } else { [3, 4, 5] }
    }

    fn cell(&self, i: usize) -> Option<&Cell> {
        self.bands.get(i)?.as_ref()
    }

    pub fn band_format(&self, top: bool) -> Option<&Rc<Format>> {
        self.cell(Self::band(top)[0])?.fmt.as_ref()
    }

    pub fn band_text(&self, top: bool, at: usize) -> String {
        Self::band(top)
            .get(at)
            .and_then(|i| self.cell(*i))
            .map_or(String::new(), Cell::plain_text)
    }

    pub fn set_band_text(&mut self, top: bool, at: usize, language: &str, text: String) {
        let Some(slot) = Self::band(top).get(at).and_then(|i| self.bands.get_mut(*i)) else {
            return;
        };
        let cell = slot.get_or_insert_with(Cell::default);
        cell.formatted.clear();
        cell.text = if text.is_empty() {
            Vec::new()
        } else {
            vec![(language.to_owned(), text)]
        };
        if cell.text.is_empty() && cell.fmt.is_none() {
            *slot = None;
        }
    }

    pub fn set_band_item(&mut self, top: bool, name: &str, item: Option<FormatItem>, whole: bool) {
        let mut format = self
            .band_format(top)
            .map_or_else(Format::default, |f| (**f).clone());
        put_item(&mut format, name, item);
        let format = (!format.items.is_empty()).then(|| Rc::new(format));
        for i in Self::band(top).into_iter().take(if whole { 3 } else { 1 }) {
            if let Some(slot) = self.bands.get_mut(i) {
                match (slot.as_mut(), &format) {
                    (Some(cell), _) => cell.fmt = format.clone(),
                    (None, Some(_)) => {
                        *slot = Some(Cell {
                            fmt: format.clone(),
                            ..Cell::default()
                        });
                    }
                    (None, None) => {}
                }
                if slot
                    .as_ref()
                    .is_some_and(|c| c.fmt.is_none() && c.text.is_empty())
                {
                    *slot = None;
                }
            }
        }
    }

    pub(crate) fn of_area(&self) -> Settings {
        Settings {
            language: self.language.clone(),
            bands: self.bands.clone(),
            ..Settings::default()
        }
    }

    pub(crate) fn write_print(&self, out: &mut String) {
        if let Some(name) = self.name.as_deref().filter(|n| !n.is_empty()) {
            leaf(out, "printSettingsName", name);
        }
        let new = |(n, t): &(String, String)| LENGTHS.contains(&n.as_str()) && t == "1000";
        if let Some(list) = self.print.as_ref().filter(|l| !l.iter().all(new)) {
            out.push_str("<printSettings>");
            for (name, text) in list {
                leaf(out, name, text);
            }
            out.push_str("</printSettings>");
        }
        if let Some(a) = &self.print_area {
            let rows = if a.has_rows() {
                (i64::from(a.top), i64::from(a.bottom))
            } else {
                (-1, -1)
            };
            let columns = if a.has_columns() {
                (i64::from(a.left), i64::from(a.right))
            } else {
                (-1, -1)
            };
            area(out, "printArea", a.kind.xml(), rows, columns);
        }
        let pair = |(a, b): (u32, u32)| (i64::from(a), i64::from(b));
        if let Some(r) = self.repeat_rows {
            area(out, "repeatRows", "Rows", pair(r), (0, 0));
        }
        if let Some(c) = self.repeat_columns {
            area(out, "repeatColumns", "Columns", (0, 0), pair(c));
        }
    }

    pub(crate) fn write_view(&self, out: &mut String) {
        if let Some(list) = &self.view {
            out.push_str("<viewSettings>");
            for (name, text) in list {
                leaf(out, name, text);
            }
            out.push_str("</viewSettings>");
        }
    }

    pub(crate) fn write_totals(&self, out: &mut String) {
        for (name, on) in ["totalsBelow", "totalsRight"].into_iter().zip(self.totals) {
            if on {
                leaf(out, name, "true");
            }
        }
    }

    pub(crate) fn write_last(&self, out: &mut String) {
        if let Some(text) = &self.output {
            leaf(out, "output", text);
        }
        if self.read_only {
            leaf(out, "readOnly", "true");
        }
        if self.protection {
            leaf(out, "protection", "true");
        }
    }
}

const ITEMS: [&str; 4] = ["font", "height", "width", "verticalAlignment"];

fn put_item(format: &mut Format, name: &str, item: Option<FormatItem>) {
    format.items.retain(|(n, _)| n != name);
    let Some(item) = item else {
        return;
    };
    let place = |n: &str| ITEMS.iter().position(|p| *p == n).unwrap_or(ITEMS.len());
    let at = format
        .items
        .iter()
        .position(|(n, _)| place(n) > place(name))
        .unwrap_or(format.items.len());
    format.items.insert(at, (name.to_owned(), item));
}

fn tenths(text: &str) -> Option<i64> {
    let (whole, part) = text.trim().split_once('.').unwrap_or((text.trim(), "0"));
    let first = part.chars().next()?.to_digit(10)?;
    whole
        .parse::<i64>()
        .ok()?
        .checked_mul(10)?
        .checked_add(i64::from(first))
}

pub(crate) fn of_tenths(v: i64) -> String {
    if v % 10 == 0 {
        (v / 10).to_string()
    } else {
        format!("{}.{}", v / 10, (v % 10).abs())
    }
}
