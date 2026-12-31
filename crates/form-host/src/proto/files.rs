use bsl_vm::{Arg, Execution, Value};

use super::query::QueryError;

struct Part<'a> {
    name: String,
    file: Option<String>,
    content: &'a [u8],
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn param(line: &str, key: &str) -> Option<String> {
    let at = line.find(&format!("{key}=\""))? + key.len() + 2;
    let end = line[at..].find('"')? + at;
    Some(line[at..end].to_string())
}

fn parts(body: &[u8]) -> Result<Vec<Part<'_>>, QueryError> {
    let bad = |what: &str| QueryError::Request(format!("files?cmd=SaveFileEx: {what}"));
    let first = find(body, b"\r\n", 0).ok_or_else(|| bad("no boundary"))?;
    let delim = &body[..first];
    if !delim.starts_with(b"--") || delim.len() < 3 {
        return Err(bad("no boundary"));
    }
    let mut sep = b"\r\n".to_vec();
    sep.extend_from_slice(delim);
    let mut out = Vec::new();
    let mut at = first + 2;
    loop {
        let head_end =
            find(body, b"\r\n\r\n", at).ok_or_else(|| bad("a part without its headers"))?;
        let head = String::from_utf8_lossy(&body[at..head_end]).to_string();
        let start = head_end + 4;
        let end = find(body, &sep, start).ok_or_else(|| bad("a part without its end"))?;
        let disposition = head
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("content-disposition:"))
            .ok_or_else(|| bad("a part without its disposition"))?;
        out.push(Part {
            name: param(disposition, "name").unwrap_or_default(),
            file: param(disposition, "filename"),
            content: &body[start..end],
        });
        let next = end + sep.len();
        if body[next..].starts_with(b"--") {
            return Ok(out);
        }
        at = next + 2;
    }
}

pub(super) fn save_file(ex: &mut Execution, body: &[u8]) -> Result<Vec<u8>, QueryError> {
    let parts = parts(body)?;
    let text = |name: &str| {
        parts
            .iter()
            .find(|p| p.name == name)
            .map(|p| String::from_utf8_lossy(p.content).to_string())
    };
    let file = parts
        .iter()
        .find(|p| p.name == "file" && p.file.is_some())
        .ok_or_else(|| QueryError::Request("files?cmd=SaveFileEx: no part file".into()))?;
    let storage = text("storageId").unwrap_or_default();
    let fail = |e: bsl_vm::Exception| QueryError::Unobserved(crate::proto::exc_text(&e));
    let owner = if storage.is_empty() {
        return Err(QueryError::Unobserved(
            "files?cmd=SaveFileEx without the identifier of a form".into(),
        ));
    } else {
        ex.construct_by_name(
            "УникальныйИдентификатор",
            &mut [Arg::Val(Value::from(storage.as_str()))],
        )
        .map_err(fail)?
    };
    let data = bsl_stdlib::values::new_binary_data(file.content.to_vec());
    let address = ex
        .call_global(
            "ПоместитьВоВременноеХранилище",
            &mut [Arg::Val(data), Arg::Val(owner)],
        )
        .map_err(fail)?;
    let address = match address {
        Value::String(s) => s.to_string_lossy(),
        _ => {
            return Err(QueryError::Unobserved(
                "the address of the temporary storage".into(),
            ));
        }
    };
    let mut out = vec![0xEF, 0xBB, 0xBF];
    out.extend_from_slice(address.as_bytes());
    Ok(out)
}

pub(super) fn string_answer(text: &str) -> Vec<u8> {
    let esc = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"xs:string\">{esc}</response>"
    )
    .into_bytes()
}

fn request_doc(body: &[u8]) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body))
        .map_err(|e| QueryError::Request(format!("files: {e}")))?;
    Ok(text.to_string())
}

fn fail(e: bsl_vm::Exception) -> QueryError {
    QueryError::Unobserved(crate::proto::exc_text(&e))
}

