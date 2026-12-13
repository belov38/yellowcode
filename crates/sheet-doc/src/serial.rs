use crate::model::{Cell, Row, Sheet};
use brace::Node;
use bsl_lib::xdto::QName;
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec, XdtoCodec, XdtoCtx, XdtoData};
use bsl_vm::{Exception, Execution, HostError, ObjRef, Value};
use std::rc::Rc;

const ZERO_GUID: &str = "00000000-0000-0000-0000-000000000000";

pub(crate) struct Refused;

fn refuse(ex: &mut Execution, what: &str) -> Exception {
    ex.error(HostError::not_implemented("ТабличныйДокумент", what))
}

fn plain_cell_text(cell: &Cell) -> Option<&str> {
    if cell.fmt.is_some()
        || !cell.formatted.is_empty()
        || cell.empty_text
        || cell.parameter.is_some()
        || cell.detail_parameter.is_some()
        || cell.picture_parameter.is_some()
        || !cell.values.is_empty()
        || !matches!(cell.details, Value::Undefined)
        || cell.shown.is_some()
        || cell.raw_value.is_some()
        || cell.zero_format
        || cell.value.is_some()
        || !cell.props.is_empty()
    {
        return None;
    }
    let [(lang, text)] = cell.text.as_slice() else {
        return None;
    };
    if !(lang.is_empty() || lang == "#") || text.is_empty() {
        return None;
    }
    Some(text.as_str())
}

fn is_plain_text_sheet(sheet: &Sheet) -> bool {
    if sheet.languages.is_some()
        || sheet.template_mode
        || sheet.default_format.is_some()
        || !sheet.named.is_empty()
        || !sheet.merges.is_empty()
        || !sheet.other.is_empty()
        || !sheet.pictures.is_empty()
        || sheet.rows.is_empty()
    {
        return false;
    }
    let cols_ok = sheet.columns.is_empty()
        || matches!(
            sheet.columns.as_slice(),
            [c] if c.id.is_none() && c.default.is_none() && c.items.is_empty()
        );
    if !cols_ok {
        return false;
    }
    sheet.rows.values().all(is_plain_row)
}

fn is_plain_row(row: &Row) -> bool {
    row.fmt.is_none()
        && row.columns_id.is_none()
        && !row.cells.is_empty()
        && row.cells.values().all(|c| plain_cell_text(c).is_some())
}

fn atom(n: usize) -> Node {
    Node::atom(n.to_string())
}

fn atom_u32(n: u32) -> Node {
    Node::atom(n.to_string())
}

