use bsl_vm::{Arg, Execution, Value};
use md_model::{ChildTag, Configuration, MdKind, MdObject, Value as MdValue, XmlElem};

use super::customize::{AddedField, Customization};
use super::dlist::{CharColumn, CharValues};
use super::query::QueryError;
use super::xml::escape;

#[derive(Debug, Clone, PartialEq)]
struct Described {
    chart: String,
    filter: Option<(String, String)>,
    multiple: Option<String>,
    values: String,
    value_field: String,
    object_field: Option<String>,
    type_field: Option<String>,
    order_field: Option<String>,
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn child<'e>(e: &'e XmlElem, name: &str) -> Option<&'e XmlElem> {
    e.children.iter().find(|c| local(&c.name) == name)
}

fn text<'e>(e: &'e XmlElem, name: &str) -> Option<&'e str> {
    child(e, name)
        .and_then(|c| c.text.as_deref())
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn attr<'e>(e: &'e XmlElem, name: &str) -> Option<&'e str> {
    e.attrs
        .iter()
        .find(|(k, _)| local(k) == name)
        .map(|(_, v)| v.as_str())
}

fn field_of(path: &str, owner: &str) -> Option<String> {
    let rest = path.strip_prefix(owner)?.strip_prefix('.')?;
    match rest.split_once('.')? {
        ("StandardAttribute", "Ref") => Some("Ссылка".into()),
        ("StandardAttribute", "Description") => Some("Наименование".into()),
        ("StandardAttribute", "Code") => Some("Код".into()),
        ("Attribute" | "Dimension" | "Resource", n) if !n.contains('.') => Some(n.to_string()),
        _ => None,
    }
}

fn design_value(v: &str) -> Option<String> {
    let mut p = v.split('.');
    match (p.next(), p.next(), p.next(), p.next(), p.next()) {
        (Some("Enum"), Some(e), Some("EnumValue"), Some(value), None) => {
            Some(format!("ЗНАЧЕНИЕ(Перечисление.{e}.{value})"))
        }
        _ => None,
    }
}

fn described(o: &MdObject) -> Vec<Described> {
    let Some(MdValue::Xml(root)) = o.prop("Characteristics") else {
        return Vec::new();
    };
    root.children
        .iter()
        .filter(|c| local(&c.name) == "Characteristic")
        .filter_map(describe)
        .collect()
}

fn describe(c: &XmlElem) -> Option<Described> {
    let (types, values) = (
        child(c, "CharacteristicTypes")?,
        child(c, "CharacteristicValues")?,
    );
    let (from, vfrom) = (attr(types, "from")?, attr(values, "from")?);
    let chart = from.strip_prefix("ChartOfCharacteristicTypes.")?;
    let field = |e: &XmlElem, name: &str, owner: &str| text(e, name).map(|p| field_of(p, owner));
    if field(types, "KeyField", from) != Some(Some("Ссылка".into()))
        || field(types, "DataPathField", from) != Some(Some("Ссылка".into()))
    {
        return None;
    }
    let filter = match (
        field(types, "TypesFilterField", from),
        text(types, "TypesFilterValue"),
    ) {
        (None, _) => None,
        (Some(Some(f)), Some(v)) => Some((f, design_value(v)?)),
        _ => return None,
    };
    let multiple = match text(types, "MultipleValuesUseField") {
        None | Some("-1") => None,
        Some(_) => Some(field(types, "MultipleValuesUseField", from)??),
    };
    let value_field = field(values, "ValueField", vfrom)??;
    let named = |name: &str| field(values, name, vfrom).flatten();
    Some(Described {
        chart: chart.to_string(),
        filter,
        multiple,
        values: vfrom.to_string(),
        value_field,
        object_field: named("ObjectField"),
        type_field: named("TypeField"),
        order_field: named("MultipleValuesOrderField"),
    })
}

fn value_tooltip(cfg: &Configuration, d: &Described) -> Option<String> {
    let (kind, name) = d.values.split_once('.')?;
    let kind = MdKind::from_name(kind)?;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)?;
    let c = o.children.iter().find(|c| {
        matches!(
            c.tag,
            ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
        ) && c.name == d.value_field
    })?;
    match c.prop("ToolTip") {
        Some(MdValue::LStr(l)) => {
            l.0.iter()
                .find(|(lang, t)| lang == "ru" && !t.is_empty())
                .map(|(_, t)| t.clone())
        }
        _ => None,
    }
}

