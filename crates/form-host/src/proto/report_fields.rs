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
        let after_from_join =
            i > 0 && (is(&t[i - 1], "ИЗ") || is(&t[i - 1], "СОЕДИНЕНИЕ") || t[i - 1] == ",");
        if !after_from_join {
            i += 1;
            continue;
        }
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
        let alias = if t.get(j).is_some_and(|w| is(w, "КАК")) {
            let a = t
                .get(j + 1)
                .cloned()
                .ok_or_else(|| unobserved("a source without an alias"))?;
            j += 2;
            a
        } else {
            name.clone()
        };
        out.push(Source {
            alias,
            object,
            table,
        });
        i = j;
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ColExpr {
    Path(Vec<String>),
    Numeric,
}

fn split_top_level_commas(slice: &[String]) -> Vec<&[String]> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (idx, tok) in slice.iter().enumerate() {
        match tok.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                out.push(&slice[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start <= slice.len() {
        out.push(&slice[start..]);
    }
    out
}

fn parse_dotted_path(expr: &[String]) -> Option<Vec<String>> {
    if expr.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for (k, w) in expr.iter().enumerate() {
        match (k % 2, w.as_str()) {
            (1, ".") => {}
            (0, w) if w != "." && w.chars().all(|c| c.is_alphanumeric() || c == '_') => {
                parts.push(w.to_string())
            }
            _ => return None,
        }
    }
    (parts.len() >= 2).then_some(parts)
}

fn parse_select_list(slice: &[String]) -> Result<Vec<(String, ColExpr)>, QueryError> {
    let mut out = Vec::new();
    for item in split_top_level_commas(slice) {
        if item.is_empty() {
            continue;
        }
        let (expr_slice, name) = if item.len() >= 3 && is(&item[item.len() - 2], "КАК") {
            (&item[..item.len() - 2], item[item.len() - 1].clone())
        } else {
            (item, item.last().cloned().unwrap_or_default())
        };
        if let Some(parts) = parse_dotted_path(expr_slice) {
            out.push((name, ColExpr::Path(parts)));
            continue;
        }
        if expr_slice.len() >= 4
            && (is(&expr_slice[0], "МАКСИМУМ") || is(&expr_slice[0], "МИНИМУМ"))
            && expr_slice[1] == "("
            && expr_slice[expr_slice.len() - 1] == ")"
            && let Some(parts) = parse_dotted_path(&expr_slice[2..expr_slice.len() - 1])
        {
            out.push((name, ColExpr::Path(parts)));
            continue;
        }
        let has_arith = expr_slice
            .iter()
            .any(|w| matches!(w.as_str(), "*" | "/" | "+" | "-"))
            || expr_slice
                .first()
                .is_some_and(|w| is(w, "ВЫБОР") || is(w, "КОЛИЧЕСТВО") || is(w, "СРЕДНЕЕ"));
        if has_arith {
            out.push((name, ColExpr::Numeric));
            continue;
        }
        return Err(unobserved(format!(
            "the column {name} of an expression of the query"
        )));
    }
    Ok(out)
}

fn columns(t: &[String]) -> Result<Vec<(String, ColExpr)>, QueryError> {
    let start = t
        .iter()
        .position(|w| is(w, "ВЫБРАТЬ"))
        .ok_or_else(|| unobserved("a query without ВЫБРАТЬ"))?;
    let mut depth = 0usize;
    let mut end = None;
    for (idx, w) in t.iter().enumerate().skip(start + 1) {
        match w.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth == 0 && is(w, "ИЗ") => {
                end = Some(idx);
                break;
            }
            _ => {}
        }
    }
    let end = end.ok_or_else(|| unobserved("a query without ИЗ"))?;
    parse_select_list(&t[start + 1..end])
}

fn subquery_columns(t: &[String]) -> Vec<(String, ColExpr)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < t.len() {
        if t[i] == "(" && is(&t[i + 1], "ВЫБРАТЬ") {
            let start = i + 2;
            let mut depth = 1usize;
            let mut iz_pos = None;
            for (idx, w) in t.iter().enumerate().skip(start) {
                match w.as_str() {
                    "(" => depth += 1,
                    ")" => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ if depth == 1 && is(w, "ИЗ") => {
                        iz_pos = Some(idx);
                        break;
                    }
                    _ => {}
                }
            }
            if let Some(end) = iz_pos
                && let Ok(cols) = parse_select_list(&t[start..end])
            {
                out.extend(cols);
            }
        }
        i += 1;
    }
    out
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
    if let Some((_, t)) = dcs_objects::BALANCE_PERIODS
        .iter()
        .find(|(p, _)| is(p, name))
    {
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
    table: Option<&str>,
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
    let Some(table) = table else {
        if is(name, "Период") {
            let fr = if o.kind == MdKind::InformationRegister
                && text_prop(o, "InformationRegisterPeriodicity").as_deref() == Some("Day")
            {
                "Date"
            } else {
                "DateTime"
            };
            return Ok(Typed::Value(Kind::Date(fr), None, false));
        }
        if let Some(c) =
            child(o, ChildTag::Resource, name).or_else(|| child(o, ChildTag::Attribute, name))
        {
            return typed(c);
        }
        return Err(unobserved(format!("the field {name} of {}", o.name)));
    };
    if o.kind == MdKind::AccumulationRegister && is(table, "ОстаткиИОбороты") {
        if dcs_objects::BALANCE_PERIODS
            .iter()
            .any(|(p, _)| is(p, name))
        {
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
    let field_use: u8 = kid_text(r, "fieldUse")
        .parse()
        .ok()
        .filter(|u| *u <= 9)
        .ok_or_else(|| unobserved(format!("fieldUse {}", kid_text(r, "fieldUse"))))?;
    if !kid_text(r, "setupObjectPath").is_empty() {
        return Err(unobserved(format!(
            "setupObjectPath {}",
            kid_text(r, "setupObjectPath")
        )));
    }
    let level_count: usize = kid_text(r, "levelCount")
        .parse()
        .ok()
        .filter(|n| *n >= 1)
        .ok_or_else(|| unobserved(format!("levelCount {}", kid_text(r, "levelCount"))))?;
    let order_type = kid_text(r, "orderType");
    if !matches!(order_type, "0" | "1") {
        return Err(unobserved(format!("orderType {order_type}")));
    }
    for tag in ["onlyWithUserAccess", "onlyWithFeatureAccess"] {
        let v = kid_text(r, tag);
        if !matches!(v, "true" | "false") {
            return Err(unobserved(format!("{tag} {v}")));
        }
    }
    let parent = kid_text(r, "parentFieldPath");
    let sort = order_type == "1";
    let mut out = String::new();
    collect_report_child_fields(cfg, schema, field_use, parent, level_count, sort, &mut out)?;
    Ok(answer(&out))
}

fn collect_report_child_fields(
    cfg: &Configuration,
    schema: &[u8],
    field_use: u8,
    parent: &str,
    level_count: usize,
    sort: bool,
    out: &mut String,
) -> Result<(), QueryError> {
    let mut added: Vec<(String, bool)> = Vec::new();
    let is_obj_ds = is_object_dataset_schema(schema)?;
    if parent.is_empty() {
        let with_params = if field_use == 6 {
            has_available_params(schema)?
        } else if is_obj_ds {
            write_object_dataset_root_fields(cfg, schema, field_use, sort, out, &mut added)?;
            has_available_params(schema)?
        } else {
            let (fields, wp) = filter_fields_ordered(cfg, schema, sort)?;
            let resources = resource_paths(schema)?;
            write_root_report_fields(fields, &resources, field_use, out, &mut added)?;
            wp
        };
        if ((0x299u16 >> field_use) & 1) != 0 {
            out.push_str(
                "<item><dataPathInt>SystemFields</dataPathInt><dataPathRus>СистемныеПоля</dataPathRus>\
<title>Системные поля</title><isFolder>true</isFolder></item>",
            );
            added.push(("SystemFields".to_string(), false));
        }
        let params_allowed = !(field_use < 9 && ((0x122u16 >> field_use) & 1) != 0);
        if params_allowed && with_params {
            out.push_str(
                "<item><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></item>",
            );
            added.push(("DataParameters".to_string(), false));
        }
    } else if is(parent, "SystemFields") || is(parent, "СистемныеПоля") {
        write_system_fields_children(field_use, out);
    } else if is(parent, "DataParameters") || is(parent, "ПараметрыДанных") {
        write_data_parameters_children(cfg, schema, out)?;
    } else if let Some((base_path, folder_kind)) = super::dcs::parse_date_folder_suffix(parent) {
        if is_obj_ds {
            let fields = collect_object_dataset_fields(cfg, schema, field_use)?;
            if let Some(f) = fields.iter().find(|f| is(&f.data_path, base_path))
                && f.has_date
            {
                let fr: &'static str = match f.date_fractions.as_str() {
                    "Date" => "Date",
                    "Time" => "Time",
                    _ => "DateTime",
                };
                super::dcs::write_date_leaves(
                    out,
                    &f.data_path,
                    &f.data_path,
                    &f.title,
                    fr,
                    folder_kind,
                    field_use,
                );
            }
        } else {
            let (fields, _) = filter_fields(cfg, schema)?;
            if let Some(resolved) = super::dcs::resolve_field_path(cfg, None, &fields, base_path)?
                && let Kind::Date(fr) = resolved.kind
            {
                super::dcs::write_date_leaves(
                    out,
                    &resolved.int,
                    &resolved.rus,
                    &resolved.title,
                    fr,
                    folder_kind,
                    field_use,
                );
            }
        }
    } else if is_obj_ds {
        let fields = collect_object_dataset_fields(cfg, schema, field_use)?;
        let resources = resource_paths(schema)?;
        if let Some(f) = fields.iter().find(|f| is(&f.data_path, parent)) {
            if !f.is_calculated && f.has_date && (field_use < 6 || field_use == 9) {
                super::dcs::write_date_folders(
                    out,
                    &f.data_path,
                    &f.data_path,
                    &f.title,
                    &mut added,
                );
            }
            let is_res =
                !f.data_path.contains('.') && resources.iter().any(|r| is(r, &f.data_path));
            if is_res && f.is_numeric_or_untyped && !matches!(field_use, 2 | 7 | 8) {
                write_resource_percent_children(out, &f.data_path, &f.data_path, &f.title);
            }
        }
    } else {
        let (fields, _) = filter_fields(cfg, schema)?;
        let resources = resource_paths(schema)?;
        if let Some(resolved) = super::dcs::resolve_field_path(cfg, None, &fields, parent)? {
            super::dcs::write_resolved_children(cfg, &resolved, field_use, sort, out, &mut added)?;
            let is_res =
                !resolved.int.contains('.') && resources.iter().any(|r| is(r, &resolved.int));
            if is_res
                && matches!(resolved.kind, Kind::Num { .. })
                && !matches!(field_use, 2 | 7 | 8)
            {
                write_resource_percent_children(out, &resolved.int, &resolved.rus, &resolved.title);
            }
        }
    }
    if level_count > 1 {
        for (path, is_leaf) in added {
            if !is_leaf {
                collect_report_child_fields(
                    cfg,
                    schema,
                    field_use,
                    &path,
                    level_count - 1,
                    sort,
                    out,
                )?;
            }
        }
    }
    Ok(())
}

fn write_root_report_fields(
    fields: Vec<Field>,
    resources: &[String],
    field_use: u8,
    out: &mut String,
    added: &mut Vec<(String, bool)>,
) -> Result<(), QueryError> {
    if field_use == 2 {
        for f in &fields {
            let is_leaf = super::dcs::field_is_leaf(&f.kind);
            write_field(out, f, FieldUse::Filter);
            added.push((f.int.clone(), is_leaf));
        }
        return Ok(());
    }
    let usage = super::dcs::field_use_kind(field_use);
    let has_percent_children = !matches!(field_use, 2 | 7 | 8);
    let (res, plain): (Vec<Field>, Vec<Field>) = fields
        .into_iter()
        .partition(|f| resources.iter().any(|r| is(r, &f.int)));
    for f in &plain {
        if matches!(field_use, 1 | 5)
            && matches!(f.kind, Kind::Table | Kind::Str(0) | Kind::DocType(_))
        {
            continue;
        }
        let is_leaf = super::dcs::field_is_leaf(&f.kind);
        write_field(out, f, usage);
        added.push((f.int.clone(), is_leaf));
    }
    for f in &res {
        let mut one = String::new();
        write_field(&mut one, f, usage);
        let is_num_res = matches!(f.kind, Kind::Num { .. });
        if is_num_res && has_percent_children {
            out.push_str(&one.replace("<isLeaf>true</isLeaf>", "<isResource>true</isResource>"));
            added.push((f.int.clone(), false));
        } else {
            let with_res = if one.contains("<isLeaf>true</isLeaf>") {
                one.replace(
                    "<isLeaf>true</isLeaf>",
                    "<isResource>true</isResource><isLeaf>true</isLeaf>",
                )
            } else {
                one.replace("</valueType>", "</valueType><isResource>true</isResource>")
            };
            out.push_str(&with_res);
            added.push((f.int.clone(), super::dcs::field_is_leaf(&f.kind)));
        }
    }
    Ok(())
}

fn write_system_fields_children(field_use: u8, out: &mut String) {
    let emit = |out: &mut String, en: &str, ru: &str, title: &str| {
        out.push_str("<item><dataPathInt>SystemFields.");
        out.push_str(en);
        out.push_str("</dataPathInt><dataPathRus>СистемныеПоля.");
        out.push_str(ru);
        out.push_str("</dataPathRus><title>");
        super::xml::escape(title, out);
        out.push_str(
            "</title><valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:decimal</Type>\
<NumberQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Digits>0</Digits><FractionDigits>0</FractionDigits>\
<AllowedSign>Any</AllowedSign></NumberQualifiers></valueType><isLeaf>true</isLeaf>\
<availableCompareKind>51391</availableCompareKind></item>",
        );
    };
    if ((0x281u16 >> field_use) & 1) != 0 {
        emit(out, "SerialNumber", "НомерПоПорядку", "№ п/п");
        emit(
            out,
            "GroupSerialNumber",
            "НомерПоПорядкуВГруппировке",
            "№ в группе",
        );
    }
    if ((0x299u16 >> field_use) & 1) != 0 {
        emit(out, "Level", "Уровень", "Уровень");
        emit(
            out,
            "LevelInGroup",
            "УровеньВГруппировке",
            "Уровень в группе",
        );
    }
}

const RESOURCE_PERCENTS: [(&str, &str, &str); 9] = [
    ("OverallPercent", "ПроцентОбщий", "% общий"),
    ("GroupPercent", "ПроцентВГруппе", "% в группировке"),
    (
        "PercentInHierarchy",
        "ПроцентВИерархии",
        "% в группе иерархии",
    ),
    (
        "PercentInRowOrSeries",
        "ПроцентВСтрокеИлиСерии",
        "% в строке или серии",
    ),
    (
        "PercentInColumnOrPoint",
        "ПроцентВКолонкеИлиТочке",
        "% в колонке или точке",
    ),
    (
        "GroupPercentInRowOrSeries",
        "ПроцентВГруппеВСтрокеИлиСерии",
        "% в группировке строки или серии",
    ),
    (
        "GroupPercentInColumnOrPoint",
        "ПроцентВГруппеВКолонкеИлиТочке",
        "% в группировке колонки или точки",
    ),
    (
        "PercentInHierarchyInRowOrSeries",
        "ПроцентВИерархииВСтрокеИлиСерии",
        "% в группе иерархии строки или серии",
    ),
    (
        "PercentInHierarchyInColumnOrPoint",
        "ПроцентВИерархииВКолонкеИлиТочке",
        "% в группе иерархии колонки или точки",
    ),
];

fn write_resource_percent_children(out: &mut String, int_path: &str, rus_path: &str, title: &str) {
    for (en, ru, ru_title) in RESOURCE_PERCENTS {
        let full_int = format!("{int_path}.{en}");
        let full_rus = format!("{rus_path}.{ru}");
        out.push_str("<item><dataPathInt>");
        super::xml::escape(&full_int, out);
        out.push_str("</dataPathInt>");
        if full_rus != full_int {
            out.push_str("<dataPathRus>");
            super::xml::escape(&full_rus, out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        super::xml::escape(title, out);
        out.push('.');
        super::xml::escape(ru_title, out);
        out.push_str(
            "</title><valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:decimal</Type>\
<NumberQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Digits>13</Digits><FractionDigits>2</FractionDigits>\
<AllowedSign>Any</AllowedSign></NumberQualifiers></valueType><isResource>true</isResource>\
<isLeaf>true</isLeaf><availableCompareKind>51391</availableCompareKind></item>",
        );
    }
}

fn param_available_as_field(p: roxmltree::Node) -> bool {
    kid(p, "availableAsField")
        .and_then(|n| n.text())
        .map(str::trim)
        != Some("false")
}

fn has_available_params(schema: &[u8]) -> Result<bool, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    Ok(doc
        .root_element()
        .children()
        .any(|c| c.tag_name().name() == "parameter" && param_available_as_field(c)))
}

fn write_data_parameters_children(
    cfg: &Configuration,
    schema: &[u8],
    out: &mut String,
) -> Result<(), QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    for p in doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "parameter" && param_available_as_field(*c))
    {
        write_schema_param_item(cfg, p, out)?;
    }
    Ok(())
}

fn write_schema_param_item(
    cfg: &Configuration,
    p: roxmltree::Node,
    out: &mut String,
) -> Result<(), QueryError> {
    let name = kid_text(p, "name");
    let title = kid(p, "title")
        .and_then(title_text)
        .unwrap_or_else(|| title_of_name(name));
    out.push_str("<item><dataPathInt>DataParameters.");
    super::xml::escape(name, out);
    out.push_str("</dataPathInt><dataPathRus>ПараметрыДанных.");
    super::xml::escape(name, out);
    out.push_str("</dataPathRus><title>Параметры.");
    super::xml::escape(&title, out);
    out.push_str("</title>");

    let vt = kid(p, "valueType");
    let avs: Vec<_> = p
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "availableValue")
        .collect();
    let single_null_av = avs.len() == 1
        && kid(avs[0], "value").is_some_and(|v| {
            v.attribute(("http://www.w3.org/2001/XMLSchema-instance", "nil")) == Some("true")
        });
    let has_available_value = !avs.is_empty();
    let compare_kind = if single_null_av {
        let _ = write_param_value_type(vt, false, out);
        0
    } else {
        write_param_value_type(vt, has_available_value, out)
    };
    out.push_str("<isLeaf>true</isLeaf>");
    if compare_kind != 0 {
        out.push_str(&format!(
            "<availableCompareKind>{compare_kind}</availableCompareKind>"
        ));
    }
    if let Some(av_inner) = super::report_cd::build_available_values_inner(
        p,
        vt,
        Some(cfg),
        None,
        super::report_cd::XmlNsMode::ChildFields,
    )? {
        out.push_str("<availableValue>");
        out.push_str(&av_inner);
        out.push_str("</availableValue>");
    }
    if let Some(ip_node) = kid(p, "inputParameters") {
        let ip = super::report_cd::parse_input_params(
            ip_node,
            Some(cfg),
            None,
            super::report_cd::XmlNsMode::ChildFields,
        )?;
        ip.write_xml(out);
    }
    out.push_str("</item>");
    Ok(())
}

