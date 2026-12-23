use bsl_vm::{Arg, Execution, Value};
use form_model::{Item, ItemKind};

use super::descr::Descr;
use super::elements::DECORATION_CLICK_EVENT;
use super::query::QueryError;
use super::xml::{end, escape, escape_text, leaf, open};
use std::rc::Rc;

use crate::items::{Created, ItemObject, ItemsObject};

const CREATED_CLASS: &str = "fd61cb9e-92dc-4c31-950a-c5105c637e71";

const CREATED_BASE: i32 = 10_000;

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

pub(crate) fn text(ex: &mut Execution, f: &str, v: &Value) -> Result<String, QueryError> {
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
        t if t == crate::names::type_id("СтандартныйПериод") => {
            "v8:StandardPeriod".into()
        }
        t if t == crate::names::type_id("УникальныйИдентификатор") => {
            "v8:UUID".into()
        }
        t if t == crate::names::type_id("ОписаниеТипов") => {
            "v8:TypeDescription".into()
        }
        t if t == crate::names::type_id("ТаблицаЗначений") => {
            "uo:FormDataCollection".into()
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
    created_start(base, items) + created.get(k).map_or(0, |(_, c)| c.offset)
}

fn created_start(base: Option<i32>, items: &[Item]) -> i32 {
    match base {
        Some(last) => last + 1,
        None => {
            let max_id = items.iter().map(|i| i.id).max().unwrap_or(0);
            max_id.max(0) + CREATED_BASE
        }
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

pub(crate) type MadeItem = (Rc<ItemObject>, i32, ItemKind);

pub(crate) fn made_items(
    form: &crate::ServerForm,
    items: &[Item],
    base: Option<i32>,
) -> Vec<MadeItem> {
    let Some(all) = items_of(form) else {
        return Vec::new();
    };
    let created = all.created();
    created
        .iter()
        .enumerate()
        .filter_map(|(k, (it, _))| {
            let of = |ty: &'static str| it.property("Вид").and_then(|v| enum_name(&v, ty));
            let kind = if it.is_type("ГруппаФормы") {
                match of("FormGroupType")? {
                    "UsualGroup" => ItemKind::UsualGroup,
                    "Popup" => ItemKind::Popup,
                    "ButtonGroup" => ItemKind::ButtonGroup,
                    "CommandBar" => ItemKind::CommandBar,
                    "Pages" => ItemKind::Pages,
                    "Page" => ItemKind::Page,
                    _ => return None,
                }
            } else if it.is_type("КнопкаФормы") {
                ItemKind::Button
            } else if it.is_type("ДекорацияФормы") {
                match of("FormDecorationType") {
                    Some("Picture") => return None,
                    _ => ItemKind::LabelDecoration,
                }
            } else if it.is_type("ТаблицаФормы") {
                ItemKind::Table
            } else {
                match it.property("Вид").and_then(|v| field_kind(&v).ok())? {
                    "InputField" => ItemKind::InputField,
                    "LabelField" => ItemKind::LabelField,
                    "CheckBoxField" => ItemKind::CheckBoxField,
                    "PictureField" => ItemKind::PictureField,
                    _ => return None,
                }
            };
            Some((it.clone(), created_id(base, items, &created, k), kind))
        })
        .collect()
}

pub(crate) fn created_name_of(
    form: &crate::ServerForm,
    items: &[Item],
    id: i32,
    base: Option<i32>,
) -> Option<String> {
    let created = items_of(form)?.created();
    (0..created.len())
        .find(|k| created_id(base, items, &created, *k) == id)
        .and_then(|k| created.get(k).map(|(it, _)| it.name().to_string()))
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
    created_entries(ex, form, items, descr, added, Entries::Since(from), base)
}

pub(crate) fn logged(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    descr: &Descr,
    added: &[crate::AddedAttribute],
    base: Option<i32>,
) -> Result<String, QueryError> {
    created_entries(ex, form, items, descr, added, Entries::Log, base)
}

pub(crate) fn alive(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    descr: &Descr,
    added: &[crate::AddedAttribute],
    base: Option<i32>,
) -> Result<String, QueryError> {
    created_entries(ex, form, items, descr, added, Entries::Alive, base)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Entries {
    Since(usize),
    Log,
    Alive,
}

fn created_entries(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
    descr: &Descr,
    added: &[crate::AddedAttribute],
    entries: Entries,
    base: Option<i32>,
) -> Result<String, QueryError> {
    let Some(all) = items_of(form) else {
        return Ok(String::new());
    };
    let created = all.created();
    let (from, use_log) = match entries {
        Entries::Since(from) => (from, from == 0 && all.has_moves()),
        Entries::Log => (0, true),
        Entries::Alive => (0, false),
    };
    if created.len() <= from && !use_log {
        return Ok(String::new());
    }
    let root = descr.structure("root");
    let next = root.map_or(0, |r| super::query::first_added_id(&r.fields));
    let code_columns = form.form.attribute_changes().columns.clone();
    let attribute = |name: &str| -> Option<(String, Option<Value>, bool)> {
        if let Some((head, col)) = name.split_once('.')
            && let Some(c) = code_columns
                .iter()
                .find(|c| crate::names::same(&c.path, head) && crate::names::same(&c.name, col))
        {
            let table = added
                .iter()
                .position(|a| crate::names::same(&a.name, head))
                .map(|k| (next + k as i64).to_string())
                .or_else(|| {
                    root?.fields.iter().find_map(|f| {
                        f.name
                            .as_deref()
                            .is_some_and(|n| crate::names::same(n, head))
                            .then(|| f.id.clone())
                    })
                })?;
            let column = descr
                .structure(&format!("root.{}.item", c.path))?
                .fields
                .iter()
                .find(|f| {
                    f.name
                        .as_deref()
                        .is_some_and(|n| crate::names::same(n, col))
                })?
                .id
                .clone();
            return Some((format!("{table} {column}"), Some(c.types.clone()), true));
        }
        if let Some(k) = added.iter().position(|a| crate::names::same(&a.name, name)) {
            return Some((
                (next + k as i64).to_string(),
                Some(added[k].types.clone()),
                true,
            ));
        }
        root?.fields.iter().find_map(|f| {
            f.name
                .as_deref()
                .is_some_and(|n| crate::names::same(n, name))
                .then(|| {
                    (
                        f.id.clone(),
                        None,
                        matches!(f.ty, super::descr::FieldKind::Value(_)),
                    )
                })
        })
    };
    let mut out = String::new();
    let id_of = |name: &str| -> Option<i32> {
        id_in(items, name).or_else(|| {
            created
                .iter()
                .position(|(x, _)| crate::names::same(x.name(), name))
                .map(|k| created_id(base, items, &created, k))
                .or_else(|| {
                    let stem = name.strip_suffix("КонтекстноеМеню")?;
                    created
                        .iter()
                        .position(|(x, _)| crate::names::same(x.name(), stem))
                        .map(|k| created_id(base, items, &created, k) + 1)
                })
        })
    };
    let emit_created_at = |out: &mut String,
                           ex: &mut Execution,
                           k: usize,
                           it: &ItemObject,
                           c: &Created|
     -> Result<(), QueryError> {
        let id = created_id(base, items, &created, k).to_string();
        let pid = c.parent.as_deref().and_then(id_of).unwrap_or(0).to_string();
        let aid = c.before.as_deref().and_then(id_of).unwrap_or(0).to_string();
        if it.is_type("ГруппаФормы") {
            return created_group(ex, out, it, &id, &pid, &aid, form.compat);
        }
        if it.is_type("КнопкаФормы") {
            return created_button(ex, form, out, it, &id, &pid, &aid);
        }
        if it.is_type("ДекорацияФормы") {
            return created_decoration(ex, out, it, &id, &pid, &aid);
        }
        if it.is_type("ТаблицаФормы") {
            return created_table(ex, out, it, &id, &pid, &aid, &attribute);
        }
        created_field(
            ex,
            out,
            it,
            (&id, &pid, &aid),
            &attribute,
            &form.list_columns.borrow(),
        )
    };
    if use_log {
        for op in all.item_ops() {
            match op {
                crate::items::ItemOp::Delete { offset, .. } => {
                    let id = (created_start(base, items) + offset).to_string();
                    open(&mut out, "lf:elemcs", &[("type", "1"), ("id", &id)], true);
                }
                crate::items::ItemOp::Create(name) => {
                    if let Some((k, (it, c))) = created
                        .iter()
                        .enumerate()
                        .find(|(_, (x, _))| crate::names::same(x.name(), &name))
                    {
                        emit_created_at(&mut out, ex, k, it, c)?;
                    }
                }
                crate::items::ItemOp::Move {
                    item,
                    parent,
                    after_before,
                    kind_change,
                } => {
                    if let Some(obj) = all.by_name(&item)
                        && obj.is_type("КнопкаФормы")
                        && created
                            .iter()
                            .any(|(x, _)| crate::names::same(x.name(), &item))
                        && !matches!(
                            obj.property("ИмяКоманды"),
                            Some(Value::String(s)) if !s.to_string_lossy().is_empty()
                        )
                    {
                        continue;
                    }
                    let Some(id) = id_of(&item) else {
                        continue;
                    };
                    let id_s = id.to_string();
                    let pid_s = parent.as_deref().and_then(id_of).unwrap_or(0).to_string();
                    let aid_s = after_before
                        .as_deref()
                        .and_then(id_of)
                        .unwrap_or(0)
                        .to_string();
                    if let Some((tag, kind)) = kind_change {
                        part(&mut out, tag, &id_s, &[("kind", kind)], "");
                    }
                    open(
                        &mut out,
                        "lf:elemcs",
                        &[
                            ("type", "2"),
                            ("id", &id_s),
                            ("pid", &pid_s),
                            ("aid", &aid_s),
                        ],
                        true,
                    );
                }
            }
        }
    } else {
        for (k, (it, c)) in created.iter().enumerate().skip(from) {
            emit_created_at(&mut out, ex, k, it, c)?;
        }
    }
    if entries == Entries::Since(0) {
        emit_described_popup_kind_changes(items, all, &mut out);
    }
    Ok(out)
}

fn emit_described_popup_kind_changes(items: &[Item], all: &ItemsObject, out: &mut String) {
    for item in items {
        if item.kind == form_model::ItemKind::Popup
            && let Some(obj) = all.by_name(&item.name)
            && obj
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"))
                == Some("ButtonGroup")
        {
            part(
                out,
                "lf:group",
                &item.id.to_string(),
                &[("kind", "ButtonGroup")],
                "",
            );
        }
        emit_described_popup_kind_changes(&item.children, all, out);
        emit_described_popup_kind_changes(&item.parts, all, out);
    }
}

type AttributeOf<'a> = dyn Fn(&str) -> Option<(String, Option<Value>, bool)> + 'a;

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

const INPUT_DATA: [(&str, &str); 35] = [
    ("Ширина", "width"),
    ("Высота", "rowsCount"),
    ("РастягиватьПоГоризонтали", "horStretch"),
    ("РастягиватьПоВертикали", "verStretch"),
    ("АвтоМаксимальнаяШирина", "autoMaxWidth"),
    ("МаксимальнаяШирина", "maxWidth"),
    ("АвтоМаксимальнаяВысота", "autoMaxHeight"),
    ("МаксимальнаяВысота", "maxHeight"),
    ("ПереносСтрок", "wrap"),
    ("РежимПароля", "psw"),
    ("МногострочныйРежим", "mlt"),
    ("РасширенноеРедактирование", "extEdit"),
    ("ВыделятьОтрицательные", "markNeg"),
    ("КнопкаСпискаВыбора", "choiceListBtn"),
    ("КнопкаВыпадающегоСписка", "dropListBtn"),
    ("КнопкаВыбора", "choiceBtn"),
    ("ОтображениеКнопкиВыбора", "choiceBtnRepresentation"),
    ("КнопкаОчистки", "clearBtn"),
    ("КнопкаРегулирования", "spinBtn"),
    ("КнопкаОткрытия", "openBtn"),
    ("КнопкаСоздания", "createBtn"),
    ("Маска", "mask"),
    ("РежимВыбораИзСписка", "listChoice"),
    ("АвтоВыборНезаполненного", "autoChoice"),
    ("БыстрыйВыбор", "quickChoice"),
    ("ВыборГруппИЭлементов", "choice"),
    ("Формат", "format"),
    ("ФорматРедактирования", "inputFormat"),
    ("АвтоОтметкаНезаполненного", "autoMark"),
    ("ВыбиратьТип", "choiceType"),
    ("РедактированиеТекста", "textEdit"),
    ("ПодсказкаВвода", "inputHint"),
    ("ПодсказкаВыпадающегоСписка", "dropListTooltip"),
    ("ЗаголовокКнопкиВыбора", "choiceButtonTitle"),
    ("РежимВыбораВремени", "timeChoiceMode"),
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
        Value::String(s) => Some(s.to_string_lossy()),
        _ => bsl_stdlib::api::system_enum_names(v).map(|(_, n)| n.to_string()),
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

fn val_list_part(ex: &mut Execution, list: &Value) -> Result<String, QueryError> {
    if bsl_stdlib::value_list_items(list).is_none_or(|l| l.is_empty()) {
        return Ok(String::new());
    }
    super::choice_list::val_list(ex, list)
}

fn resolve_field_path(
    ex: &mut Execution,
    path: &str,
    attribute: &AttributeOf<'_>,
    lists: &[crate::open::ListColumn],
    prop_part: &mut String,
    name_part: &mut String,
    tdp_part: &mut String,
) -> Result<(), QueryError> {
    if let Some((attr_id, types, true)) = attribute(path) {
        prop_part.push_str("<lf:prop>");
        for id in attr_id.split(' ') {
            leaf(prop_part, "lf:id", &[], id);
        }
        prop_part.push_str("</lf:prop>");
        leaf(name_part, "lf:propName", &[], &path.to_uppercase());
        if let Some(types) = types {
            tdp(tdp_part, ex, &types)?;
        }
        return Ok(());
    }
    if let Some(data) = lists
        .iter()
        .find(|c| crate::names::same(&c.path, path))
        .and_then(|c| c.data.as_deref())
        && let Some((prop, rest)) = data.split_once("<lf:propName>")
        && let Some((name, types)) = rest.split_once("</lf:propName>")
    {
        prop_part.push_str(prop);
        name_part.push_str(&format!("<lf:propName>{name}</lf:propName>"));
        tdp_part.push_str(types);
        return Ok(());
    }
    if let Some((head, tail)) = path.split_once('.')
        && let Some((attr_id, _, _)) = attribute(head)
    {
        if crate::names::same(tail, "ДатаНачала") || crate::names::same(tail, "StartDate")
        {
            prop_part.push_str("<lf:prop>");
            leaf(prop_part, "lf:id", &[], &attr_id);
            leaf(prop_part, "lf:id", &[], "1");
            prop_part.push_str("</lf:prop>");
            leaf(
                name_part,
                "lf:propName",
                &[],
                &format!("{}.STARTDATE", head.to_uppercase()),
            );
            tdp_part.push_str(
                "<lf:tdp><v8:Type>xs:dateTime</v8:Type>\
                 <v8:DateQualifiers><v8:DateFractions>Date</v8:DateFractions></v8:DateQualifiers></lf:tdp>",
            );
            return Ok(());
        }
        if crate::names::same(tail, "ДатаОкончания") || crate::names::same(tail, "EndDate")
        {
            prop_part.push_str("<lf:prop>");
            leaf(prop_part, "lf:id", &[], &attr_id);
            leaf(prop_part, "lf:id", &[], "2");
            prop_part.push_str("</lf:prop>");
            leaf(
                name_part,
                "lf:propName",
                &[],
                &format!("{}.ENDDATE", head.to_uppercase()),
            );
            tdp_part.push_str(
                "<lf:tdp><v8:Type>xs:dateTime</v8:Type>\
                 <v8:DateQualifiers><v8:DateFractions>Date</v8:DateFractions></v8:DateQualifiers></lf:tdp>",
            );
            return Ok(());
        }
        if let Some((idx, part_en, part_id, bool_tdp)) = parse_user_settings_tail(tail) {
            const USER_SETTINGS: &str = "e67e2953-cebe-4d97-bb93-12b17e6384f8";
            prop_part.push_str("<lf:prop>");
            leaf(prop_part, "lf:id", &[], &attr_id);
            leaf(prop_part, "lf:id", &[], super::descr::REPORT_COMPOSER);
            leaf(prop_part, "lf:id", &[], "1");
            leaf(prop_part, "lf:id", &[], &format!("{idx}:{USER_SETTINGS}"));
            leaf(prop_part, "lf:id", &[], part_id);
            prop_part.push_str("</lf:prop>");
            leaf(
                name_part,
                "lf:propName",
                &[],
                &format!(
                    "{}.SETTINGSCOMPOSER.USERSETTINGS[{idx}].{part_en}",
                    head.to_uppercase()
                ),
            );
            if bool_tdp {
                tdp_part.push_str("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>");
            }
            return Ok(());
        }
    }
    Err(QueryError::Unobserved(format!(
        "a field the code added on the data {path}"
    )))
}

fn parse_user_settings_tail(tail: &str) -> Option<(usize, &'static str, &'static str, bool)> {
    let segs: Vec<&str> = tail.split('.').collect();
    if segs.len() < 3 {
        return None;
    }
    if !(crate::names::same(segs[0], "КомпоновщикНастроек")
        || crate::names::same(segs[0], "SettingsComposer"))
    {
        return None;
    }
    let (idx, part_seg) = if let Some((us, rest)) = segs[1].split_once('[')
        && (crate::names::same(us, "ПользовательскиеНастройки")
            || crate::names::same(us, "UserSettings"))
        && let Some(idx_s) = rest.strip_suffix(']')
    {
        (idx_s.parse::<usize>().ok()?, *segs.get(2)?)
    } else if (crate::names::same(segs[1], "ПользовательскиеНастройки")
        || crate::names::same(segs[1], "UserSettings"))
        && segs.len() >= 4
        && let Some((items_kw, rest)) = segs[2].split_once('[')
        && (crate::names::same(items_kw, "Элементы") || crate::names::same(items_kw, "Items"))
        && let Some(idx_s) = rest.strip_suffix(']')
    {
        (idx_s.parse::<usize>().ok()?, *segs.get(3)?)
    } else {
        return None;
    };
    if crate::names::same(part_seg, "Использование") || crate::names::same(part_seg, "Use")
    {
        Some((idx, "USE", "10000", true))
    } else if crate::names::same(part_seg, "ВидСравнения")
        || crate::names::same(part_seg, "ComparisonType")
    {
        Some((idx, "COMPARISONTYPE", "10003", false))
    } else if crate::names::same(part_seg, "Значение") || crate::names::same(part_seg, "Value")
    {
        Some((idx, "VALUE", "10005", false))
    } else if crate::names::same(part_seg, "ПравоеЗначение")
        || crate::names::same(part_seg, "RightValue")
    {
        Some((idx, "RIGHTVALUE", "10005", false))
    } else {
        None
    }
}

const TEXT_DATA: [(&str, &str, &str); 3] = [
    ("Ширина", "width", "0"),
    ("РастягиватьПоГоризонтали", "horStretch", ""),
    ("РастягиватьПоВертикали", "verStretch", ""),
];

const IMAGE_DATA: [(&str, &str, &str); 4] = [
    ("Ширина", "width", "0"),
    ("Высота", "height", "0"),
    ("РастягиватьПоГоризонтали", "horStretch", "true"),
    ("РастягиватьПоВертикали", "verStretch", "true"),
];

const IMAGE_DATA_ELEMENTS: [&str; 2] = ["КартинкаЗначений", "Рамка"];

const CHECK_DATA: [(&str, &str, &str); 1] = [("РастягиватьПоГоризонтали", "horStretch", "")];

const FIELD_ORDER: [&str; 10] = [
    "org",
    "kind",
    "titleLocation",
    "cellHyper",
    "cellHyperlinkRepresentation",
    "cellHyperlinkDisplayVariant",
    "columnEditMode",
    "autoCellHeight",
    "clearEvents",
    "autoEditMode",
];

const EDIT_MODES: [(&str, &str, bool); 4] = [
    ("Непосредственно", "Directly", false),
    ("Вход", "Enter", false),
    ("ВходПриВводе", "EnterOnInput", false),
    ("Авто", "EnterOnInput", true),
];

fn edit_mode(v: &Value) -> Option<(&'static str, bool)> {
    EDIT_MODES
        .iter()
        .find(|(name, _, _)| {
            bsl_stdlib::api::system_enum_value("РежимРедактированияКолонки", name)
                .is_some_and(|e| bsl_vm::ops::equal(&e, v))
        })
        .map(|(_, wire, auto)| (*wire, *auto))
}

enum FieldLine {
    Org,
    Kind,
    Title(String),
    TitleLocation(&'static str),
    Path,
    Actions(Vec<(String, String)>),
    Choice,
    List,
    Data(String),
    EditMode,
    AutoCellHeight,
    Representation,
    Variant,
}

fn image_data_element(
    ex: &mut Execution,
    it: &ItemObject,
    p: &str,
) -> Result<Option<String>, QueryError> {
    let name = it.name().to_string();
    let refuse = || {
        QueryError::Unobserved(format!(
            "the value of {p} of the field {name} the code added"
        ))
    };
    let Some(v) = it.property(p) else {
        return Ok(None);
    };
    match p {
        "КартинкаЗначений" => {
            let (attrs, _, _) = hippo_pic_ref(ex, &v).ok_or_else(refuse)?;
            Ok(Some(format!("<lf:picValues {attrs}/>")))
        }
        "Рамка" => {
            let Some((
                "Border",
                attrs,
                Some(bsl_stdlib::api::WirePart::Name("http://v8.1c.ru/8.1/data/ui", style)),
            )) = bsl_stdlib::api::ui_wire_parts(&v)
            else {
                return Err(refuse());
            };
            let width = attrs
                .iter()
                .find_map(|(k, a)| match a {
                    bsl_stdlib::api::WirePart::Plain(w) if *k == "width" => Some(w.clone()),
                    _ => None,
                })
                .ok_or_else(refuse)?;
            Ok(Some(format!(
                "<lf:brd width=\"{width}\"><v8ui:style xsi:type=\"v8ui:ControlBorderType\">{style}</v8ui:style></lf:brd>"
            )))
        }
        _ => Err(refuse()),
    }
}

fn created_field(
    ex: &mut Execution,
    out: &mut String,
    it: &ItemObject,
    (id, pid, aid): (&str, &str, &str),
    attribute: &AttributeOf<'_>,
    lists: &[crate::open::ListColumn],
) -> Result<(), QueryError> {
    let name = it.name().to_string();
    let refuse =
        |what: &str| QueryError::Unobserved(format!("{what} of the field {name} the code added"));
    let changes = it.changes();
    let changed = |p: &str| changes.iter().any(|(n, _)| n == p);
    let mut kind = "LabelField";
    let mut data_set = false;
    let mut mode = ("Enter", false);
    let mut auto_cell = false;
    let (mut show, mut always) = (false, false);
    let mut lines: Vec<FieldLine> = vec![FieldLine::Org];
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
            let run = run
                .into_iter()
                .map(|(e, v)| match v {
                    Value::String(s) => (e, s.to_string_lossy()),
                    _ => (e, String::new()),
                })
                .collect();
            lines.push(FieldLine::Actions(run));
            continue;
        }
        match p.as_str() {
            "Вид" => {
                let new = field_kind(v)?;
                if new != kind {
                    if data_set {
                        return Err(refuse("the kind changed after the properties of the data"));
                    }
                    kind = new;
                    lines.push(FieldLine::Kind);
                }
            }
            "Заголовок" => match v {
                Value::String(s) => lines.push(FieldLine::Title(s.to_string_lossy())),
                _ => return Err(refuse("a title not a string")),
            },
            "ПоложениеЗаголовка" => lines.push(FieldLine::TitleLocation(
                enum_name(v, "FormItemTitleLocation")
                    .ok_or_else(|| refuse("the title location"))?,
            )),
            "ПутьКДанным" => lines.push(FieldLine::Path),
            "ПараметрыВыбора" => lines.push(FieldLine::Choice),
            p if p == crate::items::CHOICE_LIST_CHANGE => lines.push(FieldLine::List),
            "РежимРедактирования" => {
                let new = edit_mode(v).ok_or_else(|| refuse("the edit mode"))?;
                if new != mode {
                    mode = new;
                    lines.push(FieldLine::EditMode);
                }
            }
            "АвтоВысотаЯчейки" => {
                let Value::Bool(b) = v else {
                    return Err(refuse("the value of АвтоВысотаЯчейки"));
                };
                if *b != auto_cell {
                    auto_cell = *b;
                    lines.push(FieldLine::AutoCellHeight);
                }
            }
            "ГиперссылкаЯчейки" => {
                let Value::Bool(b) = v else {
                    return Err(refuse("the value of ГиперссылкаЯчейки"));
                };
                if *b != show {
                    show = *b;
                    lines.push(FieldLine::Representation);
                    if *b {
                        always = true;
                        lines.push(FieldLine::Variant);
                    }
                }
            }
            p => {
                data_set = true;
                lines.push(FieldLine::Data(p.to_string()));
            }
        }
    }
    if !changed("Вид") {
        kind = "InputField";
        lines.insert(1, FieldLine::Kind);
    }
    let (data, clear) = match kind {
        "LabelField" => ("lf:textData", true),
        "CheckBoxField" => ("lf:checkData", false),
        "PictureField" => ("lf:imageData", true),
        _ => ("lf:inputData", true),
    };
    let input = data == "lf:inputData";
    let attrs_of_kind: Vec<(&str, &str, Option<&str>)> = match kind {
        "LabelField" => TEXT_DATA
            .iter()
            .map(|(p, a, d)| (*p, *a, Some(*d)))
            .collect(),
        "PictureField" => IMAGE_DATA
            .iter()
            .map(|(p, a, d)| (*p, *a, Some(*d)))
            .collect(),
        "CheckBoxField" => CHECK_DATA
            .iter()
            .map(|(p, a, d)| (*p, *a, Some(*d)))
            .collect(),
        _ => INPUT_DATA.iter().map(|(p, a)| (*p, *a, None)).collect(),
    };
    let elements_of_kind: &[&str] = if kind == "PictureField" {
        &IMAGE_DATA_ELEMENTS
    } else {
        &[]
    };
    for line in &lines {
        if let FieldLine::Data(p) = line
            && !attrs_of_kind.iter().any(|(n, _, _)| n == p)
            && !elements_of_kind.contains(&p.as_str())
        {
            return Err(refuse(&format!("the property {p}")));
        }
    }
    let data_attr = |p: &str| -> Result<String, QueryError> {
        it.property(p)
            .and_then(|v| attr_value(&v))
            .ok_or_else(|| refuse(&format!("the value of {p}")))
    };
    let path = match it.property("ПутьКДанным") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let (mut prop_part, mut name_part, mut tdp_part) =
        (String::new(), String::new(), String::new());
    if !path.is_empty() {
        resolve_field_path(
            ex,
            &path,
            attribute,
            lists,
            &mut prop_part,
            &mut name_part,
            &mut tdp_part,
        )?;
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
    for (p, a, default) in &attrs_of_kind {
        match default {
            None if changed(p) => data_attrs.push((a, data_attr(p)?)),
            Some(d) => {
                if let Some(v) = it.property(p).and_then(|v| attr_value(&v))
                    && v != *d
                {
                    data_attrs.push((a, v));
                }
            }
            None => {}
        }
    }
    let mut data_elements = String::new();
    for p in elements_of_kind {
        if changed(p)
            && let Some(e) = image_data_element(ex, it, p)?
        {
            data_elements.push_str(&e);
        }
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
            Some(l) => val_list_part(ex, &l)?,
            None => String::new(),
        }
    } else {
        String::new()
    };
    if !list.is_empty() && !input {
        return Err(refuse("the choice list"));
    }
    let choice = choice_params_part(ex, it)?;
    let variant_on = always || show;
    let variant = if always { "Always" } else { "Auto" };
    let field = |attrs: Vec<(&'static str, String)>| -> String {
        let mut attrs = attrs;
        if variant_on
            && !attrs
                .iter()
                .any(|(a, _)| *a == "cellHyperlinkDisplayVariant")
        {
            attrs.push(("cellHyperlinkDisplayVariant", variant.to_string()));
        }
        attrs.sort_by_key(|(a, _)| FIELD_ORDER.iter().position(|o| o == a));
        let mut s = String::from("<lf:field");
        for (a, v) in attrs {
            s.push_str(&format!(" {a}=\""));
            escape(&v, &mut s);
            s.push('"');
        }
        s.push('>');
        s
    };
    let representation = if show { "Show" } else { "Auto" };
    let mode_attrs = || {
        let mut a = vec![("columnEditMode", mode.0.to_string())];
        if mode.1 {
            a.push(("autoEditMode", "true".to_string()));
        }
        a
    };
    creation(out, it, CREATED_CLASS, id, pid, aid);
    open(out, "lf:elemcs", &[("type", "3"), ("id", id)], false);
    let mut attrs = vec![
        ("org", "AddedFromContext".to_string()),
        ("kind", kind.to_string()),
        ("clearEvents", "true".to_string()),
    ];
    if let Some(l) = title_location {
        attrs.push(("titleLocation", l.to_string()));
    }
    if show {
        attrs.push(("cellHyper", "true".to_string()));
        attrs.push(("cellHyperlinkRepresentation", representation.to_string()));
    }
    if mode.0 != "Enter" {
        attrs.extend(mode_attrs());
    }
    if auto_cell {
        attrs.push(("autoCellHeight", "true".to_string()));
    }
    out.push_str(&field(attrs));
    out.push_str(&prop_part);
    out.push_str(&name_part);
    out.push_str(&tdp_part);
    if !title.is_empty() {
        leaf(out, "lf:title", &[], &title);
    }
    out.push_str(&events_part(&events, false));
    let inner = format!(
        "{data_elements}{choice}{}{list}",
        events_part(&events, true)
    );
    out.push_str(&format!("<{data}"));
    for (a, v) in &data_attrs {
        out.push_str(&format!(" {a}=\""));
        escape(v, out);
        out.push('"');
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
    for line in &lines {
        match line {
            FieldLine::Org => again(
                out,
                &field(vec![("org", "AddedFromContext".to_string())]),
                &empty,
            ),
            FieldLine::Kind => again(out, &field(vec![("kind", kind.to_string())]), &empty),
            FieldLine::Title(t) => {
                let mut part = field(Vec::new());
                leaf(&mut part, "lf:title", &[], t);
                again(out, &part, &empty);
            }
            FieldLine::TitleLocation(l) => {
                again(out, &field(vec![("titleLocation", l.to_string())]), &empty)
            }
            FieldLine::Path => {
                for part in [&prop_part, &tdp_part, &name_part] {
                    if !part.is_empty() {
                        again(out, &format!("{}{part}", field(Vec::new())), &empty);
                    }
                }
            }
            FieldLine::Actions(run) => {
                let field_events = events_part(run, false);
                let data_events = events_part(run, true);
                let data_part = match (clear, data_events.is_empty()) {
                    (true, true) => format!("<{data} clearEvents=\"true\"/>"),
                    (true, false) => {
                        format!("<{data} clearEvents=\"true\">{data_events}</{data}>")
                    }
                    (false, _) => empty.clone(),
                };
                again(
                    out,
                    &format!(
                        "{}{field_events}",
                        field(vec![("clearEvents", "true".to_string())])
                    ),
                    &data_part,
                );
            }
            FieldLine::Choice => {
                if !choice.is_empty() {
                    again(
                        out,
                        &field(Vec::new()),
                        &format!("<{data}>{choice}</{data}>"),
                    );
                }
            }
            FieldLine::List => {
                if !list.is_empty() {
                    again(out, &field(Vec::new()), &format!("<{data}>{list}</{data}>"));
                }
            }
            FieldLine::EditMode => again(out, &field(mode_attrs()), &empty),
            FieldLine::AutoCellHeight => again(
                out,
                &field(vec![("autoCellHeight", auto_cell.to_string())]),
                &empty,
            ),
            FieldLine::Representation => again(
                out,
                &field(vec![(
                    "cellHyperlinkRepresentation",
                    representation.to_string(),
                )]),
                &empty,
            ),
            FieldLine::Variant => again(
                out,
                &field(vec![("cellHyperlinkDisplayVariant", variant.to_string())]),
                &empty,
            ),
            FieldLine::Data(p) => {
                let part = if elements_of_kind.contains(&p.as_str()) {
                    match image_data_element(ex, it, p)? {
                        Some(e) => format!("<{data}>{e}</{data}>"),
                        None => empty.clone(),
                    }
                } else {
                    let a = attrs_of_kind
                        .iter()
                        .find(|(n, _, _)| n == p)
                        .map(|(_, a, _)| *a)
                        .ok_or_else(|| refuse(&format!("the property {p}")))?;
                    let mut part = format!("<{data} {a}=\"");
                    escape(&data_attr(p)?, &mut part);
                    part.push_str("\"/>");
                    part
                };
                again(out, &field(Vec::new()), &part);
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

pub(crate) fn created_field_titles(form: &crate::ServerForm) -> Vec<(String, String)> {
    let Some(all) = items_of(form) else {
        return Vec::new();
    };
    all.created()
        .into_iter()
        .filter(|(it, _)| it.is_type("ПолеФормы"))
        .filter_map(|(it, _)| {
            let title = match it.property("Заголовок") {
                Some(Value::String(t)) if !t.to_string_lossy().is_empty() => t.to_string_lossy(),
                _ => match it.property("ПутьКДанным") {
                    Some(Value::String(p)) => {
                        let p = p.to_string_lossy();
                        match form
                            .list_columns
                            .borrow()
                            .iter()
                            .find(|c| crate::names::same(&c.path, &p))
                        {
                            Some(c) => c.title.clone(),
                            None => p.rsplit('.').next()?.to_string(),
                        }
                    }
                    _ => return None,
                },
            };
            Some((it.name().to_string(), title))
        })
        .collect()
}

fn field_path(it: &ItemObject) -> Option<String> {
    match it.property("ПутьКДанным") {
        Some(Value::String(p)) if it.is_type("ПолеФормы") => Some(p.to_string_lossy()),
        _ => None,
    }
}

pub(crate) fn added_list_fields(form: &crate::ServerForm, list: &str) -> Vec<String> {
    let Some(all) = items_of(form) else {
        return Vec::new();
    };
    all.created()
        .iter()
        .filter_map(|(it, _)| {
            let path = field_path(it)?;
            let (head, field) = path.split_once('.')?;
            crate::names::same(head, list).then(|| field.to_string())
        })
        .collect()
}

pub(crate) fn describe_list_columns(
    ex: &mut Execution,
    form: &crate::ServerForm,
    cfg: &md_model::Configuration,
    form_id: &str,
    form_guid: brace::Guid,
) {
    let Some(all) = items_of(form) else {
        return;
    };
    let (Some(desc), Some(form_text)) = (
        super::descr::form_desc(cfg, form_guid),
        super::descr::form_xml_arc(cfg, form_guid),
    ) else {
        return;
    };
    let mut new: Vec<(String, String)> = Vec::new();
    for (it, _) in all.created() {
        let Some(path) = field_path(&it) else {
            continue;
        };
        let Some((head, field)) = path.split_once('.') else {
            continue;
        };
        let known = |p: &str| crate::names::same(p, &path);
        if form.list_columns.borrow().iter().any(|c| known(&c.path))
            || new.iter().any(|(p, _)| known(p))
        {
            continue;
        }
        let Some(list) = desc.attributes.iter().find(|a| {
            crate::names::same(&a.name, head) && a.ty.types.iter().any(|t| t == "cfg:DynamicList")
        }) else {
            continue;
        };
        let title = super::dlist::list_attr(&form_text, &list.name)
            .main_table
            .and_then(|m| super::dlist::main_table(cfg, &m).ok())
            .and_then(|t| {
                let a = t
                    .object
                    .attributes()
                    .find(|a| crate::names::same(&a.name, field))?;
                a.synonym
                    .0
                    .iter()
                    .find(|(l, _)| l == "ru")
                    .map(|(_, t)| t.clone())
            })
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| super::report_fields::title_of_name(field));
        new.push((format!("{}.{field}", list.name), title));
    }
    if new.is_empty() {
        return;
    }
    let paths: Vec<String> = new.iter().map(|(p, _)| p.clone()).collect();
    let data = super::elements::list_columns(cfg, ex, form_id, &paths);
    form.list_columns.borrow_mut().extend(
        new.into_iter()
            .zip(data)
            .map(|((path, title), data)| crate::open::ListColumn { path, data, title }),
    );
}

const TABLE_CLASS: &str = "ac6acc42-89af-4e17-aa9a-6ccb93387a95";

const TABLE_EVENTS: [(&str, &str); 2] = [
    ("Выбор", "1282f000-23b6-4887-87f4-9e8e79db3d32"),
    (
        "ПриАктивизацииСтроки",
        "60edb81d-887b-478e-94ee-7fef2b13393d",
    ),
];

struct TableAttr {
    prop: &'static str,
    attr: &'static str,
    default: &'static str,
}

const TABLE_ATTRS: [TableAttr; 15] = [
    TableAttr {
        prop: "Отображение",
        attr: "repres",
        default: "",
    },
    TableAttr {
        prop: "ПоложениеКоманднойПанели",
        attr: "commandBarLocation",
        default: "Auto",
    },
    TableAttr {
        prop: "ИзменятьСоставСтрок",
        attr: "changeRowSet",
        default: "true",
    },
    TableAttr {
        prop: "ИзменятьПорядокСтрок",
        attr: "changeRowOrder",
        default: "true",
    },
    TableAttr {
        prop: "Ширина",
        attr: "width",
        default: "0",
    },
    TableAttr {
        prop: "Высота",
        attr: "height",
        default: "0",
    },
    TableAttr {
        prop: "РежимВыделенияСтроки",
        attr: "rowSelection",
        default: "Auto",
    },
    TableAttr {
        prop: "Шапка",
        attr: "showHeader",
        default: "true",
    },
    TableAttr {
        prop: "ГоризонтальнаяПолосаПрокрутки",
        attr: "horScroll",
        default: "AutoUse",
    },
    TableAttr {
        prop: "ВертикальнаяПолосаПрокрутки",
        attr: "verScroll",
        default: "AutoUse",
    },
    TableAttr {
        prop: "ГоризонтальныеЛинии",
        attr: "showHorLinesBWA",
        default: "",
    },
    TableAttr {
        prop: "ВертикальныеЛинии",
        attr: "showVerLinesBWA",
        default: "",
    },
    TableAttr {
        prop: "АвтоВводНовойСтроки",
        attr: "autoInsert",
        default: "false",
    },
    TableAttr {
        prop: "РастягиватьПоГоризонтали",
        attr: "horStretch",
        default: "true",
    },
    TableAttr {
        prop: "РастягиватьПоВертикали",
        attr: "verStretch",
        default: "true",
    },
];

const TABLE_DRAG: [TableAttr; 2] = [
    TableAttr {
        prop: "РазрешитьНачалоПеретаскивания",
        attr: "startDrag",
        default: "false",
    },
    TableAttr {
        prop: "РазрешитьПеретаскивание",
        attr: "drag",
        default: "false",
    },
];

fn table_attr_value(v: &Value) -> Option<String> {
    match v {
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => bsl_stdlib::api::system_enum_names(v).map(|(_, n)| n.to_string()),
    }
}

fn created_table(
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
        |what: &str| QueryError::Unobserved(format!("{what} of the table {name} the code added"));
    let path = match it.property("ПутьКДанным") {
        Some(Value::String(s)) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
        _ => return Err(refuse("a table without a data path")),
    };
    let (mut prop_part, mut name_part, mut tdp_part) =
        (String::new(), String::new(), String::new());
    resolve_field_path(
        ex,
        &path,
        attribute,
        &[],
        &mut prop_part,
        &mut name_part,
        &mut tdp_part,
    )?;
    if !tdp_part.contains("uo:FormDataCollection") {
        return Err(refuse("the data path not of a value table"));
    }
    let live = |p: &str| -> Option<String> {
        match it.property(p) {
            Some(v) if !matches!(v, Value::Undefined) => table_attr_value(&v),
            _ => match p {
                "Отображение" => Some("List".to_string()),
                "АвтоВводНовойСтроки"
                | "РазрешитьНачалоПеретаскивания"
                | "РазрешитьПеретаскивание" => Some("true".to_string()),
                _ => None,
            },
        }
    };
    let attr_of = |p: &str| {
        TABLE_ATTRS
            .iter()
            .chain(TABLE_DRAG.iter())
            .find(|a| a.prop == p)
    };
    let changes: Vec<(String, Value)> = it
        .changes()
        .into_iter()
        .filter(|(p, _)| !p.starts_with(crate::items::ACTION_CHANGE))
        .collect();
    for (p, _) in &changes {
        if p != "ПутьКДанным" && p != "ЦветРамки" && attr_of(p).is_none() {
            return Err(refuse(&format!("the property {p}")));
        }
    }
    let changed = |p: &str| changes.iter().any(|(n, _)| n == p);
    let actions = it.actions();
    for (e, _) in &actions {
        if !TABLE_EVENTS.iter().any(|(n, _)| crate::names::same(e, n)) {
            return Err(refuse(&format!("the handler of {e}")));
        }
    }
    let events: String = TABLE_EVENTS
        .iter()
        .filter_map(|(n, guid)| {
            let (_, action) = actions.iter().find(|(e, _)| crate::names::same(e, n))?;
            let mut x = format!("<lf:event id=\"{guid}\"><lf:handlers>");
            leaf(
                &mut x,
                "lf:handler",
                &[("handlerName", action), ("callType", "Before")],
                "",
            );
            x.push_str("</lf:handlers></lf:event>");
            Some(x)
        })
        .collect();
    let border = if changed("ЦветРамки") {
        let v = it
            .property("ЦветРамки")
            .ok_or_else(|| refuse("the border color"))?;
        Some(style_color_part(ex, "lf:brdClr", &v).ok_or_else(|| refuse("the border color"))?)
    } else {
        None
    };
    creation(out, it, TABLE_CLASS, id, pid, aid);
    let mut attrs: Vec<(&str, String)> = vec![("org", "AddedFromContext".to_string())];
    let command_bar = live("ПоложениеКоманднойПанели");
    for a in TABLE_ATTRS.iter().chain(TABLE_DRAG.iter()) {
        let Some(v) = live(a.prop) else {
            continue;
        };
        if a.prop != "Отображение" && v == a.default {
            continue;
        }
        attrs.push((a.attr, v));
    }
    attrs.push(("clearEvents", "true".to_string()));
    match command_bar.as_deref() {
        Some("None") => attrs.push(("showCommandBar", "false".to_string())),
        Some("Top" | "Bottom") => attrs.push(("showCommandBar", "true".to_string())),
        _ => {}
    }
    let attrs_ref: Vec<(&str, &str)> = attrs.iter().map(|(a, v)| (*a, v.as_str())).collect();
    open(out, "lf:elemcs", &[("type", "3"), ("id", id)], false);
    open(out, "lf:table", &attrs_ref, false);
    out.push_str(&prop_part);
    out.push_str(&name_part);
    out.push_str(&tdp_part);
    if let Some(b) = &border {
        out.push_str(b);
    }
    out.push_str(&events);
    end(out, "lf:table");
    end(out, "lf:elemcs");
    let line = |out: &mut String, inner: &str| part(out, "lf:table", id, &[], inner);
    let attr_line =
        |out: &mut String, attr: &str, v: &str| part(out, "lf:table", id, &[(attr, v)], "");
    attr_line(out, "org", "AddedFromContext");
    let mut last: Option<&str> = None;
    for (p, _) in &changes {
        if last == Some(p.as_str()) {
            continue;
        }
        last = Some(p.as_str());
        match p.as_str() {
            "ПутьКДанным" => {
                for x in [&prop_part, &tdp_part, &name_part] {
                    line(out, x);
                }
                line(
                    out,
                    "<lf:addProps><lf:prop><lf:id>13</lf:id><lf:val xsi:nil=\"true\"/></lf:prop></lf:addProps>",
                );
                line(
                    out,
                    "<lf:addProps><lf:prop><lf:id>19</lf:id><lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>",
                );
                for p in [
                    "Отображение",
                    "АвтоВводНовойСтроки",
                    "РазрешитьНачалоПеретаскивания",
                    "РазрешитьПеретаскивание",
                ] {
                    let a = attr_of(p).ok_or_else(|| refuse(p))?;
                    let v = live(p).ok_or_else(|| refuse(p))?;
                    attr_line(out, a.attr, &v);
                }
            }
            "ЦветРамки" => line(out, border.as_deref().unwrap_or_default()),
            other => {
                let a = attr_of(other).ok_or_else(|| refuse(other))?;
                let v = live(other).ok_or_else(|| refuse(other))?;
                attr_line(out, a.attr, &v);
            }
        }
    }
    if !events.is_empty() {
        part(out, "lf:table", id, &[("clearEvents", "true")], &events);
    }
    Ok(())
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

fn library_pic_parts(ex: &mut Execution, v: &Value) -> Option<(String, bool)> {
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
    match inner.split_once(',') {
        Some(("0", g)) => brace::Guid::parse(g)
            .and_then(|u| appobj::std_picture_name(u.as_bytes()).map(|n| (n, true)))
            .or_else(|| common_picture_name(ex, g).map(|n| (n, false))),
        None => inner
            .parse::<i32>()
            .ok()
            .and_then(appobj::std_picture_name_by_id)
            .map(|n| (n, true)),
        _ => None,
    }
}

fn library_pic_transparent(ex: &mut Execution, v: &Value) -> bool {
    let Ok(Value::String(s)) = ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
    else {
        return true;
    };
    let text = s.to_string_lossy();
    let Some(node) = brace::parse(&text).ok() else {
        return true;
    };
    fn find(n: &brace::Node) -> Option<&brace::Node> {
        let items = n.as_list()?;
        if items.len() > 6 && items[0].as_atom() == Some("4") && items[1].as_atom() == Some("1") {
            return items.get(6);
        }
        items.iter().find_map(find)
    }
    find(&node).and_then(|f| f.as_atom()) != Some("0")
}

pub(crate) enum PictureKind {
    Empty,
    Library { name: String },
    Other,
}

pub(crate) fn picture_kind(ex: &mut Execution, v: &Value) -> PictureKind {
    if let Some((name, _)) = library_pic_parts(ex, v) {
        return PictureKind::Library { name };
    }
    let empty = matches!(
        ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())]),
        Ok(Value::String(s)) if s.to_string_lossy().chars().filter(|c| !c.is_whitespace()).collect::<String>().contains("{4,0,{")
    );
    if empty {
        PictureKind::Empty
    } else {
        PictureKind::Other
    }
}

pub(crate) fn library_pic_ref(ex: &mut Execution, v: &Value) -> Option<String> {
    let (name, _) = library_pic_parts(ex, v)?;
    let mut out = String::from("t=\"false\" ref=\"v8ui:");
    escape(&name, &mut out);
    out.push('"');
    Some(out)
}

fn hippo_pic_ref(ex: &mut Execution, v: &Value) -> Option<(String, String, bool)> {
    let (name, is_std) = library_pic_parts(ex, v)?;
    let mut attrs = if is_std && library_pic_transparent(ex, v) {
        String::from("ref=\"v8ui:")
    } else {
        String::from("t=\"false\" ref=\"v8ui:")
    };
    escape(&name, &mut attrs);
    attrs.push('"');
    Some((attrs, name, is_std))
}

fn push_pic_manifest(
    picmnf: &mut String,
    pic_attrs: &str,
    pname: &str,
    is_std: bool,
    pictures: &std::collections::BTreeMap<String, String>,
) -> bool {
    let head = format!("<manifest><pic {pic_attrs}/>");
    if picmnf.contains(&head) {
        return true;
    }
    if is_std {
        let Some(manifest) = super::hippo::picture_manifest(&format!("std:{pname}")) else {
            return false;
        };
        if let Some((_, rest)) = manifest.split_once("<extended>") {
            picmnf.push_str(&head);
            picmnf.push_str("<extended>");
            picmnf.push_str(rest);
            return true;
        }
        return false;
    }
    let Some(variants) = pictures.get(pname) else {
        return false;
    };
    picmnf.push_str(&format!(
        "{head}<extended>false</extended>{variants}</manifest>"
    ));
    true
}

pub(crate) fn library_pic_manifest(
    ex: &mut Execution,
    v: &Value,
    pictures: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    let (name, is_std) = library_pic_parts(ex, v)?;
    let attrs = library_pic_ref(ex, v)?;
    let mut out = String::new();
    push_pic_manifest(&mut out, &attrs, &name, is_std, pictures).then_some(out)
}

fn library_pic(ex: &mut Execution, v: &Value, item: &str) -> Result<String, QueryError> {
    library_pic_ref(ex, v)
        .map(|r| format!("<lf:pic {r}/>"))
        .ok_or_else(|| {
            QueryError::Unobserved(format!("the picture of the item {item} the code added"))
        })
}

fn style_color_part(ex: &mut Execution, tag: &str, v: &Value) -> Option<String> {
    let name = style_color_name(ex, v).or_else(|| match bsl_stdlib::api::ui_wire_parts(v) {
        Some((
            "Color",
            _,
            Some(bsl_stdlib::api::WirePart::Name("http://v8.1c.ru/8.1/data/ui/style", local)),
        )) => Some(local.to_string()),
        _ => None,
    })?;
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
    const PREFIXES: [(&str, &str); 2] = [
        ("style", "http://v8.1c.ru/8.1/data/ui/style"),
        ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ];
    let mut out = format!("<{tag}");
    let mut body = String::new();
    let mut declared: Option<(&str, &str)> = None;
    for (k, a) in attrs {
        let text = match a {
            bsl_stdlib::api::WirePart::Plain(t) => t,
            bsl_stdlib::api::WirePart::Name(ns, n) => {
                let (prefix, uri) = *PREFIXES.iter().find(|(_, uri)| *uri == ns)?;
                declared = Some((prefix, uri));
                format!("{prefix}:{n}")
            }
        };
        body.push_str(&format!(" {k}=\""));
        escape(&text, &mut body);
        body.push('"');
    }
    if let Some((prefix, uri)) = declared {
        out.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
    }
    out.push_str(&body);
    out.push_str("/>");
    Some(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupValue {
    Tri,
    Not,
    Enum,
    EnumPart,
    Text,
    TextPart,
    Number,
    Color,
    Font,
    Picture,
}

type GroupProp = (&'static str, &'static str, GroupValue, &'static str);

use GroupValue as G;

const GROUP_COMMON: &[GroupProp] = &[
    ("Видимость", "visible", G::Tri, "true"),
    (
        "РазрешитьИзменениеСостава",
        "contentChange",
        G::Not,
        "false",
    ),
    ("Доступность", "enabled", G::Tri, "true"),
    ("ТолькоПросмотр", "readOnly", G::Tri, "false"),
    ("Ширина", "width", G::Number, "0"),
    ("Высота", "height", G::Number, "0"),
    ("РастягиватьПоГоризонтали", "horStretch", G::Tri, "auto"),
    ("РастягиватьПоВертикали", "verStretch", G::Tri, "auto"),
    ("ОтображениеПодсказки", "tooltipRepres", G::Enum, "Auto"),
    (
        "ВертикальноеПоложениеВГруппе",
        "groupVAlign",
        G::Enum,
        "Auto",
    ),
    (
        "ГоризонтальноеПоложениеВГруппе",
        "groupHAlign",
        G::Enum,
        "Auto",
    ),
    (
        "ВажностьПриОтображении",
        "displayImportance",
        G::Enum,
        "Auto",
    ),
    ("ЦветТекстаЗаголовка", "lf:titleTxtClr", G::Color, ""),
    ("ШрифтЗаголовка", "lf:titleFnt", G::Font, ""),
    ("Заголовок", "lf:title", G::TextPart, ""),
    ("Подсказка", "lf:tooltip", G::TextPart, ""),
];

fn group_data(kind: &str, compat: u32) -> (&'static str, Vec<GroupProp>) {
    match kind {
        "CommandBar" => (
            "lf:menuData",
            vec![
                ("ГоризонтальноеПоложение", "hAlign", G::Enum, "Left"),
                ("СпособОтображения", "apMode", G::Enum, "Auto"),
            ],
        ),
        "Popup" => (
            "lf:subMenuData",
            vec![
                ("Отображение", "repres", G::Enum, "Auto"),
                ("Фигура", "shape", G::Enum, "Auto"),
                ("ОтображениеФигуры", "shapeRepres", G::Enum, "Auto"),
                ("Картинка", "lf:pic", G::Picture, ""),
                ("ЦветФона", "lf:bkClr", G::Color, ""),
                ("ЦветРамки", "lf:brdClr", G::Color, ""),
            ],
        ),
        "ButtonGroup" => (
            "lf:buttonsData",
            vec![("Отображение", "lf:repres", G::EnumPart, "Auto")],
        ),
        "ColumnGroup" => (
            "lf:columnsData",
            vec![
                ("Группировка", "grouping", G::Enum, "Vertical"),
                ("ОтображатьЗаголовок", "showTitle", G::Tri, "auto"),
                ("ОтображатьВШапке", "showInHeader", G::Tri, "false"),
                (
                    "ГоризонтальноеПоложениеВШапке",
                    "headerHAlign",
                    G::Enum,
                    "Auto",
                ),
                ("ФорматШапки", "headerFormat", G::Text, ""),
                ("ФиксацияВТаблице", "fixedInTable", G::Enum, "None"),
                ("ОтображатьВКарточке", "showInCard", G::Tri, "true"),
                ("ФиксироватьВКарточке", "fixInCard", G::Tri, "auto"),
                (
                    "ОтображатьЗаголовокВКарточке",
                    "showTitleInCard",
                    G::Tri,
                    "auto",
                ),
                ("КартинкаШапки", "lf:headerPic", G::Picture, ""),
                ("ЦветФонаЗаголовка", "lf:titleBkClr", G::Color, ""),
            ],
        ),
        "Pages" => (
            "lf:pagesData",
            vec![
                (
                    "ОтображениеСтраниц",
                    "repres",
                    G::Enum,
                    if compat < 80320 { "TabsOnTop" } else { "Auto" },
                ),
                (
                    "ИспользованиеТекущейСтроки",
                    "currentRowUse",
                    G::Enum,
                    "Auto",
                ),
            ],
        ),
        "Page" => (
            "lf:pageData",
            vec![
                ("Формат", "format", G::Text, ""),
                ("Группировка", "grouping", G::Enum, "Auto"),
                ("ВыравниваниеЭлементовИЗаголовков", "align", G::Enum, "Auto"),
                (
                    "ГоризонтальныйИнтервал",
                    "horizontalSpacing",
                    G::Enum,
                    "Auto",
                ),
                ("ВертикальныйИнтервал", "verticalSpacing", G::Enum, "Auto"),
                (
                    "ГоризонтальноеПоложениеПодчиненных",
                    "hAlign",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ВертикальноеПоложениеПодчиненных",
                    "vAlign",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ШиринаПодчиненныхЭлементов",
                    "childrenWidth",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ПоложениеЗаголовковПодчиненных",
                    "childrenTitleLocation",
                    G::Enum,
                    "Auto",
                ),
                ("ОтображатьЗаголовок", "showTitle", G::Tri, "auto"),
                (
                    "ВертикальнаяПрокруткаПриСжатии",
                    "scrollOnCompress",
                    G::Tri,
                    "auto",
                ),
                ("Картинка", "lf:pic", G::Picture, ""),
                ("ЦветФона", "lf:bkClr", G::Color, ""),
            ],
        ),
        _ => (
            "lf:usualData",
            vec![
                ("Формат", "format", G::Text, ""),
                ("ЗаголовокСвернутогоОтображения", "clsTitle", G::Text, ""),
                ("Отображение", "repres", G::Enum, "Auto"),
                (
                    "Поведение",
                    "bhv",
                    G::Enum,
                    if compat < 80320 { "Usual" } else { "Auto" },
                ),
                (
                    "ОтображениеУправления",
                    "mngRepres",
                    G::Enum,
                    "TitleHyperlink",
                ),
                ("СквозноеВыравнивание", "throughAlign", G::Enum, "Auto"),
                ("ОтображатьЗаголовок", "showTitle", G::Tri, "auto"),
                ("ОтображатьОтступСлева", "leftMargin", G::Tri, "true"),
                ("Объединенная", "united", G::Tri, "true"),
                (
                    "ИспользованиеТекущейСтроки",
                    "currentRowUse",
                    G::Enum,
                    "Auto",
                ),
                ("Группировка", "grouping", G::Enum, "Auto"),
                ("ВыравниваниеЭлементовИЗаголовков", "align", G::Enum, "Auto"),
                (
                    "ГоризонтальныйИнтервал",
                    "horizontalSpacing",
                    G::Enum,
                    "Auto",
                ),
                ("ВертикальныйИнтервал", "verticalSpacing", G::Enum, "Auto"),
                (
                    "ГоризонтальноеПоложениеПодчиненных",
                    "hAlign",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ВертикальноеПоложениеПодчиненных",
                    "vAlign",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ШиринаПодчиненныхЭлементов",
                    "childrenWidth",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ПоложениеЗаголовковПодчиненных",
                    "childrenTitleLocation",
                    G::Enum,
                    "Auto",
                ),
                (
                    "ВертикальнаяПрокруткаПриСжатии",
                    "scrollOnCompress",
                    G::Tri,
                    "auto",
                ),
                ("ЦветФона", "lf:bkClr", G::Color, ""),
            ],
        ),
    }
}

fn group_value(ex: &mut Execution, prop: &GroupProp, v: &Value, item: &str) -> Option<String> {
    let (_, name, how, _) = *prop;
    let element = |t: &str| {
        let mut out = String::new();
        leaf(&mut out, name, &[], t);
        out
    };
    Some(match (how, v) {
        (G::Tri, Value::Bool(b)) => b.to_string(),
        (G::Tri, Value::Undefined) => "auto".to_string(),
        (G::Not, Value::Bool(b)) => (!b).to_string(),
        (G::Enum | G::EnumPart, _) => {
            let (_, n) = bsl_stdlib::api::system_enum_names(v)?;
            if how == G::Enum {
                n.to_string()
            } else {
                element(n)
            }
        }
        (G::Text, Value::String(s)) => s.to_string_lossy(),
        (G::TextPart, Value::String(s)) => element(&s.to_string_lossy()),
        (G::Number, Value::Number(n)) => n.to_string(),
        (G::Color, _) => style_color_part(ex, name, v)?,
        (G::Font, _) => font_part(name, v)?,
        (G::Picture, _) => {
            let p = library_pic(ex, v, item).ok()?;
            p.strip_prefix("<lf:pic").map(|rest| {
                format!(
                    "<{name}{}",
                    rest.replace("</lf:pic>", &format!("</{name}>"))
                )
            })?
        }
        _ => return None,
    })
}

fn group_default(prop: &GroupProp) -> Option<String> {
    let (_, name, how, default) = *prop;
    match how {
        G::Color | G::Font | G::Picture => None,
        G::TextPart | G::EnumPart => {
            let mut out = String::new();
            leaf(&mut out, name, &[], default);
            Some(out)
        }
        _ => Some(default.to_string()),
    }
}

fn group_part(tag: &str, values: &[(&GroupProp, &str)], after: &str) -> String {
    let mut attrs = String::new();
    let mut inner = String::new();
    for ((_, name, _, _), v) in values {
        if name.starts_with("lf:") {
            inner.push_str(v);
        } else {
            attrs.push_str(&format!(" {name}=\""));
            escape(v, &mut attrs);
            attrs.push('"');
        }
    }
    attrs.push_str(after);
    if inner.is_empty() {
        format!("<{tag}{attrs}/>")
    } else {
        format!("<{tag}{attrs}>{inner}</{tag}>")
    }
}

fn created_group(
    ex: &mut Execution,
    out: &mut String,
    it: &ItemObject,
    id: &str,
    pid: &str,
    aid: &str,
    compat: u32,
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
                "Popup"
                    | "ButtonGroup"
                    | "CommandBar"
                    | "UsualGroup"
                    | "Pages"
                    | "Page"
                    | "ColumnGroup"
            )
        })
        .ok_or_else(|| refuse("the kind"))?;
    let (data_tag, data) = group_data(kind, compat);
    let changes = it.changes();
    let last_kind = changes.iter().rposition(|(p, _)| p == "Вид");
    let mut now: Vec<(&GroupProp, bool, String)> = Vec::new();
    enum Record<'p> {
        Kind,
        Lost,
        Of(&'p GroupProp),
    }
    let mut records: Vec<Record<'_>> = Vec::new();
    let mut before: Option<&str> = None;
    for (at, (prop, v)) in changes.iter().enumerate() {
        let again = before == Some(prop.as_str());
        if prop == "Вид" {
            if !again {
                records.push(Record::Kind);
            }
            before = Some(prop.as_str());
            continue;
        }
        if prop == "ТекущаяСтраница" && kind == "Pages" {
            continue;
        }
        let common = GROUP_COMMON.iter().find(|p| p.0 == prop);
        if common.is_none() && last_kind.is_some_and(|k| at < k) {
            if !again {
                records.push(Record::Lost);
            }
            before = Some(prop.as_str());
            continue;
        }
        let p = common
            .or_else(|| data.iter().find(|p| p.0 == prop))
            .ok_or_else(|| refuse(&format!("the property {prop}")))?;
        let text = group_value(ex, p, v, name)
            .ok_or_else(|| refuse(&format!("the value of the property {prop}")))?;
        let old = now.iter().position(|(q, _, _)| q.0 == p.0);
        let had = match old {
            Some(k) => Some(now[k].2.clone()),
            None => group_default(p),
        };
        if had.as_deref() == Some(text.as_str()) {
            continue;
        }
        match old {
            Some(k) => now[k].2 = text,
            None => now.push((p, common.is_some(), text)),
        }
        if !again {
            records.push(Record::Of(p));
        }
        before = Some(prop.as_str());
    }
    creation(out, it, GROUP_CLASS, id, pid, aid);
    let common = in_order(GROUP_COMMON, &now);
    let own: Vec<(&GroupProp, &str)> = in_order(&data, &now);
    let part_text = match kind {
        "Pages" => group_part(data_tag, &own, " clearEvents=\"true\""),
        "UsualGroup" => group_part(data_tag, &own, ""),
        _ if own.is_empty() => String::new(),
        _ => group_part(data_tag, &own, ""),
    };
    let (elements, attributes): (Vec<_>, Vec<_>) = common
        .into_iter()
        .partition(|(p, _)| p.1.starts_with("lf:"));
    let mut attrs = vec![("org", "AddedFromContext"), ("kind", kind)];
    attrs.extend(attributes.iter().map(|(p, v)| (p.1, *v)));
    let inner: String = elements
        .iter()
        .map(|(_, v)| *v)
        .chain([part_text.as_str()])
        .collect();
    part(out, "lf:group", id, &attrs, &inner);
    part(out, "lf:group", id, &[("kind", kind)], "");
    part(out, "lf:group", id, &[("org", "AddedFromContext")], "");
    for r in records {
        match r {
            Record::Kind => part(out, "lf:group", id, &[("kind", kind)], ""),
            Record::Lost => part(out, "lf:group", id, &[], ""),
            Record::Of(p) => {
                let Some((_, common, v)) = now.iter().find(|(q, _, _)| q.0 == p.0) else {
                    continue;
                };
                if !common {
                    part(
                        out,
                        "lf:group",
                        id,
                        &[],
                        &group_part(data_tag, &[(p, v)], ""),
                    );
                } else if p.1.starts_with("lf:") {
                    part(out, "lf:group", id, &[], v);
                } else {
                    part(out, "lf:group", id, &[(p.1, v)], "");
                }
            }
        }
    }
    Ok(())
}

fn in_order<'a>(
    table: &'a [GroupProp],
    now: &'a [(&GroupProp, bool, String)],
) -> Vec<(&'a GroupProp, &'a str)> {
    table
        .iter()
        .filter_map(|p| {
            let (_, _, v) = now.iter().find(|(q, _, _)| q.0 == p.0)?;
            (group_default(p).as_deref() != Some(v.as_str())).then_some((p, v.as_str()))
        })
        .collect()
}

type ButtonChange = (&'static str, Vec<(&'static str, String)>, String);

fn created_button(
    ex: &mut Execution,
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
        .filter(|k| {
            matches!(
                *k,
                "CommandBarButton" | "UsualButton" | "Hyperlink" | "CommandBarHyperlink"
            )
        })
        .ok_or_else(|| refuse("the kind"))?;
    let bool_prop = |prop: &str, default: bool| -> bool {
        match it.property(prop) {
            Some(Value::Bool(b)) => b,
            _ => default,
        }
    };
    let bool_str = |b: bool| if b { "true" } else { "false" };
    let int_prop = |prop: &str| -> i64 {
        match it.property(prop) {
            Some(Value::Number(n)) => n.trunc_to_i64_saturating(),
            _ => 0,
        }
    };
    let enum_prop =
        |prop: &str, ty: &str, default: &'static str| -> Result<&'static str, QueryError> {
            match it.property(prop) {
                None | Some(Value::Undefined) => Ok(default),
                Some(v) => enum_name(&v, ty).ok_or_else(|| refuse(&format!("the property {prop}"))),
            }
        };
    let visible = bool_prop("Видимость", true);
    let user_visible = match it.property("ПользовательскаяВидимость") {
        Some(Value::Bool(b)) => b,
        _ => true,
    };
    let title_rows = int_prop("ВысотаЗаголовка");
    let repres = enum_prop("Отображение", "ButtonRepresentation", "Auto")?;
    let group_v_align = enum_prop(
        "ВертикальноеПоложениеВГруппе",
        "ItemVerticalAlignment",
        "Auto",
    )?;
    let group_h_align = enum_prop(
        "ГоризонтальноеПоложениеВГруппе",
        "ItemHorizontalAlignment",
        "Auto",
    )?;
    let tooltip_repres = enum_prop("ОтображениеПодсказки", "TooltipRepresentation", "Auto")?;
    let shape = enum_prop("Фигура", "ButtonShape", "Auto")?;
    let shape_repres = enum_prop("ОтображениеФигуры", "ButtonShapeRepresentation", "Auto")?;
    let pic_location = enum_prop("ПоложениеКартинки", "ButtonPictureLocation", "Auto")?;
    let display_importance = enum_prop("ВажностьПриОтображении", "DisplayImportance", "Auto")?;
    let def_button = bool_prop("КнопкаПоУмолчанию", false);
    let check = bool_prop("Пометка", false);
    let skip_on_input = match it.property("ПропускатьПриВводе") {
        Some(Value::Bool(true)) => "true",
        Some(Value::Bool(false)) => "false",
        _ => "auto",
    };
    let enabled = bool_prop("Доступность", true);
    let def_item = bool_prop("АктивизироватьПоУмолчанию", false);
    let width = int_prop("Ширина");
    let height = int_prop("Высота");
    let hor_stretch = bool_prop("РастягиватьПоГоризонтали", false);
    let ver_stretch = bool_prop("РастягиватьПоВертикали", false);
    let auto_max_width = bool_prop("АвтоМаксимальнаяШирина", true);
    let max_width = int_prop("МаксимальнаяШирина");
    let min_width = int_prop("МинимальнаяШирина");
    let auto_max_height = bool_prop("АвтоМаксимальнаяВысота", true);
    let max_height = int_prop("МаксимальнаяВысота");
    let location = enum_prop(
        "ПоложениеВКоманднойПанели",
        "ButtonLocationInCommandBar",
        "Auto",
    )?;
    let cmd_uniqueness = bool_prop("УникальностьКоманды", true);
    let ricm = enum_prop(
        "ОтображениеВКонтекстномМеню",
        "RepresentationInContextMenu",
        "Auto",
    )?;

    let mut bk_clr: Option<String> = None;
    let mut txt_clr: Option<String> = None;
    let mut brd_clr: Option<String> = None;
    let mut fnt: Option<String> = None;
    let mut pic: Option<String> = None;
    let title_text = match it.property("Заголовок") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let title_xml = if !title_text.is_empty() {
        let mut t = String::new();
        leaf(&mut t, "lf:title", &[], &title_text);
        Some(t)
    } else {
        None
    };

    let mut changes: Vec<ButtonChange> = Vec::new();
    let push_change = |changes: &mut Vec<ButtonChange>,
                       bit: &'static str,
                       a: Vec<(&'static str, String)>,
                       inner: String| {
        if changes.last().is_some_and(|(last, _, _)| *last == bit) {
            return;
        }
        changes.push((bit, a, inner));
    };

    for (prop, _) in it.changes() {
        match prop.as_str() {
            "Вид" => push_change(
                &mut changes,
                "kind",
                vec![("kind", kind.to_string())],
                String::new(),
            ),
            "ИмяКоманды" => {
                let mut inner = String::new();
                leaf(&mut inner, "lf:command", &[], &command_id);
                push_change(&mut changes, "command", Vec::new(), inner);
            }
            "Видимость" => push_change(
                &mut changes,
                "visible",
                vec![("visible", bool_str(visible).to_string())],
                String::new(),
            ),
            "ПользовательскаяВидимость" => push_change(
                &mut changes,
                "userVisible",
                vec![("userVisible", bool_str(user_visible).to_string())],
                String::new(),
            ),
            "Доступность" => push_change(
                &mut changes,
                "enabled",
                vec![("enabled", bool_str(enabled).to_string())],
                String::new(),
            ),
            "Заголовок" => {
                let mut inner = String::new();
                leaf(&mut inner, "lf:title", &[], &title_text);
                push_change(&mut changes, "title", Vec::new(), inner);
            }
            "ВысотаЗаголовка" => push_change(
                &mut changes,
                "titleRowsCount",
                vec![("titleRowsCount", title_rows.to_string())],
                String::new(),
            ),
            "Отображение" => push_change(
                &mut changes,
                "repres",
                vec![("repres", repres.to_string())],
                String::new(),
            ),
            "ВертикальноеПоложениеВГруппе" => push_change(
                &mut changes,
                "groupVAlign",
                vec![("groupVAlign", group_v_align.to_string())],
                String::new(),
            ),
            "ГоризонтальноеПоложениеВГруппе" => push_change(
                &mut changes,
                "groupHAlign",
                vec![("groupHAlign", group_h_align.to_string())],
                String::new(),
            ),
            "ОтображениеПодсказки" => push_change(
                &mut changes,
                "tooltipRepres",
                vec![("tooltipRepres", tooltip_repres.to_string())],
                String::new(),
            ),
            "Фигура" => push_change(
                &mut changes,
                "shape",
                vec![("shape", shape.to_string())],
                String::new(),
            ),
            "ОтображениеФигуры" => push_change(
                &mut changes,
                "shapeRepres",
                vec![("shapeRepres", shape_repres.to_string())],
                String::new(),
            ),
            "ПоложениеКартинки" => push_change(
                &mut changes,
                "picLocation",
                vec![("picLocation", pic_location.to_string())],
                String::new(),
            ),
            "ВажностьПриОтображении" => push_change(
                &mut changes,
                "displayImportance",
                vec![("displayImportance", display_importance.to_string())],
                String::new(),
            ),
            "КнопкаПоУмолчанию" => push_change(
                &mut changes,
                "defButton",
                vec![("defButton", bool_str(def_button).to_string())],
                String::new(),
            ),
            "Пометка" => push_change(
                &mut changes,
                "check",
                vec![("check", bool_str(check).to_string())],
                String::new(),
            ),
            "ПропускатьПриВводе" => push_change(
                &mut changes,
                "skipOnInput",
                vec![("skipOnInput", skip_on_input.to_string())],
                String::new(),
            ),
            "АктивизироватьПоУмолчанию" => push_change(
                &mut changes,
                "defItem",
                vec![("defItem", bool_str(def_item).to_string())],
                String::new(),
            ),
            "Ширина" => push_change(
                &mut changes,
                "width",
                vec![("width", width.to_string())],
                String::new(),
            ),
            "Высота" => push_change(
                &mut changes,
                "height",
                vec![("height", height.to_string())],
                String::new(),
            ),
            "РастягиватьПоГоризонтали" => push_change(
                &mut changes,
                "horStretch",
                vec![("horStretch", bool_str(hor_stretch).to_string())],
                String::new(),
            ),
            "РастягиватьПоВертикали" => push_change(
                &mut changes,
                "verStretch",
                vec![("verStretch", bool_str(ver_stretch).to_string())],
                String::new(),
            ),
            "АвтоМаксимальнаяШирина" => push_change(
                &mut changes,
                "autoMaxWidth",
                vec![("autoMaxWidth", bool_str(auto_max_width).to_string())],
                String::new(),
            ),
            "МаксимальнаяШирина" => push_change(
                &mut changes,
                "maxWidth",
                vec![("maxWidth", max_width.to_string())],
                String::new(),
            ),
            "МинимальнаяШирина" => push_change(
                &mut changes,
                "minWidth",
                vec![("minWidth", min_width.to_string())],
                String::new(),
            ),
            "АвтоМаксимальнаяВысота" => push_change(
                &mut changes,
                "autoMaxHeight",
                vec![("autoMaxHeight", bool_str(auto_max_height).to_string())],
                String::new(),
            ),
            "МаксимальнаяВысота" => push_change(
                &mut changes,
                "maxHeight",
                vec![("maxHeight", max_height.to_string())],
                String::new(),
            ),
            "ПоложениеВКоманднойПанели" | "ТолькоВоВсехДействиях" => {
                push_change(
                    &mut changes,
                    "locationInCommandBar",
                    vec![("locationInCommandBar", location.to_string())],
                    String::new(),
                )
            }
            "УникальностьКоманды" => push_change(
                &mut changes,
                "commandUniqueness",
                vec![("commandUniqueness", bool_str(cmd_uniqueness).to_string())],
                String::new(),
            ),
            "ОтображениеВКонтекстномМеню" => {
                let mut inner = String::new();
                leaf(&mut inner, "lf:ricm", &[], ricm);
                push_change(&mut changes, "ricm", Vec::new(), inner);
            }
            "Картинка" => {
                let v = it.property("Картинка").unwrap_or(Value::Undefined);
                let p = library_pic(ex, &v, name)?;
                push_change(&mut changes, "pic", Vec::new(), p.clone());
                pic = Some(p);
            }
            "ЦветФона" => {
                let v = it.property("ЦветФона").unwrap_or(Value::Undefined);
                let c =
                    style_color_part(ex, "lf:bkClr", &v).ok_or_else(|| refuse("the back color"))?;
                push_change(&mut changes, "bkClr", Vec::new(), c.clone());
                bk_clr = Some(c);
            }
            "ЦветТекста" => {
                let v = it.property("ЦветТекста").unwrap_or(Value::Undefined);
                let c = style_color_part(ex, "lf:txtClr", &v)
                    .ok_or_else(|| refuse("the text color"))?;
                push_change(&mut changes, "txtClr", Vec::new(), c.clone());
                txt_clr = Some(c);
            }
            "ЦветРамки" => {
                let v = it.property("ЦветРамки").unwrap_or(Value::Undefined);
                let c = style_color_part(ex, "lf:brdClr", &v)
                    .ok_or_else(|| refuse("the border color"))?;
                push_change(&mut changes, "brdClr", Vec::new(), c.clone());
                brd_clr = Some(c);
            }
            "Шрифт" => {
                let v = it.property("Шрифт").unwrap_or(Value::Undefined);
                let f = font_part("lf:fnt", &v).ok_or_else(|| refuse("the font"))?;
                push_change(&mut changes, "fnt", Vec::new(), f.clone());
                fnt = Some(f);
            }
            "Подсказка" => {}
            other => return Err(refuse(&format!("the property {other}"))),
        }
    }

    creation(out, it, BUTTON_CLASS, id, pid, aid);
    let mut attrs: Vec<(&str, String)> = vec![
        ("org", "AddedFromContext".to_string()),
        ("kind", kind.to_string()),
    ];
    if !visible {
        attrs.push(("visible", "false".to_string()));
    }
    if !user_visible {
        attrs.push(("userVisible", "false".to_string()));
    }
    if title_rows != 0 {
        attrs.push(("titleRowsCount", title_rows.to_string()));
    }
    if repres != "Auto" {
        attrs.push(("repres", repres.to_string()));
    }
    if group_v_align != "Auto" {
        attrs.push(("groupVAlign", group_v_align.to_string()));
    }
    if group_h_align != "Auto" {
        attrs.push(("groupHAlign", group_h_align.to_string()));
    }
    if tooltip_repres != "Auto" {
        attrs.push(("tooltipRepres", tooltip_repres.to_string()));
    }
    if shape != "Auto" {
        attrs.push(("shape", shape.to_string()));
    }
    if shape_repres != "Auto" {
        attrs.push(("shapeRepres", shape_repres.to_string()));
    }
    if pic_location != "Auto" {
        attrs.push(("picLocation", pic_location.to_string()));
    }
    if display_importance != "Auto" {
        attrs.push(("displayImportance", display_importance.to_string()));
    }
    if def_button {
        attrs.push(("defButton", "true".to_string()));
    }
    if check {
        attrs.push(("check", "true".to_string()));
    }
    if skip_on_input != "auto" {
        attrs.push(("skipOnInput", skip_on_input.to_string()));
    }
    if !enabled {
        attrs.push(("enabled", "false".to_string()));
    }
    if def_item {
        attrs.push(("defItem", "true".to_string()));
    }
    if width != 0 {
        attrs.push(("width", width.to_string()));
    }
    if height != 0 {
        attrs.push(("height", height.to_string()));
    }
    if hor_stretch {
        attrs.push(("horStretch", "true".to_string()));
    }
    if ver_stretch {
        attrs.push(("verStretch", "true".to_string()));
    }
    if !auto_max_width {
        attrs.push(("autoMaxWidth", "false".to_string()));
    }
    if max_width != 0 {
        attrs.push(("maxWidth", max_width.to_string()));
    }
    if min_width != 0 {
        attrs.push(("minWidth", min_width.to_string()));
    }
    if !auto_max_height {
        attrs.push(("autoMaxHeight", "false".to_string()));
    }
    if max_height != 0 {
        attrs.push(("maxHeight", max_height.to_string()));
    }
    if location != "Auto" {
        attrs.push(("locationInCommandBar", location.to_string()));
    }
    if !cmd_uniqueness {
        attrs.push(("commandUniqueness", "false".to_string()));
    }

    let mut inner = String::new();
    leaf(&mut inner, "lf:command", &[], &command_id);
    inner.push_str("<lf:commandParam xsi:nil=\"true\"/>");
    for extra in [&bk_clr, &txt_clr, &brd_clr, &fnt, &pic, &title_xml]
        .into_iter()
        .flatten()
    {
        inner.push_str(extra);
    }
    if ricm != "Auto" {
        leaf(&mut inner, "lf:ricm", &[], ricm);
    }
    let a: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    part(out, "lf:button", id, &a, &inner);
    part(out, "lf:button", id, &[("org", "AddedFromContext")], "");
    for (_, a, inner) in &changes {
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
            Some(Value::String(s)) => s.to_string_lossy(),
            None | Some(Value::Undefined) => String::new(),
            _ => return Err(refuse("the action")),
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

fn has_surviving_bar_children(parent_name: &str, created: &[(Rc<ItemObject>, Created)]) -> bool {
    created.iter().any(|(x, _)| {
        if x.parent_name().as_deref() != Some(parent_name) {
            return false;
        }
        if x.is_type("КнопкаФормы") {
            return matches!(
                x.property("ИмяКоманды"),
                Some(Value::String(s)) if !s.to_string_lossy().is_empty()
            );
        }
        if x.is_type("ГруппаФормы") {
            return has_surviving_bar_children(x.name(), created);
        }
        false
    })
}

fn mark_subtree_handled(
    parent_name: &str,
    created: &[(Rc<ItemObject>, Created)],
    handled: &mut std::collections::HashSet<String>,
) {
    for (x, _) in created {
        if x.parent_name().as_deref() == Some(parent_name) {
            handled.insert(x.name().to_string());
            mark_subtree_handled(x.name(), created, handled);
        }
    }
}

fn collect_described_popups<'a>(
    items: &'a [Item],
    parent: Option<&'a str>,
    out: &mut Vec<(&'a Item, Option<&'a str>)>,
) {
    for item in items {
        if item.kind == form_model::ItemKind::Popup {
            out.push((item, parent));
        }
        collect_described_popups(&item.children, Some(item.name.as_str()), out);
        collect_described_popups(&item.parts, Some(item.name.as_str()), out);
    }
}

fn collect_described_button_groups<'a>(
    items: &'a [Item],
    parent: Option<&'a str>,
    out: &mut Vec<(&'a Item, Option<&'a str>)>,
) {
    for item in items {
        if item.kind == form_model::ItemKind::ButtonGroup {
            out.push((item, parent));
        }
        collect_described_button_groups(&item.children, Some(item.name.as_str()), out);
        collect_described_button_groups(&item.parts, Some(item.name.as_str()), out);
    }
}

fn find_described_item<'a>(items: &'a [Item], name: &str) -> Option<&'a Item> {
    items.iter().find_map(|i| {
        if i.name == name {
            Some(i)
        } else {
            find_described_item(&i.children, name).or_else(|| find_described_item(&i.parts, name))
        }
    })
}

fn bar_layout_children(layout: &str, bar_name: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let parent_tag = format!("<hlfl:parent>{bar_name}</hlfl:parent>");
    let mut rest = layout;
    while let Some(p_idx) = rest.find(&parent_tag) {
        let before = &rest[..p_idx];
        let after = &rest[p_idx + parent_tag.len()..];
        if let Some(item_pos) = before.rfind("<hlfl:item ") {
            let item_hdr = &before[item_pos..];
            let name = item_hdr
                .split("name=\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .unwrap_or_default()
                .to_string();
            let elem_hdr = after.split('>').next().unwrap_or_default();
            let is_tail = elem_hdr.contains("right=\"true\"");
            if !name.is_empty() {
                out.push((name, is_tail));
            }
        }
        rest = after;
    }
    out
}

type BarInserts = std::collections::BTreeMap<String, Vec<(usize, usize)>>;

fn shifted_index(inserts: &BarInserts, bar: &str, old: Option<usize>) -> Option<usize> {
    old.map(|b| {
        b + inserts.get(bar).map_or(0, |v| {
            v.iter()
                .filter(|(o, _)| *o <= b)
                .map(|(_, n)| n)
                .sum::<usize>()
        })
    })
}

fn record_inserts(
    inserts: &mut BarInserts,
    bar: &str,
    old: Option<usize>,
    start: Option<usize>,
    end: Option<usize>,
) {
    if let (Some(o), Some(a), Some(b)) = (old, start, end)
        && b > a
    {
        inserts.entry(bar.to_string()).or_default().push((o, b - a));
    }
}

fn bar_insert_index(layout: &str, items: &[Item], bar_name: &str, target: &str) -> Option<usize> {
    let old = bar_layout_children(layout, bar_name);
    if old.is_empty() {
        return None;
    }
    if let Some(bar_item) = find_described_item(items, bar_name)
        && let Some(pos) = bar_item.children.iter().position(|c| c.name == target)
    {
        let end_sep = |n: &str| format!("{n}#endSep");
        let begin_sep = |n: &str| format!("{n}#beginSep");
        for prev in bar_item.children[..pos].iter().rev() {
            if let Some(i) = old
                .iter()
                .position(|(n, tail)| (n == &prev.name || *n == end_sep(&prev.name)) && !*tail)
            {
                let ins = i + 1;
                return (ins < old.len()).then_some(ins);
            }
        }
        for next in &bar_item.children[pos + 1..] {
            if let Some(i) = old
                .iter()
                .position(|(n, _)| n == &next.name || *n == begin_sep(&next.name))
            {
                return Some(i);
            }
        }
    }
    old.iter().position(|(_, tail)| *tail)
}

fn flatten_eol(s: &str) -> String {
    s.replace("\r\n", " ").replace(['\n', '\r'], " ")
}

fn command_pic_tag(
    ex: &mut Execution,
    v: &Value,
    pictures: &std::collections::BTreeMap<String, String>,
    picmnf: &mut String,
    refuse: &dyn Fn(&str) -> QueryError,
) -> Result<String, QueryError> {
    if !bsl_stdlib::picture_bytes(v).is_none_or(|(data, _)| data.is_some()) {
        return Ok(String::new());
    }
    let (r, pname, is_std) =
        hippo_pic_ref(ex, v).ok_or_else(|| refuse("(the picture of its command)"))?;
    if !push_pic_manifest(picmnf, &r, &pname, is_std, pictures) {
        return Err(refuse("(the manifest of the picture of its command)"));
    }
    Ok(format!("<hlfl:pic {r}/>"))
}

#[allow(clippy::too_many_arguments)]
fn emit_bar_command(
    ex: &mut Execution,
    b: &ItemObject,
    parent_escaped: &str,
    index: Option<usize>,
    in_popup: bool,
    is_v85: bool,
    force_right: bool,
    commands: Option<&crate::commands::FormCommands>,
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
    post: &mut String,
    picmnf: &mut String,
) -> Result<(), QueryError> {
    let bname = b.name();
    let refuse = |what: &str| {
        QueryError::Unobserved(format!(
            "the layout of the button {bname} the code added {what}"
        ))
    };
    let command = match b.property("ИмяКоманды") {
        Some(Value::String(s)) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
        _ => return Ok(()),
    };
    let Some(cmd) = commands.and_then(|cs| cs.command(&command)) else {
        return Err(refuse("(its command)"));
    };
    let btn_title = match b.property("Заголовок") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let cmd_title = match cmd.prop("Заголовок") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let raw_title = if !btn_title.is_empty() {
        btn_title
    } else if !cmd_title.is_empty() {
        cmd_title
    } else {
        command.clone()
    };
    let title = flatten_eol(&raw_title);

    let pic = if let Some(bv) = b.property("Картинка")
        && bsl_stdlib::picture_bytes(&bv).is_none_or(|(data, _)| data.is_some())
        && hippo_pic_ref(ex, &bv).is_some()
    {
        command_pic_tag(ex, &bv, pictures, picmnf, &refuse)?
    } else if let Some(cv) = cmd.prop("Картинка") {
        command_pic_tag(ex, &cv, pictures, picmnf, &refuse)?
    } else {
        String::new()
    };
    let has_pic = !pic.is_empty();

    let btn_repres = b
        .property("Отображение")
        .and_then(|v| enum_name(&v, "ButtonRepresentation"));
    let cmd_repres = cmd
        .prop("Отображение")
        .and_then(|v| enum_name(&v, "ButtonRepresentation"));
    let eff_repres = match btn_repres {
        Some(r) if r != "Auto" => Some(r),
        _ => match cmd_repres {
            Some(r) if r != "Auto" => Some(r),
            _ => None,
        },
    };
    let repres_attr = match eff_repres {
        Some("Text") => " repres=\"Text\"",
        Some("Picture") => {
            if has_pic {
                " repres=\"Picture\""
            } else {
                " repres=\"Text\""
            }
        }
        Some("PictureAndText") => "",
        _ => {
            if in_popup {
                ""
            } else if has_pic {
                " repres=\"Picture\""
            } else {
                " repres=\"Text\""
            }
        }
    };

    let location = b
        .property("ПоложениеВКоманднойПанели")
        .and_then(|v| enum_name(&v, "ButtonLocationInCommandBar"))
        .ok_or_else(|| refuse("(its location)"))?;
    let loc_attrs = match location {
        "InAdditionalSubmenu" => {
            " important=\"false\" locationInCommandBar=\"InAdditionalSubmenu\"".to_string()
        }
        "Auto" => {
            if !is_v85 {
                " locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"".to_string()
            } else if !in_popup {
                " locationInCommandBar=\"InCommandBar\"".to_string()
            } else {
                String::new()
            }
        }
        "InCommandBarAndInAdditionalSubmenu" => {
            if is_v85 {
                " locationInCommandBar=\"InCommandBar\"".to_string()
            } else {
                " locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"".to_string()
            }
        }
        l => format!(" locationInCommandBar=\"{l}\""),
    };

    let def_btn_attr = if !is_v85
        && matches!(b.property("КнопкаПоУмолчанию"), Some(Value::Bool(true)))
    {
        " defBtn=\"true\""
    } else {
        ""
    };
    let uniq_attr = if matches!(b.property("УникальностьКоманды"), Some(Value::Bool(false)))
    {
        " commandUniqueness=\"false\""
    } else {
        ""
    };
    let right_attr = if force_right { " right=\"true\"" } else { "" };
    let hyperlink = b
        .property("Вид")
        .and_then(|v| enum_name(&v, "FormButtonType"))
        == Some("CommandBarHyperlink");
    let sticky_attr =
        if !is_v85 && !hyperlink && b.button_group_representation().as_deref() == Some("Compact") {
            " sticky=\"true\""
        } else {
            ""
        };
    let hyper_attr = if b
        .property("Вид")
        .and_then(|v| enum_name(&v, "FormButtonType"))
        == Some("CommandBarHyperlink")
    {
        " hyper=\"true\""
    } else {
        ""
    };

    let mut e_attrs = String::new();
    if matches!(b.property("Видимость"), Some(Value::Bool(false))) {
        e_attrs.push_str(" visible=\"false\"");
    }
    if !b.ancestors_visible() {
        e_attrs.push_str(" groupVisible=\"false\"");
    }
    if matches!(b.property("Доступность"), Some(Value::Bool(false))) {
        e_attrs.push_str(" enabled=\"false\"");
    }

    let idx_attr = index.map_or_else(String::new, |i| format!(" index=\"{i}\""));
    let mut bn = String::new();
    escape(bname, &mut bn);
    pre.push_str(&format!(
        "<hlfl:item name=\"{bn}\" create=\"true\"{idx_attr}><hlfl:parent>{parent_escaped}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\"{repres_attr}{def_btn_attr}{loc_attrs}{sticky_attr}{uniq_attr}{right_attr}{hyper_attr}>\
{pic}<hlfl:e formItem=\"{bn}\"{e_attrs}><hlfl:title>"
    ));
    escape_text(&title, pre);
    pre.push_str("</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");

    let tip_repres = b
        .property("ОтображениеПодсказки")
        .and_then(|v| enum_name(&v, "TooltipRepresentation"));
    if matches!(tip_repres, None | Some("Auto" | "Balloon")) {
        let btn_tip = match b.property("Подсказка") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let cmd_tip = match cmd.prop("Подсказка") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let tip = if !btn_tip.is_empty() {
            btn_tip
        } else {
            cmd_tip
        };
        if !tip.is_empty() {
            post.push_str(&format!(
                "<hlfl:item name=\"{bn}\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:tooltip>"
            ));
            escape_text(&tip, post);
            post.push_str("</hlfl:tooltip></hlfl:elem></hlfl:item>");
        }
    }
    Ok(())
}

fn emit_menu_separator(
    pre: &mut String,
    group_name: &str,
    side: &str,
    parent_escaped: &str,
    index: Option<usize>,
) {
    let mut g = String::new();
    escape(group_name, &mut g);
    let idx_attr = index.map_or_else(String::new, |i| format!(" index=\"{i}\""));
    pre.push_str(&format!(
        "<hlfl:item name=\"{g}#{side}Sep\" create=\"true\"{idx_attr}><hlfl:parent>{parent_escaped}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{g}\"/></hlfl:elem></hlfl:item>"
    ));
}

#[allow(clippy::too_many_arguments)]
fn emit_bar_children(
    ex: &mut Execution,
    container_name: &str,
    target_parent_escaped: &str,
    next_idx: &mut Option<usize>,
    in_popup: bool,
    is_v85: bool,
    created: &[(Rc<ItemObject>, Created)],
    commands: Option<&crate::commands::FormCommands>,
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
    post: &mut String,
    picmnf: &mut String,
) -> Result<(), QueryError> {
    let take_idx = |next_idx: &mut Option<usize>| -> Option<usize> {
        let cur = *next_idx;
        if let Some(i) = next_idx.as_mut() {
            *i += 1;
        }
        cur
    };
    for (child, _) in created {
        if child.parent_name().as_deref() != Some(container_name) {
            continue;
        }
        if child.is_type("ГруппаФормы") {
            let gname = child.name();
            if !has_surviving_bar_children(gname, created) {
                continue;
            }
            let kind = child
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"));
            if kind == Some("Popup") {
                let idx = take_idx(next_idx);
                emit_described_submenu_creation(
                    ex,
                    gname,
                    None,
                    Some(child),
                    target_parent_escaped,
                    idx,
                    pictures,
                    pre,
                    picmnf,
                )?;
                let mut sm = String::new();
                escape(gname, &mut sm);
                let mut no_idx = None;
                emit_bar_children(
                    ex,
                    gname,
                    &sm,
                    &mut no_idx,
                    true,
                    is_v85,
                    created,
                    commands,
                    pictures,
                    pre,
                    post,
                    picmnf,
                )?;
                continue;
            }
            if kind != Some("ButtonGroup") {
                return Err(QueryError::Unobserved(format!(
                    "the layout of the item {gname} the code added (a group in a submenu of another kind)"
                )));
            }
            let b_idx = take_idx(next_idx);
            emit_menu_separator(pre, gname, "begin", target_parent_escaped, b_idx);
            emit_bar_children(
                ex,
                gname,
                target_parent_escaped,
                next_idx,
                in_popup,
                is_v85,
                created,
                commands,
                pictures,
                pre,
                post,
                picmnf,
            )?;
            let e_idx = take_idx(next_idx);
            emit_menu_separator(pre, gname, "end", target_parent_escaped, e_idx);
            continue;
        }
        if child.is_type("КнопкаФормы") {
            if !matches!(
                child.property("ИмяКоманды"),
                Some(Value::String(s)) if !s.to_string_lossy().is_empty()
            ) {
                continue;
            }
            let idx = take_idx(next_idx);
            emit_bar_command(
                ex,
                child,
                target_parent_escaped,
                idx,
                in_popup,
                is_v85,
                false,
                commands,
                pictures,
                pre,
                post,
                picmnf,
            )?;
            continue;
        }
        return Err(QueryError::Unobserved(format!(
            "the layout of the item {} the code added in a submenu (not a button)",
            child.name()
        )));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_described_submenu_creation(
    ex: &mut Execution,
    pname_raw: &str,
    popup: Option<&Item>,
    live: Option<&ItemObject>,
    parent_escaped: &str,
    index: Option<usize>,
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
    picmnf: &mut String,
) -> Result<(), QueryError> {
    let refuse = |what: &str| {
        QueryError::Unobserved(format!(
            "the layout of the described submenu {pname_raw} {what}"
        ))
    };
    let live_title = live
        .and_then(|o| o.property("Заголовок"))
        .and_then(|v| match v {
            Value::String(s) => Some(s.to_string_lossy()),
            _ => None,
        })
        .filter(|s| !s.is_empty());
    let title = live_title
        .or_else(|| {
            popup?
                .props
                .title
                .as_ref()
                .and_then(|t| t.any())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default();

    let pic_info: Option<(String, String, bool)> = if let Some(v) =
        live.and_then(|o| o.property("Картинка"))
        && bsl_stdlib::picture_bytes(&v).is_none_or(|(data, _)| data.is_some())
        && let Some(info) = hippo_pic_ref(ex, &v)
    {
        Some(info)
    } else {
        match popup.and_then(|p| p.props.picture.as_ref()) {
            Some(form_model::PictureRef::Std(n)) => {
                let mut a = String::from("ref=\"v8ui:");
                escape(n, &mut a);
                a.push('"');
                Some((a, n.clone(), true))
            }
            Some(form_model::PictureRef::Config(n)) => {
                let mut a = String::from("t=\"false\" ref=\"v8ui:");
                escape(n, &mut a);
                a.push('"');
                Some((a, n.clone(), false))
            }
            _ => None,
        }
    };
    let pic_tag = if let Some((attrs, pic_name, is_std)) = pic_info {
        if !push_pic_manifest(picmnf, &attrs, &pic_name, is_std, pictures) {
            return Err(refuse("(its picture manifest)"));
        }
        format!("<hlfl:pic {attrs}/>")
    } else {
        String::new()
    };

    let live_repres = live
        .and_then(|o| o.property("Отображение"))
        .and_then(|v| enum_name(&v, "ButtonRepresentation"));
    let desc_repres = popup.and_then(|p| p.props.representation.as_deref());
    let eff = match live_repres {
        Some(r) if r != "Auto" => Some(r),
        _ => desc_repres.filter(|r| *r != "Auto"),
    };
    let repres_attr = match eff {
        Some("Text") => "",
        Some("Picture") if !pic_tag.is_empty() => " repres=\"Picture\"",
        Some("PictureAndText") => " repres=\"TextPicture\"",
        _ if !pic_tag.is_empty() => " repres=\"TextPicture\"",
        _ => "",
    };

    let mut e_attrs = String::new();
    if let Some(o) = live {
        if matches!(o.property("Видимость"), Some(Value::Bool(false))) {
            e_attrs.push_str(" visible=\"false\"");
        }
        if !o.ancestors_visible() {
            e_attrs.push_str(" groupVisible=\"false\"");
        }
    }
    let idx_attr = index.map_or_else(String::new, |i| format!(" index=\"{i}\""));
    let mut sn = String::new();
    escape(pname_raw, &mut sn);
    pre.push_str(&format!(
        "<hlfl:item name=\"{sn}\" create=\"true\"{idx_attr}><hlfl:parent>{parent_escaped}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Submenu\"{repres_attr}>{pic_tag}<hlfl:e formItem=\"{sn}\"{e_attrs}>"
    ));
    if !title.is_empty() {
        pre.push_str("<hlfl:title>");
        escape_text(&flatten_eol(&title), pre);
        pre.push_str("</hlfl:title>");
    }
    pre.push_str(
        "<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>",
    );
    Ok(())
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
    let root_of = |it: &ItemObject| -> (Option<String>, bool) {
        let mut parent = it.parent_name();
        let mut direct = true;
        while let Some(p) = parent.clone() {
            match created
                .iter()
                .find(|(x, _)| crate::names::same(x.name(), &p))
            {
                Some((px, _)) => {
                    parent = px.parent_name();
                    direct = false;
                }
                None => return (Some(p), direct),
            }
        }
        (None, direct)
    };
    let laid_out = |name: &str| layout.contains(&format!("name=\"{name}\""));
    let is_v85 = laid_out("ФормаВерхняяКоманднаяПанель")
        || (!layout.is_empty()
            && !layout.contains("InCommandBarAndInAdditionalSubmenu")
            && layout.contains("InCommandBar"));

    let mut parts: Vec<(usize, String, String)> = Vec::new();
    let mut handled: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut inserts = BarInserts::new();

    if body {
        let mut bgroups = Vec::new();
        collect_described_button_groups(items, None, &mut bgroups);
        let mut bg_next_idx: std::collections::BTreeMap<String, Option<usize>> =
            std::collections::BTreeMap::new();
        let mut bg_starts: std::collections::BTreeMap<String, (Option<usize>, Option<usize>)> =
            std::collections::BTreeMap::new();
        for (bg, bg_parent) in bgroups {
            let has_created = created
                .iter()
                .skip(from)
                .any(|(it, _)| root_of(it).0.as_deref() == Some(bg.name.as_str()));
            if !has_created {
                continue;
            }
            mark_subtree_handled(&bg.name, &created, &mut handled);
            if !has_surviving_bar_children(&bg.name, &created) {
                continue;
            }
            let Some(host_name) = bg_parent.or(auto_bar) else {
                continue;
            };
            if !laid_out(host_name) {
                continue;
            }
            let in_popup = find_described_item(items, host_name)
                .is_some_and(|i| i.kind == form_model::ItemKind::Popup);
            let mut host_esc = String::new();
            escape(host_name, &mut host_esc);
            let (mut pre, mut post) = (String::new(), String::new());
            let next_idx = bg_next_idx.entry(host_name.to_string()).or_insert_with(|| {
                let old = bar_insert_index(layout, items, host_name, &bg.name);
                let start = shifted_index(&inserts, host_name, old);
                bg_starts.insert(host_name.to_string(), (old, start));
                start
            });
            let already_sep = laid_out(&format!("{}#beginSep", bg.name));
            if !already_sep {
                let b_idx = *next_idx;
                if let Some(i) = next_idx.as_mut() {
                    *i += 1;
                }
                emit_menu_separator(&mut pre, &bg.name, "begin", &host_esc, b_idx);
            }
            emit_bar_children(
                ex,
                &bg.name,
                &host_esc,
                next_idx,
                in_popup,
                is_v85,
                &created,
                commands,
                pictures,
                &mut pre,
                &mut post,
                &mut picmnf,
            )?;
            if !already_sep {
                let e_idx = *next_idx;
                if let Some(i) = next_idx.as_mut() {
                    *i += 1;
                }
                emit_menu_separator(&mut pre, &bg.name, "end", &host_esc, e_idx);
            }
            parts.push((usize::MAX, pre, post));
        }
        for (host, (old, start)) in bg_starts {
            let end = bg_next_idx.get(&host).copied().flatten();
            record_inserts(&mut inserts, &host, old, start, end);
        }
    }
    {
        let mut popups = Vec::new();
        collect_described_popups(items, None, &mut popups);
        let mut bar_next_idx: std::collections::BTreeMap<String, Option<usize>> =
            std::collections::BTreeMap::new();
        let mut bar_starts: std::collections::BTreeMap<String, (Option<usize>, Option<usize>)> =
            std::collections::BTreeMap::new();
        for (popup, popup_parent) in popups {
            let has_created = created
                .iter()
                .skip(from)
                .any(|(it, _)| root_of(it).0.as_deref() == Some(popup.name.as_str()));
            if !has_created {
                continue;
            }
            mark_subtree_handled(&popup.name, &created, &mut handled);
            if !has_surviving_bar_children(&popup.name, &created) {
                continue;
            }
            let live = all.by_name(&popup.name);
            let switched_to_button_group = live.as_ref().is_some_and(|o| {
                o.property("Вид")
                    .and_then(|v| enum_name(&v, "FormGroupType"))
                    == Some("ButtonGroup")
            });
            let (mut pre, mut post) = (String::new(), String::new());
            let mut sm = String::new();
            escape(&popup.name, &mut sm);

            if switched_to_button_group {
                let bar_name = popup_parent.or(auto_bar).ok_or_else(|| {
                    QueryError::Unobserved(format!(
                        "the parent command bar of the submenu {} switched to ButtonGroup",
                        popup.name
                    ))
                })?;
                if !laid_out(bar_name) {
                    continue;
                }
                let mut bar_esc = String::new();
                escape(bar_name, &mut bar_esc);
                if laid_out(&popup.name) {
                    pre.push_str(&format!("<hlfl:item name=\"{sm}\" delete=\"true\"/>"));
                }
                let next_idx = bar_next_idx.entry(bar_name.to_string()).or_insert_with(|| {
                    let old = bar_insert_index(layout, items, bar_name, &popup.name);
                    let start = shifted_index(&inserts, bar_name, old);
                    bar_starts.insert(bar_name.to_string(), (old, start));
                    start
                });
                let b_idx = *next_idx;
                if let Some(i) = next_idx.as_mut() {
                    *i += 1;
                }
                emit_menu_separator(&mut pre, &popup.name, "begin", &bar_esc, b_idx);
                emit_bar_children(
                    ex,
                    &popup.name,
                    &bar_esc,
                    next_idx,
                    false,
                    is_v85,
                    &created,
                    commands,
                    pictures,
                    &mut pre,
                    &mut post,
                    &mut picmnf,
                )?;
                let e_idx = *next_idx;
                if let Some(i) = next_idx.as_mut() {
                    *i += 1;
                }
                emit_menu_separator(&mut pre, &popup.name, "end", &bar_esc, e_idx);
                parts.push((usize::MAX, pre, post));
                continue;
            }

            if !laid_out(&popup.name) {
                let Some(bar_name) = popup_parent.or(auto_bar) else {
                    continue;
                };
                if !laid_out(bar_name) {
                    continue;
                }
                let mut bar_esc = String::new();
                escape(bar_name, &mut bar_esc);
                let next_idx = bar_next_idx.entry(bar_name.to_string()).or_insert_with(|| {
                    let old = bar_insert_index(layout, items, bar_name, &popup.name);
                    let start = shifted_index(&inserts, bar_name, old);
                    bar_starts.insert(bar_name.to_string(), (old, start));
                    start
                });
                let sub_idx = *next_idx;
                if let Some(i) = next_idx.as_mut() {
                    *i += 1;
                }
                emit_described_submenu_creation(
                    ex,
                    &popup.name,
                    Some(popup),
                    live.as_deref(),
                    &bar_esc,
                    sub_idx,
                    pictures,
                    &mut pre,
                    &mut picmnf,
                )?;
            }
            let mut no_idx = None;
            emit_bar_children(
                ex,
                &popup.name,
                &sm,
                &mut no_idx,
                true,
                is_v85,
                &created,
                commands,
                pictures,
                &mut pre,
                &mut post,
                &mut picmnf,
            )?;
            parts.push((usize::MAX, pre, post));
        }
        for (bar, (old, start)) in bar_starts {
            let end = bar_next_idx.get(&bar).copied().flatten();
            record_inserts(&mut inserts, &bar, old, start, end);
        }
    }

    let order: Vec<String> = auto_bar
        .and_then(|b| all.by_name(b))
        .map(|b| b.child_names())
        .unwrap_or_default();
    for (it, _) in created.iter().skip(from) {
        if handled.contains(it.name()) {
            continue;
        }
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
        let (root, direct) = root_of(it);
        let in_table_bar = root.as_deref().is_some_and(|r| {
            find_described_item(items, r)
                .is_some_and(|i| i.kind == form_model::ItemKind::AutoCommandBar)
        });
        let in_named_bar = root.as_deref().is_some_and(|r| {
            find_described_item(items, r)
                .is_some_and(|i| i.kind == form_model::ItemKind::CommandBar)
        });
        let in_form_bar = root.is_some() && root.as_deref() == auto_bar;
        if in_table_bar && !in_form_bar {
            if laid_out(root.as_deref().unwrap_or("")) {
                return Err(refuse("in a command bar of a table that is laid out"));
            }
            continue;
        }
        let in_submenu = |n: &str| {
            find_described_item(items, n).is_some_and(|i| i.kind == form_model::ItemKind::Popup)
        };
        if group && direct && root.as_deref().is_some_and(in_submenu) {
            return Err(refuse("(a group in a submenu by a call)"));
        }
        if group {
            let is_button_group = it
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"))
                == Some("ButtonGroup");
            let has_items = if is_button_group {
                has_surviving_bar_children(name, &created)
            } else {
                created
                    .iter()
                    .any(|(x, _)| x.parent_name().as_deref() == Some(name))
            };
            if !has_items && (is_button_group || !in_form_bar) {
                continue;
            }
            if !in_form_bar && !in_table_bar && !in_named_bar && body {
                continue;
            }
            let is_popup = it
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"))
                == Some("Popup");
            if is_popup && direct && (in_named_bar || in_form_bar) && body {
                mark_subtree_handled(name, &created, &mut handled);
                let bar = root.as_deref().unwrap_or_default();
                if !laid_out(bar) || !has_surviving_bar_children(name, &created) {
                    continue;
                }
                let mut bar_esc = String::new();
                escape(bar, &mut bar_esc);
                let old = bar_insert_index(layout, items, bar, name);
                let idx = shifted_index(&inserts, bar, old);
                record_inserts(&mut inserts, bar, old, idx, idx.map(|i| i + 1));
                emit_described_submenu_creation(
                    ex,
                    name,
                    None,
                    Some(it),
                    &bar_esc,
                    idx,
                    pictures,
                    &mut pre,
                    &mut picmnf,
                )?;
                let mut sm = String::new();
                escape(name, &mut sm);
                let mut no_idx = None;
                emit_bar_children(
                    ex,
                    name,
                    &sm,
                    &mut no_idx,
                    true,
                    is_v85,
                    &created,
                    commands,
                    pictures,
                    &mut pre,
                    &mut post,
                    &mut picmnf,
                )?;
                parts.push((usize::MAX, pre, post));
                continue;
            }
            let is_buttons = it
                .property("Вид")
                .and_then(|v| enum_name(&v, "FormGroupType"))
                == Some("ButtonGroup");
            if is_buttons && direct && (in_named_bar || in_form_bar) && body {
                mark_subtree_handled(name, &created, &mut handled);
                let bar = root.as_deref().unwrap_or_default();
                if !laid_out(bar) || !has_surviving_bar_children(name, &created) {
                    continue;
                }
                let mut bar_esc = String::new();
                escape(bar, &mut bar_esc);
                let old = bar_insert_index(layout, items, bar, name);
                let idx = shifted_index(&inserts, bar, old);
                emit_menu_separator(&mut pre, name, "begin", &bar_esc, idx);
                let mut next = idx.map(|i| i + 1);
                emit_bar_children(
                    ex,
                    name,
                    &bar_esc,
                    &mut next,
                    false,
                    is_v85,
                    &created,
                    commands,
                    pictures,
                    &mut pre,
                    &mut post,
                    &mut picmnf,
                )?;
                emit_menu_separator(&mut pre, name, "end", &bar_esc, next);
                record_inserts(&mut inserts, bar, old, idx, next.map(|i| i + 1));
                parts.push((usize::MAX, pre, post));
                continue;
            }
            return Err(refuse(
                "(a group with items or in the command bar of the form)",
            ));
        }
        if body
            && (!in_form_bar && !in_named_bar)
            && (it
                .parent_name()
                .as_deref()
                .is_some_and(|p| p.ends_with("КонтекстноеМеню"))
                || matches!(
                    it.property("Вид")
                        .and_then(|v| enum_name(&v, "FormButtonType")),
                    Some("UsualButton" | "Hyperlink")
                ))
        {
            continue;
        }
        if !((in_form_bar || in_named_bar) && direct) {
            return Err(refuse("(a button not in a command bar)"));
        }
        let kind = it
            .property("Вид")
            .and_then(|v| enum_name(&v, "FormButtonType"));
        let location = it
            .property("ПоложениеВКоманднойПанели")
            .and_then(|v| enum_name(&v, "ButtonLocationInCommandBar"));
        if !matches!(kind, Some("UsualButton" | "CommandBarButton")) || location.is_none() {
            return Err(refuse("(a kind or a location of the button)"));
        }
        let target_bar = if in_named_bar {
            let Some(nb) = root.as_deref().filter(|r| laid_out(r)) else {
                continue;
            };
            nb
        } else if laid_out("ФормаВерхняяКоманднаяПанель") {
            "ФормаВерхняяКоманднаяПанель"
        } else if let Some(ab) = auto_bar
            && laid_out(ab)
        {
            ab
        } else {
            return Err(refuse("(the command bar of the form not laid out)"));
        };
        let mut bar_esc = String::new();
        escape(target_bar, &mut bar_esc);
        let idx = if target_bar == "ФормаВерхняяКоманднаяПанель" {
            None
        } else {
            let old = bar_insert_index(layout, items, target_bar, name);
            let idx = shifted_index(&inserts, target_bar, old);
            record_inserts(&mut inserts, target_bar, old, idx, idx.map(|i| i + 1));
            idx
        };
        emit_bar_command(
            ex,
            it,
            &bar_esc,
            idx,
            false,
            is_v85,
            target_bar == "ФормаВерхняяКоманднаяПанель",
            commands,
            pictures,
            &mut pre,
            &mut post,
            &mut picmnf,
        )?;
        let at = order.iter().position(|x| x == name).unwrap_or(usize::MAX);
        parts.push((at, pre, post));
    }
    parts.sort_by_key(|(at, _, _)| *at);
    let pre = parts.iter().map(|(_, p, _)| p.as_str()).collect();
    let post = parts.iter().map(|(_, _, q)| q.as_str()).collect();
    Ok((pre, post, picmnf))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_body_button(
    ex: &mut Execution,
    form: &crate::ServerForm,
    button_name: &str,
    parent_name: &str,
    pictures: &std::collections::BTreeMap<String, String>,
    pre: &mut String,
    post: &mut String,
    picmnf: &mut String,
) -> Result<(), QueryError> {
    let Some(all) = items_of(form) else {
        return Ok(());
    };
    let Some(b) = all.by_name(button_name) else {
        return Ok(());
    };
    let command = match b.property("ИмяКоманды") {
        Some(Value::String(s)) if !s.to_string_lossy().is_empty() => s.to_string_lossy(),
        _ => return Ok(()),
    };
    let commands = form.form.property("Команды");
    let commands = commands
        .as_ref()
        .and_then(|v| v.as_object())
        .and_then(|o| o.as_any().downcast_ref::<crate::commands::FormCommands>());
    let refuse = |what: &str| {
        QueryError::Unobserved(format!(
            "the layout of the body button {button_name} the code added {what}"
        ))
    };
    let Some(cmd) = commands.and_then(|cs| cs.command(&command)) else {
        return Err(refuse("(its command)"));
    };
    let btn_title = match b.property("Заголовок") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let cmd_title = match cmd.prop("Заголовок") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let title = flatten_eol(if !btn_title.is_empty() {
        &btn_title
    } else if !cmd_title.is_empty() {
        &cmd_title
    } else {
        &command
    });
    let btn_pic = b
        .property("Картинка")
        .map(|v| command_pic_tag(ex, &v, pictures, picmnf, &refuse))
        .transpose()?
        .unwrap_or_default();
    let pic = if !btn_pic.is_empty() {
        btn_pic
    } else if let Some(v) = cmd.prop("Картинка") {
        command_pic_tag(ex, &v, pictures, picmnf, &refuse)?
    } else {
        String::new()
    };
    let has_pic = !pic.is_empty();
    let own_repres = b
        .property("Отображение")
        .and_then(|v| enum_name(&v, "ButtonRepresentation"));
    let cmd_repres = cmd
        .prop("Отображение")
        .and_then(|v| enum_name(&v, "ButtonRepresentation"));
    let eff = match own_repres {
        Some(r) if r != "Auto" => Some(r),
        _ => cmd_repres.filter(|r| *r != "Auto"),
    };
    let mut bn = String::new();
    escape(button_name, &mut bn);
    let mut pn = String::new();
    escape(parent_name, &mut pn);
    let mut title_esc = String::new();
    escape(&title, &mut title_esc);

    let (repres_attr, middle, e_title, skip_picture) = match eff {
        Some("Picture") if has_pic => (
            " representation=\"Picture\"",
            format!("{pic}<hlfl:pictTitle>{title_esc}</hlfl:pictTitle>"),
            String::new(),
            true,
        ),
        Some("PictureAndText") if has_pic => (
            " representation=\"TextPicture\"",
            pic,
            format!("<hlfl:title>{title_esc}</hlfl:title>"),
            false,
        ),
        _ => (
            "",
            String::new(),
            format!("<hlfl:title>{title_esc}</hlfl:title>"),
            false,
        ),
    };
    let mut e_attrs = String::new();
    if matches!(b.property("Видимость"), Some(Value::Bool(false))) {
        e_attrs.push_str(" visible=\"false\"");
    }
    if matches!(b.property("Доступность"), Some(Value::Bool(false))) {
        e_attrs.push_str(" enabled=\"false\"");
    }
    pre.push_str(&format!(
        "<hlfl:item name=\"{bn}#richGroup\" create=\"true\"><hlfl:parent>{pn}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{bn}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{bn}\" create=\"true\"><hlfl:parent>{bn}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Button\"{repres_attr}>{middle}\
<hlfl:e formItem=\"{bn}\"{e_attrs}>{e_title}<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>"
    ));

    let btn_tip = match b.property("Подсказка") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let cmd_tip = match cmd.prop("Подсказка") {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    };
    let tip = if !btn_tip.is_empty() {
        btn_tip
    } else {
        cmd_tip
    };
    let skip = matches!(b.property("ПропускатьПриВводе"), Some(Value::Bool(true)))
        || (skip_picture && !matches!(b.property("ПропускатьПриВводе"), Some(Value::Bool(false))));
    if !tip.is_empty() || skip {
        post.push_str(&format!(
            "<hlfl:item name=\"{bn}\"><hlfl:elem xsi:type=\"hlfl:Button\">"
        ));
        if !tip.is_empty() {
            post.push_str("<hlfl:tooltip>");
            escape_text(&tip, post);
            post.push_str("</hlfl:tooltip>");
        }
        if skip {
            post.push_str("<hlfl:e skip=\"true\"/>");
        }
        post.push_str("</hlfl:elem></hlfl:item>");
    }
    Ok(())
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
    let mut visible: Option<String> = None;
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
            "Видимость" => {
                let a = flag(&v, "a visibility not a boolean")?;
                visible = Some(a.clone());
                changes.push((
                    vec![("visible", a)],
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
    if visible.as_deref() == Some("false") {
        whole.push(("visible", "false"));
    }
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
