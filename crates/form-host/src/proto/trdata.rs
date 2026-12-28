use std::collections::{HashMap, HashSet};

use appobj::Application;
use appobj::values::refs::as_ref;
use bsl_vm::{Arg, Execution, Value};
use md_model::{Configuration, MdKind, MdObject};

use super::query::QueryError;
use super::xml::{PROLOG, escape, escape_text};

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn code(e: &bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(e))
}

struct Item {
    path: String,
    clsid: String,
    object: String,
}

type RefEntry = (String, Option<Value>);
type RefGroups = Vec<(String, Vec<RefEntry>)>;

enum Got<'a> {
    NotFound,
    Unresolved(&'a [String]),
    Value(&'a Value, &'a [String]),
}

pub(crate) fn trdata(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg = &app.model().config;
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let mut items = Vec::new();
    for item in doc.root_element().children().filter(|n| n.is_element()) {
        let field = |name: &str| {
            item.children()
                .find(|n| n.tag_name().name() == name)
                .and_then(|n| n.text())
                .map(str::trim)
                .ok_or_else(|| QueryError::Request(format!("misc/trdata: no {name}")))
        };
        items.push(Item {
            path: field("path")?.to_string(),
            clsid: field("type")?.to_string(),
            object: field("ref")?.to_string(),
        });
    }
    let mut out = String::from(PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><data>",
    );
    let mut refs: RefGroups = Vec::new();
    let read = read_values(cfg, ex, &items)?;
    for (item, key) in items.iter().zip(&read.keys) {
        out.push_str("<item>");
        match read.got(item, *key) {
            Got::NotFound => out.push_str("<value xsi:type=\"v8:Null\"/><getResult>2</getResult>"),
            Got::Unresolved(types) => {
                out.push_str("<value xsi:nil=\"true\"/><getResult>0</getResult>");
                write_types(types, &mut out);
            }
            Got::Value(v, types) => {
                write_value(cfg, ex, v, &mut out, &mut refs)?;
                write_types(types, &mut out);
            }
        }
        out.push_str("</item>");
    }
    out.push_str("</data>");
    if !refs.is_empty() {
        refs.sort_by(|a, b| a.0.cmp(&b.0));
        out.push_str("<refs>");
        for (ty, mut list) in refs {
            list.sort_by_key(|(id, _)| id.to_ascii_lowercase());
            out.push_str("<item typeId=\"");
            escape(&ty, &mut out);
            out.push_str("\">");
            let there = existing(cfg, ex, &ty, &list)?;
            for (id, value) in list {
                out.push_str("<ref id=\"");
                escape(&id, &mut out);
                let Some(value) = value else {
                    out.push_str("\"/>");
                    continue;
                };
                out.push_str(if there.contains(&id) {
                    "\" valid=\"true\">"
                } else {
                    "\">"
                });
                let missing = (!there.contains(&id))
                    .then(|| not_found_text(ex, &value))
                    .flatten();
                if let Some(text) = missing {
                    escape_text(&text, &mut out);
                } else if let Ok(Value::String(pr)) =
                    ex.call_global("Строка", &mut [Arg::Val(value)])
                {
                    escape_text(&pr.to_string_lossy(), &mut out);
                }
                out.push_str("</ref>");
            }
            out.push_str("</item>");
        }
        out.push_str("</refs>");
    }
    out.push_str("</response>");
    Ok(out)
}

fn write_types(types: &[String], out: &mut String) {
    for t in types {
        out.push_str("<types>");
        escape_text(t, out);
        out.push_str("</types>");
    }
}

fn ref_object<'a>(cfg: &'a Configuration, clsid: &str) -> Option<&'a MdObject> {
    cfg.objects.iter().find(|o| {
        o.generated_types
            .iter()
            .any(|g| g.category == "Ref" && g.type_id.to_string().eq_ignore_ascii_case(clsid))
    })
}

fn ref_type(o: &MdObject) -> Option<String> {
    (o.generated_types.iter())
        .find(|g| g.category == "Ref")
        .map(|g| g.type_id.to_string())
}

const KINDS: [(MdKind, &str, &str); 9] = [
    (MdKind::Catalog, "CatalogRef", "Справочник"),
    (MdKind::Document, "DocumentRef", "Документ"),
    (MdKind::Enum, "EnumRef", "Перечисление"),
    (MdKind::ExchangePlan, "ExchangePlanRef", "ПланОбмена"),
    (MdKind::Task, "TaskRef", "Задача"),
    (
        MdKind::BusinessProcess,
        "BusinessProcessRef",
        "БизнесПроцесс",
    ),
    (
        MdKind::ChartOfCharacteristicTypes,
        "ChartOfCharacteristicTypesRef",
        "ПланВидовХарактеристик",
    ),
    (MdKind::ChartOfAccounts, "ChartOfAccountsRef", "ПланСчетов"),
    (
        MdKind::ChartOfCalculationTypes,
        "ChartOfCalculationTypesRef",
        "ПланВидовРасчета",
    ),
];

