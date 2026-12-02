use md_model::{ChildTag, Configuration, MdKind, MdObject, Value as MdValue};

use super::query::QueryError;
use super::xml::{escape, leaf, open};

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const UI_NS: &str = " xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

#[derive(Debug, Default)]
pub(crate) struct ListAttr {
    pub(crate) manual_query: bool,
    pub(crate) main_table: Option<String>,
    pub(crate) list_settings: Vec<Setting>,
}

#[derive(Debug, Clone)]
pub(crate) struct Setting {
    pub(crate) name: String,
    pub(crate) xml: String,
    pub(crate) user_id: Option<String>,
    pub(crate) has_items: bool,
}

pub(crate) fn list_attr(text: &str, name: &str) -> ListAttr {
    let mut out = ListAttr::default();
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    let Some(a) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(name))
    else {
        return out;
    };
    let Some(s) = a.children().find(|c| c.tag_name().name() == "Settings") else {
        return out;
    };
    let child = |n: &str| {
        s.children()
            .find(|c| c.tag_name().name() == n)
            .and_then(|c| c.text())
            .map(str::trim)
    };
    out.manual_query = child("ManualQuery") == Some("true");
    out.main_table = child("MainTable")
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    if let Some(ls) = s.children().find(|c| c.tag_name().name() == "ListSettings") {
        for p in ls.children().filter(|c| c.is_element()) {
            let user_id = p
                .children()
                .find(|c| c.tag_name().name() == "userSettingID")
                .and_then(|c| c.text())
                .map(str::to_string);
            let has_items = p.children().any(|c| c.tag_name().name() == "item");
            out.list_settings.push(Setting {
                name: p.tag_name().name().to_string(),
                xml: dcs_xml(p),
                user_id,
                has_items,
            });
        }
    }
    out
}

fn dcs_xml(n: roxmltree::Node) -> String {
    let mut out = String::new();
    write_node(n, &mut out);
    out
}

pub(crate) fn prefix_of(uri: &str) -> Option<&'static str> {
    Some(match uri {
        NS_DCS_SETTINGS => "dcsset",
        "http://v8.1c.ru/8.1/data-composition-system/core" => "dcscor",
        "http://v8.1c.ru/8.1/data/core" => "v8",
        "http://v8.1c.ru/8.1/data/ui" => "v8ui",
        "http://www.w3.org/2001/XMLSchema" => "xs",
        "http://www.w3.org/2001/XMLSchema-instance" => "xsi",
        "http://v8.1c.ru/8.1/data/enterprise/current-config" => "cfg",
        "http://v8.1c.ru/8.1/data/ui/style" => "style",
        "http://v8.1c.ru/8.1/data/ui/colors/web" => "web",
        "http://v8.1c.ru/8.1/data/ui/colors/windows" => "win",
        "http://v8.1c.ru/8.1/data/ui/fonts/system" => "sys",
        "http://v8.1c.ru/8.2/managed-application/dynamic-list" => "dl",
        "http://v8.1c.ru/8.2/uobjects" => "uo",
        "http://v8.1c.ru/8.2/managed-application/modules" => "m",
        "http://v8.1c.ru/8.2/managed-application/logform" => "lf",
        "http://v8.1c.ru/8.1/data/enterprise" => "ent",
        _ => return None,
    })
}

fn qname(n: roxmltree::Node, uri: Option<&str>, local: &str) -> String {
    match uri.and_then(prefix_of) {
        Some(p) => format!("{p}:{local}"),
        None => {
            let _ = n;
            local.to_string()
        }
    }
}

pub(crate) fn write_xml(n: roxmltree::Node, out: &mut String) {
    write_node(n, out);
}

fn write_node(n: roxmltree::Node, out: &mut String) {
    if n.is_text() {
        escape(n.text().unwrap_or(""), out);
        return;
    }
    if !n.is_element() {
        return;
    }
    let name = qname(n, n.tag_name().namespace(), n.tag_name().name());
    out.push('<');
    out.push_str(&name);
    for a in n.attributes() {
        let an = qname(n, a.namespace(), a.name());
        let mut v = a.value().to_string();
        if an == "xsi:type"
            && let Some((p, local)) = v.split_once(':')
            && let Some(uri) = n.lookup_namespace_uri(Some(p))
        {
            v = qname(n, Some(uri), local);
        }
        out.push(' ');
        out.push_str(&an);
        out.push_str("=\"");
        escape(&v, out);
        out.push('"');
    }
    let children: Vec<_> = n
        .children()
        .filter(|c| c.is_element() || (c.is_text() && !c.text().unwrap_or("").trim().is_empty()))
        .collect();
    if children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for c in children {
        write_node(c, out);
    }
    out.push_str("</");
    out.push_str(&name);
    out.push('>');
}

