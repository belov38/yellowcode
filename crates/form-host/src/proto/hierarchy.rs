use md_model::{Configuration, MdKind, MdObject, Value};

use super::query::QueryError;
use super::xml::PROLOG;

const REF_KINDS: &[(&str, MdKind, &str)] = &[
    ("CatalogRef.", MdKind::Catalog, "СправочникСсылка."),
    (
        "ChartOfCharacteristicTypesRef.",
        MdKind::ChartOfCharacteristicTypes,
        "ПланВидовХарактеристикСсылка.",
    ),
    ("ChartOfAccountsRef.", MdKind::ChartOfAccounts, ""),
    ("DocumentRef.", MdKind::Document, ""),
    ("EnumRef.", MdKind::Enum, ""),
    (
        "ChartOfCalculationTypesRef.",
        MdKind::ChartOfCalculationTypes,
        "",
    ),
    ("ExchangePlanRef.", MdKind::ExchangePlan, ""),
    ("BusinessProcessRef.", MdKind::BusinessProcess, ""),
    ("TaskRef.", MdKind::Task, ""),
];

fn has_groups(o: &MdObject) -> bool {
    match o.kind {
        MdKind::Catalog => {
            matches!(o.prop("Hierarchical"), Some(Value::Bool(true)))
                && !matches!(o.prop("HierarchyType"), Some(Value::Text(t)) if t == "HierarchyOfItems")
        }
        MdKind::ChartOfCharacteristicTypes => true,
        _ => false,
    }
}

pub(crate) fn ref_object<'c>(
    cfg: &'c Configuration,
    local: &str,
) -> Option<(&'c MdObject, &'static str)> {
    REF_KINDS.iter().find_map(|(xml, kind, ru)| {
        let name = local.strip_prefix(xml)?;
        cfg.objects
            .iter()
            .find(|o| o.kind == *kind && o.name == name)
            .map(|o| (o, *ru))
    })
}

pub(crate) fn hierarchy_kind_of(o: &MdObject) -> u8 {
    match o.kind {
        _ if has_groups(o) => 2,
        MdKind::Catalog | MdKind::ChartOfAccounts => 1,
        _ => 0,
    }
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
    let Some((o, ru)) = ref_object(cfg, local) else {
        return Err(QueryError::Unobserved(format!(
            "misc/hierarchy of the type {local}"
        )));
    };
    let n = if !has_groups(o) {
        2
    } else if folder(&format!("{ru}{}", o.name), uuid)? {
        1
    } else {
        0
    };
    Ok(format!(
        "{PROLOG}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"xs:decimal\">{n}</response>"
    ))
}
