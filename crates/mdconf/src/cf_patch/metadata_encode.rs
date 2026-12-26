use std::collections::{HashMap, HashSet};
use std::path::Path;

use brace::{Doc, Guid, Node};
use md_model::index::TypeOwner;
use mdconf_core::patch_encode::{PropertyEncoder, resolve_prop_slot};
use mdconf_core::xml_in::{NamespaceContext, NamespaceScope, ValueReader};
use mdschema::{ChildSpec, KindSpec, MdKind, PropSpec, Schema};
use unicode_normalization::UnicodeNormalization;

use super::overlay::new_uuid_v4;
use crate::xml::{XmlNode, parse_xml};
use crate::{Child, ChildTag, Configuration, Error, GeneratedType, MdObject, Result};

pub fn is_supported_metadata_kind(kind: MdKind) -> bool {
    matches!(
        kind,
        MdKind::Catalog
            | MdKind::Document
            | MdKind::InformationRegister
            | MdKind::AccumulationRegister
            | MdKind::Enum
            | MdKind::Constant
            | MdKind::CommonModule
    )
}

fn nfc_lower(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase()
}

fn eq_1c(a: &str, b: &str) -> bool {
    nfc_lower(a) == nfc_lower(b)
}

fn find_child<'a>(node: &'a XmlNode, local_name: &str) -> Option<&'a XmlNode> {
    node.children.iter().find(|c| c.local == local_name)
}

fn child_tag_from_str(tag: &str) -> Option<ChildTag> {
    match tag {
        "Attribute" => Some(ChildTag::Attribute),
        "TabularSection" => Some(ChildTag::TabularSection),
        "Dimension" => Some(ChildTag::Dimension),
        "Resource" => Some(ChildTag::Resource),
        "EnumValue" => Some(ChildTag::EnumValue),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedChildHeader {
    pub tag: String,
    pub child_tag: ChildTag,
    pub xml_id: Option<Guid>,
    pub name: String,
    pub generated_types: Vec<(String, Guid, Guid)>,
    pub nested: Vec<ParsedChildHeader>,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedObjectXml {
    pub kind: MdKind,
    pub xml_id: Option<Guid>,
    pub name: String,
    pub generated_types: Vec<(String, Guid, Guid)>,
    pub children: Vec<ParsedChildHeader>,
    pub root: XmlNode,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedChild {
    pub tag: String,
    pub child_tag: ChildTag,
    pub id: Guid,
    pub name: String,
    pub is_new: bool,
    pub generated_types: Vec<(String, Guid, Guid)>,
    pub nested: Vec<ResolvedChild>,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedMetadataObject {
    pub parsed: ParsedObjectXml,
    pub id: Guid,
    pub is_new: bool,
    pub generated_types: Vec<(String, Guid, Guid)>,
    pub children: Vec<ResolvedChild>,
}

fn parse_uuid_attr(node: &XmlNode, path: &Path, label: &str) -> Result<Option<Guid>> {
    match node
        .attrs
        .iter()
        .find(|a| a.local == "uuid")
        .map(|a| a.value.trim())
        .filter(|v| !v.is_empty())
    {
        Some(raw) => {
            let g = Guid::parse(raw).ok_or_else(|| Error::Build {
                object: path.display().to_string(),
                path: label.into(),
                what: format!("invalid uuid attribute: {raw}"),
            })?;
            Ok(Some(g))
        }
        None => Ok(None),
    }
}

fn parse_internal_info(node: &XmlNode, path: &Path) -> Result<Vec<(String, Guid, Guid)>> {
    let mut out = Vec::new();
    let Some(ii) = find_child(node, "InternalInfo") else {
        return Ok(out);
    };
    for gt in &ii.children {
        if gt.local != "GeneratedType" {
            continue;
        }
        let Some(cat) = gt
            .attrs
            .iter()
            .find(|a| a.local == "category")
            .map(|a| a.value.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let type_id = find_child(gt, "TypeId")
            .and_then(|n| n.text.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|raw| {
                Guid::parse(raw).ok_or_else(|| Error::Build {
                    object: path.display().to_string(),
                    path: format!("InternalInfo.{cat}.TypeId"),
                    what: format!("invalid TypeId guid: {raw}"),
                })
            })
            .transpose()?;
        let value_id = find_child(gt, "ValueId")
            .and_then(|n| n.text.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|raw| {
                Guid::parse(raw).ok_or_else(|| Error::Build {
                    object: path.display().to_string(),
                    path: format!("InternalInfo.{cat}.ValueId"),
                    what: format!("invalid ValueId guid: {raw}"),
                })
            })
            .transpose()?;
        if let (Some(tid), Some(vid)) = (type_id, value_id) {
            out.push((cat, tid, vid));
        }
    }
    Ok(out)
}

fn parse_child_headers(
    parent: &XmlNode,
    path: &Path,
    allow_nested: bool,
) -> Result<Vec<ParsedChildHeader>> {
    let mut out = Vec::new();
    let mut seen_names: HashSet<(String, String)> = HashSet::new();
    let Some(co) = find_child(parent, "ChildObjects") else {
        return Ok(out);
    };
    for child in &co.children {
        let Some(child_tag) = child_tag_from_str(&child.local) else {
            continue;
        };
        let xml_id = parse_uuid_attr(child, path, &child.local)?;
        let props = find_child(child, "Properties").ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: child.local.clone(),
            what: format!("missing <Properties> on <{}>", child.local),
        })?;
        let name = find_child(props, "Name")
            .and_then(|n| n.text.as_deref())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::Build {
                object: path.display().to_string(),
                path: child.local.clone(),
                what: format!("missing or empty <Name> on <{}>", child.local),
            })?;
        if !seen_names.insert((child.local.clone(), nfc_lower(&name))) {
            return Err(Error::Build {
                object: path.display().to_string(),
                path: child.local.clone(),
                what: format!("duplicate child {}.{} in <ChildObjects>", child.local, name),
            });
        }
        let generated_types = parse_internal_info(child, path)?;
        let nested = if allow_nested && child_tag == ChildTag::TabularSection {
            parse_child_headers(child, path, false)?
        } else {
            Vec::new()
        };
        out.push(ParsedChildHeader {
            tag: child.local.clone(),
            child_tag,
            xml_id,
            name,
            generated_types,
            nested,
        });
    }
    Ok(out)
}

pub(crate) fn parse_object_xml(
    expected_kind: MdKind,
    bytes: &[u8],
    path: &Path,
) -> Result<ParsedObjectXml> {
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map_err(
        |_| Error::Build {
            object: path.display().to_string(),
            path: "xml".into(),
            what: "metadata XML is not valid UTF-8".into(),
        },
    )?;
    let root = parse_xml(text.as_bytes()).map_err(|e| Error::Build {
        object: path.display().to_string(),
        path: "xml".into(),
        what: format!("invalid metadata XML: {e}"),
    })?;
    let expected_tag = expected_kind.as_str();
    let obj_node = if root.local == expected_tag {
        &root
    } else {
        find_child(&root, expected_tag).ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: "xml".into(),
            what: format!("missing <{expected_tag}> element"),
        })?
    };

    let xml_id = parse_uuid_attr(obj_node, path, expected_tag)?;
    let props = find_child(obj_node, "Properties").ok_or_else(|| Error::Build {
        object: path.display().to_string(),
        path: expected_tag.into(),
        what: "missing <Properties> element".into(),
    })?;
    let name = find_child(props, "Name")
        .and_then(|n| n.text.as_deref())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: expected_tag.into(),
            what: "missing or empty <Name>".into(),
        })?;
    let generated_types = parse_internal_info(obj_node, path)?;
    let children = parse_child_headers(obj_node, path, true)?;

    Ok(ParsedObjectXml {
        kind: expected_kind,
        xml_id,
        name,
        generated_types,
        children,
        root,
    })
}

