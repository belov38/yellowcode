use std::path::Path;

use brace::{Doc, Guid, Node};

use super::overlay::new_uuid_v4;
use crate::xml::{XmlNode, parse_xml};
use crate::{Error, Result};

pub const ROLE_CLASS_UUID: &str = "09736b02-9cac-4e3f-b4f7-d3e9576ab948";

const CONFIG_PART_GUIDS: [&str; 7] = [
    "9cd510cd-abfc-11d4-9434-004095e12fc7",
    "9fcd25a0-4822-11d4-9414-008048da11f9",
    "e3687481-0a87-462c-a166-9f34594f9bba",
    "9de14907-ec23-4a07-96f0-85521cb6b53b",
    "51f2d5d8-ea4d-4064-8892-82951750031e",
    "e68182ea-4237-4383-967f-90c1e3370bc7",
    "fb282519-d103-4dd3-bc12-cb271d631dfc",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedRoleXml {
    pub xml_id: Option<Guid>,
    pub name: String,
    pub synonym: Vec<(String, String)>,
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleMetadata {
    pub id: Guid,
    pub name: String,
    pub synonym: Vec<(String, String)>,
    pub comment: String,
}

fn find_child<'a>(node: &'a XmlNode, local_name: &str) -> Option<&'a XmlNode> {
    node.children.iter().find(|c| c.local == local_name)
}

pub(crate) fn parse_role_xml_raw(bytes: &[u8], path: &Path) -> Result<ParsedRoleXml> {
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map_err(
        |_| Error::Build {
            object: path.display().to_string(),
            path: "role".into(),
            what: "role XML is not valid UTF-8".into(),
        },
    )?;
    let root = parse_xml(text.as_bytes()).map_err(|e| Error::Build {
        object: path.display().to_string(),
        path: "role".into(),
        what: format!("invalid role XML: {e}"),
    })?;
    let role_node = if root.local == "Role" {
        &root
    } else {
        find_child(&root, "Role").ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: "role".into(),
            what: "missing <Role> element".into(),
        })?
    };

    let xml_id = match role_node
        .attrs
        .iter()
        .find(|a| a.local == "uuid")
        .map(|a| a.value.trim())
        .filter(|v| !v.is_empty())
    {
        Some(raw) => Some(Guid::parse(raw).ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: "role".into(),
            what: format!("invalid role uuid: {raw}"),
        })?),
        None => None,
    };

    let props = find_child(role_node, "Properties").ok_or_else(|| Error::Build {
        object: path.display().to_string(),
        path: "role".into(),
        what: "missing <Properties> element".into(),
    })?;
    let name = find_child(props, "Name")
        .and_then(|n| n.text.as_deref())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: "role".into(),
            what: "missing or empty <Name>".into(),
        })?;
    let comment = find_child(props, "Comment")
        .and_then(|n| n.text.clone())
        .unwrap_or_default();

    let mut synonym = Vec::new();
    if let Some(syn) = find_child(props, "Synonym") {
        for item in &syn.children {
            if item.local == "item" {
                let lang = find_child(item, "lang")
                    .and_then(|n| n.text.clone())
                    .unwrap_or_default();
                let content = find_child(item, "content")
                    .and_then(|n| n.text.clone())
                    .unwrap_or_default();
                if !lang.is_empty() {
                    synonym.push((lang, content));
                }
            }
        }
    }

    Ok(ParsedRoleXml {
        xml_id,
        name,
        synonym,
        comment,
    })
}

pub fn parse_role_xml(bytes: &[u8], path: &Path) -> Result<RoleMetadata> {
    let parsed = parse_role_xml_raw(bytes, path)?;
    Ok(RoleMetadata {
        id: parsed.xml_id.unwrap_or_else(new_uuid_v4),
        name: parsed.name,
        synonym: parsed.synonym,
        comment: parsed.comment,
    })
}

