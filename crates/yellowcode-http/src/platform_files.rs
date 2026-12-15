use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use yellowcode_core::service::thin::{Digest, Sha256};
use yellowcode_server::thin::SystemFiles;

#[derive(Clone)]
struct HelpBook {
    zip: zip::ZipArchive<std::io::Cursor<Arc<[u8]>>>,
    by_lower: Arc<HashMap<String, usize>>,
}

const HELP_PAGE_MAX: u64 = 4 * 1024 * 1024;

const HELP_META_MAX: u64 = 16 * 1024 * 1024;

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
            Some("pictures" | "fonts" | "help")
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
                s.get("key")
                    .or_else(|| s.get("element"))
                    .and_then(|x| x.as_str()),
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
    let books: Mutex<HashMap<String, HelpBook>> = Mutex::new(HashMap::new());
    Ok(Arc::new(move |package: &str, file: &str| {
        if let Some(book) = package.strip_prefix("help-meta:") {
            let element = match file {
                "toc.json" => "PackBlock",
                "index.json" => "IndexPackBlock",
                "book.txt" => "Book",
                _ => return None,
            };
            let book = book.to_ascii_lowercase();
            let e = ["ru", "root"].iter().find_map(|lang| {
                index.get(&(format!("bin/{book}_{lang}.hbk"), element.to_owned()))
            })?;
            if e.size > HELP_META_MAX {
                return None;
            }
            let data = std::fs::read(root.join(&e.path)).ok()?;
            let hex: String = Sha256::digest(&data)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            return (data.len() as u64 == e.size && hex == e.sha256).then_some(data);
        }
        if let Some(book) = package.strip_prefix("help:") {
            let book = book.to_ascii_lowercase();
            let e = ["ru", "root"].iter().find_map(|lang| {
                index.get(&(format!("bin/{book}_{lang}.hbk"), "FileStorage".to_owned()))
            })?;
            let mut hb = {
                let mut books = books.lock().unwrap_or_else(|p| p.into_inner());
                match books.get(&e.path) {
                    Some(b) => b.clone(),
                    None => {
                        let data = std::fs::read(root.join(&e.path)).ok()?;
                        let hex: String = Sha256::digest(&data)
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect();
                        if data.len() as u64 != e.size || hex != e.sha256 {
                            return None;
                        }
                        let bytes: Arc<[u8]> = data.into();
                        let z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
                        let mut by_lower = HashMap::with_capacity(z.len());
                        for (i, name) in z.file_names().enumerate() {
                            if let Ok(name) = name {
                                by_lower.entry(name.to_ascii_lowercase()).or_insert(i);
                            }
                        }
                        let b = HelpBook {
                            zip: z,
                            by_lower: Arc::new(by_lower),
                        };
                        books.insert(e.path.clone(), b.clone());
                        b
                    }
                }
            };
            let idx = hb
                .zip
                .index_for_name(file)
                .or_else(|| hb.by_lower.get(&file.to_ascii_lowercase()).copied())?;
            let member = hb.zip.by_index(idx).ok()?;
            if member.size() > HELP_PAGE_MAX {
                return None;
            }
            let mut out = Vec::new();
            std::io::Read::read_to_end(
                &mut std::io::Read::take(member, HELP_PAGE_MAX + 1),
                &mut out,
            )
            .ok()?;
            return (out.len() as u64 <= HELP_PAGE_MAX).then_some(out);
        }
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
