use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use brace::{Guid, Node};
use config_rows::dynamic_update::{self, Entry as DynEntry};
use rand::RngCore;
use v8cont::V8Time;

use crate::{CfFile, CfWriter, EntryData, EntryMeta, EntrySink, EntrySource, Error, Result};

#[derive(Debug, Clone)]
struct AppliedEntry {
    meta: EntryMeta,
    source_name: String,
}

pub struct AppliedCf<'a> {
    base: &'a CfFile,
    entries: Vec<AppliedEntry>,
    by_name: HashMap<String, usize>,
    dynamic_generations: usize,
}

impl<'a> AppliedCf<'a> {
    pub fn open(base: &'a CfFile) -> Result<Self> {
        let base_list = base.list()?;
        let has_marker = base_list
            .iter()
            .any(|m| m.name == dynamic_update::MARKER_NAME);
        if !has_marker {
            let mut entries = Vec::with_capacity(base_list.len());
            let mut by_name = HashMap::with_capacity(base_list.len());
            for (idx, meta) in base_list.into_iter().enumerate() {
                let source_name = meta.name.clone();
                by_name.insert(source_name.clone(), idx);
                entries.push(AppliedEntry { meta, source_name });
            }
            return Ok(Self {
                base,
                entries,
                by_name,
                dynamic_generations: 0,
            });
        }

        let mut cached: HashMap<usize, Vec<u8>> = HashMap::new();
        for (idx, meta) in base_list.iter().enumerate() {
            if meta.name == dynamic_update::MARKER_NAME
                || meta.name.starts_with("deleted_dynupdate_")
            {
                let raw = base
                    .stored(&meta.name)?
                    .ok_or_else(|| Error::MissingEntry(meta.name.clone()))?;
                cached.insert(idx, raw);
            }
        }
        let described: Vec<DynEntry<'_>> = base_list
            .iter()
            .enumerate()
            .map(|(idx, meta)| DynEntry {
                name: &meta.name,
                parts: 1,
                stored_size: cached.get(&idx).map_or(0, |b| b.len() as u64),
            })
            .collect();
        let mut read = |idx: usize| {
            cached.get(&idx).cloned().ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "entry not cached")
            })
        };
        let applied = dynamic_update::plan(&described, &mut read)
            .map_err(|err| Error::Build {
                object: dynamic_update::MARKER_NAME.into(),
                path: "cf".into(),
                what: err.to_string(),
            })?
            .ok_or_else(|| Error::Build {
                object: dynamic_update::MARKER_NAME.into(),
                path: "cf".into(),
                what: "dynamic-update marker disappeared during planning".into(),
            })?;

        let mut entries = Vec::with_capacity(applied.entries.len());
        let mut by_name = HashMap::with_capacity(applied.entries.len());
        for (idx, placed) in applied.entries.into_iter().enumerate() {
            let mut meta = base_list
                .get(placed.meta)
                .ok_or_else(|| Error::Build {
                    object: dynamic_update::MARKER_NAME.into(),
                    path: "cf".into(),
                    what: format!("meta entry index {} out of range", placed.meta),
                })?
                .clone();
            if let Some(name) = placed.name {
                meta.name = name;
            }
            let source_name = base_list
                .get(placed.data)
                .ok_or_else(|| Error::Build {
                    object: dynamic_update::MARKER_NAME.into(),
                    path: "cf".into(),
                    what: format!("data entry index {} out of range", placed.data),
                })?
                .name
                .clone();
            by_name.insert(meta.name.clone(), idx);
            entries.push(AppliedEntry { meta, source_name });
        }
        Ok(Self {
            base,
            entries,
            by_name,
            dynamic_generations: applied.summary.generations,
        })
    }

    pub fn format(&self) -> v8cont::Format {
        self.base.format()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    pub fn dynamic_generations(&self) -> usize {
        self.dynamic_generations
    }
}

