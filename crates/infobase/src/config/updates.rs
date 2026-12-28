use crate::error::{Error, Result};
use crate::folder::PART_SIZE;
use config_rows::dynamic_update;
pub use config_rows::dynamic_update::Placed;
pub use config_rows::dynamic_update::{Entry, MARKER_NAME};

pub(crate) fn is_config(table: &str) -> bool {
    table.eq_ignore_ascii_case("CONFIG")
}

pub fn parts_of(size: u64) -> usize {
    usize::try_from(size.div_ceil(PART_SIZE as u64).max(1)).unwrap_or(usize::MAX)
}

pub fn updated(
    entries: &[Entry<'_>],
    read: &mut dyn FnMut(usize) -> Result<Vec<u8>>,
) -> Result<Option<Vec<Placed>>> {
    let mut failed = None;
    let planned = dynamic_update::plan(entries, &mut |at| {
        read(at).map_err(|error| {
            failed = Some(error);
            std::io::Error::other("a file of CONFIG was not read")
        })
    });
    if let Some(error) = failed {
        return Err(error);
    }
    let applied = planned.map_err(refused)?;
    Ok(applied.map(|applied| {
        let mut files = applied.entries;
        files.sort_by_key(|file| file.meta);
        files
    }))
}

pub(crate) fn unlisted<'a>(
    names: impl Iterator<Item = &'a str>,
    read: &mut dyn FnMut(&str) -> Result<Option<Vec<u8>>>,
) -> Result<usize> {
    const GENERATION: usize = 36;
    let mut copies: std::collections::BTreeMap<String, Vec<&str>> = Default::default();
    for name in names {
        if name == MARKER_NAME {
            return Ok(0);
        }
        if let Some((base, rest)) = name.split_once("_dynupdate_")
            && base != "deleted"
            && let Some(suffix) = rest.get(GENERATION..)
        {
            copies
                .entry(format!("{base}{suffix}"))
                .or_default()
                .push(name);
        }
    }
    let mut differ = 0;
    for (file, copies) in copies {
        let stored = read(&file)?;
        let mut same = false;
        for copy in copies {
            same = same || read(copy)? == stored;
        }
        differ += usize::from(!same);
    }
    Ok(differ)
}

fn refused(error: dynamic_update::Error) -> Error {
    let why = match error {
        dynamic_update::Error::Refused { refusal, detail } => {
            format!("[{}]: {detail}", refusal.code())
        }
        other => format!(": {other}"),
    };
    Error::DynamicUpdate(format!(
        "база хранит динамические обновления конфигурации, которые не удалось применить {why}; база не изменена, в 1С она \
         работает по-прежнему"
    ))
}