pub(crate) fn fill_generated_types(
    spec_ii: &[mdschema::InternalInfoSpec],
    xml_gts: &[(String, Guid, Guid)],
    existing_gts: &[GeneratedType],
    is_existing: bool,
) -> Result<Vec<(String, Guid, Guid)>> {
    let mut out = Vec::with_capacity(spec_ii.len());
    for ii in spec_ii {
        let xml_match = xml_gts.iter().find(|(c, _, _)| c == &ii.category);
        let existing_match = existing_gts.iter().find(|g| g.category == ii.category);
        let pair = if is_existing {
            if let Some(ex) = existing_match {
                if let Some((_, xtid, xvid)) = xml_match
                    && (*xtid != ex.type_id || *xvid != ex.value_id)
                {
                    return Err(Error::Build {
                        object: ii.category.clone(),
                        path: "InternalInfo".into(),
                        what: format!(
                            "GeneratedType {} ({xtid}/{xvid}) conflicts with existing ({}/{})",
                            ii.category, ex.type_id, ex.value_id
                        ),
                    });
                }
                (ii.category.clone(), ex.type_id, ex.value_id)
            } else if let Some((_, tid, vid)) = xml_match {
                (ii.category.clone(), *tid, *vid)
            } else {
                (ii.category.clone(), new_uuid_v4(), new_uuid_v4())
            }
        } else if let Some((_, tid, vid)) = xml_match {
            (ii.category.clone(), *tid, *vid)
        } else {
            (ii.category.clone(), new_uuid_v4(), new_uuid_v4())
        };
        out.push(pair);
    }
    Ok(out)
}

fn resolve_children(
    object_label: &str,
    parsed: &[ParsedChildHeader],
    existing: &[Child],
    spec_children: &[(String, ChildSpec)],
    has_existing_uuid: &dyn Fn(Guid) -> bool,
    seen_uuids: &mut HashSet<Guid>,
) -> Result<Vec<ResolvedChild>> {
    let mut out = Vec::with_capacity(parsed.len());
    for ch in parsed {
        let matched = ch
            .xml_id
            .and_then(|id| {
                existing
                    .iter()
                    .find(|e| e.tag == ch.child_tag && e.id == id)
            })
            .or_else(|| {
                existing
                    .iter()
                    .find(|e| e.tag == ch.child_tag && eq_1c(&e.name, &ch.name))
            });
        let (id, is_new, existing_gts, existing_nested) = match matched {
            Some(ex) => (
                ex.id,
                false,
                ex.generated_types.as_slice(),
                ex.children.as_slice(),
            ),
            None => {
                let id = ch.xml_id.unwrap_or_else(new_uuid_v4);
                if has_existing_uuid(id) || !seen_uuids.insert(id) {
                    return Err(Error::Build {
                        object: format!("{object_label}.{}.{}", ch.tag, ch.name),
                        path: ch.tag.clone(),
                        what: format!("child UUID {id} collides with an existing or added UUID"),
                    });
                }
                (id, true, &[][..], &[][..])
            }
        };
        let child_spec = spec_children
            .iter()
            .rev()
            .find(|(_, cs)| cs.tag == ch.tag)
            .map(|(_, cs)| cs)
            .ok_or_else(|| Error::Build {
                object: format!("{object_label}.{}.{}", ch.tag, ch.name),
                path: ch.tag.clone(),
                what: format!("child tag <{}> is not supported on {object_label}", ch.tag),
            })?;
        let generated_types = fill_generated_types(
            &child_spec.internal_info,
            &ch.generated_types,
            existing_gts,
            !is_new,
        )?;
        let nested = resolve_children(
            &format!("{object_label}.{}.{}", ch.tag, ch.name),
            &ch.nested,
            existing_nested,
            &child_spec.children,
            has_existing_uuid,
            seen_uuids,
        )?;
        out.push(ResolvedChild {
            tag: ch.tag.clone(),
            child_tag: ch.child_tag,
            id,
            name: ch.name.clone(),
            is_new,
            generated_types,
            nested,
        });
    }
    Ok(out)
}

