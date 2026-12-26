mod form_encode;
mod metadata_encode;
mod module_encode;
pub mod overlay;
pub mod rights_encode;
pub mod role;
mod scanner;
mod template_encode;

use std::path::Path;

use brace::Guid;
use serde::Serialize;
use v8cont::V8Time;

pub use metadata_encode::is_supported_metadata_kind;
pub(crate) use metadata_encode::{fill_generated_types, object_skeleton};
pub use overlay::{AppliedCf, Overlay, OverlayStats, new_uuid_v4};
pub use rights_encode::encode_rights_brace;
pub use role::{
    ROLE_CLASS_UUID, RoleMetadata, encode_role_metadata, insert_object_into_cfg,
    insert_role_into_cfg, parse_role_xml,
};

use crate::{
    CfFile, Configuration, ConfigurationExt, EntrySource, Error, LoadOptions, MdKind, Result,
};
use scanner::ResolvedAction;

#[derive(Debug, Clone)]
pub struct PatchOptions {
    pub now: Option<V8Time>,
    pub verify: bool,
}

impl Default for PatchOptions {
    fn default() -> Self {
        Self {
            now: None,
            verify: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PatchOp {
    UpdateModule {
        object_path: String,
        module_kind: String,
        entry_name: String,
        source_file: String,
        created: bool,
    },
    UpdateForm {
        object_path: String,
        entry_name: String,
        source_file: String,
        module_file: Option<String>,
        asset_files: Vec<String>,
    },
    UpdateTemplate {
        object_path: String,
        template_type: String,
        entry_name: String,
        source_files: Vec<String>,
        created: bool,
    },
    UpdateRoleRights {
        role_name: String,
        role_id: String,
        entry_name: String,
        source_file: String,
        created: bool,
    },
    AddRole {
        role_name: String,
        role_id: String,
        source_file: String,
        rights_file: Option<String>,
        created_entries: Vec<String>,
    },
    UpdateMetadataObject {
        object_path: String,
        object_kind: String,
        object_id: String,
        entry_name: String,
        source_file: String,
        added_children: Vec<String>,
        updated_children: Vec<String>,
    },
    AddMetadataObject {
        object_path: String,
        object_kind: String,
        object_id: String,
        entry_name: String,
        source_file: String,
        created_children: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PatchPlan {
    pub ops: Vec<PatchOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PatchReport {
    pub operations: Vec<PatchOp>,
    pub modified_entries: usize,
    pub added_entries: usize,
    pub untouched_entries: usize,
    pub versions_updated: usize,
    pub verified: bool,
}

pub fn plan_patch(base_cf: &Path, patch_dir: &Path) -> Result<PatchPlan> {
    let cf = CfFile::open(base_cf)?;
    let applied = AppliedCf::open(&cf)?;
    let cfg = Configuration::load(&applied, &LoadOptions::default())?;
    let (_, _, plan) = scanner::scan_patch_dir(&cfg, &|name| applied.contains(name), patch_dir)?;
    Ok(plan)
}

pub fn apply_patch(
    base_cf: &Path,
    patch_dir: &Path,
    output_cf: &Path,
    opts: &PatchOptions,
) -> Result<PatchReport> {
    if std::fs::symlink_metadata(output_cf).is_ok() {
        return Err(Error::Build {
            object: output_cf.display().to_string(),
            path: "output".into(),
            what: "output file already exists".into(),
        });
    }

    let now = opts.now.unwrap_or_else(V8Time::now);
    let schema = mdschema::schema()?;
    let cf = CfFile::open(base_cf)?;
    let applied = AppliedCf::open(&cf)?;
    let cfg = Configuration::load(&applied, &LoadOptions::default())?;
    let mut overlay = Overlay::from_applied(applied);
    let (work_cfg, actions, plan) =
        scanner::scan_patch_dir(&cfg, &|name| overlay.contains(name), patch_dir)?;

    let cfg_entry_name = cfg.id.to_string();

    for action in &actions {
        match action {
            ResolvedAction::UpdateMetadataObject {
                entry_name,
                resolved,
                ..
            } => {
                let base_stored = overlay
                    .stored(entry_name)?
                    .ok_or_else(|| Error::MissingEntry(entry_name.clone()))?;
                let brace_bytes = metadata_encode::encode_or_patch_object(
                    schema,
                    &work_cfg,
                    resolved,
                    Some(&base_stored),
                )?;
                overlay.set_inflated(entry_name.clone(), &brace_bytes)?;
            }
            ResolvedAction::AddMetadataObject {
                class_uuid,
                entry_name,
                resolved,
                ..
            } => {
                let cfg_stored = overlay
                    .stored(&cfg_entry_name)?
                    .ok_or_else(|| Error::MissingEntry(cfg_entry_name.clone()))?;
                let new_cfg_stored = role::insert_object_into_cfg(
                    &cfg_entry_name,
                    &cfg_stored,
                    class_uuid,
                    resolved.id,
                )?;
                overlay.set_stored(cfg_entry_name.clone(), new_cfg_stored);

                let brace_bytes =
                    metadata_encode::encode_or_patch_object(schema, &work_cfg, resolved, None)?;
                overlay.set_inflated(entry_name.clone(), &brace_bytes)?;
            }
            ResolvedAction::SeparateModule {
                entry_name,
                source_path,
                ..
            } => {
                let bsl = std::fs::read(source_path)?;
                let base_stored = overlay.stored(entry_name)?;
                let encoded = module_encode::encode_separate_module(
                    entry_name,
                    base_stored.as_deref(),
                    &bsl,
                    now,
                )?;
                overlay.set_stored(entry_name.clone(), encoded);
            }
            ResolvedAction::FormModule {
                entry_name,
                source_path,
                ..
            } => {
                let bsl = std::fs::read(source_path)?;
                let base_stored = overlay
                    .stored(entry_name)?
                    .ok_or_else(|| Error::MissingEntry(entry_name.clone()))?;
                let encoded =
                    module_encode::encode_form_module(entry_name, &base_stored, &bsl, now)?;
                overlay.set_stored(entry_name.clone(), encoded);
            }
            ResolvedAction::FormDefinition {
                object_path,
                owner,
                entry_name,
                xml_path,
                module_path,
                assets,
                ..
            } => {
                let form_xml = std::fs::read(xml_path)?;
                let module_bsl = match module_path {
                    Some(p) => Some(std::fs::read(p)?),
                    None => None,
                };
                let mut loaded_assets = Vec::with_capacity(assets.len());
                for (rel_under_form, abs) in assets {
                    loaded_assets.push((rel_under_form.clone(), std::fs::read(abs)?));
                }
                let base_stored = overlay
                    .stored(entry_name)?
                    .ok_or_else(|| Error::MissingEntry(entry_name.clone()))?;
                let encoded = form_encode::encode_managed_form(
                    &work_cfg,
                    &form_encode::FormEncodeInput {
                        object_path,
                        entry_name,
                        owner,
                        form_xml: &form_xml,
                        module_bsl: module_bsl.as_deref(),
                        base_stored: &base_stored,
                        assets: &loaded_assets,
                    },
                )?;
                overlay.set_stored(entry_name.clone(), encoded);
            }
            ResolvedAction::Template {
                object_path,
                entry_name,
                template_type,
                files,
                ..
            } => {
                let mut loaded = Vec::with_capacity(files.len());
                for (rel_under_ext, abs) in files {
                    loaded.push((rel_under_ext.clone(), std::fs::read(abs)?));
                }
                let encoded = template_encode::encode_template(
                    &work_cfg,
                    object_path,
                    entry_name,
                    *template_type,
                    &loaded,
                )?;
                overlay.set_stored(entry_name.clone(), encoded);
            }
            ResolvedAction::UpdateRoleMetadata {
                entry_name, role, ..
            } => {
                let base_stored = overlay
                    .stored(entry_name)?
                    .ok_or_else(|| Error::MissingEntry(entry_name.clone()))?;
                let updated = role::patch_role_metadata(entry_name, &base_stored, role)?;
                overlay.set_stored(entry_name.clone(), updated);
            }
            ResolvedAction::UpdateRoleRights {
                entry_name,
                source_path,
                ..
            } => {
                let xml_bytes = std::fs::read(source_path)?;
                let rights =
                    mdconf_core::xml_in::parse_rights_xml(&work_cfg, &xml_bytes, source_path)?;
                let brace_bytes = rights_encode::encode_rights_brace(&work_cfg, &rights)?;
                overlay.set_inflated(entry_name.clone(), &brace_bytes)?;
            }
            ResolvedAction::AddRole {
                role, rights_path, ..
            } => {
                let cfg_stored = overlay
                    .stored(&cfg_entry_name)?
                    .ok_or_else(|| Error::MissingEntry(cfg_entry_name.clone()))?;
                let new_cfg_stored =
                    role::insert_role_into_cfg(&cfg_entry_name, &cfg_stored, role.id)?;
                overlay.set_stored(cfg_entry_name.clone(), new_cfg_stored);

                let role_brace = role::encode_role_metadata(role);
                overlay.set_inflated(role.id.to_string(), &role_brace)?;

                if let Some(rp) = rights_path {
                    let xml_bytes = std::fs::read(rp)?;
                    let rights = mdconf_core::xml_in::parse_rights_xml(&work_cfg, &xml_bytes, rp)?;
                    let brace_bytes = rights_encode::encode_rights_brace(&work_cfg, &rights)?;
                    overlay.set_inflated(format!("{}.0", role.id), &brace_bytes)?;
                }
            }
        }
    }

    let versions_updated = overlay.update_versions()?;
    let stats = overlay.write_verified(output_cf, now, versions_updated, |tmp_path| {
        if opts.verify {
            verify_roundtrip(tmp_path, &plan.ops)?;
        }
        Ok(())
    })?;

    Ok(PatchReport {
        operations: plan.ops,
        modified_entries: stats.modified_entries,
        added_entries: stats.added_entries,
        untouched_entries: stats.untouched_entries,
        versions_updated: stats.versions_updated,
        verified: opts.verify,
    })
}

fn verify_roundtrip(output_cf: &Path, ops: &[PatchOp]) -> Result<()> {
    let cf = CfFile::open(output_cf)?;
    let cfg = Configuration::load(&cf, &LoadOptions::default())?;

    for op in ops {
        match op {
            PatchOp::UpdateModule {
                object_path,
                module_kind,
                entry_name,
                ..
            } => {
                let stored = cf.stored(entry_name)?.ok_or_else(|| Error::Build {
                    object: object_path.clone(),
                    path: "verify".into(),
                    what: format!("patched module entry {entry_name} missing after write"),
                })?;
                if !has_decoded_module(&cfg, object_path, module_kind)
                    && !is_empty_module_entry(&stored)?
                {
                    return Err(Error::Build {
                        object: object_path.clone(),
                        path: "verify".into(),
                        what: format!(
                            "patched module {object_path}.{module_kind} did not decode cleanly on roundtrip"
                        ),
                    });
                }
            }
            PatchOp::UpdateForm {
                object_path,
                entry_name,
                ..
            } => {
                if cf.stored(entry_name)?.is_none() {
                    return Err(Error::Build {
                        object: object_path.clone(),
                        path: "verify".into(),
                        what: format!("patched form entry {entry_name} missing after write"),
                    });
                }
                if find_form(&cfg, object_path).is_none() {
                    return Err(Error::Build {
                        object: object_path.clone(),
                        path: "verify".into(),
                        what: "patched managed form did not decode cleanly on roundtrip".into(),
                    });
                }
            }
            PatchOp::UpdateTemplate {
                object_path,
                entry_name,
                ..
            } => {
                if cf.stored(entry_name)?.is_none() {
                    return Err(Error::Build {
                        object: object_path.clone(),
                        path: "verify".into(),
                        what: format!("patched template entry {entry_name} missing after write"),
                    });
                }
                let found = find_template_files(&cfg, object_path);
                if found.is_none_or(<[(String, Vec<u8>)]>::is_empty) {
                    return Err(Error::Build {
                        object: object_path.clone(),
                        path: "verify".into(),
                        what: "patched template did not decode cleanly on roundtrip".into(),
                    });
                }
            }
            PatchOp::UpdateRoleRights {
                role_name, role_id, ..
            } => {
                let id = Guid::parse(role_id).ok_or_else(|| Error::Build {
                    object: role_name.clone(),
                    path: "verify".into(),
                    what: "invalid role id".into(),
                })?;
                let role_obj = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == MdKind::Role && o.id == id)
                    .ok_or_else(|| Error::Build {
                        object: role_name.clone(),
                        path: "verify".into(),
                        what: "role missing after roundtrip".into(),
                    })?;
                if role_obj.rights().is_none() {
                    return Err(Error::Build {
                        object: role_name.clone(),
                        path: "verify".into(),
                        what: "patched role rights did not decode cleanly on roundtrip".into(),
                    });
                }
            }
            PatchOp::AddRole {
                role_name,
                role_id,
                rights_file,
                ..
            } => {
                let id = Guid::parse(role_id).ok_or_else(|| Error::Build {
                    object: role_name.clone(),
                    path: "verify".into(),
                    what: "invalid role id".into(),
                })?;
                let role_obj = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == MdKind::Role && o.id == id)
                    .ok_or_else(|| Error::Build {
                        object: role_name.clone(),
                        path: "verify".into(),
                        what: "added role missing after roundtrip".into(),
                    })?;
                if role_obj.name != *role_name {
                    return Err(Error::Build {
                        object: role_name.clone(),
                        path: "verify".into(),
                        what: format!(
                            "added role name mismatch after roundtrip: got {}",
                            role_obj.name
                        ),
                    });
                }
                if rights_file.is_some() && role_obj.rights().is_none() {
                    return Err(Error::Build {
                        object: role_name.clone(),
                        path: "verify".into(),
                        what: "added role rights did not decode cleanly on roundtrip".into(),
                    });
                }
            }
            PatchOp::UpdateMetadataObject {
                object_path,
                object_kind,
                object_id,
                added_children,
                ..
            }
            | PatchOp::AddMetadataObject {
                object_path,
                object_kind,
                object_id,
                created_children: added_children,
                ..
            } => {
                let id = Guid::parse(object_id).ok_or_else(|| Error::Build {
                    object: object_path.clone(),
                    path: "verify".into(),
                    what: "invalid object id".into(),
                })?;
                let kind = MdKind::from_name(object_kind).ok_or_else(|| Error::Build {
                    object: object_path.clone(),
                    path: "verify".into(),
                    what: format!("unknown object kind {object_kind}"),
                })?;
                let obj = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == kind && o.id == id)
                    .ok_or_else(|| Error::Build {
                        object: object_path.clone(),
                        path: "verify".into(),
                        what: "patched metadata object missing after roundtrip".into(),
                    })?;
                for child_path in added_children {
                    if !has_child_path(obj, child_path) {
                        return Err(Error::Build {
                            object: object_path.clone(),
                            path: "verify".into(),
                            what: format!(
                                "child {child_path} missing after roundtrip on {object_path}"
                            ),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

fn has_child_path(obj: &crate::MdObject, child_path: &str) -> bool {
    let parts: Vec<&str> = child_path.split('.').collect();
    match parts.as_slice() {
        [tag, name] => obj
            .children
            .iter()
            .any(|c| format!("{:?}", c.tag) == *tag && c.name == *name),
        [ts_tag, ts_name, attr_tag, attr_name] => obj.children.iter().any(|c| {
            format!("{:?}", c.tag) == *ts_tag
                && c.name == *ts_name
                && c.children
                    .iter()
                    .any(|sub| format!("{:?}", sub.tag) == *attr_tag && sub.name == *attr_name)
        }),
        _ => true,
    }
}

fn is_empty_module_entry(stored: &[u8]) -> Result<bool> {
    use crate::EntryData;
    let decoded = crate::entries::decode_stored(stored)?;
    Ok(match decoded {
        EntryData::Nested(items) => {
            if let Some((_, text)) = items.iter().find(|(n, _)| n == "text") {
                text.len() <= 3
            } else if items.iter().any(|(n, _)| n == "form") {
                items
                    .iter()
                    .find(|(n, _)| n == "module")
                    .is_some_and(|(_, m)| m.len() <= 3)
            } else {
                false
            }
        }
        EntryData::Brace(doc) => {
            matches!(doc.root.get(&[2]), Some(brace::Node::Str(s)) if s.is_empty())
        }
        EntryData::Bytes(raw) => raw.len() <= 3,
        _ => false,
    })
}

fn has_decoded_module(cfg: &Configuration, object_path: &str, module_kind: &str) -> bool {
    let want_kind = match module_kind {
        "Module" => crate::ModuleKind::Module,
        "ObjectModule" => crate::ModuleKind::ObjectModule,
        "ManagerModule" => crate::ModuleKind::ManagerModule,
        "RecordSetModule" => crate::ModuleKind::RecordSetModule,
        "ValueManagerModule" => crate::ModuleKind::ValueManagerModule,
        "CommandModule" => crate::ModuleKind::CommandModule,
        "FormModule" => crate::ModuleKind::FormModule,
        "OrdinaryApplicationModule" => crate::ModuleKind::OrdinaryApplicationModule,
        "ExternalConnectionModule" => crate::ModuleKind::ExternalConnectionModule,
        "ManagedApplicationModule" => crate::ModuleKind::ManagedApplicationModule,
        "SessionModule" => crate::ModuleKind::SessionModule,
        _ => return false,
    };
    let parts: Vec<&str> = object_path.split('.').collect();
    match parts.as_slice() {
        ["Configuration", _] => cfg.modules.iter().any(|m| m.kind == want_kind),
        ["CommonForm", name] => cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && o.name == *name)
            .is_some_and(|o| o.modules.iter().any(|m| m.kind == want_kind) || o.form.is_some()),
        [kind_str, obj_name] => MdKind::from_name(kind_str).is_some_and(|kind| {
            cfg.objects
                .iter()
                .find(|o| o.kind == kind && o.name == *obj_name)
                .is_some_and(|o| o.modules.iter().any(|m| m.kind == want_kind))
        }),
        [kind_str, obj_name, "Form", form_name] => {
            MdKind::from_name(kind_str).is_some_and(|kind| {
                cfg.objects
                    .iter()
                    .find(|o| o.kind == kind && o.name == *obj_name)
                    .and_then(|o| o.forms.iter().find(|f| f.name == *form_name))
                    .is_some_and(|f| f.module.is_some() || f.form.is_some())
            })
        }
        [kind_str, obj_name, "Command", cmd_name] => {
            MdKind::from_name(kind_str).is_some_and(|kind| {
                cfg.objects
                    .iter()
                    .find(|o| o.kind == kind && o.name == *obj_name)
                    .and_then(|o| {
                        o.children
                            .iter()
                            .find(|c| c.tag == crate::ChildTag::Command && c.name == *cmd_name)
                    })
                    .is_some_and(|c| c.module.is_some())
            })
        }
        [kind_str, obj_name, "Recalculation", recalc_name] => MdKind::from_name(kind_str)
            .is_some_and(|kind| {
                cfg.objects
                    .iter()
                    .find(|o| o.kind == kind && o.name == *obj_name)
                    .and_then(|o| o.recalculations.iter().find(|r| r.name == *recalc_name))
                    .is_some_and(|r| r.module.is_some())
            }),
        _ => false,
    }
}

fn find_form<'a>(cfg: &'a Configuration, object_path: &str) -> Option<&'a md_model::forms::Form> {
    let parts: Vec<&str> = object_path.split('.').collect();
    match parts.as_slice() {
        ["CommonForm", name] => cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && o.name == *name)
            .and_then(|o| o.form.as_ref()),
        [kind_str, obj_name, "Form", form_name] => {
            let kind = MdKind::from_name(kind_str)?;
            cfg.objects
                .iter()
                .find(|o| o.kind == kind && o.name == *obj_name)
                .and_then(|o| o.forms.iter().find(|f| f.name == *form_name))
                .and_then(|f| f.form.as_ref())
        }
        _ => None,
    }
}

fn find_template_files<'a>(
    cfg: &'a Configuration,
    object_path: &str,
) -> Option<&'a [(String, Vec<u8>)]> {
    let parts: Vec<&str> = object_path.split('.').collect();
    match parts.as_slice() {
        ["CommonTemplate", name] => cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonTemplate && o.name == *name)
            .and_then(|o| o.template.as_ref())
            .map(|t| t.files.as_slice()),
        [kind_str, obj_name, "Template", tmpl_name] => {
            let kind = MdKind::from_name(kind_str)?;
            cfg.objects
                .iter()
                .find(|o| o.kind == kind && o.name == *obj_name)
                .and_then(|o| o.templates.iter().find(|t| t.name == *tmpl_name))
                .and_then(|t| t.template.as_ref())
                .map(|t| t.files.as_slice())
        }
        _ => None,
    }
}
