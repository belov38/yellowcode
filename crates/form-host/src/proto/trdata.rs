use appobj::Application;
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
    part: String,
    clsid: String,
    object: String,
}

type RefEntry = (String, String, bool);
type RefGroups = Vec<(String, Vec<RefEntry>)>;

enum Got {
    NotFound,
    Unresolved,
    Value(Value),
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
    let doc = roxmltree::Document::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let mut items = Vec::new();
    for item in doc.root_element().children().filter(|n| n.is_element()) {
        let field = |name: &str| {
            item.children()
                .find(|n| n.tag_name().name() == name)
                .and_then(|n| n.text())
                .map(str::trim)
                .ok_or_else(|| QueryError::Request(format!("misc/trdata: no {name}")))
        };
        let path = field("path")?.trim_start_matches('/');
        if path.contains('/') {
            return Err(unobserved(format!(
                "misc/trdata of a path through several references ({path})"
            )));
        }
        items.push(Item {
            part: path.to_string(),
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
    for item in &items {
        out.push_str("<item>");
        match value_of(cfg, ex, item)? {
            Got::NotFound => out.push_str("<value xsi:type=\"v8:Null\"/><getResult>2</getResult>"),
            Got::Unresolved => out.push_str("<value xsi:nil=\"true\"/><getResult>0</getResult>"),
            Got::Value(v) => write_value(cfg, ex, &v, &mut out, &mut refs)?,
        }
        out.push_str("</item>");
    }
    out.push_str("</data>");
    if !refs.is_empty() {
        refs.sort_by(|a, b| a.0.cmp(&b.0));
        out.push_str("<refs>");
        for (ty, mut list) in refs {
            list.sort_by_key(|(id, _, _)| super::rows::stored_order(id));
            out.push_str("<item typeId=\"");
            escape(&ty, &mut out);
            out.push_str("\">");
            for (id, pr, found) in list {
                out.push_str("<ref id=\"");
                escape(&id, &mut out);
                out.push_str(if found { "\" valid=\"true\">" } else { "\">" });
                escape_text(&pr, &mut out);
                out.push_str("</ref>");
            }
            out.push_str("</item>");
        }
        out.push_str("</refs>");
    }
    out.push_str("</response>");
    Ok(out)
}

fn ref_object<'a>(cfg: &'a Configuration, clsid: &str) -> Option<&'a MdObject> {
    cfg.objects.iter().find(|o| {
        o.generated_types
            .iter()
            .any(|g| g.category == "Ref" && g.type_id.to_string().eq_ignore_ascii_case(clsid))
    })
}

fn table_of(o: &MdObject) -> Option<(String, &'static str)> {
    match o.kind {
        MdKind::Catalog => Some((format!("Справочник.{}", o.name), "СправочникСсылка")),
        MdKind::Document => Some((format!("Документ.{}", o.name), "ДокументСсылка")),
        _ => None,
    }
}

fn std_field(kind: MdKind, id: &str) -> Option<&'static str> {
    match (kind, id) {
        (MdKind::Catalog, "-2") => Some("Код"),
        (MdKind::Catalog, "-3") => Some("Наименование"),
        (MdKind::Catalog, "-4") => Some("Родитель"),
        (MdKind::Catalog, "-5") => Some("Владелец"),
        (MdKind::Catalog, "-6") => Some("ЭтоГруппа"),
        (MdKind::Catalog, "-7") => Some("ПометкаУдаления"),
        (MdKind::Catalog, "-8") => Some("Ссылка"),
        (MdKind::Catalog, "-10") => Some("Предопределенный"),
        (MdKind::Document, "-2") => Some("Номер"),
        (MdKind::Document, "-3") => Some("Дата"),
        (MdKind::Document, "-4") => Some("ПометкаУдаления"),
        (MdKind::Document, "-5") => Some("Ссылка"),
        (MdKind::Document, "-7") => Some("Проведен"),
        _ => None,
    }
}

