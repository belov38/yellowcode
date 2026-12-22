use md_model::{ChildTag, Configuration};

use super::dcs::RefField;
use super::query::{Opened, QueryError};
use super::xml::{PROLOG, escape};

const ROOT: &str = "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"LogFormTRPropertiesInfos\"";

struct TrItem {
    id: u32,
    code: String,
    descr: String,
    tdp: String,
    multiple: bool,
}

pub(crate) fn item_name(body: &[u8]) -> Result<Option<String>, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(format!("queryTRProperties: {e}")))?;
    Ok(doc
        .root_element()
        .children()
        .find(|n| n.tag_name().name() == "en")
        .and_then(|n| n.text())
        .map(str::to_string))
}

pub(crate) fn request_form(body: &[u8]) -> Result<(String, String), QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(format!("queryTRProperties: {e}")))?;
    let kid = |name: &str| {
        doc.root_element()
            .children()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
            .unwrap_or_default()
            .to_string()
    };
    Ok((kid("id"), kid("fid")))
}

pub(crate) fn answer(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    o: &Opened,
    body: &[u8],
) -> Result<String, QueryError> {
    let items = match item_name(body)? {
        Some(en) => children(ex, cfg, o, &en)?,
        None => Vec::new(),
    };
    Ok(write(&items))
}

fn write(items: &[TrItem]) -> String {
    let mut out = String::from(PROLOG);
    out.push_str(ROOT);
    if items.is_empty() {
        out.push_str("/>");
        return out;
    }
    out.push('>');
    for i in items {
        out.push_str(&format!("<item><fldId>{}</fldId>", i.id));
        if !i.code.is_empty() {
            out.push_str("<code>");
            escape(&i.code, &mut out);
            out.push_str("</code>");
        }
        if !i.descr.is_empty() {
            out.push_str("<descr>");
            escape(&i.descr, &mut out);
            out.push_str("</descr>");
        }
        if !i.tdp.is_empty() {
            out.push_str("<tdp>");
            out.push_str(&i.tdp);
            out.push_str("</tdp>");
        }
        out.push_str(&format!(
            "<defKind>1</defKind><multipleValues>{}</multipleValues></item>",
            i.multiple
        ));
    }
    out.push_str("</response>");
    out
}

fn find_item<'a>(items: &'a [form_model::Item], name: &str) -> Option<&'a form_model::Item> {
    items.iter().find_map(|i| {
        if i.name == name {
            Some(i)
        } else {
            find_item(&i.children, name)
        }
    })
}

fn children(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    o: &Opened,
    en: &str,
) -> Result<Vec<TrItem>, QueryError> {
    let Some(path) = find_item(&o.spec_items, en).and_then(|i| i.props.data_path.clone()) else {
        return Ok(Vec::new());
    };
    let Some((attr, rest)) = path.split_once('.') else {
        return Err(QueryError::Unobserved(format!(
            "queryTRProperties: the fields of the attribute {path} of the form"
        )));
    };
    let Some(list) = o.lists.iter().find(|l| l.attr == attr) else {
        return Err(QueryError::Unobserved(format!(
            "queryTRProperties: the fields of {path} outside a dynamic list"
        )));
    };
    if rest.contains('.') {
        return Err(QueryError::Unobserved(format!(
            "queryTRProperties: the fields of the nested field {path}"
        )));
    }
    if list.manual.is_some() || list.own_query.is_some() {
        return Err(QueryError::Unobserved(format!(
            "queryTRProperties: the fields of {path} of a list with a query of its own"
        )));
    }
    let mt = super::dlist::main_table(cfg, &list.main)?;
    let Some(column) = mt
        .object
        .children
        .iter()
        .find(|c| c.tag == ChildTag::Attribute && crate::names::same(&c.name, rest))
    else {
        return Err(QueryError::Unobserved(format!(
            "queryTRProperties: the fields of the standard field {path}"
        )));
    };
    let Some(ty) = column.type_desc() else {
        return Ok(Vec::new());
    };
    let [one] = ty.types.as_slice() else {
        return Ok(Vec::new());
    };
    let name = one.name.to_string();
    let r = name.strip_prefix("cfg:").unwrap_or(&name);
    let Some((obj, fields)) = super::dcs::ref_type_fields(cfg, r)? else {
        return Ok(Vec::new());
    };
    let (numbers, stored) = match super::descr::stored_field_map(cfg, list.form, &list.attr)? {
        Some(m) => (m, true),
        None => (
            list.used
                .borrow()
                .iter()
                .map(|f| (f.name_en().to_string(), f.id))
                .collect(),
            false,
        ),
    };
    let l = super::characteristic::ListOf {
        attr: &list.attr,
        attr_id: "",
        table: list.table,
        table_name: "",
        main: mt.object,
        standard: &mt.standard,
        numbers: &numbers,
        stored,
    };
    let mut counter = super::characteristic::nested_counter(&l);
    let mut next = |names: &[String]| {
        numbers
            .iter()
            .find(|(n, _)| names.iter().any(|m| crate::names::same(n, m)))
            .map(|(_, id)| *id)
            .unwrap_or_else(|| {
                counter += 1;
                counter - 1
            })
    };
    let nested = |child: &str| vec![format!("{}.{child}", column.name)];
    let Some(kinds) = super::characteristic::object_kinds(ex, cfg, obj)? else {
        return Err(QueryError::Unobserved(format!(
            "queryTRProperties: the characteristics of {}",
            obj.name
        )));
    };
    let mut out = Vec::new();
    for k in kinds {
        let id = next(&nested(&format!("[{}]", k.uuid)));
        out.push(TrItem {
            id,
            code: format!("[{}]", k.uuid),
            descr: k.title,
            tdp: k.tdp,
            multiple: k.multiple,
        });
    }
    let field = |n: &str| fields.iter().find(|f| crate::names::same(&f.name, n));
    let prefix = match obj.kind {
        md_model::MdKind::Catalog => "Catalog",
        md_model::MdKind::Document => "Document",
        _ => "ChartOfCharacteristicTypes",
    };
    let target = super::dlist::main_table(cfg, &format!("{prefix}.{}", obj.name))?;
    let mut standard: Vec<&str> = target
        .standard
        .iter()
        .map(|(en, _)| *en)
        .filter(|en| !matches!(*en, "Ref" | "Presentation"))
        .collect();
    if !standard.contains(&"DataVersion") {
        standard.push("DataVersion");
    }
    standard.sort_unstable();
    for en in standard {
        let id = next(&nested(en));
        if en == "DataVersion" {
            continue;
        }
        if let Some(f) = field(en) {
            out.push(item(id, f));
        }
    }
    let mut own: Vec<&md_model::Child> = obj
        .children
        .iter()
        .filter(|c| matches!(c.tag, ChildTag::Attribute | ChildTag::TabularSection))
        .collect();
    own.sort_by_key(|c| super::dlist::collation_key(&c.name));
    for c in own {
        let id = next(&nested(&c.name));
        if c.tag == ChildTag::TabularSection {
            continue;
        }
        if let Some(f) = field(&c.name).filter(|f| !f.table) {
            out.push(item(id, f));
        }
    }
    Ok(out)
}

fn item(id: u32, f: &RefField) -> TrItem {
    TrItem {
        id,
        code: f.name.clone(),
        descr: f.title.clone(),
        tdp: f.tdp.clone(),
        multiple: false,
    }
}
