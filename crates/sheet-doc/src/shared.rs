use crate::model::{Cell, ColumnSet, DrawingPlace, Format, Named, PictureDrawing, Row, Sheet};
use crate::obj::{self, Doc};
use bsl_vm::{Exception, Execution, SharedObject, SharedValue, TypeIdx, Value};
use std::collections::BTreeMap;
use std::rc::Rc;

pub(crate) struct SharedDoc {
    ty: TypeIdx,
    formats: Vec<Format>,
    sheet: SheetCopy,
    props: Vec<(&'static str, SharedValue)>,
    props_changed: bool,
    source: Option<String>,
    current: Option<(crate::model::Area, Option<String>)>,
}

struct SheetCopy {
    languages: Option<String>,
    columns: Vec<ColumnsCopy>,
    rows: BTreeMap<u32, RowCopy>,
    height: u32,
    template_mode: bool,
    default_format: Option<usize>,
    named: Vec<Named>,
    merges: Vec<crate::model::Merge>,
    other: Vec<(String, String)>,
    cursor: Option<(u32, u32)>,
    part: crate::model::Kind,
    composed: bool,
    drawing_places: Vec<PlaceCopy>,
    whole: bool,
    content_rows: Option<u32>,
    row_contents: Option<BTreeMap<u32, Option<String>>>,
    pictures: Vec<PictureCopy>,
    last_drawing: u32,
    row_groups: Vec<crate::model::RowGroup>,
    settings: SettingsCopy,
    bands: Vec<Option<CellCopy>>,
}

struct SettingsCopy {
    language: Option<String>,
    name: Option<String>,
    print: Option<Vec<(String, String)>>,
    print_area: Option<crate::model::Area>,
    repeat: [Option<(u32, u32)>; 2],
    view: Option<Vec<(String, String)>>,
    output: Option<String>,
    flags: [bool; 2],
    totals: [bool; 2],
}

impl SettingsCopy {
    fn of(s: &crate::settings::Settings) -> SettingsCopy {
        SettingsCopy {
            language: s.language.clone(),
            name: s.name.clone(),
            print: s.print.clone(),
            print_area: s.print_area.clone(),
            repeat: [s.repeat_rows, s.repeat_columns],
            view: s.view.clone(),
            output: s.output.clone(),
            flags: [s.read_only, s.protection],
            totals: s.totals,
        }
    }

