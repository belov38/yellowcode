#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
#![forbid(unsafe_code)]

pub mod changes;
mod doc_props;
pub mod form_xml;
pub mod model;
mod moxel_read;
mod obj;
mod serial;
pub mod settings;
mod shared;
pub mod xml;
pub mod xml_out;

pub use xml::XmlError;

use bsl_vm::{Exception, Execution, Registry, TypeImpl, Value};
use std::rc::Rc;
use std::sync::Arc;

pub fn register(reg: &mut Registry) {
    if let Some(t) = platform_catalog::catalog().find_type("SpreadsheetDocument") {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(obj::construct)),
            },
        );
        bsl_stdlib::register_codec(t, Arc::new(serial::Refused));
        let _ = bsl_stdlib::register_xdto_codec(t, Arc::new(serial::Refused));
    }
    if let Some(t) = platform_catalog::catalog().find_type("PageOrientation") {
        let _ = bsl_stdlib::register_xdto_codec(t, Arc::new(PageOrientationXdto(t)));
    }
}

struct PageOrientationXdto(platform_catalog::TypeIdx);

impl bsl_stdlib::XdtoCodec for PageOrientationXdto {
    fn to_xdto(
        &self,
        ex: &mut bsl_vm::Execution,
        v: &bsl_vm::ObjRef,
        s: &mut bsl_stdlib::XdtoCtx,
    ) -> Result<bsl_stdlib::XdtoData, bsl_vm::Exception> {
        let value = bsl_vm::Value::Object(v.clone());
        let Some(e) = bsl_stdlib::enums::as_enum_value(&value) else {
            return Err(s.mismatch(ex));
        };
        let name = e.name_en().to_string();
        Ok(bsl_stdlib::XdtoData::Value {
            projection: None,
            ty: self.xdto_type(),
            value: bsl_vm::Value::from(name.as_str()),
            lexical: name,
        })
    }

    fn from_xdto(
        &self,
        ex: &mut bsl_vm::Execution,
        d: &bsl_stdlib::XdtoData,
        s: &mut bsl_stdlib::XdtoCtx,
    ) -> Result<bsl_vm::Value, bsl_vm::Exception> {
        match d {
            bsl_stdlib::XdtoData::Value { lexical, .. } => {
                bsl_stdlib::enums::enum_value(self.0, lexical).ok_or_else(|| s.mismatch(ex))
            }
            _ => Err(s.mismatch(ex)),
        }
    }

    fn xdto_type(&self) -> bsl_lib::xdto::QName {
        bsl_lib::xdto::QName::new("http://v8.1c.ru/8.2/data/spreadsheet", "PageOrientation")
    }
}

pub fn from_template_xml(text: &str) -> Result<Value, XmlError> {
    let sheet = xml::read(text)?;
    let doc = obj::new_doc(sheet)
        .ok_or_else(|| XmlError("the catalog has no SpreadsheetDocument".into()))?;
    doc.set_source(Rc::from(text));
    Ok(Value::Object(doc))
}

pub fn from_form_xml(uo_v: &str) -> Result<Value, XmlError> {
    let sheet = form_xml::read(uo_v).map_err(XmlError)?;
    let doc = obj::new_doc(sheet)
        .ok_or_else(|| XmlError("the catalog has no SpreadsheetDocument".into()))?;
    Ok(Value::Object(doc))
}

pub fn from_param(n: roxmltree::Node) -> Result<Value, XmlError> {
    let sheet = form_xml::read_node(n).map_err(XmlError)?;
    let doc = obj::new_doc(sheet)
        .ok_or_else(|| XmlError("the catalog has no SpreadsheetDocument".into()))?;
    Ok(Value::Object(doc))
}

pub fn sheet_of(v: &Value) -> Option<model::Sheet> {
    obj::doc_of(v).map(|d| d.sheet.borrow().clone())
}

pub fn set_sheet(v: &Value, mut sheet: model::Sheet) -> bool {
    let Some(d) = obj::doc_of(v) else {
        return false;
    };
    xml::take_view(&mut sheet);
    let mut at = d.sheet_mut();
    let view = sheet.settings.view.take();
    sheet.settings = std::mem::take(&mut at.settings);
    sheet.settings.take_fixed(view);
    *at = sheet;
    true
}

pub fn set_content_rows(v: &Value, rows: u32) -> bool {
    match obj::doc_of(v) {
        Some(d) => {
            d.sheet.borrow_mut().content_rows = Some(rows);
            true
        }
        None => false,
    }
}

