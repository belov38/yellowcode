mod encode;
mod xml_parse;

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use brace::Guid;
use serde::Serialize;
use v8cont::{Format as ContFormat, V8Time};

use crate::cf_patch::new_uuid_v4;
use crate::cf_patch::rights_encode::encode_rights_brace_with_adopted;
use crate::{CfWriter, Configuration, EntryMeta, EntrySink, Error, MdKind, Result};
pub(crate) use encode::part_index_for_kind;
use encode::{
    encode_configinfo_entry, encode_configuration_entry, encode_module_stored, encode_object_entry,
};
use xml_parse::{Belonging, ExtensionObjectSpec, eq_1c, parse_extension_dir};

#[derive(Debug, Clone, Default)]
pub struct CfeBuildOptions {
    pub now: Option<V8Time>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CfeBuildReport {
    pub extension_name: String,
    pub name_prefix: String,
    pub purpose: String,
    pub root_id: String,
    pub objects: usize,
    pub modules: usize,
    pub entries: usize,
}

fn deflate_entry(name: &str, inflated: &[u8]) -> Result<Vec<u8>> {
    zraw::deflate(inflated, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: name.into(),
        source,
    })
}

pub fn build_cfe(
    xml_dir: &Path,
    output_cfe: &Path,
    opts: &CfeBuildOptions,
) -> Result<CfeBuildReport> {
    if std::fs::symlink_metadata(output_cfe).is_ok() {
        return Err(Error::Build {
            object: output_cfe.display().to_string(),
            path: "output".into(),
            what: "output file already exists".into(),
        });
    }

    let now = opts.now.unwrap_or_else(V8Time::now);
    let schema = mdschema::schema()?;
    let dump = parse_extension_dir(xml_dir)?;

    let default_lang_id = resolve_default_language(
        &dump.objects,
        dump.config.default_language.as_deref(),
        xml_dir,
    )?;

    let root_id = new_uuid_v4();
    let mut stored_entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();

    let cfg_bytes = encode_configuration_entry(
        root_id,
        &dump.config,
        default_lang_id,
        &dump.objects,
        schema,
    )?;
    let root_name = root_id.to_string();
    stored_entries.insert(root_name.clone(), deflate_entry(&root_name, &cfg_bytes)?);

    for obj in &dump.objects {
        let obj_bytes = encode_object_entry(obj, schema)?;
        let entry_name = obj.id.to_string();
        stored_entries.insert(entry_name.clone(), deflate_entry(&entry_name, &obj_bytes)?);
    }

    let mut module_count = 0usize;
    for (suf, mod_path) in &dump.config.config_modules {
        let bsl = std::fs::read(mod_path)?;
        let entry_name = format!("{}.{suf}", dump.config.header_id);
        let stored = encode_module_stored(&entry_name, &bsl, now)?;
        stored_entries.insert(entry_name, stored);
        module_count += 1;
    }
    for obj in &dump.objects {
        for (suf, mod_path) in &obj.modules {
            let bsl = std::fs::read(mod_path)?;
            let entry_name = format!("{}.{suf}", obj.id);
            let stored = encode_module_stored(&entry_name, &bsl, now)?;
            stored_entries.insert(entry_name, stored);
            module_count += 1;
        }
    }

    let has_rights = dump.objects.iter().any(|o| o.rights_xml.is_some());
    if has_rights {
        let mut cfg = Configuration {
            id: root_id,
            header_id: dump.config.header_id,
            ..Configuration::default()
        };
        cfg.settings.name = dump.config.name.clone();
        for obj in &dump.objects {
            cfg.index
                .objs
                .insert(obj.id, (obj.kind, Some(obj.name.clone())));
            cfg.index
                .names
                .insert(obj.id, format!("{}.{}", obj.kind.as_str(), obj.name));
            cfg.index.order.push(obj.id);
        }
        let adopted_ids: HashSet<Guid> = dump
            .objects
            .iter()
            .filter(|o| o.belonging == Belonging::Adopted)
            .map(|o| o.id)
            .collect();
        for obj in &dump.objects {
            if let Some(rp) = &obj.rights_xml {
                let xml_bytes = std::fs::read(rp)?;
                let rights = mdconf_core::xml_in::parse_rights_xml(&cfg, &xml_bytes, rp)?;
                let brace_bytes = encode_rights_brace_with_adopted(&cfg, &rights, &adopted_ids)?;
                let entry_name = format!("{}.0", obj.id);
                stored_entries.insert(
                    entry_name.clone(),
                    deflate_entry(&entry_name, &brace_bytes)?,
                );
            }
        }
    }

    let configinfo_bytes =
        encode_configinfo_entry(dump.config.ext_compatibility_mode, root_id, &stored_entries);
    let configinfo_stored = deflate_entry("configinfo", &configinfo_bytes)?;

    let total_entries = stored_entries.len() + 1;
    let mut writer = CfWriter::create(output_cfe, ContFormat::F15);
    writer.put(
        &EntryMeta {
            name: "configinfo".into(),
            ctime: now,
            mtime: now,
            attrs: 0,
        },
        &configinfo_stored,
    )?;
    for (name, stored) in &stored_entries {
        writer.put(
            &EntryMeta {
                name: name.clone(),
                ctime: now,
                mtime: now,
                attrs: 0,
            },
            stored,
        )?;
    }
    writer.finish_noclobber()?;

    Ok(CfeBuildReport {
        extension_name: dump.config.name,
        name_prefix: dump.config.name_prefix,
        purpose: dump.config.purpose.as_str().into(),
        root_id: root_name,
        objects: dump.objects.len(),
        modules: module_count,
        entries: total_entries,
    })
}

fn resolve_default_language(
    objects: &[ExtensionObjectSpec],
    default_lang_ref: Option<&str>,
    xml_dir: &Path,
) -> Result<Guid> {
    if let Some(raw) = default_lang_ref {
        let wanted = raw
            .strip_prefix("Language.")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::Build {
                object: xml_dir.display().to_string(),
                path: "DefaultLanguage".into(),
                what: format!("invalid DefaultLanguage reference {raw:?}"),
            })?;
        return objects
            .iter()
            .find(|o| o.kind == MdKind::Language && eq_1c(&o.name, wanted))
            .map(|o| o.id)
            .ok_or_else(|| Error::Build {
                object: xml_dir.display().to_string(),
                path: "DefaultLanguage".into(),
                what: format!("DefaultLanguage {raw} not found in extension XML directory"),
            });
    }
    Ok(objects
        .iter()
        .find(|o| o.kind == MdKind::Language)
        .map(|o| o.id)
        .unwrap_or(Guid::NIL))
}
