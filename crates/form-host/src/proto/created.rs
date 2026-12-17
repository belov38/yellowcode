use bsl_vm::{Arg, Execution, Value};
use form_model::Item;

use super::descr::{Descr, FieldKind};
use super::elements::DECORATION_CLICK_EVENT;
use super::query::QueryError;
use super::xml::{end, escape, leaf, open};
use std::rc::Rc;

use crate::items::{Created, ItemObject, ItemsObject};

const CREATED_CLASS: &str = "fd61cb9e-92dc-4c31-950a-c5105c637e71";

const CREATED_BASE: i32 = 10_000;
const CREATED_STEP: i32 = 4;

fn id_in(items: &[Item], name: &str) -> Option<i32> {
    for i in items {
        if i.name == name {
            return Some(i.id);
        }
        if let Some(id) = id_in(&i.children, name).or_else(|| id_in(&i.parts, name)) {
            return Some(id);
        }
    }
    None
}

fn text(ex: &mut Execution, f: &str, v: &Value) -> Result<String, QueryError> {
    match ex
        .call_global(f, &mut [Arg::Val(v.clone())])
        .map_err(|e| QueryError::Unobserved(format!("{f}: {}", crate::proto::exc_text(&e))))?
    {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Ok(String::new()),
    }
}

fn field_kind(v: &Value) -> Result<&'static str, QueryError> {
    const KINDS: [(&str, &str); 5] = [
        ("ПолеВвода", "InputField"),
        ("ПолеНадписи", "LabelField"),
        ("ПолеФлажка", "CheckBoxField"),
        ("ПолеКартинки", "PictureField"),
        ("ПолеПереключателя", "RadioButtonField"),
    ];
    KINDS
        .iter()
        .find(|(name, _)| {
            bsl_stdlib::api::system_enum_value("ВидПоляФормы", name)
                .is_some_and(|e| bsl_vm::ops::equal(&e, v))
        })
        .map(|(_, kind)| *kind)
        .ok_or_else(|| QueryError::Unobserved("a field of another kind the code added".into()))
}

fn xml_name(ex: &Execution, t: bsl_vm::TypeId) -> Result<String, QueryError> {
    Ok(match t {
        bsl_vm::TypeId::STRING => "xs:string".into(),
        bsl_vm::TypeId::NUMBER => "xs:decimal".into(),
        bsl_vm::TypeId::BOOL => "xs:boolean".into(),
        bsl_vm::TypeId::DATE => "xs:dateTime".into(),
        t if t == crate::names::type_id("СписокЗначений") => {
            "v8:ValueListType".into()
        }
        t => match ex.runtime().types().app_type(t) {
            Some(i) => format!("cfg:{}", i.name_en),
            None => {
                return Err(QueryError::Unobserved(
                    "the type of a field the code added".into(),
                ));
            }
        },
    })
}

fn tdp(out: &mut String, ex: &mut Execution, types: &Value) -> Result<(), QueryError> {
    if bsl_stdlib::type_description_of(types).is_none() {
        return Ok(());
    }
    out.push_str("<lf:tdp>");
    tdp_content(out, ex, types)?;
    out.push_str("</lf:tdp>");
    Ok(())
}

pub(crate) fn tdp_content(
    out: &mut String,
    ex: &mut Execution,
    types: &Value,
) -> Result<(), QueryError> {
    let Some(td) = bsl_stdlib::type_description_of(types) else {
        return Ok(());
    };
    let mut number = false;
    let mut string = false;
    let mut date = false;
    for &t in td.types() {
        number |= t == bsl_vm::TypeId::NUMBER;
        string |= t == bsl_vm::TypeId::STRING;
        date |= t == bsl_vm::TypeId::DATE;
        let name = xml_name(ex, t)?;
        leaf(out, "v8:Type", &[], &name);
    }
    if number {
        let n = td.number();
        let sign = match n.sign {
            bsl_stdlib::AllowedSign::Nonnegative => "Nonnegative",
            bsl_stdlib::AllowedSign::Any => "Any",
        };
        out.push_str(&format!(
            "<v8:NumberQualifiers><v8:Digits>{}</v8:Digits><v8:FractionDigits>{}</v8:FractionDigits>\
             <v8:AllowedSign>{sign}</v8:AllowedSign></v8:NumberQualifiers>",
            n.digits, n.fraction
        ));
    }
    if string {
        let s = td.string();
        let allowed = match s.allowed {
            bsl_stdlib::AllowedLength::Fixed => "Fixed",
            bsl_stdlib::AllowedLength::Variable => "Variable",
        };
        out.push_str(&format!(
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{allowed}</v8:AllowedLength>\
             </v8:StringQualifiers>",
            s.length
        ));
    }
    if date {
        let parts = match td.date().parts {
            bsl_stdlib::DateParts::Date => "Date",
            bsl_stdlib::DateParts::Time => "Time",
            bsl_stdlib::DateParts::DateTime => "DateTime",
        };
        out.push_str(&format!(
            "<v8:DateQualifiers><v8:DateFractions>{parts}</v8:DateFractions></v8:DateQualifiers>"
        ));
    }
    Ok(())
}

pub(crate) fn md_type(
    ex: &mut Execution,
    types: &Value,
) -> Result<Option<md_model::TypeDescription>, QueryError> {
    let Some(td) = bsl_stdlib::type_description_of(types) else {
        return Ok(None);
    };
    let mut out = md_model::TypeDescription::default();
    for &t in td.types() {
        let name = match xml_name(ex, t) {
            Ok(n) => n,
            Err(_) => return Ok(None),
        };
        let known = matches!(
            name.as_str(),
            "xs:string" | "xs:decimal" | "xs:boolean" | "xs:dateTime"
        ) || name
            .strip_prefix("cfg:")
            .and_then(|n| n.split_once('.'))
            .is_some_and(|(k, _)| k.ends_with("Ref"));
        let Some(xml) = md_model::XmlTypeName::from_qname(&name).filter(|_| known) else {
            return Ok(None);
        };
        out.types.push(md_model::TypeRef {
            name: xml,
            set: false,
            type_id: None,
        });
        match name.as_str() {
            "xs:decimal" => {
                let n = td.number();
                out.number = Some(md_model::NumberQualifiers {
                    digits: n.digits,
                    fraction: n.fraction,
                    nonnegative: matches!(n.sign, bsl_stdlib::AllowedSign::Nonnegative),
                });
            }
            "xs:string" => {
                let q = td.string();
                out.string = Some(md_model::StringQualifiers {
                    length: q.length,
                    fixed: matches!(q.allowed, bsl_stdlib::AllowedLength::Fixed),
                });
            }
            "xs:dateTime" => {
                out.date = Some(match td.date().parts {
                    bsl_stdlib::DateParts::Date => md_model::DateFractions::Date,
                    bsl_stdlib::DateParts::Time => md_model::DateFractions::Time,
                    bsl_stdlib::DateParts::DateTime => md_model::DateFractions::DateTime,
                });
            }
            _ => {}
        }
    }
    Ok(Some(out))
}

pub(crate) fn opening_created(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    descr: &Descr,
    added: &[crate::AddedAttribute],
    base: Option<i32>,
) -> Result<String, QueryError> {
    created_since(ex, form, items, descr, added, 0, base)
}

pub(crate) fn created_count(form: &crate::ServerForm) -> usize {
    items_of(form).map_or(0, |all| all.created().len())
}

fn items_of(form: &crate::ServerForm) -> Option<&ItemsObject> {
    form.form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
}

