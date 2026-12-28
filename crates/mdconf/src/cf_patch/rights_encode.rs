use std::collections::{HashMap, HashSet};

use brace::{Doc, Guid, Node};
use mdschema::Schema;

use crate::parts::{ObjectRights, Restriction, Right, RightTarget, Rights};
use crate::{Configuration, Error, Result};

const STANDARD_ATTRIBUTE_CLASS: &str = "03f171e8-326f-41c6-9fa5-932a0b12cddf";
const STANDARD_SECTION_CLASS: &str = "28db313d-dbc2-4b83-8c4a-d2aeee708062";

fn bool_atom(v: bool) -> Node {
    if v { Node::int(1) } else { Node::int(-1) }
}

fn role_flag_atom(v: bool) -> Node {
    if v {
        Node::int(1)
    } else {
        Node::int(i64::from(u32::MAX))
    }
}

fn to_crlf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn right_guid_map() -> Result<HashMap<Right, Guid>> {
    let tables = mdschema::rights::rights_tables()?;
    let mut map = HashMap::with_capacity(tables.rights.len());
    for (guid_str, name) in &tables.rights {
        if let (Some(right), Some(guid)) = (Right::from_name(name), Guid::parse(guid_str)) {
            map.insert(right, guid);
        }
    }
    Ok(map)
}

fn encode_objref(cfg: &Configuration, obj: &ObjectRights, adopted_ids: &HashSet<Guid>) -> Node {
    match obj.target {
        RightTarget::Configuration => Node::list(vec![
            Node::int(1),
            Node::guid(cfg.id),
            Node::int(0),
            Node::int(0),
        ]),
        RightTarget::Object(id) => {
            let flag = if adopted_ids.contains(&id) { 3 } else { 0 };
            Node::list(vec![
                Node::int(1),
                Node::guid(id),
                Node::int(0),
                Node::int(flag),
            ])
        }
        RightTarget::Child { id, field } => Node::list(vec![
            Node::int(1),
            Node::guid(id),
            Node::int(0),
            Node::int(i64::from(field)),
        ]),
        RightTarget::StandardAttribute { owner, id } => {
            let class_guid = if obj.full_name.contains(".StandardTabularSection.") {
                STANDARD_SECTION_CLASS
            } else {
                STANDARD_ATTRIBUTE_CLASS
            };
            Node::list(vec![
                Node::int(1),
                Node::guid(owner),
                Node::int(1),
                Node::list(vec![Node::int(i64::from(id)), Node::atom(class_guid)]),
                Node::int(1),
            ])
        }
    }
}

fn encode_rls_field(
    name_to_id: &HashMap<&str, Guid>,
    schema: &Schema,
    field_full_name: &str,
) -> Result<Node> {
    if let Some((owner, sa_name)) = field_full_name.rsplit_once(".StandardAttribute.") {
        let sid = mdconf_core::patch_encode::resolve_std_attr_id(schema, owner, sa_name)
            .ok_or_else(|| Error::Build {
                object: field_full_name.into(),
                path: "rights".into(),
                what: format!("unknown or ambiguous RLS standard attribute {sa_name} on {owner}"),
            })?;
        return Ok(Node::list(vec![
            Node::list(vec![Node::int(0)]),
            Node::list(vec![Node::int(i64::from(sid))]),
        ]));
    }
    let id = name_to_id
        .get(field_full_name)
        .copied()
        .ok_or_else(|| Error::Build {
            object: field_full_name.into(),
            path: "rights".into(),
            what: format!("unresolved RLS field {field_full_name}"),
        })?;
    Ok(Node::list(vec![
        Node::list(vec![Node::int(0)]),
        Node::list(vec![Node::int(0), Node::guid(id)]),
    ]))
}

fn encode_restriction(
    name_to_id: &HashMap<&str, Guid>,
    schema: &Schema,
    r: &Restriction,
) -> Result<Node> {
    let mut items = Vec::with_capacity(3 + r.fields.len());
    items.push(Node::int(1));
    items.push(Node::str(to_crlf(&r.condition)));
    items.push(Node::int(r.fields.len() as i64));
    for f in &r.fields {
        items.push(encode_rls_field(name_to_id, schema, f)?);
    }
    Ok(Node::list(items))
}