fn encode_synonym_node(synonym: &[(String, String)]) -> Node {
    let mut syn_items = Vec::with_capacity(1 + synonym.len() * 2);
    syn_items.push(Node::int(synonym.len() as i64));
    for (lang, content) in synonym {
        syn_items.push(Node::str(lang));
        syn_items.push(Node::str(content));
    }
    Node::list(syn_items)
}

pub fn encode_role_metadata(role: &RoleMetadata) -> Vec<u8> {
    let header = Node::list(vec![
        Node::int(3),
        Node::list(vec![Node::int(1), Node::int(0), Node::guid(role.id)]),
        Node::str(&role.name),
        encode_synonym_node(&role.synonym),
        Node::str(&role.comment),
        Node::int(0),
        Node::int(0),
        Node::guid(Guid::NIL),
        Node::int(0),
    ]);

    let body = Node::list(vec![
        Node::int(6),
        header,
        Node::int(1),
        Node::int(0),
        Node::int(0),
    ]);

    let root = Node::list(vec![Node::int(1), body, Node::int(0)]);
    brace::write_doc(&Doc {
        root,
        bom: true,
        lead: String::new(),
        trailer: String::new(),
    })
}

pub(crate) fn patch_role_metadata(
    entry_name: &str,
    base_stored: &[u8],
    role: &RoleMetadata,
) -> Result<Vec<u8>> {
    let inflated =
        zraw::inflate(base_stored, zraw::DEFAULT_LIMIT).map_err(|source| Error::Deflate {
            entry: entry_name.into(),
            source,
        })?;
    let mut doc = brace::parse_doc(&inflated).map_err(|e| Error::Format {
        entry: entry_name.into(),
        what: format!("role entry is not a valid brace document: {e}"),
    })?;
    let syn_slot = doc.root.get_mut(&[1, 1, 3]).ok_or_else(|| Error::Format {
        entry: entry_name.into(),
        what: "role entry lacks Synonym slot [1,1,3]".into(),
    })?;
    *syn_slot = encode_synonym_node(&role.synonym);
    let cmt_slot = doc.root.get_mut(&[1, 1, 4]).ok_or_else(|| Error::Format {
        entry: entry_name.into(),
        what: "role entry lacks Comment slot [1,1,4]".into(),
    })?;
    *cmt_slot = Node::str(&role.comment);
    let out = brace::write_doc(&doc);
    zraw::deflate(&out, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: entry_name.into(),
        source,
    })
}

fn insert_into_part_payload(
    payload: &mut Node,
    part_idx: usize,
    class_uuid: &str,
    object_id: Guid,
) -> Option<bool> {
    let inner = if part_idx == 1 {
        let outer = payload.as_list_mut()?;
        if outer.first().and_then(Node::text) == Some("6") && outer.len() >= 2 {
            outer.get_mut(1)?.as_list_mut()?
        } else {
            outer
        }
    } else {
        payload.as_list_mut()?
    };

    let class_count = inner
        .get(2)
        .and_then(Node::text)
        .and_then(|s| s.trim().parse::<usize>().ok())?;
    let available = inner.len().saturating_sub(3);
    let scan_len = class_count.min(available);

    for item in inner.iter_mut().skip(3).take(scan_len) {
        let Some(list) = item.as_list_mut() else {
            continue;
        };
        if list.first().and_then(Node::text) == Some(class_uuid) {
            let count = list
                .get(1)
                .and_then(Node::text)
                .and_then(|s| s.trim().parse::<usize>().ok())?;
            for entry in list.iter().skip(2).take(count) {
                if entry.as_guid() == Some(object_id) {
                    return Some(false);
                }
            }
            let insert_at = (2 + count).min(list.len());
            list.insert(insert_at, Node::guid(object_id));
            if let Some(count_slot) = list.get_mut(1) {
                *count_slot = Node::int((count + 1) as i64);
            }
            return Some(true);
        }
    }

    let insert_at = (3 + scan_len).min(inner.len());
    inner.insert(
        insert_at,
        Node::list(vec![
            Node::atom(class_uuid),
            Node::int(1),
            Node::guid(object_id),
        ]),
    );
    if let Some(count_slot) = inner.get_mut(2) {
        *count_slot = Node::int((scan_len + 1) as i64);
    }
    Some(true)
}