fn word_of(o: &MdObject) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(k, _, _)| *k == o.kind)
        .map(|(_, _, w)| *w)
}

enum Standard {
    Field(&'static str, bool),
    Service,
    Absent,
}

fn standard(kind: MdKind, id: &str) -> Standard {
    let (names, service): (&[(&str, &str)], &[&str]) = match kind {
        MdKind::Catalog => (
            &[
                ("-2", "Код"),
                ("-3", "Наименование"),
                ("-4", "Родитель"),
                ("-5", "Владелец"),
                ("-6", "ЭтоГруппа"),
                ("-7", "ПометкаУдаления"),
                ("-8", "Ссылка"),
                ("-10", "Предопределенный"),
                ("-13", "ИмяПредопределенныхДанных"),
            ],
            &["-1", "-9", "-11", "-12"],
        ),
        MdKind::Document => (
            &[
                ("-2", "Номер"),
                ("-3", "Дата"),
                ("-4", "ПометкаУдаления"),
                ("-5", "Ссылка"),
                ("-7", "Проведен"),
            ],
            &["-1", "-6"],
        ),
        MdKind::Enum => (&[("-2", "Ссылка"), ("-3", "Порядок")], &["-1"]),
        MdKind::ExchangePlan => (
            &[
                ("-2", "Код"),
                ("-3", "Наименование"),
                ("-4", "ПометкаУдаления"),
                ("-6", "Ссылка"),
                ("-9", "НомерОтправленного"),
                ("-10", "НомерПринятого"),
                ("-13", "ЭтотУзел"),
                ("-14", "ДатаОбмена"),
            ],
            &["-1", "-7", "-11", "-12"],
        ),
        MdKind::Task => (
            &[
                ("-2", "Номер"),
                ("-3", "Дата"),
                ("-4", "ПометкаУдаления"),
                ("-5", "Ссылка"),
                ("-7", "БизнесПроцесс"),
                ("-8", "ТочкаМаршрута"),
                ("-9", "Наименование"),
                ("-10", "Выполнена"),
            ],
            &["-1", "-6"],
        ),
        MdKind::BusinessProcess => (
            &[
                ("-2", "Номер"),
                ("-3", "Дата"),
                ("-4", "ПометкаУдаления"),
                ("-5", "Ссылка"),
                ("-7", "Завершен"),
                ("-8", "ВедущаяЗадача"),
                ("-9", "Стартован"),
            ],
            &["-1", "-6"],
        ),
        MdKind::ChartOfCharacteristicTypes => (
            &[
                ("-2", "Ссылка"),
                ("-4", "ПометкаУдаления"),
                ("-5", "Предопределенный"),
                ("-6", "Родитель"),
                ("-7", "ЭтоГруппа"),
                ("-8", "Код"),
                ("-9", "Наименование"),
                ("-11", "ТипЗначения"),
                ("-14", "ИмяПредопределенныхДанных"),
            ],
            &["-1", "-3", "-10", "-12", "-13"],
        ),
        MdKind::ChartOfAccounts => (
            &[
                ("-2", "Ссылка"),
                ("-4", "ПометкаУдаления"),
                ("-5", "Предопределенный"),
                ("-6", "Родитель"),
                ("-7", "Код"),
                ("-8", "Наименование"),
                ("-11", "Забалансовый"),
                ("-17", "Порядок"),
                ("-28", "ИмяПредопределенныхДанных"),
            ],
            &["-1", "-3", "-9", "-10", "-12"],
        ),
        MdKind::ChartOfCalculationTypes => (
            &[
                ("-2", "Код"),
                ("-3", "Наименование"),
                ("-4", "ПериодДействияБазовый"),
                ("-5", "ПометкаУдаления"),
                ("-6", "Ссылка"),
                ("-8", "Предопределенный"),
                ("-11", "ИмяПредопределенныхДанных"),
            ],
            &["-1", "-7", "-9", "-10"],
        ),
        _ => return Standard::Service,
    };
    match names.iter().find(|(n, _)| *n == id) {
        Some((_, name)) => Standard::Field(
            name,
            !matches!(*name, "Родитель" | "Владелец" | "ЭтоГруппа"),
        ),
        None if service.contains(&id) => Standard::Service,
        None => Standard::Absent,
    }
}

enum Next<'a> {
    None,
    One(&'a MdObject),
    Several,
}

enum Path {
    Field(String, Vec<String>),
    Unresolved(Vec<String>),
}

fn resolve(cfg: &Configuration, o: &MdObject, path: &str) -> Result<Path, QueryError> {
    let mut names = Vec::new();
    let mut types: Vec<String> = Vec::new();
    let mut here = Next::One(o);
    for (k, part) in path.split('/').enumerate() {
        let on = match here {
            Next::One(on) => on,
            Next::None => return Ok(Path::Unresolved(types)),
            Next::Several => {
                return Err(unobserved(format!(
                    "misc/trdata of a path through an attribute of several types ({path})"
                )));
            }
        };
        if k > 0
            && let Some(t) = ref_type(on)
            && !types.contains(&t)
        {
            types.push(t);
        }
        if part.is_empty() {
            return Ok(Path::Unresolved(types));
        }
        let (name, next) = if let Some(("0", id)) = part.split_once(':') {
            let Some(a) = on
                .attributes()
                .find(|a| a.id.to_string().eq_ignore_ascii_case(id))
            else {
                return Ok(Path::Unresolved(types));
            };
            let ids = a
                .type_desc()
                .map(|t| super::elements::expand_defined_types(cfg, t).types)
                .unwrap_or_default();
            let objects = ids.iter().filter_map(|t| {
                let q = t.name.legacy_qname()?;
                super::elements::object_named(cfg, q.strip_prefix("cfg:")?)
            });
            (a.name.clone(), next_of(ids.len(), objects))
        } else if part.starts_with('-') {
            match standard(on.kind, part) {
                Standard::Field(name, always) => {
                    let described = super::descr::standard_attribute(cfg, on, name);
                    if !always && described.is_none() {
                        return Ok(Path::Unresolved(types));
                    }
                    let ids = described.map(|(_, t)| t.ids).unwrap_or_default();
                    let objects = ids.iter().filter_map(|id| ref_object(cfg, id));
                    let next = match name {
                        "Ссылка" => Next::One(on),
                        _ => next_of(ids.len(), objects),
                    };
                    (name.to_string(), next)
                }
                Standard::Absent => return Ok(Path::Unresolved(types)),
                Standard::Service => {
                    return Err(unobserved(format!(
                        "misc/trdata of the standard attribute {part} of {}",
                        on.name
                    )));
                }
            }
        } else {
            return Err(QueryError::Request(format!("misc/trdata: the path {path}")));
        };
        names.push(name);
        here = next;
    }
    Ok(Path::Field(names.join("."), types))
}

fn next_of<'a>(types: usize, mut objects: impl Iterator<Item = &'a MdObject>) -> Next<'a> {
    match (types, objects.next()) {
        (_, None) => Next::None,
        (1, Some(o)) => Next::One(o),
        _ => Next::Several,
    }
}

