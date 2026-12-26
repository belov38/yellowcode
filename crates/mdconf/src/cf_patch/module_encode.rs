use v8cont::{
    Container, EntrySpec, NewEntry, StorageVer, V8Time, VecData, WriteOptions, build_container,
    write_container,
};

use crate::{Error, Result};

const BOM: &[u8] = b"\xef\xbb\xbf";
const DEFAULT_MODULE_INFO: &[u8] = b"\xef\xbb\xbf{3,1,0,\"\",0}";

pub(crate) fn normalize_bsl_with_bom(bytes: &[u8], label: &str) -> Result<Vec<u8>> {
    let body = bytes.strip_prefix(BOM).unwrap_or(bytes);
    if std::str::from_utf8(body).is_err() {
        return Err(Error::Build {
            object: label.into(),
            path: "module".into(),
            what: "module file is not valid UTF-8".into(),
        });
    }
    if bytes.starts_with(BOM) {
        Ok(bytes.to_vec())
    } else {
        let mut out = Vec::with_capacity(BOM.len() + bytes.len());
        out.extend_from_slice(BOM);
        out.extend_from_slice(bytes);
        Ok(out)
    }
}

pub(crate) fn encode_separate_module(
    entry_name: &str,
    base_stored: Option<&[u8]>,
    bsl_bytes: &[u8],
    now: V8Time,
) -> Result<Vec<u8>> {
    let with_bom = normalize_bsl_with_bom(bsl_bytes, entry_name)?;
    if let Some(existing) = base_stored {
        return mdconf_core::build::module_entry(existing, &with_bom, Some(now)).map_err(
            |e| match e {
                Error::Format { entry, what } if entry.is_empty() => Error::Format {
                    entry: entry_name.into(),
                    what,
                },
                other => other,
            },
        );
    }
    let entries = [
        NewEntry {
            name: "info".into(),
            ctime: now,
            mtime: now,
            attrs: 0,
            data: Some(DEFAULT_MODULE_INFO.to_vec()),
        },
        NewEntry {
            name: "text".into(),
            ctime: now,
            mtime: now,
            attrs: 0,
            data: Some(with_bom),
        },
    ];
    let nested = build_container(&entries, &WriteOptions::nested())?;
    zraw::deflate(&nested, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: entry_name.into(),
        source,
    })
}

pub(crate) fn encode_form_module(
    entry_name: &str,
    base_stored: &[u8],
    bsl_bytes: &[u8],
    now: V8Time,
) -> Result<Vec<u8>> {
    let with_bom = normalize_bsl_with_bom(bsl_bytes, entry_name)?;
    let inflated =
        zraw::inflate(base_stored, zraw::DEFAULT_LIMIT).map_err(|source| Error::Deflate {
            entry: entry_name.into(),
            source,
        })?;

    if let Ok(container) = Container::open(inflated.as_slice())
        && container.find("form").is_some()
    {
        let mut specs = Vec::with_capacity(container.entries().len() + 1);
        let mut data = Vec::with_capacity(container.entries().len() + 1);
        let mut replaced = false;
        for e in container.entries() {
            let bytes = if e.name == "module" {
                replaced = true;
                with_bom.clone()
            } else {
                container.read_data(e)?
            };
            specs.push(EntrySpec {
                name: e.name.clone(),
                ctime: now,
                mtime: now,
                attrs: e.attrs,
                data_len: if e.name == "module" {
                    Some(bytes.len() as u64)
                } else {
                    e.data_addr.map(|_| bytes.len() as u64)
                },
            });
            data.push(bytes);
        }
        if !replaced {
            specs.push(EntrySpec {
                name: "module".into(),
                ctime: now,
                mtime: now,
                attrs: 0,
                data_len: Some(with_bom.len() as u64),
            });
            data.push(with_bom);
        }
        let opts = WriteOptions {
            format: container.format(),
            toc_page_min: 0,
            storage_ver: StorageVer::Fixed(container.header().storage_ver),
        };
        let mut out = Vec::with_capacity(inflated.len() + bsl_bytes.len());
        write_container(&mut out, &specs, &mut VecData(&data), &opts)?;
        return zraw::deflate(&out, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
            entry: entry_name.into(),
            source,
        });
    }

    let mut doc = brace::parse_doc(&inflated).map_err(|e| Error::Format {
        entry: entry_name.into(),
        what: format!("form entry is not a valid brace document: {e}"),
    })?;
    let text_no_bom = std::str::from_utf8(with_bom.strip_prefix(BOM).unwrap_or(&with_bom))
        .map_err(|_| Error::Build {
            object: entry_name.into(),
            path: "form module".into(),
            what: "form module is not valid UTF-8".into(),
        })?;
    if !matches!(
        doc.root.get(&[0]).and_then(brace::Node::text),
        Some("2" | "3" | "4")
    ) {
        return Err(Error::Format {
            entry: entry_name.into(),
            what: "managed form document does not have a supported outer version (2, 3, or 4)"
                .into(),
        });
    }
    let slot = doc.root.get_mut(&[2]).ok_or_else(|| Error::Format {
        entry: entry_name.into(),
        what: "managed form document has no module slot [2]".into(),
    })?;
    if !matches!(slot, brace::Node::Str(_)) {
        return Err(Error::Format {
            entry: entry_name.into(),
            what: "managed form module slot [2] is not a string".into(),
        });
    }
    *slot = brace::Node::str(text_no_bom);
    let encoded = brace::write_doc(&doc);
    zraw::deflate(&encoded, zraw::LEVEL_1C).map_err(|source| Error::Deflate {
        entry: entry_name.into(),
        source,
    })
}
