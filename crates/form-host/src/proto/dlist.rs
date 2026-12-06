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
    pub(crate) query_text: Option<String>,
    pub(crate) use_always: Vec<String>,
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
    if let Some(u) = a.children().find(|c| c.tag_name().name() == "UseAlways") {
        out.use_always = u
            .children()
            .filter(|c| c.tag_name().name() == "Field")
            .filter_map(|c| c.text())
            .map(|t| {
                let t = t.trim();
                t.strip_prefix(name)
                    .and_then(|r| r.strip_prefix('.'))
                    .unwrap_or(t)
                    .to_string()
            })
            .collect();
    }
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
    out.query_text = s
        .children()
        .find(|c| c.tag_name().name() == "QueryText")
        .and_then(|c| c.text())
        .map(str::to_string);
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

impl MainTable<'_> {
    pub(crate) fn missing(&self, field: &str) -> bool {
        !self
            .fields
            .iter()
            .any(|f| f.ru == field || f.en == Some(field))
            && !self
                .standard
                .iter()
                .any(|(en, ru)| *en == field || *ru == field)
            && !self.object.children.iter().any(|c| c.name == field)
    }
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

pub(crate) const REF_FIELD: u32 = 9000;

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
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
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
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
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
    use_always: &[String],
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
    for f in use_always {
        let field = f.split('.').next().unwrap_or(f);
        if t.missing(field) {
            return Err(unobserved(format!(
                "the field {field} of a dynamic list used always that its main table does not have"
            )));
        }
        paths.push(format!("{attr}.{f}"));
    }
    let mut used: Vec<ListField> = Vec::new();
    for p in paths {
        let Some(rest) = p.strip_prefix(attr).and_then(|r| r.strip_prefix('.')) else {
            continue;
        };
        let field = rest.split('.').next().unwrap_or(rest);
        if t.missing(field) {
            continue;
        }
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

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the opening of one form"
)]
pub(crate) fn write(
    out: &mut String,
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    desc: &form_model::FormDesc,
    form_text: &str,
    name: &str,
    fid: &str,
    list: Option<&bsl_vm::Value>,
    generated: bool,
) -> Result<(), QueryError> {
    let attr = list_attr(form_text, name);
    if attr.manual_query {
        let list = list.ok_or_else(|| {
            unobserved("a dynamic list with a query of its own without its value")
        })?;
        let l = manual_list(ex, cfg, &desc.items, form_text, name, Some(list))?;
        return write_manual(out, &attr, &l, table_id(&desc.items, name), name, fid);
    }
    let main = attr
        .main_table
        .as_deref()
        .ok_or_else(|| unobserved("a dynamic list without a main table"))?;
    let t = main_table(cfg, main)?;
    let used = used_fields(&t, &desc.items, name, &attr.use_always)?;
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
    out.push_str(&composer(
        &attr,
        t.order,
        fid,
        name,
        "<item/>",
        &format!("<dcsset:fixedSettings{UI_NS}/>"),
    )?);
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

fn write_manual(
    out: &mut String,
    attr: &ListAttr,
    l: &ManualList,
    table: Option<i32>,
    name: &str,
    fid: &str,
) -> Result<(), QueryError> {
    let t = &l.table;
    let a: Vec<(&str, String)> = vec![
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
        ("ManualQuery", "true".into()),
        ("HierAvailable", "true".into()),
    ];
    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(out, "uo:v", &a, false);
    for (id, f) in (1..).zip(
        l.shown
            .iter()
            .map(String::as_str)
            .chain(l.always.iter().copied()),
    ) {
        let id = format!("{id}");
        leaf(out, "dl:UsedField", &[("ID", &id), ("Name", f)], "");
    }
    if l.picture {
        out.push_str("<dl:DataPaths><dl:id>10000000</dl:id></dl:DataPaths>");
    }
    let mut cache = String::from("<item>");
    if l.virtual_table {
        cache.push_str(
            "<parameter><dataPathInt>Period</dataPathInt><dataPathRus>Период</dataPathRus><title>Период</title>\
<valueType><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions>\
</v8:DateQualifiers></valueType><defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue></parameter>",
        );
    }
    for (p, ty) in &l.params {
        let tn = ty.types[0].name.to_string();
        cache.push_str("<parameter><dataPathInt>");
        escape(p, &mut cache);
        cache.push_str("</dataPathInt><dataPathRus/><title>");
        escape(&title_of(p), &mut cache);
        cache.push_str(&format!(
            "</title><valueType><v8:Type>{tn}</v8:Type></valueType><defaultValue xsi:type=\"{tn}\">\
00000000-0000-0000-0000-000000000000</defaultValue><visible>false</visible></parameter>"
        ));
    }
    cache.push_str("</item>");
    let mut fixed = format!("<dcsset:fixedSettings{UI_NS}>");
    if !l.fixed.is_empty() {
        fixed.push_str("<dcsset:dataParameters>");
        for (p, tn, id) in &l.fixed {
            fixed.push_str(
                "<dcscor:item xsi:type=\"dcsset:SettingsParameterValue\"><dcscor:parameter>",
            );
            escape(p, &mut fixed);
            fixed.push_str(&format!(
                "</dcscor:parameter><dcscor:value xsi:type=\"{tn}\">{id}</dcscor:value></dcscor:item>"
            ));
        }
        fixed.push_str("</dcsset:dataParameters>");
    }
    fixed.push_str("</dcsset:fixedSettings>");
    out.push_str(&composer(attr, &l.order, fid, name, &cache, &fixed)?);
    out.push_str("<dl:AdditionalData>");
    out.push_str(&base64_lines(&manual_additional_data(l, table)));
    out.push_str("</dl:AdditionalData>");
    out.push_str("<dl:EmptyParentValue xsi:nil=\"true\"/>");
    out.push_str("<dl:ChangesVersion>32</dl:ChangesVersion>");
    out.push_str("</uo:v>");
    Ok(())
}

fn manual_additional_data(l: &ManualList, table: Option<i32>) -> Vec<u8> {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let lst = BinNode::List;
    let mut names: Vec<BinNode> = Vec::new();
    let mut count = 0;
    let own = |c: &str| !(l.folder_selected && c == "ЭтоГруппа");
    let mut shown: Vec<&str> = l
        .shown
        .iter()
        .map(String::as_str)
        .filter(|c| own(c))
        .collect();
    shown.sort_by_key(|n| collation_key(n));
    for c in &shown {
        count += 1;
        names.push(s(c));
        names.push(i(0));
    }
    let mut standard: Vec<(&str, &str)> = MANUAL_SERVICE
        .iter()
        .copied()
        .filter(|(en, _)| !(*en == "Ref" && l.ref_selected))
        .collect();
    standard.sort_by_key(|(en, _)| *en);
    for (en, ru) in standard {
        count += 1;
        names.push(s(en));
        names.push(s(ru));
    }
    let mut other: Vec<&str> = l
        .columns
        .iter()
        .map(|(c, _)| c.as_str())
        .filter(|c| own(c) && !l.shown.iter().any(|x| x == c))
        .collect();
    other.sort_by_key(|n| collation_key(n));
    for c in other {
        count += 1;
        names.push(s(c));
        names.push(i(0));
    }
    if !l.params.is_empty() {
        count += 1;
        names.push(s("DataParameters"));
        names.push(s("ПараметрыДанных"));
    }
    let mut list = vec![i(count)];
    list.extend(names);
    let table_part = match table {
        Some(id) => lst(vec![
            i(1),
            i(i128::from(id)),
            lst(vec![
                i(1),
                lst(vec![
                    lst(vec![i(0)]),
                    lst(vec![
                        i(0),
                        lst(vec![]),
                        i(0),
                        lst(vec![]),
                        i(0),
                        lst(vec![]),
                    ]),
                ]),
            ]),
        ]),
        None => lst(vec![i(0)]),
    };
    brace::binary::encode_all(&[lst(vec![i(1), lst(list), table_part, i(0)])])
}

fn composer(
    attr: &ListAttr,
    order: &str,
    fid: &str,
    name: &str,
    cache: &str,
    fixed: &str,
) -> Result<String, QueryError> {
    let mut c = String::new();
    c.push_str("<dl:SettingsComposer>");
    c.push_str(&format!("<dcsset:settings{UI_NS}>"));
    if attr.list_settings.iter().any(|s| s.name == "order") {
        for s in &attr.list_settings {
            c.push_str(&with_order(s, order));
        }
    } else {
        c.push_str(&format!(
            "<dcsset:order>{}</dcsset:order>",
            order_item(order)
        ));
        for s in &attr.list_settings {
            c.push_str(&s.xml);
        }
    }
    c.push_str("</dcsset:settings>");
    let opening = super::session::uuid_of(format!("dl-source:{fid}:{name}").as_bytes());
    c.push_str(&format!(
        "<dcsset:source behaviour=\"2\"><dcsset:sourceID xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>0</dl:kind>\
<dl:formUUID>{fid}</dl:formUUID><dl:data>{}</dl:data><dl:availableSettingsCache xsi:type=\"DCSAvailableSettingsInfoCache\">\
<item><setupObject/>{cache}</item></dl:availableSettingsCache></dcsset:sourceID></dcsset:source>",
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
        c.push_str(&format!("<dcsset:userSettings{UI_NS}/>"));
    } else {
        c.push_str(&format!("<dcsset:userSettings{UI_NS}>"));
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
            let items = items_of(&with_order(s, order));
            c.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:{ty}\">{items}<dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                s.user_id.as_deref().unwrap_or("")
            ));
        }
        if let Some(s) = attr
            .list_settings
            .iter()
            .find(|s| s.name == "itemsUserSettingID")
        {
            c.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:SettingStructure\"><dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                items_text(&s.xml)
            ));
        }
        c.push_str("</dcsset:userSettings>");
    }
    c.push_str(fixed);
    c.push_str("</dl:SettingsComposer>");
    Ok(c)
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