fn created_id(
    base: Option<i32>,
    items: &[Item],
    created: &[(Rc<ItemObject>, Created)],
    k: usize,
) -> i32 {
    let start = match base {
        Some(last) => last + 1,
        None => {
            let max_id = items.iter().map(|i| i.id).max().unwrap_or(0);
            max_id.max(0) + CREATED_BASE
        }
    };
    start + created.iter().take(k).map(|(it, _)| step(it)).sum::<i32>()
}

fn step(it: &ItemObject) -> i32 {
    if it.is_type("ГруппаФормы") || it.is_type("КнопкаФормы") {
        2
    } else if it.is_type("ДекорацияФормы") {
        3
    } else {
        CREATED_STEP
    }
}

pub(crate) fn created_id_of(
    form: &crate::ServerForm,
    items: &[Item],
    from: usize,
    name: &str,
    base: Option<i32>,
) -> Option<i32> {
    let all = items_of(form)?;
    let created = all.created();
    created
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, (it, _))| crate::names::same(it.name(), name))
        .map(|(k, _)| created_id(base, items, &created, k))
}

pub(crate) fn created_with_choice(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    base: Option<i32>,
) -> Result<Vec<i32>, QueryError> {
    let Some(all) = items_of(form) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let created = all.created();
    for (k, (it, _)) in created.iter().enumerate() {
        let Some(params @ Value::Object(_)) = it.property("ПараметрыВыбора") else {
            continue;
        };
        let n = match ex
            .call_method(&params, "Количество", &mut [], true)
            .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?
        {
            Value::Number(n) => n.to_i64().unwrap_or(0),
            _ => 0,
        };
        if n > 0 {
            out.push(created_id(base, items, &created, k));
        }
    }
    Ok(out)
}

pub(crate) fn created_pages(form: &crate::ServerForm, items: &[Item], base: Option<i32>) -> String {
    let Some(all) = items_of(form) else {
        return String::new();
    };
    let created = all.created();
    let mut out = String::new();
    for (k, (it, _)) in created.iter().enumerate() {
        if !it.is_type("ГруппаФормы")
            || it
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"))
                != Some("Pages")
        {
            continue;
        }
        let Some(Value::Object(o)) = it.property("ТекущаяСтраница") else {
            continue;
        };
        let Some(page) = o.as_any().downcast_ref::<ItemObject>() else {
            continue;
        };
        out.push_str(&format!(
            "<g id=\"{}\" cp=\"",
            created_id(base, items, &created, k)
        ));
        escape(page.name(), &mut out);
        out.push_str("\"/>");
    }
    out
}

pub(crate) fn created_layout(
    form: &crate::ServerForm,
    from: usize,
) -> Vec<(String, Option<String>, Option<String>)> {
    let Some(all) = items_of(form) else {
        return Vec::new();
    };
    all.created()
        .into_iter()
        .skip(from)
        .filter(|(it, _)| !it.is_type("ГруппаФормы") && !it.is_type("КнопкаФормы"))
        .map(|(it, c)| {
            let title = match it.property("Заголовок") {
                Some(Value::String(t)) => Some(t.to_string_lossy()).filter(|t| !t.is_empty()),
                _ => None,
            };
            (it.name().to_string(), c.parent, title)
        })
        .collect()
}

pub(crate) fn created_since(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    descr: &Descr,
    added: &[crate::AddedAttribute],
    from: usize,
    base: Option<i32>,
) -> Result<String, QueryError> {
    let Some(all) = items_of(form) else {
        return Ok(String::new());
    };
    let created = all.created();
    if created.len() <= from {
        return Ok(String::new());
    }
    let root = descr.structure("root");
    let next = root.map_or(0, |r| super::query::first_added_id(&r.fields));
    let attribute = |name: &str| -> Option<(String, Option<Value>)> {
        if let Some(k) = added.iter().position(|a| crate::names::same(&a.name, name)) {
            return Some(((next + k as i64).to_string(), Some(added[k].types.clone())));
        }
        root?.fields.iter().find_map(|f| {
            (f.name.as_deref() == Some(name) && matches!(f.ty, FieldKind::Value(_)))
                .then(|| (f.id.clone(), None))
        })
    };
    let mut out = String::new();
    let id_of = |name: &str| -> Option<i32> {
        id_in(items, name).or_else(|| {
            created
                .iter()
                .position(|(x, _)| x.name() == name)
                .map(|k| created_id(base, items, &created, k))
        })
    };
    for (k, (it, c)) in created.iter().enumerate().skip(from) {
        let id = created_id(base, items, &created, k).to_string();
        let pid = c.parent.as_deref().and_then(id_of).unwrap_or(0).to_string();
        let aid = c.before.as_deref().and_then(id_of).unwrap_or(0).to_string();
        if it.is_type("ГруппаФормы") {
            created_group(ex, &mut out, it, &id, &pid, &aid)?;
            continue;
        }
        if it.is_type("КнопкаФормы") {
            created_button(form, &mut out, it, &id, &pid, &aid)?;
            continue;
        }
        if it.is_type("ДекорацияФормы") {
            created_decoration(ex, &mut out, it, &id, &pid, &aid)?;
            continue;
        }
        created_field(ex, &mut out, it, &id, &pid, &aid, &attribute)?;
    }
    Ok(out)
}

type AttributeOf<'a> = dyn Fn(&str) -> Option<(String, Option<Value>)> + 'a;

fn choice_params_part(ex: &mut Execution, it: &ItemObject) -> Result<String, QueryError> {
    let mut out = String::new();
    if let Some(params @ Value::Object(_)) = it.property("ПараметрыВыбора") {
        let n = match ex
            .call_method(&params, "Количество", &mut [], true)
            .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?
        {
            Value::Number(n) => n.to_i64().unwrap_or(0),
            _ => 0,
        };
        if n > 0 {
            out.push_str("<lf:choiceParams>");
            for i in 0..n {
                let p = ex
                    .call_method(&params, "Получить", &mut [Arg::Val(Value::from(i))], true)
                    .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?;
                let name = match ex.get_member(&p, "Имя") {
                    Ok(Value::String(s)) => s.to_string_lossy(),
                    _ => String::new(),
                };
                let value = ex
                    .get_member(&p, "Значение")
                    .map_err(|e| QueryError::Unobserved(crate::proto::exc_text(&e)))?;
                let ty = xml_name(ex, value.type_id())?;
                let v = text(ex, "XMLСтрока", &value)?;
                out.push_str(
                    "<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\" name=\"",
                );
                escape(&name, &mut out);
                out.push_str("\"><value xsi:type=\"");
                escape(&ty, &mut out);
                out.push_str("\">");
                escape(&v, &mut out);
                out.push_str("</value></item>");
            }
            out.push_str("</lf:choiceParams>");
        }
    }
    Ok(out)
}

const INPUT_DATA: [(&str, &str); 10] = [
    ("Ширина", "width"),
    ("РастягиватьПоГоризонтали", "horStretch"),
    ("КнопкаСпискаВыбора", "choiceListBtn"),
    ("КнопкаВыбора", "choiceBtn"),
    ("КнопкаОчистки", "clearBtn"),
    ("КнопкаРегулирования", "spinBtn"),
    ("КнопкаОткрытия", "openBtn"),
    ("БыстрыйВыбор", "quickChoice"),
    ("АвтоОтметкаНезаполненного", "autoMark"),
    ("РедактированиеТекста", "textEdit"),
];

const FIELD_EVENTS: [(&str, &str, bool); 4] = [
    (
        "ПриИзменении",
        "fe115cc8-9e33-4684-a166-bd5136fe7a9f",
        false,
    ),
    ("НачалоВыбора", "1960479b-4d89-4eba-8b39-0aa802020558", true),
    (
        "НачалоВыбораИзСписка",
        "b3b65989-73ac-4db3-b6cb-398cb41a062f",
        true,
    ),
    ("Очистка", "b50dc41b-c15a-4ebe-a17f-d01e51c47de6", true),
];