fn reference(ex: &mut Execution, local: &str, uuid: &str) -> Result<Value, QueryError> {
    let ty = ex
        .call_global(
            "ИзXMLТипа",
            &mut [Arg::Val(Value::from(local)), Arg::Val(Value::from(""))],
        )
        .map_err(fail)?;
    if matches!(ty, Value::Undefined) {
        return Err(QueryError::Unobserved(format!("files: the type {local}")));
    }
    ex.call_global(
        "XMLЗначение",
        &mut [Arg::Val(ty), Arg::Val(Value::from(uuid))],
    )
    .map_err(fail)
}

pub(super) fn file_url(ex: &mut Execution, body: &[u8]) -> Result<Vec<u8>, QueryError> {
    let text = request_doc(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(format!("files: {e}")))?;
    let child = |n: &str| {
        doc.root_element()
            .children()
            .find(|c| c.tag_name().name() == n)
    };
    let key = child("refOrKey").ok_or_else(|| QueryError::Request("files: no refOrKey".into()))?;
    let ty = key
        .attributes()
        .find(|a| a.name() == "type")
        .map(|a| a.value().rsplit(':').next().unwrap_or("").to_string())
        .unwrap_or_default();
    let field = child("field")
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string();
    let line = child("line").and_then(|n| n.text()).unwrap_or("");
    if field.is_empty() || line != "-1" || !ty.contains("Ref.") {
        return Err(QueryError::Unobserved(format!(
            "files?cmd=GetInfoBaseFileURL of {ty} {field} {line}"
        )));
    }
    let r = reference(ex, &ty, key.text().unwrap_or(""))?;
    let link = ex
        .call_global(
            "ПолучитьНавигационнуюСсылку",
            &mut [Arg::Val(r), Arg::Val(Value::from(field.as_str()))],
        )
        .map_err(fail)?;
    match link {
        Value::String(s) => Ok(string_answer(&s.to_string_lossy())),
        _ => Err(QueryError::Unobserved("files: the navigation link".into())),
    }
}

fn uuid_of_hex(hex: &str) -> Option<String> {
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (g4, g5, g3, g2, g1) = (
        &hex[0..4],
        &hex[4..16],
        &hex[16..20],
        &hex[20..24],
        &hex[24..32],
    );
    Some(format!("{g1}-{g2}-{g3}-{g4}-{g5}"))
}

fn linked_bytes(ex: &mut Execution, location: &str) -> Result<Vec<u8>, QueryError> {
    let unobserved = || QueryError::Unobserved(format!("files: the location {location}"));
    let rest = location
        .strip_prefix("e1cib/data/")
        .ok_or_else(unobserved)?;
    let (path, hex) = rest.split_once("?ref=").ok_or_else(unobserved)?;
    let mut parts = path.split('.');
    let (Some("Справочник"), Some(name), Some(field), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(unobserved());
    };
    let uuid = uuid_of_hex(hex).ok_or_else(unobserved)?;
    let r = reference(ex, &format!("CatalogRef.{name}"), &uuid)?;
    let stored = ex.get_member(&r, field).map_err(fail)?;
    let data = ex
        .call_method(&stored, "Получить", &mut [], true)
        .map_err(fail)?;
    bsl_stdlib::values::binary_data_bytes(&data)
        .map(<[u8]>::to_vec)
        .ok_or_else(unobserved)
}

pub struct LinkedData {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub file_name: &'static str,
    pub version: String,
}

pub fn linked_data(ex: &mut Execution, location: &str) -> Result<LinkedData, String> {
    let text = |e: QueryError| match e {
        QueryError::Unobserved(t)
        | QueryError::Request(t)
        | QueryError::Code(t)
        | QueryError::Rows(t) => t,
        other => format!("{other:?}"),
    };
    let bytes = linked_bytes(ex, location).map_err(text)?;
    if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Err(format!(
            "files: the content of {location} (not a JPEG picture)"
        ));
    }
    let path = location
        .strip_prefix("e1cib/data/")
        .and_then(|r| r.split_once("?ref="));
    let Some((path, hex)) = path else {
        return Err(format!("files: the location {location}"));
    };
    let name = path.split('.').nth(1).unwrap_or("");
    let uuid = uuid_of_hex(hex).ok_or_else(|| format!("files: the location {location}"))?;
    let r = reference(ex, &format!("CatalogRef.{name}"), &uuid).map_err(text)?;
    let version = match ex
        .get_member(&r, "ВерсияДанных")
        .map_err(|e| text(fail(e)))?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(format!("files: the data version of {location}")),
    };
    Ok(LinkedData {
        bytes,
        content_type: "image/jpeg",
        file_name: "picture.jpg",
        version,
    })
}