struct Column {
    path: Path,
    values: HashMap<String, Value>,
}

struct Read {
    columns: Vec<Column>,
    keys: Vec<Option<usize>>,
}

impl Read {
    fn got(&self, item: &Item, key: Option<usize>) -> Got<'_> {
        let Some(column) = key.and_then(|k| self.columns.get(k)) else {
            return Got::NotFound;
        };
        match (column.values.get(&item.object.to_lowercase()), &column.path) {
            (None, _) => Got::NotFound,
            (Some(_), Path::Unresolved(types)) => Got::Unresolved(types),
            (Some(v), Path::Field(_, types)) => Got::Value(v, types),
        }
    }
}

fn read_values(
    cfg: &Configuration,
    ex: &mut Execution,
    items: &[Item],
) -> Result<Read, QueryError> {
    let mut columns: Vec<Column> = Vec::new();
    let mut at: HashMap<(&str, &str), Option<usize>> = HashMap::new();
    let mut keys = Vec::with_capacity(items.len());
    for item in items {
        let key = (item.clsid.as_str(), item.path.as_str());
        if let Some(k) = at.get(&key) {
            keys.push(*k);
            continue;
        }
        let k = match ref_object(cfg, key.0).filter(|o| o.kind != MdKind::Enum) {
            None => None,
            Some(o) => {
                let mut objects: Vec<&str> = (items.iter())
                    .filter(|i| i.clsid == item.clsid && i.path == item.path)
                    .map(|i| i.object.as_str())
                    .collect();
                objects.sort_unstable();
                objects.dedup();
                columns.push(column_of(cfg, ex, o, key.1, &objects)?);
                Some(columns.len() - 1)
            }
        };
        at.insert(key, k);
        keys.push(k);
    }
    Ok(Read { columns, keys })
}

