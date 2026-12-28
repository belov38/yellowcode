use crate::data::{FormColl, FormRow, FormStruct, is_form_data};
use crate::form::ServerFormObject;
use bsl_stdlib::collections::{map_pairs, map_put, new_map};
use bsl_vm::{Arg, Exception, Execution, HostError, Value};

const STORAGE: &str = "ХранилищеСистемныхНастроек";
const FORM_DATA_STORAGE: &str = "ХранилищеНастроекДанныхФорм";
const CURRENT_DATA: &str = "/ТекущиеДанные";
const CURRENT_KEY: &str = "/КлючТекущихНастроекДанных";

pub(crate) fn fields_of(text: &str, cfg: &md_model::Configuration) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    let root = doc.root_element();
    for a in root
        .children()
        .filter(|n| n.tag_name().name() == "Attributes")
        .flat_map(|a| a.children().filter(|n| n.tag_name().name() == "Attribute"))
    {
        let mut fields: Vec<String> = a
            .children()
            .filter(|n| n.tag_name().name() == "Save")
            .flat_map(|s| s.children().filter(|n| n.tag_name().name() == "Field"))
            .filter_map(|f| f.text().map(|t| t.trim().to_string()))
            .collect();
        let types: Vec<&str> = a
            .children()
            .filter(|n| n.tag_name().name() == "Type")
            .flat_map(|t| t.children().filter(|n| n.tag_name().name() == "Type"))
            .filter_map(|t| t.text().map(str::trim))
            .collect();
        let keys: Option<Vec<String>> = fields.iter().map(|f| step_id(cfg, &types, f)).collect();
        if let Some(keys) = keys {
            let mut pairs: Vec<(String, String)> = keys.into_iter().zip(fields).collect();
            pairs.sort_by(|x, y| x.0.cmp(&y.0));
            fields = pairs.into_iter().map(|(_, f)| f).collect();
        }
        out.extend(fields);
    }
    out
}

pub(crate) const PROPERTIES: [(&str, &str, &str, &str); 2] = [
    (
        AUTO,
        "АвтоматическоеСохранениеДанныхФормыВНастройках",
        "AutoSaveDataInSettings",
        "autoSaveFormDataInSettings",
    ),
    (
        "СохранениеДанныхВНастройках",
        "СохранениеДанныхФормыВНастройках",
        "SaveDataInSettings",
        "saveFormDataInSettings",
    ),
];

pub(crate) const AUTO: &str = "АвтоматическоеСохранениеДанныхВНастройках";

pub(crate) fn described(text: &str) -> [String; 2] {
    let doc = xml_tree::parse(text).ok();
    PROPERTIES.map(|(_, _, tag, _)| {
        doc.as_ref()
            .and_then(|d| {
                d.root_element()
                    .children()
                    .find(|n| n.tag_name().name() == tag)
            })
            .and_then(|n| n.text())
            .map_or("DontUse", str::trim)
            .to_string()
    })
}

pub(crate) fn now(form: &ServerFormObject, property: &str) -> &'static str {
    form.prop(property)
        .and_then(|v| bsl_stdlib::api::system_enum_names(&v))
        .map_or("DontUse", |(_, n)| n)
}

pub(crate) fn unresolved_step(field: &str) -> Option<&str> {
    let (id, step) = field.split_once('/')?;
    let uuid = step.strip_prefix("0:")?;
    let digits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    (digits && brace::Guid::parse(uuid).is_some()).then_some(step)
}

fn step_id(cfg: &md_model::Configuration, types: &[&str], field: &str) -> Option<String> {
    if let Some(step) = unresolved_step(field) {
        return Some(step.to_string());
    }
    let Some((_, rest)) = field.split_once('.') else {
        return Some(String::new());
    };
    if rest.contains('.') {
        return None;
    }
    let [t] = types else {
        return None;
    };
    if *t == "v8:StandardPeriod" {
        let n = match rest {
            "Variant" | "Вариант" => "0",
            "StartDate" | "ДатаНачала" => "1",
            "EndDate" | "ДатаОкончания" => "2",
            _ => return None,
        };
        return Some(n.to_string());
    }
    let (head, name) = t.strip_prefix("cfg:")?.split_once('.')?;
    let kind = match head {
        "CatalogObject" => md_model::MdKind::Catalog,
        "ChartOfCharacteristicTypesObject" => md_model::MdKind::ChartOfCharacteristicTypes,
        "ChartOfAccountsObject" => md_model::MdKind::ChartOfAccounts,
        "DocumentObject" => md_model::MdKind::Document,
        "DataProcessorObject" => md_model::MdKind::DataProcessor,
        "ReportObject" => md_model::MdKind::Report,
        _ => return None,
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)?;
    o.children
        .iter()
        .find(|c| c.tag == md_model::ChildTag::Attribute && crate::names::same(&c.name, rest))
        .map(|c| format!("0:{}", c.id))
}