struct Kind {
    title: String,
    types: Vec<String>,
    multiple: bool,
    td: Option<md_model::TypeDescription>,
}

fn kind_row(
    ex: &mut Execution,
    d: &Described,
    uuid: &str,
) -> Result<Option<(String, Value, bool)>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let multiple = d
        .multiple
        .as_ref()
        .map_or("ЛОЖЬ".to_string(), |f| format!("Т.{f}"));
    let filter = d
        .filter
        .as_ref()
        .map_or(String::new(), |(f, v)| format!(" И Т.{f} = {v}"));
    let query = format!(
        "ВЫБРАТЬ Т.Наименование КАК Заголовок, Т.ТипЗначения КАК Тип, {multiple} КАК Несколько \
ИЗ ПланВидовХарактеристик.{} КАК Т ГДЕ Т.Ссылка = &Вид{filter}",
        d.chart
    );
    let value = super::call::xml_value(
        ex,
        &format!("ПланВидовХарактеристикСсылка.{}", d.chart),
        uuid,
    )?;
    let q = ex
        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(query.as_str()))])
        .map_err(code)?;
    ex.call_method(
        &q,
        "УстановитьПараметр",
        &mut [Arg::Val(Value::from("Вид")), Arg::Val(value)],
        false,
    )
    .map_err(code)?;
    let result = ex
        .call_method(&q, "Выполнить", &mut [], true)
        .map_err(code)?;
    let sel = ex
        .call_method(&result, "Выбрать", &mut [], true)
        .map_err(code)?;
    if !matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        return Ok(None);
    }
    let title = match ex.get_member(&sel, "Заголовок").map_err(code)? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let multiple = matches!(
        ex.get_member(&sel, "Несколько").map_err(code)?,
        Value::Bool(true)
    );
    let td = ex.get_member(&sel, "Тип").map_err(code)?;
    Ok(Some((title, td, multiple)))
}

fn kind(ex: &mut Execution, d: &Described, uuid: &str) -> Result<Option<Kind>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let Some((title, td, multiple)) = kind_row(ex, d, uuid)? else {
        return Ok(None);
    };
    let types = ex.call_method(&td, "Типы", &mut [], true).map_err(code)?;
    let n = match ex
        .call_method(&types, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut names = Vec::with_capacity(n);
    for i in 0..n {
        let t = ex
            .call_method(
                &types,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let x = ex.call_global("XMLТип", &mut [Arg::Val(t)]).map_err(code)?;
        match (
            ex.get_member(&x, "ИмяТипа").map_err(code)?,
            ex.get_member(&x, "URIПространстваИмен").map_err(code)?,
        ) {
            (Value::String(name), Value::String(uri))
                if matches!(
                    uri.to_string_lossy().as_str(),
                    "" | "http://v8.1c.ru/8.1/data/enterprise/current-config"
                ) && name.to_string_lossy().contains('.') =>
            {
                names.push(format!("cfg:{}", name.to_string_lossy()));
            }
            _ => return Ok(None),
        }
    }
    if names.is_empty() {
        return Ok(None);
    }
    let td = super::created::md_type(ex, &td)?;
    Ok(Some(Kind {
        title,
        types: names,
        multiple,
        td,
    }))
}

pub(crate) struct ListOf<'a> {
    pub(crate) attr: &'a str,
    pub(crate) attr_id: &'a str,
    pub(crate) table: i32,
    pub(crate) table_name: &'a str,
    pub(crate) main: &'a MdObject,
    pub(crate) standard: &'a [(&'static str, &'static str)],
    pub(crate) numbers: &'a [(String, u32)],
    pub(crate) stored: bool,
}

fn values_of(d: &Described) -> Option<CharValues> {
    let (kind, name) = d.values.split_once('.')?;
    let kind = match kind {
        "InformationRegister" => "РегистрСведений",
        "Catalog" => "Справочник",
        _ => return None,
    };
    Some(CharValues {
        table: format!("{kind}.{name}"),
        object: d.object_field.clone()?,
        kind: d.type_field.clone()?,
        value: d.value_field.clone(),
        order: d.order_field.clone(),
        chart: d.chart.clone(),
    })
}

