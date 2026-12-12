use md_model::{ChildTag, Configuration, MdKind, MdObject, Value as MdValue};

use super::dcs::{Field, FieldUse, Kind, answer, kind_of, quick_choice, write_field};
use super::query::QueryError;

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!("getChildFields of a report: {}", what.into()))
}

fn kid<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn kid_text<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
    kid(n, name).and_then(|c| c.text()).unwrap_or("")
}

pub(crate) fn report_of<'c>(cfg: &'c Configuration, body: &[u8]) -> Option<&'c MdObject> {
    let text = std::str::from_utf8(body).ok()?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    let ty = kid_text(doc.root_element(), "reportObjectType");
    if ty.is_empty() {
        return None;
    }
    cfg.objects.iter().find(|o| {
        o.kind == MdKind::Report
            && o.generated_types
                .iter()
                .any(|g| g.category == "Object" && g.type_id.to_string().eq_ignore_ascii_case(ty))
    })
}

fn title_text(n: roxmltree::Node) -> Option<String> {
    let item = n
        .children()
        .filter(|c| c.tag_name().name() == "item")
        .find(|i| {
            i.children()
                .any(|l| l.tag_name().name() == "lang" && l.text() == Some("ru"))
        });
    match item {
        Some(i) => kid(i, "content").and_then(|c| c.text()).map(str::to_string),
        None => n.text().map(str::to_string),
    }
    .filter(|t| !t.trim().is_empty())
}

fn title_of_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_lowercase();
        out.push(c);
    }
    out
}