pub(crate) fn resolve_object(
    schema: &'static Schema,
    parsed: ParsedObjectXml,
    existing: Option<&MdObject>,
    has_existing_uuid: &dyn Fn(Guid) -> bool,
    seen_uuids: &mut HashSet<Guid>,
) -> Result<ResolvedMetadataObject> {
    let kind_str = parsed.kind.as_str();
    let object_label = format!("{kind_str}.{}", parsed.name);
    let spec = schema.kind(kind_str).ok_or_else(|| Error::Build {
        object: object_label.clone(),
        path: "schema".into(),
        what: format!("missing schema KindSpec for {kind_str}"),
    })?;

    let (id, is_new, existing_gts, existing_children) = match existing {
        Some(ex) => {
            if let Some(xml_id) = parsed.xml_id
                && xml_id != ex.id
            {
                return Err(Error::Build {
                    object: object_label.clone(),
                    path: "uuid".into(),
                    what: format!(
                        "existing object has UUID {}, cannot replace with {xml_id}",
                        ex.id
                    ),
                });
            }
            (
                ex.id,
                false,
                ex.generated_types.as_slice(),
                ex.children.as_slice(),
            )
        }
        None => {
            let id = parsed.xml_id.unwrap_or_else(new_uuid_v4);
            if has_existing_uuid(id) || !seen_uuids.insert(id) {
                return Err(Error::Build {
                    object: object_label.clone(),
                    path: "uuid".into(),
                    what: format!("UUID {id} already exists in base .cf or patch"),
                });
            }
            (id, true, &[][..], &[][..])
        }
    };

    let generated_types = fill_generated_types(
        &spec.internal_info,
        &parsed.generated_types,
        existing_gts,
        !is_new,
    )?;
    let children = resolve_children(
        &object_label,
        &parsed.children,
        existing_children,
        &spec.children,
        has_existing_uuid,
        seen_uuids,
    )?;

    Ok(ResolvedMetadataObject {
        parsed,
        id,
        is_new,
        generated_types,
        children,
    })
}

#[allow(clippy::too_many_arguments)]
fn register_children_in_cfg(
    schema: &'static Schema,
    cfg: &mut Configuration,
    obj_id: Guid,
    kind_str: &str,
    obj_name: &str,
    parent_full: &str,
    children: &[ResolvedChild],
    target_children: &mut Vec<Child>,
) {
    for ch in children {
        let full = format!("{parent_full}.{}.{}", ch.tag, ch.name);
        cfg.index.names.insert(ch.id, full.clone());
        for (cat, tid, _) in &ch.generated_types {
            let pref = schema
                .gt_name(cat)
                .map_or_else(|| format!("{kind_str}{cat}"), String::from);
            cfg.index
                .types
                .insert(*tid, format!("{pref}.{obj_name}.{}", ch.name));
            cfg.index.type_owners.insert(
                *tid,
                TypeOwner {
                    object: obj_id,
                    child: Some(ch.id),
                    category: cat.clone(),
                    recalc: None,
                    external: None,
                },
            );
        }

        let model_child = if let Some(existing) = target_children.iter_mut().find(|c| c.id == ch.id)
        {
            existing.name = ch.name.clone();
            existing
        } else {
            target_children.push(Child {
                tag: ch.child_tag,
                id: ch.id,
                name: ch.name.clone(),
                synonym: Default::default(),
                comment: String::new(),
                generated_types: ch
                    .generated_types
                    .iter()
                    .map(|(cat, tid, vid)| GeneratedType {
                        category: cat.clone(),
                        type_id: *tid,
                        value_id: *vid,
                    })
                    .collect(),
                props: Vec::new(),
                children: Vec::new(),
                module: None,
            });
            let last_idx = target_children.len().saturating_sub(1);
            match target_children.get_mut(last_idx) {
                Some(c) => c,
                None => continue,
            }
        };

        if !ch.nested.is_empty() {
            register_children_in_cfg(
                schema,
                cfg,
                obj_id,
                kind_str,
                obj_name,
                &full,
                &ch.nested,
                &mut model_child.children,
            );
        }
    }
}

pub(crate) fn register_in_working_cfg(
    schema: &'static Schema,
    cfg: &mut Configuration,
    resolved: &ResolvedMetadataObject,
) {
    let kind = resolved.parsed.kind;
    let kind_str = kind.as_str();
    let full = format!("{kind_str}.{}", resolved.parsed.name);

    cfg.index
        .objs
        .insert(resolved.id, (kind, Some(resolved.parsed.name.clone())));
    cfg.index.names.insert(resolved.id, full.clone());
    if !cfg.index.order.contains(&resolved.id) {
        cfg.index.order.push(resolved.id);
    }

    for (cat, tid, _) in &resolved.generated_types {
        let pref = schema
            .gt_name(cat)
            .map_or_else(|| format!("{kind_str}{cat}"), String::from);
        cfg.index
            .types
            .insert(*tid, format!("{pref}.{}", resolved.parsed.name));
        cfg.index.type_owners.insert(
            *tid,
            TypeOwner {
                object: resolved.id,
                child: None,
                category: cat.clone(),
                recalc: None,
                external: None,
            },
        );
    }

    let existing_pos = cfg.objects.iter().position(|o| o.id == resolved.id);
    let mut children_buf = match existing_pos {
        Some(pos) => cfg
            .objects
            .get(pos)
            .map(|o| o.children.clone())
            .unwrap_or_default(),
        None => Vec::new(),
    };
    register_children_in_cfg(
        schema,
        cfg,
        resolved.id,
        kind_str,
        &resolved.parsed.name,
        &full,
        &resolved.children,
        &mut children_buf,
    );

    if let Some(pos) = existing_pos {
        if let Some(obj) = cfg.objects.get_mut(pos) {
            obj.name = resolved.parsed.name.clone();
            obj.children = children_buf;
        }
    } else {
        cfg.objects.push(MdObject {
            kind,
            id: resolved.id,
            name: resolved.parsed.name.clone(),
            synonym: Default::default(),
            comment: String::new(),
            generated_types: resolved
                .generated_types
                .iter()
                .map(|(cat, tid, vid)| GeneratedType {
                    category: cat.clone(),
                    type_id: *tid,
                    value_id: *vid,
                })
                .collect(),
            this_node: None,
            props: Vec::new(),
            children: children_buf,
            forms: Vec::new(),
            templates: Vec::new(),
            recalculations: Vec::new(),
            external: Vec::new(),
            subsystems: Vec::new(),
            modules: Vec::new(),
            parts: Default::default(),
            form: None,
            template: None,
            flowchart: None,
        });
    }
}