fn write_param_value_type(
    vt: Option<roxmltree::Node>,
    has_available_value: bool,
    out: &mut String,
) -> u32 {
    let Some(vt) = vt else {
        return if has_available_value { 51331 } else { 0 };
    };
    let types: Vec<&str> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
        .filter_map(|c| c.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if types.is_empty() {
        return if has_available_value { 51331 } else { 0 };
    }
    let core = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    let cfg_ns = "xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise/current-config\"";
    out.push_str("<valueType>");
    let mut single_cmp: u32 = 0;
    for ty in &types {
        let local = ty.split_once(':').map(|(_, l)| l).unwrap_or(ty);
        if *ty == "xs:decimal" || local == "decimal" {
            out.push_str(&format!("<Type {core}>xs:decimal</Type>"));
            if let Some(nq) = kid(vt, "NumberQualifiers") {
                let digits = kid_text(nq, "Digits");
                let frac = kid_text(nq, "FractionDigits");
                let sign = kid_text(nq, "AllowedSign");
                out.push_str(&format!(
                    "<NumberQualifiers {core}><Digits>{}</Digits><FractionDigits>{}</FractionDigits><AllowedSign>{}</AllowedSign></NumberQualifiers>",
                    if digits.is_empty() { "0" } else { digits },
                    if frac.is_empty() { "0" } else { frac },
                    if sign.is_empty() { "Any" } else { sign },
                ));
            }
            single_cmp = 51391;
        } else if *ty == "xs:dateTime" || local == "dateTime" {
            out.push_str(&format!("<Type {core}>xs:dateTime</Type>"));
            let fr = kid(vt, "DateQualifiers")
                .map(|dq| kid_text(dq, "DateFractions"))
                .filter(|s| !s.is_empty())
                .unwrap_or("DateTime");
            out.push_str(&format!(
                "<DateQualifiers {core}><DateFractions>{fr}</DateFractions></DateQualifiers>"
            ));
            single_cmp = 51391;
        } else if *ty == "xs:boolean" || local == "boolean" {
            out.push_str(&format!("<Type {core}>xs:boolean</Type>"));
            single_cmp = 49155;
        } else if *ty == "xs:string" || local == "string" {
            out.push_str(&format!("<Type {core}>xs:string</Type>"));
            let (len, allowed) = if let Some(sq) = kid(vt, "StringQualifiers") {
                let l = kid_text(sq, "Length");
                let a = kid_text(sq, "AllowedLength");
                (
                    if l.is_empty() { "0" } else { l },
                    if a.is_empty() { "Variable" } else { a },
                )
            } else {
                ("0", "Variable")
            };
            out.push_str(&format!(
                "<StringQualifiers {core}><Length>{len}</Length><AllowedLength>{allowed}</AllowedLength></StringQualifiers>"
            ));
            single_cmp = if len == "0" { 1_033_280 } else { 1_035_519 };
        } else if local.contains("Ref.") {
            out.push_str(&format!("<Type {core} {cfg_ns}>d4p1:"));
            super::xml::escape(local, out);
            out.push_str("</Type>");
            single_cmp = 64387;
        } else if matches!(local, "UUID" | "Type") {
            out.push_str(&format!("<Type {core}>{local}</Type>"));
            single_cmp = 51331;
        } else {
            out.push_str(&format!("<Type {core}>"));
            super::xml::escape(local, out);
            out.push_str("</Type>");
            single_cmp = 0;
        }
    }
    out.push_str("</valueType>");
    if has_available_value {
        51331
    } else if types.len() == 1 {
        single_cmp
    } else {
        1_048_575
    }
}

pub(crate) fn fields_read(cfg: &Configuration, schema: &[u8]) -> bool {
    filter_fields(cfg, schema).is_ok()
}

pub(crate) fn available_fields(
    cfg: &Configuration,
    schema: &[u8],
) -> Result<Vec<Field>, QueryError> {
    filter_fields(cfg, schema).map(|(fields, _)| fields)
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

pub(crate) fn cached_selection_fields(
    cfg: &Configuration,
    schema: &[u8],
) -> Result<String, QueryError> {
    let (fields, _) = filter_fields(cfg, schema)?;
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let params: Vec<&str> = doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "parameter")
        .map(|p| kid_text(p, "name"))
        .collect();
    let mut out = String::from("<fields><use>2</use>");
    for f in fields
        .iter()
        .filter(|f| !params.iter().any(|p| is(p, &f.int)))
    {
        super::dcs::write_field_as(&mut out, f, FieldUse::Selection, true);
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
    let (_, expr) = columns.iter().find(|(n, _)| is(n, kid_text(f, "field")))?;
    let ColExpr::Path(parts) = expr else {
        return None;
    };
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

pub(crate) fn filter_field(
    cfg: &Configuration,
    schema: &[u8],
    path: &str,
) -> Result<Option<(String, Option<String>)>, QueryError> {
    let (fields, _) = filter_fields(cfg, schema)?;
    Ok(fields.into_iter().find(|f| is(&f.int, path)).map(|f| {
        (
            source_title(cfg, schema, path).unwrap_or(f.title),
            f.folders,
        )
    }))
}

fn filter_fields(cfg: &Configuration, schema: &[u8]) -> Result<(Vec<Field>, bool), QueryError> {
    filter_fields_ordered(cfg, schema, true)
}

fn filter_fields_ordered(
    cfg: &Configuration,
    schema: &[u8],
    sort: bool,
) -> Result<(Vec<Field>, bool), QueryError> {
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
    let sub_columns = subquery_columns(&toks);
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
    let with_params = params.iter().any(|p| param_available_as_field(*p));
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
        let found_col = columns
            .iter()
            .find(|(n, _)| is(n, field))
            .map(|(_, e)| (e, true))
            .or_else(|| {
                sub_columns
                    .iter()
                    .find(|(n, _)| is(n, field))
                    .map(|(_, e)| (e, false))
            });
        let Some((expr, is_outer_col)) = found_col else {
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
                let Typed::Value(kind, _, _) =
                    register_field(cfg, source.object, Some(table), field)?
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
        let parts = match expr {
            ColExpr::Numeric => {
                fields.push(Field {
                    int: path.clone(),
                    rus: None,
                    title: own_title.unwrap_or_else(|| title_of_name(&path)),
                    kind: Kind::Num {
                        digits: 0,
                        fraction: 0,
                        nonnegative: false,
                    },
                    predefined_name: false,
                    quick: false,
                    folders: None,
                    links: Vec::new(),
                    inputs: is_outer_col,
                    type_link: None,
                });
                continue;
            }
            ColExpr::Path(parts) => parts,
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
                if is_outer_col {
                    for (p, f, m) in l {
                        if columns.iter().any(|(n, e)| {
                            is(n, &f)
                                && matches!(e, ColExpr::Path(c) if c.len() == 2 && is(&c[0], &parts[0]) && is(&c[1], &f))
                        }) {
                            links.push((p, f, m));
                        }
                    }
                }
                own_title = own_title.or(Some(title));
                typed
            }
            _ => {
                if parts.len() > 2 {
                    let base =
                        register_field(cfg, source.object, source.table.as_deref(), &parts[1])?;
                    if let Typed::Value(Kind::Ref(ref r), _, _) = base
                        && let Some(cat_name) = r.strip_prefix("CatalogRef.")
                        && let Some(cat_obj) = cfg
                            .objects
                            .iter()
                            .find(|o| o.kind == MdKind::Catalog && is(&o.name, cat_name))
                    {
                        catalog_path(cfg, cat_obj, &parts[2..])?
                    } else {
                        return Err(unobserved(format!("the fields of the field {path}")));
                    }
                } else if parts.len() != 2 {
                    return Err(unobserved(format!("the fields of the field {path}")));
                } else {
                    if let Some(table) = source.table.as_deref()
                        && own_title.is_none()
                    {
                        own_title = register_title(source.object, table, &parts[1]);
                    }
                    register_field(cfg, source.object, source.table.as_deref(), &parts[1])?
                }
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
            Kind::Num {
                digits, fraction, ..
            } if resource && digits > 0 => Kind::Num {
                digits: 38,
                fraction,
                nonnegative: false,
            },
            Kind::Num { .. } if resource => kind,
            _ if resource => return Err(unobserved(format!("the resource {path} not a number"))),
            k => k,
        };
        let (quick, folders) = if !is_outer_col {
            (false, None)
        } else {
            match &kind {
                Kind::Ref(_) | Kind::Refs(_) if own_ref => {
                    (false, Some("FoldersAndItems".to_string()))
                }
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
            }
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
            inputs: is_outer_col,
            type_link: None,
        });
    }
    if sort {
        fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
    }
    Ok((fields, with_params))
}

const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";

fn is_object_dataset_schema(schema: &[u8]) -> Result<bool, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let sets: Vec<_> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "dataSet")
        .collect();
    if sets.is_empty() {
        return Ok(false);
    }
    fn all_object(n: roxmltree::Node) -> bool {
        match n.attribute((XSI_NS, "type")) {
            Some("DataSetObject") => true,
            Some("DataSetUnion") => {
                let items: Vec<_> = n
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "item")
                    .collect();
                !items.is_empty() && items.into_iter().all(all_object)
            }
            _ => false,
        }
    }
    Ok(sets.into_iter().all(all_object))
}