fn attr_value(v: &Value) -> Option<String> {
    match v {
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        Value::Number(n) => n.to_i64().map(|n| n.to_string()),
        _ => None,
    }
}

fn events_part(events: &[(String, String)], data: bool) -> String {
    let mut out = String::new();
    for (name, guid, of_data) in FIELD_EVENTS {
        if of_data != data {
            continue;
        }
        if let Some((_, action)) = events.iter().find(|(e, _)| crate::names::same(e, name)) {
            out.push_str(&format!("<lf:event id=\"{guid}\"><lf:handlers>"));
            leaf(
                &mut out,
                "lf:handler",
                &[("handlerName", action), ("callType", "Before")],
                "",
            );
            out.push_str("</lf:handlers></lf:event>");
        }
    }
    out
}

fn val_list_part(ex: &mut Execution, list: &Value, field: &str) -> Result<String, QueryError> {
    let items = bsl_stdlib::value_list_items(list).unwrap_or_default();
    if items.is_empty() {
        return Ok(String::new());
    }
    let mut out = format!(
        "<lf:valList><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
        items.len() - 1
    );
    for (k, (v, shown, checked)) in items.iter().enumerate() {
        if !shown.is_empty() || *checked {
            return Err(QueryError::Unobserved(format!(
                "an item of the choice list of the field {field} the code added with a presentation or a mark"
            )));
        }
        let ty = xml_name(ex, v.type_id())?;
        let t = text(ex, "XMLСтрока", v)?;
        out.push_str("<v8:item><v8:value xsi:type=\"");
        escape(&ty, &mut out);
        out.push_str("\">");
        escape(&t, &mut out);
        out.push_str(&format!(
            "</v8:value><v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
        ));
    }
    out.push_str("</lf:valList>");
    Ok(out)
}

fn created_field(
    ex: &mut Execution,
    out: &mut String,
    it: &ItemObject,
    id: &str,
    pid: &str,
    aid: &str,
    attribute: &AttributeOf<'_>,
) -> Result<(), QueryError> {
    let name = it.name().to_string();
    let refuse =
        |what: &str| QueryError::Unobserved(format!("{what} of the field {name} the code added"));
    let kind = match it.property("Вид") {
        Some(v @ Value::Object(_)) => field_kind(&v)?,
        _ => "InputField",
    };
    let (data, clear) = match kind {
        "LabelField" => ("lf:textData", true),
        "CheckBoxField" => ("lf:checkData", false),
        _ => ("lf:inputData", true),
    };
    let input = data == "lf:inputData";
    let changes = it.changes();
    let changed = |p: &str| changes.iter().any(|(n, _)| n == p);
    let path = match it.property("ПутьКДанным") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let (mut prop_part, mut name_part, mut tdp_part) =
        (String::new(), String::new(), String::new());
    if !path.is_empty() {
        let Some((attr_id, types)) = attribute(&path) else {
            return Err(QueryError::Unobserved(format!(
                "a field the code added on the data {path}"
            )));
        };
        prop_part.push_str("<lf:prop>");
        leaf(&mut prop_part, "lf:id", &[], &attr_id);
        prop_part.push_str("</lf:prop>");
        leaf(&mut name_part, "lf:propName", &[], &path.to_uppercase());
        if let Some(types) = types {
            tdp(&mut tdp_part, ex, &types)?;
        }
    }
    let title = match it.property("Заголовок") {
        Some(Value::String(t)) => t.to_string_lossy(),
        _ => String::new(),
    };
    let title_location = if changed("ПоложениеЗаголовка") {
        Some(
            it.property("ПоложениеЗаголовка")
                .and_then(|v| enum_name(&v, "FormItemTitleLocation"))
                .ok_or_else(|| refuse("the title location"))?,
        )
    } else {
        None
    };
    let mut data_attrs: Vec<(&str, String)> = Vec::new();
    for (p, a) in INPUT_DATA {
        if !changed(p) {
            continue;
        }
        if !input {
            return Err(refuse(&format!("the property {p}")));
        }
        let v = it
            .property(p)
            .and_then(|v| attr_value(&v))
            .ok_or_else(|| refuse(&format!("the value of {p}")))?;
        data_attrs.push((a, v));
    }
    let events = it.actions();
    for (e, _) in &events {
        let known = FIELD_EVENTS
            .iter()
            .any(|(n, _, of_data)| crate::names::same(e, n) && (!of_data || input));
        if !known {
            return Err(refuse(&format!("the handler of {e}")));
        }
    }
    let list = if changed(crate::items::CHOICE_LIST_CHANGE) {
        match it.property("СписокВыбора") {
            Some(l) => val_list_part(ex, &l, &name)?,
            None => String::new(),
        }
    } else {
        String::new()
    };
    if !list.is_empty() && !input {
        return Err(refuse("the choice list"));
    }
    let choice = choice_params_part(ex, it)?;
    creation(out, it, CREATED_CLASS, id, pid, aid);
    open(out, "lf:elemcs", &[("type", "3"), ("id", id)], false);
    let mut attrs = vec![("org", "AddedFromContext"), ("kind", kind)];
    if let Some(l) = title_location {
        attrs.push(("titleLocation", l));
    }
    attrs.push(("clearEvents", "true"));
    open(out, "lf:field", &attrs, false);
    out.push_str(&prop_part);
    out.push_str(&name_part);
    out.push_str(&tdp_part);
    let mut title_part = String::new();
    if !title.is_empty() {
        leaf(&mut title_part, "lf:title", &[], &title);
        out.push_str(&title_part);
    }
    out.push_str(&events_part(&events, false));
    let inner = format!("{choice}{}{list}", events_part(&events, true));
    out.push_str(&format!("<{data}"));
    for (a, v) in &data_attrs {
        out.push_str(&format!(" {a}=\"{v}\""));
    }
    if clear {
        out.push_str(" clearEvents=\"true\"");
    }
    if inner.is_empty() {
        out.push_str("/>");
    } else {
        out.push_str(&format!(">{inner}</{data}>"));
    }
    end(out, "lf:field");
    end(out, "lf:elemcs");
    let empty = format!("<{data}/>");
    let again = |out: &mut String, field: &str, data_part: &str| {
        open(out, "lf:elemcs", &[("type", "3"), ("id", id)], false);
        out.push_str(field);
        out.push_str(data_part);
        out.push_str("</lf:field>");
        end(out, "lf:elemcs");
    };
    again(out, "<lf:field org=\"AddedFromContext\">", &empty);
    again(out, &format!("<lf:field kind=\"{kind}\">"), &empty);
    let mut k = 0;
    while k < changes.len() {
        let (p, v) = &changes[k];
        k += 1;
        if let Some(first) = p.strip_prefix(crate::items::ACTION_CHANGE) {
            let mut run = vec![(first.to_string(), v.clone())];
            while let Some((p2, v2)) = changes.get(k) {
                let Some(e) = p2.strip_prefix(crate::items::ACTION_CHANGE) else {
                    break;
                };
                run.push((e.to_string(), v2.clone()));
                k += 1;
            }
            let run: Vec<(String, String)> = run
                .into_iter()
                .map(|(e, v)| match v {
                    Value::String(s) => (e, s.to_string_lossy()),
                    _ => (e, String::new()),
                })
                .collect();
            let field_events = events_part(&run, false);
            let data_events = events_part(&run, true);
            let data_part = match (clear, data_events.is_empty()) {
                (true, true) => format!("<{data} clearEvents=\"true\"/>"),
                (true, false) => format!("<{data} clearEvents=\"true\">{data_events}</{data}>"),
                (false, _) => empty.clone(),
            };
            again(
                out,
                &format!("<lf:field clearEvents=\"true\">{field_events}"),
                &data_part,
            );
            continue;
        }
        match p.as_str() {
            "Вид" => {}
            "Заголовок" => {
                let t = match v {
                    Value::String(s) => s.to_string_lossy(),
                    _ => return Err(refuse("a title not a string")),
                };
                let mut part = String::new();
                leaf(&mut part, "lf:title", &[], &t);
                again(out, &format!("<lf:field>{part}"), &empty);
            }
            "ПоложениеЗаголовка" => {
                let l = enum_name(v, "FormItemTitleLocation")
                    .ok_or_else(|| refuse("the title location"))?;
                again(out, &format!("<lf:field titleLocation=\"{l}\">"), &empty);
            }
            "ПутьКДанным" => {
                for part in [&prop_part, &tdp_part, &name_part] {
                    if !part.is_empty() {
                        again(out, &format!("<lf:field>{part}"), &empty);
                    }
                }
            }
            "ПараметрыВыбора" => {
                if !choice.is_empty() {
                    again(out, "<lf:field>", &format!("<{data}>{choice}</{data}>"));
                }
            }
            p if p == crate::items::CHOICE_LIST_CHANGE => {
                if !list.is_empty() {
                    again(out, "<lf:field>", &format!("<{data}>{list}</{data}>"));
                }
            }
            p => {
                let Some((_, a)) = INPUT_DATA.iter().find(|(n, _)| *n == p) else {
                    return Err(refuse(&format!("the property {p}")));
                };
                let a_v = attr_value(v).ok_or_else(|| refuse(&format!("the value of {p}")))?;
                again(out, "<lf:field>", &format!("<{data} {a}=\"{a_v}\"/>"));
            }
        }
    }
    Ok(())
}

