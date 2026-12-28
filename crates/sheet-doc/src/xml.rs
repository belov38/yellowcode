use crate::model::{Area, Cell, ColumnSet, Format, FormatItem, Kind, Merge, Named, Row, Sheet};
use roxmltree::Node;
use std::rc::Rc;

pub const NS: &str = "http://v8.1c.ru/8.2/data/spreadsheet";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlError(pub String);

impl std::fmt::Display for XmlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "spreadsheet XML: {}", self.0)
    }
}

impl std::error::Error for XmlError {}

fn bad(what: impl Into<String>) -> XmlError {
    XmlError(what.into())
}

const MAX_ROWS: u32 = 1_000_000;
const MAX_COLUMNS: u32 = 16_384;

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn text_of(n: Node) -> String {
    n.text().unwrap_or_default().trim().to_owned()
}

fn num(n: Node, what: &str) -> Result<i64, XmlError> {
    text_of(n)
        .parse()
        .map_err(|_| bad(format!("{what}: not a number")))
}

fn index(n: Node, what: &str, max: u32) -> Result<u32, XmlError> {
    let v = num(n, what)?;
    u32::try_from(v)
        .ok()
        .filter(|v| *v < max)
        .ok_or_else(|| bad(format!("{what} {v} out of range")))
}

fn raw<'i>(src: &'i str, n: Node) -> &'i str {
    src.get(n.range()).unwrap_or_default()
}

