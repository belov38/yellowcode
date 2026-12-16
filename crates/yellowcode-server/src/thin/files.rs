use bsl_vm::{BslDate, Number};
use bsl_vm::{FileSystem, FsError, FsErrorKind, FsStat};
use std::path::{Component, Path, PathBuf};

pub const DIR_NAME: &str = "yellowcode-temp";

pub struct DirFs {
    root: PathBuf,
    shown: String,
}

impl DirFs {
    pub fn at_start(base_dir: &Path) -> std::io::Result<DirFs> {
        let dir = base_dir.join(DIR_NAME);
        match std::fs::symlink_metadata(&dir) {
            Ok(m) if !m.is_dir() || m.file_type().is_symlink() => std::fs::remove_file(&dir)?,
            Ok(_) => std::fs::remove_dir_all(&dir)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        std::fs::create_dir_all(&dir)?;
        DirFs::new(&dir)
    }

    pub fn new(dir: &Path) -> std::io::Result<DirFs> {
        let root = dir.canonicalize()?;
        let mut shown = root.to_string_lossy().into_owned();
        if !shown.ends_with(std::path::MAIN_SEPARATOR) {
            shown.push(std::path::MAIN_SEPARATOR);
        }
        Ok(DirFs { root, shown })
    }

    fn inside(&self, path: &str) -> Result<PathBuf, FsError> {
        let p = Path::new(path);
        let lexical = p.is_absolute()
            && !p.components().any(|c| matches!(c, Component::ParentDir))
            && p.starts_with(&self.root);
        if !lexical {
            return Err(self.denied(path));
        }
        let mut probe = p.to_path_buf();
        loop {
            match std::fs::canonicalize(&probe) {
                Ok(real) => {
                    if real.starts_with(&self.root) {
                        return Ok(p.to_path_buf());
                    }
                    return Err(self.denied(path));
                }
                Err(_) if std::fs::symlink_metadata(&probe).is_ok() => {
                    return Err(self.denied(path));
                }
                Err(_) => {
                    if !probe.pop() {
                        return Err(self.denied(path));
                    }
                }
            }
        }
    }

    fn denied(&self, path: &str) -> FsError {
        eprintln!(
            "thin-file-denied {path}: outside the directory of the files of the server {}",
            self.shown
        );
        FsError {
            kind: FsErrorKind::AccessDenied,
            path: path.to_owned(),
        }
    }
}

fn io(kind: std::io::ErrorKind, path: &str, parent_missing: bool) -> FsError {
    FsError {
        kind: match kind {
            std::io::ErrorKind::NotFound if parent_missing => FsErrorKind::DirNotFound,
            std::io::ErrorKind::NotFound => FsErrorKind::NotFound,
            _ => FsErrorKind::AccessDenied,
        },
        path: path.to_owned(),
    }
}

fn parent_missing(p: &Path) -> bool {
    p.parent().is_some_and(|d| !d.is_dir())
}

fn utc(t: std::time::SystemTime) -> BslDate {
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    BslDate::from_parts(1970, 1, 1, 0, 0, 0).map_or(BslDate::EMPTY, |e| {
        e.add_seconds(&Number::from_i64(i64::try_from(secs).unwrap_or(0)))
    })
}

fn mask_matches(mask: &str, name: &str) -> bool {
    fn glob(m: &[char], n: &[char]) -> bool {
        match (m.split_first(), n.split_first()) {
            (None, None) => true,
            (Some(('*', mr)), _) => {
                glob(mr, n) || n.split_first().is_some_and(|(_, nr)| glob(m, nr))
            }
            (Some(('?', mr)), Some((_, nr))) => glob(mr, nr),
            (Some((a, mr)), Some((b, nr))) => a == b && glob(mr, nr),
            _ => false,
        }
    }
    let fold = |s: &str| -> Vec<char> { s.chars().flat_map(char::to_lowercase).collect() };
    let mask = if mask == "*.*" { "*" } else { mask };
    if let Some(bare) = mask.strip_suffix('.')
        && !name.contains('.')
        && glob(&fold(bare), &fold(name))
    {
        return true;
    }
    glob(&fold(mask), &fold(name))
}

fn walk(dir: &Path, mask: &str, recursive: bool, out: &mut Vec<String>) -> std::io::Result<()> {
    let mut entries: Vec<std::fs::DirEntry> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_uppercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let ty = e.file_type()?;
        if mask_matches(mask, &name) {
            out.push(e.path().to_string_lossy().into_owned());
        }
        if recursive && ty.is_dir() && !ty.is_symlink() {
            walk(&e.path(), mask, recursive, out)?;
        }
    }
    Ok(())
}