fn kinds_in_order(ex: &mut Execution, d: &Described) -> Result<Vec<String>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let filter = d
        .filter
        .as_ref()
        .map_or(String::new(), |(f, v)| format!(" ГДЕ Т.{f} = {v}"));
    let query = format!(
        "ВЫБРАТЬ Т.Ссылка КАК Ссылка, Т.ТипЗначения КАК Тип ИЗ ПланВидовХарактеристик.{} КАК Т{filter}",
        d.chart
    );
    let q = ex
        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(query.as_str()))])
        .map_err(code)?;
    let result = ex
        .call_method(&q, "Выполнить", &mut [], true)
        .map_err(code)?;
    let sel = ex
        .call_method(&result, "Выбрать", &mut [], true)
        .map_err(code)?;
    let mut out = Vec::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        let r = ex.get_member(&sel, "Ссылка").map_err(code)?;
        let td = ex.get_member(&sel, "Тип").map_err(code)?;
        let types = ex.call_method(&td, "Типы", &mut [], true).map_err(code)?;
        let n = ex
            .call_method(&types, "Количество", &mut [], true)
            .map_err(code)?;
        if matches!(&n, Value::Number(n) if n.to_string() == "0") {
            continue;
        }
        match ex
            .call_global("XMLСтрока", &mut [Arg::Val(r)])
            .map_err(code)?
        {
            Value::String(s) => out.push(s.to_string_lossy().to_lowercase()),
            _ => continue,
        }
    }
    out.sort();
    Ok(out)
}

fn top_level(l: &ListOf) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = l
        .standard
        .iter()
        .map(|(en, ru)| ((*en).to_string(), Some((*ru).to_string())))
        .collect();
    let mut own: Vec<&str> = l
        .main
        .children
        .iter()
        .filter(|c| matches!(c.tag, ChildTag::Attribute | ChildTag::TabularSection))
        .map(|c| c.name.as_str())
        .collect();
    own.sort_by_key(|n| super::dlist::collation_key(n));
    out.extend(own.into_iter().map(|n| (n.to_string(), None)));
    out
}

fn kind_numbers(l: &ListOf, node: Option<&str>, kinds: &[String]) -> Vec<(String, u32)> {
    let map: &[(String, u32)] = if l.stored { l.numbers } else { &[] };
    let mapped = |names: &[String]| {
        map.iter()
            .find(|(n, _)| names.iter().any(|m| crate::names::same(n, m)))
            .map(|(_, id)| *id)
    };
    let mut counter = nested_counter(l);
    kinds
        .iter()
        .map(|k| {
            let names = match node {
                Some(c) => vec![format!("{c}.[{k}]")],
                None => vec![format!("Ref.[{k}]"), format!("Ссылка.[{k}]")],
            };
            let id = mapped(&names).unwrap_or_else(|| {
                counter += 1;
                counter - 1
            });
            (k.clone(), id)
        })
        .collect()
}

pub(crate) struct ObjectKind {
    pub(crate) uuid: String,
    pub(crate) title: String,
    pub(crate) tdp: String,
    pub(crate) multiple: bool,
}

pub(crate) fn object_kinds(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &MdObject,
) -> Result<Option<Vec<ObjectKind>>, QueryError> {
    let all = described(o);
    let d = match all.as_slice() {
        [] => return Ok(Some(Vec::new())),
        [d] => d,
        _ => return Ok(None),
    };
    let hierarchical = cfg
        .objects
        .iter()
        .find(|c| c.kind == MdKind::ChartOfCharacteristicTypes && c.name == d.chart)
        .is_none_or(|c| super::dlist::bool_prop(c, "Hierarchical"));
    if hierarchical {
        return Ok(None);
    }
    let mut out = Vec::new();
    for uuid in kinds_in_order(ex, d)? {
        let Some((title, td, multiple)) = kind_row(ex, d, &uuid)? else {
            continue;
        };
        let mut tdp = String::new();
        super::created::tdp_content(&mut tdp, ex, &td)?;
        out.push(ObjectKind {
            uuid,
            title,
            tdp,
            multiple,
        });
    }
    Ok(Some(out))
}