fn value_of(cfg: &Configuration, ex: &mut Execution, item: &Item) -> Result<Got, QueryError> {
    let Some(o) = ref_object(cfg, &item.clsid) else {
        return Ok(Got::NotFound);
    };
    let Some((table, word)) = table_of(o) else {
        return Err(unobserved(format!(
            "misc/trdata of a reference of {} (only a catalog or a document)",
            o.name
        )));
    };
    let r = super::call::xml_value(ex, &format!("{word}.{}", o.name), &item.object)?;
    let field = match item.part.split_once(':') {
        Some(("0", attr)) => o
            .attributes()
            .find(|a| a.id.to_string().eq_ignore_ascii_case(attr))
            .map(|a| a.name.clone()),
        Some(_) => {
            return Err(QueryError::Request(format!(
                "misc/trdata: the path {}",
                item.part
            )));
        }
        None if item.part.starts_with('-') => Some(
            std_field(o.kind, &item.part)
                .ok_or_else(|| {
                    unobserved(format!(
                        "misc/trdata of the standard attribute {} of {}",
                        item.part, o.name
                    ))
                })?
                .to_string(),
        ),
        None => {
            return Err(QueryError::Request(format!(
                "misc/trdata: the path {}",
                item.part
            )));
        }
    };
    let select = match &field {
        Some(f) => format!("Т.{f}"),
        None => "Т.Ссылка".to_string(),
    };
    let text = format!("ВЫБРАТЬ РАЗРЕШЕННЫЕ {select} КАК Поле ИЗ {table} КАК Т ГДЕ Т.Ссылка = &Р");
    let result = super::dlist::run_query(ex, &text, &[("Р".to_string(), r)])?;
    let selection = ex
        .call_method(&result, "Выбрать", &mut [], true)
        .map_err(|e| code(&e))?;
    let next = ex
        .call_method(&selection, "Следующий", &mut [], true)
        .map_err(|e| code(&e))?;
    if !matches!(next, Value::Bool(true)) {
        return Ok(Got::NotFound);
    }
    if field.is_none() {
        return Ok(Got::Unresolved);
    }
    let v = ex.get_member(&selection, "Поле").map_err(|e| code(&e))?;
    Ok(Got::Value(v))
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
    let named = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .and_then(|t| ex.get_member(&t, "ИмяТипа"))
        .map_err(|e| code(&e))?;
    let name = match named {
        Value::String(n) => n.to_string_lossy(),
        _ => String::new(),
    };
    let o = name
        .split_once('.')
        .filter(|(k, _)| matches!(*k, "CatalogRef" | "DocumentRef"))
        .and_then(|(k, n)| {
            let kind = if k == "CatalogRef" {
                MdKind::Catalog
            } else {
                MdKind::Document
            };
            cfg.objects.iter().find(|o| o.kind == kind && o.name == n)
        })
        .ok_or_else(|| {
            unobserved(format!(
                "misc/trdata of a value of the type {name} (only a primitive value or a reference to a catalog or a \
                 document)"
            ))
        })?;
    let clsid = o
        .generated_types
        .iter()
        .find(|g| g.category == "Ref")
        .map(|g| g.type_id.to_string())
        .ok_or_else(|| unobserved(format!("misc/trdata: the reference type of {name}")))?;
    let filled = ex
        .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
        .map_err(|e| code(&e))?;
    if !matches!(filled, Value::Bool(true)) {
        return Err(unobserved(format!(
            "misc/trdata of an empty reference ({name})"
        )));
    }
    let id = xml_string(ex, v)?;
    typed(out, &format!("cfg:{name}"), &id);
    let (table, _) =
        table_of(o).ok_or_else(|| unobserved(format!("misc/trdata: the table of {name}")))?;
    let text = format!("ВЫБРАТЬ Т.Ссылка ИЗ {table} КАК Т ГДЕ Т.Ссылка = &Р");
    let result = super::dlist::run_query(ex, &text, &[("Р".to_string(), v.clone())])?;
    let empty = ex
        .call_method(&result, "Пустой", &mut [], true)
        .map_err(|e| code(&e))?;
    let found = matches!(empty, Value::Bool(false));
    let pr = match ex.call_global("Строка", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    match refs.iter_mut().find(|(t, _)| *t == clsid) {
        Some((_, list)) => {
            if !list.iter().any(|(i, _, _)| *i == id) {
                list.push((id, pr, found));
            }
        }
        None => refs.push((clsid, vec![(id, pr, found)])),
    }
    Ok(())
}