impl FileSystem for DirFs {
    fn temp_dir(&self) -> String {
        self.shown.clone()
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        let p = self.inside(path)?;
        if p.is_dir() {
            return Err(io(std::io::ErrorKind::PermissionDenied, path, false));
        }
        std::fs::read(&p).map_err(|e| io(e.kind(), path, parent_missing(&p)))
    }

    fn write(&self, path: &str, data: &[u8], append: bool) -> Result<(), FsError> {
        use std::io::Write;
        let p = self.inside(path)?;
        if parent_missing(&p) {
            return Err(io(std::io::ErrorKind::NotFound, path, true));
        }
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(&p)
            .map_err(|e| io(e.kind(), path, false))?;
        f.write_all(data).map_err(|e| io(e.kind(), path, false))
    }

    fn stat(&self, path: &str) -> Result<Option<FsStat>, FsError> {
        let Ok(p) = self.inside(path) else {
            return Ok(None);
        };
        Ok(std::fs::metadata(&p).ok().map(|m| FsStat {
            is_dir: m.is_dir(),
            size: if m.is_dir() { 0 } else { m.len() },
            modified_utc: m.modified().map_or(BslDate::EMPTY, utc),
        }))
    }

    fn path_key(&self, path: &str) -> Option<String> {
        let p = self.inside(path).ok()?;
        Some(
            std::fs::canonicalize(&p)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned(),
        )
    }

    fn remove(&self, path: &str, mask: Option<&str>) -> Result<(), FsError> {
        let p = self.inside(path)?;
        if p == self.root && mask.is_none() {
            return Err(self.denied(path));
        }
        match mask {
            None => {
                let m = std::fs::symlink_metadata(&p)
                    .map_err(|e| io(e.kind(), path, parent_missing(&p)))?;
                if m.is_dir() && !m.file_type().is_symlink() {
                    std::fs::remove_dir_all(&p)
                } else {
                    std::fs::remove_file(&p)
                }
                .map_err(|e| io(e.kind(), path, false))
            }
            Some(mask) => {
                let entries = std::fs::read_dir(&p).map_err(|e| io(e.kind(), path, false))?;
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if !mask_matches(mask, &name) {
                        continue;
                    }
                    let shown = e.path().to_string_lossy().into_owned();
                    let ty = e.file_type().map_err(|err| io(err.kind(), &shown, false))?;
                    if ty.is_dir() && !ty.is_symlink() {
                        std::fs::remove_dir_all(e.path())
                    } else {
                        std::fs::remove_file(e.path())
                    }
                    .map_err(|err| io(err.kind(), &shown, false))?;
                }
                Ok(())
            }
        }
    }

    fn create_dir(&self, path: &str) -> Result<(), FsError> {
        let p = self.inside(path)?;
        std::fs::create_dir_all(&p).map_err(|e| io(e.kind(), path, false))?;
        self.inside(path).map(|_| ())
    }

    fn list(&self, dir: &str, mask: &str, recursive: bool) -> Result<Vec<String>, FsError> {
        let p = self.inside(dir)?;
        if !p.is_dir() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        walk(&p, mask, recursive, &mut out).map_err(|e| io(e.kind(), dir, false))?;
        Ok(out)
    }
}
