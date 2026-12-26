use std::collections::HashMap;

use brace::{Guid, Node};
use mdschema::{Codec, PropSpec, Schema};

use super::codecs::Owner;
use super::encode_cacontent::encode_cacontent;
use super::encode_characteristics::{
    CharacteristicsPrefixes, encode_characteristics_with_predefined,
};
use super::encode_cmdgroup::encode_cmdgroup;
use super::encode_color::encode_color;
use super::encode_cparams::encode_cparams_with_predefined;
use super::encode_cplinks::encode_cplinks;
use super::encode_enum_dtref::encode_enum_dtref;
use super::encode_fieldlist::encode_fieldlist;
use super::encode_focontent::encode_focontent;
use super::encode_headers::encode_headers;
use super::encode_linkbytype::encode_linkbytype;
use super::encode_mdlist::encode_mdlist;
use super::encode_named_emptyref::encode_named_emptyref;
use super::encode_picture::encode_picture;
use super::encode_predefined_dtref::{
    PredefinedContext, encode_predefined_dtref, is_predefined_shape,
};
use super::encode_purposes::encode_purposes;
use super::encode_reference::ReferenceContext;
use super::encode_scalar::encode_scalar;
use super::encode_shortcut::encode_shortcut;
use super::encode_stdattrs::{
    StdAttrsSource, encode_stdattrs_owned_source_with_predefined,
    encode_stdattrs_source_with_predefined,
};
use super::encode_type_context::TypeContext;
use super::encode_typed::{encode_typed, encode_typed_with_predefined};
use super::path::prop_path;
use crate::index::Index;
use crate::model::{TypedValue, Value};
use crate::{Error, Result};

pub struct ResolvedPropSlot {
    pub spec: PropSpec,
    pub path: Vec<usize>,
}

fn is_field_desc(node: Option<&Node>) -> bool {
    node.and_then(Node::as_list)
        .and_then(|l| l.get(1))
        .and_then(Node::as_list)
        .filter(|x| x.len() >= 3)
        .and_then(|x| x.get(2))
        .and_then(Node::as_list)
        .and_then(|p| p.first())
        .and_then(Node::text)
        == Some("Pattern")
}

pub fn resolve_prop_slot(
    schema: &'static Schema,
    node: &Node,
    hdr: &[usize],
    spec_props: &[(String, PropSpec)],
    tag: &str,
    name: &str,
) -> Option<ResolvedPropSlot> {
    match name {
        "Name" => {
            let mut path = hdr.to_vec();
            path.push(2);
            return Some(ResolvedPropSlot {
                spec: PropSpec {
                    codec: Codec::Str,
                    ..Default::default()
                },
                path,
            });
        }
        "Synonym" => {
            let mut path = hdr.to_vec();
            path.push(3);
            return Some(ResolvedPropSlot {
                spec: PropSpec {
                    codec: Codec::LStr,
                    ..Default::default()
                },
                path,
            });
        }
        "Comment" => {
            let mut path = hdr.to_vec();
            path.push(4);
            return Some(ResolvedPropSlot {
                spec: PropSpec {
                    codec: Codec::Str,
                    ..Default::default()
                },
                path,
            });
        }
        _ => {}
    }

    let manual = schema.tag_props(tag).unwrap_or_default();
    let direct = manual
        .iter()
        .find(|(k, _)| k == name)
        .or_else(|| spec_props.iter().find(|(k, _)| k == name))
        .map(|(_, p)| p);
    if let Some(spec) = direct {
        let path = prop_path(spec, Some(hdr))?;
        return Some(ResolvedPropSlot {
            spec: spec.clone(),
            path,
        });
    }

    if hdr.len() >= 3 {
        let fd_root_path = hdr.get(..hdr.len().saturating_sub(2))?;
        if is_field_desc(node.get(fd_root_path))
            && let Some(spec) = schema.fd_template(name)
            && let Some(rel) = &spec.fd
        {
            let mut path = fd_root_path.to_vec();
            path.extend_from_slice(rel);
            return Some(ResolvedPropSlot {
                spec: spec.clone(),
                path,
            });
        }
    }

    if let Some(spec) = schema.hp_template(tag, name) {
        let path = prop_path(spec, Some(hdr))?;
        return Some(ResolvedPropSlot {
            spec: spec.clone(),
            path,
        });
    }

    None
}