fn tokens(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in q.chars() {
        if c.is_alphanumeric() || c == '_' || c == '&' {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if !c.is_whitespace() {
            out.push(c.to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn is(t: &str, word: &str) -> bool {
    bsl_prim::fold_name(t) == bsl_prim::fold_name(word)
}

struct Source<'c> {
    alias: String,
    object: &'c MdObject,
    table: Option<String>,
}

fn sources<'c>(cfg: &'c Configuration, t: &[String]) -> Result<Vec<Source<'c>>, QueryError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < t.len() {
        let kind = match t[i].as_str() {
            w if is(w, "Справочник") => MdKind::Catalog,
            w if is(w, "Документ") => MdKind::Document,
            w if is(w, "РегистрНакопления") => MdKind::AccumulationRegister,
            w if is(w, "РегистрСведений") => MdKind::InformationRegister,
            _ => {
                i += 1;
                continue;
            }
        };
        if t[i + 1] != "." {
            i += 1;
            continue;
        }
        let name = &t[i + 2];
        let object = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind && is(&o.name, name))
            .ok_or_else(|| unobserved(format!("the source {} {name}", t[i])))?;
        let mut j = i + 3;
        let mut table = None;
        if t.get(j).map(String::as_str) == Some(".") {
            table = t.get(j + 1).cloned();
            j += 2;
            if t.get(j).map(String::as_str) == Some("(") {
                let mut depth = 0;
                while j < t.len() {
                    match t[j].as_str() {
                        "(" => depth += 1,
                        ")" => {
                            depth -= 1;
                            if depth == 0 {
                                j += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
            }
        }
        if !t.get(j).is_some_and(|w| is(w, "КАК")) {
            return Err(unobserved(format!("the source {name} without an alias")));
        }
        let alias = t
            .get(j + 1)
            .cloned()
            .ok_or_else(|| unobserved("a source without an alias"))?;
        out.push(Source {
            alias,
            object,
            table,
        });
        i = j + 2;
    }
    Ok(out)
}

fn columns(t: &[String]) -> Result<Vec<(String, Vec<String>)>, QueryError> {
    let start = t
        .iter()
        .position(|w| is(w, "ВЫБРАТЬ"))
        .ok_or_else(|| unobserved("a query without ВЫБРАТЬ"))?;
    let end = t
        .iter()
        .position(|w| is(w, "ИЗ"))
        .ok_or_else(|| unobserved("a query without ИЗ"))?;
    let mut out = Vec::new();
    for item in t[start + 1..end].split(|w| w == ",") {
        let (path, name) = match item {
            [p @ .., k, n] if is(k, "КАК") => (p, n.clone()),
            p => (p, p.last().cloned().unwrap_or_default()),
        };
        let mut parts = Vec::new();
        for (k, w) in path.iter().enumerate() {
            match (k % 2, w.as_str()) {
                (1, ".") => {}
                (0, w) if w != "." && w.chars().all(|c| c.is_alphanumeric() || c == '_') => {
                    parts.push(w.to_string())
                }
                _ => {
                    return Err(unobserved(format!(
                        "the column {name} of an expression of the query"
                    )));
                }
            }
        }
        if parts.len() < 2 {
            return Err(unobserved(format!("the column {name} of the query")));
        }
        out.push((name, parts));
    }
    Ok(out)
}

enum Typed<'c> {
    Value(Kind, Option<&'c md_model::Child>, bool),
    Storage,
}

fn child<'c>(o: &'c MdObject, tag: ChildTag, name: &str) -> Option<&'c md_model::Child> {
    o.children
        .iter()
        .find(|c| c.tag == tag && is(&c.name, name))
}

fn text_prop(o: &MdObject, name: &str) -> Option<String> {
    match o.prop(name)? {
        MdValue::Text(t) => Some(t.trim().to_string()),
        _ => None,
    }
}

fn num_prop(o: &MdObject, name: &str, default: u32) -> u32 {
    text_prop(o, name)
        .and_then(|t| t.parse().ok())
        .unwrap_or(default)
}

fn catalog_path<'c>(
    cfg: &'c Configuration,
    o: &'c MdObject,
    path: &[String],
) -> Result<Typed<'c>, QueryError> {
    let name = path.first().ok_or_else(|| unobserved("an empty path"))?;
    let rest = &path[1..];
    if is(name, "Ссылка") && rest.is_empty() {
        return Ok(Typed::Value(
            Kind::Ref(format!("CatalogRef.{}", o.name)),
            None,
            true,
        ));
    }
    if is(name, "Наименование") && rest.is_empty() {
        return Ok(Typed::Value(
            Kind::Str(num_prop(o, "DescriptionLength", 25)),
            None,
            false,
        ));
    }
    let c = child(o, ChildTag::Attribute, name)
        .ok_or_else(|| unobserved(format!("the field {name} of {}", o.name)))?;
    let ty = c
        .type_desc()
        .ok_or_else(|| unobserved(format!("the field {name} without a type")))?;
    if ty.types.len() == 1 && ty.types[0].name.to_string() == "v8:ValueStorage" {
        return Ok(Typed::Storage);
    }
    let kind = kind_of(name, ty)?;
    if rest.is_empty() {
        return Ok(Typed::Value(kind, Some(c), false));
    }
    match &kind {
        Kind::Ref(r) if r.starts_with("CatalogRef.") => {
            let target = cfg
                .objects
                .iter()
                .find(|x| x.kind == MdKind::Catalog && x.name == r["CatalogRef.".len()..])
                .ok_or_else(|| unobserved(format!("the catalog of {name}")))?;
            catalog_path(cfg, target, rest)
        }
        _ => Err(unobserved(format!("the fields of the field {name}"))),
    }
}

type Links = Vec<(String, String, String)>;