fn make_header_node(id: Guid, name: &str) -> Node {
    Node::list(vec![
        Node::int(3),
        Node::list(vec![Node::int(1), Node::int(0), Node::guid(id)]),
        Node::str(name),
        Node::list(vec![Node::int(0)]),
        Node::str(""),
        Node::int(0),
        Node::int(0),
        Node::guid(Guid::NIL),
        Node::int(0),
    ])
}

fn make_field_desc_node(id: Guid, name: &str) -> Node {
    Node::list(vec![
        Node::int(27),
        Node::list(vec![
            Node::int(2),
            make_header_node(id, name),
            Node::list(vec![Node::str("Pattern"), Node::list(vec![Node::str("S")])]),
        ]),
        Node::int(0),
        Node::list(vec![Node::int(0)]),
        Node::list(vec![Node::int(0)]),
        Node::int(0),
        Node::str(""),
        Node::int(0),
        Node::list(vec![Node::str("U")]),
        Node::list(vec![Node::str("U")]),
        Node::int(0),
        Node::guid(Guid::NIL),
        Node::int(2),
        Node::int(0),
        Node::list(vec![Node::int(5006), Node::int(0)]),
        Node::list(vec![Node::int(3), Node::int(0), Node::int(0)]),
        Node::list(vec![Node::int(0), Node::int(0)]),
        Node::int(0),
        Node::list(vec![Node::int(0)]),
        Node::list(vec![Node::str("S"), Node::str("")]),
        Node::int(0),
        Node::int(0),
        Node::int(0),
    ])
}

fn empty_collection(class_uuid: &str) -> Node {
    Node::list(vec![Node::atom(class_uuid), Node::int(0)])
}

fn std_field_item(std_id: i64) -> Node {
    Node::list(vec![
        Node::str("#"),
        Node::atom("60ea359f-3a6e-48bb-8e71-d2a457572918"),
        Node::list(vec![Node::int(std_id)]),
    ])
}

fn gt_pair(gts: &[(String, Guid, Guid)], category: &str) -> (Guid, Guid) {
    gts.iter()
        .find(|(c, _, _)| c == category)
        .map(|(_, t, v)| (*t, *v))
        .unwrap_or_else(|| (new_uuid_v4(), new_uuid_v4()))
}

