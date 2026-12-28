use bsl_vm::Value;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatItem {
    Raw(String),
    Font(String),
    Line(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub items: Vec<(String, FormatItem)>,
}

impl Format {
    fn raw(&self, name: &str) -> Option<&str> {
        self.items.iter().find_map(|(n, i)| match i {
            FormatItem::Raw(s) if n == name => Some(s.as_str()),
            _ => None,
        })
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let xml = wrap(self.raw(name)?);
        let doc = xml_tree::parse(&xml).ok()?;
        let e = doc.root_element().first_element_child()?;
        Some(e.text().unwrap_or_default().to_owned())
    }

    pub fn color_text(&self, name: &str) -> Option<Option<String>> {
        let xml = wrap(self.raw(name)?);
        let doc = xml_tree::parse(&xml).ok()?;
        let e = doc.root_element().first_element_child()?;
        let text = e.text().unwrap_or_default().trim();
        if text.starts_with('#') || text == "auto" {
            return Some(Some(text.to_owned()));
        }
        let Some((prefix, local)) = text.split_once(':') else {
            return Some(None);
        };
        Some(
            e.lookup_namespace_uri(Some(prefix))
                .map(|uri| format!("{{{uri}}}{local}")),
        )
    }

    pub fn length(&self, name: &str) -> Option<i64> {
        self.text(name)?.trim().parse().ok()
    }

    pub fn fill_type(&self) -> String {
        self.text("fillType").unwrap_or_else(|| "Text".into())
    }

    pub fn format_string(&self) -> Option<String> {
        let xml = wrap(self.raw("format")?);
        let doc = xml_tree::parse(&xml).ok()?;
        let e = doc.root_element().first_element_child()?;
        local_text_of(e).into_iter().next().map(|(_, c)| c)
    }

    pub fn contains_value(&self) -> bool {
        self.text("containsValue").as_deref() == Some("true")
    }

    pub fn value_type(&self) -> Option<ValueType> {
        let xml = wrap(self.raw("valueType")?);
        let doc = xml_tree::parse(&xml).ok()?;
        let e = doc.root_element().first_element_child()?;
        let mut out = ValueType::default();
        let num = |n: roxmltree::Node, name: &str| -> Option<u32> {
            n.children()
                .find(|c| c.tag_name().name() == name)?
                .text()?
                .trim()
                .parse()
                .ok()
        };
        for c in e.children().filter(roxmltree::Node::is_element) {
            match c.tag_name().name() {
                "Type" => match c.text()?.trim() {
                    "xs:dateTime" => out.date = true,
                    "xs:decimal" => out.number = true,
                    "xs:string" => out.string = true,
                    "xs:boolean" => out.boolean = true,
                    _ => return None,
                },
                "NumberQualifiers" => {
                    let sign = c
                        .children()
                        .find(|x| x.tag_name().name() == "AllowedSign")?
                        .text()?
                        .trim()
                        .to_owned();
                    out.number_q = Some((
                        num(c, "Digits")?,
                        num(c, "FractionDigits")?,
                        match sign.as_str() {
                            "Nonnegative" => true,
                            "Any" => false,
                            _ => return None,
                        },
                    ));
                }
                "StringQualifiers" => {
                    let allowed = c
                        .children()
                        .find(|x| x.tag_name().name() == "AllowedLength")?
                        .text()?
                        .trim()
                        .to_owned();
                    let fixed = match allowed.as_str() {
                        "Fixed" => true,
                        "Variable" => false,
                        _ => return None,
                    };
                    out.string_q = Some((num(c, "Length")?, fixed));
                }
                "DateQualifiers" => {
                    out.date_parts = Some(
                        c.children()
                            .find(|x| x.tag_name().name() == "DateFractions")?
                            .text()?
                            .trim()
                            .to_owned(),
                    );
                }
                _ => return None,
            }
        }
        Some(out)
    }

    pub fn set_value_type(&mut self, t: &ValueType) {
        let mut xml = String::from("<valueType>");
        for (on, name) in [
            (t.boolean, "xs:boolean"),
            (t.string, "xs:string"),
            (t.date, "xs:dateTime"),
            (t.number, "xs:decimal"),
        ] {
            if on {
                xml.push_str(&format!("<v8:Type>{name}</v8:Type>"));
            }
        }
        if let Some((digits, fraction, nonnegative)) = t.number_q {
            let sign = if nonnegative { "Nonnegative" } else { "Any" };
            xml.push_str(&format!(
                "<v8:NumberQualifiers><v8:Digits>{digits}</v8:Digits><v8:FractionDigits>{fraction}</v8:FractionDigits>\
<v8:AllowedSign>{sign}</v8:AllowedSign></v8:NumberQualifiers>"
            ));
        }
        if let Some((length, fixed)) = t.string_q {
            let allowed = if fixed { "Fixed" } else { "Variable" };
            xml.push_str(&format!(
                "<v8:StringQualifiers><v8:Length>{length}</v8:Length><v8:AllowedLength>{allowed}</v8:AllowedLength>\
</v8:StringQualifiers>"
            ));
        }
        if let Some(parts) = &t.date_parts {
            xml.push_str(&format!(
                "<v8:DateQualifiers><v8:DateFractions>{parts}</v8:DateFractions></v8:DateQualifiers>"
            ));
        }
        xml.push_str("</valueType>");
        self.set_raw("valueType", xml);
    }

    pub fn font(&self) -> Option<&str> {
        self.items.iter().find_map(|(n, i)| match i {
            FormatItem::Font(s) if n == "font" => Some(s.as_str()),
            _ => None,
        })
    }

    pub fn set_raw(&mut self, name: &str, xml: String) {
        match self.items.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = FormatItem::Raw(xml),
            None => self.items.push((name.to_owned(), FormatItem::Raw(xml))),
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.items.retain(|(n, _)| n != name);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValueType {
    pub date: bool,
    pub number: bool,
    pub string: bool,
    pub boolean: bool,
    pub string_q: Option<(u32, bool)>,
    pub number_q: Option<(u32, u32, bool)>,
    pub date_parts: Option<String>,
}

pub(crate) const NAMESPACES: &str = "xmlns=\"http://v8.1c.ru/8.2/data/spreadsheet\" \
     xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
     xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
     xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

pub(crate) fn wrap(fragment: &str) -> String {
    format!("<w {NAMESPACES}>{fragment}</w>")
}

pub(crate) fn local_text_of(e: roxmltree::Node) -> Vec<(String, String)> {
    e.children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .map(|item| {
            let part = |name: &str| {
                item.children()
                    .find(|n| n.is_element() && n.tag_name().name() == name)
                    .and_then(|n| n.text())
                    .unwrap_or_default()
                    .to_owned()
            };
            (part("lang"), part("content"))
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub fmt: Option<Rc<Format>>,
    pub text: Vec<(String, String)>,
    pub formatted: Vec<(String, String)>,
    pub markup: Option<String>,
    pub empty_text: bool,
    pub parameter: Option<String>,
    pub detail_parameter: Option<String>,
    pub picture_parameter: Option<String>,
    pub values: Vec<(String, Value)>,
    pub details: Value,
    pub shown: Option<String>,
    pub raw_value: Option<String>,
    pub zero_format: bool,
    pub value: Option<Value>,
    pub props: Vec<(&'static str, Value)>,
    pub details_id: Option<u32>,
}

impl Cell {
    pub fn plain_text(&self) -> String {
        if self.text.is_empty() && !self.formatted.is_empty() {
            return self.formatted_text();
        }
        self.text
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| self.text.first())
            .map(|(_, c)| c.clone())
            .unwrap_or_default()
    }

    fn formatted_text(&self) -> String {
        let item = self
            .formatted
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| self.formatted.iter().find(|(l, _)| !l.is_empty()))
            .map(|(_, c)| c.as_str())
            .unwrap_or_default();
        let mut out = String::with_capacity(item.len());
        let mut in_tag = false;
        for ch in item.chars() {
            match ch {
                '<' => in_tag = true,
                '>' if in_tag => in_tag = false,
                _ if !in_tag => out.push(ch),
                _ => {}
            }
        }
        out
    }

    pub fn fill_type(&self) -> String {
        self.fmt
            .as_ref()
            .map_or_else(|| "Text".into(), |f| f.fill_type())
    }

    pub fn param_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        let fill = self.fill_type();
        if fill == "Parameter" {
            out.extend(self.parameter.clone());
        }
        if fill == "Template" {
            out.extend(template_names(&self.plain_text()));
        }
        out.extend(self.detail_parameter.clone());
        out.extend(self.picture_parameter.clone());
        out
    }

    pub fn value_of(&self, name: &str) -> Option<&Value> {
        let key = bsl_prim::fold_name(name);
        self.values
            .iter()
            .find(|(n, _)| bsl_prim::fold_name(n) == key)
            .map(|(_, v)| v)
    }

    pub fn set_value(&mut self, name: &str, v: Value) {
        let key = bsl_prim::fold_name(name);
        match self
            .values
            .iter_mut()
            .find(|(n, _)| bsl_prim::fold_name(n) == key)
        {
            Some(slot) => slot.1 = v,
            None => self.values.push((name.to_owned(), v)),
        }
    }

    pub fn prop(&self, en: &str) -> Option<&Value> {
        self.props.iter().find(|(n, _)| *n == en).map(|(_, v)| v)
    }

    pub fn set_prop(&mut self, en: &'static str, v: Value) {
        match self.props.iter_mut().find(|(n, _)| *n == en) {
            Some(slot) => slot.1 = v,
            None => self.props.push((en, v)),
        }
    }

    pub fn fmt_mut(&mut self) -> &mut Format {
        Rc::make_mut(self.fmt.get_or_insert_with(Default::default))
    }
}

pub fn template_names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split('[').skip(1) {
        let Some((name, _)) = part.split_once(']') else {
            continue;
        };
        let name = name.trim();
        let key = bsl_prim::fold_name(name);
        if !name.is_empty() && !out.iter().any(|n| bsl_prim::fold_name(n) == key) {
            out.push(name.to_owned());
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub fmt: Option<Rc<Format>>,
    pub columns_id: Option<String>,
    pub cells: BTreeMap<u32, Cell>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnSet {
    pub id: Option<String>,
    pub size: u32,
    pub items: BTreeMap<u32, Rc<Format>>,
    pub default: Option<Rc<Format>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Rect,
    Rows,
    Columns,
    #[default]
    Table,
}

impl Kind {
    pub fn xml(self) -> &'static str {
        match self {
            Kind::Rect => "Rectangle",
            Kind::Rows => "Rows",
            Kind::Columns => "Columns",
            Kind::Table => "Table",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub kind: Kind,
    pub top: u32,
    pub bottom: u32,
    pub left: u32,
    pub right: u32,
    pub columns_id: Option<String>,
}

impl Area {
    pub fn rect(top: u32, left: u32, bottom: u32, right: u32) -> Area {
        Area {
            kind: Kind::Rect,
            top,
            bottom,
            left,
            right,
            columns_id: None,
        }
    }

    pub fn rows_in_order(&self) -> Area {
        let mut a = self.clone();
        if a.kind == Kind::Rows && a.top > a.bottom {
            std::mem::swap(&mut a.top, &mut a.bottom);
        }
        a
    }

    pub fn rows(top: u32, bottom: u32) -> Area {
        Area {
            kind: Kind::Rows,
            top,
            bottom,
            left: 0,
            right: 0,
            columns_id: None,
        }
    }

    pub fn columns(left: u32, right: u32) -> Area {
        Area {
            kind: Kind::Columns,
            top: 0,
            bottom: 0,
            left,
            right,
            columns_id: None,
        }
    }

    pub fn table() -> Area {
        Area {
            kind: Kind::Table,
            top: 0,
            bottom: 0,
            left: 0,
            right: 0,
            columns_id: None,
        }
    }

    pub fn has_rows(&self) -> bool {
        matches!(self.kind, Kind::Rect | Kind::Rows)
    }

    pub fn has_columns(&self) -> bool {
        matches!(self.kind, Kind::Rect | Kind::Columns)
    }

    fn row_in(&self, r: u32) -> bool {
        !self.has_rows() || (self.top..=self.bottom).contains(&r)
    }

    fn col_in(&self, c: u32) -> bool {
        !self.has_columns() || (self.left..=self.right).contains(&c)
    }

    pub fn contains(&self, other: &Area) -> bool {
        let rows = !self.has_rows()
            || (other.has_rows() && self.top <= other.top && other.bottom <= self.bottom);
        let cols = !self.has_columns()
            || (other.has_columns() && self.left <= other.left && other.right <= self.right);
        rows && cols
    }

    pub fn intersect(&self, other: &Area) -> Option<Area> {
        let (top, bottom, has_rows) = match (self.has_rows(), other.has_rows()) {
            (true, true) => (self.top.max(other.top), self.bottom.min(other.bottom), true),
            (true, false) => (self.top, self.bottom, true),
            (false, true) => (other.top, other.bottom, true),
            (false, false) => (0, 0, false),
        };
        let (left, right, has_cols) = match (self.has_columns(), other.has_columns()) {
            (true, true) => (self.left.max(other.left), self.right.min(other.right), true),
            (true, false) => (self.left, self.right, true),
            (false, true) => (other.left, other.right, true),
            (false, false) => (0, 0, false),
        };
        if (has_rows && top > bottom) || (has_cols && left > right) {
            return None;
        }
        let kind = match (has_rows, has_cols) {
            (true, true) => Kind::Rect,
            (true, false) => Kind::Rows,
            (false, true) => Kind::Columns,
            (false, false) => Kind::Table,
        };
        Some(Area {
            kind,
            top,
            bottom,
            left,
            right,
            columns_id: self.columns_id.clone().or_else(|| other.columns_id.clone()),
        })
    }

    fn shifted(&self, rows: u32, cols: u32) -> Area {
        let mut a = self.clone();
        if a.has_rows() {
            a.top = a.top.saturating_add(rows);
            a.bottom = a.bottom.saturating_add(rows);
        }
        if a.has_columns() {
            a.left = a.left.saturating_add(cols);
            a.right = a.right.saturating_add(cols);
        }
        a
    }
}

pub fn parse_address(s: &str) -> Option<Area> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let (a, b) = match s.split_once(':') {
        Some((a, b)) => (a.to_owned(), Some(b.to_owned())),
        None => (s, None),
    };
    let first = parse_point(&a)?;
    let second = match b {
        Some(b) => parse_point(&b)?,
        None => first,
    };
    let one = |n: u32| n.saturating_sub(1);
    match (first, second) {
        ((Some(r1), Some(c1)), (Some(r2), Some(c2))) => Some(Area::rect(
            one(r1.min(r2)),
            one(c1.min(c2)),
            one(r1.max(r2)),
            one(c1.max(c2)),
        )),
        ((Some(r1), None), (Some(r2), None)) => Some(Area::rows(one(r1.min(r2)), one(r1.max(r2)))),
        ((None, Some(c1)), (None, Some(c2))) => {
            Some(Area::columns(one(c1.min(c2)), one(c1.max(c2))))
        }
        _ => None,
    }
}

type Point = (Option<u32>, Option<u32>);

fn parse_point(s: &str) -> Option<Point> {
    let mut row = None;
    let mut col = None;
    let mut chars = s.chars().peekable();
    let mut seen = false;
    while let Some(c) = chars.next() {
        let is_row = matches!(c, 'R' | 'r');
        let is_col = matches!(c, 'C' | 'c');
        if !is_row && !is_col {
            return None;
        }
        let mut digits = String::new();
        while let Some(d) = chars.peek().copied().filter(char::is_ascii_digit) {
            digits.push(d);
            chars.next();
        }
        let n: u32 = digits.parse().ok()?;
        let n = n.max(1);
        if is_row && row.is_none() && col.is_none() {
            row = Some(n);
        } else if is_col && col.is_none() {
            col = Some(n);
        } else {
            return None;
        }
        seen = true;
    }
    seen.then_some((row, col))
}

#[derive(Clone, Debug)]
pub struct Named {
    pub name: String,
    pub area: Area,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Merge {
    pub row: Option<u32>,
    pub col: Option<u32>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub languages: Option<String>,
    pub columns: Vec<ColumnSet>,
    pub rows: BTreeMap<u32, Row>,
    pub height: u32,
    pub template_mode: bool,
    pub default_format: Option<Rc<Format>>,
    pub named: Vec<Named>,
    pub merges: Vec<Merge>,
    pub other: Vec<(String, String)>,
    pub cursor: Option<(u32, u32)>,
    pub part: Kind,
    pub composed: bool,
    pub drawing_places: Vec<DrawingPlace>,
    pub whole: bool,
    pub content_rows: Option<u32>,
    pub row_contents: Option<Rc<BTreeMap<u32, Option<String>>>>,
    pub pictures: Vec<PictureDrawing>,
    pub last_drawing: u32,
    pub row_groups: Vec<RowGroup>,
    pub settings: crate::settings::Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowGroup {
    pub start: u32,
    pub end: u32,
    pub level: u32,
    pub title: Option<(String, String)>,
    pub collapsed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupRefusal {
    PartialOverlap,
}

#[derive(Clone, Debug)]
pub struct PictureDrawing {
    pub id: u32,
    pub name: Option<String>,
    pub place: DrawingPlace,
    pub auto_size: bool,
    pub picture_size: String,
    pub z_order: u32,
    pub picture_index: u32,
    pub picture: Option<SheetPicture>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetPicture {
    pub data: std::sync::Arc<[u8]>,
    pub transparent: bool,
    pub pixel: (i32, i32),
}

impl SheetPicture {
    pub const NO_PIXEL: (i32, i32) = (-1, -1);
}

#[derive(Clone, Debug)]
pub struct DrawingPlace {
    pub begin_row: u32,
    pub begin_row_offset: u32,
    pub end_row: u32,
    pub end_row_offset: u32,
    pub begin_col: u32,
    pub begin_col_offset: u32,
    pub end_col: u32,
    pub end_col_offset: u32,
    pub fmt: Option<Rc<Format>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellLook {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub align: Option<String>,
}

impl Sheet {
    pub fn cell_formats(&self, row: u32, col: u32) -> Vec<&Format> {
        let mut out: Vec<&Format> = Vec::new();
        let r = self.rows.get(&row);
        if let Some(f) = r
            .and_then(|r| r.cells.get(&col))
            .and_then(|c| c.fmt.as_deref())
        {
            out.push(f);
        }
        if let Some(f) = r.and_then(|r| r.fmt.as_deref()) {
            out.push(f);
        }
        if let Some(set) = self.column_set(r.and_then(|r| r.columns_id.as_deref()))
            && let Some(f) = set.items.get(&col).or(set.default.as_ref())
        {
            out.push(f);
        }
        if let Some(f) = self.default_format.as_deref() {
            out.push(f);
        }
        out
    }

    pub fn cell_look(&self, row: u32, col: u32) -> CellLook {
        let formats = self.cell_formats(row, col);
        let font = formats.iter().find_map(|f| f.font()).unwrap_or_default();
        let flag = |name: &str| {
            xml_tree::parse(font)
                .ok()
                .and_then(|d| d.root_element().attribute(name).map(|v| v == "true"))
                .unwrap_or(false)
        };
        CellLook {
            bold: flag("bold"),
            italic: flag("italic"),
            underline: flag("underline"),
            align: formats.iter().find_map(|f| f.text("horizontalAlignment")),
        }
    }

    pub fn default_columns(&self) -> Option<&ColumnSet> {
        self.columns.first().filter(|c| c.id.is_none())
    }

    pub fn columns_in_use(&self, set: Option<&ColumnSet>, id: Option<&str>) -> u32 {
        let cells = self
            .rows
            .values()
            .filter(|r| r.columns_id.as_deref() == id)
            .filter_map(|r| r.cells.keys().next_back())
            .map(|c| c.saturating_add(1));
        let named = self
            .named
            .iter()
            .filter(|n| id.is_none() && n.area.has_columns())
            .map(|n| n.area.right.saturating_add(1));
        cells
            .chain(named)
            .chain(set.map(|s| s.size))
            .max()
            .unwrap_or(0)
    }

    pub fn column_set(&self, id: Option<&str>) -> Option<&ColumnSet> {
        match id {
            None => self.default_columns(),
            Some(id) => self.columns.iter().find(|c| c.id.as_deref() == Some(id)),
        }
    }

    pub fn width(&self) -> u32 {
        let cells = self
            .rows
            .values()
            .filter_map(|r| r.cells.keys().next_back())
            .map(|c| c.saturating_add(1))
            .max()
            .unwrap_or(0);
        cells.max(self.default_columns().map_or(0, |c| c.size))
    }

    pub fn find_picture(&self, name: &str) -> Option<&PictureDrawing> {
        let key = bsl_prim::fold_name(name.trim());
        self.pictures.iter().find(|d| {
            d.name
                .as_ref()
                .is_some_and(|n| bsl_prim::fold_name(n) == key)
        })
    }

    pub fn find_drawing(&self, name: &str) -> Option<&PictureDrawing> {
        let key = bsl_prim::fold_name(name);
        self.pictures
            .iter()
            .find(|d| {
                d.name
                    .as_ref()
                    .is_some_and(|n| bsl_prim::fold_name(n) == key)
            })
            .or_else(|| {
                self.pictures
                    .iter()
                    .find(|d| bsl_prim::fold_name(&format!("D{}", d.id)) == key)
            })
    }

    pub fn retain_drawings(&mut self, keep: impl Fn(&PictureDrawing) -> bool) {
        let gone = self
            .pictures
            .iter()
            .filter(|d| !keep(d))
            .map(|d| d.id)
            .max();
        self.last_drawing = self.last_drawing.max(gone.unwrap_or(0));
        self.pictures.retain(keep);
    }

    pub fn find_named(&self, name: &str) -> Option<&Named> {
        let key = bsl_prim::fold_name(name.trim());
        self.named
            .iter()
            .find(|n| bsl_prim::fold_name(&n.name) == key)
    }

    pub fn resolve(&self, name: &str) -> Option<(Area, String)> {
        if let Some((a, b)) = name.split_once('|') {
            let (a, _) = self.resolve(a)?;
            let (b, _) = self.resolve(b)?;
            return Some((a.intersect(&b)?, String::new()));
        }
        if let Some(n) = self.find_named(name) {
            return Some((n.area.clone(), n.name.clone()));
        }
        parse_address(name).map(|a| (a, String::new()))
    }

    pub fn cell(&self, r: u32, c: u32) -> Option<&Cell> {
        self.rows.get(&r)?.cells.get(&c)
    }

    pub fn cell_mut(&mut self, r: u32, c: u32) -> &mut Cell {
        self.height = self.height.max(r.saturating_add(1));
        self.rows.entry(r).or_default().cells.entry(c).or_default()
    }

    pub fn cells_in(&self, a: &Area) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (r, row) in &self.rows {
            if !a.row_in(*r) {
                continue;
            }
            for c in row.cells.keys() {
                if a.col_in(*c) {
                    out.push((*r, *c));
                }
            }
        }
        out
    }

    fn merge_head(&self, r: u32, c: u32) -> (u32, u32) {
        let over = |from: Option<u32>, more: u32, at: u32| {
            from.is_none_or(|f| (f..=f.saturating_add(more)).contains(&at))
        };
        (self.merges.iter())
            .find(|m| over(m.row, m.height, r) && over(m.col, m.width, c))
            .map_or((r, c), |m| (m.row.unwrap_or(r), m.col.unwrap_or(c)))
    }

    pub fn search_order(
        &self,
        area: Option<&Area>,
        start: Option<&Area>,
        by_rows: bool,
        forward: bool,
    ) -> Vec<(u32, u32)> {
        let one = |a: &Area| a.kind == Kind::Rect && a.top == a.bottom && a.left == a.right;
        let head = area
            .filter(|a| one(a))
            .map(|a| self.merge_head(a.top, a.left));
        let inside = |r: u32, c: u32| match (head, area) {
            (Some(h), _) => h == (r, c),
            (None, Some(a)) => a.row_in(r) && a.col_in(c),
            (None, None) => r < self.height && c < self.width(),
        };
        let key = |(r, c): (u32, u32)| if by_rows { (r, c) } else { (c, r) };
        let from = start
            .map(|s| self.first_cell(s))
            .map(|(r, c)| self.merge_head(r, c))
            .filter(|(r, c)| inside(*r, *c))
            .map(key);
        let mut out: Vec<(u32, u32)> = (self.rows.iter())
            .flat_map(|(r, row)| row.cells.keys().map(move |c| (*r, *c)))
            .filter(|(r, c)| self.merge_head(*r, *c) == (*r, *c) && inside(*r, *c))
            .filter(|at| match from {
                Some(f) if forward => key(*at) > f,
                Some(f) => key(*at) < f,
                None => true,
            })
            .collect();
        out.sort_by_key(|at| key(*at));
        if !forward {
            out.reverse();
        }
        out
    }

    pub fn first_cell(&self, a: &Area) -> (u32, u32) {
        let r = if a.has_rows() { a.top } else { 0 };
        let c = if a.has_columns() { a.left } else { 0 };
        (r, c)
    }

    pub fn write_targets(&self, a: &Area) -> Vec<(u32, u32)> {
        if a.kind == Kind::Rect {
            let mut out = Vec::new();
            for r in a.top..=a.bottom {
                for c in a.left..=a.right {
                    out.push((r, c));
                }
            }
            out
        } else {
            self.cells_in(a)
        }
    }

    pub fn param_names(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for row in self.rows.values() {
            for cell in row.cells.values() {
                for name in cell.param_names() {
                    let key = bsl_prim::fold_name(&name);
                    if !out.iter().any(|n| bsl_prim::fold_name(n) == key) {
                        out.push(name);
                    }
                }
            }
        }
        out
    }

    pub fn set_param(&mut self, name: &str, v: &Value) {
        let key = bsl_prim::fold_name(name);
        for row in self.rows.values_mut() {
            for cell in row.cells.values_mut() {
                if cell
                    .param_names()
                    .iter()
                    .any(|n| bsl_prim::fold_name(n) == key)
                {
                    cell.set_value(name, v.clone());
                }
            }
        }
    }

    pub fn param(&self, name: &str) -> Value {
        let key = bsl_prim::fold_name(name);
        for row in self.rows.values() {
            for cell in row.cells.values() {
                if cell
                    .param_names()
                    .iter()
                    .any(|n| bsl_prim::fold_name(n) == key)
                {
                    return cell.value_of(name).cloned().unwrap_or(Value::Undefined);
                }
            }
        }
        Value::Undefined
    }

    pub fn extract(&self, a: &Area) -> Sheet {
        let height = if a.has_rows() {
            a.bottom.saturating_sub(a.top).saturating_add(1)
        } else {
            self.height
        };
        let (dr, dc) = (
            if a.has_rows() { a.top } else { 0 },
            if a.has_columns() { a.left } else { 0 },
        );
        let mut out = Sheet {
            languages: self.languages.clone(),
            height,
            template_mode: self.template_mode,
            default_format: self.default_format.clone(),
            settings: self.settings.of_area(),
            part: a.kind,
            ..Sheet::default()
        };
        if a.has_columns() {
            let set = self.column_set(a.columns_id.as_deref());
            let mut cs = ColumnSet {
                id: None,
                size: a.right.saturating_sub(a.left).saturating_add(1),
                items: BTreeMap::new(),
                default: set.and_then(|s| s.default.clone()),
            };
            if let Some(set) = set {
                for (c, f) in set.items.range(a.left..=a.right) {
                    cs.items.insert(c - dc, f.clone());
                }
            }
            out.columns.push(cs);
        } else {
            out.columns = self.columns.clone();
        }
        let width = self.columns.iter().map(|c| c.size).max().unwrap_or(0);
        let cut = (!a.has_columns() && width > 0).then_some(width);
        for (r, row) in &self.rows {
            if !a.row_in(*r) {
                continue;
            }
            let mut nr = Row {
                fmt: row.fmt.clone(),
                columns_id: if a.has_columns() {
                    None
                } else {
                    row.columns_id.clone()
                },
                cells: BTreeMap::new(),
            };
            for (c, cell) in &row.cells {
                if a.col_in(*c) && cut.is_none_or(|w| *c < w) {
                    nr.cells.insert(c - dc, cell.clone());
                }
            }
            out.rows.insert(r - dr, nr);
        }
        for n in &self.named {
            if a.contains(&n.area) {
                let mut area = n.area.clone();
                if area.has_rows() {
                    area.top -= dr;
                    area.bottom -= dr;
                }
                if area.has_columns() {
                    area.left -= dc;
                    area.right -= dc;
                    if a.has_columns() {
                        area.columns_id = None;
                    }
                }
                out.named.push(Named {
                    name: n.name.clone(),
                    area,
                });
            }
        }
        for d in &self.pictures {
            let p = &d.place;
            let rows = !a.has_rows()
                || (a.row_in(p.begin_row)
                    && (a.row_in(p.end_row)
                        || (p.end_row == a.bottom + 1 && p.end_row_offset == 0)));
            let cols = !a.has_columns()
                || (a.col_in(p.begin_col)
                    && (a.col_in(p.end_col)
                        || (p.end_col == a.right + 1 && p.end_col_offset == 0)));
            if rows && cols {
                let mut d = d.clone();
                d.id = u32::try_from(out.pictures.len() + 1).unwrap_or(u32::MAX);
                d.place.begin_row -= dr;
                d.place.end_row -= dr;
                d.place.begin_col -= dc;
                d.place.end_col -= dc;
                out.pictures.push(d);
            }
        }
        for m in &self.merges {
            let rows = m
                .row
                .map_or(!a.has_rows(), |r| a.row_in(r) && a.row_in(r + m.height));
            let cols = m
                .col
                .map_or(!a.has_columns(), |c| a.col_in(c) && a.col_in(c + m.width));
            if rows && cols {
                out.merges.push(Merge {
                    row: m.row.map(|r| r - dr),
                    col: m.col.map(|c| c - dc),
                    ..*m
                });
            }
        }
        out
    }

    fn adopt_columns(&mut self, set: &ColumnSet) -> Option<String> {
        let same = |a: &ColumnSet, b: &ColumnSet| {
            a.size == b.size && a.items == b.items && a.default == b.default
        };
        match self.columns.first() {
            Some(d) if d.id.is_none() && same(d, set) => return None,
            None if self.rows.is_empty() => {
                self.columns.push(ColumnSet {
                    id: None,
                    ..set.clone()
                });
                return None;
            }
            _ => {}
        }
        if let Some(found) = self
            .columns
            .iter()
            .filter(|c| c.id.is_some())
            .find(|c| same(c, set))
        {
            return found.id.clone();
        }
        let id = match &set.id {
            Some(id) if !self.columns.iter().any(|c| c.id.as_ref() == Some(id)) => id.clone(),
            _ => new_set_id(self.columns.len()),
        };
        if self.columns.first().is_none_or(|c| c.id.is_some()) {
            self.columns.insert(0, ColumnSet::default());
        }
        self.columns.push(ColumnSet {
            id: Some(id.clone()),
            ..set.clone()
        });
        Some(id)
    }

    pub fn output(&mut self, src: &Sheet, join: bool) -> Area {
        let kind = match src.part {
            Kind::Table if join => Kind::Rect,
            Kind::Table => Kind::Rows,
            k => k,
        };
        let empty = self.rows.values().all(|r| r.cells.is_empty()) && self.height == 0;
        let beside = self.cursor.filter(|_| join && kind == Kind::Rect);
        let (top, left) = match (kind, beside) {
            (Kind::Columns, _) => (0, self.width()),
            (_, Some(at)) => at,
            _ => (self.height, 0),
        };
        let columns = empty || kind == Kind::Rows || (!join && kind != Kind::Columns);
        let area = self.place(src, top, left, columns);
        if !empty && (beside.is_some() || kind == Kind::Columns) {
            self.take_widths(src, top, left);
        }
        if !empty && beside.is_none() {
            for (r, row) in &src.rows {
                let target = self.rows.entry(top + r).or_default();
                if target.fmt.is_none() {
                    target.fmt = row.fmt.clone();
                }
            }
        }
        let right = left + src.width();
        if right > self.width() {
            if self.default_columns().is_none() {
                self.columns.insert(0, ColumnSet::default());
            }
            if let Some(set) = self.columns.first_mut() {
                set.size = right;
            }
        }
        match kind {
            Kind::Rows => {
                self.cursor = None;
                Area::rows(area.top, area.bottom)
            }
            Kind::Columns => {
                self.cursor = None;
                Area::columns(area.left, area.right)
            }
            _ => {
                self.cursor = Some((top, area.right.saturating_add(1)));
                area
            }
        }
    }

    fn take_widths(&mut self, src: &Sheet, top: u32, left: u32) {
        let Some(own) = src.default_columns().cloned() else {
            return;
        };
        let id = self.rows.get(&top).and_then(|r| r.columns_id.clone());
        if id.is_none() && self.default_columns().is_none() {
            self.columns.insert(0, ColumnSet::default());
        }
        let Some(set) = self.columns.iter_mut().find(|c| c.id == id) else {
            return;
        };
        for c in 0..src.width() {
            match own.items.get(&c).or(own.default.as_ref()) {
                Some(f) => set.items.insert(left + c, f.clone()),
                None => set.items.remove(&(left + c)),
            };
        }
        set.size = set.size.max(left + src.width());
    }

    pub fn place(&mut self, src: &Sheet, top: u32, left: u32, columns: bool) -> Area {
        let mut ids: Vec<(Option<String>, Option<String>)> = Vec::new();
        let empty = self.rows.values().all(|r| r.cells.is_empty()) && self.height == 0;
        if columns {
            for set in &src.columns {
                if set.id.is_none() && !empty {
                    ids.push((None, None));
                    continue;
                }
                let id = self.adopt_columns(set);
                ids.push((set.id.clone(), id));
            }
        }
        let src_default = src.default_columns().is_some();
        if self.default_format.is_none() {
            self.default_format = src.default_format.clone();
        }
        if self.rows.values().all(|r| r.cells.is_empty()) {
            self.settings.bands = src.settings.bands.clone();
        }
        for (r, row) in &src.rows {
            let target = self.rows.entry(top + r).or_default();
            if columns {
                target.fmt = row.fmt.clone();
                let key = row.columns_id.clone();
                target.columns_id = if key.is_none() && !src_default {
                    None
                } else {
                    ids.iter()
                        .find(|(k, _)| *k == key)
                        .and_then(|(_, v)| v.clone())
                };
            }
            for (c, cell) in &row.cells {
                target.cells.insert(left + c, cell.clone());
            }
        }
        for n in &src.named {
            let area = n.area.shifted(top, left);
            let area = Area {
                columns_id: area.columns_id.as_ref().and_then(|k| {
                    ids.iter()
                        .find(|(s, _)| s.as_ref() == Some(k))
                        .and_then(|(_, v)| v.clone())
                }),
                ..area
            };
            let key = bsl_prim::fold_name(&n.name);
            self.named.retain(|m| bsl_prim::fold_name(&m.name) != key);
            self.named.push(Named {
                name: n.name.clone(),
                area,
            });
        }
        for d in &src.pictures {
            let mut d = d.clone();
            if let Some(name) = &d.name {
                let key = bsl_prim::fold_name(name);
                for p in &mut self.pictures {
                    if p.name
                        .as_ref()
                        .is_some_and(|n| bsl_prim::fold_name(n) == key)
                    {
                        p.name = None;
                    }
                }
            }
            let last = self.pictures.iter().map(|p| p.id).max().unwrap_or(0);
            d.id = last.max(self.last_drawing) + 1;
            d.place.begin_row += top;
            d.place.end_row += top;
            d.place.begin_col += left;
            d.place.end_col += left;
            self.pictures.push(d);
        }
        for m in &src.merges {
            self.merges.push(Merge {
                row: m.row.map(|r| r + top),
                col: m.col.map(|c| c + left),
                ..*m
            });
        }
        let h = src.height.max(1);
        let w = src.width().max(1);
        self.height = self.height.max(top + src.height);
        Area::rect(top, left, top + h - 1, left + w - 1)
    }

    pub fn group_rows(&mut self, start: u32, end: u32) -> Result<Option<usize>, GroupRefusal> {
        if self
            .row_groups
            .iter()
            .any(|g| g.start == start && g.end == end)
        {
            return Ok(None);
        }
        let mut level = 0u32;
        for g in &self.row_groups {
            let inside = start <= g.start && g.end <= end;
            let around = g.start <= start && end <= g.end;
            let crosses = g.start <= end && start <= g.end;
            if around {
                level += 1;
            } else if crosses && !inside {
                return Err(GroupRefusal::PartialOverlap);
            }
        }
        for g in &mut self.row_groups {
            if start <= g.start && g.end <= end {
                g.level += 1;
            }
        }
        let at = self
            .row_groups
            .partition_point(|g| (g.start, g.level) < (start, level));
        self.row_groups.insert(
            at,
            RowGroup {
                start,
                end,
                level,
                title: None,
                collapsed: false,
            },
        );
        Ok(Some(at))
    }

    pub fn under_merge(&self, r: u32, c: u32) -> bool {
        self.merges.iter().any(|m| {
            let rows = m
                .row
                .is_none_or(|t| (t..=t.saturating_add(m.height)).contains(&r));
            let columns = m
                .col
                .is_none_or(|l| (l..=l.saturating_add(m.width)).contains(&c));
            rows && columns && (r, c) != (m.row.unwrap_or(r), m.col.unwrap_or(c))
        })
    }

    pub fn clear(&mut self) {
        self.retain_drawings(|_| false);
        let settings = crate::settings::Settings {
            bands: Default::default(),
            ..std::mem::take(&mut self.settings)
        };
        *self = Sheet {
            languages: self.languages.take(),
            settings,
            last_drawing: self.last_drawing,
            ..Sheet::default()
        };
    }
}

fn new_set_id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012x}")
}