fn document_path<'c>(
    o: &'c MdObject,
    path: &[String],
) -> Result<(Typed<'c>, String, Links), QueryError> {
    let [name] = path else {
        return Err(unobserved(format!(
            "the fields of the field {}",
            path.join(".")
        )));
    };
    let standard = |en: &str, title: &str| {
        super::dcs::standard_synonym(o, en).unwrap_or_else(|| title.to_string())
    };
    let value = |k: Kind, own_ref: bool| Typed::Value(k, None, own_ref);
    if is(name, "Ссылка") {
        return Ok((
            value(Kind::Ref(format!("DocumentRef.{}", o.name)), true),
            standard("Ref", "Ссылка"),
            Vec::new(),
        ));
    }
    if is(name, "Номер") {
        if matches!(o.prop("NumberType"), Some(MdValue::Text(t)) if t.trim() != "String") {
            return Err(unobserved(format!("the number of {} not a string", o.name)));
        }
        return Ok((
            value(Kind::Str(num_prop(o, "NumberLength", 9)), false),
            standard("Number", "Номер"),
            Vec::new(),
        ));
    }
    if is(name, "Дата") {
        return Ok((
            value(Kind::Date("DateTime"), false),
            standard("Date", "Дата"),
            Vec::new(),
        ));
    }
    if is(name, "Проведен") {
        return Ok((
            value(Kind::Bool, false),
            standard("Posted", "Проведен"),
            Vec::new(),
        ));
    }
    if is(name, "ПометкаУдаления") {
        return Ok((
            value(Kind::Bool, false),
            standard("DeletionMark", "Пометка удаления"),
            Vec::new(),
        ));
    }
    let c = child(o, ChildTag::Attribute, name)
        .ok_or_else(|| unobserved(format!("the field {name} of {}", o.name)))?;
    let ty = c
        .type_desc()
        .ok_or_else(|| unobserved(format!("the field {name} without a type")))?;
    if ty.types.len() == 1 && ty.types[0].name.to_string() == "v8:ValueStorage" {
        return Ok((Typed::Storage, String::new(), Vec::new()));
    }
    let title = c
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map(|(_, t)| t.clone())
        .unwrap_or_else(|| title_of_name(&c.name));
    let links = super::dcs::links(o, c)?;
    Ok((
        Typed::Value(kind_of(name, ty)?, Some(c), false),
        title,
        links,
    ))
}

const PERIODS: [(&str, &str); 10] = [
    ("ПериодСекунда", "Период, секунда"),
    ("ПериодМинута", "Период, минута"),
    ("ПериодЧас", "Период, час"),
    ("ПериодДень", "Период, день"),
    ("ПериодНеделя", "Период, неделя"),
    ("ПериодДекада", "Период, декада"),
    ("ПериодМесяц", "Период, месяц"),
    ("ПериодКвартал", "Период, квартал"),
    ("ПериодПолугодие", "Период, полугодие"),
    ("ПериодГод", "Период, год"),
];

const BALANCES_AND_TURNOVERS: [(&str, &str); 5] = [
    ("НачальныйОстаток", "Начальный остаток"),
    ("КонечныйОстаток", "Конечный остаток"),
    ("Оборот", "Оборот"),
    ("Приход", "Приход"),
    ("Расход", "Расход"),
];

fn register_title(o: &MdObject, table: &str, name: &str) -> Option<String> {
    if !is(table, "ОстаткиИОбороты") {
        return None;
    }
    if let Some((_, t)) = PERIODS.iter().find(|(p, _)| is(p, name)) {
        return Some((*t).to_string());
    }
    BALANCES_AND_TURNOVERS.iter().find_map(|(suffix, t)| {
        let base = name.strip_suffix(suffix)?;
        let c = child(o, ChildTag::Resource, base)?;
        let syn = c
            .synonym
            .0
            .iter()
            .find(|(l, s)| l == "ru" && !s.is_empty())
            .map(|(_, s)| s.clone())
            .unwrap_or_else(|| c.name.clone());
        Some(format!("{syn} {t}"))
    })
}

