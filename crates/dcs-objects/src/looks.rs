use crate::compose::{SetField, elements, enum_name, fold, get, is, no, used};
use crate::field::{Kind, path_of};
use bsl_vm::{Arg, CallError, CallResult, Execution, Value};
use sheet_doc::model::{Format, FormatItem};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(crate) struct Test {
    pub column: String,
    kind: &'static str,
    value: Value,
}

#[derive(Clone, Debug)]
pub(crate) struct ItemLooks {
    fields: Vec<String>,
    pub tests: Vec<Test>,
    in_group: bool,
    in_header: bool,
    colors: Vec<(&'static str, String)>,
    pub format: Option<String>,
    pub text: Option<String>,
}

impl ItemLooks {
    fn has(&self, path: &str) -> bool {
        self.fields.iter().any(|f| fold(f) == fold(path))
    }

    pub(crate) fn heads(&self, path: &str) -> bool {
        self.in_header && self.tests.is_empty() && self.has(path)
    }

    pub(crate) fn shows(&self, path: &str) -> bool {
        self.in_group && self.has(path)
    }

    pub(crate) fn over(&self, f: &Rc<Format>) -> Rc<Format> {
        let made = self.colored(f);
        let Some(own) = &self.format else {
            return made;
        };
        let look = crate::table::format_of(&crate::table::Look {
            format: Some(own.clone()),
            ..Default::default()
        });
        let mut items = made.items.clone();
        items.retain(|(n, _)| n != "format");
        items.extend(look.items.iter().filter(|(n, _)| n == "format").cloned());
        Rc::new(Format { items })
    }

