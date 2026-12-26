use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use brace::{Doc, Guid, Node};
use sha1::{Digest, Sha1};
use v8cont::{NewEntry, V8Time, WriteOptions, build_container};

use super::xml_parse::{Belonging, CommonModuleProps, ExtensionConfigSpec, ExtensionObjectSpec};
use crate::cf_patch::new_uuid_v4;
use crate::{Error, MdKind, Result};

const BOM: &[u8] = b"\xef\xbb\xbf";
const DEFAULT_MODULE_INFO: &[u8] = b"\xef\xbb\xbf{3,1,0,\"\",0}";

const CONFIG_PARTS: [&str; 7] = [
    "9cd510cd-abfc-11d4-9434-004095e12fc7",
    "9fcd25a0-4822-11d4-9414-008048da11f9",
    "e3687481-0a87-462c-a166-9f34594f9bba",
    "9de14907-ec23-4a07-96f0-85521cb6b53b",
    "51f2d5d8-ea4d-4064-8892-82951750031e",
    "e68182ea-4237-4383-967f-90c1e3370bc7",
    "fb282519-d103-4dd3-bc12-cb271d631dfc",
];

const PROP_NAME: &str = "9595ddd6-e72c-47ad-a156-672db811628c";
const PROP_CFG_CHILD_OBJECTS: &str = "6a447e3f-d9d7-4c97-a239-87e3fe6d8055";
const PROP_CFG_DEFAULT_LANGUAGE: &str = "15e3462b-bc9b-40cd-9d9f-dc0922f84560";
const PROP_OBJECT_MODULE: &str = "a637f77f-3840-441d-a1c3-699c8c5cb7e0";
const PROP_MANAGER_MODULE: &str = "d1b64a2c-8078-4982-8190-8f81aefda192";
const PROP_SETTINGS_STORAGE_MANAGER_MODULE: &str = "0c8cad23-bf8c-468e-b49e-12f1927c048b";
const PROP_RECORD_SET_MODULE: &str = "9f36fd70-4bf4-47f6-b235-935f73aab43f";
const PROP_VALUE_MANAGER_MODULE: &str = "3e58c91f-9aaa-4f42-8999-4baf33907b75";
const PROP_COMMAND_MODULE: &str = "078a6af8-d22c-4248-9c33-7e90075a3d2c";
const PROP_MODULE: &str = "d5963243-262e-4398-b4d7-fb16d06484f6";
const PROP_CFG_ORDINARY_APP_MODULE: &str = "a78d9ce3-4e0c-48d5-9863-ae7342eedf94";
const PROP_CFG_EXTERNAL_CONN_MODULE: &str = "a4a9c1e2-1e54-4c7f-af06-4ca341198fac";
const PROP_CFG_MANAGED_APP_MODULE: &str = "d22e852a-cf8a-4f77-8ccb-3548e7792bea";
const PROP_CFG_SESSION_MODULE: &str = "9b7bbbae-9771-46f2-9e4d-2489e0ffc702";
const PROP_LANGUAGE_CODE: &str = "4b2a2bcf-a845-41ba-a03d-05b09a2c6c11";

fn module_property_guid(
    kind: MdKind,
    suffix: &str,
    schema: &'static mdschema::Schema,
) -> Option<&'static str> {
    let (_, file_name) = schema
        .modules(kind.as_str())
        .iter()
        .find(|(s, _)| *s == suffix)?;
    match file_name.as_str() {
        "ObjectModule.bsl" => Some(PROP_OBJECT_MODULE),
        "ManagerModule.bsl" if kind == MdKind::SettingsStorage => {
            Some(PROP_SETTINGS_STORAGE_MANAGER_MODULE)
        }
        "ManagerModule.bsl" => Some(PROP_MANAGER_MODULE),
        "RecordSetModule.bsl" => Some(PROP_RECORD_SET_MODULE),
        "ValueManagerModule.bsl" => Some(PROP_VALUE_MANAGER_MODULE),
        "CommandModule.bsl" => Some(PROP_COMMAND_MODULE),
        "Module.bsl" => Some(PROP_MODULE),
        _ => None,
    }
}

