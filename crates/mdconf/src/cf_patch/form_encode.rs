use std::collections::HashMap;

use brace::Guid;
use md_forms::forms::xml_build::{FormBuildError, FormBuildInput, FormBuildResolution, build_form};
use memory_budget::{Limits, MemoryBudget, MemoryLimit};
use v8cont::Container;

use crate::{Configuration, Error, Result};

const BOM: &[u8] = b"\xef\xbb\xbf";
const MIN_FORM_BUILD_BUDGET: u64 = 256 << 20;

fn insert_unique<'a>(map: &mut HashMap<&'a str, Option<Guid>>, key: &'a str, id: Guid) {
    match map.entry(key) {
        std::collections::hash_map::Entry::Vacant(e) => {
            e.insert(Some(id));
        }
        std::collections::hash_map::Entry::Occupied(mut e) => {
            if *e.get() != Some(id) {
                e.insert(None);
            }
        }
    }
}

struct ConfigFormResolution<'a> {
    cfg: &'a Configuration,
    names_by_str: HashMap<&'a str, Option<Guid>>,
    types_by_str: HashMap<&'a str, Option<Guid>>,
    predef_by_str: HashMap<&'a str, Option<Guid>>,
}

impl<'a> ConfigFormResolution<'a> {
    fn new(cfg: &'a Configuration) -> Self {
        let mut names_by_str = HashMap::with_capacity(cfg.index.names.len());
        for (id, name) in &cfg.index.names {
            insert_unique(&mut names_by_str, name.as_str(), *id);
        }
        let mut types_by_str = HashMap::with_capacity(cfg.index.types.len());
        for (id, name) in &cfg.index.types {
            insert_unique(&mut types_by_str, name.as_str(), *id);
        }
        let mut predef_by_str = HashMap::with_capacity(cfg.predef.len());
        for (id, name) in &cfg.predef {
            insert_unique(&mut predef_by_str, name.as_str(), *id);
        }
        Self {
            cfg,
            names_by_str,
            types_by_str,
            predef_by_str,
        }
    }
}

impl md_forms::forms::FormSettingsLookup for ConfigFormResolution<'_> {
    fn name(&self, id: &Guid) -> Option<&str> {
        md_forms::forms::FormSettingsLookup::name(self.cfg, id)
    }

    fn type_name(&self, id: &Guid) -> Option<&str> {
        md_forms::forms::FormSettingsLookup::type_name(self.cfg, id)
    }

    fn sub_header(&self, id: &Guid) -> Option<&[usize]> {
        md_forms::forms::FormSettingsLookup::sub_header(self.cfg, id)
    }

    fn common_picture(&self, name: &str) -> bool {
        md_forms::forms::FormSettingsLookup::common_picture(self.cfg, name)
    }
}

impl md_forms::forms::FormResolution for ConfigFormResolution<'_> {
    fn predefined_name(&self, id: &Guid) -> Option<&str> {
        md_forms::forms::FormResolution::predefined_name(self.cfg, id)
    }

    fn without_standard_commands(&self, full: &str) -> bool {
        md_forms::forms::FormResolution::without_standard_commands(self.cfg, full)
    }

    fn master_dimensions(&self, full: &str) -> Option<Vec<&str>> {
        md_forms::forms::FormResolution::master_dimensions(self.cfg, full)
    }
}

impl FormBuildResolution for ConfigFormResolution<'_> {
    fn metadata_id(&self, name: &str) -> Option<Guid> {
        if let Some(id) = Guid::parse(name) {
            return Some(id);
        }
        self.names_by_str.get(name).copied().flatten()
    }

    fn type_id(&self, name: &str) -> Option<Guid> {
        let name = name.strip_prefix("cfg:").unwrap_or(name);
        self.types_by_str.get(name).copied().flatten()
    }

    fn metadata_entries(&self, visit: &mut dyn FnMut(Guid, &str)) {
        for (id, name) in &self.cfg.index.names {
            visit(*id, name);
        }
    }

    fn predefined_id(&self, name: &str) -> Option<Guid> {
        self.predef_by_str.get(name).copied().flatten()
    }
}

fn check_not_ordinary_form(entry_name: &str, inflated: &[u8]) -> Result<()> {
    if let Ok(container) = Container::open(inflated)
        && container.find("form").is_some()
    {
        return Err(Error::Build {
            object: entry_name.into(),
            path: "Form.xml".into(),
            what: "ordinary forms cannot be patched from managed Form.xml".into(),
        });
    }
    Ok(())
}