pub struct TempFile {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub file_name: String,
    pub attachment: bool,
    pub etag: String,
}

pub fn temp_storage_file(ex: &mut Execution, uuid: &str) -> Result<TempFile, String> {
    let address = format!("e1cib/tempstorage/{uuid}");
    let v = ex
        .call_global(
            "ПолучитьИзВременногоХранилища",
            &mut [bsl_vm::Arg::Val(Value::from(address.as_str()))],
        )
        .map_err(|e| format!("the temporary storage {address}: {}", super::exc_text(&e)))?;
    let of_picture = super::query::is_of(&v, "Картинка");
    let data;
    let bytes: &[u8] = if of_picture {
        data = picture_data(ex, &v).map_err(|e| format!("the picture of {address}: {e}"))?;
        bsl_stdlib::values::binary_data_bytes(&data).unwrap_or_default()
    } else {
        bsl_stdlib::values::binary_data_bytes(&v).ok_or_else(|| {
            format!("the value of the temporary storage {address} that is not binary data")
        })?
    };
    let svg = bytes
        .iter()
        .take(512)
        .collect::<Vec<_>>()
        .windows(4)
        .any(|w| w.iter().map(|b| **b).eq(*b"<svg"));
    let picture = |t: &'static str, ext: &str| (t, format!("picture.{ext}"), false);
    let (content_type, file_name, attachment) = if bytes.starts_with(b"\x89PNG") {
        picture("image/png", "png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        picture("image/jpeg", "jpg")
    } else if bytes.starts_with(b"GIF8") {
        picture("image/gif", "gif")
    } else if bytes.starts_with(b"BM") {
        picture("image/bmp", "bmp")
    } else if svg {
        picture("image/svg+xml", "svg")
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        ("application/octet-stream", "picture.ico".to_string(), true)
    } else if bytes.starts_with(&[1, 0, 0, 0]) && bytes.get(40..44) == Some(b" EMF") {
        ("application/octet-stream", "picture.emf".to_string(), true)
    } else if bytes.starts_with(&[0xd7, 0xcd, 0xc6, 0x9a]) || bytes.starts_with(&[1, 0, 9, 0]) {
        ("application/octet-stream", "picture.wmf".to_string(), true)
    } else if bytes.starts_with(b"PK\x03\x04") && of_picture {
        picture("application/zip", "zip")
    } else if bytes.starts_with(b"PK\x03\x04") {
        ("application/zip", "untitled".to_string(), false)
    } else if bytes.starts_with(b"%PDF") {
        ("application/pdf", "untitled".to_string(), false)
    } else {
        ("application/octet-stream", "untitled".to_string(), true)
    };
    let etag = appobj::md5(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(TempFile {
        bytes: bytes.to_vec(),
        content_type,
        file_name,
        attachment,
        etag,
    })
}

fn picture_data(ex: &mut Execution, v: &Value) -> Result<Value, String> {
    let transparent = bsl_stdlib::picture_bytes(v).is_some_and(|(_, transparent)| transparent);
    let data = ex
        .call_method(v, "ПолучитьДвоичныеДанные", &mut [], true)
        .map_err(|e| super::exc_text(&e))?;
    if transparent
        && bsl_stdlib::values::binary_data_bytes(&data).is_some_and(|b| !b.starts_with(b"GIF8"))
    {
        return Err("a transparent background".to_string());
    }
    Ok(data)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn zip_stored(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, QueryError> {
    let big = || QueryError::Unobserved("files: an archive of more than 4 GiB".into());
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = u32::try_from(out.len()).map_err(|_| big())?;
        let size = u32::try_from(data.len()).map_err(|_| big())?;
        let crc = crc32(data);
        let n = u16::try_from(name.len()).map_err(|_| big())?;
        let common = |v: &mut Vec<u8>| {
            v.extend_from_slice(&20u16.to_le_bytes());
            v.extend_from_slice(&0x0800u16.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(&0u32.to_le_bytes());
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&size.to_le_bytes());
            v.extend_from_slice(&size.to_le_bytes());
            v.extend_from_slice(&n.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central);
        central.extend_from_slice(&[0u8; 8]);
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let start = u32::try_from(out.len()).map_err(|_| big())?;
    let len = u32::try_from(central.len()).map_err(|_| big())?;
    let count = u16::try_from(files.len()).map_err(|_| big())?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

pub(super) fn archive(ex: &mut Execution, body: &[u8]) -> Result<Vec<u8>, QueryError> {
    let text = request_doc(body)?;
    let doc = xml_tree::parse(&text).map_err(|e| QueryError::Request(format!("files: {e}")))?;
    let root = doc.root_element();
    let storage = root
        .children()
        .find(|c| c.tag_name().name() == "storageId")
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string();
    let mut files = Vec::new();
    for d in root
        .children()
        .filter(|c| c.tag_name().name() == "filesDescr")
    {
        let get = |n: &str| {
            d.children()
                .find(|c| c.tag_name().name() == n)
                .and_then(|c| c.text())
                .unwrap_or("")
                .to_string()
        };
        let (name, location) = (get("name"), get("location"));
        let data = linked_bytes(ex, &location)?;
        files.push((name, data));
    }
    if files.is_empty() || storage.is_empty() {
        return Err(QueryError::Unobserved(
            "files?cmd=SaveFilesToArchive without files or a storage".into(),
        ));
    }
    let zip = zip_stored(&files)?;
    let owner = ex
        .construct_by_name(
            "УникальныйИдентификатор",
            &mut [Arg::Val(Value::from(storage.as_str()))],
        )
        .map_err(fail)?;
    let address = ex
        .call_global(
            "ПоместитьВоВременноеХранилище",
            &mut [
                Arg::Val(bsl_stdlib::values::new_binary_data(zip)),
                Arg::Val(owner),
            ],
        )
        .map_err(fail)?;
    match address {
        Value::String(s) => Ok(string_answer(&s.to_string_lossy())),
        _ => Err(QueryError::Unobserved(
            "files: the address of the archive".into(),
        )),
    }
}

pub(super) fn get_file(ex: &mut Execution, path: &str) -> Result<Vec<u8>, QueryError> {
    let address = path
        .strip_prefix("/e1cib/files/")
        .and_then(|a| a.strip_suffix("&cmd=GetFileEx"))
        .ok_or_else(|| QueryError::Request(format!("files: {path}")))?;
    let value = ex
        .call_global(
            "ПолучитьИзВременногоХранилища",
            &mut [Arg::Val(Value::from(address))],
        )
        .map_err(fail)?;
    bsl_stdlib::values::binary_data_bytes(&value)
        .map(<[u8]>::to_vec)
        .ok_or_else(|| {
            QueryError::Unobserved(
                "files: a value of the temporary storage that is no binary data".into(),
            )
        })
}

pub(super) fn get_from_temp_storage(
    ex: &mut Execution,
    cfg: &md_model::Configuration,
    path: &str,
) -> Result<String, QueryError> {
    let id = path
        .strip_prefix("/e1cib/files/")
        .and_then(|a| a.split(['?', '&']).next())
        .filter(|id| !id.is_empty())
        .ok_or_else(|| QueryError::Request(format!("files: {path}")))?;
    let address = format!("e1cib/tempstorage/{id}");
    let value = ex
        .call_global(
            "ПолучитьИзВременногоХранилища",
            &mut [Arg::Val(Value::from(address.as_str()))],
        )
        .map_err(fail)?;
    let mut body = String::new();
    super::call::write_typed(&mut body, ex, cfg, "response", &value, 1)?;
    let own = super::call::used_prefixes(&body, &["v8", "xs", "xsi"]);
    let body = body.replacen(
        "<response",
        &format!(
            "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"{own}"
        ),
        1,
    );
    Ok(format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>{body}"
    ))
}
