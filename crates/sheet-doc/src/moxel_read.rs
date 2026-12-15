use crate::model::{Area, Cell, ColumnSet, Format, FormatItem, Kind, Merge, Named, Row, Sheet};
use brace::Node;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fail {
    Format,
    NewVersion,
    Refused(String),
}

type R<T> = Result<T, Fail>;

pub(crate) struct Read<'a> {
    pub sheet: Sheet,
    pub values: Vec<CellValues<'a>>,
    pub refused: Vec<String>,
}

pub(crate) struct CellValues<'a> {
    pub row: u32,
    pub col: u32,
    pub value: Option<&'a Node>,
    pub details: Option<&'a Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Ver(u16, u16, u16);

const MAX_NESTED: u8 = 4;

const ZERO_GUID: &str = "00000000-0000-0000-0000-000000000000";

struct Cur<'a> {
    items: &'a [Node],
    pos: usize,
}

impl<'a> Cur<'a> {
    fn of(n: &'a Node) -> R<Cur<'a>> {
        n.as_list()
            .map(|items| Cur { items, pos: 0 })
            .ok_or(Fail::Format)
    }

    fn more(&self) -> bool {
        self.pos < self.items.len()
    }

    fn left(&self) -> usize {
        self.items.len().saturating_sub(self.pos)
    }

    fn node(&mut self) -> R<&'a Node> {
        let n = self.items.get(self.pos).ok_or(Fail::Format)?;
        self.pos += 1;
        Ok(n)
    }

    fn sub(&mut self) -> R<Cur<'a>> {
        Cur::of(self.node()?)
    }

    fn int(&mut self) -> R<i64> {
        self.node()?.as_i64().ok_or(Fail::Format)
    }

    fn i32(&mut self) -> R<i32> {
        i32::try_from(self.int()?).map_err(|_| Fail::Format)
    }

    fn u16(&mut self) -> R<u16> {
        u16::try_from(self.int()?).map_err(|_| Fail::Format)
    }

    fn u32(&mut self) -> R<u32> {
        u32::try_from(self.int()?).map_err(|_| Fail::Format)
    }

    fn index(&mut self) -> R<usize> {
        usize::try_from(self.int()?).map_err(|_| Fail::Format)
    }

    fn count(&mut self, per: usize) -> R<usize> {
        let n = self.index()?;
        if n.saturating_mul(per) > self.left() {
            return Err(Fail::Format);
        }
        Ok(n)
    }

    fn bool(&mut self) -> R<bool> {
        Ok(self.int()? != 0)
    }

    fn str(&mut self) -> R<&'a str> {
        self.node()?.as_str().ok_or(Fail::Format)
    }

    fn guid(&mut self) -> R<String> {
        self.node()?
            .as_guid()
            .map(|g| g.to_string())
            .ok_or(Fail::Format)
    }
}

#[derive(Default)]
struct Refusals(Vec<String>);

impl Refusals {
    fn add(&mut self, what: &str) {
        if !self.0.iter().any(|w| w == what) {
            self.0.push(what.to_owned());
        }
    }
}

fn local_string(n: &Node) -> R<Vec<(String, String)>> {
    let mut c = Cur::of(n)?;
    if c.u32()? == 0 {
        return Ok(Vec::new());
    }
    let count = c.count(1)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut pair = c.sub()?;
        let lang = pair.str()?;
        let text = pair.str()?;
        if !text.is_empty() {
            out.push((lang.to_owned(), text.to_owned()));
        }
    }
    Ok(out)
}

fn formatted_string(n: &Node) -> R<Vec<(String, String)>> {
    let mut c = Cur::of(n)?;
    if c.u32()? == 0 {
        return Ok(Vec::new());
    }
    local_string(c.node()?)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct FormatRec(BTreeMap<u8, i32>);

impl FormatRec {
    fn read(n: &Node) -> R<FormatRec> {
        let mut c = Cur::of(n)?;
        let mask = u64::try_from(c.int()?).map_err(|_| Fail::Format)? & 0xffff_ffff_ffff;
        let mut out = BTreeMap::new();
        for bit in 0u8..48 {
            if mask >> bit & 1 == 1 {
                let mut v = c.i32()?;
                if (bit == 14 && !(0..=3).contains(&v)) || (bit == 15 && !(0..=2).contains(&v)) {
                    v = 0;
                }
                out.insert(bit, v);
            }
        }
        Ok(FormatRec(out))
    }

    fn fill(&self) -> i32 {
        self.0.get(&15).copied().unwrap_or(0)
    }

    fn is_new_default(&self) -> bool {
        self.0.len() == 1 && self.0.get(&7) == Some(&72)
    }
}

enum Field {
    Int,
    Bool,
    NotBool,
    Enum(&'static [(i32, &'static str)]),
    FormatString,
    Uuid,
    Mask,
}