fn register_field<'c>(
    cfg: &Configuration,
    o: &'c MdObject,
    table: &str,
    name: &str,
) -> Result<Typed<'c>, QueryError> {
    let typed = |c: &'c md_model::Child| -> Result<Typed<'c>, QueryError> {
        let ty = c
            .type_desc()
            .ok_or_else(|| unobserved(format!("the field {} without a type", c.name)))?;
        Ok(Typed::Value(kind_of(&c.name, ty)?, Some(c), false))
    };
    if let Some(c) = child(o, ChildTag::Dimension, name) {
        return typed(c);
    }
    if o.kind == MdKind::AccumulationRegister && is(table, "ОстаткиИОбороты") {
        if PERIODS.iter().any(|(p, _)| is(p, name)) {
            return Ok(Typed::Value(Kind::Date("DateTime"), None, false));
        }
        if is(name, "Регистратор") {
            let full = format!("AccumulationRegister.{}", o.name);
            let mut docs: Vec<(String, String)> = cfg
                .objects
                .iter()
                .filter(|d| d.kind == MdKind::Document)
                .filter(|d| {
                    matches!(d.prop("RegisterRecords"), Some(MdValue::RefList(l))
                        if l.iter().any(|r| r.id == Some(o.id) || r.name == full))
                })
                .filter_map(|d| {
                    d.generated_types
                        .iter()
                        .find(|g| g.category == "Ref")
                        .map(|g| (g.type_id.to_string(), format!("DocumentRef.{}", d.name)))
                })
                .collect();
            if docs.is_empty() {
                return Err(unobserved(format!(
                    "the register {} without recorders",
                    o.name
                )));
            }
            docs.sort();
            return Ok(Typed::Value(
                Kind::Refs(docs.into_iter().map(|(_, t)| t).collect()),
                None,
                true,
            ));
        }
    }
    let suffixes: &[&str] = match (o.kind, table) {
        (MdKind::AccumulationRegister, t) if is(t, "ОстаткиИОбороты") => &[
            "НачальныйОстаток",
            "КонечныйОстаток",
            "Оборот",
            "Приход",
            "Расход",
        ],
        (MdKind::AccumulationRegister, t) if is(t, "Остатки") => &["Остаток"],
        (MdKind::AccumulationRegister, t) if is(t, "Обороты") => &["Оборот"],
        (MdKind::InformationRegister, t) if is(t, "СрезПоследних") => &[""],
        _ => {
            return Err(unobserved(format!(
                "the virtual table {table} of {}",
                o.name
            )));
        }
    };
    if is(name, "Период") && !is(table, "Остатки") {
        return Ok(Typed::Value(Kind::Date("DateTime"), None, false));
    }
    for suffix in suffixes {
        let Some(base) = name.strip_suffix(suffix) else {
            continue;
        };
        let tags: &[ChildTag] = if suffix.is_empty() {
            &[ChildTag::Resource, ChildTag::Attribute]
        } else {
            &[ChildTag::Resource]
        };
        if let Some(c) = tags.iter().find_map(|t| child(o, *t, base)) {
            return typed(c);
        }
    }
    Err(unobserved(format!(
        "the field {name} of {}.{table}",
        o.name
    )))
}

pub(crate) fn child_fields(
    cfg: &Configuration,
    body: &[u8],
    schema: &[u8],
) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body).map_err(|_| unobserved("the request is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the request: {e}")))?;
    let r = doc.root_element();
    let selection = kid_text(r, "fieldUse") == "1";
    for (tag, want) in [
        ("fieldUse", if selection { "1" } else { "2" }),
        ("parentFieldPath", ""),
        ("setupObjectPath", ""),
        ("levelCount", "1"),
        ("orderType", "1"),
        ("onlyWithUserAccess", "true"),
        ("onlyWithFeatureAccess", "true"),
    ] {
        let v = kid_text(r, tag);
        if v != want {
            return Err(unobserved(format!("{tag} {v}")));
        }
    }
    let (fields, with_params) = filter_fields(cfg, schema)?;
    if selection {
        return selection_fields(fields, &resource_paths(schema)?);
    }
    let mut out = String::new();
    for f in &fields {
        write_field(&mut out, f, FieldUse::Filter);
    }
    if with_params {
        out.push_str(
            "<item><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></item>",
        );
    }
    Ok(answer(&out))
}