#[derive(Clone, Debug)]
struct ObjectTypeInfo {
    xml: Option<String>,
    has_ref_children: bool,
    has_date: bool,
    date_fractions: String,
    is_numeric_or_untyped: bool,
    has_unlimited_string: bool,
    raw_compare_kind: u32,
}

impl ObjectTypeInfo {
    fn empty() -> Self {
        Self {
            xml: None,
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: true,
            has_unlimited_string: false,
            raw_compare_kind: 1_048_575,
        }
    }

    fn number_unbounded() -> Self {
        Self {
            xml: Some(String::from(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:decimal</Type>\
                 <NumberQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Digits>0</Digits>\
                 <FractionDigits>0</FractionDigits><AllowedSign>Any</AllowedSign></NumberQualifiers></valueType>",
            )),
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: true,
            has_unlimited_string: false,
            raw_compare_kind: 51_391,
        }
    }

    fn date(fractions: &str) -> Self {
        Self {
            xml: Some(format!(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:dateTime</Type>\
                 <DateQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><DateFractions>{fractions}</DateFractions></DateQualifiers></valueType>"
            )),
            has_ref_children: false,
            has_date: true,
            date_fractions: fractions.to_string(),
            is_numeric_or_untyped: false,
            has_unlimited_string: false,
            raw_compare_kind: 51_391,
        }
    }