const H_ALIGN: &[(i32, &str)] = &[
    (0, "Left"),
    (2, "Right"),
    (4, "Justify"),
    (5, "Auto"),
    (6, "Center"),
];
const V_ALIGN: &[(i32, &str)] = &[(0, "Top"), (8, "Bottom"), (24, "Center")];
const PATTERN: &[(i32, &str)] = &[
    (0, "Solid"),
    (1, "Pattern1"),
    (2, "Pattern2"),
    (3, "Pattern3"),
    (4, "Pattern4"),
    (5, "Pattern5"),
    (6, "Pattern6"),
    (7, "Pattern7"),
    (8, "Pattern8"),
    (9, "Pattern9"),
    (10, "Pattern10"),
    (11, "Pattern11"),
    (12, "Pattern12"),
    (13, "Pattern13"),
    (14, "Pattern14"),
    (15, "Pattern15"),
    (16, "Pattern16"),
    (17, "Pattern17"),
    (255, "WithoutPattern"),
];
const TEXT_PLACEMENT: &[(i32, &str)] = &[(0, "Auto"), (1, "Cut"), (2, "Block"), (3, "Wrap")];
const FILL_TYPE: &[(i32, &str)] = &[(0, "Text"), (1, "Parameter"), (2, "Template")];
const DETAILS_USE: &[(i32, &str)] = &[(0, "Cell"), (1, "Row"), (2, "WithoutProcessing")];
const COLUMN_SIZE_CHANGE: &[(i32, &str)] = &[(0, "Normal"), (1, "QuickChange")];
const PICTURE_SIZE: &[(i32, &str)] = &[
    (0, "RealSize"),
    (1, "Stretch"),
    (2, "Proportionally"),
    (3, "Tile"),
    (4, "AutoSize"),
    (5, "RealSizeIgnoreScale"),
    (6, "AutoSizeIgnoreScale"),
    (7, "ByFontSize"),
];
const TEXT_POSITION: &[(i32, &str)] = &[
    (0, "Left"),
    (1, "Right"),
    (2, "Top"),
    (3, "Bottom"),
    (4, "OnTop"),
    (5, "Auto"),
];
const HIGHLIGHT: &[(i32, &str)] = &[(0, "Auto"), (1, "Cell"), (2, "Row"), (3, "DontHighlight")];
const SHOW_EDIT: &[(i32, &str)] = &[(0, "Auto"), (1, "AsInputField"), (2, "Regular")];