const GROUP_CLASS: &str = "2883b55c-ecd7-431a-9da5-46fb5127d8ee";

const BUTTON_CLASS: &str = "b7adf1e3-d997-4e79-b49c-e190276230ad";

fn enum_name(v: &Value, ty: &str) -> Option<&'static str> {
    match bsl_stdlib::api::system_enum_names(v) {
        Some((t, n)) if t == ty => Some(n),
        _ => None,
    }
}

fn creation(out: &mut String, it: &ItemObject, class: &str, id: &str, pid: &str, aid: &str) {
    open(
        out,
        "lf:elemcs",
        &[
            ("type", "0"),
            ("id", id),
            ("pid", pid),
            ("aid", aid),
            ("name", it.name()),
        ],
        false,
    );
    leaf(out, "lf:guid", &[], class);
    end(out, "lf:elemcs");
}

fn part(out: &mut String, tag: &str, id: &str, attrs: &[(&str, &str)], inner: &str) {
    open(out, "lf:elemcs", &[("type", "3"), ("id", id)], false);
    open(out, tag, attrs, inner.is_empty());
    if !inner.is_empty() {
        out.push_str(inner);
        end(out, tag);
    }
    end(out, "lf:elemcs");
}

fn common_picture_name(ex: &mut Execution, g: &str) -> Option<String> {
    let md = ex.global_property("Метаданные").ok()?;
    let pictures = ex.get_member(&md, "ОбщиеКартинки").ok()?;
    let library = ex.global_property("БиблиотекаКартинок").ok()?;
    let n = match ex
        .call_method(&pictures, "Количество", &mut [], true)
        .ok()?
    {
        Value::Number(n) => n.trunc_to_i64_saturating().max(0) as usize,
        _ => return None,
    };
    for i in 0..n {
        let p = ex
            .call_method(
                &pictures,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .ok()?;
        let Ok(Value::String(name)) = ex.get_member(&p, "Имя") else {
            continue;
        };
        let name = name.to_string_lossy();
        let Ok(pic) = ex.get_member(&library, &name) else {
            continue;
        };
        if let Ok(Value::String(t)) = ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(pic)])
            && t.to_string_lossy().contains(g)
        {
            return Some(name);
        }
    }
    None
}

pub(crate) fn library_pic_ref(ex: &mut Execution, v: &Value) -> Option<String> {
    let text = match ex
        .call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
        .ok()?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => return None,
    };
    let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let inner = flat
        .split_once("{4,1,{")
        .and_then(|(_, r)| r.split_once('}'))
        .map(|(x, _)| x)?;
    let name = match inner.split_once(',') {
        Some(("0", g)) => brace::Guid::parse(g)
            .and_then(|u| appobj::std_picture_name(u.as_bytes()))
            .or_else(|| common_picture_name(ex, g)),
        None => inner
            .parse::<i32>()
            .ok()
            .and_then(appobj::std_picture_name_by_id),
        _ => None,
    }?;
    let mut out = String::from("t=\"false\" ref=\"v8ui:");
    escape(&name, &mut out);
    out.push('"');
    Some(out)
}

fn library_pic(ex: &mut Execution, v: &Value, item: &str) -> Result<String, QueryError> {
    library_pic_ref(ex, v)
        .map(|r| format!("<lf:pic {r}/>"))
        .ok_or_else(|| {
            QueryError::Unobserved(format!("the picture of the item {item} the code added"))
        })
}

fn style_color_part(ex: &mut Execution, tag: &str, v: &Value) -> Option<String> {
    let name = style_color_name(ex, v)?;
    let mut c = format!("<{tag} xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:");
    escape(&name, &mut c);
    c.push_str(&format!("</{tag}>"));
    Some(c)
}

pub(crate) fn font_part(tag: &str, v: &Value) -> Option<String> {
    let (local, attrs, _) = bsl_stdlib::api::ui_wire_parts(v)?;
    if local != "Font" {
        return None;
    }
    let style_ns = "http://v8.1c.ru/8.1/data/ui/style";
    let mut out = format!("<{tag}");
    let mut body = String::new();
    let mut styled = false;
    for (k, a) in attrs {
        let text = match a {
            bsl_stdlib::api::WirePart::Plain(t) => t,
            bsl_stdlib::api::WirePart::Name(ns, n) if ns == style_ns => {
                styled = true;
                format!("style:{n}")
            }
            bsl_stdlib::api::WirePart::Name(..) => return None,
        };
        body.push_str(&format!(" {k}=\""));
        escape(&text, &mut body);
        body.push('"');
    }
    if styled {
        out.push_str(&format!(" xmlns:style=\"{style_ns}\""));
    }
    out.push_str(&body);
    out.push_str("/>");
    Some(out)
}

type GroupChange = (&'static str, Vec<(&'static str, String)>, String);

