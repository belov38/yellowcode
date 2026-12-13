use crate::form::ServerFormObject;
use bsl_stdlib::collections::{map_pairs, map_put, new_map};
use bsl_vm::{Arg, Exception, Execution, HostError, Value};

const STORAGE: &str = "ХранилищеСистемныхНастроек";
const CURRENT_DATA: &str = "/ТекущиеДанные";
const CURRENT_KEY: &str = "/КлючТекущихНастроекДанных";

pub(crate) fn fields_of(text: &str) -> Option<Vec<String>> {
    let doc = roxmltree::Document::parse(text).ok()?;
    let root = doc.root_element();
    let auto = root
        .children()
        .find(|n| n.tag_name().name() == "AutoSaveDataInSettings")
        .and_then(|n| n.text())
        .is_some_and(|t| t.trim() == "Use");
    if !auto {
        return None;
    }
    let fields = root
        .children()
        .filter(|n| n.tag_name().name() == "Attributes")
        .flat_map(|a| a.children().filter(|n| n.tag_name().name() == "Attribute"))
        .flat_map(|a| a.children().filter(|n| n.tag_name().name() == "Save"))
        .flat_map(|s| s.children().filter(|n| n.tag_name().name() == "Field"))
        .filter_map(|f| f.text().map(|t| t.trim().to_string()))
        .collect();
    Some(fields)
}

fn unobserved(ex: &mut Execution, what: &str) -> Exception {
    ex.error(HostError::not_implemented(
        "СохранениеДанныхВНастройках",
        what,
    ))
}

fn plain<'a>(ex: &mut Execution, fields: &'a [String]) -> Result<Vec<&'a str>, Exception> {
    let mut out = Vec::with_capacity(fields.len());
    for f in fields {
        if f.contains('.') {
            return Err(unobserved(
                ex,
                "сохраняемое поле реквизита реквизита формы (Объект.Реквизит)",
            ));
        }
        out.push(f.as_str());
    }
    Ok(out)
}

pub(crate) fn collect(
    ex: &mut Execution,
    form: &ServerFormObject,
    fields: &[String],
) -> Result<Value, Exception> {
    let map = new_map();
    for name in plain(ex, fields)? {
        let Some(v) = form.attribute(name) else {
            return Err(unobserved(ex, "сохраняемое поле без реквизита формы"));
        };
        map_put(ex, &map, Value::from(name), v).map_err(|e| ex.call_error(e))?;
    }
    Ok(map)
}

pub(crate) fn store(ex: &mut Execution, name: &str, settings: Value) -> Result<(), Exception> {
    let storage = ex.global_property(STORAGE)?;
    for (suffix, value) in [(CURRENT_KEY, Value::Undefined), (CURRENT_DATA, settings)] {
        let mut args = [
            Arg::Val(Value::from(format!("{name}{suffix}").as_str())),
            Arg::Val(Value::from("")),
            Arg::Val(value),
        ];
        ex.call_method(&storage, "Сохранить", &mut args, false)?;
    }
    Ok(())
}

pub(crate) fn stored(ex: &mut Execution, name: &str) -> Result<Option<Value>, Exception> {
    let storage = ex.global_property(STORAGE)?;
    let mut args = [
        Arg::Val(Value::from(format!("{name}{CURRENT_DATA}").as_str())),
        Arg::Val(Value::from("")),
    ];
    let v = ex.call_method(&storage, "Загрузить", &mut args, true)?;
    if matches!(v, Value::Undefined) {
        return Ok(None);
    }
    if map_pairs(&v).is_none() {
        return Err(unobserved(ex, "сохранённые данные формы не соответствие"));
    }
    Ok(Some(v))
}

pub(crate) fn restore(
    ex: &mut Execution,
    form: &ServerFormObject,
    fields: &[String],
    settings: &Value,
) -> Result<(), Exception> {
    let names = plain(ex, fields)?;
    let pairs = map_pairs(settings).unwrap_or_default();
    for name in names {
        let found = pairs
            .iter()
            .find(|(k, _)| matches!(k, Value::String(s) if s.to_string_lossy() == name));
        if let Some((_, v)) = found {
            form.set_attribute(name, v.clone());
        }
    }
    Ok(())
}