impl EntrySource for AppliedCf<'_> {
    fn decoded_cache_capacity(&self) -> Option<std::num::NonZeroUsize> {
        self.base.decoded_cache_capacity()
    }

    fn list(&self) -> Result<Vec<EntryMeta>> {
        Ok(self.entries.iter().map(|e| e.meta.clone()).collect())
    }

    fn stored(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base.stored(&entry.source_name)
    }

    fn stored_owned(&self, name: &str) -> Result<Option<crate::entries::StoredBytes>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base.stored_owned(&entry.source_name)
    }

    fn stored_bounded(&self, name: &str, limit: usize) -> Result<Option<Vec<u8>>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base.stored_bounded(&entry.source_name, limit)
    }

    fn stored_owned_bounded(
        &self,
        name: &str,
        limit: usize,
    ) -> Result<Option<crate::entries::StoredBytes>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base.stored_owned_bounded(&entry.source_name, limit)
    }

    fn stored_range_owned(
        &self,
        name: &str,
        offset: u64,
        len: usize,
    ) -> Result<Option<crate::entries::StoredBytes>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base
            .stored_range_owned(&entry.source_name, offset, len)
    }

    fn stored_inflated_bounded(
        &self,
        name: &str,
        limit: u64,
    ) -> Result<Option<crate::entries::Inflated>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base.stored_inflated_bounded(&entry.source_name, limit)
    }

    fn stored_inflated_checked(
        &self,
        name: &str,
        limit: u64,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<Option<crate::entries::Inflated>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base
            .stored_inflated_checked(&entry.source_name, limit, check)
    }

    fn stored_len(&self, name: &str) -> Result<Option<u64>> {
        let Some(&idx) = self.by_name.get(name) else {
            return Ok(None);
        };
        let Some(entry) = self.entries.get(idx) else {
            return Ok(None);
        };
        self.base.stored_len(&entry.source_name)
    }
}

pub fn new_uuid_v4() -> Guid {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Guid::from_bytes(bytes)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayStats {
    pub modified_entries: usize,
    pub added_entries: usize,
    pub untouched_entries: usize,
    pub versions_updated: usize,
}

pub struct Overlay<'a> {
    applied: AppliedCf<'a>,
    pending: BTreeMap<String, Vec<u8>>,
    dirty_for_versions: BTreeSet<String>,
}

impl<'a> Overlay<'a> {
    pub fn new(base: &'a CfFile) -> Result<Self> {
        Ok(Self::from_applied(AppliedCf::open(base)?))
    }

    pub fn from_applied(applied: AppliedCf<'a>) -> Self {
        Self {
            applied,
            pending: BTreeMap::new(),
            dirty_for_versions: BTreeSet::new(),
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.pending.contains_key(name) || self.applied.contains(name)
    }

    pub fn stored(&self, name: &str) -> Result<Option<Vec<u8>>> {
        if let Some(bytes) = self.pending.get(name) {
            return Ok(Some(bytes.clone()));
        }
        self.applied.stored(name)
    }

    pub fn set_stored(&mut self, name: impl Into<String>, stored: Vec<u8>) {
        let name = name.into();
        if name != "versions" {
            self.dirty_for_versions.insert(name.clone());
        }
        self.pending.insert(name, stored);
    }

    pub fn set_inflated(&mut self, name: impl Into<String>, inflated: &[u8]) -> Result<()> {
        let name = name.into();
        let stored = zraw::deflate(inflated, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
            entry: name.clone(),
            source,
        })?;
        self.set_stored(name, stored);
        Ok(())
    }