    fn string(len: usize) -> Self {
        Self {
            xml: Some(format!(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:string</Type>\
                 <StringQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Length>{len}</Length>\
                 <AllowedLength>Variable</AllowedLength></StringQualifiers></valueType>"
            )),
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: false,
            has_unlimited_string: len == 0,
            raw_compare_kind: if len == 0 { 1_033_280 } else { 1_035_519 },
        }
    }

    fn boolean() -> Self {
        Self {
            xml: Some(String::from(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:boolean</Type></valueType>",
            )),
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: false,
            has_unlimited_string: false,
            raw_compare_kind: 49_155,
        }
    }
}

fn is_ref_type_with_attrs(local: &str) -> bool {
    if local.starts_with("EnumRef.") || local == "EnumRef" {
        return false;
    }
    local.contains("Ref.")
        || matches!(
            local,
            "CatalogRef"
                | "DocumentRef"
                | "ChartOfCharacteristicTypesRef"
                | "ChartOfAccountsRef"
                | "ChartOfCalculationTypesRef"
                | "BusinessProcessRef"
                | "TaskRef"
                | "ExchangePlanRef"
                | "AnyRef"
        )
}

fn analyze_object_value_type(vt: Option<roxmltree::Node>) -> Result<ObjectTypeInfo, QueryError> {
    let Some(vt) = vt else {
        return Ok(ObjectTypeInfo::empty());
    };
    let types: Vec<_> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
        .collect();
    let type_sets: Vec<_> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeSet")
        .collect();
    let type_ids: Vec<_> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeId")
        .collect();
    if types.is_empty() && type_sets.is_empty() && type_ids.is_empty() {
        return Ok(ObjectTypeInfo::empty());
    }
    let mut xml = String::new();
    super::report_cd::write_value_type(
        Some(vt),
        "valueType",
        super::report_cd::XmlNsMode::ChildFields,
        &mut xml,
    )?;

    let mut has_ref_children = false;
    let mut has_date = false;
    let mut date_fractions = String::from("DateTime");
    let mut has_num = false;
    let mut has_unlimited_string = false;
    let mut has_uncomparable = false;
    let mut mask: u32 = 0;

    for t in &types {
        let raw = t.text().unwrap_or("").trim();
        let local = raw.split_once(':').map(|(_, l)| l).unwrap_or(raw);
        if raw == "xs:decimal" || local == "decimal" {
            has_num = true;
            mask |= 51_391;
        } else if raw == "xs:dateTime" || local == "dateTime" {
            has_date = true;
            if let Some(dq) = kid(vt, "DateQualifiers") {
                let fr = kid_text(dq, "DateFractions").trim();
                if !fr.is_empty() {
                    date_fractions = fr.to_string();
                }
            }
            mask |= 51_391;
        } else if raw == "xs:boolean" || local == "boolean" {
            mask |= 49_155;
        } else if raw == "xs:string" || local == "string" {
            let len: usize = kid(vt, "StringQualifiers")
                .map(|sq| kid_text(sq, "Length").trim().parse().unwrap_or(0))
                .unwrap_or(0);
            if len == 0 {
                has_unlimited_string = true;
            } else {
                mask |= 1_035_519;
            }
        } else if raw == "xs:base64Binary" || local == "base64Binary" {
            let len: usize = kid(vt, "BinaryDataQualifiers")
                .map(|bq| kid_text(bq, "Length").trim().parse().unwrap_or(0))
                .unwrap_or(0);
            if len == 0 {
                has_uncomparable = true;
            } else {
                mask |= 51_331;
            }
        } else if is_ref_type_with_attrs(local) {
            has_ref_children = true;
            mask |= 64_387;
        } else if local.starts_with("EnumRef.") {
            mask |= 64_387;
        } else if matches!(local, "UUID" | "Type") {
            mask |= 51_331;
        } else if matches!(
            local,
            "ValueStorage" | "StandardPeriod" | "StandardBeginningDate"
        ) {
            has_uncomparable = true;
        }
    }
    for ts in &type_sets {
        let raw = ts.text().unwrap_or("").trim();
        let local = raw.split_once(':').map(|(_, l)| l).unwrap_or(raw);
        if is_ref_type_with_attrs(local) {
            has_ref_children = true;
            mask |= 64_387;
        } else if local == "EnumRef" {
            mask |= 64_387;
        }
    }

    let raw_compare_kind = if has_unlimited_string {
        1_033_280
    } else if has_uncomparable && mask == 0 {
        0
    } else {
        mask
    };

    Ok(ObjectTypeInfo {
        xml: Some(xml),
        has_ref_children,
        has_date,
        date_fractions,
        is_numeric_or_untyped: has_num,
        has_unlimited_string,
        raw_compare_kind,
    })
}

