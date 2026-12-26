use std::collections::{BTreeSet, HashSet};
use std::path::{Component, Path, PathBuf};

use brace::Guid;
use unicode_normalization::UnicodeNormalization;

use crate::cf_patch::new_uuid_v4;
use crate::xml::{XmlNode, parse_xml};
use crate::{Error, MdKind, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtensionPurpose {
    Patch,
    Customization,
    AddOn,
}

impl ExtensionPurpose {
    pub(crate) fn wire_code(self) -> i64 {
        match self {
            Self::Patch => 0,
            Self::Customization => 1,
            Self::AddOn => 2,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Patch => "Patch",
            Self::Customization => "Customization",
            Self::AddOn => "AddOn",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "Patch" => Some(Self::Patch),
            "Customization" => Some(Self::Customization),
            "AddOn" => Some(Self::AddOn),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Belonging {
    Own,
    Adopted,
}

impl Belonging {
    pub(crate) fn wire_code(self) -> i64 {
        match self {
            Self::Own => 0,
            Self::Adopted => 1,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CommonModuleProps {
    pub global: bool,
    pub client_managed: bool,
    pub server: bool,
    pub external_connection: bool,
    pub client_ordinary: bool,
    pub server_call: bool,
    pub privileged: bool,
    pub return_values_reuse: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct ExtensionObjectSpec {
    pub id: Guid,
    pub kind: MdKind,
    pub name: String,
    pub synonym: Vec<(String, String)>,
    pub comment: String,
    pub belonging: Belonging,
    pub extended_object: Guid,
    pub language_code: Option<String>,
    pub common_module: Option<CommonModuleProps>,
    pub generated_types: Vec<(String, Guid, Guid)>,
    pub modules: Vec<(String, PathBuf)>,
    pub rights_xml: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub(crate) struct ExtensionConfigSpec {
    pub header_id: Guid,
    pub name: String,
    pub synonym: Vec<(String, String)>,
    pub comment: String,
    pub name_prefix: String,
    pub purpose: ExtensionPurpose,
    pub ext_compatibility_mode: u32,
    pub keep_mapping_by_ids: bool,
    pub script_variant: i64,
    pub data_lock_control_mode: i64,
    pub object_autonumeration_mode: i64,
    pub default_run_mode: i64,
    pub default_language: Option<String>,
    pub default_roles: Vec<String>,
    pub config_modules: Vec<(String, PathBuf)>,
}

#[derive(Debug, Clone)]
pub(crate) struct ExtensionDump {
    pub config: ExtensionConfigSpec,
    pub objects: Vec<ExtensionObjectSpec>,
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

pub(crate) fn eq_1c(a: &str, b: &str) -> bool {
    nfc(a).to_lowercase() == nfc(b).to_lowercase()
}

fn validate_safe_name(name: &str, path: &Path, context: &str) -> Result<()> {
    let invalid = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0');
    let mut comps = Path::new(name).components();
    let single_normal =
        matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none();
    if invalid || !single_normal {
        return Err(Error::Build {
            object: path.display().to_string(),
            path: context.into(),
            what: format!("unsafe metadata object name {name:?}"),
        });
    }
    Ok(())
}

fn find_child<'a>(node: &'a XmlNode, local_name: &str) -> Option<&'a XmlNode> {
    node.children.iter().find(|c| c.local == local_name)
}

fn child_text<'a>(node: &'a XmlNode, local_name: &str) -> Option<&'a str> {
    find_child(node, local_name)
        .and_then(|n| n.text.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn child_bool(node: &XmlNode, local_name: &str, default: bool) -> bool {
    match child_text(node, local_name) {
        Some("true" | "1") => true,
        Some("false" | "0") => false,
        _ => default,
    }
}

fn parse_synonym(props: &XmlNode) -> Vec<(String, String)> {
    let mut out = Vec::new();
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
                    out.push((lang, content));
                }
            }
        }
    }
    out
}

pub(crate) fn parse_compat_mode(raw: &str, path: &Path, field: &str) -> Result<u32> {
    let trimmed = raw.trim();
    let invalid = || Error::Build {
        object: path.display().to_string(),
        path: field.into(),
        what: format!("unsupported or invalid compatibility mode {trimmed:?}"),
    };
    if let Ok(num) = trimmed.parse::<u32>() {
        return (80306..=80599)
            .contains(&num)
            .then_some(num)
            .ok_or_else(invalid);
    }
    let rest = trimmed.strip_prefix("Version").ok_or_else(invalid)?;
    let mut parts = Vec::new();
    for p in rest.split('_') {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        parts.push(p.parse::<u32>().map_err(|_| invalid())?);
    }
    let code = match parts.as_slice() {
        [major, minor, patch] if *minor < 100 && *patch < 100 => major
            .checked_mul(10000)
            .and_then(|v| v.checked_add(minor * 100 + patch))
            .ok_or_else(invalid)?,
        [major, minor] if *minor < 100 => major
            .checked_mul(10000)
            .and_then(|v| v.checked_add(minor * 100))
            .ok_or_else(invalid)?,
        _ => return Err(invalid()),
    };
    if (80306..=80599).contains(&code) {
        Ok(code)
    } else {
        Err(invalid())
    }
}

fn read_xml_file(path: &Path, context: &str) -> Result<XmlNode> {
    let raw = std::fs::read(path)?;
    let body = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    if std::str::from_utf8(body).is_err() {
        return Err(Error::Build {
            object: path.display().to_string(),
            path: context.into(),
            what: "XML file is not valid UTF-8".into(),
        });
    }
    parse_xml(body).map_err(|e| Error::Build {
        object: path.display().to_string(),
        path: context.into(),
        what: format!("invalid XML: {e}"),
    })
}

fn parse_uuid_attr(node: &XmlNode, path: &Path, context: &str) -> Result<Guid> {
    match node
        .attrs
        .iter()
        .find(|a| a.local == "uuid")
        .map(|a| a.value.trim())
        .filter(|v| !v.is_empty())
    {
        Some(raw) => Guid::parse(raw).ok_or_else(|| Error::Build {
            object: path.display().to_string(),
            path: context.into(),
            what: format!("invalid uuid attribute: {raw}"),
        }),
        None => Ok(new_uuid_v4()),
    }
}

pub(crate) fn parse_extension_dir(xml_dir: &Path) -> Result<ExtensionDump> {
    let cfg_path = xml_dir.join("Configuration.xml");
    if !cfg_path.is_file() {
        return Err(Error::Build {
            object: xml_dir.display().to_string(),
            path: "Configuration.xml".into(),
            what: "extension XML directory must contain Configuration.xml".into(),
        });
    }

    let root = read_xml_file(&cfg_path, "Configuration.xml")?;
    let cfg_node = if root.local == "Configuration" {
        &root
    } else {
        find_child(&root, "Configuration").ok_or_else(|| Error::Build {
            object: cfg_path.display().to_string(),
            path: "Configuration.xml".into(),
            what: "missing <Configuration> element".into(),
        })?
    };

    let header_id = parse_uuid_attr(cfg_node, &cfg_path, "Configuration.xml")?;
    let props = find_child(cfg_node, "Properties").ok_or_else(|| Error::Build {
        object: cfg_path.display().to_string(),
        path: "Configuration.xml".into(),
        what: "missing <Properties> element".into(),
    })?;

    let name = child_text(props, "Name")
        .ok_or_else(|| Error::Build {
            object: cfg_path.display().to_string(),
            path: "Configuration.xml".into(),
            what: "missing or empty <Name>".into(),
        })?
        .to_owned();
    let synonym = parse_synonym(props);
    let comment = find_child(props, "Comment")
        .and_then(|n| n.text.clone())
        .unwrap_or_default();
    let name_prefix = find_child(props, "NamePrefix")
        .and_then(|n| n.text.clone())
        .unwrap_or_default();

    let purpose = match child_text(props, "ConfigurationExtensionPurpose") {
        Some(raw) => ExtensionPurpose::parse(raw).ok_or_else(|| Error::Build {
            object: cfg_path.display().to_string(),
            path: "ConfigurationExtensionPurpose".into(),
            what: format!(
                "unsupported ConfigurationExtensionPurpose {raw:?} (expected Patch, Customization, or AddOn)"
            ),
        })?,
        None => ExtensionPurpose::Customization,
    };

    let raw_compat = child_text(props, "CompatibilityMode");
    let raw_ext_compat = child_text(props, "ConfigurationExtensionCompatibilityMode");
    let parsed_compat = raw_compat
        .map(|raw| parse_compat_mode(raw, &cfg_path, "CompatibilityMode"))
        .transpose()?;
    let parsed_ext_compat = raw_ext_compat
        .map(|raw| parse_compat_mode(raw, &cfg_path, "ConfigurationExtensionCompatibilityMode"))
        .transpose()?;
    let ext_compatibility_mode = parsed_ext_compat.or(parsed_compat).unwrap_or(80324);
    let keep_mapping_by_ids = child_bool(
        props,
        "KeepMappingToExtendedConfigurationObjectsByIDs",
        true,
    );

    let script_variant = match child_text(props, "ScriptVariant") {
        Some("English") => 0,
        _ => 1,
    };
    let data_lock_control_mode = match child_text(props, "DataLockControlMode") {
        Some("Automatic") => 0,
        Some("AutomaticAndManaged") => 2,
        _ => 1,
    };
    let object_autonumeration_mode = match child_text(props, "ObjectAutonumerationMode") {
        Some("NotAutoFree") => 1,
        _ => 0,
    };
    let default_run_mode = match child_text(props, "DefaultRunMode") {
        Some("OrdinaryApplication") => 0,
        Some("Auto") => 2,
        _ => 1,
    };
    let default_language = child_text(props, "DefaultLanguage").map(str::to_owned);
    let default_roles = find_child(props, "DefaultRoles")
        .map(|node| {
            node.children
                .iter()
                .filter(|c| c.local == "Item")
                .filter_map(|c| c.text.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut config_modules = Vec::new();
    let ext_dir = xml_dir.join("Ext");
    if ext_dir.is_dir() {
        for (file, suf) in [
            ("OrdinaryApplicationModule.bsl", "0"),
            ("ExternalConnectionModule.bsl", "5"),
            ("ManagedApplicationModule.bsl", "6"),
            ("SessionModule.bsl", "7"),
        ] {
            let p = ext_dir.join(file);
            if p.is_file() {
                config_modules.push((suf.to_owned(), p));
            }
        }
    }

    let mut ordered_keys: Vec<(MdKind, String)> = Vec::new();
    let mut seen_keys: BTreeSet<(String, String)> = BTreeSet::new();

    if let Some(child_objects) = find_child(cfg_node, "ChildObjects") {
        for child in &child_objects.children {
            let Some(kind) = MdKind::from_name(&child.local) else {
                continue;
            };
            let Some(obj_name) = child
                .text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let key = (kind.as_str().to_owned(), nfc(obj_name).to_lowercase());
            let clean_name = nfc(obj_name);
            validate_safe_name(&clean_name, &cfg_path, "ChildObjects")?;
            if seen_keys.insert(key) {
                ordered_keys.push((kind, clean_name));
            }
        }
    }

    for &kind in MdKind::all() {
        let Some(folder_name) = kind.folder() else {
            continue;
        };
        let folder = xml_dir.join(folder_name);
        if !folder.is_dir() {
            continue;
        }
        let mut dir_entries: Vec<_> =
            std::fs::read_dir(&folder)?.collect::<std::io::Result<Vec<_>>>()?;
        dir_entries.sort_by_key(|e| e.file_name());
        for entry in dir_entries {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(fname) = entry.file_name().to_str().map(nfc) else {
                continue;
            };
            let Some(stem) = fname.strip_suffix(".xml") else {
                continue;
            };
            let key = (kind.as_str().to_owned(), stem.to_lowercase());
            if seen_keys.insert(key) {
                ordered_keys.push((kind, stem.to_owned()));
            }
        }
    }

    let schema = mdschema::schema()?;
    let mut objects = Vec::with_capacity(ordered_keys.len());
    let mut seen_uuids: HashSet<Guid> = HashSet::new();
    seen_uuids.insert(header_id);

    for (kind, obj_name) in ordered_keys {
        let Some(folder_name) = kind.folder() else {
            continue;
        };
        validate_safe_name(&obj_name, &cfg_path, kind.as_str())?;
        let xml_path = xml_dir.join(folder_name).join(format!("{obj_name}.xml"));
        if !xml_path.is_file() {
            return Err(Error::Build {
                object: format!("{}.{obj_name}", kind.as_str()),
                path: xml_path.display().to_string(),
                what: "object XML file listed in Configuration.xml is missing".into(),
            });
        }
        let spec = parse_object_xml(&xml_path, xml_dir, folder_name, kind, &obj_name, schema)?;
        if !seen_uuids.insert(spec.id) {
            return Err(Error::Build {
                object: format!("{}.{}", kind.as_str(), spec.name),
                path: xml_path.display().to_string(),
                what: format!("duplicate UUID {} across extension objects", spec.id),
            });
        }
        objects.push(spec);
    }

    Ok(ExtensionDump {
        config: ExtensionConfigSpec {
            header_id,
            name,
            synonym,
            comment,
            name_prefix,
            purpose,
            ext_compatibility_mode,
            keep_mapping_by_ids,
            script_variant,
            data_lock_control_mode,
            object_autonumeration_mode,
            default_run_mode,
            default_language,
            default_roles,
            config_modules,
        },
        objects,
    })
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
            .map(|a| a.value.trim())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let type_id = child_text(gt, "TypeId")
            .map(|raw| {
                Guid::parse(raw).ok_or_else(|| Error::Build {
                    object: path.display().to_string(),
                    path: format!("InternalInfo.{cat}.TypeId"),
                    what: format!("invalid TypeId guid: {raw}"),
                })
            })
            .transpose()?;
        let value_id = child_text(gt, "ValueId")
            .map(|raw| {
                Guid::parse(raw).ok_or_else(|| Error::Build {
                    object: path.display().to_string(),
                    path: format!("InternalInfo.{cat}.ValueId"),
                    what: format!("invalid ValueId guid: {raw}"),
                })
            })
            .transpose()?;
        if let (Some(tid), Some(vid)) = (type_id, value_id) {
            out.push((cat.to_owned(), tid, vid));
        }
    }
    Ok(out)
}

fn parse_object_xml(
    xml_path: &Path,
    xml_dir: &Path,
    folder_name: &str,
    kind: MdKind,
    expected_name: &str,
    schema: &'static mdschema::Schema,
) -> Result<ExtensionObjectSpec> {
    let root = read_xml_file(xml_path, kind.as_str())?;
    let obj_node = if root.local == kind.as_str() {
        &root
    } else {
        find_child(&root, kind.as_str()).ok_or_else(|| Error::Build {
            object: xml_path.display().to_string(),
            path: kind.as_str().into(),
            what: format!("missing <{}> element", kind.as_str()),
        })?
    };

    let id = parse_uuid_attr(obj_node, xml_path, kind.as_str())?;
    let props = find_child(obj_node, "Properties").ok_or_else(|| Error::Build {
        object: xml_path.display().to_string(),
        path: kind.as_str().into(),
        what: "missing <Properties> element".into(),
    })?;

    let name = child_text(props, "Name")
        .ok_or_else(|| Error::Build {
            object: xml_path.display().to_string(),
            path: kind.as_str().into(),
            what: "missing or empty <Name>".into(),
        })?
        .to_owned();
    validate_safe_name(&name, xml_path, "Name")?;
    if !eq_1c(&name, expected_name) {
        return Err(Error::Build {
            object: xml_path.display().to_string(),
            path: "Name".into(),
            what: format!("XML <Name> ({name}) does not match expected file name {expected_name}"),
        });
    }
    let generated_types = parse_internal_info(obj_node, xml_path)?;
    let synonym = parse_synonym(props);
    let comment = find_child(props, "Comment")
        .and_then(|n| n.text.clone())
        .unwrap_or_default();

    let belonging = match child_text(props, "ObjectBelonging") {
        Some("Adopted") => Belonging::Adopted,
        _ => Belonging::Own,
    };

    let extended_object = match child_text(props, "ExtendedConfigurationObject") {
        Some(raw) => Guid::parse(raw).ok_or_else(|| Error::Build {
            object: xml_path.display().to_string(),
            path: "ExtendedConfigurationObject".into(),
            what: format!("invalid ExtendedConfigurationObject UUID: {raw}"),
        })?,
        None => Guid::NIL,
    };

    let language_code = if kind == MdKind::Language {
        Some(child_text(props, "LanguageCode").unwrap_or("ru").to_owned())
    } else {
        None
    };

    let common_module = if kind == MdKind::CommonModule {
        let reuse = match child_text(props, "ReturnValuesReuse") {
            Some("DuringRequest") => 1,
            Some("DuringSession") => 2,
            _ => 0,
        };
        Some(CommonModuleProps {
            global: child_bool(props, "Global", false),
            client_managed: child_bool(props, "ClientManagedApplication", false),
            server: child_bool(props, "Server", true),
            external_connection: child_bool(props, "ExternalConnection", false),
            client_ordinary: child_bool(props, "ClientOrdinaryApplication", false),
            server_call: child_bool(props, "ServerCall", false),
            privileged: child_bool(props, "Privileged", false),
            return_values_reuse: reuse,
        })
    } else {
        None
    };

    let obj_ext_dir = xml_dir.join(folder_name).join(&name).join("Ext");
    let mut modules = Vec::new();
    if obj_ext_dir.is_dir() {
        for (suf, file_name) in schema.modules(kind.as_str()) {
            let mod_path = obj_ext_dir.join(file_name);
            if mod_path.is_file() {
                modules.push((suf.to_owned(), mod_path));
            }
        }
    }

    let rights_xml = if kind == MdKind::Role {
        let rp = obj_ext_dir.join("Rights.xml");
        rp.is_file().then_some(rp)
    } else {
        None
    };

    Ok(ExtensionObjectSpec {
        id,
        kind,
        name,
        synonym,
        comment,
        belonging,
        extended_object,
        language_code,
        common_module,
        generated_types,
        modules,
        rights_xml,
    })
}