fn compute_form_budget(cfg: &Configuration, input: &FormEncodeInput<'_>, module_len: usize) -> u64 {
    let nodes = input.form_xml.iter().filter(|&&b| b == b'<').count() as u64;
    let asset_bytes = input
        .assets
        .iter()
        .fold(0u64, |acc, (_, b)| acc.saturating_add(b.len() as u64));
    let path_bytes = input
        .assets
        .iter()
        .fold(0u64, |acc, (p, _)| acc.saturating_add(p.len() as u64));
    let form_est = (64u64 << 20)
        .saturating_add(nodes.saturating_mul(256 << 10))
        .saturating_add((input.form_xml.len() as u64).saturating_mul(64))
        .saturating_add((module_len as u64).saturating_mul(16))
        .saturating_add(asset_bytes.saturating_mul(16))
        .saturating_add(path_bytes.saturating_mul(32))
        .saturating_add((input.assets.len() as u64).saturating_mul(1024));
    let meta_est = cfg.index.names.values().fold(0u64, |acc, name| {
        acc.saturating_add((name.len() as u64).saturating_mul(32).saturating_add(512))
    });
    form_est
        .saturating_add(meta_est)
        .saturating_mul(2)
        .max(MIN_FORM_BUILD_BUDGET)
}

fn extract_module_from_inflated(entry_name: &str, inflated: &[u8]) -> Result<String> {
    let doc = brace::parse_doc(inflated).map_err(|e| Error::Format {
        entry: entry_name.into(),
        what: format!("form entry is not a valid brace document: {e}"),
    })?;
    let module = doc
        .root
        .get(&[2])
        .and_then(brace::Node::as_str)
        .ok_or_else(|| Error::Format {
            entry: entry_name.into(),
            what: "managed form document has no module slot [2]".into(),
        })?;
    Ok(module.to_owned())
}

pub(crate) struct FormEncodeInput<'a> {
    pub object_path: &'a str,
    pub entry_name: &'a str,
    pub owner: &'a str,
    pub form_xml: &'a [u8],
    pub module_bsl: Option<&'a [u8]>,
    pub base_stored: &'a [u8],
    pub assets: &'a [(String, Vec<u8>)],
}

pub(crate) fn encode_managed_form(
    cfg: &Configuration,
    input: &FormEncodeInput<'_>,
) -> Result<Vec<u8>> {
    let inflated =
        zraw::inflate(input.base_stored, zraw::DEFAULT_LIMIT).map_err(|source| Error::Deflate {
            entry: input.entry_name.into(),
            source,
        })?;
    check_not_ordinary_form(input.entry_name, &inflated)?;

    let module_text = match input.module_bsl {
        Some(raw) => {
            let body = raw.strip_prefix(BOM).unwrap_or(raw);
            std::str::from_utf8(body)
                .map_err(|_| Error::Build {
                    object: input.object_path.into(),
                    path: "Form/Module.bsl".into(),
                    what: "form module is not valid UTF-8".into(),
                })?
                .to_owned()
        }
        None => extract_module_from_inflated(input.entry_name, &inflated)?,
    };

    let budget_bytes = compute_form_budget(cfg, input, module_text.len());
    let budget = MemoryBudget::new(Limits::new(budget_bytes));
    let resolution = ConfigFormResolution::new(cfg);
    let built = build_form(
        FormBuildInput {
            xml: input.form_xml,
            module: &module_text,
            files: input.assets,
            owner: Some(input.owner),
        },
        &resolution,
        &budget,
        &|| false,
    )
    .map_err(|e| match e {
        FormBuildError::Memory(err) => Error::Memory(err),
        FormBuildError::Budget(memory_budget::BudgetError::Limit(err)) => Error::Memory(err),
        FormBuildError::Budget(memory_budget::BudgetError::Overflow) => {
            Error::Memory(MemoryLimit {
                category: memory_budget::Category::Execution,
                requested: 0,
                reason: memory_budget::LimitReason::Overflow,
            })
        }
        FormBuildError::Budget(memory_budget::BudgetError::AllocationFailed) => {
            Error::Memory(MemoryLimit {
                category: memory_budget::Category::Execution,
                requested: 0,
                reason: memory_budget::LimitReason::Global,
            })
        }
        other => Error::Build {
            object: input.object_path.into(),
            path: "Form.xml".into(),
            what: other.to_string(),
        },
    })?;

    zraw::deflate(built.as_bytes(), zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: input.entry_name.into(),
        source,
    })
}