fn infer_calc_expr_type(expr: &str, known: &[ObjectField]) -> ObjectTypeInfo {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return ObjectTypeInfo::empty();
    }
    let folded = bsl_prim::fold_name(trimmed);
    if matches!(folded.as_str(), "истина" | "ложь" | "true" | "false") {
        return ObjectTypeInfo::boolean();
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        if !inner.contains('"') {
            return ObjectTypeInfo::string(inner.chars().count());
        }
    }
    if trimmed.parse::<f64>().is_ok() {
        return ObjectTypeInfo::number_unbounded();
    }
    if let Some(f) = known.iter().find(|f| is(&f.data_path, trimmed)) {
        return f.ty.clone();
    }
    if let Some(open) = trimmed.find('(')
        && trimmed.ends_with(')')
    {
        let fn_name = bsl_prim::fold_name(trimmed[..open].trim());
        let args_str = &trimmed[open + 1..trimmed.len() - 1];
        if matches!(
            fn_name.as_str(),
            "началопериода" | "beginofperiod" | "конецпериода" | "endofperiod"
        ) {
            let parts: Vec<&str> = args_str.split(',').collect();
            let fr = parts
                .get(1)
                .map(|s| bsl_prim::fold_name(s.trim().trim_matches('"')))
                .filter(|p| {
                    matches!(
                        p.as_str(),
                        "день"
                            | "day"
                            | "неделя"
                            | "week"
                            | "декада"
                            | "tendays"
                            | "месяц"
                            | "month"
                            | "квартал"
                            | "quarter"
                            | "полугодие"
                            | "halfyear"
                            | "год"
                            | "year"
                    )
                })
                .map(|_| "Date")
                .unwrap_or("DateTime");
            return ObjectTypeInfo::date(fr);
        }
        if matches!(
            fn_name.as_str(),
            "сумма" | "sum" | "количество" | "count" | "среднее" | "avg"
        ) {
            return ObjectTypeInfo::number_unbounded();
        }
        if matches!(fn_name.as_str(), "представление" | "presentation") {
            return ObjectTypeInfo::string(0);
        }
    }
    if trimmed.contains('+') {
        let mut saw_str = false;
        let mut saw_num = false;
        for part in trimmed.split('+') {
            let t = infer_calc_expr_type(part, known);
            if t.has_unlimited_string || t.raw_compare_kind == 1_035_519 {
                saw_str = true;
            } else if t.is_numeric_or_untyped && t.xml.is_some() {
                saw_num = true;
            }
        }
        if saw_str && !saw_num {
            return ObjectTypeInfo::string(0);
        }
        if saw_num {
            return ObjectTypeInfo::number_unbounded();
        }
    }
    if trimmed.contains('-') || trimmed.contains('*') || trimmed.contains('/') {
        return ObjectTypeInfo::number_unbounded();
    }
    ObjectTypeInfo::empty()
}