pub fn insert_object_into_cfg_for_kind(
    cfg_entry: &str,
    cfg_stored: &[u8],
    kind: crate::MdKind,
    class_uuid: &str,
    object_id: Guid,
) -> Result<Vec<u8>> {
    let part_idx = crate::cfe_build::part_index_for_kind(kind);
    let target_part_guid =
        CONFIG_PART_GUIDS
            .get(part_idx)
            .copied()
            .ok_or_else(|| Error::Format {
                entry: cfg_entry.into(),
                what: format!("invalid configuration part index {part_idx}"),
            })?;

    let inflated =
        zraw::inflate(cfg_stored, zraw::DEFAULT_LIMIT).map_err(|source| Error::Deflate {
            entry: cfg_entry.into(),
            source,
        })?;
    let mut doc = brace::parse_doc(&inflated).map_err(|e| Error::Format {
        entry: cfg_entry.into(),
        what: format!("configuration entry is not a valid brace document: {e}"),
    })?;

    let root = doc.root.as_list_mut().ok_or_else(|| Error::Format {
        entry: cfg_entry.into(),
        what: "configuration root is not a list".into(),
    })?;
    let n_parts = root
        .get(2)
        .and_then(Node::text)
        .and_then(|s| s.trim().parse::<usize>().ok())
        .ok_or_else(|| Error::Format {
            entry: cfg_entry.into(),
            what: "configuration root lacks part count".into(),
        })?;

    let mut matched_part = false;
    for part in root.iter_mut().skip(3).take(n_parts) {
        let Some(pair) = part.as_list_mut() else {
            continue;
        };
        if pair.first().and_then(Node::text) != Some(target_part_guid) {
            continue;
        }
        let payload = pair.get_mut(1).ok_or_else(|| Error::Format {
            entry: cfg_entry.into(),
            what: format!("configuration part {target_part_guid} lacks payload"),
        })?;
        if insert_into_part_payload(payload, part_idx, class_uuid, object_id).is_none() {
            return Err(Error::Format {
                entry: cfg_entry.into(),
                what: format!(
                    "configuration part {target_part_guid} has malformed class list header"
                ),
            });
        }
        matched_part = true;
        break;
    }
    if !matched_part {
        return Err(Error::Format {
            entry: cfg_entry.into(),
            what: format!("configuration part {target_part_guid} not found for class {class_uuid}"),
        });
    }

    let out = brace::write_doc(&doc);
    zraw::deflate(&out, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: cfg_entry.into(),
        source,
    })
}

pub fn insert_object_into_cfg(
    cfg_entry: &str,
    cfg_stored: &[u8],
    class_uuid: &str,
    object_id: Guid,
) -> Result<Vec<u8>> {
    let schema = mdschema::schema()?;
    let kind = crate::MdKind::all()
        .iter()
        .copied()
        .find(|k| {
            schema
                .kind(k.as_str())
                .and_then(|s| s.class.as_deref())
                .is_some_and(|c| c.eq_ignore_ascii_case(class_uuid))
        })
        .ok_or_else(|| Error::Format {
            entry: cfg_entry.into(),
            what: format!("unknown platform class UUID {class_uuid}"),
        })?;
    insert_object_into_cfg_for_kind(cfg_entry, cfg_stored, kind, class_uuid, object_id)
}

pub fn insert_role_into_cfg(cfg_entry: &str, cfg_stored: &[u8], role_id: Guid) -> Result<Vec<u8>> {
    insert_object_into_cfg_for_kind(
        cfg_entry,
        cfg_stored,
        crate::MdKind::Role,
        ROLE_CLASS_UUID,
        role_id,
    )
}