pub(crate) fn object_skeleton(
    kind: MdKind,
    id: Guid,
    name: &str,
    gts: &[(String, Guid, Guid)],
) -> Result<Node> {
    let hdr = make_header_node(id, name);
    let nil = || Node::guid(Guid::NIL);
    let z0 = || Node::list(vec![Node::int(0)]);
    let z00 = || Node::list(vec![Node::int(0), Node::int(0)]);

    let root = match kind {
        MdKind::Catalog => {
            let (obj_t, obj_v) = gt_pair(gts, "Object");
            let (ref_t, ref_v) = gt_pair(gts, "Ref");
            let (sel_t, sel_v) = gt_pair(gts, "Selection");
            let (list_t, list_v) = gt_pair(gts, "List");
            let (mgr_t, mgr_v) = gt_pair(gts, "Manager");
            let body = Node::list(vec![
                Node::int(57),
                Node::guid(obj_t),
                Node::guid(obj_v),
                Node::guid(ref_t),
                Node::guid(ref_v),
                Node::guid(sel_t),
                Node::guid(sel_v),
                Node::guid(list_t),
                Node::guid(list_v),
                Node::list(vec![Node::int(0), hdr]),
                Node::int(2),
                Node::int(1),
                z00(),
                Node::int(1),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                Node::int(9),
                Node::int(1),
                Node::int(25),
                Node::int(1),
                nil(),
                nil(),
                nil(),
                nil(),
                nil(),
                nil(),
                nil(),
                nil(),
                nil(),
                nil(),
                Node::int(1),
                z00(),
                Node::int(0),
                Node::guid(mgr_t),
                Node::guid(mgr_v),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(2),
                Node::int(0),
                Node::list(vec![
                    Node::int(1),
                    Node::list(vec![
                        Node::int(0),
                        Node::int(2),
                        std_field_item(-3),
                        std_field_item(-2),
                    ]),
                ]),
                Node::int(1),
                Node::int(1),
                z0(),
                z0(),
                z0(),
                z0(),
                z0(),
                z0(),
                Node::int(1),
                Node::list(vec![Node::int(0), z0()]),
                Node::int(2),
                Node::list(vec![Node::int(1), z00()]),
                Node::int(0),
                Node::list(vec![Node::int(1), Node::int(2), Node::int(0)]),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
            ]);
            Node::list(vec![
                Node::int(1),
                body,
                Node::int(5),
                empty_collection("3daea016-69b7-4ed4-9453-127911372fe6"),
                empty_collection("4fe87c89-9ad4-43f6-9fdb-9dc83b3879c6"),
                empty_collection("932159f9-95b2-4e76-a8dd-8849fe5c5ded"),
                empty_collection("cf4abea7-37b2-11d4-940f-008048da11f9"),
                empty_collection("fdf816d2-1ead-11d5-b975-0050bae0a95d"),
            ])
        }
        MdKind::Document => {
            let (obj_t, obj_v) = gt_pair(gts, "Object");
            let (ref_t, ref_v) = gt_pair(gts, "Ref");
            let (sel_t, sel_v) = gt_pair(gts, "Selection");
            let (list_t, list_v) = gt_pair(gts, "List");
            let (mgr_t, mgr_v) = gt_pair(gts, "Manager");
            let body = Node::list(vec![
                Node::int(40),
                Node::guid(obj_t),
                Node::guid(obj_v),
                Node::guid(ref_t),
                Node::guid(ref_v),
                Node::guid(sel_t),
                Node::guid(sel_v),
                Node::guid(list_t),
                Node::guid(list_v),
                Node::list(vec![Node::int(0), hdr]),
                nil(),
                Node::int(1),
                Node::int(9),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                nil(),
                nil(),
                nil(),
                Node::int(0),
                Node::int(2),
                Node::int(0),
                z00(),
                Node::int(1),
                z00(),
                Node::int(0),
                Node::guid(mgr_t),
                Node::guid(mgr_v),
                Node::int(0),
                Node::list(vec![
                    Node::int(1),
                    Node::list(vec![Node::int(0), Node::int(1), std_field_item(-2)]),
                ]),
                Node::int(1),
                Node::int(1),
                z0(),
                Node::int(1),
                Node::int(1),
                nil(),
                nil(),
                nil(),
                z0(),
                z0(),
                z0(),
                z0(),
                z0(),
                Node::int(0),
                Node::int(1),
                Node::list(vec![Node::int(0), z0()]),
                Node::int(2),
                Node::list(vec![Node::int(1), z00()]),
                Node::list(vec![Node::int(1), Node::int(2), Node::int(0)]),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
            ]);
            Node::list(vec![
                Node::int(1),
                body,
                Node::int(5),
                empty_collection("21c53e09-8950-4b5e-a6a0-1054f1bbc274"),
                empty_collection("3daea016-69b7-4ed4-9453-127911372fe6"),
                empty_collection("45e46cbc-3e24-4165-8b7b-cc98a6f80211"),
                empty_collection("b544fc6a-2ba3-4885-8fb2-cb289fb6d65e"),
                empty_collection("fb880e93-47d7-4127-9357-a20e69c17545"),
            ])
        }
        MdKind::InformationRegister => {
            let (rec_t, rec_v) = gt_pair(gts, "Record");
            let (mgr_t, mgr_v) = gt_pair(gts, "Manager");
            let (sel_t, sel_v) = gt_pair(gts, "Selection");
            let (list_t, list_v) = gt_pair(gts, "List");
            let (rset_t, rset_v) = gt_pair(gts, "RecordSet");
            let (rkey_t, rkey_v) = gt_pair(gts, "RecordKey");
            let (rmgr_t, rmgr_v) = gt_pair(gts, "RecordManager");
            let body = Node::list(vec![
                Node::int(33),
                Node::guid(rec_t),
                Node::guid(rec_v),
                Node::guid(mgr_t),
                Node::guid(mgr_v),
                Node::guid(sel_t),
                Node::guid(sel_v),
                Node::guid(list_t),
                Node::guid(list_v),
                Node::guid(rset_t),
                Node::guid(rset_v),
                Node::guid(rkey_t),
                Node::guid(rkey_v),
                Node::guid(rmgr_t),
                Node::guid(rmgr_v),
                Node::list(vec![Node::int(0), hdr]),
                nil(),
                nil(),
                Node::int(0),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                z0(),
                nil(),
                nil(),
                z0(),
                z0(),
                z0(),
                z0(),
                z0(),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
            ]);
            Node::list(vec![
                Node::int(1),
                body,
                Node::int(6),
                empty_collection("13134202-f60b-11d5-a3c7-0050bae0a776"),
                empty_collection("13134203-f60b-11d5-a3c7-0050bae0a776"),
                empty_collection("13134204-f60b-11d5-a3c7-0050bae0a776"),
                empty_collection("3daea016-69b7-4ed4-9453-127911372fe6"),
                empty_collection("a2207540-1400-11d6-a3c7-0050bae0a776"),
                empty_collection("b44ba719-945c-445c-8aab-1088fa4df16e"),
            ])
        }
        MdKind::AccumulationRegister => {
            let (rec_t, rec_v) = gt_pair(gts, "Record");
            let (mgr_t, mgr_v) = gt_pair(gts, "Manager");
            let (sel_t, sel_v) = gt_pair(gts, "Selection");
            let (list_t, list_v) = gt_pair(gts, "List");
            let (rset_t, rset_v) = gt_pair(gts, "RecordSet");
            let (rkey_t, rkey_v) = gt_pair(gts, "RecordKey");
            let body = Node::list(vec![
                Node::int(28),
                Node::guid(rec_t),
                Node::guid(rec_v),
                Node::guid(mgr_t),
                Node::guid(mgr_v),
                Node::guid(sel_t),
                Node::guid(sel_v),
                Node::guid(list_t),
                Node::guid(list_v),
                Node::guid(rset_t),
                Node::guid(rset_v),
                Node::guid(rkey_t),
                Node::guid(rkey_v),
                Node::list(vec![Node::int(0), hdr]),
                nil(),
                Node::int(0),
                Node::int(1),
                Node::int(0),
                Node::int(1),
                Node::int(0),
                Node::int(0),
                z0(),
                nil(),
                z0(),
                z0(),
                z0(),
            ]);
            Node::list(vec![
                Node::int(1),
                body,
                Node::int(6),
                empty_collection("3daea016-69b7-4ed4-9453-127911372fe6"),
                empty_collection("99f328af-a77f-4572-a2d8-80ed20c81890"),
                empty_collection("b64d9a41-1642-11d6-a3c7-0050bae0a776"),
                empty_collection("b64d9a42-1642-11d6-a3c7-0050bae0a776"),
                empty_collection("b64d9a43-1642-11d6-a3c7-0050bae0a776"),
                empty_collection("b64d9a44-1642-11d6-a3c7-0050bae0a776"),
            ])
        }
        MdKind::Enum => {
            let (ref_t, ref_v) = gt_pair(gts, "Ref");
            let (mgr_t, mgr_v) = gt_pair(gts, "Manager");
            let (list_t, list_v) = gt_pair(gts, "List");
            let body = Node::list(vec![
                Node::int(20),
                Node::guid(ref_t),
                Node::guid(ref_v),
                Node::guid(mgr_t),
                Node::guid(mgr_v),
                Node::list(vec![Node::int(0), hdr]),
                Node::int(0),
                Node::guid(list_t),
                Node::guid(list_v),
                nil(),
                nil(),
                Node::int(2),
                Node::int(1),
                nil(),
                nil(),
                z0(),
                z0(),
                z0(),
                z0(),
                Node::list(vec![Node::int(0), z0()]),
                Node::int(0),
            ]);
            Node::list(vec![
                Node::int(1),
                body,
                Node::int(4),
                empty_collection("33f2e54b-37ce-4a7a-a569-b648d7aa4634"),
                empty_collection("3daea016-69b7-4ed4-9453-127911372fe6"),
                empty_collection("6d8d73a7-ba29-401d-9032-3872ec2d6433"),
                empty_collection("bee0a08c-07eb-40c0-8544-5c364c171465"),
            ])
        }
        MdKind::Constant => {
            let (mgr_t, mgr_v) = gt_pair(gts, "Manager");
            let (vmgr_t, vmgr_v) = gt_pair(gts, "ValueManager");
            let (vkey_t, vkey_v) = gt_pair(gts, "ValueKey");
            let body = Node::list(vec![
                Node::int(16),
                make_field_desc_node(id, name),
                Node::guid(mgr_t),
                Node::guid(mgr_v),
                Node::guid(vmgr_t),
                Node::guid(vmgr_v),
                Node::int(1),
                Node::int(1),
                z0(),
                z0(),
                nil(),
                Node::int(0),
                Node::int(0),
                Node::guid(vkey_t),
                Node::guid(vkey_v),
                Node::int(0),
                Node::int(0),
            ]);
            Node::list(vec![Node::int(1), body, Node::int(0)])
        }
        MdKind::CommonModule => {
            let body = Node::list(vec![
                Node::int(12),
                hdr,
                Node::int(1),
                Node::int(1),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(0),
            ]);
            Node::list(vec![Node::int(1), body, Node::int(0)])
        }
        other => {
            return Err(Error::Build {
                object: format!("{}.{name}", other.as_str()),
                path: "skeleton".into(),
                what: format!("creating new {} objects is not supported", other.as_str()),
            });
        }
    };
    Ok(root)
}

