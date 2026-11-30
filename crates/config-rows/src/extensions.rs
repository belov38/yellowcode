use brace::Guid;
use brace::binary::{Atom, AtomValue, BinNode, ReadLimits, Reader};

use crate::Row;

pub const ZIPPED_BYTES: usize = 16 << 10;

const LOCAL_STRING: &str = "87024738-fc2a-4436-ada1-df79d395c424";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionsInfoRow {
    pub id: [u8; 16],
    pub order: i64,
    pub name: String,
    pub purpose: i64,
    pub scope: i64,
    pub zipped_info: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    pub id: Guid,
    pub name: String,
    pub order: i64,
    pub purpose: i64,
    pub scope: i64,
    pub generation: Option<[u8; 20]>,
    pub active: bool,
    pub safe_mode: bool,
    pub security_profile: String,
    pub unsafe_action_warnings: bool,
    pub synonym: Vec<(String, String)>,
    pub pending: bool,
    pub version: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ExtensionsError {
    #[error("ExtensionZippedInfo: more than {ZIPPED_BYTES} bytes")]
    TooLong,
    #[error("ExtensionZippedInfo: a malformed stream")]
    Malformed,
    #[error("ExtensionZippedInfo: unsupported {0}")]
    Unsupported(&'static str),
}

pub fn ref_guid(id: &[u8; 16]) -> Guid {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&id[12..]);
    b[4..6].copy_from_slice(&id[10..12]);
    b[6..8].copy_from_slice(&id[8..10]);
    b[8..].copy_from_slice(&id[..8]);
    Guid::from_bytes(b)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZippedInfo {
    pub hash: [u8; 20],
    pub unsafe_action_warnings: bool,
    pub block: [u8; 8],
    pub safe_mode: bool,
    pub security_profile: String,
    pub synonym: Vec<(String, String)>,
    pub active: bool,
    pub version: String,
    pub main_roles: bool,
}

impl ZippedInfo {
    pub fn generation(&self) -> Option<[u8; 20]> {
        (self.hash != [0; 20]).then_some(self.hash)
    }
}

fn flag(atom: &Atom, what: &'static str) -> Result<bool, ExtensionsError> {
    atom.as_bool().ok_or(ExtensionsError::Unsupported(what))
}

fn narrow<const N: usize>(atom: &Atom, what: &'static str) -> Result<[u8; N], ExtensionsError> {
    match atom.value() {
        AtomValue::Narrow(raw) => raw
            .as_slice()
            .try_into()
            .map_err(|_| ExtensionsError::Unsupported(what)),
        _ => Err(ExtensionsError::Unsupported(what)),
    }
}

fn local_string(text: &str) -> Result<Vec<(String, String)>, ExtensionsError> {
    let bad = || ExtensionsError::Unsupported("synonym");
    let node = brace::parse(text).map_err(|_| bad())?;
    let Some([sharp, ty, pairs]) = node.as_list() else {
        return Err(bad());
    };
    if sharp.as_str() != Some("#") || ty.as_atom() != Some(LOCAL_STRING) {
        return Err(bad());
    }
    let Some([count, rest @ ..]) = pairs.as_list() else {
        return Err(bad());
    };
    let n = usize::try_from(count.as_u32().ok_or_else(bad)?).map_err(|_| bad())?;
    if Some(rest.len()) != n.checked_mul(2) {
        return Err(bad());
    }
    rest.as_chunks::<2>()
        .0
        .iter()
        .map(|[lang, text]| {
            Ok((
                lang.as_str().ok_or_else(bad)?.to_owned(),
                text.as_str().ok_or_else(bad)?.to_owned(),
            ))
        })
        .collect()
}

pub fn zipped_list(bytes: &[u8]) -> Result<Vec<BinNode>, ExtensionsError> {
    if bytes.len() > ZIPPED_BYTES {
        return Err(ExtensionsError::TooLong);
    }
    let mut reader = Reader::new(bytes);
    reader
        .set_depth_limit(32)
        .map_err(|_| ExtensionsError::Malformed)?;
    reader.begin_budget(ReadLimits {
        atom_bytes: ZIPPED_BYTES as u64,
        retained_bytes: ZIPPED_BYTES as u64,
        nodes: 1024,
    });
    let Some(BinNode::List(body)) = reader
        .read_value()
        .map_err(|_| ExtensionsError::Malformed)?
    else {
        return Err(ExtensionsError::Malformed);
    };
    if reader
        .next_event()
        .map_err(|_| ExtensionsError::Malformed)?
        .is_some()
    {
        return Err(ExtensionsError::Malformed);
    }
    Ok(body)
}

pub fn zipped_info(bytes: &[u8]) -> Result<ZippedInfo, ExtensionsError> {
    let body = zipped_list(bytes)?;
    let [
        BinNode::Atom(version),
        BinNode::List(locator),
        BinNode::Atom(warnings),
        BinNode::Atom(block),
        BinNode::Atom(safe_mode),
        BinNode::Atom(profile),
        BinNode::Atom(synonym),
        BinNode::Atom(version_text),
        BinNode::Atom(active),
        BinNode::Atom(main_roles),
    ] = body.as_slice()
    else {
        return Err(ExtensionsError::Unsupported("layout"));
    };
    let [BinNode::Atom(key_version), BinNode::Atom(key)] = locator.as_slice() else {
        return Err(ExtensionsError::Unsupported("generation locator"));
    };
    if version.as_int() != Some(2) || key_version.as_int() != Some(1) {
        return Err(ExtensionsError::Unsupported("version"));
    }
    let hash: [u8; 20] = narrow(key, "generation")?;
    let block: [u8; 8] = narrow(block, "block")?;
    let version = version_text
        .as_str()
        .ok_or(ExtensionsError::Unsupported("version text"))?;
    let security_profile = profile
        .as_str()
        .ok_or(ExtensionsError::Unsupported("security profile"))?;
    let synonym = synonym
        .as_str()
        .ok_or(ExtensionsError::Unsupported("synonym"))?;
    Ok(ZippedInfo {
        hash,
        unsafe_action_warnings: flag(warnings, "unsafe action warnings")?,
        block,
        safe_mode: flag(safe_mode, "safe mode")?,
        security_profile,
        synonym: local_string(&synonym)?,
        active: flag(active, "activity")?,
        version,
        main_roles: flag(main_roles, "main roles")?,
    })
}

pub(crate) fn save_prefix(id: &Guid) -> String {
    format!("{id}__")
}

pub fn extension(
    row: &ExtensionsInfoRow,
    config_cas_save: &[Row],
) -> Result<Extension, ExtensionsError> {
    let z = zipped_info(&row.zipped_info)?;
    let id = ref_guid(&row.id);
    let manifest = format!("{}configinfo", save_prefix(&id));
    Ok(Extension {
        id,
        name: row.name.clone(),
        order: row.order,
        purpose: row.purpose,
        scope: row.scope,
        generation: z.generation(),
        active: z.active,
        safe_mode: z.safe_mode,
        security_profile: z.security_profile,
        unsafe_action_warnings: z.unsafe_action_warnings,
        synonym: z.synonym,
        version: z.version,
        pending: config_cas_save
            .iter()
            .any(|r| r.name.eq_ignore_ascii_case(&manifest)),
    })
}

pub fn list_extensions(
    rows: &[ExtensionsInfoRow],
    config_cas_save: &[Row],
) -> Result<Vec<Extension>, ExtensionsError> {
    let mut list = rows
        .iter()
        .map(|row| extension(row, config_cas_save))
        .collect::<Result<Vec<_>, _>>()?;
    list.sort_by_key(|e| e.order);
    Ok(list)
}

pub fn find_extension<'a>(list: &'a [Extension], name: &str) -> Option<&'a Extension> {
    let want = name.to_lowercase();
    list.iter().find(|e| e.name.to_lowercase() == want)
}