fn config_module_property_guid(suffix: &str) -> Option<&'static str> {
    match suffix {
        "0" => Some(PROP_CFG_ORDINARY_APP_MODULE),
        "5" => Some(PROP_CFG_EXTERNAL_CONN_MODULE),
        "6" => Some(PROP_CFG_MANAGED_APP_MODULE),
        "7" => Some(PROP_CFG_SESSION_MODULE),
        _ => None,
    }
}
const CONFIGINFO_V217_FEATURE: &str = "bd6c0b67-8e45-439a-9930-711ea3369f7e";
const USE_PURPOSE_PLATFORM_APP: &str = "1708fdaa-cbce-4289-b373-07a5a74bee91";
const ROLE_REF_TYPE: &str = "157fa490-4ce9-11d4-9415-008048da11f9";

fn write_brace_doc(root: Node) -> Vec<u8> {
    brace::write_doc(&Doc {
        root,
        bom: true,
        lead: String::new(),
        trailer: String::new(),
    })
}

fn encode_synonym(synonym: &[(String, String)]) -> Node {
    let mut items = Vec::with_capacity(1 + synonym.len() * 2);
    items.push(Node::int(synonym.len() as i64));
    for (lang, content) in synonym {
        items.push(Node::str(lang));
        items.push(Node::str(content));
    }
    Node::list(items)
}

pub(crate) fn encode_extension_header(
    id: Guid,
    name: &str,
    synonym: &[(String, String)],
    comment: &str,
    belonging: Belonging,
    state_pairs: &[(&str, i64)],
    extended_object: Guid,
) -> Node {
    let mut dedup: BTreeMap<&str, i64> = BTreeMap::new();
    for &(guid, state) in state_pairs {
        dedup.insert(guid, state);
    }
    let mut items = Vec::with_capacity(9 + dedup.len() * 2);
    items.push(Node::int(3));
    items.push(Node::list(vec![Node::int(1), Node::int(0), Node::guid(id)]));
    items.push(Node::str(name));
    items.push(encode_synonym(synonym));
    items.push(Node::str(comment));
    items.push(Node::int(belonging.wire_code()));
    items.push(Node::int(dedup.len() as i64));
    for (guid, state) in dedup {
        items.push(Node::atom(guid));
        items.push(Node::int(state));
    }
    items.push(Node::guid(extended_object));
    items.push(Node::int(0));
    Node::list(items)
}

pub(crate) fn part_index_for_kind(kind: MdKind) -> usize {
    match kind {
        MdKind::Constant
        | MdKind::Catalog
        | MdKind::Document
        | MdKind::DocumentNumerator
        | MdKind::Sequence
        | MdKind::DocumentJournal
        | MdKind::Enum
        | MdKind::Report
        | MdKind::DataProcessor
        | MdKind::InformationRegister
        | MdKind::AccumulationRegister
        | MdKind::ChartOfCharacteristicTypes
        | MdKind::CommonForm
        | MdKind::CommandGroup
        | MdKind::CommonCommand => 1,
        MdKind::ChartOfAccounts | MdKind::AccountingRegister => 2,
        MdKind::ChartOfCalculationTypes | MdKind::CalculationRegister => 3,
        MdKind::BusinessProcess | MdKind::Task => 4,
        MdKind::ExternalDataSource => 5,
        MdKind::IntegrationService => 6,
        _ => 0,
    }
}