pub fn set_whole(v: &Value) -> bool {
    match obj::doc_of(v) {
        Some(d) => {
            d.sheet.borrow_mut().whole = true;
            true
        }
        None => false,
    }
}

pub fn is_document(v: &Value) -> bool {
    obj::doc_of(v).is_some()
}

pub fn to_xml(ex: &mut Execution, v: &Value) -> Result<Option<String>, Exception> {
    let Some(doc) = obj::doc_of(v) else {
        return Ok(None);
    };
    let mut sheet = doc.sheet.borrow().clone();
    for cell in sheet.rows.values_mut().flat_map(|r| r.cells.values_mut()) {
        write_field(ex, cell)?;
    }
    let mut shown = std::collections::BTreeMap::new();
    for (r, row) in &sheet.rows {
        for (c, cell) in &row.cells {
            if cell.raw_value.is_none()
                && !obj::waits_for_value(cell)
                && (cell.shown.is_some() || cell.fill_type() != "Text")
            {
                let text = obj::cell_text(ex, cell).map_err(|e| match e {
                    bsl_vm::CallError::Exc(e) => e,
                    bsl_vm::CallError::Host(h) => ex.error(h),
                })?;
                shown.insert((*r, *c), text);
            }
        }
    }
    Ok(Some(xml_out::write(&sheet, &|r, c| {
        shown.get(&(r, c)).cloned()
    })))
}

pub fn to_call_xml(ex: &mut Execution, v: &Value) -> Result<Option<String>, Exception> {
    to_call_xml_as(ex, v, "m:ret")
}

pub fn to_call_param_xml(ex: &mut Execution, v: &Value) -> Result<Option<String>, Exception> {
    to_call_xml_as(ex, v, "m:param")
}

fn write_field(ex: &mut Execution, cell: &mut model::Cell) -> Result<(), Exception> {
    if !cell.fmt.as_ref().is_some_and(|f| f.contains_value()) {
        return Ok(());
    }
    if let Some(v) = cell.value.take() {
        let ty = field_type_name(&v);
        let text = bsl_stdlib::to_xml_string(ex, &v)?;
        cell.raw_value = Some(if text.is_empty() {
            format!("<v xsi:type=\"{ty}\"/>")
        } else {
            format!("<v xsi:type=\"{ty}\">{}</v>", xml_out::esc(&text))
        });
    }
    if cell.raw_value.is_some() {
        cell.shown = None;
        cell.text.clear();
        cell.empty_text = false;
    }
    Ok(())
}

fn field_type_name(v: &Value) -> &'static str {
    match v {
        Value::Date(_) => "xs:dateTime",
        Value::Number(_) => "xs:decimal",
        Value::Bool(_) => "xs:boolean",
        _ => "xs:string",
    }
}

