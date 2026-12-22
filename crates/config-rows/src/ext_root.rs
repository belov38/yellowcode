use brace::{Guid, Node};

use crate::Row;
use crate::cfe::{
    CasRowSource, CasTable, CfeError, MANIFEST_STORED_BYTES, by_name, hex, manifest_entries,
    read_manifest,
};
use crate::extensions::Extension;

pub const VERSION_AT: usize = 15;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VersionError {
    #[error("the root has no body of the configuration")]
    NoBody,
    #[error("the body of the root has another version ({version}, {values} values)")]
    OtherBody { version: String, values: usize },
    #[error("the position of Version in this body is not confirmed")]
    Unconfirmed,
    #[error("Version is not a string")]
    NotAString,
}

pub fn version(root: &Node) -> Result<String, VersionError> {
    let body = root.get(&[3, 1, 1]).ok_or(VersionError::NoBody)?;
    let values = body.as_list().map_or(0, <[Node]>::len);
    let head = body.at(0).and_then(Node::as_atom);
    if !matches!(
        (head, values),
        (Some("53"), 49) | (Some("55"), 51) | (Some("68"), 61) | (Some("76"), 77)
    ) {
        return Err(VersionError::OtherBody {
            version: head.unwrap_or("").to_owned(),
            values,
        });
    }
    body.at(VERSION_AT)
        .and_then(Node::as_str)
        .map(str::to_owned)
        .ok_or(VersionError::NotAString)
}

pub fn manifest_root_id(text: &[u8]) -> Option<Guid> {
    let text = std::str::from_utf8(text).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let spans = crate::cfe::top_level_values(text)?;
    let &[_, (start, end), _] = spans.as_slice() else {
        return None;
    };
    let second = text.get(start..end)?.strip_prefix('{')?.strip_suffix('}')?;
    let mut parts = second.splitn(3, ',');
    if parts.next()?.trim() != "2" {
        return None;
    }
    Guid::parse(parts.next()?.trim())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppliedVersion {
    Value(String),
    NeverApplied,
    UnsupportedBody { version: String, values: usize },
    UnconfirmedPosition,
    Unreadable(String),
}

impl AppliedVersion {
    pub fn value(&self) -> Option<&str> {
        match self {
            AppliedVersion::Value(v) => Some(v),
            _ => None,
        }
    }

    pub fn note(&self) -> Option<&'static str> {
        match self {
            AppliedVersion::Value(_) => None,
            AppliedVersion::NeverApplied => Some("never-applied"),
            AppliedVersion::UnsupportedBody { .. } => Some("unsupported-body"),
            AppliedVersion::UnconfirmedPosition => Some("unconfirmed-position"),
            AppliedVersion::Unreadable(_) => Some("unreadable-root"),
        }
    }
}

impl From<Result<String, VersionError>> for AppliedVersion {
    fn from(r: Result<String, VersionError>) -> AppliedVersion {
        match r {
            Ok(v) => AppliedVersion::Value(v),
            Err(VersionError::OtherBody { version, values }) => {
                AppliedVersion::UnsupportedBody { version, values }
            }
            Err(VersionError::Unconfirmed) => AppliedVersion::UnconfirmedPosition,
            Err(e @ (VersionError::NoBody | VersionError::NotAString)) => {
                AppliedVersion::Unreadable(e.to_string())
            }
        }
    }
}

const ROOT_STORED_BYTES: u64 = MANIFEST_STORED_BYTES;

pub fn applied_version(
    config_cas: &[Row],
    ext: &Extension,
    source: &mut dyn CasRowSource,
) -> Result<AppliedVersion, CfeError> {
    let unreadable = |why: &str| Ok(AppliedVersion::Unreadable(why.to_owned()));
    let Some(generation) = ext.generation else {
        return Ok(AppliedVersion::NeverApplied);
    };
    let rows = by_name(config_cas);
    let row = |digest: &[u8; 20]| {
        rows.get(&hex(digest))
            .and_then(|&i| config_cas.get(i).map(|r| (i, r.size)))
    };
    let Some((index, size)) = row(&generation) else {
        return unreadable("ConfigCAS has no manifest of the generation");
    };
    let text = match read_manifest(source, CasTable::ConfigCas, index, size) {
        Ok(text) => text,
        Err(e @ (CfeError::Io(_) | CfeError::Container(_))) => return Err(e),
        Err(e) => return Ok(AppliedVersion::Unreadable(e.to_string())),
    };
    let Some(root_id) = manifest_root_id(&text) else {
        return unreadable("the manifest has no root id");
    };
    let entries = match manifest_entries(&text) {
        Ok(entries) => entries,
        Err(e) => return Ok(AppliedVersion::Unreadable(e.to_string())),
    };
    let root_name = root_id.to_string();
    let Some((_, digest)) = entries
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&root_name))
    else {
        return unreadable("the manifest does not list its root");
    };
    let Some((index, size)) = row(digest) else {
        return unreadable("ConfigCAS has no row of the root");
    };
    if size > ROOT_STORED_BYTES {
        return unreadable("the root is longer than 1 MiB stored");
    }
    let root = match read_manifest(source, CasTable::ConfigCas, index, size) {
        Ok(text) => text,
        Err(e @ (CfeError::Io(_) | CfeError::Container(_))) => return Err(e),
        Err(_) => return unreadable("the root does not inflate within 4 MiB"),
    };
    match brace::parse_bytes(&root) {
        Ok(root) => Ok(version(&root).into()),
        Err(e) => Ok(AppliedVersion::Unreadable(format!("the root: {e}"))),
    }
}