fn column_of(
    cfg: &Configuration,
    ex: &mut Execution,
    o: &MdObject,
    path: &str,
    objects: &[&str],
) -> Result<Column, QueryError> {
    let word = word_of(o).ok_or_else(|| {
        unobserved(format!(
            "misc/trdata of a reference of the kind {:?}",
            o.kind
        ))
    })?;
    if !readable(ex, o) {
        let path = Path::Unresolved(Vec::new());
        return Ok(Column {
            path,
            values: HashMap::new(),
        });
    }
    let of = format!("{word}Ссылка.{}", o.name);
    let refs = objects
        .iter()
        .map(|id| super::call::xml_value(ex, &of, id))
        .collect::<Result<Vec<_>, _>>()?;
    let path = resolve(cfg, o, path)?;
    let table = format!("{word}.{}", o.name);
    let field = match &path {
        Path::Field(f, on_the_way) => {
            let hidden = (on_the_way.iter())
                .filter_map(|t| ref_object(cfg, t))
                .any(|o| !readable(ex, o));
            if hidden {
                "NULL".to_string()
            } else if closed(ex, &table, f)? {
                eprintln!("yellowcode: misc/trdata: asked a field closed to the user: {table}.{f}");
                return Ok(Column {
                    path,
                    values: HashMap::new(),
                });
            } else {
                format!("Т.{f}")
            }
        }
        Path::Unresolved(_) => "НЕОПРЕДЕЛЕНО".to_string(),
    };
    let values = rows_of(ex, &table, &field, refs)?;
    Ok(Column { path, values })
}

fn readable(ex: &mut Execution, o: &MdObject) -> bool {
    use appobj::{Right, RightTarget};
    let Some(app) = appobj::application(ex) else {
        return true;
    };
    md_model::parts::Right::from_name("Read")
        .filter(|r| r.is_applicable(o.kind))
        .is_none_or(|read| app.session_md_right(ex, RightTarget::Object(o.id), Right(read)))
}

fn closed(ex: &mut Execution, table: &str, field: &str) -> Result<bool, QueryError> {
    let text = format!("ВЫБРАТЬ Т.{field} КАК П ИЗ {table} КАК Т");
    Ok(super::closed_columns::closed(ex, &text)?.has(None, "П"))
}

fn rows_of(
    ex: &mut Execution,
    table: &str,
    field: &str,
    refs: Vec<Value>,
) -> Result<HashMap<String, Value>, QueryError> {
    let list = ex
        .construct_by_name("Массив", &mut [])
        .map_err(|e| code(&e))?;
    for r in refs {
        ex.call_method(&list, "Добавить", &mut [Arg::Val(r)], false)
            .map_err(|e| code(&e))?;
    }
    let text = format!(
        "ВЫБРАТЬ РАЗРЕШЕННЫЕ Т.Ссылка КАК Объект, {field} КАК Поле ИЗ {table} КАК Т ГДЕ Т.Ссылка В (&Р)"
    );
    let result = super::dlist::run_query(ex, &text, &[("Р".to_string(), list)])?;
    let selection = ex
        .call_method(&result, "Выбрать", &mut [], true)
        .map_err(|e| code(&e))?;
    let mut rows = HashMap::new();
    while matches!(
        ex.call_method(&selection, "Следующий", &mut [], true)
            .map_err(|e| code(&e))?,
        Value::Bool(true)
    ) {
        let object = ex.get_member(&selection, "Объект").map_err(|e| code(&e))?;
        let value = ex.get_member(&selection, "Поле").map_err(|e| code(&e))?;
        if let Some(r) = as_ref(&object) {
            rows.insert(r.id.to_uuid().to_string(), value);
        }
    }
    Ok(rows)
}

fn not_found_text(ex: &mut Execution, v: &Value) -> Option<String> {
    let r = as_ref(v)?;
    let app = appobj::application(ex)?;
    let table = app.model().storage_of(r.obj)?.ref_number?;
    Some(appobj::values::text::broken_ref_text(table, &r.id))
}