pub(crate) fn encode_object_entry(
    obj: &ExtensionObjectSpec,
    schema: &'static mdschema::Schema,
) -> Result<Vec<u8>> {
    let mut state_pairs: Vec<(&str, i64)> = Vec::new();
    if obj.belonging == Belonging::Adopted {
        state_pairs.push((PROP_NAME, 2));
        if obj.kind == MdKind::Language && obj.language_code.is_some() {
            state_pairs.push((PROP_LANGUAGE_CODE, 2));
        }
        for (suf, _) in &obj.modules {
            if let Some(guid) = module_property_guid(obj.kind, suf, schema) {
                state_pairs.push((guid, 3));
            }
        }
    }

    let header = encode_extension_header(
        obj.id,
        &obj.name,
        &obj.synonym,
        &obj.comment,
        obj.belonging,
        &state_pairs,
        obj.extended_object,
    );

    let root = match obj.kind {
        MdKind::Language => {
            let lang_code = obj.language_code.as_deref().unwrap_or("ru");
            let body = Node::list(vec![Node::int(0), header, Node::str(lang_code)]);
            Node::list(vec![Node::int(1), body, Node::int(0)])
        }
        MdKind::Role => {
            let body = Node::list(vec![
                Node::int(6),
                header,
                Node::int(1),
                Node::int(0),
                Node::int(0),
            ]);
            Node::list(vec![Node::int(1), body, Node::int(0)])
        }
        MdKind::CommonModule => {
            let p: CommonModuleProps = obj.common_module.clone().unwrap_or_default();
            let b = |v: bool| Node::int(i64::from(v));
            let body = Node::list(vec![
                Node::int(12),
                header,
                b(p.client_ordinary),
                b(p.server),
                b(p.external_connection),
                b(p.privileged),
                b(p.global),
                b(p.client_managed),
                Node::int(p.return_values_reuse),
                b(p.server_call),
            ]);
            Node::list(vec![Node::int(1), body, Node::int(0)])
        }
        other => {
            let spec = schema.kind(other.as_str()).ok_or_else(|| Error::Build {
                object: format!("{}.{}", other.as_str(), obj.name),
                path: "object".into(),
                what: format!("unsupported metadata kind {}", other.as_str()),
            })?;
            let header_path = spec.header.as_deref().ok_or_else(|| Error::Build {
                object: format!("{}.{}", other.as_str(), obj.name),
                path: "object".into(),
                what: format!("metadata kind {} has no header path", other.as_str()),
            })?;
            let gts = crate::cf_patch::fill_generated_types(
                &spec.internal_info,
                &obj.generated_types,
                &[],
                false,
            )?;
            let mut skeleton = crate::cf_patch::object_skeleton(other, obj.id, &obj.name, &gts)
                .map_err(|_| Error::Build {
                    object: format!("{}.{}", other.as_str(), obj.name),
                    path: "object".into(),
                    what: format!(
                        "metadata kind {} is not supported by the .cfe builder",
                        other.as_str()
                    ),
                })?;
            let slot = skeleton.get_mut(header_path).ok_or_else(|| Error::Build {
                object: format!("{}.{}", other.as_str(), obj.name),
                path: "header".into(),
                what: format!(
                    "skeleton for {} lacks header path {header_path:?}",
                    other.as_str()
                ),
            })?;
            *slot = header;
            skeleton
        }
    };

    Ok(write_brace_doc(root))
}