pub(crate) fn nested_counter(l: &ListOf) -> u32 {
    let map: &[(String, u32)] = if l.stored { l.numbers } else { &[] };
    let mut counter = map.iter().map(|(_, id)| *id).max().map_or(1, |m| m + 1);
    for (en, ru) in top_level(l) {
        let mapped = map.iter().any(|(n, _)| {
            crate::names::same(n, &en) || ru.as_deref().is_some_and(|r| crate::names::same(n, r))
        });
        if !mapped {
            counter += 1;
        }
    }
    counter
}

pub(crate) fn columns(
    ex: &mut Execution,
    cfg: &Configuration,
    c: &Customization,
    l: &ListOf,
) -> Result<Vec<CharColumn>, QueryError> {
    let resolved: Vec<AddedField> = c
        .added
        .iter()
        .filter(|a| crate::names::same(&a.attr, l.attr))
        .filter(|a| a.parent.as_deref().is_none_or(|p| p == l.table_name))
        .map(|a| {
            let mut a = a.clone();
            if let [_, node, _] = a.prop.as_slice()
                && let Some((n, _)) = l.numbers.iter().find(|(_, id)| id == node)
            {
                a.column.clone_from(n);
            }
            a
        })
        .collect();
    let added: Vec<&AddedField> = resolved.iter().collect();
    let mut nodes: Vec<&str> = Vec::new();
    for a in &added {
        if !nodes.iter().any(|n| crate::names::same(n, &a.column)) {
            nodes.push(&a.column);
        }
    }
    if nodes.len() > 1 {
        return Err(QueryError::Unobserved(format!(
            "the fields the user added to {} through the nodes {}",
            l.attr,
            nodes.join(", ")
        )));
    }
    let (by_ref, by_column): (Vec<&AddedField>, Vec<&AddedField>) =
        added.into_iter().partition(|a| a.column == "Ref");
    let mut out = ref_columns(ex, cfg, &by_ref, l)?;
    for a in by_column {
        if out.iter().any(|o: &CharColumn| o.item == a.name) {
            continue;
        }
        if let Some(col) = column_of(ex, cfg, a, l)? {
            out.push(col);
        }
    }
    Ok(out)
}

fn ref_columns(
    ex: &mut Execution,
    cfg: &Configuration,
    added: &[&AddedField],
    l: &ListOf,
) -> Result<Vec<CharColumn>, QueryError> {
    if added.is_empty() || l.main.kind != MdKind::Catalog {
        return Ok(Vec::new());
    }
    let Some(ref_id) = l
        .numbers
        .iter()
        .find(|(n, _)| n == "Ref")
        .map(|(_, id)| *id)
    else {
        return Ok(Vec::new());
    };
    let mut next = l.numbers.iter().map(|(_, id)| *id).max().unwrap_or(0) + 1;
    let all = described(l.main);
    let ruled = super::report_form::compat_num(cfg) >= 80319;
    let mut numbers: Vec<Option<Vec<(String, u32)>>> = Vec::new();
    for d in &all {
        let hierarchical = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.name == d.chart)
            .is_none_or(|o| super::dlist::bool_prop(o, "Hierarchical"));
        numbers.push(if ruled && !hierarchical && all.len() == 1 {
            kinds_in_order(ex, d)
                .ok()
                .map(|k| kind_numbers(l, None, &k))
        } else {
            None
        });
    }
    let mut out = Vec::new();
    for a in added {
        if out.iter().any(|o: &CharColumn| o.kind == a.kind) {
            continue;
        }
        let mut found = None;
        for (at, d) in all.iter().enumerate() {
            if let Some(k) = kind(ex, d, &a.kind)? {
                found = Some((at, d, k));
                break;
            }
        }
        let Some((at, d, k)) = found else {
            continue;
        };
        let id = numbers[at]
            .as_ref()
            .and_then(|n| {
                n.iter()
                    .find(|(kind, _)| kind.eq_ignore_ascii_case(&a.kind))
            })
            .map(|(_, id)| *id);
        let id = match id {
            Some(id) => id,
            None => {
                next += 1;
                next - 1
            }
        };
        let mut tdp = String::new();
        for t in &k.types {
            tdp.push_str("<v8:Type>");
            escape(t, &mut tdp);
            tdp.push_str("</v8:Type>");
        }
        out.push(CharColumn {
            item: a.name.clone(),
            kind: a.kind.clone(),
            id,
            ref_id,
            attr_id: l.attr_id.to_string(),
            attr: l.attr.to_string(),
            table: l.table,
            table_name: l.table_name.to_string(),
            multiple: k.multiple,
            title: k.title,
            tooltip: value_tooltip(cfg, d),
            types: k.types,
            auto_cell_height: a.auto_cell_height,
            values: if k.multiple { values_of(d) } else { None },
            via: None,
            tdp,
            td: k.td,
            after: None,
        });
    }
    Ok(out)
}

