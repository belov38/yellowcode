use super::XML_HEAD;
use crate::{DUMP_VERSION, XmlWriter};
use md_model::parts::{AdditionalIndex, IndexField};
use md_model::{ChildTag, MdKind, MdObject};

pub const SUBNAME: &str = "AdditionalIndexes";

pub fn entry_suffix(kind: MdKind) -> Option<&'static str> {
    mdschema::static_schema()
        .table("rights/configdump.json")?
        .get("subnames")?
        .get(kind.as_str())?
        .as_object()?
        .iter()
        .find(|(_, v)| v.as_str() == Some(SUBNAME))
        .map(|(k, _)| *k)
}

fn static_std_attrs(owner: MdKind) -> Option<&'static [(&'static str, mdschema::StaticValue)]> {
    mdschema::static_schema()
        .table("stdattrs.json")?
        .get(owner.as_str())?
        .as_object()
}

pub fn standard_field_name(owner: MdKind, own: bool, code: i64) -> Option<&'static str> {
    if own {
        return static_std_attrs(owner)?
            .iter()
            .find(|(c, _)| c.parse::<i64>().ok() == Some(code))
            .and_then(|(_, n)| n.as_str());
    }
    if !tabular_rule_observed(owner) {
        return None;
    }
    match code {
        TABULAR_LINE_NUMBER => Some("LineNumber"),
        _ if Some(code) == owner_ref(owner) => Some("Ref"),
        _ => None,
    }
}

fn tabular_rule_observed(owner: MdKind) -> bool {
    matches!(owner, MdKind::Catalog | MdKind::Document)
}

pub fn standard_field_code(owner: MdKind, own: bool, name: &str) -> Option<i64> {
    if own {
        return static_std_attrs(owner)?
            .iter()
            .find(|(_, n)| n.as_str() == Some(name))
            .and_then(|(c, _)| c.parse().ok());
    }
    if !tabular_rule_observed(owner) {
        return None;
    }
    match name {
        "LineNumber" => Some(TABULAR_LINE_NUMBER),
        "Ref" => owner_ref(owner),
        _ => None,
    }
}

const TABULAR_LINE_NUMBER: i64 = -10;

fn owner_ref(owner: MdKind) -> Option<i64> {
    static_std_attrs(owner)?
        .iter()
        .find(|(_, n)| n.as_str() == Some("Ref"))
        .and_then(|(c, _)| c.parse().ok())
}

pub fn table_fields(owner: &MdObject, table: brace::Guid) -> Option<&[md_model::Child]> {
    if table == owner.id {
        return Some(&owner.children);
    }
    owner
        .children
        .iter()
        .find(|c| c.tag == ChildTag::TabularSection && c.id == table)
        .map(|c| c.children.as_slice())
}

pub fn is_index_field(tag: ChildTag) -> bool {
    matches!(
        tag,
        ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
    )
}

pub fn table_name(owner: &MdObject, table: brace::Guid) -> Option<String> {
    let root = format!("{}.{}", owner.kind.as_str(), owner.name);
    if table == owner.id {
        return Some(root);
    }
    owner
        .children
        .iter()
        .find(|c| c.tag == ChildTag::TabularSection && c.id == table)
        .map(|c| format!("{root}.{}", c.name))
}

fn field_name(owner: &MdObject, table: brace::Guid, f: &IndexField) -> Option<String> {
    match *f {
        IndexField::Standard(code) => {
            standard_field_name(owner.kind, table == owner.id, code).map(str::to_owned)
        }
        IndexField::Field(id) => table_fields(owner, table)?
            .iter()
            .find(|c| c.id == id && is_index_field(c.tag))
            .map(|c| c.name.clone()),
    }
}

pub fn additional_indexes_xml(owner: &MdObject, list: &[AdditionalIndex]) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let mut w = XmlWriter::new(1);
    for ix in list {
        w.open("AdditionalIndex", &[("id", &ix.id.to_string())]);
        w.leaf("Name", Some(&ix.name), &[]);
        w.leaf("Table", Some(&table_name(owner, ix.table)?), &[]);
        for (tag, fields) in [
            ("IndexedFields", &ix.indexed),
            ("AdditionalFields", &ix.additional),
        ] {
            if fields.is_empty() {
                w.leaf(tag, None, &[]);
                continue;
            }
            w.open(tag, &[]);
            for f in fields {
                w.leaf("Field", Some(&field_name(owner, ix.table, f)?), &[]);
            }
            w.close(tag);
        }
        w.close("AdditionalIndex");
    }
    let body = w.text();
    Some(format!(
        "{XML_HEAD}\r\n<AdditionalIndexes xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         version=\"{DUMP_VERSION}\">\r\n{body}\r\n</AdditionalIndexes>"
    ))
}