fn to_call_xml_as(ex: &mut Execution, v: &Value, tag: &str) -> Result<Option<String>, Exception> {
    let Some(doc) = obj::doc_of(v) else {
        return Ok(None);
    };
    let mut sheet = doc.sheet.borrow().clone();
    let refuse = |ex: &mut Execution, what: &str| {
        ex.error(bsl_vm::HostError::not_implemented(
            "ТабличныйДокумент",
            what,
        ))
    };
    let parameters = sheet
        .rows
        .values()
        .flat_map(|r| r.cells.values())
        .any(|c| c.picture_parameter.is_some());
    let has_pic = |f: &model::Format| f.items.iter().any(|(n, _)| n == "picIndex");
    let own = sheet.other.iter().any(|(n, _)| n == "picture")
        || !sheet.pictures.is_empty()
        || sheet.default_format.as_deref().is_some_and(has_pic)
        || sheet.columns.iter().any(|set| {
            set.default.as_deref().is_some_and(has_pic) || set.items.values().any(|f| has_pic(f))
        })
        || sheet.rows.values().any(|r| {
            r.fmt.as_deref().is_some_and(has_pic)
                || r.cells
                    .values()
                    .filter_map(|c| c.fmt.as_deref())
                    .any(has_pic)
        });
    if parameters && own {
        return Err(refuse(
            ex,
            "картинки документа вместе с параметром картинки (результат вызова)",
        ));
    }
    let mut pictures: Vec<TablePicture> = Vec::new();
    for row in sheet.rows.values_mut() {
        for cell in row.cells.values_mut() {
            if let Err(what) = put_picture(ex, cell, &mut pictures)? {
                return Err(refuse(ex, &what));
            }
            if cell.fill_type() == "Parameter"
                && let Some(p) = cell.parameter.clone()
                && let Some(markup) = cell
                    .value_of(&p)
                    .and_then(bsl_stdlib::formatted_string_markup)
                    .map(str::to_owned)
            {
                as_output_text(cell, String::new());
                cell.empty_text = false;
                cell.formatted = vec![(String::new(), p), ("#".to_owned(), markup)];
                continue;
            }
            write_field(ex, cell)?;
            if cell.raw_value.is_none()
                && !obj::waits_for_value(cell)
                && (cell.shown.is_some() || cell.fill_type() != "Text")
            {
                let text = obj::cell_text(ex, cell).map_err(|e| match e {
                    bsl_vm::CallError::Exc(e) => e,
                    bsl_vm::CallError::Host(h) => ex.error(h),
                })?;
                as_output_text(cell, text);
            }
        }
    }
    if !sheet.composed {
        for k in 0..sheet.columns.len() {
            let id = sheet.columns.get(k).and_then(|c| c.id.clone());
            let size = sheet
                .rows
                .values()
                .filter(|r| r.columns_id == id)
                .filter_map(|r| r.cells.keys().next_back())
                .max()
                .map_or(0, |c| c.saturating_add(1));
            if let Some(set) = sheet.columns.get_mut(k) {
                set.size = size;
            }
        }
    }
    for i in 0..sheet.pictures.len() {
        let picture = sheet.pictures.get(i).and_then(|d| d.picture.clone());
        let entry = picture.map_or((None, true, model::SheetPicture::NO_PIXEL), |p| {
            (Some(p.data), p.transparent, p.pixel)
        });
        let index = table_index(ex, &mut pictures, entry)?;
        if let Some(d) = sheet.pictures.get_mut(i) {
            d.picture_index = u32::try_from(index + 1).unwrap_or(u32::MAX);
        }
    }
    let total = pictures.iter().fold(0u64, |t, (data, _, _)| {
        t.saturating_add(data.as_ref().map_or(0, |b| b.len() as u64))
            .saturating_add(64)
    });
    ex.reserve(total.saturating_mul(8))?;
    let mut table = Vec::with_capacity(pictures.len());
    for (i, (data, transparent, pixel)) in pictures.iter().enumerate() {
        let attrs = picture_attrs(*transparent, *pixel);
        let raw = match data {
            Some(b) => {
                ex.charge(b.len() as u64 / 64 + 1)?;
                format!(
                    "<picture><index>{i}</index><picture{attrs}>{}</picture></picture>",
                    wrapped_base64(b)
                )
            }
            None => format!("<picture><index>{i}</index><picture{attrs}/></picture>"),
        };
        table.push(("picture".to_owned(), raw));
    }
    sheet.other.splice(0..0, table);
    sheet
        .named
        .sort_by_cached_key(|n| bsl_prim::fold_name(&n.name).to_string());
    let old_rows = match ex.env().compat() {
        bsl_prim::CompatMode::Version(a, b, c) => (a, b, c) < (8, 3, 14),
        bsl_prim::CompatMode::DontUse => false,
    };
    let xml = xml_out::write_call(&sheet, &|_, _| None, old_rows);
    ex.reserve((xml.len() as u64).saturating_mul(4))?;
    form_xml::write_ret(&xml, tag)
        .map(Some)
        .map_err(|e| ex.error(bsl_vm::HostError::text(&e, &e)))
}

fn put_picture(
    ex: &mut Execution,
    cell: &mut model::Cell,
    pictures: &mut Vec<TablePicture>,
) -> Result<Result<(), String>, Exception> {
    let Some(p) = cell.picture_parameter.clone() else {
        return Ok(Ok(()));
    };
    let Some(picture) = cell.value_of(&p).and_then(bsl_stdlib::picture_parts) else {
        return Ok(Err(format!(
            "параметр картинки {p} без картинки из данных (результат вызова)"
        )));
    };
    let index = table_index(
        ex,
        pictures,
        (picture.data, picture.transparent, picture.pixel),
    )?;
    let item = (
        "picIndex".to_owned(),
        model::FormatItem::Raw(format!("<picIndex>{}</picIndex>", index + 1)),
    );
    let mut items = cell
        .fmt
        .as_ref()
        .map(|f| f.items.clone())
        .unwrap_or_default();
    let at = items
        .iter()
        .position(|(n, _)| n.starts_with("pic"))
        .unwrap_or(items.len());
    items.insert(at, item);
    cell.fmt = Some(Rc::new(model::Format { items }));
    cell.zero_format = false;
    cell.picture_parameter = None;
    Ok(Ok(()))
}