fn column_of(
    ex: &mut Execution,
    cfg: &Configuration,
    a: &AddedField,
    l: &ListOf,
) -> Result<Option<CharColumn>, QueryError> {
    let refuse =
        |why: &str| QueryError::Unobserved(format!("the field {} the user added: {why}", a.path));
    let column = l
        .main
        .children
        .iter()
        .find(|c| c.tag == ChildTag::Attribute && crate::names::same(&c.name, &a.column))
        .ok_or_else(|| refuse("not a column of an attribute of the main table"))?;
    let types: Vec<String> = column
        .type_desc()
        .map(|t| t.types.iter().map(|t| t.name.to_string()).collect())
        .unwrap_or_default();
    let [one] = types.as_slice() else {
        return Err(refuse("a column of several types"));
    };
    let r = one.strip_prefix("cfg:").unwrap_or(one);
    let Some((obj, _)) = super::dcs::ref_type_fields(cfg, r)? else {
        return Err(refuse("a column of a type without fields"));
    };
    let node = l
        .numbers
        .iter()
        .find(|(n, _)| crate::names::same(n, &column.name))
        .map(|(_, id)| *id)
        .ok_or_else(|| refuse("the column not among the fields of the list"))?;
    let all = described(obj);
    let [d] = all.as_slice() else {
        return Err(refuse(
            "an object without one description of characteristics",
        ));
    };
    let kinds = object_kinds(ex, cfg, obj)?
        .ok_or_else(|| refuse("the characteristics of a hierarchical chart"))?;
    let uuids: Vec<String> = kinds.iter().map(|k| k.uuid.clone()).collect();
    let numbers = kind_numbers(l, Some(&column.name), &uuids);
    let Some(at) = kinds
        .iter()
        .position(|k| k.uuid.eq_ignore_ascii_case(&a.kind))
    else {
        return Ok(None);
    };
    let k = &kinds[at];
    let Some((_, td_value, _)) = kind_row(ex, d, &k.uuid)? else {
        return Ok(None);
    };
    let td = super::created::md_type(ex, &td_value)?
        .ok_or_else(|| refuse("the type of the values of the kind"))?;
    let values = values_of(d).ok_or_else(|| refuse("the values table of the characteristics"))?;
    let types: Vec<String> = td.types.iter().map(|t| t.name.to_string()).collect();
    Ok(Some(CharColumn {
        item: a.name.clone(),
        kind: k.uuid.clone(),
        id: numbers[at].1,
        ref_id: node,
        attr_id: l.attr_id.to_string(),
        attr: l.attr.to_string(),
        table: l.table,
        table_name: l.table_name.to_string(),
        multiple: k.multiple,
        title: k.title.clone(),
        tooltip: value_tooltip(cfg, d),
        types,
        auto_cell_height: a.auto_cell_height,
        values: Some(values),
        via: Some(column.name.clone()),
        tdp: k.tdp.clone(),
        td: Some(td),
        after: None,
    }))
}

pub(crate) fn stored_field(
    cfg: &Configuration,
    c: &CharColumn,
) -> Option<super::customize::StoredField> {
    let pattern = pattern(cfg, c.td.as_ref()?)?;
    Some(super::customize::StoredField {
        pattern,
        data_path: format!(
            "{}.{}.[{}]",
            c.attr,
            c.via.as_deref().unwrap_or("Ref"),
            c.kind.to_lowercase()
        ),
    })
}