pub fn resolve_std_attr_id(schema: &Schema, owner_full_name: &str, sa_name: &str) -> Option<i32> {
    let parts: Vec<&str> = owner_full_name.split('.').collect();
    let kind = if parts.len() >= 4 {
        parts.get(parts.len().checked_sub(2)?).copied()?
    } else {
        parts.first().copied()?
    };

    if kind == "TabularSection" && sa_name == "LineNumber" {
        let sid: i32 = match parts.first().copied().unwrap_or_default() {
            "DataProcessor" | "Report" => -3,
            "ChartOfAccounts" => -16,
            "ChartOfCalculationTypes" => -100,
            "Catalog"
            | "Document"
            | "ExchangePlan"
            | "BusinessProcess"
            | "Task"
            | "ChartOfCharacteristicTypes" => -10,
            _ => return None,
        };
        return (schema.std_attr(kind, &sid.to_string()) == Some(sa_name)).then_some(sid);
    }

    let mut schema_ids = schema
        .standard_attributes(kind)
        .filter(|(_, n)| *n == sa_name)
        .map(|(s, _)| s);
    if let Some(first) = schema_ids.next() {
        if schema_ids.next().is_some() {
            return None;
        }
        return first.parse::<i32>().ok();
    }

    let overlay_kind = if kind == "StandardTabularSection" && parts.len() >= 4 {
        let owner_kind = parts.first().copied()?;
        let sec_name = parts.get(3).copied()?;
        format!("{owner_kind}.{sec_name}")
    } else {
        kind.to_owned()
    };
    let mut overlay_ids = super::overlay::STD_ATTRS
        .iter()
        .filter(|(k, _)| *k == overlay_kind)
        .flat_map(|(_, entries)| entries.iter())
        .filter(|(_, n)| *n == sa_name)
        .map(|(s, _)| *s);
    let first = overlay_ids.next()?;
    if overlay_ids.next().is_some() {
        return None;
    }
    first.parse::<i32>().ok()
}

pub struct PropertyEncoder<'a> {
    schema: &'static Schema,
    index: &'a Index,
    references: ReferenceContext,
    types: TypeContext,
    predefined: PredefinedContext<'a>,
}

impl<'a> PropertyEncoder<'a> {
    pub fn new(index: &'a Index) -> Result<Self> {
        Self::build(index, PredefinedContext::default())
    }

    pub fn new_with_predefined(
        index: &'a Index,
        predef_names: &'a HashMap<Guid, String>,
        predef_tables: &'a HashMap<Guid, HashMap<Guid, String>>,
    ) -> Result<Self> {
        Self::build(index, PredefinedContext::new(predef_names, predef_tables))
    }

    fn build(index: &'a Index, predefined: PredefinedContext<'a>) -> Result<Self> {
        let schema = mdschema::schema()?;
        let references = ReferenceContext::new(index).map_err(|_| Error::Build {
            object: "Configuration".into(),
            path: "index".into(),
            what: "ambiguous object or child name in configuration index".into(),
        })?;
        let types = TypeContext::new(index, schema).map_err(|_| Error::Build {
            object: "Configuration".into(),
            path: "types".into(),
            what: "invalid type context in configuration index".into(),
        })?;
        Ok(Self {
            schema,
            index,
            references,
            types,
            predefined,
        })
    }