#[derive(Debug, Clone)]
pub(crate) struct ListField {
    pub(crate) id: u32,
    pub(crate) en: Option<&'static str>,
    pub(crate) ru: String,
}

impl ListField {
    pub(crate) fn name_en(&self) -> &str {
        self.en.unwrap_or(&self.ru)
    }
}

pub(crate) struct MainTable<'a> {
    pub(crate) object: &'a MdObject,
    pub(crate) fields: Vec<ListField>,
    standard: Vec<(&'static str, &'static str)>,
    pub(crate) order: &'static str,
    pub(crate) key_type: String,
    pub(crate) hierarchical: bool,
}

pub(crate) fn text_prop<'a>(o: &'a MdObject, name: &str) -> Option<&'a str> {
    match o.prop(name)? {
        MdValue::Text(t) => Some(t.as_str()),
        _ => None,
    }
}

pub(crate) fn num_prop(o: &MdObject, name: &str) -> u32 {
    text_prop(o, name).and_then(|t| t.parse().ok()).unwrap_or(0)
}

pub(crate) fn bool_prop(o: &MdObject, name: &str) -> bool {
    match o.prop(name) {
        Some(MdValue::Bool(b)) => *b,
        Some(MdValue::Text(t)) => t == "true",
        _ => false,
    }
}

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

pub(crate) fn generated(o: &MdObject, category: &str) -> Option<String> {
    o.generated_types
        .iter()
        .find(|g| g.category == category)
        .map(|g| g.type_id.to_string())
}

pub(crate) fn main_table<'a>(
    cfg: &'a Configuration,
    name: &str,
) -> Result<MainTable<'a>, QueryError> {
    let (kind, obj) = name
        .split_once('.')
        .ok_or_else(|| unobserved(format!("the main table {name} of a dynamic list")))?;
    let kind = match kind {
        "Catalog" | "Справочник" => MdKind::Catalog,
        "Document" | "Документ" => MdKind::Document,
        "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
        _ => {
            return Err(unobserved(format!(
                "a dynamic list of the main table {name}"
            )));
        }
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == obj)
        .ok_or_else(|| unobserved(format!("no main table {name}")))?;
    let attrs = |first: u32, tags: &[ChildTag]| -> Vec<ListField> {
        let mut out = Vec::new();
        let mut names: Vec<&str> = o
            .children
            .iter()
            .filter(|c| tags.contains(&c.tag))
            .map(|c| c.name.as_str())
            .collect();
        names.sort_by_key(|n| collation_key(n));
        for (id, n) in (first..).zip(names) {
            out.push(ListField {
                id,
                en: None,
                ru: n.to_string(),
            });
        }
        out
    };
    let std = |id, en, ru: &str| ListField {
        id,
        en: Some(en),
        ru: ru.to_string(),
    };
    Ok(match kind {
        MdKind::Catalog => {
            let owned = matches!(o.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty());
            let hierarchical = bool_prop(o, "Hierarchical");
            let mut fields = Vec::new();
            let mut standard = Vec::new();
            if num_prop(o, "CodeLength") > 0 {
                fields.push(std(1, "Code", "Код"));
                standard.push(("Code", "Код"));
            }
            if num_prop(o, "DescriptionLength") > 0 {
                fields.push(std(3, "Description", "Наименование"));
                standard.push(("Description", "Наименование"));
            }
            standard.push(("DeletionMark", "ПометкаУдаления"));
            if owned {
                standard.push(("Owner", "Владелец"));
            }
            if hierarchical {
                standard.push(("IsFolder", "ЭтоГруппа"));
                standard.push(("Parent", "Родитель"));
            }
            standard.push(("Predefined", "Предопределенный"));
            standard.push(("PredefinedDataName", "ИмяПредопределенныхДанных"));
            standard.push(("Ref", "Ссылка"));
            standard.sort_by_key(|(en, _)| *en);
            fields.extend(attrs(
                if hierarchical { 9 } else { 7 },
                &[ChildTag::Attribute],
            ));
            let order = if num_prop(o, "DescriptionLength") > 0 {
                "Наименование"
            } else {
                "Код"
            };
            MainTable {
                object: o,
                fields,
                standard,
                order,
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical,
            }
        }
        MdKind::Document => {
            let mut fields = vec![std(1, "Date", "Дата")];
            let mut standard = vec![("Date", "Дата")];
            if num_prop(o, "NumberLength") > 0 {
                fields.push(std(3, "Number", "Номер"));
                standard.push(("Number", "Номер"));
            }
            standard.extend([
                ("DeletionMark", "ПометкаУдаления"),
                ("PointInTime", "МоментВремени"),
                ("Posted", "Проведен"),
                ("Ref", "Ссылка"),
            ]);
            standard.sort_by_key(|(en, _)| *en);
            fields.extend(attrs(8, &[ChildTag::Attribute]));
            MainTable {
                object: o,
                fields,
                standard,
                order: "Дата",
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical: false,
            }
        }
        _ => {
            let periodic = text_prop(o, "InformationRegisterPeriodicity")
                .is_some_and(|p| p != "Nonperiodical");
            if !periodic {
                return Err(unobserved(
                    "a dynamic list of a nonperiodical information register",
                ));
            }
            if text_prop(o, "WriteMode").is_some_and(|m| m != "Independent") {
                return Err(unobserved(
                    "a dynamic list of an information register subordinate to a recorder",
                ));
            }
            let mut fields = vec![std(1, "Period", "Период")];
            fields.extend(attrs(
                2,
                &[ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute],
            ));
            MainTable {
                object: o,
                fields,
                standard: vec![("Period", "Период")],
                order: "Период",
                key_type: generated(o, "RecordKey")
                    .ok_or_else(|| unobserved("the record key type of the main table"))?,
                hierarchical: false,
            }
        }
    })
}