pub(crate) fn pattern(cfg: &Configuration, td: &md_model::TypeDescription) -> Option<String> {
    let [t] = td.types.as_slice() else {
        return None;
    };
    let name = t.name.to_string();
    let one = match name.as_str() {
        "xs:boolean" => "{\"B\"}".to_string(),
        "xs:string" => match td.string {
            Some(q) if q.length != 0 || q.fixed => {
                format!("{{\"S\",{},{}}}", q.length, u8::from(!q.fixed))
            }
            _ => "{\"S\"}".to_string(),
        },
        "xs:decimal" => match td.number {
            Some(q) if q.digits != 0 || q.fraction != 0 || q.nonnegative => format!(
                "{{\"N\",{},{},{}}}",
                q.digits,
                q.fraction,
                u8::from(q.nonnegative)
            ),
            _ => "{\"N\"}".to_string(),
        },
        "xs:dateTime" => match td.date {
            Some(md_model::DateFractions::Date) => "{\"D\",\"D\"}".to_string(),
            Some(md_model::DateFractions::Time) => "{\"D\",\"T\"}".to_string(),
            _ => "{\"D\"}".to_string(),
        },
        _ => {
            let r = name.strip_prefix("cfg:")?;
            if !r.split_once('.').is_some_and(|(k, _)| k.ends_with("Ref")) {
                return None;
            }
            let mut ids = cfg.index.types.iter().filter(|(_, n)| n.as_str() == r);
            let (id, _) = ids.next()?;
            if ids.next().is_some() {
                return None;
            }
            format!("{{\"#\",{}}}", id.to_string().to_lowercase())
        }
    };
    Some(format!("{{\"Pattern\",{one}}}"))
}

pub(crate) fn place_after(
    table: &form_model::Item,
    order: &[(String, Vec<String>)],
    item: &str,
) -> Result<Option<i32>, String> {
    let Some((_, names)) = order.iter().find(|(p, _)| *p == table.name) else {
        return Ok(None);
    };
    let Some(at) = names.iter().position(|n| n == item) else {
        return Ok(None);
    };
    let id_of = |n: &str| table.children.iter().find(|c| c.name == n).map(|c| c.id);
    if !names[at + 1..].iter().any(|n| id_of(n).is_some()) {
        return Ok(None);
    }
    match names[..at].iter().rev().find_map(|n| id_of(n)) {
        Some(id) => Ok(Some(id)),
        None => Err(format!(
            "the field {item} the user added before every item of {}",
            table.name
        )),
    }
}

pub(crate) fn tri(cols: &[CharColumn]) -> String {
    cols.iter()
        .map(|c| {
            format!(
                "<property base=\"{} {}\"><relative>{}</relative></property>",
                c.attr_id, c.ref_id, c.id
            )
        })
        .collect()
}

pub(crate) fn with_tri(tri_part: &str, cols: &[CharColumn]) -> String {
    let more = tri(cols);
    if more.is_empty() {
        return tri_part.to_string();
    }
    match tri_part.rfind("</tri>") {
        Some(at) => format!("{}{more}{}", &tri_part[..at], &tri_part[at..]),
        None => format!("{tri_part}<tri>{more}</tri>"),
    }
}

pub(crate) fn uc_dsc(cols: &[CharColumn], max_id: i64) -> String {
    let mut out = String::from("<ucDsc>");
    out.push_str(&uc_items(cols, max_id));
    out.push_str("</ucDsc>");
    out
}

pub(crate) fn uc_items(cols: &[CharColumn], max_id: i64) -> String {
    let mut out = String::new();
    let mut moves = String::new();
    let mut next = max_id + 1;
    for c in cols {
        let mut name = String::new();
        escape(&c.item, &mut name);
        out.push_str(&format!(
            "<lf:addEl pId=\"{}\"><lf:fld id=\"{next}\" name=\"{name}\" users=\"true\" kind=\"LabelField\"{} \
clearEvents=\"true\"><lf:prop><lf:id>{}</lf:id><lf:id>{}</lf:id><lf:id>{}</lf:id></lf:prop><lf:propName>",
            c.table,
            if c.auto_cell_height {
                " autoCellHeight=\"true\""
            } else {
                ""
            },
            c.attr_id,
            c.ref_id,
            c.id
        ));
        escape(&prop_name(c), &mut out);
        out.push_str("</lf:propName><lf:tdp>");
        out.push_str(&c.tdp);
        out.push_str(&format!(
            "</lf:tdp><lf:predefined><lf:contextMenuRef id=\"{}\" name=\"{name}КонтекстноеМеню\"/></lf:predefined>\
<lf:predefined><lf:extTooltipRef id=\"{}\" name=\"{name}РасширеннаяПодсказка\"/></lf:predefined></lf:fld></lf:addEl>",
            next + 1,
            next + 2
        ));
        if let Some(after) = c.after {
            moves.push_str(&format!(
                "<lf:movEl eId=\"{next}\" pId=\"{}\" aId=\"{after}\"/>",
                c.table
            ));
        }
        next += 3;
    }
    out.push_str(&moves);
    out
}

