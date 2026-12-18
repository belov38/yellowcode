use crate::node::{Node, SCHEMA_PROP, SOURCE_PROP, rc_of_obj, unique_user_setting_sources};
use bsl_vm::{CallResult, Execution, HostError, Value};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickKind {
    Parameter { always: bool, deny_incomplete: bool },
    Filter { comparison: bool },
    Structure,
    FilterAll,
    StructureAll,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSetting {
    pub index: usize,
    pub kind: QuickKind,
    pub title: String,
    pub named_field: Option<String>,
}

fn refuse(what: &str) -> bsl_vm::CallError {
    HostError::not_implemented("КомпоновщикНастроекКомпоновкиДанных", what).into()
}

fn node(v: &Value) -> Option<Rc<Node>> {
    v.as_object().and_then(rc_of_obj)
}

fn text(n: &Node, en: &str) -> String {
    match n.prop_value(en) {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

fn enum_name(n: &Node, en: &str) -> Option<&'static str> {
    n.prop_value(en)
        .as_ref()
        .and_then(bsl_stdlib::enums::as_enum_value)
        .map(|e| e.name_en())
}

pub(crate) fn title_of_name(name: &str) -> String {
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

fn data_set_field(sets: &Rc<Node>, path: &str) -> Option<Rc<Node>> {
    let key = bsl_prim::fold_name(path);
    for set in sets.items_rc() {
        if let Some(f) = set.child("Fields").and_then(|fields| {
            fields
                .items_rc()
                .into_iter()
                .find(|f| bsl_prim::fold_name(&text(f, "DataPath")) == key)
        }) {
            return Some(f);
        }
        if let Some(f) = set
            .child("Items")
            .and_then(|inner| data_set_field(&inner, path))
        {
            return Some(f);
        }
    }
    None
}

pub fn quick_settings(ex: &mut Execution, composer: &Value) -> CallResult<Vec<QuickSetting>> {
    ex.get_member(composer, "ПользовательскиеНастройки")?;
    let Some(c) = node(composer) else {
        return Ok(Vec::new());
    };
    let Some(settings) = c.child("Settings") else {
        return Ok(Vec::new());
    };
    let schema = c
        .child(SOURCE_PROP)
        .and_then(|source| source.child(SCHEMA_PROP));
    let mut out = Vec::new();
    for (index, s) in unique_user_setting_sources(&settings)
        .into_iter()
        .enumerate()
    {
        if enum_name(&s, "ViewMode").is_some_and(|m| m != "QuickAccess") {
            continue;
        }
        let presentation = text(&s, "UserSettingPresentation");
        let mut named = None;
        let (kind, title) = match s.key() {
            "DataCompositionSettingsParameterValue" => {
                let name = s
                    .prop_value("Parameter")
                    .and_then(|p| crate::field::path_of(&p, crate::field::Kind::Parameter))
                    .unwrap_or_default();
                let p = schema
                    .as_ref()
                    .and_then(|sc| sc.child("Parameters"))
                    .and_then(|ps| {
                        ps.items_rc().into_iter().find(|p| {
                            bsl_prim::fold_name(&text(p, "Name")) == bsl_prim::fold_name(&name)
                        })
                    })
                    .ok_or_else(|| {
                        refuse(&format!(
                            "пользовательская настройка параметра {name} без параметра схемы"
                        ))
                    })?;
                let title = if !presentation.is_empty() {
                    presentation
                } else {
                    match text(&p, "Title") {
                        t if t.is_empty() => title_of_name(&name),
                        t => t,
                    }
                };
                let always = enum_name(&p, "Use") == Some("Always");
                let deny_incomplete = matches!(
                    p.prop_value("DenyIncompleteValues"),
                    Some(Value::Bool(true))
                );
                (
                    QuickKind::Parameter {
                        always,
                        deny_incomplete,
                    },
                    title,
                )
            }
            "DataCompositionFilterItem" => {
                let path = s
                    .prop_value("LeftValue")
                    .as_ref()
                    .and_then(crate::field::field_path)
                    .unwrap_or_default();
                if path.contains('.') || path.is_empty() {
                    return Err(refuse(&format!(
                        "пользовательская настройка отбора по полю {path}"
                    )));
                }
                let field = schema
                    .as_ref()
                    .and_then(|sc| sc.child("DataSets"))
                    .and_then(|sets| data_set_field(&sets, &path))
                    .ok_or_else(|| {
                        refuse(&format!(
                            "пользовательская настройка отбора по полю {path} без поля схемы"
                        ))
                    })?;
                let title = match text(&field, "Title") {
                    _ if !presentation.is_empty() => presentation,
                    t if t.is_empty() => {
                        named = Some(path.clone());
                        title_of_name(&path)
                    }
                    t => t,
                };
                let comparison = enum_name(&s, "ComparisonType").is_some_and(|c| c != "Equal");
                (QuickKind::Filter { comparison }, title)
            }
            "DataCompositionGroup"
            | "DataCompositionTableGroup"
            | "DataCompositionChartGroup"
            | "DataCompositionTable"
            | "DataCompositionChart"
                if !presentation.is_empty() =>
            {
                (QuickKind::Structure, presentation)
            }
            "DataCompositionFilter" if presentation.is_empty() => {
                (QuickKind::FilterAll, "Отбор".to_string())
            }
            "DataCompositionSettingStructureItemCollection" if presentation.is_empty() => {
                (QuickKind::StructureAll, "Группировка".to_string())
            }
            other => {
                return Err(refuse(&format!(
                    "пользовательская настройка {other} в быстром доступе"
                )));
            }
        };
        out.push(QuickSetting {
            index,
            kind,
            title,
            named_field: named,
        });
    }
    Ok(out)
}