type TablePicture = (Option<std::sync::Arc<[u8]>>, bool, (i32, i32));

pub(crate) fn picture_attrs(transparent: bool, pixel: (i32, i32)) -> String {
    if !transparent {
        return " t=\"false\"".to_owned();
    }
    let mut out = String::new();
    if pixel.0 != -1 {
        out.push_str(&format!(" tx=\"{}\"", pixel.0));
    }
    if pixel.1 != -1 {
        out.push_str(&format!(" ty=\"{}\"", pixel.1));
    }
    out
}

fn table_index(
    ex: &mut Execution,
    pictures: &mut Vec<TablePicture>,
    picture: TablePicture,
) -> Result<usize, Exception> {
    let mut found = None;
    for (i, x) in pictures.iter().enumerate() {
        ex.charge(1)?;
        if x.1 != picture.1 || (picture.1 && x.2 != picture.2) {
            continue;
        }
        let same = match (&x.0, &picture.0) {
            (None, None) => true,
            (Some(a), Some(b)) if std::sync::Arc::ptr_eq(a, b) => true,
            (Some(a), Some(b)) if a.len() == b.len() => {
                ex.charge(a.len() as u64 / 64 + 1)?;
                a == b
            }
            _ => false,
        };
        if same {
            found = Some(i);
            break;
        }
    }
    Ok(match found {
        Some(i) => i,
        None => {
            pictures.push(picture);
            pictures.len() - 1
        }
    })
}

pub fn wrapped_base64(bytes: &[u8]) -> String {
    let plain = bsl_lib::b64::base64_plain(bytes);
    if plain.len() <= 64 {
        return plain;
    }
    let mut out = String::with_capacity(plain.len() + plain.len() / 64);
    let mut rest = plain.as_str();
    while !rest.is_empty() {
        let (line, tail) = rest.split_at(64.min(rest.len()));
        out.push_str(line);
        if line.len() == 64 {
            out.push('\n');
        }
        rest = tail;
    }
    out
}

fn as_output_text(cell: &mut model::Cell, text: String) {
    let fill = cell.fill_type();
    let substituted = match fill.as_str() {
        "Text" => false,
        "Parameter" => cell.parameter.as_deref().is_some_and(|p| !p.is_empty()),
        _ => true,
    };
    let had_text = cell.empty_text || !cell.text.is_empty();
    cell.shown = None;
    cell.parameter = None;
    cell.formatted.clear();
    cell.empty_text = (substituted || (fill == "Text" && had_text)) && text.is_empty();
    cell.text = if text.is_empty() {
        Vec::new()
    } else {
        vec![("#".to_owned(), text)]
    };
    drop_fill_type(cell);
}

pub(crate) fn drop_fill_type(cell: &mut model::Cell) {
    let dropped = |n: &str, i: &model::FormatItem| {
        n == "fillType" && !matches!(i, model::FormatItem::Raw(x) if x.contains(">Text<"))
    };
    if let Some(f) = &cell.fmt
        && f.items.iter().any(|(n, i)| dropped(n, i))
    {
        let items: Vec<_> = f
            .items
            .iter()
            .filter(|(n, i)| !dropped(n, i))
            .cloned()
            .collect();
        if items.is_empty() {
            cell.fmt = None;
            cell.zero_format = true;
        } else {
            cell.fmt = Some(Rc::new(model::Format { items }));
        }
    }
}

pub const EMPTY_CALL_CHANGES: &str =
    "<uo:v><changes xmlns=\"http://v8.1c.ru/8.2/data/spreadsheet\"/></uo:v>";

pub type DrawingObjects<'a> = &'a mut dyn FnMut(&mut Execution, &Value) -> Option<String>;