fn child_skeleton(
    class_uuid: &str,
    id: Guid,
    name: &str,
    gts: &[(String, Guid, Guid)],
) -> Result<Node> {
    let nil_pair = || Node::list(vec![Node::int(1), Node::guid(Guid::NIL)]);
    let node = match class_uuid {
        "cf4abea7-37b2-11d4-940f-008048da11f9" => Node::list(vec![
            Node::list(vec![
                Node::int(6),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                nil_pair(),
            ]),
            Node::int(0),
        ]),
        "45e46cbc-3e24-4165-8b7b-cc98a6f80211" => Node::list(vec![
            Node::list(vec![
                Node::int(6),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                nil_pair(),
            ]),
            Node::int(0),
        ]),
        "888744e1-b616-11d4-9436-004095e12fc7" => Node::list(vec![
            Node::list(vec![
                Node::int(8),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(1),
                Node::int(1),
            ]),
            Node::int(0),
        ]),
        "932159f9-95b2-4e76-a8dd-8849fe5c5ded" => {
            let (ts_t, ts_v) = gt_pair(gts, "TabularSection");
            let (row_t, row_v) = gt_pair(gts, "TabularSectionRow");
            Node::list(vec![
                Node::list(vec![
                    Node::int(2),
                    Node::list(vec![
                        Node::int(11),
                        Node::guid(ts_t),
                        Node::guid(ts_v),
                        Node::guid(row_t),
                        Node::guid(row_v),
                        Node::list(vec![Node::int(0), make_header_node(id, name)]),
                        Node::int(0),
                        Node::list(vec![Node::int(0)]),
                        Node::list(vec![Node::int(0)]),
                    ]),
                    Node::int(0),
                    Node::int(9),
                ]),
                Node::int(1),
                empty_collection("888744e1-b616-11d4-9436-004095e12fc7"),
            ])
        }
        "21c53e09-8950-4b5e-a6a0-1054f1bbc274" => {
            let (ts_t, ts_v) = gt_pair(gts, "TabularSection");
            let (row_t, row_v) = gt_pair(gts, "TabularSectionRow");
            Node::list(vec![
                Node::list(vec![
                    Node::int(2),
                    Node::list(vec![
                        Node::int(11),
                        Node::guid(ts_t),
                        Node::guid(ts_v),
                        Node::guid(row_t),
                        Node::guid(row_v),
                        Node::list(vec![Node::int(0), make_header_node(id, name)]),
                        Node::int(0),
                        Node::list(vec![Node::int(0)]),
                        Node::list(vec![Node::int(0)]),
                    ]),
                    Node::int(9),
                ]),
                Node::int(1),
                empty_collection("888744e1-b616-11d4-9436-004095e12fc7"),
            ])
        }
        "13134202-f60b-11d5-a3c7-0050bae0a776" => Node::list(vec![
            Node::list(vec![
                Node::int(8),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                nil_pair(),
            ]),
            Node::int(0),
        ]),
        "13134203-f60b-11d5-a3c7-0050bae0a776" => Node::list(vec![
            Node::list(vec![
                Node::int(10),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(0),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(1),
                Node::int(0),
            ]),
            Node::int(0),
        ]),
        "a2207540-1400-11d6-a3c7-0050bae0a776" => Node::list(vec![
            Node::list(vec![
                Node::int(5),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(1),
                Node::int(1),
                Node::int(0),
                nil_pair(),
            ]),
            Node::int(0),
        ]),
        "b64d9a41-1642-11d6-a3c7-0050bae0a776" => Node::list(vec![
            Node::list(vec![
                Node::int(5),
                make_field_desc_node(id, name),
                Node::int(1),
            ]),
            Node::int(0),
        ]),
        "b64d9a42-1642-11d6-a3c7-0050bae0a776" => Node::list(vec![
            Node::list(vec![
                Node::int(4),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(1),
                Node::int(0),
                nil_pair(),
            ]),
            Node::int(0),
        ]),
        "b64d9a43-1642-11d6-a3c7-0050bae0a776" => Node::list(vec![
            Node::list(vec![
                Node::int(8),
                make_field_desc_node(id, name),
                Node::int(0),
                Node::int(0),
                Node::int(1),
                Node::int(1),
            ]),
            Node::int(0),
        ]),
        "bee0a08c-07eb-40c0-8544-5c364c171465" => Node::list(vec![
            Node::list(vec![
                Node::int(1),
                make_header_node(id, name),
                Node::list(vec![
                    Node::int(4),
                    Node::int(4),
                    Node::list(vec![Node::int(0)]),
                    Node::int(4),
                ]),
            ]),
            Node::int(0),
        ]),
        other => {
            return Err(Error::Build {
                object: name.to_string(),
                path: "child_skeleton".into(),
                what: format!("unsupported child collection class {other}"),
            });
        }
    };
    Ok(node)
}

