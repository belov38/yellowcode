use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use brace::Guid;
use unicode_normalization::UnicodeNormalization;

use super::metadata_encode::{
    ResolvedChild, ResolvedMetadataObject, is_supported_metadata_kind, parse_object_xml,
    register_in_working_cfg, resolve_object,
};
use super::overlay::new_uuid_v4;
use super::role::{RoleMetadata, parse_role_xml_raw};
use super::{PatchOp, PatchPlan};
use crate::templates::TemplateType;
use crate::{ChildTag, Configuration, Error, MdKind, MdObject, ModuleKind, Result, SubObject};

pub(crate) enum ResolvedAction {
    SeparateModule {
        op: PatchOp,
        entry_name: String,
        source_path: PathBuf,
    },
    FormModule {
        op: PatchOp,
        entry_name: String,
        source_path: PathBuf,
    },
    FormDefinition {
        op: PatchOp,
        object_path: String,
        owner: String,
        entry_name: String,
        xml_path: PathBuf,
        module_path: Option<PathBuf>,
        assets: Vec<(String, PathBuf)>,
    },
    Template {
        op: PatchOp,
        object_path: String,
        entry_name: String,
        template_type: TemplateType,
        files: Vec<(String, PathBuf)>,
    },
    UpdateRoleRights {
        op: PatchOp,
        entry_name: String,
        source_path: PathBuf,
    },
    UpdateRoleMetadata {
        op: PatchOp,
        entry_name: String,
        role: RoleMetadata,
    },
    AddRole {
        op: PatchOp,
        role: RoleMetadata,
        rights_path: Option<PathBuf>,
    },
    UpdateMetadataObject {
        op: PatchOp,
        entry_name: String,
        resolved: Box<ResolvedMetadataObject>,
    },
    AddMetadataObject {
        op: PatchOp,
        class_uuid: String,
        entry_name: String,
        resolved: Box<ResolvedMetadataObject>,
    },
}

impl ResolvedAction {
    pub(crate) fn op(&self) -> &PatchOp {
        match self {
            Self::SeparateModule { op, .. }
            | Self::FormModule { op, .. }
            | Self::FormDefinition { op, .. }
            | Self::Template { op, .. }
            | Self::UpdateRoleRights { op, .. }
            | Self::UpdateRoleMetadata { op, .. }
            | Self::AddRole { op, .. }
            | Self::UpdateMetadataObject { op, .. }
            | Self::AddMetadataObject { op, .. } => op,
        }
    }
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

fn eq_1c(a: &str, b: &str) -> bool {
    nfc(a).to_lowercase() == nfc(b).to_lowercase()
}

fn kind_from_folder(folder: &str) -> Option<MdKind> {
    MdKind::all()
        .iter()
        .copied()
        .find(|k| k.folder().is_some_and(|f| f.eq_ignore_ascii_case(folder)))
}

fn find_object<'a>(cfg: &'a Configuration, kind: MdKind, name: &str) -> Option<&'a MdObject> {
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && eq_1c(&o.name, name))
}

fn config_module_slot(file: &str) -> Option<(&'static str, ModuleKind)> {
    match file {
        "OrdinaryApplicationModule.bsl" => Some(("0", ModuleKind::OrdinaryApplicationModule)),
        "ExternalConnectionModule.bsl" => Some(("5", ModuleKind::ExternalConnectionModule)),
        "ManagedApplicationModule.bsl" => Some(("6", ModuleKind::ManagedApplicationModule)),
        "SessionModule.bsl" => Some(("7", ModuleKind::SessionModule)),
        _ => None,
    }
}

fn module_kind_name(kind: ModuleKind) -> &'static str {
    match kind {
        ModuleKind::Module => "Module",
        ModuleKind::ObjectModule => "ObjectModule",
        ModuleKind::ManagerModule => "ManagerModule",
        ModuleKind::RecordSetModule => "RecordSetModule",
        ModuleKind::ValueManagerModule => "ValueManagerModule",
        ModuleKind::CommandModule => "CommandModule",
        ModuleKind::FormModule => "FormModule",
        ModuleKind::OrdinaryApplicationModule => "OrdinaryApplicationModule",
        ModuleKind::ExternalConnectionModule => "ExternalConnectionModule",
        ModuleKind::ManagedApplicationModule => "ManagedApplicationModule",
        ModuleKind::SessionModule => "SessionModule",
    }
}

fn object_module_kind(file: &str) -> Option<ModuleKind> {
    match file {
        "Module.bsl" => Some(ModuleKind::Module),
        "ObjectModule.bsl" => Some(ModuleKind::ObjectModule),
        "ManagerModule.bsl" => Some(ModuleKind::ManagerModule),
        "RecordSetModule.bsl" => Some(ModuleKind::RecordSetModule),
        "ValueManagerModule.bsl" => Some(ModuleKind::ValueManagerModule),
        "CommandModule.bsl" => Some(ModuleKind::CommandModule),
        _ => None,
    }
}