fn wire_xml_with(
    ex: &mut Execution,
    v: &Value,
    objects: DrawingObjects<'_>,
) -> Result<Option<String>, Exception> {
    let Some(d) = obj::doc_of(v) else {
        return Ok(None);
    };
    let sheet = d.sheet.borrow().clone();
    let drawn: Vec<Value> = d.drawings.borrow().iter().map(|x| x.object()).collect();
    let mut objects_xml: Vec<Option<String>> = Vec::with_capacity(drawn.len());
    for o in &drawn {
        objects_xml.push(objects(ex, o));
    }
    let to_exc = |ex: &mut Execution, e: bsl_vm::CallError| match e {
        bsl_vm::CallError::Exc(e) => e,
        bsl_vm::CallError::Host(h) => ex.error(h),
    };
    let mut shown = std::collections::BTreeMap::new();
    let mut values = std::collections::BTreeMap::new();
    for (r, row) in &sheet.rows {
        for (c, cell) in &row.cells {
            match obj::field_value(ex, cell) {
                Ok(Some(Value::Undefined)) => {
                    shown.insert((*r, *c), String::new());
                    continue;
                }
                Ok(Some(value)) => {
                    let ty = field_type_name(&value);
                    let text = bsl_stdlib::to_xml_string(ex, &value)?;
                    values.insert((*r, *c), (ty, text));
                    continue;
                }
                Ok(None) => {}
                Err(e) => return Err(to_exc(ex, e)),
            }
            if cell.shown.is_some() || cell.fill_type() != "Text" {
                let text = obj::cell_text(ex, cell).map_err(|e| to_exc(ex, e))?;
                shown.insert((*r, *c), text);
            }
        }
    }
    let xml = xml_out::write_mode(
        &sheet,
        &|r, c| shown.get(&(r, c)).cloned(),
        Some(&xml_out::Wire {
            values: &|r, c| values.get(&(r, c)).cloned(),
            objects: &|i| objects_xml.get(i).cloned().flatten(),
        }),
    );
    ex.reserve((xml.len() as u64).saturating_mul(4))?;
    if sheet.composed && !sheet.whole && sheet.content_rows.is_some() {
        ex.reserve((xml.len() as u64).saturating_mul(2))?;
        let rows = xml_out::row_contents(
            &sheet,
            &|r, c| shown.get(&(r, c)).cloned(),
            &xml_out::Wire {
                values: &|r, c| values.get(&(r, c)).cloned(),
                objects: &|i| objects_xml.get(i).cloned().flatten(),
            },
        );
        d.sheet.borrow_mut().row_contents = Some(Rc::new(rows));
    }
    Ok(Some(xml))
}

pub fn to_form_xml(
    ex: &mut Execution,
    v: &Value,
    id: &str,
    doc: &[u8; 16],
    depth: usize,
) -> Result<Option<String>, Exception> {
    to_form_xml_with(ex, v, id, doc, depth, &mut |_, _| None)
}

pub fn to_form_xml_with(
    ex: &mut Execution,
    v: &Value,
    id: &str,
    doc: &[u8; 16],
    depth: usize,
    objects: DrawingObjects<'_>,
) -> Result<Option<String>, Exception> {
    let Some(xml) = wire_xml_with(ex, v, objects)? else {
        return Ok(None);
    };
    let key = form_xml::distributed_key(id, doc);
    form_xml::write(&xml, &key, depth)
        .map(Some)
        .map_err(|e| ex.error(bsl_vm::HostError::text(&e, &e)))
}

pub fn to_call_data_xml(
    ex: &mut Execution,
    v: &Value,
    id: &str,
    doc: &[u8; 16],
    depth: usize,
    objects: DrawingObjects<'_>,
) -> Result<Option<String>, Exception> {
    let Some(xml) = wire_xml_with(ex, v, objects)? else {
        return Ok(None);
    };
    let key = form_xml::distributed_key(id, doc);
    form_xml::write_call_data(&xml, &key, depth)
        .map(Some)
        .map_err(|e| ex.error(bsl_vm::HostError::text(&e, &e)))
}

pub fn to_synch_xml(
    ex: &mut Execution,
    v: &Value,
    id: &str,
    doc: &[u8; 16],
    depth: usize,
    objects: DrawingObjects<'_>,
) -> Result<Option<String>, Exception> {
    let Some(xml) = wire_xml_with(ex, v, objects)? else {
        return Ok(None);
    };
    let key = form_xml::distributed_key(id, doc);
    form_xml::write_synch(&xml, &key, depth)
        .map(Some)
        .map_err(|e| ex.error(bsl_vm::HostError::text(&e, &e)))
}

pub fn to_call_changes_xml(
    ex: &mut Execution,
    v: &Value,
    id: &str,
    doc: &[u8; 16],
    depth: usize,
) -> Result<Option<String>, Exception> {
    to_call_changes_xml_with(ex, v, id, doc, depth, &mut |_, _| None)
}

