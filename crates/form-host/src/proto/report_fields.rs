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

fn register_field<'c>(o: &'c MdObject, table: &str, name: &str) -> Result<Typed<'c>, QueryError> {
    let typed = |c: &'c md_model::Child| -> Result<Typed<'c>, QueryError> {
        let ty = c
            .type_desc()
            .ok_or_else(|| unobserved(format!("the field {} without a type", c.name)))?;
        Ok(Typed::Value(kind_of(&c.name, ty)?, Some(c), false))
    };
    if let Some(c) = child(o, ChildTag::Dimension, name) {
        return typed(c);
    }
    let suffixes: &[&str] = match (o.kind, table) {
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
    for (tag, want) in [
        ("fieldUse", "2"),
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
            let p = params
                .iter()
                .find(|p| is(kid_text(**p, "name"), field))
                .ok_or_else(|| unobserved(format!("the field {path} the query does not select")))?;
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
            });
            continue;
        };
        let source = sources
            .iter()
            .find(|s| is(&s.alias, &parts[0]))
            .ok_or_else(|| unobserved(format!("the source {} of {path}", parts[0])))?;
        let typed = match source.object.kind {
            MdKind::Catalog => catalog_path(cfg, source.object, &parts[1..])?,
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
                register_field(source.object, table, &parts[1])?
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
            Kind::Ref(_) if own_ref => (false, Some("FoldersAndItems".to_string())),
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
            links: Vec::new(),
            inputs: true,
        });
    }
    fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
    let mut out = String::new();
    for f in &fields {
        write_field(&mut out, f, FieldUse::Filter);
    }
    if !params.is_empty() {
        out.push_str(
            "<item><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></item>",
        );
    }
    Ok(answer(&out))
}