fn existing(
    cfg: &Configuration,
    ex: &mut Execution,
    clsid: &str,
    list: &[RefEntry],
) -> Result<HashSet<String>, QueryError> {
    let refs: Vec<Value> = list.iter().filter_map(|(_, v)| v.clone()).collect();
    let object = ref_object(cfg, clsid).and_then(|o| Some((o, word_of(o)?)));
    let Some((o, word)) = object.filter(|_| !refs.is_empty()) else {
        return Ok(HashSet::new());
    };
    if !readable(ex, o) {
        return Ok(HashSet::new());
    }
    let rows = rows_of(ex, &format!("{word}.{}", o.name), "ИСТИНА", refs)?;
    Ok(rows.into_keys().collect())
}

fn xml_string(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    match ex.call_global("XMLСтрока", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(s)) => Ok(s.to_string_lossy()),
        Ok(_) => Ok(String::new()),
        Err(e) => Err(code(&e)),
    }
}

fn typed(out: &mut String, ty: &str, text: &str) {
    out.push_str("<value xsi:type=\"");
    out.push_str(ty);
    if text.is_empty() {
        out.push_str("\"/>");
    } else {
        out.push_str("\">");
        escape_text(text, out);
        out.push_str("</value>");
    }
}

fn write_value(
    cfg: &Configuration,
    ex: &mut Execution,
    v: &Value,
    out: &mut String,
    refs: &mut RefGroups,
) -> Result<(), QueryError> {
    match v {
        Value::Null => {
            out.push_str("<value xsi:type=\"v8:Null\"/>");
            return Ok(());
        }
        Value::Undefined => {
            out.push_str("<value xsi:nil=\"true\"/>");
            return Ok(());
        }
        Value::String(s) => {
            typed(out, "xs:string", &s.to_string_lossy());
            return Ok(());
        }
        Value::Number(_) => {
            let t = xml_string(ex, v)?;
            typed(out, "xs:decimal", &t);
            return Ok(());
        }
        Value::Bool(_) => {
            let t = xml_string(ex, v)?;
            typed(out, "xs:boolean", &t);
            return Ok(());
        }
        Value::Date(_) => {
            let t = xml_string(ex, v)?;
            typed(out, "xs:dateTime", &t);
            return Ok(());
        }
        _ => {}
    }
    if bsl_stdlib::values::uuid_bytes(v).is_some() {
        let t = xml_string(ex, v)?;
        typed(out, "v8:UUID", &t);
        return Ok(());
    }
    let named = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .and_then(|t| ex.get_member(&t, "ИмяТипа"))
        .map_err(|e| code(&e))?;
    let name = match named {
        Value::String(n) => n.to_string_lossy(),
        _ => String::new(),
    };
    let refused = || {
        unobserved(format!(
            "misc/trdata of a value of the type {name} (only a primitive value, a unique identifier or a reference)"
        ))
    };
    let (kind, object) = name.split_once('.').ok_or_else(refused)?;
    let filled = ex
        .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
        .map_err(|e| code(&e))?;
    let filled = matches!(filled, Value::Bool(true));
    let text = xml_string(ex, v)?;
    if kind == "BusinessProcessRoutePointRef" && !filled {
        let clsid = (cfg.objects.iter())
            .filter(|o| o.kind == MdKind::BusinessProcess && o.name == object)
            .flat_map(|o| &o.generated_types)
            .find(|g| g.category == "RoutePointRef")
            .map(|g| g.type_id.to_string())
            .ok_or_else(refused)?;
        typed(out, &format!("cfg:{name}"), EMPTY);
        add_ref(refs, clsid, EMPTY.to_string(), None);
        return Ok(());
    }
    let o = KINDS
        .iter()
        .find(|(_, k, _)| *k == kind)
        .and_then(|(k, _, _)| {
            cfg.objects
                .iter()
                .find(|o| o.kind == *k && o.name == object)
        })
        .ok_or_else(refused)?;
    let clsid = ref_type(o).ok_or_else(refused)?;
    typed(out, &format!("cfg:{name}"), &text);
    if !filled {
        add_ref(refs, clsid, EMPTY.to_string(), None);
        return Ok(());
    }
    if o.kind == MdKind::Enum {
        let id = as_ref(v).ok_or_else(refused)?.id.to_uuid().to_string();
        add_ref(refs, clsid, id, None);
        return Ok(());
    }
    add_ref(refs, clsid, text, Some(v.clone()));
    Ok(())
}

const EMPTY: &str = "00000000-0000-0000-0000-000000000000";

fn add_ref(refs: &mut RefGroups, clsid: String, id: String, value: Option<Value>) {
    match refs.iter_mut().find(|(t, _)| *t == clsid) {
        Some((_, list)) => {
            if !list.iter().any(|(i, _)| *i == id) {
                list.push((id, value));
            }
        }
        None => refs.push((clsid, vec![(id, value)])),
    }
}