fn selection_fields(fields: Vec<Field>, resources: &[String]) -> Result<String, QueryError> {
    let (res, plain): (Vec<Field>, Vec<Field>) = fields
        .into_iter()
        .partition(|f| resources.iter().any(|r| is(r, &f.int)));
    let mut out = String::new();
    for f in &plain {
        if !matches!(f.kind, Kind::Date(_) | Kind::Ref(_)) {
            return Err(unobserved(format!(
                "the field {} of the selection neither a date nor a reference",
                f.int
            )));
        }
        write_field(&mut out, f, FieldUse::Selection);
    }
    for f in &res {
        if !matches!(f.kind, Kind::Num { .. }) {
            return Err(unobserved(format!("the resource {} not a number", f.int)));
        }
        let mut one = String::new();
        write_field(&mut one, f, FieldUse::Selection);
        out.push_str(&one.replace("<isLeaf>true</isLeaf>", "<isResource>true</isResource>"));
    }
    Ok(answer(&out))
}

fn resource_paths(schema: &[u8]) -> Result<Vec<String>, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    Ok(doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "totalField")
        .map(|c| kid_text(c, "dataPath").to_string())
        .collect())
}

pub(crate) fn field_info(body: &[u8], schema: &[u8]) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body).map_err(|_| unobserved("the request is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the request: {e}")))?;
    let r = doc.root_element();
    for (tag, want) in [
        ("fieldUse", "2"),
        ("setupObjectPath", ""),
        ("onlyWithUserAccess", "true"),
        ("onlyWithFeatureAccess", "true"),
        ("multipleFields", "true"),
    ] {
        let v = kid_text(r, tag);
        if v != want {
            return Err(unobserved(format!("getFieldInfo with {tag} {v}")));
        }
    }
    let path = kid_text(r, "fieldPath");
    let Some(name) = path
        .strip_prefix("ПараметрыДанных.")
        .filter(|n| !n.is_empty() && !n.contains('.'))
    else {
        return Err(unobserved(format!("getFieldInfo of the field {path}")));
    };
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let p = doc
        .root_element()
        .children()
        .find(|c| c.tag_name().name() == "parameter" && is(kid_text(*c, "name"), name))
        .ok_or_else(|| {
            unobserved(format!(
                "getFieldInfo of the parameter {name} not in the schema"
            ))
        })?;
    let name = kid_text(p, "name");
    let types: Vec<_> = kid(p, "valueType")
        .map(|t| {
            t.children()
                .filter(|c| c.tag_name().name() == "Type")
                .filter_map(|c| c.text())
                .collect()
        })
        .unwrap_or_default();
    let [ty] = types.as_slice() else {
        return Err(unobserved(format!(
            "getFieldInfo of the parameter {name} of a composite type"
        )));
    };
    let r = ty
        .split_once(':')
        .map(|(_, l)| l)
        .filter(|l| l.contains("Ref."))
        .ok_or_else(|| {
            unobserved(format!(
                "getFieldInfo of the parameter {name} of the type {ty}"
            ))
        })?;
    let title = kid(p, "title")
        .and_then(title_text)
        .unwrap_or_else(|| title_of_name(name));
    let mut out = String::from("<item><dataPathInt>DataParameters.");
    super::xml::escape(name, &mut out);
    out.push_str("</dataPathInt><dataPathRus>ПараметрыДанных.");
    super::xml::escape(name, &mut out);
    out.push_str("</dataPathRus><title>Параметры.");
    super::xml::escape(&title, &mut out);
    out.push_str(
        "</title><valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">d4p1:",
    );
    super::xml::escape(r, &mut out);
    out.push_str(
        "</Type></valueType><isLeaf>true</isLeaf><availableCompareKind>64387</availableCompareKind></item>",
    );
    Ok(answer(&out))
}

pub(crate) fn cached_fields(cfg: &Configuration, schema: &[u8]) -> Result<String, QueryError> {
    let (fields, with_params) = filter_fields(cfg, schema)?;
    let mut out = String::from("<fields><use>4</use>");
    for f in &fields {
        super::dcs::write_field_as(&mut out, f, FieldUse::Filter, true);
    }
    if with_params {
        out.push_str(
            "<field><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></field>",
        );
    }
    out.push_str("</fields>");
    Ok(out)
}

