use md_model::{Configuration, MdKind};

use super::query::QueryError;
use super::xml::PROLOG;

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

pub(crate) fn hierarchy(
    cfg: &Configuration,
    body: &[u8],
    mut folder: impl FnMut(&str, &str) -> Result<bool, QueryError>,
) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let ty = r
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .ok_or_else(|| QueryError::Request("misc/hierarchy: no type".into()))?;
    let local = ty.split_once(':').map_or(ty, |(_, l)| l);
    let uuid = r.text().map(str::trim).unwrap_or_default();
    let known =
        |kind: MdKind, name: &str| cfg.objects.iter().any(|o| o.kind == kind && o.name == name);
    let n = if let Some(name) = local.strip_prefix("DocumentRef.")
        && known(MdKind::Document, name)
    {
        2
    } else if let Some(name) = local.strip_prefix("CatalogRef.")
        && known(MdKind::Catalog, name)
    {
        if folder(&format!("СправочникСсылка.{name}"), uuid)? {
            return Err(unobserved(format!("misc/hierarchy of a group of {local}")));
        }
        0
    } else {
        return Err(unobserved(format!("misc/hierarchy of the type {local}")));
    };
    Ok(format!(
        "{PROLOG}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"xs:decimal\">{n}</response>"
    ))
}
