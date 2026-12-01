use std::collections::{HashMap, HashSet};

use crate::{Entry, Error, Plan, Row, RowSource, Storage, Table, Tables, dynamic_update};

const DELETED: &str = "deleted";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MainRefusal {
    DynamicUpdate,
    DeletedList,
    DeletedMissing,
    DeletedAfterDynamicUpdate,
}

impl MainRefusal {
    pub const ALL: [MainRefusal; 4] = [
        MainRefusal::DynamicUpdate,
        MainRefusal::DeletedList,
        MainRefusal::DeletedMissing,
        MainRefusal::DeletedAfterDynamicUpdate,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            MainRefusal::DynamicUpdate => "dynamic_update",
            MainRefusal::DeletedList => "deleted_list",
            MainRefusal::DeletedMissing => "deleted_missing",
            MainRefusal::DeletedAfterDynamicUpdate => "deleted_after_dynamic_update",
        }
    }
}

fn refuse(refusal: MainRefusal, detail: impl Into<String>) -> Error {
    Error::Main {
        refusal,
        detail: detail.into(),
    }
}

pub(crate) fn plan(
    tables: Tables<'_>,
    storage: Storage,
    source: &mut dyn RowSource,
) -> Result<Plan, Error> {
    let save = tables.config_save;
    if let Some(at) = save
        .iter()
        .position(|row| row.name == dynamic_update::MARKER_NAME || row.name.contains("_dynupdate_"))
    {
        return Err(refuse(
            MainRefusal::DynamicUpdate,
            format!(
                "file {} of {} of ConfigSave belongs to a dynamic update",
                at + 1,
                save.len()
            ),
        ));
    }
    let deleted = match save.iter().position(|row| row.name == DELETED) {
        Some(index) => deleted_names(save, index, source)?,
        None => Vec::new(),
    };
    let base = crate::database(tables.config, storage, source)?;
    let in_save: HashSet<&str> = save.iter().map(|row| row.name.as_str()).collect();
    let by_name: HashMap<&str, usize> = base
        .entries
        .iter()
        .enumerate()
        .map(|(at, entry)| (entry.row.name.as_str(), at))
        .collect();
    let stored: HashSet<&str> = tables.config.iter().map(|row| row.name.as_str()).collect();
    let mut dropped = HashSet::with_capacity(deleted.len());
    for (at, name) in deleted.iter().enumerate() {
        if base.summary.is_some() {
            if by_name.contains_key(name.as_str()) {
                return Err(refuse(
                    MainRefusal::DeletedAfterDynamicUpdate,
                    format!(
                        "name {} of {} of the list is an entry of the leftovers of a dynamic update",
                        at + 1,
                        deleted.len()
                    ),
                ));
            }
            if stored.contains(name.as_str()) && !in_save.contains(name.as_str()) {
                if !dropped.insert(name.as_str()) {
                    return Err(refuse(
                        MainRefusal::DeletedList,
                        format!(
                            "name {} of {} of the list is named twice",
                            at + 1,
                            deleted.len()
                        ),
                    ));
                }
                continue;
            }
        }
        if !by_name.contains_key(name.as_str()) || in_save.contains(name.as_str()) {
            return Err(refuse(
                MainRefusal::DeletedMissing,
                format!(
                    "name {} of {} of the list is not an entry of Config that ConfigSave lacks",
                    at + 1,
                    deleted.len()
                ),
            ));
        }
        if !dropped.insert(name.as_str()) {
            return Err(refuse(
                MainRefusal::DeletedList,
                format!(
                    "name {} of {} of the list is named twice",
                    at + 1,
                    deleted.len()
                ),
            ));
        }
    }
    let mut entries = Vec::with_capacity(base.entries.len() + save.len());
    for (index, row) in save.iter().enumerate() {
        let mut placed = row.clone();
        if let Some(entry) = by_name
            .get(row.name.as_str())
            .and_then(|&at| base.entries.get(at))
        {
            placed.creation = entry.row.creation;
            placed.modified = entry.row.modified;
        }
        entries.push(Entry {
            row: placed,
            table: Table::ConfigSave,
            index,
            counts: 0,
            reserved: None,
        });
    }
    let summary = base.summary;
    entries.extend(base.entries.into_iter().filter(|entry| {
        !in_save.contains(entry.row.name.as_str()) && !dropped.contains(entry.row.name.as_str())
    }));
    Ok(Plan { entries, summary })
}

fn deleted_names(
    save: &[Row],
    index: usize,
    source: &mut dyn RowSource,
) -> Result<Vec<String>, Error> {
    let size = save.get(index).map_or(0, |row| row.size);
    if size > dynamic_update::MAX_DELETED_LIST_BYTES {
        return Err(refuse(
            MainRefusal::DeletedList,
            format!(
                "the list is {size} bytes, more than {}",
                dynamic_update::MAX_DELETED_LIST_BYTES
            ),
        ));
    }
    let packed = crate::read_row(source, save, Table::ConfigSave, index)?;
    let mentions = dynamic_update::parse_deleted(&packed)
        .map_err(|detail| refuse(MainRefusal::DeletedList, detail))?;
    Ok(mentions.into_iter().map(|mention| mention.name).collect())
}