    fn settings(&self) -> crate::settings::Settings {
        crate::settings::Settings {
            language: self.language.clone(),
            name: self.name.clone(),
            print: self.print.clone(),
            print_area: self.print_area.clone(),
            repeat_rows: self.repeat[0],
            repeat_columns: self.repeat[1],
            view: self.view.clone(),
            output: self.output.clone(),
            read_only: self.flags[0],
            protection: self.flags[1],
            totals: self.totals,
            ..Default::default()
        }
    }
}

struct ColumnsCopy {
    id: Option<String>,
    size: u32,
    items: BTreeMap<u32, usize>,
    default: Option<usize>,
}

struct RowCopy {
    fmt: Option<usize>,
    columns_id: Option<String>,
    cells: BTreeMap<u32, CellCopy>,
}

struct CellCopy {
    fmt: Option<usize>,
    text: Vec<(String, String)>,
    formatted: Vec<(String, String)>,
    markup: Option<String>,
    empty_text: bool,
    parameter: Option<String>,
    detail_parameter: Option<String>,
    picture_parameter: Option<String>,
    values: Vec<(String, SharedValue)>,
    details: SharedValue,
    shown: Option<String>,
    raw_value: Option<String>,
    zero_format: bool,
    value: Option<SharedValue>,
    props: Vec<(&'static str, SharedValue)>,
    details_id: Option<u32>,
}

struct PlaceCopy {
    begin_row: u32,
    begin_row_offset: u32,
    end_row: u32,
    end_row_offset: u32,
    begin_col: u32,
    begin_col_offset: u32,
    end_col: u32,
    end_col_offset: u32,
    fmt: Option<usize>,
}

struct PictureCopy {
    id: u32,
    name: Option<String>,
    place: PlaceCopy,
    auto_size: bool,
    picture_size: String,
    z_order: u32,
    picture_index: u32,
    picture: Option<crate::model::SheetPicture>,
}

#[derive(Default)]
struct Formats {
    table: Vec<Format>,
    seen: Vec<(*const Format, usize)>,
}

impl Formats {
    fn index(&mut self, f: &Rc<Format>) -> usize {
        let p = Rc::as_ptr(f);
        if let Some((_, i)) = self.seen.iter().find(|(q, _)| *q == p) {
            return *i;
        }
        let i = self.table.len();
        self.table.push((**f).clone());
        self.seen.push((p, i));
        i
    }
}

fn shared(v: &Value) -> Option<SharedValue> {
    SharedValue::from_value(v)
}

fn shared_pairs<K: Clone>(pairs: &[(K, Value)]) -> Option<Vec<(K, SharedValue)>> {
    pairs
        .iter()
        .map(|(k, v)| Some((k.clone(), shared(v)?)))
        .collect()
}

fn place_copy(p: &DrawingPlace, f: &mut Formats) -> PlaceCopy {
    PlaceCopy {
        begin_row: p.begin_row,
        begin_row_offset: p.begin_row_offset,
        end_row: p.end_row,
        end_row_offset: p.end_row_offset,
        begin_col: p.begin_col,
        begin_col_offset: p.begin_col_offset,
        end_col: p.end_col,
        end_col_offset: p.end_col_offset,
        fmt: p.fmt.as_ref().map(|x| f.index(x)),
    }
}

fn cell_copy(c: &Cell, f: &mut Formats) -> Option<CellCopy> {
    Some(CellCopy {
        fmt: c.fmt.as_ref().map(|x| f.index(x)),
        text: c.text.clone(),
        formatted: c.formatted.clone(),
        markup: c.markup.clone(),
        empty_text: c.empty_text,
        parameter: c.parameter.clone(),
        detail_parameter: c.detail_parameter.clone(),
        picture_parameter: c.picture_parameter.clone(),
        values: shared_pairs(&c.values)?,
        details: shared(&c.details)?,
        shown: c.shown.clone(),
        raw_value: c.raw_value.clone(),
        zero_format: c.zero_format,
        value: match &c.value {
            Some(v) => Some(shared(v)?),
            None => None,
        },
        props: shared_pairs(&c.props)?,
        details_id: c.details_id,
    })
}

fn sheet_copy(s: &Sheet, f: &mut Formats) -> Option<SheetCopy> {
    let mut rows = BTreeMap::new();
    for (n, r) in &s.rows {
        let mut cells = BTreeMap::new();
        for (c, cell) in &r.cells {
            cells.insert(*c, cell_copy(cell, f)?);
        }
        rows.insert(
            *n,
            RowCopy {
                fmt: r.fmt.as_ref().map(|x| f.index(x)),
                columns_id: r.columns_id.clone(),
                cells,
            },
        );
    }
    let columns = s
        .columns
        .iter()
        .map(|c| ColumnsCopy {
            id: c.id.clone(),
            size: c.size,
            items: c.items.iter().map(|(k, x)| (*k, f.index(x))).collect(),
            default: c.default.as_ref().map(|x| f.index(x)),
        })
        .collect();
    Some(SheetCopy {
        languages: s.languages.clone(),
        columns,
        rows,
        height: s.height,
        template_mode: s.template_mode,
        default_format: s.default_format.as_ref().map(|x| f.index(x)),
        named: s.named.clone(),
        merges: s.merges.clone(),
        other: s.other.clone(),
        cursor: s.cursor,
        part: s.part,
        composed: s.composed,
        drawing_places: s.drawing_places.iter().map(|p| place_copy(p, f)).collect(),
        whole: s.whole,
        content_rows: s.content_rows,
        row_contents: s.row_contents.as_deref().cloned(),
        last_drawing: s.last_drawing,
        pictures: s
            .pictures
            .iter()
            .map(|p| PictureCopy {
                id: p.id,
                name: p.name.clone(),
                place: place_copy(&p.place, f),
                auto_size: p.auto_size,
                picture_size: p.picture_size.clone(),
                z_order: p.z_order,
                picture_index: p.picture_index,
                picture: p.picture.clone(),
            })
            .collect(),
        row_groups: s.row_groups.clone(),
        settings: SettingsCopy::of(&s.settings),
        bands: s
            .settings
            .bands
            .iter()
            .map(|b| match b {
                Some(c) => cell_copy(c, f).map(Some),
                None => Some(None),
            })
            .collect::<Option<Vec<_>>>()?,
    })
}

pub(crate) fn copy(doc: &Doc) -> Option<SharedDoc> {
    let parts = doc.parts();
    if parts.has_drawings {
        return None;
    }
    let mut f = Formats::default();
    let sheet = sheet_copy(&doc.sheet.borrow(), &mut f)?;
    Some(SharedDoc {
        ty: parts.ty,
        formats: f.table,
        sheet,
        props: shared_pairs(&parts.props)?,
        props_changed: parts.props_changed,
        source: parts.source.map(|s| s.to_string()),
        current: doc.current.borrow().clone(),
    })
}

struct Made(Vec<Rc<Format>>);

impl Made {
    fn get(&self, i: usize) -> Rc<Format> {
        self.0.get(i).cloned().unwrap_or_default()
    }
}

fn place(p: &PlaceCopy, m: &Made) -> DrawingPlace {
    DrawingPlace {
        begin_row: p.begin_row,
        begin_row_offset: p.begin_row_offset,
        end_row: p.end_row,
        end_row_offset: p.end_row_offset,
        begin_col: p.begin_col,
        begin_col_offset: p.begin_col_offset,
        end_col: p.end_col,
        end_col_offset: p.end_col_offset,
        fmt: p.fmt.map(|i| m.get(i)),
    }
}

fn values<K: Clone>(
    ex: &mut Execution,
    pairs: &[(K, SharedValue)],
) -> Result<Vec<(K, Value)>, Exception> {
    let mut out = Vec::with_capacity(pairs.len());
    for (k, v) in pairs {
        out.push((k.clone(), v.to_value(ex)?));
    }
    Ok(out)
}

fn cell(ex: &mut Execution, c: &CellCopy, m: &Made) -> Result<Cell, Exception> {
    Ok(Cell {
        fmt: c.fmt.map(|i| m.get(i)),
        text: c.text.clone(),
        formatted: c.formatted.clone(),
        markup: c.markup.clone(),
        empty_text: c.empty_text,
        parameter: c.parameter.clone(),
        detail_parameter: c.detail_parameter.clone(),
        picture_parameter: c.picture_parameter.clone(),
        values: values(ex, &c.values)?,
        details: c.details.to_value(ex)?,
        shown: c.shown.clone(),
        raw_value: c.raw_value.clone(),
        zero_format: c.zero_format,
        value: match &c.value {
            Some(v) => Some(v.to_value(ex)?),
            None => None,
        },
        props: values(ex, &c.props)?,
        details_id: c.details_id,
    })
}

impl SharedDoc {
    fn sheet(&self, ex: &mut Execution) -> Result<Sheet, Exception> {
        let m = Made(self.formats.iter().cloned().map(Rc::new).collect());
        let s = &self.sheet;
        let mut rows = BTreeMap::new();
        for (n, r) in &s.rows {
            ex.charge(1 + r.cells.len() as u64)?;
            let mut cells = BTreeMap::new();
            for (c, x) in &r.cells {
                cells.insert(*c, cell(ex, x, &m)?);
            }
            rows.insert(
                *n,
                Row {
                    fmt: r.fmt.map(|i| m.get(i)),
                    columns_id: r.columns_id.clone(),
                    cells,
                },
            );
        }
        Ok(Sheet {
            languages: s.languages.clone(),
            columns: s
                .columns
                .iter()
                .map(|c| ColumnSet {
                    id: c.id.clone(),
                    size: c.size,
                    items: c.items.iter().map(|(k, i)| (*k, m.get(*i))).collect(),
                    default: c.default.map(|i| m.get(i)),
                })
                .collect(),
            rows,
            height: s.height,
            template_mode: s.template_mode,
            default_format: s.default_format.map(|i| m.get(i)),
            named: s.named.clone(),
            merges: s.merges.clone(),
            other: s.other.clone(),
            cursor: s.cursor,
            part: s.part,
            composed: s.composed,
            drawing_places: s.drawing_places.iter().map(|p| place(p, &m)).collect(),
            whole: s.whole,
            content_rows: s.content_rows,
            row_contents: s.row_contents.clone().map(Rc::new),
            last_drawing: s.last_drawing,
            pictures: s
                .pictures
                .iter()
                .map(|p| PictureDrawing {
                    id: p.id,
                    name: p.name.clone(),
                    place: place(&p.place, &m),
                    auto_size: p.auto_size,
                    picture_size: p.picture_size.clone(),
                    z_order: p.z_order,
                    picture_index: p.picture_index,
                    picture: p.picture.clone(),
                })
                .collect(),
            row_groups: s.row_groups.clone(),
            settings: {
                let mut out = s.settings.settings();
                for (slot, b) in out.bands.iter_mut().zip(&s.bands) {
                    if let Some(c) = b {
                        *slot = Some(cell(ex, c, &m)?);
                    }
                }
                out
            },
        })
    }
}

impl SharedObject for SharedDoc {
    fn to_value(&self, ex: &mut Execution) -> Result<Value, Exception> {
        let sheet = self.sheet(ex)?;
        let props = values(ex, &self.props)?;
        let source = self.source.as_deref().map(Rc::from);
        let doc = obj::doc_from_parts(self.ty, sheet, props, self.props_changed, source)
            .ok_or_else(|| ex.out_of_memory())?;
        doc.current.replace(self.current.clone());
        Ok(Value::Object(doc))
    }
}
