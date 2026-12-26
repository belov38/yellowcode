use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use brace::Guid;
use memory_budget::{Limits, MemoryBudget};

use crate::templates::{Template, TemplateType, dcs_build, mxl_build, simple_build};
use crate::{Configuration, Error, Result};

const TEMPLATE_BUDGET_BYTES: u64 = 512 << 20;

struct ConfigLookup {
    types: HashMap<String, Option<Guid>>,
    objects: HashMap<String, Option<Guid>>,
}

impl ConfigLookup {
    fn new(cfg: &Configuration) -> Self {
        let mut types: HashMap<String, Option<Guid>> =
            HashMap::with_capacity(cfg.index.types.len());
        for (&id, name) in &cfg.index.types {
            types
                .entry(name.clone())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(id));
        }
        let mut objects: HashMap<String, Option<Guid>> =
            HashMap::with_capacity(cfg.index.names.len());
        for (&id, name) in &cfg.index.names {
            objects
                .entry(name.clone())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(id));
        }
        Self { types, objects }
    }
}

impl dcs_build::InverseLookup for ConfigLookup {
    fn type_id(&self, name: &str) -> Option<Guid> {
        self.types.get(name).copied().flatten()
    }
    fn object_id(&self, name: &str) -> Option<Guid> {
        self.objects.get(name).copied().flatten()
    }
}

impl mxl_build::InverseLookup for ConfigLookup {
    fn type_id(&self, name: &str) -> Option<Guid> {
        self.types.get(name).copied().flatten()
    }
    fn object_id(&self, name: &str) -> Option<Guid> {
        self.objects.get(name).copied().flatten()
    }
}

impl simple_build::InverseLookup for ConfigLookup {
    fn object_id(&self, name: &str) -> Option<Guid> {
        self.objects.get(name).copied().flatten()
    }
}

pub(crate) fn encode_template(
    cfg: &Configuration,
    object_path: &str,
    entry_name: &str,
    kind: TemplateType,
    files: &[(String, Vec<u8>)],
) -> Result<Vec<u8>> {
    let lookup = ConfigLookup::new(cfg);
    let budget = MemoryBudget::new(Limits::new(TEMPLATE_BUDGET_BYTES));
    let cancel = AtomicBool::new(false);

    let inflated: Vec<u8> = match kind {
        TemplateType::DataCompositionSchema => {
            let xml = files
                .iter()
                .find(|(name, _)| name == "Template.xml")
                .map(|(_, b)| b.as_slice())
                .ok_or_else(|| Error::Build {
                    object: object_path.into(),
                    path: "template".into(),
                    what: "DCS template requires Ext/Template.xml".into(),
                })?;
            let assets: Vec<dcs_build::Asset<'_>> = files
                .iter()
                .filter(|(name, _)| name != "Template.xml")
                .map(|(path, bytes)| dcs_build::Asset {
                    path: path.as_str(),
                    bytes: bytes.as_slice(),
                })
                .collect();
            let built = dcs_build::build(xml, &assets, &lookup, &budget, &cancel).map_err(|e| {
                Error::Build {
                    object: object_path.into(),
                    path: "template".into(),
                    what: format!("DCS template build failed: {e}"),
                }
            })?;
            built.as_slice().to_vec()
        }
        TemplateType::SpreadsheetDocument => {
            let xml = files
                .iter()
                .find(|(name, _)| name == "Template.xml")
                .map(|(_, b)| b.as_slice())
                .ok_or_else(|| Error::Build {
                    object: object_path.into(),
                    path: "template".into(),
                    what: "SpreadsheetDocument template requires Ext/Template.xml".into(),
                })?;
            let assets: Vec<mxl_build::Asset<'_>> = files
                .iter()
                .filter(|(name, _)| name != "Template.xml")
                .map(|(path, bytes)| mxl_build::Asset {
                    path: path.as_str(),
                    bytes: bytes.as_slice(),
                })
                .collect();
            let built = mxl_build::build(xml, &assets, &lookup, &budget, &cancel).map_err(|e| {
                Error::Build {
                    object: object_path.into(),
                    path: "template".into(),
                    what: format!("SpreadsheetDocument template build failed: {e}"),
                }
            })?;
            built.as_slice().to_vec()
        }
        TemplateType::TextDocument
        | TemplateType::DataCompositionAppearanceTemplate
        | TemplateType::BinaryData
        | TemplateType::AddIn
        | TemplateType::HTMLDocument => {
            let template = Template {
                kind: Some(kind),
                files: files.to_vec(),
            };
            let built = simple_build::build(&template, &lookup, &budget, &cancel).map_err(|e| {
                Error::Build {
                    object: object_path.into(),
                    path: "template".into(),
                    what: format!("{} template build failed: {e}", kind.name()),
                }
            })?;
            built.as_slice().to_vec()
        }
        other => {
            return Err(Error::Build {
                object: object_path.into(),
                path: "template".into(),
                what: format!("patching template type {} is not supported", other.name()),
            });
        }
    };

    zraw::deflate(&inflated, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: entry_name.into(),
        source,
    })
}