pub(crate) fn encode_configuration_entry(
    root_id: Guid,
    cfg: &ExtensionConfigSpec,
    default_lang_id: Guid,
    objects: &[ExtensionObjectSpec],
    schema: &'static mdschema::Schema,
) -> Result<Vec<u8>> {
    let mut body = vec![Node::int(0); 77];
    if let Some(slot) = body.get_mut(0) {
        *slot = Node::int(76);
    }

    let mut cfg_states: Vec<(&str, i64)> = vec![(PROP_CFG_CHILD_OBJECTS, 3)];
    if cfg.default_language.is_some() {
        cfg_states.push((PROP_CFG_DEFAULT_LANGUAGE, 2));
    }
    for (suf, _) in &cfg.config_modules {
        if let Some(guid) = config_module_property_guid(suf) {
            cfg_states.push((guid, 3));
        }
    }
    let cfg_header = encode_extension_header(
        cfg.header_id,
        &cfg.name,
        &cfg.synonym,
        &cfg.comment,
        Belonging::Adopted,
        &cfg_states,
        Guid::NIL,
    );
    if let Some(slot) = body.get_mut(1) {
        *slot = Node::list(vec![Node::int(0), cfg_header]);
    }
    if let Some(slot) = body.get_mut(3) {
        *slot = Node::int(cfg.script_variant);
    }
    for idx in [4usize, 5, 6, 7, 8, 40, 54, 59, 64, 65] {
        if let Some(slot) = body.get_mut(idx) {
            *slot = Node::list(vec![Node::int(0)]);
        }
    }
    for idx in [18usize, 20, 27, 52] {
        if let Some(slot) = body.get_mut(idx) {
            *slot = Node::list(vec![Node::int(0), Node::int(0)]);
        }
    }
    if let Some(slot) = body.get_mut(33) {
        *slot = Node::list(vec![
            Node::int(1),
            Node::list(vec![
                Node::str("#"),
                Node::atom(USE_PURPOSE_PLATFORM_APP),
                Node::int(1),
            ]),
        ]);
    }
    if let Some(slot) = body.get_mut(51) {
        *slot = Node::list(vec![Node::int(2), Node::int(0)]);
    }
    if let Some(slot) = body.get_mut(53) {
        *slot = Node::list(vec![Node::int(2), Node::int(0), Node::int(0)]);
    }
    for idx in [
        9usize, 11, 22, 23, 24, 25, 30, 31, 32, 34, 35, 37, 46, 47, 48, 50, 55, 69, 70, 71, 72, 73,
        74, 75, 76,
    ] {
        if let Some(slot) = body.get_mut(idx) {
            *slot = Node::guid(Guid::NIL);
        }
    }
    if let Some(slot) = body.get_mut(10) {
        *slot = Node::guid(default_lang_id);
    }
    let resolved_default_roles: Vec<Guid> = cfg
        .default_roles
        .iter()
        .filter_map(|raw| {
            let role_name = raw.strip_prefix("Role.")?;
            objects
                .iter()
                .find(|o| o.kind == MdKind::Role && super::xml_parse::eq_1c(&o.name, role_name))
                .map(|o| o.id)
        })
        .collect();
    if let Some(slot) = body.get_mut(12) {
        *slot = Node::guid(resolved_default_roles.first().copied().unwrap_or(Guid::NIL));
    }
    if let Some(slot) = body.get_mut(39) {
        if resolved_default_roles.is_empty() {
            *slot = Node::list(vec![Node::int(0), Node::int(0)]);
        } else {
            let mut items = Vec::with_capacity(2 + resolved_default_roles.len());
            items.push(Node::int(0));
            items.push(Node::int(resolved_default_roles.len() as i64));
            for role_id in &resolved_default_roles {
                items.push(Node::list(vec![
                    Node::str("#"),
                    Node::atom(ROLE_REF_TYPE),
                    Node::list(vec![Node::int(1), Node::guid(*role_id)]),
                ]));
            }
            *slot = Node::list(items);
        }
    }
    for idx in [2usize, 14, 15, 16, 56] {
        if let Some(slot) = body.get_mut(idx) {
            *slot = Node::str("");
        }
    }
    if let Some(slot) = body.get_mut(17) {
        *slot = Node::int(cfg.data_lock_control_mode);
    }
    if let Some(slot) = body.get_mut(19) {
        *slot = Node::int(cfg.object_autonumeration_mode);
    }
    if let Some(slot) = body.get_mut(21) {
        *slot = Node::int(cfg.default_run_mode);
    }
    if let Some(slot) = body.get_mut(26) {
        *slot = Node::atom(cfg.ext_compatibility_mode.to_string());
    }
    if let Some(slot) = body.get_mut(42) {
        *slot = Node::str(&cfg.name_prefix);
    }
    if let Some(slot) = body.get_mut(43) {
        *slot = Node::atom(cfg.ext_compatibility_mode.to_string());
    }
    if let Some(slot) = body.get_mut(44) {
        *slot = Node::int(cfg.purpose.wire_code());
    }
    if let Some(slot) = body.get_mut(49) {
        *slot = Node::int(i64::from(cfg.keep_mapping_by_ids));
    }

    let mut part_classes: [Vec<(Guid, Vec<Guid>)>; 7] = Default::default();
    for obj in objects {
        let part_idx = part_index_for_kind(obj.kind);
        let class_guid = schema
            .kind(obj.kind.as_str())
            .and_then(|s| s.class.as_deref())
            .and_then(Guid::parse)
            .ok_or_else(|| Error::Build {
                object: format!("{}.{}", obj.kind.as_str(), obj.name),
                path: "class".into(),
                what: format!("missing class UUID for {}", obj.kind.as_str()),
            })?;
        if let Some(groups) = part_classes.get_mut(part_idx) {
            if let Some((_, ids)) = groups.iter_mut().find(|(cid, _)| *cid == class_guid) {
                ids.push(obj.id);
            } else {
                groups.push((class_guid, vec![obj.id]));
            }
        }
    }

    let make_class_nodes = |groups: &[(Guid, Vec<Guid>)]| -> Vec<Node> {
        groups
            .iter()
            .map(|(class_id, ids)| {
                let mut v = Vec::with_capacity(2 + ids.len());
                v.push(Node::guid(*class_id));
                v.push(Node::int(ids.len() as i64));
                for &id in ids {
                    v.push(Node::guid(id));
                }
                Node::list(v)
            })
            .collect()
    };

    let mut root_items = Vec::with_capacity(11);
    root_items.push(Node::int(2));
    root_items.push(Node::list(vec![Node::guid(root_id)]));
    root_items.push(Node::int(7));

    for (part_idx, part_uuid_str) in CONFIG_PARTS.iter().enumerate() {
        let part_guid = Guid::parse(part_uuid_str).ok_or_else(|| Error::Format {
            entry: root_id.to_string(),
            what: format!("invalid part UUID {part_uuid_str}"),
        })?;
        let groups = part_classes.get(part_idx).map(Vec::as_slice).unwrap_or(&[]);
        let class_nodes = make_class_nodes(groups);

        let payload = if part_idx == 0 {
            let mut inner = Vec::with_capacity(3 + class_nodes.len());
            inner.push(Node::int(1));
            inner.push(Node::list(body.clone()));
            inner.push(Node::int(class_nodes.len() as i64));
            inner.extend(class_nodes);
            Node::list(inner)
        } else if part_idx == 1 {
            let mut inner = Vec::with_capacity(3 + class_nodes.len());
            inner.push(Node::int(1));
            inner.push(Node::list(vec![
                Node::list(vec![Node::int(1), Node::int(0), Node::guid(new_uuid_v4())]),
                Node::guid(Guid::NIL),
            ]));
            inner.push(Node::int(class_nodes.len() as i64));
            inner.extend(class_nodes);
            Node::list(vec![Node::int(6), Node::list(inner)])
        } else if matches!(part_idx, 2 | 4) {
            let mut inner = Vec::with_capacity(3 + class_nodes.len());
            inner.push(Node::int(1));
            inner.push(Node::list(vec![
                Node::int(0),
                Node::list(vec![Node::int(1), Node::int(0), Node::guid(new_uuid_v4())]),
            ]));
            inner.push(Node::int(class_nodes.len() as i64));
            inner.extend(class_nodes);
            Node::list(inner)
        } else {
            let mut inner = Vec::with_capacity(3 + class_nodes.len());
            inner.push(Node::int(1));
            inner.push(Node::list(vec![Node::list(vec![
                Node::int(1),
                Node::int(0),
                Node::guid(new_uuid_v4()),
            ])]));
            inner.push(Node::int(class_nodes.len() as i64));
            inner.extend(class_nodes);
            Node::list(inner)
        };

        root_items.push(Node::list(vec![Node::guid(part_guid), payload]));
    }
    root_items.push(Node::list(vec![
        Node::list(vec![Node::int(1), Node::str(""), Node::str("")]),
        Node::list(vec![Node::int(0)]),
    ]));

    Ok(write_brace_doc(Node::list(root_items)))
}