const FIELDS: &[(u8, &str, Field)] = &[
    (6, "height", Field::Int),
    (7, "width", Field::Int),
    (40, "autoWidthCalculation", Field::Bool),
    (41, "widthWeightFactor", Field::Int),
    (8, "horizontalAlignment", Field::Enum(H_ALIGN)),
    (9, "verticalAlignment", Field::Enum(V_ALIGN)),
    (12, "pattern", Field::Enum(PATTERN)),
    (14, "textPlacement", Field::Enum(TEXT_PLACEMENT)),
    (15, "fillType", Field::Enum(FILL_TYPE)),
    (16, "protection", Field::NotBool),
    (17, "hidden", Field::Bool),
    (18, "textOrientation", Field::Int),
    (19, "detailsUse", Field::Enum(DETAILS_USE)),
    (20, "bySelectedColumns", Field::Bool),
    (21, "markNegatives", Field::Bool),
    (22, "containsValue", Field::Bool),
    (24, "format", Field::FormatString),
    (25, "controlType", Field::Uuid),
    (26, "hyperLink", Field::Bool),
    (27, "quickDrag", Field::Bool),
    (28, "autoMarkIncomplete", Field::Bool),
    (29, "markIncomplete", Field::Bool),
    (30, "indent", Field::Int),
    (31, "autoIndent", Field::Int),
    (32, "editFormat", Field::FormatString),
    (33, "columnSizeChange", Field::Enum(COLUMN_SIZE_CHANGE)),
    (34, "mask", Field::Mask),
    (38, "pictureSizeMode", Field::Enum(PICTURE_SIZE)),
    (36, "picHorizontalAlignment", Field::Enum(H_ALIGN)),
    (37, "picVerticalAlignment", Field::Enum(V_ALIGN)),
    (39, "textPosition", Field::Enum(TEXT_POSITION)),
    (42, "leftMargin", Field::Int),
    (43, "topMargin", Field::Int),
    (44, "rightMargin", Field::Int),
    (45, "bottomMargin", Field::Int),
    (46, "highlightMode", Field::Enum(HIGHLIGHT)),
    (47, "showEditMode", Field::Enum(SHOW_EDIT)),
];

fn refused_field(bit: u8) -> Option<&'static str> {
    Some(match bit {
        0 => "шрифт формата",
        1..=4 => "границы формата",
        5 | 10 | 11 | 13 => "цвета формата",
        23 => "тип значения формата",
        35 => "картинка формата",
        _ => return None,
    })
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn local_xml(tag: &str, items: &[(String, String)]) -> String {
    if items.is_empty() {
        return format!("<{tag}/>");
    }
    let mut out = format!("<{tag}>");
    for (lang, content) in items {
        out.push_str(&format!(
            "<v8:item><v8:lang>{}</v8:lang><v8:content>{}</v8:content></v8:item>",
            esc(lang),
            esc(content)
        ));
    }
    out.push_str(&format!("</{tag}>"));
    out
}

struct Tables {
    strings: Vec<Vec<(String, String)>>,
    uuids: Vec<String>,
    masks: Vec<Vec<(String, String)>>,
}

fn format_of(rec: &FormatRec, t: &Tables, refused: &mut Refusals) -> R<Format> {
    for bit in rec.0.keys() {
        if let Some(what) = refused_field(*bit) {
            refused.add(what);
        } else if !FIELDS.iter().any(|(b, _, _)| b == bit) {
            refused.add(&format!("поле формата {bit}"));
        }
    }
    let mut f = Format::default();
    for (bit, name, field) in FIELDS {
        let Some(&v) = rec.0.get(bit) else { continue };
        let text = match field {
            Field::Int => format!("<{name}>{v}</{name}>"),
            Field::Bool => format!("<{name}>{}</{name}>", v != 0),
            Field::NotBool => format!("<{name}>{}</{name}>", v != 1),
            Field::Enum(values) => match values.iter().find(|(n, _)| *n == v) {
                Some((_, s)) => format!("<{name}>{s}</{name}>"),
                None => {
                    refused.add(&format!("значение {v} поля формата {name}"));
                    continue;
                }
            },
            Field::FormatString | Field::Mask => {
                let table = if matches!(field, Field::Mask) {
                    &t.masks
                } else {
                    &t.strings
                };
                let items = usize::try_from(v)
                    .ok()
                    .and_then(|i| table.get(i))
                    .ok_or(Fail::Format)?;
                local_xml(name, items)
            }
            Field::Uuid => {
                let id = usize::try_from(v)
                    .ok()
                    .and_then(|i| t.uuids.get(i))
                    .ok_or(Fail::Format)?;
                format!("<{name}>{id}</{name}>")
            }
        };
        f.items.push(((*name).to_owned(), FormatItem::Raw(text)));
    }
    Ok(f)
}

#[derive(Default)]
struct RawCell<'a> {
    mask: u32,
    format: usize,
    value: Option<&'a Node>,
    details: Option<&'a Node>,
    detail_parameter: Option<String>,
    picture_parameter: Option<String>,
    text: Option<Vec<(String, String)>>,
    formatted: Option<Vec<(String, String)>>,
}

const CELL_BITS: u32 = 0x7f;