#[derive(Clone, Debug)]
struct ObjectField {
    data_path: String,
    title: String,
    ty: ObjectTypeInfo,
    is_calculated: bool,
    is_folder: bool,
    is_table: bool,
    has_date: bool,
    date_fractions: String,
    is_numeric_or_untyped: bool,
    use_field: bool,
    use_condition: bool,
    use_order: bool,
    use_group: bool,
    available_value_xml: Option<String>,
    single_null_av: bool,
    input_params: super::report_cd::InputParams,
}

impl ObjectField {
    fn allowed_for(&self, field_use: u8) -> bool {
        match field_use {
            0 | 4 | 9 => self.use_field,
            1 => self.use_group,
            2 => self.use_condition,
            3 => self.use_condition && self.use_field,
            5 => self.use_order,
            7 | 8 => true,
            _ => false,
        }
    }
}

fn read_use_restrictions(n: roxmltree::Node) -> (bool, bool, bool, bool) {
    let Some(ur) = kid(n, "useRestriction") else {
        return (true, true, true, true);
    };
    let flag = |name: &str| {
        kid(ur, name)
            .and_then(|c| c.text())
            .is_none_or(|t| !t.trim().eq_ignore_ascii_case("true"))
    };
    (
        flag("field"),
        flag("condition"),
        flag("group"),
        flag("order"),
    )
}