pub(crate) struct ManualList<'a> {
    pub(crate) table: MainTable<'a>,
    pub(crate) alias: String,
    pub(crate) query: String,
    pub(crate) columns: Vec<(String, md_model::TypeDescription)>,
    pub(crate) shown: Vec<String>,
    pub(crate) always: Vec<&'static str>,
    pub(crate) folder_selected: bool,
    pub(crate) ref_selected: bool,
    pub(crate) picture: bool,
    pub(crate) order: String,
    pub(crate) description: String,
    pub(crate) own: Vec<String>,
    pub(crate) virtual_table: bool,
    pub(crate) params: Vec<(String, md_model::TypeDescription)>,
    pub(crate) values: Vec<(String, bsl_vm::Value)>,
    pub(crate) fixed: Vec<(String, String, String)>,
}

pub(crate) const MANUAL_SERVICE: [(&str, &str); 4] = [
    ("Ref", "Ссылка"),
    ("DeletionMark", "ПометкаУдаления"),
    ("Parent", "Родитель"),
    ("IsFolder", "ЭтоГруппа"),
];

fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if !(ch.is_alphanumeric() || ch == '_' || ch.is_whitespace()) {
            out.push(ch.to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn same_word(a: &str, b: &str) -> bool {
    bsl_prim::fold_name(a) == bsl_prim::fold_name(b)
}

fn column_of(tokens: &[String], alias: &str, field: &str) -> Option<String> {
    let n = tokens.len();
    for i in 0..n.saturating_sub(2) {
        if same_word(&tokens[i], alias) && tokens[i + 1] == "." && same_word(&tokens[i + 2], field)
        {
            return match (tokens.get(i + 3), tokens.get(i + 4)) {
                (Some(k), Some(x)) if same_word(k, "КАК") => Some(x.clone()),
                _ => Some(field.to_string()),
            };
        }
    }
    None
}

pub(crate) fn title_of(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if i > 0 && ch.is_uppercase() {
            out.push(' ');
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn md_type(
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<md_model::TypeDescription, QueryError> {
    use bsl_stdlib::typedesc::{AllowedLength, AllowedSign, DateParts};
    let td = bsl_stdlib::typedesc::type_description_of(v)
        .ok_or_else(|| unobserved("a type of a query column that is not an ОписаниеТипов"))?;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let mut types = Vec::new();
    for t in td.types() {
        let x = ex
            .call_global("XMLТип", &mut [bsl_vm::Arg::Val(bsl_vm::Value::Type(*t))])
            .map_err(code)?;
        let text = |ex: &mut bsl_vm::Execution, m: &str| -> Result<String, QueryError> {
            match ex.get_member(&x, m).map_err(code)? {
                bsl_vm::Value::String(s) => Ok(s.to_string_lossy()),
                _ => Err(unobserved("a type of a query column without its XML name")),
            }
        };
        let (local, mut uri) = (text(ex, "ИмяТипа")?, text(ex, "URIПространстваИмен")?);
        if uri == "http://v8.1c.ru/data" && local == "Null" {
            continue;
        }
        if uri.is_empty()
            && ["CatalogRef.", "DocumentRef.", "EnumRef."]
                .iter()
                .any(|p| local.starts_with(p))
        {
            uri = "http://v8.1c.ru/8.1/data/enterprise/current-config".to_string();
        }
        if !(uri == "http://www.w3.org/2001/XMLSchema"
            || uri == "http://v8.1c.ru/8.1/data/enterprise/current-config")
        {
            return Err(unobserved(format!(
                "the type {{{uri}}}{local} of a query column"
            )));
        }
        let name = md_model::XmlTypeName {
            namespace: match md_model::FixedNamespace::from_uri(&uri) {
                Some(ns) => md_model::TypeNamespace::Fixed(ns),
                None => md_model::TypeNamespace::Uri(uri.clone()),
            },
            local,
        };
        types.push(md_model::TypeRef {
            name,
            set: false,
            type_id: None,
        });
    }
    let n = td.number();
    let s = td.string();
    Ok(md_model::TypeDescription {
        types,
        number: Some(md_model::NumberQualifiers {
            digits: n.digits,
            fraction: n.fraction,
            nonnegative: n.sign == AllowedSign::Nonnegative,
        }),
        string: Some(md_model::StringQualifiers {
            length: s.length,
            fixed: s.allowed == AllowedLength::Fixed,
        }),
        date: Some(match td.date().parts {
            DateParts::Date => md_model::DateFractions::Date,
            DateParts::Time => md_model::DateFractions::Time,
            DateParts::DateTime => md_model::DateFractions::DateTime,
        }),
        binary: None,
    })
}

fn set_values(
    ex: &mut bsl_vm::Execution,
    list: &bsl_vm::Value,
    names: &[&str],
) -> Result<Vec<(String, bsl_vm::Value)>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let params = ex.get_member(list, "Параметры").map_err(code)?;
    let mut out = Vec::new();
    for name in names {
        let it = ex
            .call_method(
                &params,
                "НайтиЗначениеПараметра",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(*name))],
                true,
            )
            .map_err(code)?;
        if matches!(it, bsl_vm::Value::Undefined)
            || !matches!(
                ex.get_member(&it, "Использование").map_err(code)?,
                bsl_vm::Value::Bool(true)
            )
        {
            continue;
        }
        let v = ex.get_member(&it, "Значение").map_err(code)?;
        out.push(((*name).to_string(), v));
    }
    out.sort_by_key(|(n, _)| collation_key(n));
    Ok(out)
}

pub(crate) fn rows_query(l: &ManualList) -> String {
    let mut add = Vec::new();
    for (en, ru) in MANUAL_SERVICE {
        let selected = match en {
            "Ref" => l.ref_selected,
            "IsFolder" => l.folder_selected,
            _ => false,
        };
        if !selected {
            add.push(format!("{}.{ru} КАК {ru}", l.alias));
        }
    }
    let text = l.query.trim_start();
    let rest = &text["ВЫБРАТЬ".len()..];
    let a = &l.alias;
    format!(
        "ВЫБРАТЬ {},{rest}\nУПОРЯДОЧИТЬ ПО {a}.ЭтоГруппа УБЫВ, {a}.Наименование, {a}.Ссылка",
        add.join(", ")
    )
}

pub(crate) fn run_query(
    ex: &mut bsl_vm::Execution,
    text: &str,
    values: &[(String, bsl_vm::Value)],
) -> Result<bsl_vm::Value, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let q = ex
        .construct_by_name("Запрос", &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(text))])
        .map_err(code)?;
    for (n, v) in values {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [
                bsl_vm::Arg::Val(bsl_vm::Value::from(n.as_str())),
                bsl_vm::Arg::Val(v.clone()),
            ],
            false,
        )
        .map_err(code)?;
    }
    ex.call_method(&q, "Выполнить", &mut [], true).map_err(code)
}

