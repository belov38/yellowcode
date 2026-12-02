use crate::body;
use crate::session::{RandomSource, Session, SessionError};
use crate::xml::escape_text;
use roxmltree::Document;

const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetFileType {
    Pdf,
    Xlsx,
    Xls,
    Ods,
    Docx,
}

impl SheetFileType {
    pub fn wire(self) -> &'static str {
        match self {
            SheetFileType::Pdf => "PDF",
            SheetFileType::Xlsx => "XLSX",
            SheetFileType::Xls => "XLS",
            SheetFileType::Ods => "ODS",
            SheetFileType::Docx => "DOCX",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            SheetFileType::Pdf => "pdf",
            SheetFileType::Xlsx => "xlsx",
            SheetFileType::Xls => "xls",
            SheetFileType::Ods => "ods",
            SheetFileType::Docx => "docx",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paper {
    #[default]
    A4,
    A3,
    A5,
    Letter,
    Legal,
}

impl Paper {
    pub fn size(self) -> (&'static str, u32, u32) {
        match self {
            Paper::A4 => ("A4", 2100, 2970),
            Paper::A3 => ("A3", 2970, 4200),
            Paper::A5 => ("A5", 1480, 2100),
            Paper::Letter => ("Letter", 2159, 2794),
            Paper::Legal => ("Legal", 2159, 3556),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SheetFileError {
    #[error("moxel/write: XML parse error: {0}")]
    Parse(String),
    #[error("moxel/write: the server wrote {0} files, one was asked")]
    Count(usize),
    #[error("moxel/write: the address of the file is not one of the server: {0:?}")]
    Location(String),
    #[error("moxel/write: the server gave an empty file")]
    Empty,
}

pub fn write_request(
    remote_key: &str,
    fid: &str,
    position: usize,
    file_name: &str,
    file_type: SheetFileType,
) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" \
xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><rKey>{}</rKey><formuuid>{}</formuuid>\
<props sinDesc=\"0\" sin=\"0\" seq=\"0\"/><path>{position}</path><fileName>{}</fileName>\
<fileType>{}</fileType><fse>false</fse></request>",
        escape_text(remote_key),
        escape_text(fid),
        escape_text(file_name),
        file_type.wire()
    )
    .into_bytes()
}

pub fn read_write_answer(body: &[u8]) -> Result<Vec<(String, String)>, SheetFileError> {
    let text = String::from_utf8_lossy(body);
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| SheetFileError::Parse(e.to_string()))?;
    let child = |n: roxmltree::Node, name: &str| {
        n.children()
            .find(|c| c.has_tag_name((NS_WS, name)))
            .and_then(|c| c.text())
            .unwrap_or_default()
            .to_string()
    };
    Ok(doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name((NS_WS, "l")))
        .map(|l| (child(l, "name"), child(l, "location")))
        .collect())
}

const TEMP_STORAGE: &str = "e1cib/tempstorage/";

pub fn location_path(location: &str) -> Result<String, SheetFileError> {
    let bad = !location.starts_with(TEMP_STORAGE)
        || location.len() == TEMP_STORAGE.len()
        || location.contains("://")
        || location.contains(['\\', '%'])
        || location.split(['/', '?', '=', '&']).any(|s| s == "..")
        || location.chars().any(|c| c.is_control() || c == ' ');
    if bad {
        return Err(SheetFileError::Location(location.to_string()));
    }
    Ok(format!("/{location}"))
}

impl From<SheetFileError> for SessionError {
    fn from(e: SheetFileError) -> Self {
        crate::report::ReportError::from(e).into()
    }
}

impl<R: RandomSource> Session<R> {
    pub(crate) fn sheet_file(
        &mut self,
        (remote_key, fid): (&str, &str),
        position: usize,
        file_type: SheetFileType,
    ) -> Result<Vec<u8>, SessionError> {
        let name = format!("document.{}", file_type.extension());
        let req = body::zstd_compress(&write_request(remote_key, fid, position, &name, file_type));
        let h = self.headers("application/xml", true, true);
        let resp = self.step(
            "moxel/write",
            "POST",
            "/e1cib/moxel?cmd=write",
            &h,
            &req,
            &[200],
        )?;
        let files = read_write_answer(&Self::decoded(&resp)?)?;
        let [(_, location)] = files.as_slice() else {
            return Err(SheetFileError::Count(files.len()).into());
        };
        let path = location_path(location)?;
        let h = self.headers("*/*", true, false);
        let resp = self.step("tempstorage", "GET", &path, &h, &[], &[200])?;
        let data = Self::decoded(&resp)?;
        if data.is_empty() {
            return Err(SheetFileError::Empty.into());
        }
        Ok(data)
    }
}
