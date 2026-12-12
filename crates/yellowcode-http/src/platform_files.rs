use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yellowcode_core::service::thin::{Digest, Sha256};
use yellowcode_server::thin::SystemFiles;

const BUILD: &str = "8.5.1.1529";

struct Entry {
    path: String,
    size: u64,
    sha256: String,
}

fn safe(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains(':')
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

pub(crate) fn system_files(dir: &Path) -> Result<SystemFiles, String> {
    let manifest = dir.join("manifest.json");
    let text = std::fs::read(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let v: serde_json::Value =
        serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", manifest.display()))?;
    if v.get("version").and_then(|x| x.as_str()) != Some(BUILD) {
        return Err(format!(
            "{}: the platform data of another build (not {BUILD})",
            manifest.display()
        ));
    }
    let files = v
        .get("files")
        .and_then(|f| f.as_array())
        .ok_or_else(|| format!("{}: no files", manifest.display()))?;
    let mut index: HashMap<(String, String), Entry> = HashMap::new();
    for f in files {
        if !matches!(
            f.get("kind").and_then(|k| k.as_str()),
            Some("pictures" | "fonts")
        ) {
            continue;
        }
        let (Some(path), Some(size), Some(sha256)) = (
            f.get("path").and_then(|x| x.as_str()),
            f.get("size").and_then(|x| x.as_u64()),
            f.get("sha256").and_then(|x| x.as_str()),
        ) else {
            return Err(format!("{}: a broken entry", manifest.display()));
        };
        if !safe(path) {
            return Err(format!("{}: unsafe path {path}", manifest.display()));
        }
        for s in f
            .get("sources")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
        {
            if let (Some(file), Some(key)) = (
                s.get("file").and_then(|x| x.as_str()),
                s.get("key").and_then(|x| x.as_str()),
            ) {
                index
                    .entry((file.to_owned(), key.to_owned()))
                    .or_insert(Entry {
                        path: path.to_owned(),
                        size,
                        sha256: sha256.to_ascii_lowercase(),
                    });
            }
        }
    }
    let root: PathBuf = dir.to_path_buf();
    Ok(Arc::new(move |package: &str, file: &str| {
        let bundle = if package == "core" { "core85" } else { package };
        let e = ["ru", "root"]
            .iter()
            .find_map(|lang| index.get(&(format!("bin/{bundle}_{lang}.res"), file.to_owned())))?;
        let data = std::fs::read(root.join(&e.path)).ok()?;
        let hex: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        (data.len() as u64 == e.size && hex == e.sha256).then_some(data)
    }))
}