pub(crate) fn manual_list<'a>(
    ex: &mut bsl_vm::Execution,
    cfg: &'a Configuration,
    items: &[form_model::Item],
    form_text: &str,
    name: &str,
    list: Option<&bsl_vm::Value>,
) -> Result<ManualList<'a>, QueryError> {
    let attr = list_attr(form_text, name);
    let main = attr
        .main_table
        .as_deref()
        .ok_or_else(|| unobserved("a dynamic list with a query of its own without a main table"))?;
    let table = main_table(cfg, main)?;
    if table.object.kind != MdKind::Catalog
        || !table.hierarchical
        || matches!(table.object.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty())
    {
        return Err(unobserved(format!(
            "a dynamic list with a query of its own whose main table is {main} (only a hierarchical catalog \
             without owners is given)"
        )));
    }
    let query = attr.query_text.clone().unwrap_or_default();
    let tokens = words(&query);
    if !tokens.first().is_some_and(|w| same_word(w, "ВЫБРАТЬ")) {
        return Err(unobserved(
            "a dynamic list whose query does not start with ВЫБРАТЬ",
        ));
    }
    for w in [
        "ПЕРВЫЕ",
        "РАЗЛИЧНЫЕ",
        "РАЗРЕШЕННЫЕ",
        "ОБЪЕДИНИТЬ",
        "СГРУППИРОВАТЬ",
        "ПОМЕСТИТЬ",
        "ИТОГИ",
        "УПОРЯДОЧИТЬ",
        "ИМЕЮЩИЕ",
        ";",
    ] {
        if tokens.iter().any(|t| same_word(t, w)) {
            return Err(unobserved(format!("a dynamic list whose query has {w}")));
        }
    }
    let full = format!("Справочник.{}", table.object.name);
    let full_words = words(&full);
    let mut aliases = Vec::new();
    for i in 0..tokens.len().saturating_sub(4) {
        if same_word(&tokens[i], &full_words[0])
            && tokens[i + 1] == "."
            && same_word(&tokens[i + 2], &full_words[2])
            && same_word(&tokens[i + 3], "КАК")
        {
            aliases.push(tokens[i + 4].clone());
        }
    }
    let [alias] = aliases.as_slice() else {
        return Err(unobserved(format!(
            "a dynamic list whose query reads its main table {full} not once under an alias"
        )));
    };
    let alias = alias.clone();
    let from = tokens
        .iter()
        .position(|t| same_word(t, "ИЗ"))
        .unwrap_or(tokens.len());
    let select = &tokens[..from];
    let description = column_of(select, &alias, "Наименование").ok_or_else(|| {
        unobserved("a dynamic list whose query does not select the description of its catalog")
    })?;
    let ref_col = column_of(select, &alias, "Ссылка");
    let folder_col = column_of(select, &alias, "ЭтоГруппа");
    if column_of(select, &alias, "ПометкаУдаления").is_some()
        || column_of(select, &alias, "Родитель").is_some()
        || ref_col.as_deref().is_some_and(|c| c != "Ссылка")
        || folder_col.as_deref().is_some_and(|c| c != "ЭтоГруппа")
    {
        return Err(unobserved(
            "a dynamic list whose query selects a service field of its main table under another name",
        ));
    }
    let virtual_table = tokens.windows(3).any(|w| {
        w[0] == "."
            && [
                "Остатки",
                "Обороты",
                "ОстаткиИОбороты",
                "СрезПоследних",
                "СрезПервых",
            ]
            .iter()
            .any(|v| same_word(&w[1], v))
            && w[2] == "("
    });
    let always: Vec<&'static str> = attr
        .use_always
        .iter()
        .map(|f| match f.as_str() {
            "IsFolder" => Ok("IsFolder"),
            other => Err(unobserved(format!(
                "the field {other} of a dynamic list used always"
            ))),
        })
        .collect::<Result<_, _>>()?;
    let folder_selected = folder_col.is_some();
    if folder_selected && !always.contains(&"IsFolder") {
        return Err(unobserved(
            "a dynamic list whose query selects ЭтоГруппа that is not used always",
        ));
    }
    let code_err = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let q = ex
        .construct_by_name(
            "Запрос",
            &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(query.as_str()))],
        )
        .map_err(code_err)?;
    let found = ex
        .call_method(&q, "НайтиПараметры", &mut [], true)
        .map_err(code_err)?;
    let n = match ex
        .call_method(&found, "Количество", &mut [], true)
        .map_err(code_err)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut params = Vec::new();
    let mut defaults = Vec::new();
    for i in 0..n {
        let p = ex
            .index_get(&found, &bsl_vm::Value::from(i as i64))
            .map_err(code_err)?;
        let pname = match ex.get_member(&p, "Имя").map_err(code_err)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        let vm_ty = ex.get_member(&p, "ТипЗначения").map_err(code_err)?;
        let ty = md_type(ex, &vm_ty)?;
        let empty = ex
            .call_method(&vm_ty, "ПривестиЗначение", &mut [], true)
            .map_err(code_err)?;
        defaults.push((pname.clone(), empty));
        if !(ty.types.len() == 1 && ty.types[0].name.to_string().starts_with("cfg:CatalogRef.")) {
            return Err(unobserved(format!(
                "the parameter {pname} of the query of a dynamic list of a type other than a catalog reference"
            )));
        }
        params.push((pname, ty));
    }
    params.sort_by_key(|(n, _)| collation_key(n));
    let names: Vec<&str> = params.iter().map(|(n, _)| n.as_str()).collect();
    let values = match list {
        Some(list) => set_values(ex, list, &names)?,
        None => {
            defaults.sort_by_key(|(n, _)| collation_key(n));
            defaults
        }
    };
    let mut fixed = Vec::new();
    for (n, v) in &values {
        let x = ex
            .call_global("XMLТипЗнч", &mut [bsl_vm::Arg::Val(v.clone())])
            .map_err(code_err)?;
        let tname = match ex.get_member(&x, "ИмяТипа").map_err(code_err)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        if !tname.starts_with("CatalogRef.") {
            return Err(unobserved(format!(
                "the value of the parameter {n} of a dynamic list that is not a catalog reference"
            )));
        }
        let text = match ex
            .call_global("XMLСтрока", &mut [bsl_vm::Arg::Val(v.clone())])
            .map_err(code_err)?
        {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        fixed.push((n.clone(), format!("cfg:{tname}"), text));
    }
    for (n, _) in &params {
        if !values.iter().any(|(v, _)| same_word(v, n)) {
            return Err(unobserved(format!(
                "the parameter {n} of the query of a dynamic list the code did not set"
            )));
        }
    }
    let own: Vec<String> = table
        .object
        .children
        .iter()
        .filter(|c| c.tag == ChildTag::Attribute)
        .filter_map(|c| column_of(select, &alias, &c.name))
        .collect();
    let mut l = ManualList {
        table,
        alias,
        query,
        columns: Vec::new(),
        shown: Vec::new(),
        always,
        folder_selected,
        ref_selected: ref_col.is_some(),
        picture: super::rows::has_row_picture(form_text, name),
        order: description.clone(),
        description,
        own,
        virtual_table,
        params,
        values,
        fixed,
    };
    let result = run_query(ex, &rows_query(&l), &l.values)?;
    let cols = ex.get_member(&result, "Колонки").map_err(code_err)?;
    let n = match ex
        .call_method(&cols, "Количество", &mut [], true)
        .map_err(code_err)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let added = MANUAL_SERVICE.len() - usize::from(l.ref_selected) - usize::from(l.folder_selected);
    for i in added..n {
        let c = ex
            .call_method(
                &cols,
                "Получить",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                true,
            )
            .map_err(code_err)?;
        let cname = match ex.get_member(&c, "Имя").map_err(code_err)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        let ty = ex.get_member(&c, "ТипЗначения").map_err(code_err)?;
        let ty = md_type(ex, &ty)?;
        l.columns.push((cname, ty));
    }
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
    for p in paths {
        let Some(rest) = p.strip_prefix(name).and_then(|r| r.strip_prefix('.')) else {
            continue;
        };
        let field = rest.split('.').next().unwrap_or(rest);
        if rest != field {
            return Err(unobserved(format!("the field {rest} of a dynamic list")));
        }
        let Some((c, _)) = l.columns.iter().find(|(c, _)| same_word(c, field)) else {
            return Err(unobserved(format!(
                "the field {field} of a dynamic list with a query of its own that is not a column of its query"
            )));
        };
        if !l.shown.contains(c) {
            l.shown.push(c.clone());
        }
    }
    Ok(l)
}