pub(crate) fn source_title(cfg: &Configuration, schema: &[u8], path: &str) -> Option<String> {
    let text = std::str::from_utf8(schema).ok()?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    let set = doc
        .root_element()
        .children()
        .find(|c| c.tag_name().name() == "dataSet")?;
    let f = set
        .children()
        .find(|c| c.tag_name().name() == "field" && is(kid_text(*c, "dataPath"), path))?;
    if kid(f, "title").is_some() {
        return None;
    }
    let toks = tokens(kid_text(set, "query"));
    let sources = sources(cfg, &toks).ok()?;
    let columns = columns(&toks).ok()?;
    let (_, parts) = columns.iter().find(|(n, _)| is(n, kid_text(f, "field")))?;
    let [alias, attr] = parts.as_slice() else {
        return None;
    };
    let source = sources.iter().find(|s| is(&s.alias, alias))?;
    if source.table.is_some() || !matches!(source.object.kind, MdKind::Document | MdKind::Catalog) {
        return None;
    }
    let c = source.object.attributes().find(|c| is(&c.name, attr))?;
    c.synonym
        .0
        .iter()
        .find(|(l, _)| l == "ru")
        .map(|(_, t)| t.clone())
        .filter(|t| !t.is_empty())
}

fn filter_fields(cfg: &Configuration, schema: &[u8]) -> Result<(Vec<Field>, bool), QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let root = doc.root_element();
    let sets: Vec<_> = root
        .children()
        .filter(|c| c.tag_name().name() == "dataSet")
        .collect();
    let [set] = sets.as_slice() else {
        return Err(unobserved(format!("{} data sets", sets.len())));
    };
    if set.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")) != Some("DataSetQuery")
    {
        return Err(unobserved("a data set other than a query"));
    }
    let toks = tokens(kid_text(*set, "query"));
    let sources = sources(cfg, &toks)?;
    let columns = columns(&toks)?;
    let totals: Vec<(String, String)> = root
        .children()
        .filter(|c| c.tag_name().name() == "totalField")
        .map(|c| {
            (
                kid_text(c, "dataPath").to_string(),
                kid_text(c, "expression").replace(' ', ""),
            )
        })
        .collect();
    let params: Vec<_> = root
        .children()
        .filter(|c| c.tag_name().name() == "parameter")
        .collect();
    let mut fields = Vec::new();
    for f in set.children().filter(|c| c.tag_name().name() == "field") {
        if f.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            != Some("DataSetFieldField")
        {
            return Err(unobserved("a field of a data set of another kind"));
        }
        let path = kid_text(f, "dataPath").to_string();
        let field = kid_text(f, "field");
        let own_title = kid(f, "title").and_then(title_text);
        let Some((_, parts)) = columns.iter().find(|(n, _)| is(n, field)) else {
            let Some(p) = params.iter().find(|p| is(kid_text(**p, "name"), field)) else {
                let [source] = sources.as_slice() else {
                    return Err(unobserved(format!(
                        "the field {path} the query does not select"
                    )));
                };
                let Some(table) = source.table.as_deref() else {
                    return Err(unobserved(format!(
                        "the field {path} the query does not select"
                    )));
                };
                let Typed::Value(kind, _, _) = register_field(cfg, source.object, table, field)?
                else {
                    continue;
                };
                if matches!(kind, Kind::Ref(_)) {
                    fields.push(Field {
                        int: path.clone(),
                        rus: None,
                        title: own_title.unwrap_or_else(|| title_of_name(&path)),
                        kind,
                        predefined_name: false,
                        quick: false,
                        folders: None,
                        links: Vec::new(),
                        inputs: false,
                        type_link: None,
                    });
                    continue;
                }
                return Err(unobserved(format!(
                    "the field {path} of the virtual table not a reference"
                )));
            };
            let types: Vec<_> = kid(*p, "valueType")
                .map(|t| {
                    t.children()
                        .filter(|c| c.tag_name().name() == "Type")
                        .filter_map(|c| c.text())
                        .collect()
                })
                .unwrap_or_default();
            let [ty] = types.as_slice() else {
                return Err(unobserved(format!(
                    "the parameter {field} of a composite type"
                )));
            };
            let r = ty
                .split_once(':')
                .map(|(_, l)| l)
                .filter(|l| l.contains("Ref."))
                .ok_or_else(|| unobserved(format!("the parameter {field} of the type {ty}")))?;
            fields.push(Field {
                int: path.clone(),
                rus: None,
                title: own_title
                    .or_else(|| kid(*p, "title").and_then(title_text))
                    .unwrap_or_else(|| title_of_name(&path)),
                kind: Kind::Ref(r.to_string()),
                predefined_name: false,
                quick: false,
                folders: None,
                links: Vec::new(),
                inputs: false,
                type_link: None,
            });
            continue;
        };
        let source = sources
            .iter()
            .find(|s| is(&s.alias, &parts[0]))
            .ok_or_else(|| unobserved(format!("the source {} of {path}", parts[0])))?;
        let mut own_title = own_title;
        let mut links = Vec::new();
        let typed = match source.object.kind {
            MdKind::Catalog => catalog_path(cfg, source.object, &parts[1..])?,
            MdKind::Document if source.table.is_none() => {
                let (typed, title, l) = document_path(source.object, &parts[1..])?;
                for (p, f, m) in l {
                    if columns.iter().any(|(n, c)| {
                        is(n, &f) && c.len() == 2 && is(&c[0], &parts[0]) && is(&c[1], &f)
                    }) {
                        links.push((p, f, m));
                    }
                }
                own_title = own_title.or(Some(title));
                typed
            }
            _ => {
                if parts.len() != 2 {
                    return Err(unobserved(format!("the fields of the field {path}")));
                }
                let table = source.table.as_deref().ok_or_else(|| {
                    unobserved(format!(
                        "the register {} without a table",
                        source.object.name
                    ))
                })?;
                if own_title.is_none() {
                    own_title = register_title(source.object, table, &parts[1]);
                }
                register_field(cfg, source.object, table, &parts[1])?
            }
        };
        let (kind, own, own_ref) = match typed {
            Typed::Storage => continue,
            Typed::Value(k, c, r) => (k, c, r),
        };
        let resource = totals
            .iter()
            .any(|(p, e)| is(p, &path) && is(e, &format!("Сумма({path})")));
        let kind = match kind {
            Kind::Num { fraction, .. } if resource => Kind::Num {
                digits: 38,
                fraction,
                nonnegative: false,
            },
            _ if resource => return Err(unobserved(format!("the resource {path} not a number"))),
            k => k,
        };
        let (quick, folders) = match &kind {
            Kind::Ref(_) | Kind::Refs(_) if own_ref => (false, Some("FoldersAndItems".to_string())),
            Kind::Ref(r) => {
                let setting = own.and_then(|c| match c.prop("QuickChoice") {
                    Some(MdValue::Text(t)) => Some(t.trim().to_string()),
                    _ => None,
                });
                let folders = match own.and_then(|c| c.prop("ChoiceFoldersAndItems")) {
                    Some(MdValue::Text(t)) => t.trim().to_string(),
                    _ => "Items".to_string(),
                };
                (quick_choice(cfg, r, setting.as_deref())?, Some(folders))
            }
            _ => (false, None),
        };
        fields.push(Field {
            int: path.clone(),
            rus: None,
            title: own_title.unwrap_or_else(|| title_of_name(&path)),
            kind,
            predefined_name: false,
            quick,
            folders,
            links,
            inputs: true,
            type_link: None,
        });
    }
    fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
    Ok((fields, !params.is_empty()))
}