pub(crate) fn unprefixed(items: &str) -> String {
    const NS: &str = "http://v8.1c.ru/8.2/managed-application/logform";
    items
        .replace("<lf:addEl ", &format!("<addEl xmlns=\"{NS}\" "))
        .replace("<lf:movEl ", &format!("<movEl xmlns=\"{NS}\" "))
        .replace("</lf:", "</")
        .replace("<lf:", "<")
}

pub(crate) fn uc_items_with(cols: &[&CharColumn], ids: &[i64]) -> String {
    let mut adds = String::new();
    let mut moves = String::new();
    for (c, id) in cols.iter().zip(ids) {
        let one = uc_items(std::slice::from_ref(*c), id - 1);
        match one.find("<lf:movEl ") {
            Some(at) => {
                adds.push_str(&one[..at]);
                moves.push_str(&one[at..]);
            }
            None => adds.push_str(&one),
        }
    }
    adds + &moves
}

pub(crate) fn prop_name(c: &CharColumn) -> String {
    format!(
        "{}.{}.[{}]",
        c.attr,
        c.via.as_deref().unwrap_or("REF"),
        c.kind
    )
    .to_uppercase()
}

pub(crate) fn element(c: &CharColumn, id: i64) -> String {
    let mut name = String::new();
    escape(&c.item, &mut name);
    let mut out = format!(
        "<lf:field id=\"{id}\" name=\"{name}\" users=\"true\" kind=\"LabelField\" clearEvents=\"true\"><lf:prop>\
<lf:id>{}</lf:id><lf:id>{}</lf:id><lf:id>{}</lf:id></lf:prop><lf:propName>",
        c.attr_id, c.ref_id, c.id
    );
    escape(&prop_name(c), &mut out);
    out.push_str("</lf:propName><lf:tdp>");
    out.push_str(&c.tdp);
    out.push_str("</lf:tdp><lf:title>");
    escape(&c.title, &mut out);
    out.push_str("</lf:title>");
    if let Some(t) = &c.tooltip {
        out.push_str("<lf:tooltip>");
        escape(t, &mut out);
        out.push_str("</lf:tooltip>");
    }
    out.push_str(&format!(
        "<lf:predefined><lf:contextMenuRef id=\"{}\" name=\"{name}КонтекстноеМеню\"/></lf:predefined><lf:predefined>\
<lf:extTooltipRef id=\"{}\" name=\"{name}РасширеннаяПодсказка\"/></lf:predefined></lf:field>",
        id + 1,
        id + 2
    ));
    out
}

pub(crate) fn max_item_id(body: &str) -> i64 {
    let (Some(a), Some(b)) = (body.find("<els"), body.find("</els>")) else {
        return 0;
    };
    let els = &body[a..b];
    let mut max = 0;
    let mut rest = els;
    while let Some(at) = rest.find(" id=\"") {
        rest = &rest[at + 5..];
        let end = rest.find('"').unwrap_or(0);
        if let Ok(n) = rest[..end].parse::<i64>() {
            max = max.max(n);
        }
    }
    max
}

pub(crate) fn layout_item(c: &CharColumn, table: &str) -> String {
    let mut name = String::new();
    escape(&c.item, &mut name);
    let mut out = format!("<hlfl:item name=\"{name}\" create=\"true\"><hlfl:parent>");
    escape(table, &mut out);
    out.push_str("</hlfl:parent><hlfl:elem xsi:type=\"hlfl:TableColumn\" mode=\"Text\"");
    if c.auto_cell_height {
        out.push_str(" autoCellHeight=\"true\" stretch=\"Hor\" width=\"15\" height=\"3\"");
    } else {
        out.push_str(" stretch=\"Hor\" width=\"15\" height=\"1\"");
    }
    out.push_str(" displayImportance=\"Auto\" autoWidthInTable=\"None\">");
    if let Some(t) = &c.tooltip {
        out.push_str("<hlfl:tooltip>");
        escape(t, &mut out);
        out.push_str("</hlfl:tooltip>");
    }
    out.push_str(&format!(
        "<hlfl:e formItem=\"{name}\" readOnly=\"true\"><hlfl:title>"
    ));
    escape(&c.title, &mut out);
    out.push_str(&format!(
        "</hlfl:title><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:ewcm><hlfl:cm>{name}КонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item><hlfl:item \
name=\"{name}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e \
formItem=\"{name}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
    ));
    out
}