pub fn read(text: &str) -> Result<Sheet, XmlError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = xml_tree::parse(text).map_err(|e| bad(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().namespace() != Some(NS) {
        return Err(bad("not a spreadsheet document"));
    }
    let fonts: Vec<&str> = root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "font")
        .map(|n| raw(text, n))
        .collect();
    let lines: Vec<&str> = root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "line")
        .map(|n| raw(text, n))
        .collect();
    let mut formats: Vec<Rc<Format>> = Vec::new();
    for f in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "format")
    {
        let mut fmt = Format::default();
        for item in f.children().filter(Node::is_element) {
            let name = item.tag_name().name();
            let entry = match name {
                "font" => {
                    let i = index(item, "font", u32::MAX)?;
                    let font = fonts
                        .get(i as usize)
                        .ok_or_else(|| bad(format!("font {i} is not in the document")))?;
                    FormatItem::Font((*font).to_owned())
                }
                "border" | "leftBorder" | "topBorder" | "rightBorder" | "bottomBorder"
                | "drawingBorder" => {
                    let i = index(item, name, u32::MAX)?;
                    let line = lines
                        .get(i as usize)
                        .ok_or_else(|| bad(format!("line {i} is not in the document")))?;
                    FormatItem::Line((*line).to_owned())
                }
                _ => FormatItem::Raw(raw(text, item).to_owned()),
            };
            fmt.items.push((name.to_owned(), entry));
        }
        formats.push(Rc::new(fmt));
    }
    let format = |n: Node, what: &str| -> Result<Option<Rc<Format>>, XmlError> {
        let i = index(n, what, u32::MAX)?;
        if i == 0 {
            return Ok(None);
        }
        formats
            .get(i as usize - 1)
            .cloned()
            .map(Some)
            .ok_or_else(|| bad(format!("format {i} is not in the document")))
    };
    let mut sheet = Sheet::default();
    let mut default_columns: Option<ColumnSet> = None;
    let mut sets: Vec<ColumnSet> = Vec::new();
    let mut last_row: Option<u32> = None;
    for n in root.children().filter(Node::is_element) {
        match n.tag_name().name() {
            "languageSettings" => sheet.languages = Some(raw(text, n).to_owned()),
            "columns" => {
                let mut set = ColumnSet {
                    id: child(n, "id").map(text_of),
                    size: child(n, "size")
                        .map_or(Ok(0), |s| index(s, "columns size", MAX_COLUMNS + 1))?,
                    ..ColumnSet::default()
                };
                for item in n
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "columnsItem")
                {
                    let at =
                        child(item, "index").ok_or_else(|| bad("columnsItem without index"))?;
                    let f = match child(item, "column").and_then(|c| child(c, "formatIndex")) {
                        Some(f) => format(f, "column format")?,
                        None => None,
                    };
                    if num(at, "column index")? == -1 {
                        set.default = f;
                    } else if let Some(f) = f {
                        set.items.insert(index(at, "column index", MAX_COLUMNS)?, f);
                    }
                }
                if set.id.is_none() {
                    default_columns = Some(set);
                } else {
                    sets.push(set);
                }
            }
            "rowsItem" => {
                let from = index(
                    child(n, "index").ok_or_else(|| bad("rowsItem without index"))?,
                    "row index",
                    MAX_ROWS,
                )?;
                let to =
                    child(n, "indexTo").map_or(Ok(from), |t| index(t, "row indexTo", MAX_ROWS))?;
                if to < from {
                    return Err(bad("indexTo before index"));
                }
                last_row = Some(last_row.map_or(to, |l| l.max(to)));
                let Some(row) = child(n, "row") else { continue };
                let parsed = read_row(text, row, &format)?;
                for r in from..=to {
                    sheet.rows.insert(r, parsed.clone());
                }
            }
            "templateMode" => sheet.template_mode = text_of(n) == "true",
            "defaultFormatIndex" => sheet.default_format = format(n, "default format")?,
            "height" => sheet.height = index(n, "height", MAX_ROWS + 1)?,
            "merge" => {
                let part = |name: &str| -> Result<u32, XmlError> {
                    child(n, name).map_or(Ok(0), |v| index(v, name, MAX_ROWS))
                };
                let whole = |name: &str| -> Result<Option<u32>, XmlError> {
                    let v = child(n, name).ok_or_else(|| bad(format!("merge without {name}")))?;
                    if num(v, name)? == -1 {
                        Ok(None)
                    } else {
                        index(v, name, MAX_ROWS).map(Some)
                    }
                };
                sheet.merges.push(Merge {
                    row: whole("r")?,
                    col: whole("c")?,
                    width: part("w")?,
                    height: part("h")?,
                });
            }
            "namedItem" if child(n, "area").is_some() => {
                let name = child(n, "name").map(text_of).unwrap_or_default();
                let area =
                    read_area(child(n, "area").ok_or_else(|| bad("namedItem without area"))?)?;
                sheet.named.push(Named { name, area });
            }
            "font" | "line" | "format" => {}
            "baseSheet" | "extensionMethod" => {}
            "languageCode" => sheet.settings.language = Some(text_of(n)),
            "printSettingsName" => sheet.settings.name = Some(text_of(n)),
            "printSettings" => sheet.settings.print = Some(texts_of(n)),
            "viewSettings" => sheet.settings.view = Some(texts_of(n)),
            "printArea" => sheet.settings.print_area = Some(read_area(n)?),
            name @ ("repeatRows" | "repeatColumns") => {
                let rows = name == "repeatRows";
                let (from, to) = if rows {
                    ("beginRow", "endRow")
                } else {
                    ("beginColumn", "endColumn")
                };
                let at = |part: &str| child(n, part).map_or(Ok(0), |v| index(v, part, MAX_ROWS));
                let pair = Some((at(from)?, at(to)?));
                if rows {
                    sheet.settings.repeat_rows = pair;
                } else {
                    sheet.settings.repeat_columns = pair;
                }
            }
            "output" => sheet.settings.output = Some(text_of(n)),
            "readOnly" => sheet.settings.read_only = text_of(n) == "true",
            "protection" => sheet.settings.protection = text_of(n) == "true",
            "totalsBelow" => sheet.settings.totals[0] = text_of(n) == "true",
            "totalsRight" => sheet.settings.totals[1] = text_of(n) == "true",
            other => match crate::settings::BANDS.iter().position(|b| *b == other) {
                Some(i) => {
                    let cell = read_cell(text, n, &format)?;
                    if let Some(slot) = sheet.settings.bands.get_mut(i) {
                        *slot = Some(cell);
                    }
                }
                None => sheet
                    .other
                    .push((other.to_owned(), raw(text, n).to_owned())),
            },
        }
    }
    if default_columns.is_some() || !sets.is_empty() {
        sheet.columns.push(default_columns.unwrap_or_default());
        sheet.columns.extend(sets);
    }
    if let Some(pictures) = read_pictures(root, &format)? {
        let named_drawing = |raw: &str| raw.contains("NamedItemDrawing");
        sheet.other.retain(|(n, raw)| {
            !(n == "drawing" || n == "picture" || (n == "namedItem" && named_drawing(raw)))
        });
        sheet.pictures = pictures;
    }
    sheet.height = sheet.height.max(last_row.map_or(0, |l| l + 1));
    Ok(sheet)
}