fn created_group(
    ex: &mut Execution,
    out: &mut String,
    it: &ItemObject,
    id: &str,
    pid: &str,
    aid: &str,
) -> Result<(), QueryError> {
    let name = it.name();
    let refuse =
        |what: &str| QueryError::Unobserved(format!("{what} of the group {name} the code added"));
    let kind = it
        .property("Вид")
        .and_then(|v| enum_name(&v, "FormGroupType"))
        .filter(|k| {
            matches!(
                *k,
                "Popup" | "ButtonGroup" | "CommandBar" | "UsualGroup" | "Pages" | "Page"
            )
        })
        .ok_or_else(|| refuse("the kind"))?;
    let mut changes: Vec<GroupChange> = Vec::new();
    let (mut title, mut pic, mut importance) = (None, None, None);
    let (mut show_title, mut grouping, mut hor_stretch) = (None, None, None);
    let (mut title_color, mut title_font): (Option<String>, Option<String>) = (None, None);
    let (mut sub_repres, mut usual_repres, mut h_spacing, mut v_spacing): (
        Option<&str>,
        Option<&str>,
        Option<&str>,
        Option<&str>,
    ) = (None, None, None, None);
    let (mut pages_repres, mut page_grouping, mut page_title): (
        Option<&str>,
        Option<&str>,
        Option<&str>,
    ) = (None, None, None);
    for (prop, v) in it.changes() {
        match prop.as_str() {
            "Вид" => changes.push(("kind", vec![("kind", kind.to_string())], String::new())),
            "Заголовок" => {
                let t = match &v {
                    Value::String(s) => s.to_string_lossy(),
                    _ => return Err(refuse("a title not a string")),
                };
                let mut inner = String::new();
                leaf(&mut inner, "lf:title", &[], &t);
                changes.push(("title", Vec::new(), inner.clone()));
                title = Some(inner);
            }
            "Картинка" if kind == "Popup" => {
                let p = library_pic(ex, &v, name)?;
                changes.push((
                    "pic",
                    Vec::new(),
                    format!("<lf:subMenuData>{p}</lf:subMenuData>"),
                ));
                pic = Some(p);
            }
            "Отображение" if kind == "Popup" => {
                let n = enum_name(&v, "ButtonRepresentation")
                    .ok_or_else(|| refuse("the representation"))?;
                changes.push((
                    "repres",
                    Vec::new(),
                    format!("<lf:subMenuData repres=\"{n}\"/>"),
                ));
                sub_repres = Some(n);
            }
            "Отображение" if kind == "UsualGroup" => {
                let n = enum_name(&v, "UsualGroupRepresentation")
                    .ok_or_else(|| refuse("the representation"))?;
                changes.push((
                    "usual",
                    Vec::new(),
                    format!("<lf:usualData repres=\"{n}\"/>"),
                ));
                usual_repres = Some(n);
            }
            "ГоризонтальныйИнтервал" if kind == "UsualGroup" => {
                let n = enum_name(&v, "FormItemSpacing").ok_or_else(|| refuse("the spacing"))?;
                changes.push((
                    "usual",
                    Vec::new(),
                    format!("<lf:usualData horizontalSpacing=\"{n}\"/>"),
                ));
                h_spacing = Some(n);
            }
            "ВертикальныйИнтервал" if kind == "UsualGroup" => {
                let n = enum_name(&v, "FormItemSpacing").ok_or_else(|| refuse("the spacing"))?;
                changes.push((
                    "usual",
                    Vec::new(),
                    format!("<lf:usualData verticalSpacing=\"{n}\"/>"),
                ));
                v_spacing = Some(n);
            }
            "ВажностьПриОтображении" if kind == "Popup" => {
                let n =
                    enum_name(&v, "DisplayImportance").ok_or_else(|| refuse("the importance"))?;
                changes.push((
                    "importance",
                    vec![("displayImportance", n.to_string())],
                    String::new(),
                ));
                importance = Some(n);
            }
            "ОтображатьЗаголовок" if kind == "UsualGroup" => {
                let b = matches!(v, Value::Bool(true));
                let a = if b { "true" } else { "false" };
                changes.push((
                    "usual",
                    Vec::new(),
                    format!("<lf:usualData showTitle=\"{a}\"/>"),
                ));
                show_title = Some(a);
            }
            "Группировка" if kind == "UsualGroup" => {
                let n =
                    enum_name(&v, "ChildFormItemsGroup").ok_or_else(|| refuse("the grouping"))?;
                changes.push((
                    "usual",
                    Vec::new(),
                    format!("<lf:usualData grouping=\"{n}\"/>"),
                ));
                grouping = Some(n);
            }
            "ЦветТекстаЗаголовка" if kind == "UsualGroup" => {
                let c = style_color_part(ex, "lf:titleTxtClr", &v).ok_or_else(|| {
                    refuse("a color of its title not of the style of the configuration")
                })?;
                changes.push(("titleColor", Vec::new(), c.clone()));
                title_color = Some(c);
            }
            "ШрифтЗаголовка" if kind == "UsualGroup" => {
                let f =
                    font_part("lf:titleFnt", &v).ok_or_else(|| refuse("the font of its title"))?;
                changes.push(("titleFont", Vec::new(), f.clone()));
                title_font = Some(f);
            }
            "РастягиватьПоГоризонтали" if kind == "UsualGroup" => {
                let a = match v {
                    Value::Bool(true) => "true",
                    Value::Bool(false) => "false",
                    _ => return Err(refuse("a stretch not a boolean")),
                };
                changes.push((
                    "stretch",
                    vec![("horStretch", a.to_string())],
                    String::new(),
                ));
                hor_stretch = Some(a);
            }
            "ТекущаяСтраница" if kind == "Pages" => {}
            "ОтображениеСтраниц" if kind == "Pages" => {
                let n = enum_name(&v, "FormPagesRepresentation")
                    .ok_or_else(|| refuse("the representation of the pages"))?;
                changes.push((
                    "pages",
                    Vec::new(),
                    format!("<lf:pagesData repres=\"{n}\"/>"),
                ));
                pages_repres = Some(n);
            }
            "Группировка" if kind == "Page" => {
                let n =
                    enum_name(&v, "ChildFormItemsGroup").ok_or_else(|| refuse("the grouping"))?;
                changes.push((
                    "page",
                    Vec::new(),
                    format!("<lf:pageData grouping=\"{n}\"/>"),
                ));
                page_grouping = Some(n);
            }
            "ОтображатьЗаголовок" if kind == "Page" => {
                let a = if matches!(v, Value::Bool(true)) {
                    "true"
                } else {
                    "false"
                };
                changes.push((
                    "page",
                    Vec::new(),
                    format!("<lf:pageData showTitle=\"{a}\"/>"),
                ));
                page_title = Some(a);
            }
            other => return Err(refuse(&format!("the property {other}"))),
        }
    }
    creation(out, it, GROUP_CLASS, id, pid, aid);
    let mut attrs = vec![("org", "AddedFromContext"), ("kind", kind)];
    if let Some(a) = hor_stretch {
        attrs.push(("horStretch", a));
    }
    if let Some(n) = importance {
        attrs.push(("displayImportance", n));
    }
    let mut inner = String::new();
    for p in [&title_color, &title_font].into_iter().flatten() {
        inner.push_str(p);
    }
    if let Some(t) = &title {
        inner.push_str(t);
    }
    if pic.is_some() || sub_repres.is_some() {
        inner.push_str("<lf:subMenuData");
        if let Some(r) = sub_repres {
            inner.push_str(&format!(" repres=\"{r}\""));
        }
        match &pic {
            Some(p) => inner.push_str(&format!(">{p}</lf:subMenuData>")),
            None => inner.push_str("/>"),
        }
    }
    let usual: Vec<(&str, &str)> = [
        ("repres", usual_repres),
        ("showTitle", show_title),
        ("grouping", grouping),
        ("horizontalSpacing", h_spacing),
        ("verticalSpacing", v_spacing),
    ]
    .into_iter()
    .filter_map(|(a, v)| v.map(|v| (a, v)))
    .collect();
    if !usual.is_empty() {
        inner.push_str("<lf:usualData");
        for (a, v) in usual {
            inner.push_str(&format!(" {a}=\"{v}\""));
        }
        inner.push_str("/>");
    }
    if kind == "Pages" {
        inner.push_str("<lf:pagesData");
        if let Some(r) = pages_repres {
            inner.push_str(&format!(" repres=\"{r}\""));
        }
        inner.push_str(" clearEvents=\"true\"/>");
    }
    if kind == "Page" && (page_grouping.is_some() || page_title.is_some()) {
        inner.push_str("<lf:pageData");
        if let Some(g) = page_grouping {
            inner.push_str(&format!(" grouping=\"{g}\""));
        }
        if let Some(t) = page_title {
            inner.push_str(&format!(" showTitle=\"{t}\""));
        }
        inner.push_str("/>");
    }
    part(out, "lf:group", id, &attrs, &inner);
    part(out, "lf:group", id, &[("kind", kind)], "");
    part(out, "lf:group", id, &[("org", "AddedFromContext")], "");
    for (_, a, inner) in &changes {
        let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
        part(out, "lf:group", id, &a, inner);
    }
    Ok(())
}