pub(crate) fn with_columns(
    layout: &str,
    cols: &[CharColumn],
    order: &[(String, Vec<String>)],
    widths: &[(String, String)],
) -> Result<String, String> {
    const NS_HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    let mut out = layout.to_string();
    for c in cols.iter().filter(|c| c.via.is_none()) {
        let table = &c.table_name;
        let text = out.trim_start_matches('\u{feff}');
        let lead = out.len() - text.len();
        let doc =
            roxmltree::Document::parse(text).map_err(|e| format!("the layout of the form: {e}"))?;
        let Some(hippo) = doc.descendants().find(|n| n.tag_name().name() == "hippo") else {
            return Err("the layout of the form without hippo".into());
        };
        let items: Vec<roxmltree::Node> = hippo
            .children()
            .filter(|n| n.has_tag_name((NS_HL, "item")))
            .collect();
        let parent_of = |i: &roxmltree::Node| {
            i.children()
                .find(|p| p.has_tag_name((NS_HL, "parent")))
                .and_then(|p| p.text())
                .map(str::to_string)
        };
        let columns: Vec<&roxmltree::Node> = items
            .iter()
            .filter(|i| parent_of(i).as_deref() == Some(table.as_str()))
            .collect();
        if columns.is_empty() {
            return Err(format!("the table {table} not laid out"));
        }
        let before = order.iter().find(|(p, _)| p == table).and_then(|(_, o)| {
            let at = o.iter().position(|n| *n == c.item)?;
            o[..at].iter().rev().find_map(|n| {
                columns
                    .iter()
                    .find(|i| i.attribute("name") == Some(n.as_str()))
                    .copied()
            })
        });
        let at = match before {
            Some(b) => block_end(&items, b, &parent_of),
            None if order.iter().any(|(p, o)| p == table && o.contains(&c.item)) => {
                columns[0].range().start
            }
            None => block_end(&items, columns[columns.len() - 1], &parent_of),
        };
        out.insert_str(lead + at, &layout_item(c, table));
    }
    for (table, w) in widths {
        let mut name = String::new();
        escape(table, &mut name);
        let head = format!("<hlfl:item name=\"{name}\" create=\"true\">");
        let Some(start) = out.find(&head) else {
            continue;
        };
        let end = out[start + head.len()..]
            .find("<hlfl:item name=")
            .map_or(out.len(), |e| start + head.len() + e);
        let key = "<hlfl:fe width=\"";
        let Some(f) = out[start..end].find(key).map(|f| start + f + key.len()) else {
            continue;
        };
        let Some(q) = out[f..].find('"').map(|q| f + q) else {
            continue;
        };
        out.replace_range(f..q, w);
    }
    if let Some(at) = out.rfind("</hippo>").map(|a| a + "</hippo>".len()) {
        let tail = out[at..].to_string();
        let end = tail.find("</tri>").map_or(0, |e| e + "</tri>".len());
        let merged = with_tri(&tail[..end], cols);
        out.replace_range(at..at + end, &merged);
    }
    Ok(out)
}

fn block_end(
    items: &[roxmltree::Node],
    col: &roxmltree::Node,
    parent_of: &dyn Fn(&roxmltree::Node) -> Option<String>,
) -> usize {
    const NS_HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    let mut names: Vec<String> = col
        .attribute("name")
        .map(str::to_string)
        .into_iter()
        .collect();
    let mut end = col.range().end;
    let start = items.iter().position(|i| i == col).unwrap_or(0);
    for (k, i) in items.iter().enumerate().skip(start + 1) {
        let name = i.attribute("name").unwrap_or("");
        let referenced = items[..k].iter().any(|x| {
            x.attribute("name")
                .is_some_and(|n| names.iter().any(|m| m == n))
                && x.descendants()
                    .any(|d| d.has_tag_name((NS_HL, "cm")) && d.text() == Some(name))
        });
        let under = parent_of(i).is_some_and(|p| names.contains(&p));
        if !(referenced || under) {
            break;
        }
        names.push(name.to_string());
        end = i.range().end;
    }
    end
}
