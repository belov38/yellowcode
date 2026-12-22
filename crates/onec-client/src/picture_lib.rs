use std::sync::Arc;

use roxmltree::Document;

use crate::session::{RandomSource, Session, SessionError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibPicture {
    pub code: String,
    pub names: Vec<String>,
}

impl LibPicture {
    pub fn is_named(&self, name: &str) -> bool {
        self.names.iter().any(|n| names_equal(n, name))
    }
}

fn names_equal(a: &str, b: &str) -> bool {
    a.chars().count() == b.chars().count() && a.to_lowercase() == b.to_lowercase()
}

pub fn find<'a>(items: &'a [LibPicture], name: &str) -> Option<&'a LibPicture> {
    items.iter().find(|p| p.is_named(name))
}

pub fn read_info(text: &str) -> Result<Vec<LibPicture>, String> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for item in doc
        .root_element()
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let Some(code) = item.attribute("codeInt") else {
            return Err("an item without codeInt".into());
        };
        let names = ["codeInt", "codeRus", "compCodeInt", "compCodeRus"]
            .iter()
            .filter_map(|a| item.attribute(*a))
            .map(str::to_string)
            .collect();
        out.push(LibPicture {
            code: code.to_string(),
            names,
        });
    }
    Ok(out)
}

impl<R: RandomSource> Session<R> {
    pub fn picture_library(&mut self) -> Result<Arc<[LibPicture]>, SessionError> {
        if self.picture_lib.is_none() {
            let conf = self.config_version()?;
            let sysver = self.version.clone();
            let h = self.headers("application/xml", false, false);
            let resp = self.step(
                "pictureCollection/info",
                "GET",
                &format!("/e1cib/pictureCollection/info?confver={conf}&sysver={sysver}"),
                &h,
                &[],
                &[200],
            );
            let items = match resp {
                Ok(resp) => {
                    let body = Self::decoded(&resp)?;
                    read_info(&String::from_utf8_lossy(&body)).map_err(|e| {
                        SessionError::Protocol(format!("pictureCollection/info: {e}"))
                    })?
                }
                Err(SessionError::Step { status, .. }) if status != 0 => Vec::new(),
                Err(e) => return Err(e),
            };
            self.picture_lib = Some(items.into());
        }
        Ok(self.picture_lib.clone().unwrap_or_default())
    }
}
