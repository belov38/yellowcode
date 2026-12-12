use super::{AdditionalIndex, IndexField, R};
use crate::MdObject;
use brace::{Guid, Node};
use md_xmlout::codec::parts::additional_indexes::{
    is_index_field, standard_field_name, table_fields,
};
use md_xmlout::codec::parts::misc::{at, atext};

pub const INDEX_CLASS: &str = "4b3b32e1-14f6-4ce8-b4c4-1bc85a74237e";
pub const FIELD_CLASS: &str = "07c5e7a4-56de-47f1-9895-724a499e8a8c";

fn list(n: &Node) -> R<&[Node]> {
    n.as_list().ok_or("shape")
}

fn counted(n: &Node) -> R<&[Node]> {
    let l = list(n)?;
    let k: usize = atext(l, 0)?.trim().parse().map_err(|_| "number")?;
    let items = l.get(1..).ok_or("shape")?;
    if items.len() != k {
        return Err("count");
    }
    Ok(items)
}

fn guid(n: &Node) -> R<Guid> {
    n.text().and_then(Guid::parse).ok_or("uuid")
}

fn typed<'a>(n: &'a Node, class: &str) -> R<&'a [Node]> {
    let l = list(n)?;
    if l.len() != 3 || atext(l, 0)? != "#" {
        return Err("shape");
    }
    if atext(l, 1)? != class {
        return Err("class");
    }
    let body = list(at(l, 2)?)?;
    if atext(body, 0)? != "1" {
        return Err("version");
    }
    Ok(body)
}

fn field(owner: &MdObject, table: Guid, n: &Node) -> R<IndexField> {
    let body = typed(n, FIELD_CLASS)?;
    if body.len() != 2 {
        return Err("shape");
    }
    let slot = list(at(body, 1)?)?;
    match slot {
        [code] => {
            let code: i64 = code.text().ok_or("shape")?.parse().map_err(|_| "number")?;
            standard_field_name(owner.kind, table == owner.id, code).ok_or("standard_field")?;
            Ok(IndexField::Standard(code))
        }
        [tag, id] if tag.text() == Some("0") => {
            let id = guid(id)?;
            table_fields(owner, table)
                .ok_or("table")?
                .iter()
                .any(|c| c.id == id && is_index_field(c.tag))
                .then_some(IndexField::Field(id))
                .ok_or("field")
        }
        _ => Err("field_shape"),
    }
}

fn fields(owner: &MdObject, table: Guid, n: &Node) -> R<Vec<IndexField>> {
    counted(n)?.iter().map(|f| field(owner, table, f)).collect()
}

fn index(owner: &MdObject, n: &Node) -> R<AdditionalIndex> {
    let b = typed(n, INDEX_CLASS)?;
    if b.len() != 8 {
        return Err("shape");
    }
    let id = guid(at(b, 1)?)?;
    let name = match at(b, 4)? {
        Node::Str(s) => s.clone(),
        _ => return Err("name"),
    };
    let t = list(at(b, 5)?)?;
    if t.len() != 2 || atext(t, 0)? != "0" {
        return Err("table_shape");
    }
    let table = guid(at(t, 1)?)?;
    table_fields(owner, table).ok_or("table")?;
    if atext(b, 6)? != "1" || guid(at(b, 7)?)? != Guid::default() {
        return Err("tail");
    }
    Ok(AdditionalIndex {
        id,
        name,
        table,
        indexed: fields(owner, table, at(b, 2)?)?,
        additional: fields(owner, table, at(b, 3)?)?,
    })
}

pub(crate) fn parse_additional_indexes(owner: &MdObject, t: &Node) -> R<Vec<AdditionalIndex>> {
    let l = list(t)?;
    if l.len() != 2 || atext(l, 0)? != "1" {
        return Err("version");
    }
    let items = counted(at(l, 1)?)?;
    if items.is_empty() {
        return Err("empty");
    }
    items.iter().map(|n| index(owner, n)).collect()
}