fn created_button(
    form: &crate::ServerForm,
    out: &mut String,
    it: &ItemObject,
    id: &str,
    pid: &str,
    aid: &str,
) -> Result<(), QueryError> {
    let name = it.name();
    let refuse =
        |what: &str| QueryError::Unobserved(format!("{what} of the button {name} the code added"));
    let command = match it.property("ИмяКоманды") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    if command.is_empty() {
        return Ok(());
    }
    let commands = form.form.property("Команды");
    let n = commands
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
        .and_then(|c| c.number_of(&command))
        .ok_or_else(|| refuse(&format!("the command {command}")))?;
    let command_id = format!("{n}:{}", super::elements::COMMAND_CLASS);
    let kind = it
        .property("Вид")
        .and_then(|v| enum_name(&v, "FormButtonType"))
        .filter(|k| matches!(*k, "UsualButton" | "CommandBarButton"))
        .ok_or_else(|| refuse("the kind"))?;
    let location = it
        .property("ПоложениеВКоманднойПанели")
        .and_then(|v| enum_name(&v, "ButtonLocationInCommandBar"))
        .ok_or_else(|| refuse("the location"))?;
    let mut changes: Vec<(Vec<(&'static str, String)>, String)> = Vec::new();
    for (prop, _) in it.changes() {
        match prop.as_str() {
            "Вид" => changes.push((vec![("kind", kind.to_string())], String::new())),
            "ИмяКоманды" => {
                let mut inner = String::new();
                leaf(&mut inner, "lf:command", &[], &command_id);
                changes.push((Vec::new(), inner));
            }
            "ПоложениеВКоманднойПанели" | "ТолькоВоВсехДействиях" => {
                changes.push((
                    vec![("locationInCommandBar", location.to_string())],
                    String::new(),
                ))
            }
            other => return Err(refuse(&format!("the property {other}"))),
        }
    }
    creation(out, it, BUTTON_CLASS, id, pid, aid);
    let mut attrs = vec![("org", "AddedFromContext"), ("kind", kind)];
    if location != "Auto" {
        attrs.push(("locationInCommandBar", location));
    }
    let mut inner = String::new();
    leaf(&mut inner, "lf:command", &[], &command_id);
    inner.push_str("<lf:commandParam xsi:nil=\"true\"/>");
    part(out, "lf:button", id, &attrs, &inner);
    part(out, "lf:button", id, &[("org", "AddedFromContext")], "");
    for (a, inner) in &changes {
        let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
        part(out, "lf:button", id, &a, inner);
    }
    Ok(())
}

pub(crate) fn added_commands(
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<String, QueryError> {
    let commands = form.form.property("Команды");
    let Some(commands) = commands
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>())
    else {
        return Ok(String::new());
    };
    let mut out = String::new();
    for (n, c) in commands.added_numbered() {
        let name = c.name();
        let refuse = |what: &str| {
            QueryError::Unobserved(format!("{what} of the command {name} the code added"))
        };
        let action = match c.prop("Действие") {
            Some(Value::String(s)) if !s.is_empty() => s.to_string_lossy(),
            _ => return Err(refuse("no action")),
        };
        let id = format!("{n}:{}", super::elements::COMMAND_CLASS);
        let mut attrs: Vec<(&str, String)> = vec![("id", id), ("name", name.to_string())];
        if matches!(c.prop("ИзменяетСохраняемыеДанные"), Some(Value::Bool(true)))
        {
            attrs.push(("modifiesData", "true".to_string()));
        }
        let usage = |prop: &str, ty: &str| -> Result<Option<String>, QueryError> {
            match c.prop(prop).and_then(|v| enum_name(&v, ty)) {
                Some("Auto") => Ok(None),
                Some(u @ ("Use" | "DontUse")) => Ok(Some(u.to_string())),
                _ => Err(refuse(prop)),
            }
        };
        if let Some(u) = usage("ИспользованиеТекущейСтроки", "CurrentRowUse")?
        {
            attrs.push(("currentRowUse", u));
        }
        match c.prop("ИспользуемаяТаблица") {
            None | Some(Value::Undefined) => {}
            Some(Value::Object(o)) => {
                let table = o
                    .as_any()
                    .downcast_ref::<ItemObject>()
                    .and_then(|t| id_in(items, t.name()))
                    .ok_or_else(|| refuse("the table"))?;
                attrs.push(("associatedTableElementId", table.to_string()));
            }
            Some(_) => return Err(refuse("the table")),
        }
        if let Some(u) = usage("ИспользованиеВыделенныхСтрок", "SelectedRowsUse")?
        {
            attrs.push(("selectedRowsUse", u));
        }
        let a: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        open(&mut out, "command", &a, false);
        out.push_str("<lf:handlers>");
        leaf(
            &mut out,
            "lf:handler",
            &[("handlerName", &action), ("callType", "Before")],
            "",
        );
        out.push_str("</lf:handlers>");
        end(&mut out, "command");
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn created_bar_layout(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    auto_bar: Option<&str>,
    layout: &str,
    from: usize,
    body: bool,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Result<(String, String, String), QueryError> {
    let Some(all) = items_of(form) else {
        return Ok(Default::default());
    };
    let mut picmnf = String::new();
    let created = all.created();
    let commands = form.form.property("Команды");
    let commands = commands
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>());
    let root_of = |c: &Created| -> (Option<String>, bool) {
        let mut parent = c.parent.clone();
        let mut direct = true;
        while let Some(p) = parent.clone() {
            match created.iter().find(|(x, _)| x.name() == p) {
                Some((_, pc)) => {
                    parent = pc.parent.clone();
                    direct = false;
                }
                None => return (Some(p), direct),
            }
        }
        (None, direct)
    };
    let laid_out = |name: &str| layout.contains(&format!("name=\"{name}\""));
    let order: Vec<String> = auto_bar
        .and_then(|b| all.by_name(b))
        .map(|b| b.child_names())
        .unwrap_or_default();
    let mut parts: Vec<(usize, String, String)> = Vec::new();
    for (it, c) in created.iter().skip(from) {
        let (mut pre, mut post) = (String::new(), String::new());
        let group = it.is_type("ГруппаФормы");
        let button = it.is_type("КнопкаФормы");
        if it.is_type("ДекорацияФормы") || (!group && !button) {
            if body || !it.is_type("ДекорацияФормы") {
                continue;
            }
            return Err(QueryError::Unobserved(format!(
                "the layout of the item {} the code added by a call",
                it.name()
            )));
        }
        let command = match it.property("ИмяКоманды") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        if button && command.is_empty() {
            continue;
        }
        let name = it.name();
        let refuse = |what: &str| {
            QueryError::Unobserved(format!(
                "the layout of the item {name} the code added {what}"
            ))
        };
        let (root, direct) = root_of(c);
        let in_table_bar = root.as_deref().is_some_and(|r| {
            fn find<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
                items.iter().find_map(|i| {
                    if i.name == name {
                        Some(i)
                    } else {
                        find(&i.children, name).or_else(|| find(&i.parts, name))
                    }
                })
            }
            find(items, r).is_some_and(|i| i.kind == form_model::ItemKind::AutoCommandBar)
        });
        let in_form_bar = root.is_some() && root.as_deref() == auto_bar;
        if in_table_bar && !in_form_bar {
            if laid_out(root.as_deref().unwrap_or("")) {
                return Err(refuse("in a command bar of a table that is laid out"));
            }
            continue;
        }
        let in_submenu = |n: &str| {
            fn find<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
                items.iter().find_map(|i| {
                    if i.name == name {
                        Some(i)
                    } else {
                        find(&i.children, name).or_else(|| find(&i.parts, name))
                    }
                })
            }
            find(items, n).is_some_and(|i| i.kind == form_model::ItemKind::Popup)
        };
        if button
            && let Some(p) = c.parent.as_deref()
            && let Some((_, pc)) = created.iter().find(|(x, _)| x.name() == p)
            && pc.parent.as_deref().is_some_and(in_submenu)
        {
            continue;
        }
        if group && direct && root.as_deref().is_some_and(in_submenu) {
            if !body {
                return Err(refuse("(a group in a submenu by a call)"));
            }
            if it
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"))
                != Some("ButtonGroup")
            {
                return Err(refuse("(a group in a submenu of another kind)"));
            }
            let submenu = root.as_deref().unwrap_or_default();
            let mut sm = String::new();
            escape(submenu, &mut sm);
            let mut g = String::new();
            escape(name, &mut g);
            let sep = |side: &str| {
                format!(
                    "<hlfl:item name=\"{g}#{side}Sep\" create=\"true\"><hlfl:parent>{sm}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{g}\"/></hlfl:elem></hlfl:item>"
                )
            };
            pre.push_str(&sep("begin"));
            for (b, bc) in created.iter() {
                if bc.parent.as_deref() != Some(name) {
                    continue;
                }
                let bname = b.name();
                let refuse = |what: &str| {
                    QueryError::Unobserved(format!(
                        "the layout of the button {bname} the code added in a submenu {what}"
                    ))
                };
                if !b.is_type("КнопкаФормы") {
                    return Err(refuse("(not a button)"));
                }
                let command = match b.property("ИмяКоманды") {
                    Some(Value::String(s)) => s.to_string_lossy(),
                    _ => return Err(refuse("(without a command)")),
                };
                let Some(cmd) = commands.and_then(|cs| cs.command(&command)) else {
                    return Err(refuse("(its command)"));
                };
                let repres = cmd
                    .prop("Отображение")
                    .and_then(|v| enum_name(&v, "ButtonRepresentation"));
                if !matches!(repres, None | Some("Auto")) {
                    return Err(refuse("(the representation of its command)"));
                }
                let title = match cmd.prop("Заголовок") {
                    Some(Value::String(s)) if !s.to_string_lossy().is_empty() => {
                        s.to_string_lossy()
                    }
                    _ => command.clone(),
                };
                let location = b
                    .property("ПоложениеВКоманднойПанели")
                    .and_then(|v| enum_name(&v, "ButtonLocationInCommandBar"))
                    .ok_or_else(|| refuse("(its location)"))?;
                let attrs = match location {
                    "Auto" => String::new(),
                    "InAdditionalSubmenu" => {
                        " important=\"false\" locationInCommandBar=\"InAdditionalSubmenu\""
                            .to_string()
                    }
                    l => format!(" locationInCommandBar=\"{l}\""),
                };
                let pic = match cmd.prop("Картинка") {
                    Some(v)
                        if bsl_stdlib::picture_bytes(&v).is_none_or(|(data, _)| data.is_some()) =>
                    {
                        let r = library_pic_ref(ex, &v)
                            .ok_or_else(|| refuse("(the picture of its command)"))?;
                        let pname = r
                            .split("ref=\"v8ui:")
                            .nth(1)
                            .and_then(|s| s.split('"').next())
                            .unwrap_or_default()
                            .to_string();
                        let variants = pictures.get(&pname).ok_or_else(|| {
                            refuse("(the manifest of the picture of its command)")
                        })?;
                        let head = format!("<manifest><pic {r}/>");
                        if !picmnf.contains(&head) {
                            picmnf.push_str(&format!(
                                "{head}<extended>false</extended>{variants}</manifest>"
                            ));
                        }
                        format!("<hlfl:pic {r}/>")
                    }
                    _ => String::new(),
                };
                let mut bn = String::new();
                escape(bname, &mut bn);
                pre.push_str(&format!(
                    "<hlfl:item name=\"{bn}\" create=\"true\"><hlfl:parent>{sm}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\"{attrs}>{pic}<hlfl:e formItem=\"{bn}\"><hlfl:title>"
                ));
                escape(&title, &mut pre);
                pre.push_str("</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
                if let Some(Value::String(tip)) = cmd.prop("Подсказка") {
                    let tip = tip.to_string_lossy();
                    if !tip.is_empty() {
                        post.push_str(&format!(
                            "<hlfl:item name=\"{bn}\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:tooltip>"
                        ));
                        escape(&tip, &mut post);
                        post.push_str("</hlfl:tooltip></hlfl:elem></hlfl:item>");
                    }
                }
            }
            pre.push_str(&sep("end"));
            parts.push((usize::MAX, pre, post));
            continue;
        }
        if group {
            let has_items = created
                .iter()
                .any(|(_, x)| x.parent.as_deref() == Some(name));
            if !has_items && !in_form_bar {
                continue;
            }
            if !in_form_bar && !in_table_bar && body {
                continue;
            }
            return Err(refuse(
                "(a group with items or in the command bar of the form)",
            ));
        }
        if !(in_form_bar && direct) {
            return Err(refuse("(a button not in a command bar)"));
        }
        let kind = it
            .property("Вид")
            .and_then(|v| enum_name(&v, "FormButtonType"));
        let location = it
            .property("ПоложениеВКоманднойПанели")
            .and_then(|v| enum_name(&v, "ButtonLocationInCommandBar"));
        if kind != Some("UsualButton") || location != Some("Auto") {
            return Err(refuse("(a kind or a location of the button)"));
        }
        if !laid_out("ФормаВерхняяКоманднаяПанель") {
            return Err(refuse("(the command bar of the form not laid out)"));
        }
        let Some(cmd) = commands.and_then(|cs| cs.command(&command)) else {
            return Err(refuse("(its command)"));
        };
        let text = |p: &str| match cmd.prop(p) {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let title = Some(text("Заголовок"))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| command.clone());
        let repres = cmd
            .prop("Отображение")
            .and_then(|v| enum_name(&v, "ButtonRepresentation"));
        if !matches!(repres, None | Some("Auto" | "Text")) {
            return Err(refuse("(the representation of its command)"));
        }
        let pictured = cmd
            .prop("Картинка")
            .is_some_and(|v| bsl_stdlib::picture_bytes(&v).is_none_or(|(data, _)| data.is_some()));
        if pictured {
            return Err(refuse("(the picture of its command)"));
        }
        let mut n = String::new();
        escape(name, &mut n);
        pre.push_str(&format!(
            "<hlfl:item name=\"{n}\" create=\"true\"><hlfl:parent>ФормаВерхняяКоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBar\" right=\"true\">\
<hlfl:e formItem=\"{n}\"><hlfl:title>"
        ));
        escape(&title, &mut pre);
        pre.push_str("</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
        let tip = text("Подсказка");
        if !tip.is_empty() {
            post.push_str(&format!(
                "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:tooltip>"
            ));
            escape(&tip, &mut post);
            post.push_str("</hlfl:tooltip></hlfl:elem></hlfl:item>");
        }
        let at = order.iter().position(|x| x == name).unwrap_or(usize::MAX);
        parts.push((at, pre, post));
    }
    parts.sort_by_key(|(at, _, _)| *at);
    let pre = parts.iter().map(|(_, p, _)| p.as_str()).collect();
    let post = parts.iter().map(|(_, _, q)| q.as_str()).collect();
    Ok((pre, post, picmnf))
}

const DECORATION_CLASS: &str = "291020d4-f904-41fe-8b69-24c27060ac6e";

pub(crate) fn style_color_name(ex: &mut Execution, v: &Value) -> Option<String> {
    let md = ex.global_property("Метаданные").ok()?;
    let items = ex.get_member(&md, "ЭлементыСтиля").ok()?;
    let types = ex.runtime().types();
    let t = types
        .by_name("ЦветаСтиля")
        .and_then(|t| types.catalog_type(t))?;
    let colors = ex.system_enum(t).ok()?;
    let n = match ex.call_method(&items, "Количество", &mut [], true).ok()? {
        Value::Number(n) => n.trunc_to_i64_saturating().max(0) as usize,
        _ => return None,
    };
    for i in 0..n {
        let item = ex
            .call_method(
                &items,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .ok()?;
        let Ok(Value::String(name)) = ex.get_member(&item, "Имя") else {
            continue;
        };
        let name = name.to_string_lossy();
        if let Ok(c) = ex.get_member(&colors, &name)
            && bsl_vm::ops::equal(&c, v)
        {
            return Some(name);
        }
    }
    None
}

fn created_decoration(
    ex: &mut Execution,
    out: &mut String,
    it: &ItemObject,
    id: &str,
    pid: &str,
    aid: &str,
) -> Result<(), QueryError> {
    let name = it.name();
    let refuse = |what: &str| {
        QueryError::Unobserved(format!("{what} of the decoration {name} the code added"))
    };
    let kind = it
        .property("Вид")
        .and_then(|v| enum_name(&v, "FormDecorationType"))
        .unwrap_or("Label");
    if kind != "Label" {
        return Err(refuse("the kind"));
    }
    let title = match it.property("Заголовок") {
        Some(Value::String(t)) if !t.is_empty() => t.to_string_lossy(),
        _ => return Err(refuse("the title")),
    };
    let mut title_part = String::from("<lf:title><lf:str>");
    escape(&title, &mut title_part);
    title_part.push_str("</lf:str></lf:title>");
    let flag = |v: &Value, what: &str| match v {
        Value::Bool(true) => Ok("true".to_string()),
        Value::Bool(false) => Ok("false".to_string()),
        _ => Err(refuse(what)),
    };
    let click = |action: &str| {
        let mut h = format!("<lf:event id=\"{DECORATION_CLICK_EVENT}\"><lf:handlers>");
        leaf(
            &mut h,
            "lf:handler",
            &[("handlerName", action), ("callType", "Before")],
            "",
        );
        h.push_str("</lf:handlers></lf:event>");
        h
    };
    type Change = (
        Vec<(&'static str, String)>,
        String,
        Vec<(&'static str, String)>,
        String,
        String,
    );
    let mut changes: Vec<Change> = Vec::new();
    let (mut height, mut hor, mut ver, mut hyper, mut color, mut handler) =
        (None, None, None, None, None, None);
    let mut tooltip: Option<String> = None;
    for (prop, v) in it.changes() {
        match prop.as_str() {
            "Вид" => {}
            "Заголовок" if matches!(v, Value::String(_)) => {
                changes.push((
                    Vec::new(),
                    String::new(),
                    Vec::new(),
                    String::new(),
                    String::new(),
                ));
            }
            "Гиперссылка" => {
                let a = flag(&v, "a link not a boolean")?;
                hyper = Some(a.clone());
                changes.push((
                    Vec::new(),
                    String::new(),
                    vec![("hyper", a)],
                    String::new(),
                    String::new(),
                ));
            }
            "Высота" => {
                let h = match &v {
                    Value::Number(n) if n.to_i64().is_some_and(|h| h >= 0) => {
                        n.to_i64().unwrap_or(0).to_string()
                    }
                    _ => return Err(refuse("a height not a whole number")),
                };
                height = Some(h.clone());
                changes.push((
                    vec![("height", h)],
                    String::new(),
                    Vec::new(),
                    String::new(),
                    String::new(),
                ));
            }
            "РастягиватьПоГоризонтали" => {
                let a = flag(&v, "a stretch not a boolean")?;
                hor = Some(a.clone());
                changes.push((
                    vec![("horStretch", a)],
                    String::new(),
                    Vec::new(),
                    String::new(),
                    String::new(),
                ));
            }
            "РастягиватьПоВертикали" => {
                let a = flag(&v, "a stretch not a boolean")?;
                ver = Some(a.clone());
                changes.push((
                    vec![("verStretch", a)],
                    String::new(),
                    Vec::new(),
                    String::new(),
                    String::new(),
                ));
            }
            "ЦветТекста" => {
                let style = style_color_name(ex, &v).ok_or_else(|| {
                    refuse("a color of its text not of the style of the configuration")
                })?;
                let mut c = String::from(
                    "<lf:txtClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:",
                );
                escape(&style, &mut c);
                c.push_str("</lf:txtClr>");
                color = Some(c.clone());
                changes.push((Vec::new(), c, Vec::new(), String::new(), String::new()));
            }
            "Подсказка" => {
                let t = match &v {
                    Value::String(t) => t.to_string_lossy(),
                    _ => return Err(refuse("a tooltip not a string")),
                };
                let mut p = String::from("<lf:tooltip>");
                escape(&t, &mut p);
                p.push_str("</lf:tooltip>");
                tooltip = Some(p.clone());
                changes.push((Vec::new(), String::new(), Vec::new(), String::new(), p));
            }
            p if p.strip_prefix(crate::items::ACTION_CHANGE) == Some("Нажатие") => {
                let action = match &v {
                    Value::String(a) => a.to_string_lossy(),
                    _ => return Err(refuse("the handler of Нажатие")),
                };
                handler = Some(click(&action));
                changes.push((
                    Vec::new(),
                    String::new(),
                    vec![("clearEvents", "true".to_string())],
                    click(&action),
                    String::new(),
                ));
            }
            other => {
                let what = match other.strip_prefix(crate::items::ACTION_CHANGE) {
                    Some(e) => format!("the handler of {e}"),
                    None => format!("the property {other}"),
                };
                return Err(refuse(&what));
            }
        }
    }
    let text_data = |attrs: &[(&str, String)], inner: &str| {
        let mut t = String::from("<lf:textData");
        for (k, v) in attrs {
            t.push_str(&format!(" {k}=\"{v}\""));
        }
        if inner.is_empty() {
            t.push_str("/>");
        } else {
            t.push_str(&format!(">{inner}</lf:textData>"));
        }
        t
    };
    creation(out, it, DECORATION_CLASS, id, pid, aid);
    let mut whole: Vec<(&str, &str)> = vec![("org", "AddedFromContext"), ("kind", "Label")];
    for (k, v) in [
        ("height", &height),
        ("horStretch", &hor),
        ("verStretch", &ver),
    ] {
        if let Some(v) = v {
            whole.push((k, v.as_str()));
        }
    }
    let mut whole_text: Vec<(&str, String)> = Vec::new();
    if let Some(h) = &hyper {
        whole_text.push(("hyper", h.clone()));
    }
    whole_text.push(("clearEvents", "true".to_string()));
    part(
        out,
        "lf:decoration",
        id,
        &whole,
        &format!(
            "{}{title_part}{}{}",
            color.as_deref().unwrap_or(""),
            tooltip.as_deref().unwrap_or(""),
            text_data(&whole_text, handler.as_deref().unwrap_or(""))
        ),
    );
    part(
        out,
        "lf:decoration",
        id,
        &[("org", "AddedFromContext")],
        &format!("{title_part}<lf:textData/>"),
    );
    for (attrs, c, data_attrs, data, after) in &changes {
        let a: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
        part(
            out,
            "lf:decoration",
            id,
            &a,
            &format!("{c}{title_part}{after}{}", text_data(data_attrs, data)),
        );
    }
    Ok(())
}