fn read_cell<'a>(n: &'a Node, v: Ver, refused: &mut Refusals) -> R<RawCell<'a>> {
    let mut c = Cur::of(n)?;
    let mut cell = RawCell {
        mask: c.u32()?,
        format: c.index()?,
        ..RawCell::default()
    };
    let mask = cell.mask;
    if mask & !CELL_BITS != 0 {
        refused.add(&format!("ячейка с признаками {mask}"));
    }
    if mask & 1 != 0 && c.bool()? {
        c.node()?;
        refused.add("элемент управления ячейки");
    }
    if mask & 2 != 0 {
        cell.value = Some(c.node()?);
    }
    if mask & 4 != 0 {
        cell.details = Some(c.node()?);
    }
    if mask & 8 != 0 {
        cell.detail_parameter = Some(c.str()?.to_owned());
    }
    if mask & 64 != 0 {
        cell.picture_parameter = Some(c.str()?.to_owned());
    }
    if mask & 16 != 0 {
        cell.text = Some(local_string(c.node()?)?);
    }
    if mask & 32 != 0 {
        let note = local_string(c.node()?)?;
        let drawing = c.bool()?;
        if drawing {
            c.sub()?;
        }
        if drawing || !note.is_empty() {
            refused.add("примечание ячейки");
        }
    }
    if mask & 16 != 0 && c.more() {
        let has = if v >= Ver(8, 1, 10) { c.bool()? } else { true };
        if has {
            cell.formatted = Some(formatted_string(c.node()?)?);
        }
    }
    Ok(cell)
}

struct RawColumns {
    size: i32,
    format: usize,
    id: String,
    items: Vec<(i32, usize)>,
}

fn read_columns(n: &Node) -> R<RawColumns> {
    let mut c = Cur::of(n)?;
    let size = c.i32()?;
    let format = c.index()?;
    let id = c.guid()?;
    let count = c.count(2)?;
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        items.push((c.i32()?, c.index()?));
    }
    Ok(RawColumns {
        size,
        format,
        id,
        items,
    })
}

fn read_area(n: &Node, refused: &mut Refusals) -> R<Option<Area>> {
    let mut c = Cur::of(n)?;
    let ty = c.i32()?;
    let mut part = || -> R<u32> { Ok(u32::try_from(c.i32()?.max(0)).unwrap_or(0)) };
    let (left, top, right, bottom) = (part()?, part()?, part()?, part()?);
    let id = c.guid()?;
    let kind = match ty {
        0 => Kind::Table,
        1 => Kind::Rows,
        2 => Kind::Columns,
        3 => Kind::Rect,
        _ => {
            refused.add(&format!("область вида {ty}"));
            return Ok(None);
        }
    };
    let mut a = match kind {
        Kind::Rect => Area::rect(top, left, bottom, right),
        Kind::Rows => Area::rows(top, bottom),
        Kind::Columns => Area::columns(left, right),
        Kind::Table => Area::table(),
    };
    if (bottom < top && a.has_rows()) || (right < left && a.has_columns()) {
        return Err(Fail::Format);
    }
    a.columns_id = (id != ZERO_GUID).then_some(id);
    Ok(Some(a))
}

fn read_merge(n: &Node, refused: &mut Refusals) -> R<Option<Merge>> {
    let mut c = Cur::of(n)?;
    let (c1, r1, c2, r2) = (c.i32()?, c.i32()?, c.i32()?, c.i32()?);
    let kind = c.i32()?;
    if c.more() {
        let id = c.guid()?;
        if id != ZERO_GUID {
            refused.add("объединение в наборе колонок");
        }
    }
    if kind != 0 {
        refused.add("отмена объединения");
        return Ok(None);
    }
    let start = |a: i32| -> R<Option<u32>> {
        match a {
            -1 => Ok(None),
            a => u32::try_from(a).map(Some).map_err(|_| Fail::Format),
        }
    };
    let span = |a: i32, b: i32| -> R<u32> {
        if a == -1 {
            return Ok(0);
        }
        u32::try_from(i64::from(b) - i64::from(a)).map_err(|_| Fail::Format)
    };
    Ok(Some(Merge {
        row: start(r1)?,
        col: start(c1)?,
        width: span(c1, c2)?,
        height: span(r1, r2)?,
    }))
}