    pub(crate) fn colored(&self, f: &Rc<Format>) -> Rc<Format> {
        const AFTER_TEXT: [&str; 6] = [
            "backColor",
            "textPlacement",
            "indent",
            "columnSizeChange",
            "format",
            "mask",
        ];
        let mut items = f.items.clone();
        for (name, xml) in &self.colors {
            let made = FormatItem::Raw(xml.clone());
            if let Some((_, old)) = items.iter_mut().find(|(n, _)| n == name) {
                *old = made;
                continue;
            }
            let after = match *name {
                "textColor" => &AFTER_TEXT[..],
                _ => &AFTER_TEXT[1..],
            };
            let at = items
                .iter()
                .position(|(n, _)| after.contains(&n.as_str()))
                .unwrap_or(items.len());
            items.insert(at, ((*name).to_string(), made));
        }
        Rc::new(Format { items })
    }
}

pub(crate) fn text_of(
    ex: &mut Execution,
    of: &[&ItemLooks],
    path: &str,
    v: &Value,
) -> CallResult<Option<String>> {
    let mine = || of.iter().rev().filter(|l| l.shows(path));
    if let Some(t) = mine().find_map(|l| l.text.clone()) {
        return Ok(Some(t));
    }
    let Some(f) = mine().find_map(|l| l.format.clone()) else {
        return Ok(None);
    };
    let mut args = [Arg::Val(v.clone()), Arg::Val(Value::from(f.as_str()))];
    let shown = ex.call_global("Формат", &mut args)?;
    Ok(Some(ex.present(&shown)?.to_string_lossy()))
}

pub(crate) fn filter_paths(ex: &mut Execution, settings: &Value) -> CallResult<Vec<String>> {
    let mut out = Vec::new();
    for a in elements(ex, settings, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        for f in elements(ex, &a, "Отбор")? {
            if used(ex, &f)? && is(&f, "DataCompositionFilterItem") {
                out.extend(path_of(&get(ex, &f, "ЛевоеЗначение")?, Kind::Field));
            }
        }
    }
    Ok(out)
}

pub(crate) fn of_records(
    ex: &mut Execution,
    settings: &Value,
    fields: &[SetField],
    shown: &[String],
    taken: &dyn Fn(&str) -> bool,
    foreign: &dyn Fn(&str) -> bool,
) -> CallResult<Vec<ItemLooks>> {
    let mut out = Vec::new();
    for a in elements(ex, settings, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        match item(ex, &a, fields, taken)? {
            Some(l) if shown.iter().any(|s| l.has(s)) => out.push(l),
            Some(_) => {}
            None if elsewhere(ex, &a, foreign)? => {}
            None if of_texts(ex, &a)? => return Err(texts_left_out()),
            None => {
                eprintln!(
                    "yellowcode: warning: a report: an item of the conditional appearance is left without effect"
                );
            }
        }
    }
    Ok(out)
}

fn texts_left_out() -> CallError {
    no("условное оформление с Текст или Формат над детальными записями")
}

fn elsewhere(ex: &mut Execution, a: &Value, foreign: &dyn Fn(&str) -> bool) -> CallResult<bool> {
    let mut any = false;
    for f in elements(ex, a, "Поля")? {
        if used(ex, &f)? {
            let path = path_of(&get(ex, &f, "Поле")?, Kind::Field).unwrap_or_default();
            if !foreign(&path) {
                return Ok(false);
            }
            any = true;
        }
    }
    Ok(any)
}

fn of_texts(ex: &mut Execution, a: &Value) -> CallResult<bool> {
    for p in elements(ex, a, "Оформление")? {
        if used(ex, &p)? {
            let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
            if matches!(name.as_str(), "Формат" | "Текст" | "Format" | "Text") {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(crate) fn no_texts(
    ex: &mut Execution,
    settings: &Value,
    foreign: &dyn Fn(&str) -> bool,
) -> CallResult<()> {
    for a in elements(ex, settings, "УсловноеОформление")? {
        if used(ex, &a)? && of_texts(ex, &a)? && !elsewhere(ex, &a, foreign)? {
            return Err(texts_left_out());
        }
    }
    Ok(())
}

fn item(
    ex: &mut Execution,
    a: &Value,
    fields: &[SetField],
    taken: &dyn Fn(&str) -> bool,
) -> CallResult<Option<ItemLooks>> {
    let mut paths = Vec::new();
    for f in elements(ex, a, "Поля")? {
        if used(ex, &f)? {
            paths.push(path_of(&get(ex, &f, "Поле")?, Kind::Field).unwrap_or_default());
        }
    }
    if paths.is_empty() || paths.iter().any(|p| taken(p)) {
        return Ok(None);
    }
    let mut tests = Vec::new();
    for f in elements(ex, a, "Отбор")? {
        if !used(ex, &f)? {
            continue;
        }
        if !is(&f, "DataCompositionFilterItem") {
            return Ok(None);
        }
        let left = path_of(&get(ex, &f, "ЛевоеЗначение")?, Kind::Field).unwrap_or_default();
        let value = get(ex, &f, "ПравоеЗначение")?;
        let kind = enum_name(&get(ex, &f, "ВидСравнения")?).unwrap_or_default();
        let field = fields.iter().find(|x| fold(&x.path) == fold(&left));
        let known = matches!(kind, "Equal" | "NotEqual" | "Filled" | "NotFilled");
        let (Some(field), true, false, None) =
            (field, known, taken(&left), path_of(&value, Kind::Field))
        else {
            return Ok(None);
        };
        tests.push(Test {
            column: field.column.clone(),
            kind,
            value,
        });
    }
    let mut colors = Vec::new();
    let (mut format, mut text) = (None, None);
    for p in elements(ex, a, "Оформление")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let element = match name.as_str() {
            "ЦветТекста" => "textColor",
            "ЦветФона" => "backColor",
            "ЦветГраницы" => "borderColor",
            "Формат" | "Текст" => {
                let v = get(ex, &p, "Значение")?;
                let v = Some(ex.present(&v)?.to_string_lossy());
                if name == "Формат" {
                    format = v
                } else {
                    text = v
                }
                continue;
            }
            _ => return Ok(None),
        };
        let v = get(ex, &p, "Значение")?;
        let Some(xml) = crate::compose::color_element(ex, &p, &v, element)? else {
            return Ok(None);
        };
        colors.push((element, xml));
    }
    let mut use_in =
        |name: &str| -> CallResult<bool> { Ok(enum_name(&get(ex, a, name)?) != Some("DontUse")) };
    let (in_group, in_header) = (use_in("UseInGroup")?, use_in("UseInFieldsHeader")?);
    let any = !colors.is_empty() || format.is_some() || text.is_some();
    Ok(any.then_some(ItemLooks {
        fields: paths,
        tests,
        in_group,
        in_header,
        colors,
        format,
        text,
    }))
}

pub(crate) fn keeps(
    ex: &mut Execution,
    l: &ItemLooks,
    read: &mut dyn FnMut(&mut Execution, &str) -> CallResult<Value>,
) -> CallResult<bool> {
    for t in &l.tests {
        let v = read(ex, &t.column)?;
        if matches!(v, Value::Null) {
            if t.kind == "NotFilled" {
                continue;
            }
            return Ok(false);
        }
        let ok = match t.kind {
            "Equal" => bsl_vm::ops::equal(&v, &t.value),
            "NotEqual" => !bsl_vm::ops::equal(&v, &t.value),
            kind => {
                let filled = matches!(v, Value::Bool(_)) || !crate::compose::none_given(&v);
                filled == (kind == "Filled")
            }
        };
        if !ok {
            return Ok(false);
        }
    }
    Ok(true)
}
