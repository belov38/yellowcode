use std::io;
use std::path::Path;

#[derive(Debug)]
pub(super) enum PersistError {
    Exists,
    Io(io::Error),
}

pub(super) fn persist(
    temp: tempfile::NamedTempFile,
    out: &Path,
    force: bool,
) -> Result<(), PersistError> {
    if force {
        return temp
            .persist(out)
            .map(drop)
            .map_err(|e| PersistError::Io(e.error));
    }
    match temp.persist_noclobber(out) {
        Ok(_) => Ok(()),
        Err(_) if std::fs::symlink_metadata(out).is_ok() => Err(PersistError::Exists),
        Err(e) => e
            .file
            .persist(out)
            .map(drop)
            .map_err(|e| PersistError::Io(e.error)),
    }
}

pub(super) fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub(super) fn write_error(out: &Path, e: &io::Error) -> String {
    format!("writing {}: {e}", out.display())
}

pub(super) fn exists_error(out: &Path) -> String {
    format!("{} exists: give --force to replace it", out.display())
}