pub(crate) fn take_view(sheet: &mut Sheet) {
    let Some((at, raw)) = sheet
        .other
        .iter()
        .enumerate()
        .find_map(|(i, (n, raw))| (n == "viewSettings").then_some((i, raw)))
    else {
        return;
    };
    let xml = crate::model::wrap(raw);
    let read = xml_tree::parse(&xml)
        .ok()
        .and_then(|d| d.root_element().first_element_child().map(texts_of));
    if let Some(view) = read {
        sheet.settings.view = Some(view);
        sheet.other.remove(at);
    }
}

fn texts_of(n: Node) -> Vec<(String, String)> {
    n.children()
        .filter(Node::is_element)
        .map(|c| (c.tag_name().name().to_owned(), text_of(c)))
        .collect()
}

type FormatOf<'f> = dyn Fn(Node, &str) -> Result<Option<Rc<Format>>, XmlError> + 'f;

const PICTURE_FIELDS: [&str; 15] = [
    "drawingType",
    "id",
    "formatIndex",
    "beginRow",
    "beginRowOffset",
    "endRow",
    "endRowOffset",
    "beginColumn",
    "beginColumnOffset",
    "endColumn",
    "endColumnOffset",
    "autoSize",
    "pictureSize",
    "zOrder",
    "pictureIndex",
];

fn read_pictures(
    root: Node,
    format: &FormatOf,
) -> Result<Option<Vec<crate::model::PictureDrawing>>, XmlError> {
    let elements = |name: &'static str| {
        root.children()
            .filter(move |n| n.is_element() && n.tag_name().name() == name)
    };
    let table: Vec<Node> = elements("picture").collect();
    let mut out = Vec::new();
    for d in elements("drawing") {
        let fields: Vec<Node> = d.children().filter(Node::is_element).collect();
        if fields.len() != PICTURE_FIELDS.len()
            || fields
                .iter()
                .zip(PICTURE_FIELDS)
                .any(|(f, name)| f.tag_name().name() != name)
            || child(d, "drawingType").map(text_of).as_deref() != Some("Picture")
        {
            return Ok(None);
        }
        let field =
            |name: &str| child(d, name).ok_or_else(|| bad(format!("drawing without {name}")));
        let at = |name: &str, max: u32| -> Result<u32, XmlError> { index(field(name)?, name, max) };
        let picture_index = at("pictureIndex", u32::MAX)?;
        let key = picture_index.checked_sub(1).map(|k| k.to_string());
        let Some(entry) = table
            .iter()
            .copied()
            .find(|p| key.is_some() && child(*p, "index").map(text_of) == key)
        else {
            return Ok(None);
        };
        let Some(picture) = child(entry, "picture").map(table_picture) else {
            return Ok(None);
        };
        let Ok(picture) = picture else {
            return Ok(None);
        };
        let fmt = format(field("formatIndex")?, "drawing format")?;
        out.push(crate::model::PictureDrawing {
            id: at("id", u32::MAX)?,
            name: None,
            place: crate::model::DrawingPlace {
                begin_row: at("beginRow", MAX_ROWS)?,
                begin_row_offset: at("beginRowOffset", u32::MAX)?,
                end_row: at("endRow", MAX_ROWS)?,
                end_row_offset: at("endRowOffset", u32::MAX)?,
                begin_col: at("beginColumn", MAX_COLUMNS)?,
                begin_col_offset: at("beginColumnOffset", u32::MAX)?,
                end_col: at("endColumn", MAX_COLUMNS)?,
                end_col_offset: at("endColumnOffset", u32::MAX)?,
                fmt,
            },
            auto_size: text_of(field("autoSize")?) == "true",
            picture_size: text_of(field("pictureSize")?),
            z_order: at("zOrder", u32::MAX)?,
            picture_index,
            picture,
        });
    }
    if out.is_empty() {
        return Ok(None);
    }
    for n in elements("namedItem").filter(|n| child(*n, "area").is_none()) {
        let is_drawing = n
            .attributes()
            .any(|a| a.name() == "type" && a.value().ends_with("NamedItemDrawing"));
        let id = child(n, "drawingID").map(|i| index(i, "drawingID", u32::MAX));
        let name = child(n, "name").map(text_of);
        let (true, Some(id), Some(name)) = (is_drawing, id, name) else {
            return Ok(None);
        };
        let id = id?;
        match out.iter_mut().find(|d| d.id == id && d.name.is_none()) {
            Some(d) => d.name = Some(name),
            None => return Ok(None),
        }
    }
    Ok(Some(out))
}