pub(crate) fn used_fields(
    t: &MainTable,
    items: &[form_model::Item],
    attr: &str,
) -> Result<Vec<ListField>, QueryError> {
    fn walk(items: &[form_model::Item], out: &mut Vec<String>) {
        for it in items {
            if let Some(p) = &it.props.data_path {
                out.push(p.clone());
            }
            walk(&it.children, out);
        }
    }
    let mut paths = Vec::new();
    walk(items, &mut paths);
    let mut used: Vec<ListField> = Vec::new();
    for p in paths {
        let Some(rest) = p.strip_prefix(attr).and_then(|r| r.strip_prefix('.')) else {
            continue;
        };
        let field = rest.split('.').next().unwrap_or(rest);
        let f = t
            .fields
            .iter()
            .find(|f| f.ru == field || f.en == Some(field))
            .ok_or_else(|| unobserved(format!("the field {field} of a dynamic list")))?;
        if !used.iter().any(|u| u.id == f.id) {
            used.push(f.clone());
        }
    }
    used.sort_by_key(|f| f.id);
    Ok(used)
}

pub(crate) fn table_object<'a>(cfg: &'a Configuration, name: &str) -> Option<&'a MdObject> {
    let (kind, obj) = name.split_once('.')?;
    let kind = appobj::model::ObjKind::from_word(kind)?.md_kind();
    cfg.objects.iter().find(|o| o.kind == kind && o.name == obj)
}

pub(crate) fn find_table<'i>(
    items: &'i [form_model::Item],
    attr: &str,
) -> Option<&'i form_model::Item> {
    for it in items {
        if matches!(it.kind, form_model::ItemKind::Table)
            && it.props.data_path.as_deref() == Some(attr)
        {
            return Some(it);
        }
        if let Some(t) = find_table(&it.children, attr) {
            return Some(t);
        }
    }
    None
}

pub(crate) fn table_id(items: &[form_model::Item], attr: &str) -> Option<i32> {
    for it in items {
        if it.kind == form_model::ItemKind::Table && it.props.data_path.as_deref() == Some(attr) {
            return Some(it.id);
        }
        if let Some(id) = table_id(&it.children, attr) {
            return Some(id);
        }
    }
    None
}