fn read_field_available_value(
    cfg: &Configuration,
    n: roxmltree::Node,
    vt: Option<roxmltree::Node>,
) -> Result<(Option<String>, bool), QueryError> {
    let avs: Vec<_> = n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "availableValue")
        .collect();
    if avs.is_empty() {
        return Ok((None, false));
    }
    let single_null = avs.len() == 1
        && kid(avs[0], "value").is_some_and(|v| v.attribute((XSI_NS, "nil")) == Some("true"));
    let xml = super::report_cd::build_available_values_inner(
        n,
        vt,
        Some(cfg),
        None,
        super::report_cd::XmlNsMode::ChildFields,
    )?;
    Ok((xml, single_null))
}

fn excluded_hierarchical_datasets(root: roxmltree::Node) -> Vec<String> {
    let mut self_links: Vec<(String, String)> = Vec::new();
    let mut other_links: Vec<(String, String)> = Vec::new();
    for link in root
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "dataSetLink")
    {
        let src = kid_text(link, "sourceDataSet").trim();
        let dst = kid_text(link, "destinationDataSet").trim();
        let parent_expr = kid_text(link, "parentExpression").trim();
        if dst.is_empty() || parent_expr.is_empty() {
            continue;
        }
        if is(src, dst) {
            self_links.push((dst.to_string(), parent_expr.to_string()));
        } else {
            other_links.push((dst.to_string(), parent_expr.to_string()));
        }
    }
    let mut excluded = Vec::new();
    for (dst, pexpr) in &self_links {
        if self_links.iter().filter(|(d, _)| is(d, dst)).count() == 1
            && other_links.iter().any(|(d, p)| is(d, dst) && is(p, pexpr))
        {
            excluded.push(dst.clone());
        }
    }
    excluded
}

fn collect_object_dataset_fields(
    cfg: &Configuration,
    schema: &[u8],
    field_use: u8,
) -> Result<Vec<ObjectField>, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let root = doc.root_element();
    let excluded = excluded_hierarchical_datasets(root);

    let mut ds_fields: Vec<ObjectField> = Vec::new();
    fn visit_dataset(
        cfg: &Configuration,
        ds: roxmltree::Node,
        excluded: &[String],
        out: &mut Vec<ObjectField>,
    ) -> Result<(), QueryError> {
        let ds_name = kid_text(ds, "name").trim();
        if excluded.iter().any(|e| is(e, ds_name)) {
            return Ok(());
        }
        if ds.attribute((XSI_NS, "type")) == Some("DataSetUnion") {
            for item in ds
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "item")
            {
                visit_dataset(cfg, item, excluded, out)?;
            }
            return Ok(());
        }
        for f in ds
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "field")
        {
            let ftype = f.attribute((XSI_NS, "type")).unwrap_or("DataSetFieldField");
            let dp = kid_text(f, "dataPath").trim();
            let data_path = if dp.is_empty() {
                kid_text(f, "field").trim()
            } else {
                dp
            };
            if data_path.is_empty() {
                continue;
            }
            let title = kid(f, "title")
                .and_then(super::report_cd::title_text)
                .unwrap_or_else(|| super::report_cd::name_to_synonym(data_path));
            let (use_field, use_condition, use_group, use_order) = read_use_restrictions(f);
            if ftype == "DataSetFieldFolder" {
                if !out.iter().any(|x| is(&x.data_path, data_path)) {
                    out.push(ObjectField {
                        data_path: data_path.to_string(),
                        title,
                        ty: ObjectTypeInfo::empty(),
                        is_calculated: false,
                        is_folder: true,
                        is_table: false,
                        has_date: false,
                        date_fractions: String::from("DateTime"),
                        is_numeric_or_untyped: false,
                        use_field,
                        use_condition,
                        use_order,
                        use_group,
                        available_value_xml: None,
                        single_null_av: false,
                        input_params: super::report_cd::InputParams::default(),
                    });
                }
                continue;
            }
            let vt = kid(f, "valueType");
            let ty = analyze_object_value_type(vt)?;
            let is_table = ftype == "DataSetFieldNestedDataSet";
            let (available_value_xml, single_null_av) = read_field_available_value(cfg, f, vt)?;
            let input_params = match kid(f, "inputParameters") {
                Some(ip) => super::report_cd::parse_input_params(
                    ip,
                    Some(cfg),
                    None,
                    super::report_cd::XmlNsMode::ChildFields,
                )?,
                None => super::report_cd::InputParams::default(),
            };
            if let Some(existing) = out.iter_mut().find(|x| is(&x.data_path, data_path)) {
                existing.ty.has_ref_children |= ty.has_ref_children;
                existing.ty.has_date |= ty.has_date;
                existing.has_date |= ty.has_date;
                existing.is_table |= is_table;
                existing.ty.has_unlimited_string |= ty.has_unlimited_string;
                if existing.ty.has_unlimited_string {
                    existing.ty.raw_compare_kind = 1_033_280;
                } else {
                    existing.ty.raw_compare_kind &= ty.raw_compare_kind;
                }
                if existing.input_params.is_empty() && !input_params.is_empty() {
                    existing.input_params = input_params;
                }
            } else {
                let has_date = ty.has_date;
                let date_fractions = ty.date_fractions.clone();
                let is_numeric_or_untyped = ty.is_numeric_or_untyped;
                out.push(ObjectField {
                    data_path: data_path.to_string(),
                    title,
                    ty,
                    is_calculated: false,
                    is_folder: false,
                    is_table,
                    has_date,
                    date_fractions,
                    is_numeric_or_untyped,
                    use_field,
                    use_condition,
                    use_order,
                    use_group,
                    available_value_xml,
                    single_null_av,
                    input_params,
                });
            }
        }
        Ok(())
    }
    for ds in root
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "dataSet")
    {
        visit_dataset(cfg, ds, &excluded, &mut ds_fields)?;
    }

    let mut calc_fields: Vec<ObjectField> = Vec::new();
    for cf in root
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "calculatedField")
    {
        let data_path = kid_text(cf, "dataPath").trim();
        if data_path.is_empty() {
            continue;
        }
        let title = kid(cf, "title")
            .and_then(super::report_cd::title_text)
            .unwrap_or_else(|| super::report_cd::name_to_synonym(data_path));
        let (use_field, use_condition, use_group, use_order) = read_use_restrictions(cf);
        let vt = kid(cf, "valueType");
        let explicit_ty = analyze_object_value_type(vt)?;
        let ty = if explicit_ty.xml.is_some() {
            explicit_ty
        } else {
            let mut known = ds_fields.clone();
            known.extend(calc_fields.iter().cloned());
            infer_calc_expr_type(kid_text(cf, "expression"), &known)
        };
        let (available_value_xml, single_null_av) = read_field_available_value(cfg, cf, vt)?;
        let input_params = match kid(cf, "inputParameters") {
            Some(ip) => super::report_cd::parse_input_params(
                ip,
                Some(cfg),
                None,
                super::report_cd::XmlNsMode::ChildFields,
            )?,
            None => super::report_cd::InputParams::default(),
        };
        let has_date = ty.has_date;
        let date_fractions = ty.date_fractions.clone();
        let is_numeric_or_untyped = ty.is_numeric_or_untyped;
        calc_fields.push(ObjectField {
            data_path: data_path.to_string(),
            title,
            ty,
            is_calculated: true,
            is_folder: false,
            is_table: false,
            has_date,
            date_fractions,
            is_numeric_or_untyped,
            use_field,
            use_condition,
            use_order,
            use_group,
            available_value_xml,
            single_null_av,
            input_params,
        });
    }

    let mut combined: Vec<ObjectField> = Vec::new();
    for cf in calc_fields {
        if cf.allowed_for(field_use) {
            combined.push(cf);
        }
    }
    for df in ds_fields {
        if field_use != 8 && combined.iter().any(|c| is(&c.data_path, &df.data_path)) {
            continue;
        }
        if df.allowed_for(field_use) {
            combined.push(df);
        }
    }
    Ok(combined)
}