fn unobserved(ex: &mut Execution, what: &str) -> Exception {
    ex.error(HostError::not_implemented(
        "СохранениеДанныхВНастройках",
        what,
    ))
}

enum Allowed {
    Any,
    Types(Value),
    Same(bsl_vm::TypeId),
    FormData(bsl_vm::TypeId),
}

struct Field {
    key: String,
    parent: Option<Value>,
    member: String,
    value: Value,
    allowed: Allowed,
}

fn metadata_of(ex: &mut Execution, types: &[String]) -> Result<Option<Value>, Exception> {
    const KINDS: [(&str, &str); 10] = [
        ("DataProcessorObject.", "Обработка"),
        ("ReportObject.", "Отчет"),
        ("CatalogObject.", "Справочник"),
        ("DocumentObject.", "Документ"),
        (
            "ChartOfCharacteristicTypesObject.",
            "ПланВидовХарактеристик",
        ),
        ("ChartOfAccountsObject.", "ПланСчетов"),
        ("ChartOfCalculationTypesObject.", "ПланВидовРасчета"),
        ("ExchangePlanObject.", "ПланОбмена"),
        ("BusinessProcessObject.", "БизнесПроцесс"),
        ("TaskObject.", "Задача"),
    ];
    let [t] = types else {
        return Ok(None);
    };
    let Some(local) = t.strip_prefix("cfg:") else {
        return Ok(None);
    };
    let Some(full) = KINDS
        .iter()
        .find_map(|(p, kind)| local.strip_prefix(p).map(|n| format!("{kind}.{n}")))
    else {
        return Ok(None);
    };
    let md = ex.global_property("Метаданные")?;
    let found = ex.call_method(
        &md,
        "НайтиПоПолномуИмени",
        &mut [Arg::Val(Value::from(full.as_str()))],
        true,
    )?;
    Ok((!matches!(found, Value::Undefined)).then_some(found))
}

fn resolve(
    ex: &mut Execution,
    form: &ServerFormObject,
    types: &dyn Fn(&str) -> Vec<String>,
    path: &str,
) -> Result<Option<Field>, Exception> {
    let mut segs = path.split('.');
    let first = segs.next().unwrap_or("");
    let Some(root) = form.attribute(first) else {
        return Ok(None);
    };
    let rest: Vec<&str> = segs.collect();
    if rest.is_empty() {
        if is_form_data(&root)
            && let Some(plain) = crate::data::from_form(ex, &root)?
        {
            let t = plain.type_id();
            return Ok(Some(Field {
                key: first.to_string(),
                parent: None,
                member: first.to_string(),
                value: plain,
                allowed: Allowed::FormData(t),
            }));
        }
        return Ok(Some(Field {
            key: first.to_string(),
            parent: None,
            member: first.to_string(),
            value: root,
            allowed: Allowed::Any,
        }));
    }
    let mut key = first.to_string();
    let mut cur = root;
    let mut owner_types = types(first);
    let mut found = None;
    for (i, seg) in rest.iter().enumerate() {
        let Value::Object(o) = &cur else {
            return Ok(None);
        };
        let any = o.as_any();
        if any.is::<FormColl>() || any.is::<FormRow>() {
            return Err(unobserved(
                ex,
                "сохраняемое поле коллекции данных формы (колонка таблицы)",
            ));
        }
        let (name, value, allowed) = if let Some(s) = any.downcast_ref::<FormStruct>() {
            let Some((name, value)) = s
                .fields
                .snapshot()
                .into_iter()
                .find(|(n, _)| crate::names::same(n, seg))
            else {
                return Ok(None);
            };
            let Some(md) = metadata_of(ex, &owner_types)? else {
                return Err(unobserved(
                    ex,
                    "сохраняемое поле данных формы не объекта метаданных",
                ));
            };
            let attrs = ex.get_member(&md, "Реквизиты")?;
            let attr = ex.call_method(
                &attrs,
                "Найти",
                &mut [Arg::Val(Value::from(name.as_str()))],
                true,
            )?;
            if matches!(attr, Value::Undefined) {
                return Err(unobserved(
                    ex,
                    "сохраняемое поле объекта не из его реквизитов (стандартный реквизит, табличная часть)",
                ));
            }
            let t = ex.get_member(&attr, "Тип")?;
            (name, value, Allowed::Types(t))
        } else {
            let Ok(value) = ex.get_member(&cur, seg) else {
                return Ok(None);
            };
            let lang = ex.script_variant();
            let name = ex
                .runtime()
                .types()
                .member_name(cur.type_id(), seg, false, lang)
                .unwrap_or(seg)
                .to_string();
            let t = value.type_id();
            (name, value, Allowed::Same(t))
        };
        key.push('.');
        key.push_str(&name);
        if i + 1 == rest.len() {
            found = Some((name, value, allowed));
        } else {
            owner_types = Vec::new();
            cur = value;
        }
    }
    let Some((member, value, allowed)) = found else {
        return Ok(None);
    };
    if is_form_data(&value) {
        return Err(unobserved(
            ex,
            "сохраняемое поле реквизита реквизита со значением данных формы",
        ));
    }
    Ok(Some(Field {
        key,
        parent: Some(cur),
        member,
        value,
        allowed,
    }))
}

