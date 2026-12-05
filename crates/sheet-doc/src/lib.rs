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

pub mod model;
mod obj;
mod serial;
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
}

pub fn from_template_xml(text: &str) -> Result<Value, XmlError> {
    let sheet = xml::read(text)?;
    let doc = obj::new_doc(sheet)
        .ok_or_else(|| XmlError("the catalog has no SpreadsheetDocument".into()))?;
    doc.set_source(Rc::from(text));
    Ok(Value::Object(doc))
}

pub fn sheet_of(v: &Value) -> Option<model::Sheet> {
    obj::doc_of(v).map(|d| d.sheet.borrow().clone())
}

pub fn is_document(v: &Value) -> bool {
    obj::doc_of(v).is_some()
}

pub fn to_xml(ex: &mut Execution, v: &Value) -> Result<Option<String>, Exception> {
    let Some(doc) = obj::doc_of(v) else {
        return Ok(None);
    };
    let sheet = doc.sheet.borrow().clone();
    let mut shown = std::collections::BTreeMap::new();
    for (r, row) in &sheet.rows {
        for (c, cell) in &row.cells {
            if cell.shown.is_some() || cell.fill_type() != "Text" {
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