fn write_object_dataset_root_fields(
    cfg: &Configuration,
    schema: &[u8],
    field_use: u8,
    sort: bool,
    out: &mut String,
    added: &mut Vec<(String, bool)>,
) -> Result<(), QueryError> {
    let resources = resource_paths(schema)?;
    let fields = collect_object_dataset_fields(cfg, schema, field_use)?;
    let want_compare = matches!(field_use, 2 | 3 | 4 | 9);

    struct ReadyItem {
        data_path: String,
        title: String,
        is_resource: bool,
        is_leaf: bool,
        xml: String,
    }
    let mut items: Vec<ReadyItem> = Vec::new();
    for f in fields {
        let in_totals = resources.iter().any(|r| is(r, &f.data_path));
        let is_resource = if f.is_calculated {
            field_use != 2 && in_totals
        } else {
            !matches!(field_use, 2 | 7 | 8) && in_totals
        };
        let compare_kind = if want_compare && !f.is_folder {
            if f.available_value_xml.is_some() {
                if f.single_null_av { 0 } else { 51_331 }
            } else {
                f.ty.raw_compare_kind
            }
        } else {
            0
        };
        if matches!(field_use, 2..=4) && !f.is_folder && compare_kind == 0 {
            continue;
        }
        let is_leaf = if f.is_folder {
            false
        } else if f.is_calculated {
            !(is_resource && !matches!(field_use, 2 | 7 | 8) && f.is_numeric_or_untyped)
        } else {
            let mut leaf = !f.ty.has_ref_children && !f.is_table;
            if is_resource && !matches!(field_use, 2 | 7 | 8) && f.is_numeric_or_untyped {
                leaf = false;
            }
            if f.has_date && (field_use < 6 || field_use == 9) {
                leaf = false;
            }
            leaf
        };

        let mut item = String::from("<item><dataPathInt>");
        super::xml::escape(&f.data_path, &mut item);
        item.push_str("</dataPathInt><title>");
        super::xml::escape(&f.title, &mut item);
        item.push_str("</title>");
        if !f.is_folder
            && let Some(vt_xml) = &f.ty.xml
        {
            item.push_str(vt_xml);
        }
        if is_resource {
            item.push_str("<isResource>true</isResource>");
        }
        if f.is_folder {
            item.push_str("<isFolder>true</isFolder>");
        }
        if f.is_table {
            item.push_str("<isTable>true</isTable>");
        }
        if is_leaf {
            item.push_str("<isLeaf>true</isLeaf>");
        }
        if want_compare && compare_kind != 0 {
            item.push_str(&format!(
                "<availableCompareKind>{compare_kind}</availableCompareKind>"
            ));
        }
        if want_compare && let Some(av_xml) = &f.available_value_xml {
            item.push_str("<availableValue>");
            item.push_str(av_xml);
            item.push_str("</availableValue>");
        }
        if want_compare {
            f.input_params.write_xml(&mut item);
        }
        if field_use == 1 && f.has_date && !f.is_folder {
            item.push_str(
                "<isDateAdditionAvailable xsi:type=\"xs:boolean\">true</isDateAdditionAvailable>",
            );
        }
        item.push_str("</item>");
        items.push(ReadyItem {
            data_path: f.data_path,
            title: f.title,
            is_resource,
            is_leaf,
            xml: item,
        });
    }

    if sort {
        items.sort_by_cached_key(|i| {
            (
                i.is_resource,
                bsl_prim::fold_name(&i.title).replace('ё', "е"),
            )
        });
    }
    for i in items {
        out.push_str(&i.xml);
        added.push((i.data_path, i.is_leaf));
    }
    Ok(())
}