fn encode_rightlist(
    obj: &ObjectRights,
    right_guids: &HashMap<Right, Guid>,
    name_to_id: &HashMap<&str, Guid>,
    schema: &Schema,
) -> Result<Node> {
    let has_restrictions = obj.rights.iter().any(|rv| !rv.restrictions.is_empty());
    if !has_restrictions {
        let mut items = Vec::with_capacity(1 + obj.rights.len() * 2);
        items.push(Node::int(0));
        for rv in &obj.rights {
            let guid = right_guids
                .get(&rv.right)
                .copied()
                .ok_or_else(|| Error::Build {
                    object: obj.full_name.clone(),
                    path: "rights".into(),
                    what: format!("no platform GUID for right {:?}", rv.right),
                })?;
            items.push(Node::guid(guid));
            items.push(bool_atom(rv.value));
        }
        return Ok(Node::list(items));
    }

    let mut items = Vec::with_capacity(3 + obj.rights.len() * 3);
    items.push(Node::int(1));
    items.push(Node::int(obj.rights.len() as i64));
    let mut restricted: Vec<(Guid, &[Restriction])> = Vec::new();
    for rv in &obj.rights {
        let guid = right_guids
            .get(&rv.right)
            .copied()
            .ok_or_else(|| Error::Build {
                object: obj.full_name.clone(),
                path: "rights".into(),
                what: format!("no platform GUID for right {:?}", rv.right),
            })?;
        items.push(Node::guid(guid));
        items.push(bool_atom(rv.value));
        if !rv.restrictions.is_empty() {
            restricted.push((guid, &rv.restrictions));
        }
    }
    items.push(Node::int(restricted.len() as i64));
    for (guid, rls_list) in restricted {
        let mut rls_nodes = Vec::with_capacity(1 + rls_list.len());
        rls_nodes.push(Node::int(rls_list.len() as i64));
        for r in rls_list {
            rls_nodes.push(encode_restriction(name_to_id, schema, r)?);
        }
        items.push(Node::list(vec![Node::guid(guid), Node::list(rls_nodes)]));
    }
    Ok(Node::list(items))
}

pub fn encode_rights_brace(cfg: &Configuration, rights: &Rights) -> Result<Vec<u8>> {
    encode_rights_brace_with_adopted(cfg, rights, &HashSet::new())
}

pub fn encode_rights_brace_with_adopted(
    cfg: &Configuration,
    rights: &Rights,
    adopted_ids: &HashSet<Guid>,
) -> Result<Vec<u8>> {
    if let Some(o) = (rights.objects.iter()).find(|o| o.target.owner_of_part().is_some()) {
        return Err(Error::Build {
            object: o.full_name.clone(),
            path: "rights".into(),
            what: "a standard attribute stored with two parts is not written".into(),
        });
    }
    let right_guids = right_guid_map()?;
    let schema = mdschema::schema()?;
    let name_to_id: HashMap<&str, Guid> = cfg
        .index
        .names
        .iter()
        .map(|(id, name)| (name.as_str(), *id))
        .collect();

    let mut obj_nodes = Vec::with_capacity(1 + rights.objects.len());
    obj_nodes.push(Node::int(rights.objects.len() as i64));
    for obj in &rights.objects {
        let objref = encode_objref(cfg, obj, adopted_ids);
        let rightlist = encode_rightlist(obj, &right_guids, &name_to_id, schema)?;
        obj_nodes.push(Node::list(vec![objref, rightlist]));
    }

    let mut tmpl_nodes = Vec::with_capacity(1 + rights.templates.len());
    tmpl_nodes.push(Node::int(rights.templates.len() as i64));
    for (name, cond) in &rights.templates {
        tmpl_nodes.push(Node::list(vec![Node::str(name), Node::str(to_crlf(cond))]));
    }

    let root = Node::list(vec![
        Node::int(10),
        Node::list(obj_nodes),
        Node::list(tmpl_nodes),
        role_flag_atom(rights.set_for_new_objects),
        role_flag_atom(rights.set_for_attributes_by_default),
        Node::int(i64::from(rights.independent_rights_of_child_objects)),
        Node::int(i64::from(u32::MAX)),
    ]);
    Ok(brace::write_doc(&Doc {
        root,
        bom: true,
        lead: String::new(),
        trailer: String::new(),
    }))
}