pub fn to_call_changes_xml_with(
    ex: &mut Execution,
    v: &Value,
    id: &str,
    doc: &[u8; 16],
    depth: usize,
    objects: DrawingObjects<'_>,
) -> Result<Option<String>, Exception> {
    let Some(xml) = wire_xml_with(ex, v, objects)? else {
        return Ok(None);
    };
    let key = form_xml::distributed_key(id, doc);
    let composed = obj::doc_of(v).is_some_and(|d| d.sheet.borrow().composed);
    let whole = obj::doc_of(v).is_some_and(|d| d.sheet.borrow().whole);
    if composed {
        return form_xml::write_compose_changes(&xml, &key, depth, whole)
            .map(Some)
            .map_err(|e| ex.error(bsl_vm::HostError::text(&e, &e)));
    }
    form_xml::write_call_changes(&xml, &key, depth)
        .map(Some)
        .map_err(|e| ex.error(bsl_vm::HostError::text(&e, &e)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellText {
    pub row: u32,
    pub column: u32,
    pub text: String,
}

pub fn texts(ex: &mut Execution, v: &Value) -> Result<Option<Vec<CellText>>, Exception> {
    let Some(doc) = obj::doc_of(v) else {
        return Ok(None);
    };
    let cells: Vec<(u32, u32, model::Cell)> = {
        let sheet = doc.sheet.borrow();
        sheet
            .rows
            .iter()
            .flat_map(|(r, row)| {
                row.cells
                    .iter()
                    .map(move |(c, cell)| (*r, *c, cell.clone()))
            })
            .collect()
    };
    let mut out = Vec::new();
    for (r, c, cell) in cells {
        let text = obj::cell_text(ex, &cell).map_err(|e| match e {
            bsl_vm::CallError::Exc(e) => e,
            bsl_vm::CallError::Host(h) => ex.error(h),
        })?;
        if !text.is_empty() {
            out.push(CellText {
                row: r + 1,
                column: c + 1,
                text,
            });
        }
    }
    Ok(Some(out))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaTexts {
    pub rows: Vec<Vec<String>>,
}

pub fn area_texts(
    ex: &mut Execution,
    v: &Value,
) -> Result<Option<Result<AreaTexts, &'static str>>, Exception> {
    let Some(range) = v
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<obj::Range>())
    else {
        return Ok(None);
    };
    let (sheet, a) = range.sheet_and_area();
    let sheet = sheet.borrow();
    let (top, bottom) = if a.has_rows() {
        (a.top, a.bottom.saturating_add(1))
    } else {
        (0, sheet.height)
    };
    let (left, right) = if a.has_columns() {
        (a.left, a.right.saturating_add(1))
    } else {
        (0, sheet.width())
    };
    let below = |m: &model::Merge| {
        m.row
            .is_some_and(|r| r.saturating_add(m.height) >= sheet.height)
    };
    if !a.has_rows() && sheet.merges.iter().any(below) {
        return Ok(Some(Err("объединение ниже последней строки")));
    }
    let count = u64::from(bottom.saturating_sub(top));
    ex.charge(count)?;
    ex.reserve(count.saturating_mul(24))?;
    let mut rows = Vec::new();
    for r in top..bottom {
        let mut row: Vec<String> = Vec::new();
        let cells = sheet.rows.get(&r).map(|row| row.cells.range(left..right));
        for (c, cell) in cells.into_iter().flatten() {
            ex.charge(1)?;
            let text = match cell_source_text(cell) {
                Ok(t) => t,
                Err(e) => return Ok(Some(Err(e))),
            };
            if text.is_empty() {
                continue;
            }
            if sheet.under_merge(r, *c) {
                return Ok(Some(Err("текст ячейки под объединением")));
            }
            ex.reserve(text.len() as u64)?;
            let at = usize::try_from(c - left).unwrap_or(usize::MAX);
            row.resize(at, String::new());
            row.push(text);
        }
        rows.push(row);
    }
    Ok(Some(Ok(AreaTexts { rows })))
}

fn cell_source_text(cell: &model::Cell) -> Result<String, &'static str> {
    if cell.fmt.as_ref().is_some_and(|f| f.contains_value())
        || cell.value.is_some()
        || cell.raw_value.is_some()
    {
        return Err("ячейка со значением");
    }
    if cell.markup.is_some() || !cell.formatted.is_empty() {
        return Err("ячейка с форматированной строкой");
    }
    if let Some(p) = &cell.parameter {
        let text = cell.plain_text();
        if cell.shown.is_some()
            || cell.fill_type() != "Parameter"
            || !(text.is_empty() || text == *p)
        {
            return Err("ячейка с параметром и текстом");
        }
        return Ok(p.clone());
    }
    Ok(cell.shown.clone().unwrap_or_else(|| cell.plain_text()))
}