fn additional_data(t: &MainTable, used: &[ListField], table: Option<i32>) -> Vec<u8> {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let l = BinNode::List;
    let mut names: Vec<BinNode> = Vec::new();
    let mut count = 0;
    let mut push = |names: &mut Vec<BinNode>, en: Option<&str>, ru: &str| {
        count += 1;
        match en {
            Some(en) => {
                names.push(s(en));
                names.push(s(ru));
            }
            None => {
                names.push(s(ru));
                names.push(i(0));
            }
        }
    };
    for f in used {
        push(&mut names, f.en, &f.ru);
    }
    for (en, ru) in &t.standard {
        if !used.iter().any(|f| f.en == Some(*en)) {
            push(&mut names, Some(en), ru);
        }
    }
    let mut own: Vec<&str> = t
        .fields
        .iter()
        .filter(|f| f.en.is_none() && !used.iter().any(|u| u.id == f.id))
        .map(|f| f.ru.as_str())
        .collect();
    own.sort_by_key(|n| collation_key(n));
    for n in own {
        push(&mut names, None, n);
    }
    let mut sections: Vec<&str> = t
        .object
        .children
        .iter()
        .filter(|c| c.tag == ChildTag::TabularSection)
        .map(|c| c.name.as_str())
        .collect();
    sections.sort_by_key(|n| collation_key(n));
    for n in sections {
        push(&mut names, None, n);
    }
    let mut list = vec![i(count)];
    list.extend(names);
    let unlimited: Vec<&str> = used
        .iter()
        .filter(|f| f.en.is_none())
        .filter(|f| {
            t.object.attributes().any(|a| {
                a.name == f.ru
                    && a.type_desc().is_some_and(|td| {
                        td.types.len() == 1
                            && td.types.iter().all(|x| x.name.to_string() == "xs:string")
                            && td.string.is_some_and(|q| q.length == 0)
                    })
            })
        })
        .map(|f| f.ru.as_str())
        .collect();
    let mut first = vec![i(unlimited.len() as i128)];
    first.extend(unlimited.iter().map(|n| l(vec![s(n), i(2), i(0)])));
    let indexes: Vec<BinNode> = (0..unlimited.len()).map(|k| i(k as i128)).collect();
    let table_part = match table {
        Some(id) => l(vec![
            i(1),
            i(i128::from(id)),
            l(vec![
                i(1),
                l(vec![
                    l(first),
                    l(vec![
                        i(0),
                        l(vec![]),
                        i(indexes.len() as i128),
                        l(indexes),
                        i(0),
                        l(vec![]),
                    ]),
                ]),
            ]),
        ]),
        None => l(vec![i(0)]),
    };
    brace::binary::encode_all(&[l(vec![i(1), l(list), table_part, i(0)])])
}

fn collation_key(n: &str) -> String {
    bsl_prim::fold_name(n).replace('ё', "е")
}

pub(crate) fn base64_lines(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut flat = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        flat.push(A[(n >> 18) as usize & 63] as char);
        flat.push(A[(n >> 12) as usize & 63] as char);
        flat.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        flat.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    let mut out = String::with_capacity(flat.len() + flat.len() / 64);
    for (k, ch) in flat.chars().enumerate() {
        if k > 0 && k % 64 == 0 {
            out.push('\n');
        }
        out.push(ch);
    }
    out
}

fn order_item(field: &str) -> String {
    format!(
        "<dcsset:item xsi:type=\"dcsset:OrderItemField\" iID=\"1\"><dcsset:field>{field}</dcsset:field>\
<dcsset:orderType>Asc</dcsset:orderType></dcsset:item>"
    )
}

fn with_order(s: &Setting, order: &str) -> String {
    if s.name != "order" || s.has_items {
        return s.xml.clone();
    }
    match s.xml.find('>') {
        Some(k) if !s.xml[..=k].ends_with("/>") => {
            format!("{}{}{}", &s.xml[..=k], order_item(order), &s.xml[k + 1..])
        }
        _ => format!("<dcsset:order>{}</dcsset:order>", order_item(order)),
    }
}

fn items_of(xml: &str) -> String {
    let mut s = xml.to_string();
    for tag in [
        "dcsset:viewMode",
        "dcsset:userSettingID",
        "dcsset:userSettingPresentation",
    ] {
        while let Some(a) = s.find(&format!("<{tag}>")) {
            let close = format!("</{tag}>");
            let Some(b) = s[a..].find(&close) else { break };
            s.replace_range(a..a + b + close.len(), "");
        }
    }
    let Some(k) = s.find('>') else {
        return String::new();
    };
    if s[..=k].ends_with("/>") {
        return String::new();
    }
    let Some(e) = s.rfind("</") else {
        return String::new();
    };
    s[k + 1..e].to_string()
}

fn source_data(fid: &str, opening: &str) -> String {
    let text = format!("{}{}SchemeCreationParamSuffix", fid.to_uppercase(), opening);
    base64_lines(text.as_bytes())
}