fn table_picture(p: Node) -> Result<Option<crate::model::SheetPicture>, ()> {
    let text: String = p
        .children()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    if p.children().any(|n| n.is_element()) {
        return Err(());
    }
    let mut transparent = true;
    let mut pixel = crate::model::SheetPicture::NO_PIXEL;
    for a in p.attributes() {
        match a.name() {
            "t" => transparent = !matches!(a.value().trim(), "false" | "0"),
            "tx" => pixel.0 = a.value().parse().map_err(|_| ())?,
            "ty" => pixel.1 = a.value().parse().map_err(|_| ())?,
            _ => return Err(()),
        }
    }
    let plain: Vec<u16> = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .encode_utf16()
        .collect();
    if plain.is_empty() {
        return if p.attributes().next().is_none() {
            Ok(None)
        } else {
            Err(())
        };
    }
    let data = bsl_lib::b64::base64_value(&plain).ok_or(())?;
    Ok(Some(crate::model::SheetPicture {
        data: std::sync::Arc::from(data),
        transparent,
        pixel,
    }))
}

fn read_row(text: &str, row: Node, format: &FormatOf) -> Result<Row, XmlError> {
    let mut out = Row {
        fmt: match child(row, "formatIndex") {
            Some(f) => format(f, "row format")?,
            None => None,
        },
        columns_id: child(row, "columnsID").map(text_of),
        ..Row::default()
    };
    let mut col: Option<u32> = None;
    for c in row
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "c")
    {
        let at = match child(c, "i") {
            Some(i) => index(i, "cell column", MAX_COLUMNS)?,
            None => col.map_or(0, |c| c + 1),
        };
        if at >= MAX_COLUMNS {
            return Err(bad("cell column out of range"));
        }
        col = Some(at);
        let Some(inner) = child(c, "c") else { continue };
        out.cells.insert(at, read_cell(text, inner, format)?);
    }
    Ok(out)
}

fn read_cell(text: &str, c: Node, format: &FormatOf) -> Result<Cell, XmlError> {
    let mut cell = Cell::default();
    for n in c.children().filter(Node::is_element) {
        match n.tag_name().name() {
            "f" => {
                cell.fmt = format(n, "cell format")?;
                cell.zero_format = cell.fmt.is_none() && n.text().map(str::trim) == Some("0");
            }
            "tl" => {
                cell.text = crate::model::local_text_of(n);
                cell.empty_text = cell.text.is_empty();
            }
            "tfl" => cell.formatted = crate::model::local_text_of(n),
            "t" => cell.text = vec![(String::new(), n.text().unwrap_or_default().to_owned())],
            "parameter" => cell.parameter = Some(text_of(n)),
            "detailParameter" => cell.detail_parameter = Some(text_of(n)),
            "pictureParameter" => cell.picture_parameter = Some(text_of(n)),
            "v" => cell.raw_value = Some(raw(text, n).to_owned()),
            _ => {}
        }
    }
    Ok(cell)
}

fn read_area(a: Node) -> Result<Area, XmlError> {
    let kind = match child(a, "type").map(text_of).as_deref() {
        Some("Rectangle") => Kind::Rect,
        Some("Rows") => Kind::Rows,
        Some("Columns") => Kind::Columns,
        Some("Table") => Kind::Table,
        other => return Err(bad(format!("area type {other:?}"))),
    };
    let part = |name: &str| -> Result<u32, XmlError> {
        match child(a, name) {
            Some(v) => {
                let n = num(v, name)?;
                Ok(u32::try_from(n.max(0)).unwrap_or(0).min(MAX_ROWS))
            }
            None => Ok(0),
        }
    };
    Ok(Area {
        kind,
        top: part("beginRow")?,
        bottom: part("endRow")?,
        left: part("beginColumn")?,
        right: part("endColumn")?,
        columns_id: child(a, "columnsID").map(text_of),
    })
}