    pub fn update_versions(&mut self) -> Result<usize> {
        if self.dirty_for_versions.is_empty() {
            return Ok(0);
        }
        let Some(stored) = self.stored("versions")? else {
            return Ok(0);
        };
        let mut doc = match crate::entries::decode_stored(&stored)? {
            EntryData::Brace(doc) => doc,
            _ => {
                return Err(Error::Format {
                    entry: "versions".into(),
                    what: "not a brace document".into(),
                });
            }
        };
        let list = doc.root.as_list_mut().ok_or_else(|| Error::Format {
            entry: "versions".into(),
            what: "root is not a list".into(),
        })?;
        let declared: usize = list
            .get(1)
            .and_then(Node::text)
            .and_then(|s| s.trim().parse::<usize>().ok())
            .ok_or_else(|| Error::Format {
                entry: "versions".into(),
                what: "missing entry count".into(),
            })?;

        let mut remaining = self.dirty_for_versions.clone();
        let mut updated = 0usize;
        let mut root_slot: Option<usize> = None;

        for i in 0..declared {
            let at_name = 2 + 2 * i;
            let at_ver = 3 + 2 * i;
            let Some(entry_name) = list.get(at_name).and_then(Node::text).map(str::to_string)
            else {
                return Err(Error::Format {
                    entry: "versions".into(),
                    what: "truncated pair list".into(),
                });
            };
            if list.get(at_ver).is_none() {
                return Err(Error::Format {
                    entry: "versions".into(),
                    what: "truncated pair list".into(),
                });
            }
            if entry_name.is_empty() {
                if list
                    .get(at_ver)
                    .and_then(Node::text)
                    .and_then(Guid::parse)
                    .is_some()
                {
                    root_slot = Some(at_ver);
                }
                continue;
            }
            if remaining.remove(&entry_name) {
                let new_ver = new_uuid_v4();
                let slot = list.get_mut(at_ver).ok_or_else(|| Error::Format {
                    entry: "versions".into(),
                    what: "truncated pair list".into(),
                })?;
                *slot = match slot {
                    Node::Str(_) => Node::str(new_ver.to_string()),
                    _ => Node::guid(new_ver),
                };
                updated += 1;
            }
        }

        let insert_at = (2 + 2 * declared).min(list.len());
        let added_count = remaining.len();
        if added_count > 0 {
            let mut extra = Vec::with_capacity(added_count * 2);
            for entry_name in remaining {
                extra.push(Node::str(entry_name));
                extra.push(Node::guid(new_uuid_v4()));
                updated += 1;
            }
            list.splice(insert_at..insert_at, extra);
            if let Some(count_node) = list.get_mut(1) {
                *count_node = Node::int((declared + added_count) as i64);
            }
        }

        if updated > 0
            && let Some(at) = root_slot
            && let Some(slot) = list.get_mut(at)
        {
            let new_ver = new_uuid_v4();
            *slot = match slot {
                Node::Str(_) => Node::str(new_ver.to_string()),
                _ => Node::guid(new_ver),
            };
            updated += 1;
        }

        let inflated = brace::write_doc(&doc);
        let new_stored =
            zraw::deflate(&inflated, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
                entry: "versions".into(),
                source,
            })?;
        self.pending.insert("versions".into(), new_stored);
        Ok(updated)
    }

    pub fn write(
        &self,
        output: &Path,
        now: V8Time,
        versions_updated: usize,
    ) -> Result<OverlayStats> {
        self.write_verified(output, now, versions_updated, |_| Ok(()))
    }

    pub fn write_verified(
        &self,
        output: &Path,
        now: V8Time,
        versions_updated: usize,
        verify: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<OverlayStats> {
        if std::fs::symlink_metadata(output).is_ok() {
            return Err(Error::Build {
                object: output.display().to_string(),
                path: "output".into(),
                what: "output file already exists".into(),
            });
        }
        let mut writer = CfWriter::create(output, self.applied.format());
        let mut modified_entries = 0usize;
        let mut untouched_entries = 0usize;

        for entry in &self.applied.entries {
            if let Some(new_stored) = self.pending.get(&entry.meta.name) {
                let mut updated_meta = entry.meta.clone();
                updated_meta.mtime = now;
                writer.put(&updated_meta, new_stored)?;
                modified_entries += 1;
            } else {
                let raw = self
                    .applied
                    .base
                    .stored(&entry.source_name)?
                    .ok_or_else(|| Error::MissingEntry(entry.source_name.clone()))?;
                writer.put(&entry.meta, &raw)?;
                untouched_entries += 1;
            }
        }

        let mut added_entries = 0usize;
        for (name, stored) in &self.pending {
            if self.applied.contains(name) {
                continue;
            }
            let meta = EntryMeta {
                name: name.clone(),
                ctime: now,
                mtime: now,
                attrs: 0,
            };
            writer.put(&meta, stored)?;
            added_entries += 1;
        }

        writer.finish_verified(verify)?;
        Ok(OverlayStats {
            modified_entries,
            added_entries,
            untouched_entries,
            versions_updated,
        })
    }
}