#[allow(clippy::too_many_arguments)]
fn apply_props_to_node(
    schema: &'static Schema,
    object_label: &str,
    node: &mut Node,
    hdr: &[usize],
    spec_props: &[(String, PropSpec)],
    tag: &str,
    scope: &str,
    owner: Option<(&str, &str)>,
    props_xml: &XmlNode,
    ns_scope: &dyn NamespaceScope,
    reader: &mut ValueReader,
    encoder: &PropertyEncoder<'_>,
    indent_depth: usize,
) -> Result<()> {
    let props_scope = NamespaceContext::extend(props_xml, ns_scope);
    for prop_el in &props_xml.children {
        let slot = resolve_prop_slot(schema, node, hdr, spec_props, tag, &prop_el.local)
            .ok_or_else(|| Error::Build {
                object: object_label.to_string(),
                path: prop_el.local.clone(),
                what: format!(
                    "unknown or unsupported property <{}> on {tag}",
                    prop_el.local
                ),
            })?;
        let value =
            reader.read_property_scoped(scope, &slot.spec, prop_el, indent_depth, &props_scope);
        let existing_raw = node.get(&slot.path);
        if let Some(encoded) = encoder.encode(
            object_label,
            &slot.spec,
            &prop_el.local,
            owner,
            &value,
            existing_raw,
        )? {
            let target = node.get_mut(&slot.path).ok_or_else(|| Error::Build {
                object: object_label.to_string(),
                path: prop_el.local.clone(),
                what: format!(
                    "property <{}> slot path {:?} is out of range for base object version",
                    prop_el.local, slot.path
                ),
            })?;
            *target = encoded;
        }
    }
    Ok(())
}

fn find_collection_mut<'a>(node: &'a mut Node, class_uuid: &str) -> Option<&'a mut Vec<Node>> {
    let list = node.as_list_mut()?;
    for item in list.iter_mut() {
        let matches = item.as_list().is_some_and(|l| {
            l.first().and_then(Node::text) == Some(class_uuid)
                && l.get(1).is_some_and(|c| !c.is_list())
        });
        if matches {
            return item.as_list_mut();
        }
    }
    None
}

