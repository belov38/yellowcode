use infobase::config::updates;
use mdconf::{EntryMeta, EntrySource, Inflated, StoredBytes};
use std::collections::HashMap;

pub(super) struct UpdatedCf<'a> {
    base: &'a dyn EntrySource,
    metas: Vec<EntryMeta>,
    copies: HashMap<String, String>,
}

pub(super) fn has_marker(cf: &dyn EntrySource) -> mdconf::Result<bool> {
    Ok(cf.stored_len(updates::MARKER_NAME)?.is_some())
}

pub(super) fn with_updates<T>(
    cf: &dyn EntrySource,
    read: impl FnOnce(&dyn EntrySource) -> T,
) -> mdconf::Result<T> {
    if !has_marker(cf)? {
        return Ok(read(cf));
    }
    Ok(match UpdatedCf::of(cf)? {
        Some(updated) => read(&updated),
        None => read(cf),
    })
}

impl<'a> UpdatedCf<'a> {
    fn of(base: &'a dyn EntrySource) -> mdconf::Result<Option<Self>> {
        let refused = |error: infobase::Error| match error {
            infobase::Error::Config(error) => error,
            infobase::Error::Memory(memory_budget::BudgetError::Limit(limit)) => {
                mdconf::Error::Memory(limit)
            }
            other => mdconf::Error::Format {
                entry: updates::MARKER_NAME.into(),
                what: other.to_string(),
            },
        };
        let lost = |name: &str| mdconf::Error::MissingEntry(name.to_owned());
        let list = base.list_owned()?;
        let mut described = Vec::with_capacity(list.len());
        for meta in list.iter() {
            let size = base
                .stored_len(&meta.name)?
                .ok_or_else(|| lost(&meta.name))?;
            described.push(updates::Entry {
                name: &meta.name,
                parts: updates::parts_of(size),
                stored_size: size,
            });
        }
        let files = updates::updated(&described, &mut |at| {
            let name = described.get(at).map(|e| e.name).unwrap_or_default();
            base.stored_owned(name)?
                .map(|bytes| bytes.to_vec())
                .ok_or_else(|| infobase::Error::Config(lost(name)))
        })
        .map_err(refused)?;
        let Some(files) = files else { return Ok(None) };
        let mut metas = Vec::with_capacity(files.len());
        let mut copies = HashMap::with_capacity(files.len());
        for file in files {
            let (Some(meta), Some(copy)) = (list.get(file.meta), list.get(file.data)) else {
                return Err(lost(updates::MARKER_NAME));
            };
            let name = file.name.unwrap_or_else(|| meta.name.clone());
            copies.insert(name.clone(), copy.name.clone());
            metas.push(EntryMeta {
                name,
                ctime: meta.ctime,
                mtime: copy.mtime,
                attrs: meta.attrs,
            });
        }
        Ok(Some(Self {
            base,
            metas,
            copies,
        }))
    }
}

impl EntrySource for UpdatedCf<'_> {
    fn decoded_cache_capacity(&self) -> Option<std::num::NonZeroUsize> {
        self.base.decoded_cache_capacity()
    }
    fn list(&self) -> mdconf::Result<Vec<EntryMeta>> {
        Ok(self.metas.clone())
    }
    fn stored(&self, name: &str) -> mdconf::Result<Option<Vec<u8>>> {
        self.of_copy(name, |copy| self.base.stored(copy))
    }
    fn stored_owned(&self, name: &str) -> mdconf::Result<Option<StoredBytes>> {
        self.of_copy(name, |copy| self.base.stored_owned(copy))
    }
    fn stored_owned_bounded(
        &self,
        name: &str,
        limit: usize,
    ) -> mdconf::Result<Option<StoredBytes>> {
        self.of_copy(name, |copy| self.base.stored_owned_bounded(copy, limit))
    }
    fn stored_range_owned(
        &self,
        name: &str,
        offset: u64,
        len: usize,
    ) -> mdconf::Result<Option<StoredBytes>> {
        self.of_copy(name, |copy| self.base.stored_range_owned(copy, offset, len))
    }
    fn stored_bounded(&self, name: &str, limit: usize) -> mdconf::Result<Option<Vec<u8>>> {
        self.of_copy(name, |copy| self.base.stored_bounded(copy, limit))
    }
    fn stored_inflated_bounded(&self, name: &str, limit: u64) -> mdconf::Result<Option<Inflated>> {
        self.of_copy(name, |copy| self.base.stored_inflated_bounded(copy, limit))
    }
    fn stored_inflated_checked(
        &self,
        name: &str,
        limit: u64,
        check: &dyn Fn() -> mdconf::Result<()>,
    ) -> mdconf::Result<Option<Inflated>> {
        self.of_copy(name, |copy| {
            self.base.stored_inflated_checked(copy, limit, check)
        })
    }
    fn stored_len(&self, name: &str) -> mdconf::Result<Option<u64>> {
        self.of_copy(name, |copy| self.base.stored_len(copy))
    }
}

impl UpdatedCf<'_> {
    fn of_copy<T>(
        &self,
        name: &str,
        read: impl FnOnce(&str) -> mdconf::Result<Option<T>>,
    ) -> mdconf::Result<Option<T>> {
        match self.copies.get(name) {
            Some(copy) => read(copy),
            None => Ok(None),
        }
    }
}
