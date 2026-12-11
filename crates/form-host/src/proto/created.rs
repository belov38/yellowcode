use bsl_vm::{Arg, Execution, Value};
use form_model::Item;

use super::descr::{Descr, FieldKind};
use super::query::QueryError;
use super::xml::{end, escape, leaf, open};
use crate::items::ItemsObject;

const CREATED_CLASS: &str = "fd61cb9e-92dc-4c31-950a-c5105c637e71";

const CREATED_BASE: i32 = 10_000;
const CREATED_STEP: i32 = 4;

fn id_in(items: &[Item], name: &str) -> Option<i32> {
    for i in items {
        if i.name == name {
            return Some(i.id);
        }
        if let Some(id) = id_in(&i.children, name) {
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
    let Some(td) = bsl_stdlib::type_description_of(types) else {
        return Ok(());
    };
    out.push_str("<lf:tdp>");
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
    out.push_str("</lf:tdp>");
    Ok(())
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

fn created_id(base: Option<i32>, items: &[Item], k: usize) -> i32 {
    match base {
        Some(last) => last + 1 + CREATED_STEP * k as i32,
        None => {
            let max_id = items.iter().map(|i| i.id).max().unwrap_or(0);
            max_id.max(0) + CREATED_BASE + CREATED_STEP * k as i32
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
    all.created()
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, (it, _))| crate::names::same(it.name(), name))
        .map(|(k, _)| created_id(base, items, k))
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
    for (k, (it, _)) in all.created().iter().enumerate() {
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
            out.push(created_id(base, items, k));
        }
    }
    Ok(out)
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
    for (k, (it, c)) in created.iter().enumerate().skip(from) {
        let id = created_id(base, items, k).to_string();
        let pid = c
            .parent
            .as_deref()
            .and_then(|p| id_in(items, p))
            .unwrap_or(0)
            .to_string();
        open(
            &mut out,
            "lf:elemcs",
            &[
                ("type", "0"),
                ("id", &id),
                ("pid", &pid),
                ("aid", "0"),
                ("name", it.name()),
            ],
            false,
        );
        leaf(&mut out, "lf:guid", &[], CREATED_CLASS);
        end(&mut out, "lf:elemcs");
        let kind = match it.property("Вид") {
            Some(v @ Value::Object(_)) => field_kind(&v)?,
            _ => "InputField",
        };
        open(&mut out, "lf:elemcs", &[("type", "3"), ("id", &id)], false);
        open(
            &mut out,
            "lf:field",
            &[
                ("org", "AddedFromContext"),
                ("kind", kind),
                ("clearEvents", "true"),
            ],
            false,
        );
        let path = match it.property("ПутьКДанным") {
            Some(Value::String(s)) => s.to_string_lossy(),
            _ => String::new(),
        };
        let (mut prop_part, mut name_part, mut tdp_part, mut title_part) =
            (String::new(), String::new(), String::new(), String::new());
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
            out.push_str(&prop_part);
            out.push_str(&name_part);
            out.push_str(&tdp_part);
        }
        if let Some(Value::String(t)) = it.property("Заголовок") {
            let t = t.to_string_lossy();
            if !t.is_empty() {
                leaf(&mut title_part, "lf:title", &[], &t);
                out.push_str(&title_part);
            }
        }
        let data = if kind == "LabelField" {
            "lf:textData"
        } else {
            "lf:inputData"
        };
        let data_tag = format!("<{data} clearEvents=\"true\">");
        let data_start = out.len() + data_tag.len();
        let data_end = data_start;
        out.push_str(&data_tag);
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
        let choice_part = out[data_start..].to_string();
        if out.len() == data_end {
            out.truncate(out.len() - 1);
            out.push_str("/>");
        } else {
            out.push_str(&format!("</{data}>"));
        }
        end(&mut out, "lf:field");
        end(&mut out, "lf:elemcs");
        let empty = format!("<{data}/>");
        let mut again = |inner: &str, data_part: &str| {
            open(&mut out, "lf:elemcs", &[("type", "3"), ("id", &id)], false);
            out.push_str(inner);
            out.push_str(data_part);
            out.push_str("</lf:field>");
            end(&mut out, "lf:elemcs");
        };
        again("<lf:field org=\"AddedFromContext\">", &empty);
        again(&format!("<lf:field kind=\"{kind}\">"), &empty);
        for part in [&title_part, &prop_part, &tdp_part, &name_part] {
            if !part.is_empty() {
                again(&format!("<lf:field>{part}"), &empty);
            }
        }
        if !choice_part.is_empty() {
            again("<lf:field>", &format!("<{data}>{choice_part}</{data}>"));
        }
    }
    Ok(out)
}