fn find_child_index_in_collection(
    collection: &[Node],
    count: usize,
    cs: &ChildSpec,
    target_id: Guid,
    target_name: &str,
) -> Option<usize> {
    let items = collection.get(2..2 + count.min(collection.len().saturating_sub(2)))?;
    if let Some(uuid_path) = cs.uuid.as_deref() {
        for (i, item) in items.iter().enumerate() {
            if item.get(uuid_path).and_then(Node::as_guid) == Some(target_id) {
                return Some(2 + i);
            }
        }
    }
    if let Some(hdr) = cs.header.as_deref() {
        let mut name_path = hdr.to_vec();
        name_path.push(2);
        for (i, item) in items.iter().enumerate() {
            if item
                .get(&name_path)
                .and_then(Node::text)
                .is_some_and(|n| eq_1c(n, target_name))
            {
                return Some(2 + i);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn apply_children_to_node(
    schema: &'static Schema,
    object_label: &str,
    owner: (&str, &str),
    node: &mut Node,
    spec_children: &[(String, ChildSpec)],
    child_objects_xml: &XmlNode,
    resolved_children: &[ResolvedChild],
    ns_scope: &dyn NamespaceScope,
    reader: &mut ValueReader,
    encoder: &PropertyEncoder<'_>,
    indent_depth: usize,
) -> Result<()> {
    let co_scope = NamespaceContext::extend(child_objects_xml, ns_scope);
    let mut resolved_by_key: HashMap<(String, String), &ResolvedChild> = HashMap::new();
    for ch in resolved_children {
        resolved_by_key.insert((ch.tag.clone(), nfc_lower(&ch.name)), ch);
    }

    for child_el in &child_objects_xml.children {
        if child_tag_from_str(&child_el.local).is_none() {
            continue;
        }
        let Some((class_uuid, cs)) = spec_children
            .iter()
            .rev()
            .find(|(_, c)| c.tag == child_el.local)
        else {
            continue;
        };
        let Some(props_el) = find_child(child_el, "Properties") else {
            continue;
        };
        let Some(child_name) = find_child(props_el, "Name")
            .and_then(|n| n.text.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(resolved) = resolved_by_key.get(&(child_el.local.clone(), nfc_lower(child_name)))
        else {
            continue;
        };
        let Some(hdr) = cs.header.as_deref() else {
            continue;
        };

        let child_scope = NamespaceContext::extend(child_el, &co_scope);
        let child_props_scope = format!("{}Properties", cs.tag);
        let child_label = format!("{object_label}.{}.{}", cs.tag, resolved.name);

        let collection = find_collection_mut(node, class_uuid).ok_or_else(|| Error::Build {
            object: object_label.to_string(),
            path: cs.tag.clone(),
            what: format!("child collection {class_uuid} not found in object brace tree"),
        })?;
        let count = collection
            .get(1)
            .and_then(Node::text)
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);

        let existing_idx =
            find_child_index_in_collection(collection, count, cs, resolved.id, &resolved.name);

        let child_node: &mut Node = if let Some(idx) = existing_idx {
            collection.get_mut(idx).ok_or_else(|| Error::Build {
                object: child_label.clone(),
                path: cs.tag.clone(),
                what: "child index out of bounds".into(),
            })?
        } else {
            let fresh = child_skeleton(
                class_uuid,
                resolved.id,
                &resolved.name,
                &resolved.generated_types,
            )?;
            let insert_at = (2 + count).min(collection.len());
            collection.insert(insert_at, fresh);
            if let Some(cnt_slot) = collection.get_mut(1) {
                *cnt_slot = Node::int((count + 1) as i64);
            }
            collection.get_mut(insert_at).ok_or_else(|| Error::Build {
                object: child_label.clone(),
                path: cs.tag.clone(),
                what: "inserted child index out of bounds".into(),
            })?
        };

        apply_props_to_node(
            schema,
            &child_label,
            child_node,
            hdr,
            &cs.props,
            &cs.tag,
            &child_props_scope,
            Some(owner),
            props_el,
            &child_scope,
            reader,
            encoder,
            indent_depth + 2,
        )?;

        if !cs.children.is_empty()
            && let Some(nested_co) = find_child(child_el, "ChildObjects")
        {
            apply_children_to_node(
                schema,
                &child_label,
                owner,
                child_node,
                &cs.children,
                nested_co,
                &resolved.nested,
                &child_scope,
                reader,
                encoder,
                indent_depth + 2,
            )?;
        }
    }
    Ok(())
}

pub(crate) fn encode_or_patch_object(
    schema: &'static Schema,
    work_cfg: &Configuration,
    resolved: &ResolvedMetadataObject,
    base_stored: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let kind = resolved.parsed.kind;
    let kind_str = kind.as_str();
    let object_label = format!("{kind_str}.{}", resolved.parsed.name);
    let spec: &KindSpec = schema.kind(kind_str).ok_or_else(|| Error::Build {
        object: object_label.clone(),
        path: "schema".into(),
        what: format!("missing schema KindSpec for {kind_str}"),
    })?;
    let hdr = spec.header.as_deref().ok_or_else(|| Error::Build {
        object: object_label.clone(),
        path: "schema".into(),
        what: format!("missing header path for {kind_str}"),
    })?;

    let mut doc = match base_stored {
        Some(stored) => {
            let inflated =
                zraw::inflate(stored, zraw::DEFAULT_LIMIT).map_err(|source| Error::Deflate {
                    entry: resolved.id.to_string(),
                    source,
                })?;
            brace::parse_doc(&inflated).map_err(|e| Error::Format {
                entry: resolved.id.to_string(),
                what: format!("object entry is not a valid brace document: {e}"),
            })?
        }
        None => Doc {
            root: object_skeleton(
                kind,
                resolved.id,
                &resolved.parsed.name,
                &resolved.generated_types,
            )?,
            bom: true,
            lead: String::new(),
            trailer: String::new(),
        },
    };

    let root_xml = &resolved.parsed.root;
    let obj_xml = if root_xml.local == kind_str {
        root_xml
    } else {
        find_child(root_xml, kind_str).ok_or_else(|| Error::Build {
            object: object_label.clone(),
            path: "xml".into(),
            what: format!("missing <{kind_str}> element"),
        })?
    };

    let root_scope = NamespaceContext::extend(root_xml, &NamespaceContext::EMPTY);
    let obj_scope = NamespaceContext::extend(obj_xml, &root_scope);

    let mut reader = ValueReader::with_index(&work_cfg.index)?;
    let mut predef_tables: HashMap<Guid, HashMap<Guid, String>> = HashMap::new();
    for obj in &work_cfg.objects {
        if let Some(predef) = obj.predefined() {
            let mut items = HashMap::new();
            collect_predefined_items(&predef.items, &mut items);
            if !items.is_empty() {
                predef_tables.insert(obj.id, items);
            }
        }
    }
    let encoder =
        PropertyEncoder::new_with_predefined(&work_cfg.index, &work_cfg.predef, &predef_tables)?;
    let owner = (kind_str, resolved.parsed.name.as_str());

    if let Some(props_xml) = find_child(obj_xml, "Properties") {
        let props_scope_name = format!("{kind_str}Properties");
        apply_props_to_node(
            schema,
            &object_label,
            &mut doc.root,
            hdr,
            &spec.props,
            kind_str,
            &props_scope_name,
            Some(owner),
            props_xml,
            &obj_scope,
            &mut reader,
            &encoder,
            3,
        )?;
    }

    if !spec.children.is_empty()
        && let Some(co_xml) = find_child(obj_xml, "ChildObjects")
    {
        apply_children_to_node(
            schema,
            &object_label,
            owner,
            &mut doc.root,
            &spec.children,
            co_xml,
            &resolved.children,
            &obj_scope,
            &mut reader,
            &encoder,
            3,
        )?;
    }

    Ok(brace::write_doc(&doc))
}

fn collect_predefined_items(
    items: &[md_model::parts::PredefinedItem],
    out: &mut HashMap<Guid, String>,
) {
    for item in items {
        out.insert(item.id, item.name.clone());
        if !item.children.is_empty() {
            collect_predefined_items(&item.children, out);
        }
    }
}