fn check_languages(n: &Node, refused: &mut Refusals) -> R<()> {
    let mut c = Cur::of(n)?;
    let current = c.str()?;
    let default = c.str()?;
    let alias = c.i32()?;
    let count = c.count(3)?;
    let mut langs = Vec::with_capacity(count);
    for _ in 0..count {
        langs.push((c.str()?, c.str()?, c.str()?));
    }
    let flag = if c.more() { c.int()? } else { 0 };
    let none = current.is_empty() && default.is_empty() && alias == 0 && langs.is_empty();
    let default_lang = current == "#"
        && default.is_empty()
        && alias == 1
        && langs == [("#", "Язык по умолчанию", "Язык по умолчанию")];
    if !(none || default_lang) || flag != 0 {
        refused.add("языки документа");
    }
    Ok(())
}

fn check_print(n: &Node, refused: &mut Refusals) -> R<()> {
    let mut outer = Cur::of(n)?;
    let mut c = outer.sub()?;
    let ver = c.int()?;
    let count = c.count(2)?;
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        let key = c.int()?;
        let value = c.node()?;
        keys.push((key, value));
    }
    let ten = Node::List(vec![Node::str("N"), Node::int(1000)]);
    let default = ver == 0
        && keys.len() == 6
        && keys
            .iter()
            .zip(6..=11)
            .all(|((k, v), want)| *k == want && **v == ten);
    if !default {
        refused.add("параметры печати");
    }
    Ok(())
}

fn check_view(n: &Node, refused: &mut Refusals) -> R<()> {
    let mut c = Cur::of(n)?;
    let ver = c.i32()?;
    let mut nums = vec![c.int()?, c.int()?, c.int()?];
    for _ in 0..7 {
        nums.push(i64::from(c.bool()?));
    }
    for _ in 0..8 {
        nums.push(c.int()?);
    }
    if ver > 0 {
        nums.push(i64::from(c.bool()?));
        nums.push(i64::from(c.bool()?));
    }
    let language = c.str()?;
    let comments = c.bool()?;
    let selections = c.count(1)?;
    for _ in 0..selections {
        read_area(c.node()?, &mut Refusals::default())?;
    }
    let drawings = c.count(1)?;
    for _ in 0..drawings {
        c.u32()?;
    }
    if ver > 1 {
        for _ in 0..3 {
            nums.push(i64::from(c.bool()?));
        }
    }
    if ver > 2 {
        nums.push(c.int()?);
    }
    let default: [i64; 3] = [0, 0, 100];
    let flags: [i64; 7] = [1, 1, 0, 1, 1, 0, 0];
    let is_default = nums.iter().take(3).eq(default.iter())
        && nums.iter().skip(3).take(7).eq(flags.iter())
        && nums.iter().skip(10).all(|n| *n == 0)
        && language.is_empty()
        && !comments
        && selections == 0
        && drawings == 0;
    if !is_default {
        refused.add("настройки просмотра");
    }
    Ok(())
}

fn style_color(id: i64) -> Node {
    Node::List(vec![
        Node::int(4),
        Node::int(3),
        Node::List(vec![Node::int(id)]),
        Node::int(3),
    ])
}

pub(crate) fn read(items: &[Node]) -> R<Read<'_>> {
    let doc = items.first().ok_or(Fail::Format)?;
    let mut refused = Refusals::default();
    let (sheet, values) = document(doc, 0, &mut refused)?;
    Ok(Read {
        sheet,
        values,
        refused: refused.0,
    })
}

type RawRow<'a> = (u32, usize, Vec<(u32, RawCell<'a>)>);

