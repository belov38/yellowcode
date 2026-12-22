use crate::model::Sheet;
use crate::xml::{self, NS};
use bsl_vm::Value;
use roxmltree::Node;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesError {
    Unobserved(String),
    Xml(String),
}

impl std::fmt::Display for ChangesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChangesError::Unobserved(w) => write!(f, "{w}"),
            ChangesError::Xml(w) => write!(f, "spreadsheet changes: {w}"),
        }
    }
}

impl std::error::Error for ChangesError {}

pub fn is_empty(changes: Node) -> bool {
    !changes.children().any(|c| c.is_element())
}

pub fn apply(v: &Value, changes: Node) -> Result<bool, ChangesError> {
    if changes.tag_name().namespace() != Some(NS) || changes.tag_name().name() != "changes" {
        return Err(ChangesError::Xml(format!(
            "<{}> instead of <changes>",
            changes.tag_name().name()
        )));
    }
    let Some(doc) = crate::obj::doc_of(v) else {
        return Ok(false);
    };
    for c in changes.children().filter(Node::is_element) {
        if c.tag_name().namespace() != Some(NS) {
            return Err(ChangesError::Xml(format!(
                "<{}> of another namespace in <changes>",
                c.tag_name().name()
            )));
        }
        match c.tag_name().name() {
            "commonPart" => {
                let given = xml::read(&standalone(c)).map_err(|e| ChangesError::Xml(e.0))?;
                let merged = common_part(&doc.sheet.borrow(), given)?;
                *doc.sheet_mut() = merged;
            }
            other => {
                return Err(ChangesError::Unobserved(format!(
                    "the change {other} of a spreadsheet document"
                )));
            }
        }
    }
    Ok(true)
}

fn common_part(old: &Sheet, mut given: Sheet) -> Result<Sheet, ChangesError> {
    let drawings = |s: &Sheet| {
        !s.pictures.is_empty()
            || !s.drawing_places.is_empty()
            || s.other
                .iter()
                .any(|(n, _)| matches!(n.as_str(), "drawing" | "picture"))
    };
    if drawings(old) || drawings(&given) {
        return Err(ChangesError::Unobserved(
            "the common part of a spreadsheet document with drawings".into(),
        ));
    }
    for row in given.rows.values_mut() {
        row.cells.clear();
    }
    for (r, row) in &old.rows {
        if row.cells.is_empty() {
            continue;
        }
        given.rows.entry(*r).or_default().cells = row.cells.clone();
        given.height = given.height.max(r.saturating_add(1));
    }
    given.cursor = old.cursor;
    given.composed = old.composed;
    given.whole = old.whole;
    given.content_rows = old.content_rows;
    given.row_contents = old.row_contents.clone();
    Ok(given)
}

fn standalone(n: Node) -> String {
    let input = n.document().input_text();
    let content = match (n.first_child(), n.last_child()) {
        (Some(a), Some(b)) => input
            .get(a.range().start..b.range().end)
            .unwrap_or_default(),
        _ => "",
    };
    let mut out = format!("<{} xmlns=\"{NS}\"", n.tag_name().name());
    for ns in n.namespaces() {
        let Some(p) = ns.name() else { continue };
        if p == "xml" {
            continue;
        }
        let uri = ns.uri().replace('&', "&amp;").replace('"', "&quot;");
        out.push_str(&format!(" xmlns:{p}=\"{uri}\""));
    }
    out.push('>');
    out.push_str(content);
    out.push_str(&format!("</{}>", n.tag_name().name()));
    out
}