fn collect_files(root: &Path) -> Result<Vec<(Vec<String>, PathBuf)>> {
    if !root.is_dir() {
        return Err(Error::Build {
            object: root.display().to_string(),
            path: "from".into(),
            what: "patch source path is not a directory".into(),
        });
    }
    let mut out = Vec::new();
    let mut stack = vec![(Vec::<String>::new(), root.to_path_buf())];
    while let Some((prefix, dir)) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                return Err(Error::Build {
                    object: entry.path().display().to_string(),
                    path: "from".into(),
                    what: "non-UTF-8 file name in patch directory".into(),
                });
            };
            let name = nfc(name_str);
            if name.starts_with('.') || (prefix.is_empty() && name == "manifest.json") {
                continue;
            }
            let path = entry.path();
            let ft = entry.file_type()?;
            let mut next_prefix = prefix.clone();
            next_prefix.push(name);
            if ft.is_dir() {
                stack.push((next_prefix, path));
            } else if ft.is_file() {
                out.push((next_prefix, path));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn err_at(rel: &str, what: impl Into<String>) -> Error {
    Error::Build {
        object: rel.into(),
        path: "patch".into(),
        what: what.into(),
    }
}

struct PendingForm {
    object_path: String,
    owner: String,
    entry_name: String,
    xml_rel: Option<String>,
    xml_path: Option<PathBuf>,
    module_rel: Option<String>,
    module_path: Option<PathBuf>,
    asset_rels: Vec<String>,
    assets: Vec<(String, PathBuf)>,
}

struct PendingTemplate {
    object_path: String,
    entry_name: String,
    template_type: TemplateType,
    created: bool,
    rel_sources: Vec<String>,
    files: Vec<(String, PathBuf)>,
}

#[derive(Default)]
struct PendingRole {
    display_name: String,
    xml_rel: Option<String>,
    xml_path: Option<PathBuf>,
    rights_rel: Option<String>,
    rights_path: Option<PathBuf>,
}

fn collect_child_summaries(
    children: &[ResolvedChild],
    prefix: &str,
    added: &mut Vec<String>,
    updated: &mut Vec<String>,
) {
    for ch in children {
        let label = if prefix.is_empty() {
            format!("{}.{}", ch.tag, ch.name)
        } else {
            format!("{prefix}.{}.{}", ch.tag, ch.name)
        };
        if ch.is_new {
            added.push(label.clone());
        } else {
            updated.push(label.clone());
        }
        if !ch.nested.is_empty() {
            collect_child_summaries(&ch.nested, &label, added, updated);
        }
    }
}

pub(crate) fn scan_patch_dir(
    cfg: &Configuration,
    has_entry: &dyn Fn(&str) -> bool,
    patch_dir: &Path,
) -> Result<(Configuration, Vec<ResolvedAction>, PatchPlan)> {
    let schema = mdschema::schema()?;
    let files = collect_files(patch_dir)?;
    if files.is_empty() {
        return Err(Error::Build {
            object: patch_dir.display().to_string(),
            path: "from".into(),
            what: "patch directory contains no patchable files".into(),
        });
    }

    let mut work_cfg = cfg.clone();
    let mut actions = Vec::new();
    let mut forms: BTreeMap<String, PendingForm> = BTreeMap::new();
    let mut templates: BTreeMap<String, PendingTemplate> = BTreeMap::new();
    let mut roles: BTreeMap<String, PendingRole> = BTreeMap::new();
    let mut seen_objects: HashSet<(MdKind, String)> = HashSet::new();
    let mut seen_uuids: HashSet<Guid> = HashSet::new();
    let mut seen_single_entries: HashSet<String> = HashSet::new();
    let mut remaining_files = Vec::new();

    let has_existing_uuid = |id: Guid| -> bool {
        cfg.index.objs.contains_key(&id)
            || cfg.index.names.contains_key(&id)
            || cfg.index.types.contains_key(&id)
            || has_entry(&id.to_string())
    };

    for (parts, abs_path) in files {
        let rel = parts.join("/");
        let segs: Vec<&str> = parts.iter().map(String::as_str).collect();
        if let [folder, file] = segs.as_slice()
            && file.ends_with(".xml")
            && let Some(kind) = kind_from_folder(folder)
            && is_supported_metadata_kind(kind)
        {
            let file_stem = file.trim_end_matches(".xml");
            let key = (kind, nfc(file_stem).to_lowercase());
            if !seen_objects.insert(key) {
                return Err(err_at(
                    &rel,
                    format!(
                        "duplicate metadata object patch file for {}.{file_stem}",
                        kind.as_str()
                    ),
                ));
            }
            let bytes = std::fs::read(&abs_path)?;
            let parsed = parse_object_xml(kind, &bytes, &abs_path)?;
            if !eq_1c(&parsed.name, file_stem) {
                return Err(err_at(
                    &rel,
                    format!(
                        "XML <Name> ({}) does not match file name {file_stem}",
                        parsed.name
                    ),
                ));
            }
            let existing = find_object(&work_cfg, kind, &parsed.name).cloned();
            let resolved = resolve_object(
                schema,
                parsed,
                existing.as_ref(),
                &has_existing_uuid,
                &mut seen_uuids,
            )?;
            register_in_working_cfg(schema, &mut work_cfg, &resolved);

            let object_path = format!("{}.{}", kind.as_str(), resolved.parsed.name);
            let entry_name = resolved.id.to_string();
            let mut added_children = Vec::new();
            let mut updated_children = Vec::new();
            collect_child_summaries(
                &resolved.children,
                "",
                &mut added_children,
                &mut updated_children,
            );

            if resolved.is_new {
                let class_uuid = schema
                    .kind(kind.as_str())
                    .and_then(|s| s.class.clone())
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!("missing platform class UUID for {}", kind.as_str()),
                        )
                    })?;
                let op = PatchOp::AddMetadataObject {
                    object_path,
                    object_kind: kind.as_str().into(),
                    object_id: resolved.id.to_string(),
                    entry_name: entry_name.clone(),
                    source_file: rel,
                    created_children: added_children,
                };
                actions.push(ResolvedAction::AddMetadataObject {
                    op,
                    class_uuid,
                    entry_name,
                    resolved: Box::new(resolved),
                });
            } else {
                let op = PatchOp::UpdateMetadataObject {
                    object_path,
                    object_kind: kind.as_str().into(),
                    object_id: resolved.id.to_string(),
                    entry_name: entry_name.clone(),
                    source_file: rel,
                    added_children,
                    updated_children,
                };
                actions.push(ResolvedAction::UpdateMetadataObject {
                    op,
                    entry_name,
                    resolved: Box::new(resolved),
                });
            }
            continue;
        }
        if let ["Roles", file] = segs.as_slice()
            && file.ends_with(".xml")
        {
            let role_name = file.trim_end_matches(".xml");
            let key = nfc(role_name).to_lowercase();
            let entry = roles.entry(key).or_insert_with(|| PendingRole {
                display_name: role_name.to_string(),
                ..Default::default()
            });
            if entry.xml_rel.is_some() {
                return Err(err_at(
                    &rel,
                    format!("duplicate role XML file for Role.{role_name}"),
                ));
            }
            entry.xml_rel = Some(rel);
            entry.xml_path = Some(abs_path);
            continue;
        }
        if let ["Roles", role_name, "Ext", "Rights.xml"] = segs.as_slice() {
            let key = nfc(role_name).to_lowercase();
            let entry = roles.entry(key).or_insert_with(|| PendingRole {
                display_name: (*role_name).to_string(),
                ..Default::default()
            });
            if entry.rights_rel.is_some() {
                return Err(err_at(
                    &rel,
                    format!("duplicate Rights.xml file for Role.{role_name}"),
                ));
            }
            entry.rights_rel = Some(rel);
            entry.rights_path = Some(abs_path);
            continue;
        }
        remaining_files.push((parts, abs_path));
    }

    for (_, pending) in roles {
        if let Some(existing) = find_object(&work_cfg, MdKind::Role, &pending.display_name).cloned()
        {
            if let (Some(xml_rel), Some(xml_path)) = (&pending.xml_rel, &pending.xml_path) {
                let bytes = std::fs::read(xml_path)?;
                let parsed = parse_role_xml_raw(&bytes, xml_path)?;
                if !eq_1c(&parsed.name, &existing.name) {
                    return Err(err_at(
                        xml_rel,
                        format!(
                            "role XML <Name> ({}) does not match existing Role.{}",
                            parsed.name, existing.name
                        ),
                    ));
                }
                if let Some(xml_id) = parsed.xml_id
                    && xml_id != existing.id
                {
                    return Err(err_at(
                        xml_rel,
                        format!(
                            "Role.{} already exists with UUID {}, cannot replace with {}",
                            existing.name, existing.id, xml_id
                        ),
                    ));
                }
                let entry_name = existing.id.to_string();
                let op = PatchOp::UpdateMetadataObject {
                    object_path: format!("Role.{}", existing.name),
                    object_kind: "Role".into(),
                    object_id: existing.id.to_string(),
                    entry_name: entry_name.clone(),
                    source_file: xml_rel.clone(),
                    added_children: Vec::new(),
                    updated_children: Vec::new(),
                };
                actions.push(ResolvedAction::UpdateRoleMetadata {
                    op,
                    entry_name,
                    role: RoleMetadata {
                        id: existing.id,
                        name: existing.name.clone(),
                        synonym: parsed.synonym,
                        comment: parsed.comment,
                    },
                });
            }
            if let (Some(rights_rel), Some(rights_path)) = (pending.rights_rel, pending.rights_path)
            {
                let entry_name = format!("{}.0", existing.id);
                let created = !has_entry(&entry_name);
                let op = PatchOp::UpdateRoleRights {
                    role_name: existing.name.clone(),
                    role_id: existing.id.to_string(),
                    entry_name: entry_name.clone(),
                    source_file: rights_rel,
                    created,
                };
                actions.push(ResolvedAction::UpdateRoleRights {
                    op,
                    entry_name,
                    source_path: rights_path,
                });
            }
        } else {
            let (Some(xml_rel), Some(xml_path)) = (pending.xml_rel, pending.xml_path) else {
                let rel = pending
                    .rights_rel
                    .unwrap_or_else(|| format!("Roles/{}/Ext/Rights.xml", pending.display_name));
                return Err(err_at(
                    &rel,
                    format!(
                        "Role.{} does not exist in base .cf; provide Roles/{}.xml to add a new role",
                        pending.display_name, pending.display_name
                    ),
                ));
            };
            let bytes = std::fs::read(&xml_path)?;
            let parsed = parse_role_xml_raw(&bytes, &xml_path)?;
            if !eq_1c(&parsed.name, &pending.display_name) {
                return Err(err_at(
                    &xml_rel,
                    format!(
                        "role XML <Name> ({}) does not match file name {}",
                        parsed.name, pending.display_name
                    ),
                ));
            }
            if find_object(&work_cfg, MdKind::Role, &parsed.name).is_some() {
                return Err(err_at(
                    &xml_rel,
                    format!("Role.{} already exists in base .cf", parsed.name),
                ));
            }
            let id = parsed.xml_id.unwrap_or_else(new_uuid_v4);
            if has_existing_uuid(id) || !seen_uuids.insert(id) {
                return Err(err_at(
                    &xml_rel,
                    format!("role UUID {id} already exists in base .cf or patch"),
                ));
            }
            let role = RoleMetadata {
                id,
                name: parsed.name,
                synonym: parsed.synonym,
                comment: parsed.comment,
            };
            let full = format!("Role.{}", role.name);
            work_cfg
                .index
                .objs
                .insert(role.id, (MdKind::Role, Some(role.name.clone())));
            work_cfg.index.names.insert(role.id, full);
            if !work_cfg.index.order.contains(&role.id) {
                work_cfg.index.order.push(role.id);
            }
            work_cfg.objects.push(MdObject {
                kind: MdKind::Role,
                id: role.id,
                name: role.name.clone(),
                synonym: Default::default(),
                comment: role.comment.clone(),
                generated_types: Vec::new(),
                this_node: None,
                props: Vec::new(),
                children: Vec::new(),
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
            let mut created_entries = vec![role.id.to_string()];
            if pending.rights_path.is_some() {
                created_entries.push(format!("{}.0", role.id));
            }
            let op = PatchOp::AddRole {
                role_name: role.name.clone(),
                role_id: role.id.to_string(),
                source_file: xml_rel,
                rights_file: pending.rights_rel,
                created_entries,
            };
            actions.push(ResolvedAction::AddRole {
                op,
                role,
                rights_path: pending.rights_path,
            });
        }
    }

    for (parts, abs_path) in remaining_files {
        let rel = parts.join("/");
        let segs: Vec<&str> = parts.iter().map(String::as_str).collect();

        match segs.as_slice() {
            ["Ext", file] => {
                let (suf, kind) = config_module_slot(file).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("unsupported configuration module file {file}"),
                    )
                })?;
                let entry_name = format!("{}.{suf}", cfg.header_id);
                if !seen_single_entries.insert(entry_name.clone()) {
                    return Err(err_at(
                        &rel,
                        format!("duplicate module patch file targeting entry {entry_name}"),
                    ));
                }
                let created = !has_entry(&entry_name);
                let op = PatchOp::UpdateModule {
                    object_path: format!("Configuration.{}", cfg.settings.name),
                    module_kind: module_kind_name(kind).into(),
                    entry_name: entry_name.clone(),
                    source_file: rel,
                    created,
                };
                actions.push(ResolvedAction::SeparateModule {
                    op,
                    entry_name,
                    source_path: abs_path,
                });
            }

            ["Roles", file] if file.ends_with(".xml") => {}
            ["Roles", _, "Ext", "Rights.xml"] => {}

            ["CommonForms", form_name, "Ext", "Form.xml"] => {
                let obj = find_object(cfg, MdKind::CommonForm, form_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("CommonForm.{form_name} not found in base .cf"),
                    )
                })?;
                let entry_name = format!("{}.0", obj.id);
                if !has_entry(&entry_name) {
                    return Err(err_at(
                        &rel,
                        format!("form entry {entry_name} not found in base .cf"),
                    ));
                }
                let object_path = format!("CommonForm.{}", obj.name);
                let slot = forms
                    .entry(entry_name.clone())
                    .or_insert_with(|| PendingForm {
                        object_path: object_path.clone(),
                        owner: object_path,
                        entry_name,
                        xml_rel: None,
                        xml_path: None,
                        module_rel: None,
                        module_path: None,
                        asset_rels: Vec::new(),
                        assets: Vec::new(),
                    });
                if slot.xml_rel.is_some() {
                    return Err(err_at(
                        &rel,
                        format!("duplicate Form.xml for {}", slot.object_path),
                    ));
                }
                slot.xml_rel = Some(rel);
                slot.xml_path = Some(abs_path);
            }

            ["CommonForms", form_name, "Ext", "Form", rest @ ..] if !rest.is_empty() => {
                let obj = find_object(cfg, MdKind::CommonForm, form_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("CommonForm.{form_name} not found in base .cf"),
                    )
                })?;
                let entry_name = format!("{}.0", obj.id);
                if !has_entry(&entry_name) {
                    return Err(err_at(
                        &rel,
                        format!("form entry {entry_name} not found in base .cf"),
                    ));
                }
                let object_path = format!("CommonForm.{}", obj.name);
                let slot = forms
                    .entry(entry_name.clone())
                    .or_insert_with(|| PendingForm {
                        object_path: object_path.clone(),
                        owner: object_path,
                        entry_name,
                        xml_rel: None,
                        xml_path: None,
                        module_rel: None,
                        module_path: None,
                        asset_rels: Vec::new(),
                        assets: Vec::new(),
                    });
                if rest == ["Module.bsl"] {
                    if slot.module_rel.is_some() {
                        return Err(err_at(
                            &rel,
                            format!("duplicate Form/Module.bsl for {}", slot.object_path),
                        ));
                    }
                    slot.module_rel = Some(rel);
                    slot.module_path = Some(abs_path);
                } else {
                    let asset_key = rest.join("/");
                    if slot
                        .assets
                        .iter()
                        .any(|(k, _)| nfc(k).to_lowercase() == nfc(&asset_key).to_lowercase())
                    {
                        return Err(err_at(
                            &rel,
                            format!("duplicate form asset {asset_key} for {}", slot.object_path),
                        ));
                    }
                    slot.asset_rels.push(rel);
                    slot.assets.push((asset_key, abs_path));
                }
            }

            ["CommonTemplates", tmpl_name, "Ext", rest @ ..] if !rest.is_empty() => {
                let obj = find_object(cfg, MdKind::CommonTemplate, tmpl_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("CommonTemplate.{tmpl_name} not found in base .cf"),
                    )
                })?;
                let template_type =
                    obj.template.as_ref().and_then(|t| t.kind).ok_or_else(|| {
                        err_at(
                            &rel,
                            format!("CommonTemplate.{} has unknown TemplateType", obj.name),
                        )
                    })?;
                let entry_name = format!("{}.0", obj.id);
                let created = !has_entry(&entry_name);
                let sub_rel = rest.join("/");
                let slot = templates
                    .entry(entry_name.clone())
                    .or_insert_with(|| PendingTemplate {
                        object_path: format!("CommonTemplate.{}", obj.name),
                        entry_name,
                        template_type,
                        created,
                        rel_sources: Vec::new(),
                        files: Vec::new(),
                    });
                if slot
                    .files
                    .iter()
                    .any(|(k, _)| nfc(k).to_lowercase() == nfc(&sub_rel).to_lowercase())
                {
                    return Err(err_at(
                        &rel,
                        format!("duplicate template file {sub_rel} for {}", slot.object_path),
                    ));
                }
                slot.rel_sources.push(rel);
                slot.files.push((sub_rel, abs_path));
            }

            [folder, obj_name, "Ext", file] if file.ends_with(".bsl") => {
                let kind = kind_from_folder(folder)
                    .ok_or_else(|| err_at(&rel, format!("unknown metadata folder {folder}")))?;
                let obj = find_object(&work_cfg, kind, obj_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("{}.{obj_name} not found in base .cf", kind.as_str()),
                    )
                })?;
                let mod_kind = object_module_kind(file)
                    .ok_or_else(|| err_at(&rel, format!("unsupported module file {file}")))?;
                let (suf, _) = schema
                    .modules(kind.as_str())
                    .iter()
                    .find(|(_, f)| *f == *file)
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!("{} does not have module slot {file}", kind.as_str()),
                        )
                    })?;
                let entry_name = format!("{}.{suf}", obj.id);
                if !seen_single_entries.insert(entry_name.clone()) {
                    return Err(err_at(
                        &rel,
                        format!("duplicate module patch file targeting entry {entry_name}"),
                    ));
                }
                let created = !has_entry(&entry_name);
                let op = PatchOp::UpdateModule {
                    object_path: format!("{}.{}", kind.as_str(), obj.name),
                    module_kind: module_kind_name(mod_kind).into(),
                    entry_name: entry_name.clone(),
                    source_file: rel,
                    created,
                };
                actions.push(ResolvedAction::SeparateModule {
                    op,
                    entry_name,
                    source_path: abs_path,
                });
            }

            [folder, obj_name, "Forms", form_name, "Ext", "Form.xml"] => {
                let kind = kind_from_folder(folder)
                    .ok_or_else(|| err_at(&rel, format!("unknown metadata folder {folder}")))?;
                let obj = find_object(cfg, kind, obj_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("{}.{obj_name} not found in base .cf", kind.as_str()),
                    )
                })?;
                let form: &SubObject = obj
                    .forms
                    .iter()
                    .find(|f| eq_1c(&f.name, form_name))
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!(
                                "{}.{}.Form.{form_name} not found in base .cf",
                                kind.as_str(),
                                obj.name
                            ),
                        )
                    })?;
                let entry_name = format!("{}.0", form.id);
                if !has_entry(&entry_name) {
                    return Err(err_at(
                        &rel,
                        format!("form entry {entry_name} not found in base .cf"),
                    ));
                }
                let owner = format!("{}.{}", kind.as_str(), obj.name);
                let object_path = format!("{owner}.Form.{}", form.name);
                let slot = forms
                    .entry(entry_name.clone())
                    .or_insert_with(|| PendingForm {
                        object_path,
                        owner,
                        entry_name,
                        xml_rel: None,
                        xml_path: None,
                        module_rel: None,
                        module_path: None,
                        asset_rels: Vec::new(),
                        assets: Vec::new(),
                    });
                if slot.xml_rel.is_some() {
                    return Err(err_at(
                        &rel,
                        format!("duplicate Form.xml for {}", slot.object_path),
                    ));
                }
                slot.xml_rel = Some(rel);
                slot.xml_path = Some(abs_path);
            }

            [
                folder,
                obj_name,
                "Forms",
                form_name,
                "Ext",
                "Form",
                rest @ ..,
            ] if !rest.is_empty() => {
                let kind = kind_from_folder(folder)
                    .ok_or_else(|| err_at(&rel, format!("unknown metadata folder {folder}")))?;
                let obj = find_object(cfg, kind, obj_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("{}.{obj_name} not found in base .cf", kind.as_str()),
                    )
                })?;
                let form: &SubObject = obj
                    .forms
                    .iter()
                    .find(|f| eq_1c(&f.name, form_name))
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!(
                                "{}.{}.Form.{form_name} not found in base .cf",
                                kind.as_str(),
                                obj.name
                            ),
                        )
                    })?;
                let entry_name = format!("{}.0", form.id);
                if !has_entry(&entry_name) {
                    return Err(err_at(
                        &rel,
                        format!("form entry {entry_name} not found in base .cf"),
                    ));
                }
                let owner = format!("{}.{}", kind.as_str(), obj.name);
                let object_path = format!("{owner}.Form.{}", form.name);
                let slot = forms
                    .entry(entry_name.clone())
                    .or_insert_with(|| PendingForm {
                        object_path,
                        owner,
                        entry_name,
                        xml_rel: None,
                        xml_path: None,
                        module_rel: None,
                        module_path: None,
                        asset_rels: Vec::new(),
                        assets: Vec::new(),
                    });
                if rest == ["Module.bsl"] {
                    if slot.module_rel.is_some() {
                        return Err(err_at(
                            &rel,
                            format!("duplicate Form/Module.bsl for {}", slot.object_path),
                        ));
                    }
                    slot.module_rel = Some(rel);
                    slot.module_path = Some(abs_path);
                } else {
                    let asset_key = rest.join("/");
                    if slot
                        .assets
                        .iter()
                        .any(|(k, _)| nfc(k).to_lowercase() == nfc(&asset_key).to_lowercase())
                    {
                        return Err(err_at(
                            &rel,
                            format!("duplicate form asset {asset_key} for {}", slot.object_path),
                        ));
                    }
                    slot.asset_rels.push(rel);
                    slot.assets.push((asset_key, abs_path));
                }
            }

            [
                folder,
                obj_name,
                "Commands",
                cmd_name,
                "Ext",
                "CommandModule.bsl",
            ] => {
                let kind = kind_from_folder(folder)
                    .ok_or_else(|| err_at(&rel, format!("unknown metadata folder {folder}")))?;
                let obj = find_object(cfg, kind, obj_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("{}.{obj_name} not found in base .cf", kind.as_str()),
                    )
                })?;
                let cmd = obj
                    .children
                    .iter()
                    .find(|c| c.tag == ChildTag::Command && eq_1c(&c.name, cmd_name))
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!(
                                "{}.{}.Command.{cmd_name} not found in base .cf",
                                kind.as_str(),
                                obj.name
                            ),
                        )
                    })?;
                let entry_name = format!("{}.2", cmd.id);
                if !seen_single_entries.insert(entry_name.clone()) {
                    return Err(err_at(
                        &rel,
                        format!("duplicate module patch file targeting entry {entry_name}"),
                    ));
                }
                let created = !has_entry(&entry_name);
                let op = PatchOp::UpdateModule {
                    object_path: format!("{}.{}.Command.{}", kind.as_str(), obj.name, cmd.name),
                    module_kind: "CommandModule".into(),
                    entry_name: entry_name.clone(),
                    source_file: rel,
                    created,
                };
                actions.push(ResolvedAction::SeparateModule {
                    op,
                    entry_name,
                    source_path: abs_path,
                });
            }

            [
                "CalculationRegisters",
                obj_name,
                "Recalculations",
                recalc_name,
                "Ext",
                "RecordSetModule.bsl",
            ] => {
                let obj =
                    find_object(cfg, MdKind::CalculationRegister, obj_name).ok_or_else(|| {
                        err_at(
                            &rel,
                            format!("CalculationRegister.{obj_name} not found in base .cf"),
                        )
                    })?;
                let recalc = obj
                    .recalculations
                    .iter()
                    .find(|r| eq_1c(&r.name, recalc_name))
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!(
                                "CalculationRegister.{}.Recalculation.{recalc_name} not found in base .cf",
                                obj.name
                            ),
                        )
                    })?;
                let entry_name = format!("{}.0", recalc.id);
                if !seen_single_entries.insert(entry_name.clone()) {
                    return Err(err_at(
                        &rel,
                        format!("duplicate module patch file targeting entry {entry_name}"),
                    ));
                }
                let created = !has_entry(&entry_name);
                let op = PatchOp::UpdateModule {
                    object_path: format!(
                        "CalculationRegister.{}.Recalculation.{}",
                        obj.name, recalc.name
                    ),
                    module_kind: "RecordSetModule".into(),
                    entry_name: entry_name.clone(),
                    source_file: rel,
                    created,
                };
                actions.push(ResolvedAction::SeparateModule {
                    op,
                    entry_name,
                    source_path: abs_path,
                });
            }

            [folder, obj_name, "Templates", tmpl_name, "Ext", rest @ ..] if !rest.is_empty() => {
                let kind = kind_from_folder(folder)
                    .ok_or_else(|| err_at(&rel, format!("unknown metadata folder {folder}")))?;
                let obj = find_object(cfg, kind, obj_name).ok_or_else(|| {
                    err_at(
                        &rel,
                        format!("{}.{obj_name} not found in base .cf", kind.as_str()),
                    )
                })?;
                let tmpl = obj
                    .templates
                    .iter()
                    .find(|t| eq_1c(&t.name, tmpl_name))
                    .ok_or_else(|| {
                        err_at(
                            &rel,
                            format!(
                                "{}.{}.Template.{tmpl_name} not found in base .cf",
                                kind.as_str(),
                                obj.name
                            ),
                        )
                    })?;
                let template_type =
                    tmpl.template.as_ref().and_then(|t| t.kind).ok_or_else(|| {
                        err_at(
                            &rel,
                            format!(
                                "{}.{}.Template.{} has unknown TemplateType",
                                kind.as_str(),
                                obj.name,
                                tmpl.name
                            ),
                        )
                    })?;
                let entry_name = format!("{}.0", tmpl.id);
                let created = !has_entry(&entry_name);
                let sub_rel = rest.join("/");
                let slot = templates
                    .entry(entry_name.clone())
                    .or_insert_with(|| PendingTemplate {
                        object_path: format!(
                            "{}.{}.Template.{}",
                            kind.as_str(),
                            obj.name,
                            tmpl.name
                        ),
                        entry_name,
                        template_type,
                        created,
                        rel_sources: Vec::new(),
                        files: Vec::new(),
                    });
                if slot
                    .files
                    .iter()
                    .any(|(k, _)| nfc(k).to_lowercase() == nfc(&sub_rel).to_lowercase())
                {
                    return Err(err_at(
                        &rel,
                        format!("duplicate template file {sub_rel} for {}", slot.object_path),
                    ));
                }
                slot.rel_sources.push(rel);
                slot.files.push((sub_rel, abs_path));
            }

            [folder @ ("CommonForms" | "CommonTemplates"), file] if file.ends_with(".xml") => {
                let obj_name = file.trim_end_matches(".xml");
                let kind = if *folder == "CommonForms" {
                    MdKind::CommonForm
                } else {
                    MdKind::CommonTemplate
                };
                if find_object(&work_cfg, kind, obj_name).is_none() {
                    return Err(err_at(
                        &rel,
                        format!("{}.{obj_name} not found in base .cf", kind.as_str()),
                    ));
                }
            }

            [
                folder,
                obj_name,
                sub_folder @ ("Forms" | "Templates" | "Commands" | "Recalculations"),
                file,
            ] if file.ends_with(".xml") => {
                let sub_name = file.trim_end_matches(".xml");
                let known = kind_from_folder(folder)
                    .and_then(|kind| find_object(&work_cfg, kind, obj_name))
                    .is_some_and(|obj| match *sub_folder {
                        "Forms" => obj.forms.iter().any(|f| eq_1c(&f.name, sub_name)),
                        "Templates" => obj.templates.iter().any(|t| eq_1c(&t.name, sub_name)),
                        "Commands" => obj
                            .children
                            .iter()
                            .any(|c| c.tag == ChildTag::Command && eq_1c(&c.name, sub_name)),
                        "Recalculations" => {
                            obj.recalculations.iter().any(|r| eq_1c(&r.name, sub_name))
                        }
                        _ => false,
                    });
                if !known {
                    return Err(err_at(
                        &rel,
                        "unsupported or unrecognized patch file path (supported: modules, managed forms, templates, roles, and metadata XML)",
                    ));
                }
            }

            _ => {
                return Err(err_at(
                    &rel,
                    "unsupported or unrecognized patch file path (supported: modules, managed forms, templates, roles, and metadata XML)",
                ));
            }
        }
    }

    for (_, form) in forms {
        if let (Some(xml_rel), Some(xml_path)) = (form.xml_rel, form.xml_path) {
            let op = PatchOp::UpdateForm {
                object_path: form.object_path.clone(),
                entry_name: form.entry_name.clone(),
                source_file: xml_rel,
                module_file: form.module_rel,
                asset_files: form.asset_rels,
            };
            actions.push(ResolvedAction::FormDefinition {
                op,
                object_path: form.object_path,
                owner: form.owner,
                entry_name: form.entry_name,
                xml_path,
                module_path: form.module_path,
                assets: form.assets,
            });
        } else if let (Some(mod_rel), Some(mod_path)) = (form.module_rel, form.module_path) {
            if let Some(first_asset) = form.asset_rels.first() {
                return Err(err_at(
                    first_asset,
                    "form assets under Ext/Form/ require Ext/Form.xml",
                ));
            }
            let op = PatchOp::UpdateModule {
                object_path: form.object_path,
                module_kind: "FormModule".into(),
                entry_name: form.entry_name.clone(),
                source_file: mod_rel,
                created: false,
            };
            actions.push(ResolvedAction::FormModule {
                op,
                entry_name: form.entry_name,
                source_path: mod_path,
            });
        } else if let Some(first_asset) = form.asset_rels.first() {
            return Err(err_at(
                first_asset,
                "form assets under Ext/Form/ require Ext/Form.xml",
            ));
        }
    }

    for (_, tmpl) in templates {
        let op = PatchOp::UpdateTemplate {
            object_path: tmpl.object_path.clone(),
            template_type: tmpl.template_type.name().into(),
            entry_name: tmpl.entry_name.clone(),
            source_files: tmpl.rel_sources,
            created: tmpl.created,
        };
        actions.push(ResolvedAction::Template {
            op,
            object_path: tmpl.object_path,
            entry_name: tmpl.entry_name,
            template_type: tmpl.template_type,
            files: tmpl.files,
        });
    }

    let plan = PatchPlan {
        ops: actions.iter().map(|a| a.op().clone()).collect(),
    };
    Ok((work_cfg, actions, plan))
}