#[allow(
    clippy::too_many_lines,
    reason = "one pass over the sections in their order"
)]
fn document<'a>(n: &'a Node, depth: u8, refused: &mut Refusals) -> R<(Sheet, Vec<CellValues<'a>>)> {
    if depth > MAX_NESTED {
        return Err(Fail::Format);
    }
    let mut c = Cur::of(n)?;
    let v = Ver(c.u16()?, c.u16()?, c.u16()?);
    if v.0 > 8 || (v.0 == 8 && v.1 > 1) {
        return Err(Fail::NewVersion);
    }
    if v < Ver(8, 0, 0) {
        return Err(Fail::Refused(format!(
            "версия формата {}.{}.{}",
            v.0, v.1, v.2
        )));
    }
    check_languages(c.node()?, refused)?;
    let default_format = FormatRec::read(c.node()?)?;
    let mut lines = c.sub()?;
    let n_lines = lines.count(3)?;
    for _ in 0..n_lines {
        lines.int()?;
        lines.sub()?;
        lines.int()?;
    }
    if n_lines > 0 {
        refused.add("линии");
    }
    if c.bool()? {
        c.node()?;
        refused.add("фоновая картинка");
    }
    for _ in 0..6 {
        let h = read_cell(c.node()?, v, refused)?;
        if h.mask != 0 || h.format != 0 {
            refused.add("колонтитулы");
        }
    }
    let template_mode = c.bool()?;
    if c.i32()? != 2 {
        refused.add("направление шага");
    }
    let n_rows = c.count(3)?;
    let mut rows: Vec<RawRow> = Vec::with_capacity(n_rows);
    for _ in 0..n_rows {
        let r = c.i32()?;
        let f = c.index()?;
        let k = c.count(2)?;
        let mut cells = Vec::with_capacity(k);
        for _ in 0..k {
            let col = c.i32()?;
            let cell = read_cell(c.node()?, v, refused)?;
            if let Ok(col) = u32::try_from(col) {
                cells.push((col, cell));
            }
        }
        if let Ok(r) = u32::try_from(r) {
            rows.push((r, f, cells));
        }
    }
    let default_columns = read_columns(c.node()?)?;
    let height = u32::try_from(c.i32()?.max(0)).unwrap_or(0);
    let n_sets = c.count(1)?;
    let mut sets = Vec::with_capacity(n_sets);
    for _ in 0..n_sets {
        sets.push(read_columns(c.node()?)?);
    }
    let n_row_sets = c.count(2)?;
    let mut row_sets = Vec::with_capacity(n_row_sets);
    for _ in 0..n_row_sets {
        row_sets.push((c.i32()?, c.index()?));
    }
    c.int()?;
    let n_drawings = c.count(1)?;
    for _ in 0..n_drawings {
        c.sub()?;
    }
    if n_drawings > 0 {
        refused.add("рисунки");
    }
    for what in ["группировки строк", "группировки колонок"] {
        let n = c.count(2)?;
        for _ in 0..n {
            c.sub()?;
            c.i32()?;
        }
        if n > 0 {
            refused.add(what);
        }
    }
    let n = c.count(1)?;
    for _ in 0..n {
        c.i32()?;
    }
    let m = c.count(2)?;
    for _ in 0..m {
        c.i32()?;
        c.i32()?;
    }
    if n + m > 0 {
        refused.add("разрывы страниц");
    }
    let mut merges = Vec::new();
    for _ in 0..3 {
        let mut list = c.sub()?;
        let n = list.count(1)?;
        for _ in 0..n {
            merges.extend(read_merge(list.node()?, refused)?);
        }
    }
    let mut named = Vec::new();
    let mut list = c.sub()?;
    let n = list.count(2)?;
    for _ in 0..n {
        let name = list.str()?.to_owned();
        let mut item = list.sub()?;
        let ty = item.i32()?;
        let area = match ty {
            1 => read_area(item.node()?, refused)?,
            2 => {
                item.int()?;
                refused.add("именованный рисунок");
                None
            }
            _ => {
                item.node()?;
                refused.add(&format!("именованная область вида {ty}"));
                None
            }
        };
        if item.more() && item.u32()? != 0 {
            refused.add("именованная область встроенной таблицы");
        }
        if let Some(area) = area {
            named.push(Named { name, area });
        }
    }
    if !c.str()?.is_empty() {
        refused.add("имя параметров печати");
    }
    check_print(c.node()?, refused)?;
    let print_area = c.node()?;
    let none = Node::List(vec![
        Node::int(0),
        Node::int(-1),
        Node::int(-1),
        Node::int(-1),
        Node::int(-1),
        Node::atom(ZERO_GUID),
    ]);
    Cur::of(print_area)?;
    if *print_area != none {
        refused.add("область печати");
    }
    let repeat = [c.i32()?, c.i32()?, c.i32()?, c.i32()?];
    if repeat.iter().any(|r| *r != 0) {
        refused.add("повторяемые при печати строки и колонки");
    }
    if c.bool()? {
        c.guid()?;
        refused.add("набор колонок повторяемых колонок");
    }
    let n = c.count(2)?;
    for _ in 0..n {
        c.i32()?;
        read_area(c.node()?, refused)?;
    }
    if n > 0 {
        refused.add("области встроенных таблиц");
    }
    let ui_colors = [c.index()?, c.index()?, c.index()?, c.index()?];
    let n = c.count(1)?;
    let mut format_recs = Vec::with_capacity(n);
    for _ in 0..n {
        format_recs.push(FormatRec::read(c.node()?)?);
    }
    let n = c.count(1)?;
    for _ in 0..n {
        c.sub()?;
    }
    if n > 0 {
        refused.add("шрифты");
    }
    let n = c.count(1)?;
    let mut strings = Vec::with_capacity(n);
    for _ in 0..n {
        strings.push(local_string(c.node()?)?);
    }
    let n = c.count(1)?;
    for _ in 0..n {
        c.node()?;
    }
    if n > 0 {
        refused.add("типы значений");
    }
    let n = c.count(1)?;
    let mut uuids = Vec::with_capacity(n);
    for _ in 0..n {
        uuids.push(c.guid()?);
    }
    let n = c.count(1)?;
    let mut colors = Vec::with_capacity(n);
    for _ in 0..n {
        let color = c.node()?;
        Cur::of(color)?;
        colors.push(color);
    }
    if colors.len() > 2 {
        refused.add("цвета");
    }
    let n = c.count(1)?;
    for _ in 0..n {
        c.node()?;
    }
    if n > 0 {
        refused.add("картинки");
    }
    let styles = [
        style_color(-1),
        style_color(-3),
        style_color(-1),
        style_color(-3),
    ];
    if !ui_colors
        .iter()
        .zip(&styles)
        .all(|(i, want)| colors.get(*i).is_some_and(|c| *c == want))
    {
        refused.add("цвета группировок и заголовков");
    }
    let save_view = c.bool()?;
    let mut view = None;
    if save_view || v == Ver(8, 1, 3) {
        view = Some((c.bool()?, c.node()?));
    }
    if c.count(0)? > 0 {
        return Err(Fail::Refused("встроенные таблицы".into()));
    }
    if v >= Ver(8, 1, 2) && !c.str()?.is_empty() {
        refused.add("имя файла");
    }
    if !save_view && v >= Ver(8, 1, 4) {
        view = Some((c.bool()?, c.node()?));
    }
    if let Some((read_only, settings)) = view {
        if read_only {
            refused.add("только просмотр");
        }
        check_view(settings, refused)?;
    }
    if save_view {
        refused.add("сохранение настроек просмотра");
    }
    if v >= Ver(8, 1, 5) {
        let mut list = c.sub()?;
        let n = list.count(2)?;
        for _ in 0..n {
            list.index()?;
            list.sub()?;
        }
        if n > 0 {
            refused.add("цвета стиля");
        }
    }
    let mut masks = Vec::new();
    if v >= Ver(8, 1, 6) {
        let n = c.count(1)?;
        for _ in 0..n {
            masks.push(local_string(c.node()?)?);
        }
    }
    if v >= Ver(8, 1, 9) {
        if c.bool()? {
            refused.add("фиксированный фон");
        }
        if c.more() && c.bool()? {
            document(c.node()?, depth + 1, refused)?;
            refused.add("основной макет расширения");
        }
        if c.more() && c.int()? != 1 {
            refused.add("способ расширения");
        }
        if c.more() && c.int()? != 0 {
            document(c.node()?, depth + 1, refused)?;
            refused.add("исходный макет");
        }
        if c.more() && c.int()? != 0 {
            refused.add("направление текста");
        }
        if c.more() && c.int()? != 0 {
            refused.add("плотность картинок");
        }
    }

    let tables = Tables {
        strings,
        uuids,
        masks,
    };
    let mut formats = Vec::with_capacity(format_recs.len());
    for rec in &format_recs {
        formats.push(Rc::new(format_of(rec, &tables, refused)?));
    }
    let format = |i: usize| -> R<Option<Rc<Format>>> {
        match i {
            0 => Ok(None),
            i => formats.get(i - 1).cloned().map(Some).ok_or(Fail::Format),
        }
    };
    let fill = |i: usize| -> i32 {
        i.checked_sub(1)
            .and_then(|i| format_recs.get(i))
            .map_or(0, FormatRec::fill)
    };

    let mut sheet = Sheet {
        template_mode,
        height,
        named,
        merges,
        ..Sheet::default()
    };
    if !default_format.is_new_default() {
        sheet.default_format = Some(Rc::new(format_of(&default_format, &tables, refused)?));
    }
    let mut values = Vec::new();
    for (r, f, cells) in rows {
        let mut row = Row {
            fmt: format(f)?,
            ..Row::default()
        };
        for (col, raw) in cells {
            let mut cell = Cell {
                fmt: format(raw.format)?,
                detail_parameter: raw.detail_parameter,
                picture_parameter: raw.picture_parameter,
                formatted: raw.formatted.unwrap_or_default(),
                ..Cell::default()
            };
            if let Some(items) = raw.text {
                if fill(raw.format) == 1 {
                    match items.as_slice() {
                        [] => cell.parameter = Some(String::new()),
                        [(_, name)] => cell.parameter = Some(name.clone()),
                        _ => refused.add("параметр ячейки на нескольких языках"),
                    }
                } else {
                    cell.empty_text = items.is_empty();
                    cell.text = items;
                }
            }
            if raw.value.is_some() || raw.details.is_some() {
                values.push(CellValues {
                    row: r,
                    col,
                    value: raw.value,
                    details: raw.details,
                });
            }
            if row.cells.insert(col, cell).is_some() {
                refused.add("повтор ячейки");
            }
        }
        if sheet.rows.insert(r, row).is_some() {
            refused.add("повтор строки");
        }
    }
    let to_set = |raw: &RawColumns, refused: &mut Refusals| -> R<ColumnSet> {
        if raw.format != 0 {
            refused.add("формат набора колонок");
        }
        let mut set = ColumnSet {
            id: (raw.id != ZERO_GUID).then(|| raw.id.clone()),
            size: u32::try_from(raw.size.max(0)).unwrap_or(0),
            ..ColumnSet::default()
        };
        for (col, f) in &raw.items {
            let f = format(*f)?;
            match (*col, f) {
                (-1, f) => set.default = f,
                (col, Some(f)) => {
                    if let Ok(col) = u32::try_from(col) {
                        set.items.insert(col, f);
                    }
                }
                (_, None) => {}
            }
        }
        Ok(set)
    };
    let default_set = to_set(&default_columns, refused)?;
    if default_set.id.is_some() {
        refused.add("набор колонок по умолчанию с идентификатором");
    }
    let mut extra = Vec::with_capacity(sets.len());
    for raw in &sets {
        let set = to_set(raw, refused)?;
        if set.id.is_none() {
            return Err(Fail::Format);
        }
        extra.push(set);
    }
    for (r, i) in row_sets {
        let id = extra
            .get(i)
            .and_then(|s| s.id.clone())
            .ok_or(Fail::Format)?;
        if let Ok(r) = u32::try_from(r) {
            sheet.rows.entry(r).or_default().columns_id = Some(id);
        }
    }
    let cell_width = sheet
        .rows
        .values()
        .filter_map(|r| r.cells.keys().next_back())
        .map(|c| c.saturating_add(1))
        .max()
        .unwrap_or(0);
    let plain = default_set.id.is_none()
        && default_set.items.is_empty()
        && default_set.default.is_none()
        && default_set.size == cell_width;
    if !(plain && extra.is_empty()) {
        sheet.columns.push(ColumnSet {
            id: None,
            ..default_set
        });
        sheet.columns.extend(extra);
    }
    let last_row = sheet.rows.keys().next_back().map_or(0, |r| r + 1);
    sheet.height = sheet.height.max(last_row);
    Ok((sheet, values))
}