fn plain_moxel_node(sheet: &Sheet) -> Option<Node> {
    let mut items = vec![
        Node::int(8),
        Node::int(1),
        Node::int(12),
        Node::List(vec![
            Node::str("#"),
            Node::str(""),
            Node::int(1),
            Node::int(1),
            Node::str("#"),
            Node::str("Язык по умолчанию"),
            Node::str("Язык по умолчанию"),
            Node::int(0),
        ]),
        Node::List(vec![Node::int(128), Node::int(72)]),
        Node::List(vec![Node::int(0)]),
        Node::int(0),
        Node::List(vec![Node::int(0), Node::int(0)]),
        Node::List(vec![Node::int(0), Node::int(0)]),
        Node::List(vec![Node::int(0), Node::int(0)]),
        Node::List(vec![Node::int(0), Node::int(0)]),
        Node::List(vec![Node::int(0), Node::int(0)]),
        Node::List(vec![Node::int(0), Node::int(0)]),
        Node::int(0),
        Node::int(2),
        atom(sheet.rows.len()),
    ];
    for (&r, row) in &sheet.rows {
        items.push(atom_u32(r));
        items.push(Node::int(0));
        items.push(atom(row.cells.len()));
        for (&c, cell) in &row.cells {
            let text = plain_cell_text(cell)?;
            items.push(atom_u32(c));
            items.push(Node::List(vec![
                Node::int(16),
                Node::int(0),
                Node::List(vec![
                    Node::int(1),
                    Node::int(1),
                    Node::List(vec![Node::str("#"), Node::str(text)]),
                ]),
                Node::int(0),
            ]));
        }
    }
    items.push(Node::List(vec![
        atom_u32(sheet.width()),
        Node::int(0),
        Node::atom(ZERO_GUID),
        Node::int(0),
    ]));
    items.push(atom_u32(sheet.height));
    items.push(Node::int(0));
    items.extend(std::iter::repeat_n(Node::int(0), 7));
    items.extend(std::iter::repeat_n(Node::List(vec![Node::int(0)]), 4));
    items.push(Node::str(""));
    let mut print = vec![Node::int(0), Node::int(6)];
    for key in 6..=11 {
        print.push(Node::int(key));
        print.push(Node::List(vec![Node::str("N"), Node::int(1000)]));
    }
    items.push(Node::List(vec![Node::List(print)]));
    items.push(Node::List(vec![
        Node::int(0),
        Node::int(-1),
        Node::int(-1),
        Node::int(-1),
        Node::int(-1),
        Node::atom(ZERO_GUID),
    ]));
    items.extend([
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(1),
        Node::int(0),
        Node::int(1),
    ]);
    items.extend(std::iter::repeat_n(Node::int(0), 5));
    items.push(Node::int(2));
    items.push(Node::List(vec![
        Node::int(4),
        Node::int(3),
        Node::List(vec![Node::int(-1)]),
        Node::int(3),
    ]));
    items.push(Node::List(vec![
        Node::int(4),
        Node::int(3),
        Node::List(vec![Node::int(-3)]),
        Node::int(3),
    ]));
    items.push(Node::int(0));
    items.push(Node::int(0));
    items.push(Node::int(0));
    items.push(Node::str(""));
    items.push(Node::int(0));
    items.push(Node::List(vec![
        Node::int(3),
        Node::int(0),
        Node::int(0),
        Node::int(100),
        Node::int(1),
        Node::int(1),
        Node::int(0),
        Node::int(1),
        Node::int(1),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::str(""),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(0),
    ]));
    items.push(Node::List(vec![Node::int(0)]));
    items.extend([
        Node::int(0),
        Node::int(0),
        Node::int(0),
        Node::int(1),
        Node::int(0),
        Node::int(0),
        Node::int(0),
    ]);
    Some(Node::List(items))
}

impl ValueCodec for Refused {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(doc) = v.as_any().downcast_ref::<crate::obj::Doc>() else {
            return Err(refuse(ex, "внутренняя сериализация"));
        };
        if !doc.has_default_props() || !doc.drawings.borrow().is_empty() {
            return Err(refuse(ex, "внутренняя сериализация"));
        }
        let sheet = doc.sheet.borrow();
        if !is_plain_text_sheet(&sheet) {
            return Err(refuse(ex, "внутренняя сериализация"));
        }
        let text_bytes: u64 = sheet
            .rows
            .values()
            .flat_map(|r| r.cells.values())
            .filter_map(plain_cell_text)
            .map(|t| t.len() as u64 + 64)
            .sum();
        w.account(ex, 1024u64.saturating_add(text_bytes))?;
        let Some(node) = plain_moxel_node(&sheet) else {
            return Err(refuse(ex, "внутренняя сериализация"));
        };
        Ok(Some(vec![node]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        _: &[brace::Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(refuse(ex, "внутренняя сериализация"))
    }
}

impl XdtoCodec for Refused {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        _: &ObjRef,
        _: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        Err(refuse(ex, "сериализация XDTO"))
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        _: &XdtoData,
        _: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        Err(refuse(ex, "сериализация XDTO"))
    }

    fn xdto_type(&self) -> QName {
        QName::new(crate::xml::NS, "SpreadsheetDocument")
    }

    fn root_xml(&self, v: &ObjRef) -> Option<Rc<str>> {
        v.as_any().downcast_ref::<crate::obj::Doc>()?.source()
    }
}