pub(crate) fn write(
    out: &mut String,
    cfg: &Configuration,
    desc: &form_model::FormDesc,
    form_text: &str,
    name: &str,
    fid: &str,
    generated: bool,
) -> Result<(), QueryError> {
    let attr = list_attr(form_text, name);
    if attr.manual_query {
        return Err(unobserved("a dynamic list with its own query"));
    }
    let main = attr
        .main_table
        .as_deref()
        .ok_or_else(|| unobserved("a dynamic list without a main table"))?;
    let t = main_table(cfg, main)?;
    let used = used_fields(&t, &desc.items, name)?;
    let table = table_id(&desc.items, name);
    let mut a: Vec<(&str, String)> = vec![
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core".into(),
        ),
        ("xmlns:dcsset", NS_DCS_SETTINGS.into()),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list".into(),
        ),
        ("FormUUID", fid.to_string()),
        ("MainTable", t.object.id.to_string()),
        ("KeyType", t.key_type.clone()),
        ("MainTableCategory", "1".into()),
    ];
    if t.hierarchical {
        a.push(("HierAvailable", "true".into()));
    }
    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(out, "uo:v", &a, false);
    for f in &used {
        let id = f.id.to_string();
        leaf(
            out,
            "dl:UsedField",
            &[("ID", &id), ("Name", f.name_en())],
            "",
        );
    }
    if super::rows::has_row_picture(form_text, name) {
        out.push_str("<dl:DataPaths><dl:id>10000000</dl:id></dl:DataPaths>");
    }
    out.push_str("<dl:SettingsComposer>");
    out.push_str(&format!("<dcsset:settings{UI_NS}>"));
    if attr.list_settings.iter().any(|s| s.name == "order") {
        for s in &attr.list_settings {
            out.push_str(&with_order(s, t.order));
        }
    } else {
        out.push_str(&format!(
            "<dcsset:order>{}</dcsset:order>",
            order_item(t.order)
        ));
        for s in &attr.list_settings {
            out.push_str(&s.xml);
        }
    }
    out.push_str("</dcsset:settings>");
    let opening = super::session::uuid_of(format!("dl-source:{fid}:{name}").as_bytes());
    out.push_str(&format!(
        "<dcsset:source behaviour=\"2\"><dcsset:sourceID xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>0</dl:kind>\
<dl:formUUID>{fid}</dl:formUUID><dl:data>{}</dl:data><dl:availableSettingsCache xsi:type=\"DCSAvailableSettingsInfoCache\">\
<item><setupObject/><item/></item></dl:availableSettingsCache></dcsset:sourceID></dcsset:source>",
        source_data(fid, &opening)
    ));
    let user: Vec<&Setting> = attr
        .list_settings
        .iter()
        .filter(|s| s.user_id.is_some())
        .collect();
    if user.is_empty()
        && !attr
            .list_settings
            .iter()
            .any(|s| s.name == "itemsUserSettingID")
    {
        out.push_str(&format!("<dcsset:userSettings{UI_NS}/>"));
    } else {
        out.push_str(&format!("<dcsset:userSettings{UI_NS}>"));
        for s in &user {
            let ty = match s.name.as_str() {
                "filter" => "Filter",
                "order" => "Order",
                "conditionalAppearance" => "ConditionalAppearance",
                other => {
                    return Err(unobserved(format!(
                        "a user setting of the list settings {other}"
                    )));
                }
            };
            let items = items_of(&with_order(s, t.order));
            out.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:{ty}\">{items}<dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                s.user_id.as_deref().unwrap_or("")
            ));
        }
        if let Some(s) = attr
            .list_settings
            .iter()
            .find(|s| s.name == "itemsUserSettingID")
        {
            out.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:SettingStructure\"><dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                items_text(&s.xml)
            ));
        }
        out.push_str("</dcsset:userSettings>");
    }
    out.push_str(&format!("<dcsset:fixedSettings{UI_NS}/>"));
    out.push_str("</dl:SettingsComposer>");
    out.push_str("<dl:AdditionalData>");
    out.push_str(&base64_lines(&additional_data(&t, &used, table)));
    out.push_str("</dl:AdditionalData>");
    out.push_str("<dl:EmptyParentValue xsi:nil=\"true\"/>");
    out.push_str(if generated {
        "<dl:ChangesVersion>34</dl:ChangesVersion>"
    } else {
        "<dl:ChangesVersion>32</dl:ChangesVersion>"
    });
    out.push_str("</uo:v>");
    Ok(())
}

fn items_text(xml: &str) -> String {
    let Some(k) = xml.find('>') else {
        return String::new();
    };
    let Some(e) = xml.rfind("</") else {
        return String::new();
    };
    if e <= k {
        return String::new();
    }
    xml[k + 1..e].to_string()
}
