use crate::body;
use crate::session::{OsRandom, RandomSource, Session, SessionError};
use crate::value::Ref;

const ROOT: &str = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">";

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn file_url_request(r: &Ref, field: &str) -> String {
    format!(
        "{ROOT}<refOrKey xmlns:d2p1=\"{}\" xsi:type=\"d2p1:{}\">{}</refOrKey><field>{}</field><line>-1</line></request>",
        r.type_name().ns(),
        escape(r.type_name().local()),
        r.uuid(),
        escape(field)
    )
}

pub fn archive_request(storage_id: &str, files: &[(String, String)]) -> String {
    let mut s = format!(
        "{ROOT}<storageId xsi:type=\"xs:string\">{}</storageId>",
        escape(storage_id)
    );
    for (name, location) in files {
        s.push_str(&format!(
            "<filesDescr><name>{}</name><location>{}</location></filesDescr>",
            escape(name),
            escape(location)
        ));
    }
    s.push_str("</request>");
    s
}

pub fn read_string_answer(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)).ok()?;
    let doc = roxmltree::Document::parse(text).ok()?;
    let root = doc.root_element();
    (root.tag_name().name() == "response").then(|| root.text().unwrap_or("").to_string())
}

fn uuid_text(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

pub fn encode_name(path: &str) -> String {
    let mut out = String::with_capacity(path.len() * 3);
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn save_file_body(
    boundary: &str,
    storage_id: &str,
    prefix: &str,
    path: &str,
    data: &[u8],
) -> Vec<u8> {
    let b = format!("--uuid{boundary}\r\n");
    let mut out = Vec::with_capacity(data.len() + 512);
    for (name, value) in [("storageId", storage_id), ("seanceParamPrefix", prefix)] {
        out.extend_from_slice(b.as_bytes());
        out.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    out.extend_from_slice(b.as_bytes());
    out.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: Content-Type\r\n\r\n",
            encode_name(path)
        )
        .as_bytes(),
    );
    out.extend_from_slice(data);
    out.extend_from_slice(format!("\r\n--uuid{boundary}--\r\n").as_bytes());
    out
}

pub fn read_save_answer(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)).ok()?;
    let text = text.trim();
    text.starts_with("e1cib/tempstorage/")
        .then(|| text.to_string())
}

pub fn temp_storage_path(address: &str) -> Result<String, SessionError> {
    let rest = address
        .strip_prefix("e1cib/tempstorage/")
        .ok_or_else(|| SessionError::Step {
            step: "files/GetFromTempStorage",
            status: 0,
            message: format!("not a temporary storage address: {address}"),
            causes: Vec::new(),
        })?;
    let id = rest.split('?').next().unwrap_or("");
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || id.contains('%')
        || id.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(SessionError::Step {
            step: "files/GetFromTempStorage",
            status: 0,
            message: format!("invalid temporary storage identifier: {address}"),
            causes: Vec::new(),
        });
    }
    Ok(format!("/e1cib/files/{id}?cmd=GetFromTempStorage"))
}

pub fn read_temp_storage_answer(body: &[u8]) -> Option<crate::RawValue> {
    let text = std::str::from_utf8(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)).ok()?;
    let doc = roxmltree::Document::parse(text).ok()?;
    let root = doc.root_element();
    (root.tag_name().name() == "response").then(|| crate::xml::raw_value_of(root))
}

impl<R: RandomSource> Session<R> {
    pub fn get_from_temp_storage(
        &mut self,
        address: &str,
    ) -> Result<crate::RawValue, SessionError> {
        let path = temp_storage_path(address)?;
        let h = self.headers("application/xml", false, false);
        let resp = self.step("files/GetFromTempStorage", "GET", &path, &h, &[], &[200])?;
        let text = Self::decoded(&resp)?;
        read_temp_storage_answer(&text).ok_or_else(|| SessionError::Step {
            step: "files/GetFromTempStorage",
            status: resp.status,
            message: format!(
                "not an XML response value: {}",
                String::from_utf8_lossy(&text)
            ),
            causes: Vec::new(),
        })
    }
    pub fn file_url(&mut self, r: &Ref, field: &str) -> Result<String, SessionError> {
        let body = body::zstd_compress(file_url_request(r, field).as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "files/GetInfoBaseFileURL",
            "POST",
            "/e1cib/files?cmd=GetInfoBaseFileURL",
            &h,
            &body,
            &[200],
        )?;
        let text = Self::decoded(&resp)?;
        read_string_answer(&text).ok_or_else(|| SessionError::Step {
            step: "files/GetInfoBaseFileURL",
            status: resp.status,
            message: format!("not a string answer: {}", String::from_utf8_lossy(&text)),
            causes: Vec::new(),
        })
    }

    pub fn files_archive(&mut self, files: &[(String, String)]) -> Result<Vec<u8>, SessionError> {
        let mut id = [0u8; 16];
        OsRandom.fill(&mut id)?;
        let body = body::zstd_compress(archive_request(&uuid_text(id), files).as_bytes());
        let h = self.headers("application/xml", false, true);
        let resp = self.step(
            "files/SaveFilesToArchive",
            "PUT",
            "/e1cib/files?cmd=SaveFilesToArchive",
            &h,
            &body,
            &[200],
        )?;
        let text = Self::decoded(&resp)?;
        let address = read_string_answer(&text)
            .filter(|a| a.starts_with("e1cib/tempstorage/"))
            .ok_or_else(|| SessionError::Step {
                step: "files/SaveFilesToArchive",
                status: resp.status,
                message: format!("not an address: {}", String::from_utf8_lossy(&text)),
                causes: Vec::new(),
            })?;
        let path = format!("/e1cib/files/{address}&cmd=GetFileEx");
        let h = self.headers("*/*", false, false);
        let resp = self.step("files/GetFileEx", "GET", &path, &h, &[], &[200])?;
        Self::decoded(&resp)
    }

    pub fn put_file(
        &mut self,
        storage_id: &str,
        path: &str,
        data: &[u8],
    ) -> Result<String, SessionError> {
        let (mut b, mut p) = ([0u8; 16], [0u8; 16]);
        OsRandom.fill(&mut b)?;
        OsRandom.fill(&mut p)?;
        let (boundary, prefix) = (uuid_text(b), uuid_text(p));
        let body = body::zstd_compress(&save_file_body(&boundary, storage_id, &prefix, path, data));
        let mut h = self.headers("*/*", false, false);
        h.push((
            "Content-Type".into(),
            format!("multipart/form-data; boundary=uuid{boundary}"),
        ));
        h.push(("Content-Encoding".into(), "zstd".into()));
        let resp = self.step(
            "files/SaveFileEx",
            "POST",
            "/e1cib/files?cmd=SaveFileEx",
            &h,
            &body,
            &[200],
        )?;
        let text = Self::decoded(&resp)?;
        read_save_answer(&text).ok_or_else(|| SessionError::Step {
            step: "files/SaveFileEx",
            status: resp.status,
            message: format!(
                "not an address of the temporary storage: {}",
                String::from_utf8_lossy(&text)
            ),
            causes: Vec::new(),
        })
    }
}
