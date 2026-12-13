use super::query::{Opened, QueryError};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!("moxel?cmd=getRowContents: {}", what.into()))
}

fn fid_of(key: &str) -> Option<String> {
    let hex = key.trim();
    let bytes: Option<Vec<u8>> = (0..hex.len().min(72))
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok().filter(|s| s.len() == 36)
}

pub(crate) fn row_contents(forms: &[Opened], body: &[u8]) -> Result<String, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(format!("getRowContents: {e}")))?;
    let root = doc.root_element();
    let key = root
        .children()
        .find(|n| n.tag_name().name() == "key")
        .and_then(|n| n.text())
        .ok_or_else(|| QueryError::Request("getRowContents without a key".into()))?;
    let fid = fid_of(key)
        .ok_or_else(|| QueryError::Request("getRowContents: a key without a form".into()))?;
    let o = forms
        .iter()
        .find(|f| f.fid.eq_ignore_ascii_case(&fid))
        .ok_or_else(|| QueryError::Request(format!("getRowContents: no form {fid}")))?;
    let names: Vec<String> = o
        .descr
        .structure("root")
        .map(|r| r.fields.iter().filter_map(|f| f.name.clone()).collect())
        .unwrap_or_default();
    let mut sheets = Vec::new();
    for n in &names {
        if let Some(v) = o.form.form.attribute(n)
            && let Some(s) = sheet_doc::sheet_of(&v)
            && s.composed
        {
            sheets.push(s);
        }
    }
    let [sheet] = sheets.as_slice() else {
        return Err(unobserved(format!(
            "{} documents of a composition in the form",
            sheets.len()
        )));
    };
    let mut out = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for r in root.children().filter(|n| n.tag_name().name() == "r") {
        let n: u32 = r
            .text()
            .and_then(|t| t.trim().parse().ok())
            .ok_or_else(|| QueryError::Request("getRowContents: a row not a number".into()))?;
        match sheet.row_contents.as_ref().map(|m| m.get(&n)) {
            Some(Some(Some(row))) => out.push_str(row),
            Some(Some(None)) => {
                return Err(unobserved(format!(
                    "the cells of the row {n} with a gap of the columns"
                )));
            }
            Some(None) => out.push_str("<row/>"),
            None if sheet.rows.get(&n).is_some_and(|row| !row.cells.is_empty()) => {
                return Err(unobserved(format!("the cells of the row {n}")));
            }
            None => out.push_str("<row/>"),
        }
    }
    out.push_str("</response>");
    Ok(out)
}