    pub fn encode(
        &self,
        object_label: &str,
        spec: &PropSpec,
        prop_name: &str,
        owner: Option<(&str, &str)>,
        value: &Value,
        raw: Option<&Node>,
    ) -> Result<Option<Node>> {
        let err = |what: String| Error::Build {
            object: object_label.to_string(),
            path: prop_name.to_string(),
            what,
        };

        let owner_obj = owner.map(|(k, n)| Owner {
            kind: k.to_string(),
            name: n.to_string(),
        });

        match spec.codec {
            Codec::Bool | Codec::Int | Codec::Str | Codec::Enum | Codec::LStr | Codec::Event => {
                encode_scalar(spec, value, raw)
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode scalar property: {e:?}")))
            }
            Codec::Ref => self
                .references
                .encode(value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode reference property: {e:?}"))),
            Codec::Type => self
                .types
                .encode(value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode Type property: {e:?}"))),
            Codec::TValue => encode_tvalue(self.index, &self.predefined, value)
                .map(Some)
                .map_err(|()| err("failed to encode typed value property".into())),
            Codec::MdList => {
                let default_prefix = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                encode_mdlist(&self.references, value, prefix)
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode MdList property: {e:?}")))
            }
            Codec::FieldList | Codec::FieldList0 => {
                let Some(owner_ref) = owner_obj.as_ref() else {
                    return Err(err("FieldList property requires owner context".into()));
                };
                let default_outer = Node::int(1);
                let default_inner = Node::int(0);
                let outer_prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_outer);
                let inner_prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.get(1))
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_inner);
                encode_fieldlist(
                    self.schema,
                    self.index,
                    owner_ref,
                    value,
                    outer_prefix,
                    inner_prefix,
                )
                .map(Some)
                .map_err(|e| err(format!("failed to encode FieldList property: {e:?}")))
            }
            Codec::Color => encode_color(self.schema.ui(), value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode Color property: {e:?}"))),
            Codec::CmdGroup => encode_cmdgroup(self.schema.ui(), self.index, value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode CmdGroup property: {e:?}"))),
            Codec::Picture => encode_picture(self.schema.ui(), self.index, prop_name, value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode Picture property: {e:?}"))),
            Codec::Shortcut => {
                let default_prefix = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                encode_shortcut(self.schema.ui(), value, prefix)
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode Shortcut property: {e:?}")))
            }
            Codec::Headers => encode_headers(prop_name, value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode Headers property: {e:?}"))),
            Codec::Purposes => encode_purposes(prop_name, value)
                .map(Some)
                .map_err(|e| err(format!("failed to encode Purposes property: {e:?}"))),
            Codec::FoContent => {
                let default_prefix = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                encode_focontent(&self.references, value, prefix)
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode FoContent property: {e:?}")))
            }
            Codec::CaContent => {
                let default_prefix = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                encode_cacontent(self.index, prop_name, value, prefix)
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode CaContent property: {e:?}")))
            }
            Codec::StdAttrs => {
                let Value::StandardAttributes(attrs) = value else {
                    return Err(err(
                        "StandardAttributes property has unexpected value shape".into(),
                    ));
                };
                if attrs.is_empty() || attrs.iter().all(|a| a.props.is_empty()) {
                    return Ok(None);
                }
                let raw_node = raw.ok_or_else(|| {
                    err(
                        "cannot encode non-empty StandardAttributes without existing base node"
                            .into(),
                    )
                })?;
                let source = StdAttrsSource::from_source(raw_node, attrs.len()).map_err(|e| {
                    err(format!(
                        "cannot encode non-empty StandardAttributes against base node: {e:?}"
                    ))
                })?;
                let overridden;
                let effective_owner = match spec.std.as_deref() {
                    Some(k) if !k.is_empty() => {
                        overridden = Owner {
                            kind: k.into(),
                            name: String::new(),
                        };
                        Some(&overridden)
                    }
                    _ => owner_obj.as_ref(),
                };
                let encoded = match effective_owner {
                    Some(o) => encode_stdattrs_owned_source_with_predefined(
                        self.index,
                        &self.predefined,
                        self.schema,
                        o,
                        value,
                        &source,
                        &self.references,
                    ),
                    None => encode_stdattrs_source_with_predefined(
                        self.index,
                        &self.predefined,
                        self.schema,
                        "",
                        value,
                        &source,
                        &self.references,
                    ),
                };
                encoded
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode StandardAttributes: {e:?}")))
            }
            Codec::CpLinks => {
                let Some(owner_ref) = owner_obj.as_ref() else {
                    return Err(err(
                        "ChoiceParameterLinks property requires owner context".into()
                    ));
                };
                let default_prefix = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                encode_cplinks(self.schema, self.index, owner_ref, prop_name, value, prefix)
                    .map(Some)
                    .map_err(|e| err(format!("failed to encode CpLinks property: {e:?}")))
            }
            Codec::CParams => {
                let default_prefix = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                encode_cparams_with_predefined(
                    self.index,
                    &self.predefined,
                    prop_name,
                    value,
                    prefix,
                )
                .map(Some)
                .map_err(|e| err(format!("failed to encode CParams property: {e:?}")))
            }
            Codec::LinkByType => {
                let Some(owner_ref) = owner_obj.as_ref() else {
                    return Err(err("LinkByType property requires owner context".into()));
                };
                let default_prefix = Node::int(0);
                let default_tail = Node::int(0);
                let prefix = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .unwrap_or(&default_prefix);
                let is_empty = matches!(value, Value::Xml(elem) if elem.children.is_empty());
                let empty_tail = raw
                    .and_then(Node::as_list)
                    .and_then(|l| l.get(2))
                    .or(if is_empty { Some(&default_tail) } else { None });
                encode_linkbytype(
                    self.schema,
                    self.index,
                    owner_ref,
                    prop_name,
                    value,
                    prefix,
                    empty_tail,
                )
                .map(Some)
                .map_err(|e| err(format!("failed to encode LinkByType property: {e:?}")))
            }
            Codec::Characteristics => {
                let Value::Xml(elem) = value else {
                    return Err(err(
                        "Characteristics property has unexpected value shape".into()
                    ));
                };
                if elem.children.is_empty()
                    && elem.text.as_deref().unwrap_or_default().trim().is_empty()
                {
                    return Ok(None);
                }
                let raw_node = raw.ok_or_else(|| {
                    err("cannot encode non-empty Characteristics without existing base node".into())
                })?;
                let prefixes = CharacteristicsPrefixes::from_raw(raw_node, elem.children.len())
                    .map_err(|e| {
                        err(format!(
                            "cannot encode non-empty Characteristics against base node: {e:?}"
                        ))
                    })?;
                encode_characteristics_with_predefined(
                    self.schema,
                    self.index,
                    &self.predefined,
                    prop_name,
                    value,
                    &prefixes,
                )
                .map(Some)
                .map_err(|e| err(format!("failed to encode Characteristics property: {e:?}")))
            }
            Codec::StyleValue
            | Codec::XdtoType
            | Codec::XdtoPackages
            | Codec::Method
            | Codec::Unknown => {
                if let Value::Xml(elem) = value
                    && elem.children.is_empty()
                    && elem.text.as_deref().unwrap_or_default().trim().is_empty()
                {
                    return Ok(None);
                }
                Err(err(format!(
                    "encoding non-empty {:?} property is not supported",
                    spec.codec
                )))
            }
        }
    }
}

fn encode_tvalue(
    index: &Index,
    predefined: &PredefinedContext<'_>,
    value: &Value,
) -> std::result::Result<Node, ()> {
    match value {
        Value::Typed(TypedValue::DesignTimeRef(text)) if !text.is_empty() => {
            if index.names.values().any(|name| name == text) {
                encode_enum_dtref(index, value).map_err(|_| ())
            } else if is_predefined_shape(text) {
                encode_predefined_dtref(index, predefined, value).map_err(|_| ())
            } else {
                encode_named_emptyref(index, value).map_err(|_| ())
            }
        }
        Value::Typed(TypedValue::FixedArray(_)) => {
            encode_typed_with_predefined(index, predefined, value).map_err(|_| ())
        }
        _ => encode_typed(value).map_err(|_| ()),
    }
}