pub(crate) fn collect(
    ex: &mut Execution,
    form: &ServerFormObject,
    types: &dyn Fn(&str) -> Vec<String>,
    fields: &[String],
) -> Result<Value, Exception> {
    let map = new_map();
    for path in fields {
        let (key, value) = match resolve(ex, form, types, path)? {
            Some(f) => (f.key, f.value),
            None if !path.contains('.') && unresolved_step(path).is_none() => {
                return Err(unobserved(ex, "сохраняемое поле без реквизита формы"));
            }
            None => (String::new(), Value::Undefined),
        };
        map_put(ex, &map, Value::from(key.as_str()), value).map_err(|e| ex.call_error(e))?;
    }
    Ok(map)
}

fn object_key(name: &str, purpose: &str, suffix: &str) -> String {
    if purpose.is_empty() {
        format!("{name}{suffix}")
    } else {
        format!("{name}/{purpose}{suffix}")
    }
}

pub(crate) fn store(
    ex: &mut Execution,
    name: &str,
    purpose: &str,
    settings: Value,
) -> Result<(), Exception> {
    let storage = ex.global_property(STORAGE)?;
    for (suffix, value) in [(CURRENT_KEY, Value::Undefined), (CURRENT_DATA, settings)] {
        let mut args = [
            Arg::Val(Value::from(object_key(name, purpose, suffix).as_str())),
            Arg::Val(Value::from("")),
            Arg::Val(value),
        ];
        ex.call_method(&storage, "Сохранить", &mut args, false)?;
    }
    Ok(())
}

pub(crate) fn stored(
    ex: &mut Execution,
    name: &str,
    purpose: &str,
) -> Result<Option<Value>, Exception> {
    let storage = ex.global_property(STORAGE)?;
    let mut args = [Arg::Val(Value::from(
        object_key(name, purpose, CURRENT_KEY).as_str(),
    ))];
    let key = ex.call_method(&storage, "Загрузить", &mut args, true)?;
    let mut args = [
        Arg::Val(Value::from(
            object_key(name, purpose, CURRENT_DATA).as_str(),
        )),
        Arg::Val(Value::from("")),
    ];
    let v = ex.call_method(&storage, "Загрузить", &mut args, true)?;
    if map_pairs(&v).is_some() {
        return Ok(Some(v));
    }
    let forms = ex.global_property(FORM_DATA_STORAGE)?;
    let mut args = [Arg::Val(Value::from(name)), Arg::Val(key)];
    let v = ex.call_method(&forms, "Загрузить", &mut args, true)?;
    Ok(map_pairs(&v).is_some().then_some(v))
}

fn takes(ex: &mut Execution, allowed: &Allowed, v: &Value) -> Result<bool, Exception> {
    match allowed {
        Allowed::Any => Ok(true),
        Allowed::Same(t) | Allowed::FormData(t) => Ok(v.type_id() == *t),
        Allowed::Types(td) => {
            let list = ex.call_method(td, "Типы", &mut [], true)?;
            let n = ex.call_method(&list, "Количество", &mut [], true)?;
            if matches!(n, Value::Number(ref k) if k.is_zero()) {
                return Ok(true);
            }
            let t = ex.call_global("ТипЗнч", &mut [Arg::Val(v.clone())])?;
            let r = ex.call_method(td, "СодержитТип", &mut [Arg::Val(t)], true)?;
            Ok(matches!(r, Value::Bool(true)))
        }
    }
}

pub(crate) fn restore(
    ex: &mut Execution,
    form: &ServerFormObject,
    types: &dyn Fn(&str) -> Vec<String>,
    fields: &[String],
    settings: &Value,
) -> Result<bool, Exception> {
    let pairs = map_pairs(settings).unwrap_or_default();
    for path in fields {
        let Some(f) = resolve(ex, form, types, path)? else {
            continue;
        };
        let found = pairs
            .iter()
            .find(|(k, _)| matches!(k, Value::String(s) if s.to_string_lossy() == f.key));
        let Some((_, v)) = found else {
            continue;
        };
        if !takes(ex, &f.allowed, v)? {
            continue;
        }
        match &f.parent {
            None if matches!(f.allowed, Allowed::FormData(_)) => {
                let now = form.attribute(&f.member).unwrap_or_default();
                if crate::data::lacks_column(ex, v, &now)? {
                    return Ok(false);
                }
                form.value_to_attribute(ex, v, &f.member)
                    .map_err(|e| ex.call_error(e))?;
            }
            None => {
                form.set_attribute(&f.member, v.clone());
            }
            Some(p) => ex.set_member(p, &f.member, v.clone())?,
        }
    }
    Ok(true)
}