pub(crate) fn encode_module_stored(
    entry_name: &str,
    bsl_bytes: &[u8],
    now: V8Time,
) -> Result<Vec<u8>> {
    let body = bsl_bytes.strip_prefix(BOM).unwrap_or(bsl_bytes);
    if std::str::from_utf8(body).is_err() {
        return Err(Error::Build {
            object: entry_name.into(),
            path: "module".into(),
            what: "module file is not valid UTF-8".into(),
        });
    }
    let with_bom = if bsl_bytes.starts_with(BOM) {
        bsl_bytes.to_vec()
    } else {
        let mut out = Vec::with_capacity(BOM.len() + bsl_bytes.len());
        out.extend_from_slice(BOM);
        out.extend_from_slice(bsl_bytes);
        out
    };

    let entries = [
        NewEntry {
            name: "info".into(),
            ctime: now,
            mtime: now,
            attrs: 0,
            data: Some(DEFAULT_MODULE_INFO.to_vec()),
        },
        NewEntry {
            name: "text".into(),
            ctime: now,
            mtime: now,
            attrs: 0,
            data: Some(with_bom),
        },
    ];
    let nested = build_container(&entries, &WriteOptions::nested())?;
    zraw::deflate(&nested, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: entry_name.into(),
        source,
    })
}

pub(crate) fn encode_configinfo_entry(
    compatibility: u32,
    root_id: Guid,
    stored_entries: &BTreeMap<String, Vec<u8>>,
) -> Vec<u8> {
    use std::fmt::Write as _;
    let mut text = String::new();
    text.push('\u{feff}');
    if compatibility <= 80317 {
        let _ = write!(
            text,
            "{{0,{{217,0,{{{compatibility},1,{{{CONFIGINFO_V217_FEATURE}}}}}}}}},\r\n{{2,{root_id},}},\r\n{{{}",
            stored_entries.len()
        );
    } else {
        let _ = write!(
            text,
            "{{0,{{216,0,{{{compatibility},0}}}}}},\r\n{{2,{root_id},}},\r\n{{{}",
            stored_entries.len()
        );
    }
    for (name, stored) in stored_entries {
        let digest = Sha1::digest(stored);
        let b64 = STANDARD.encode(digest);
        let escaped = name.replace('"', "\"\"");
        let _ = write!(text, ",\"{escaped}\",{b64}");
    }
    text.push('}');
    text.into_bytes()
}
