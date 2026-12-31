use std::collections::{BTreeMap, BTreeSet};

use bsl_vm::{Arg, Execution, Value};
use md_model::{Configuration, MdKind, MdObject};
use roxmltree::{Document, Node};

use super::xml::{leaf, open};

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";

const NOT_LAID_OUT: &[&str] = &[
    "extTooltipRef",
    "searchStringRepresentationRef",
    "searchControlRef",
    "viewStatusRepresentationRef",
    "navigator",
];

const ADDITIONS: &[&str] = &[
    "searchStringRepresentationRef",
    "viewStatusRepresentationRef",
    "searchControlRef",
];

fn content(o: &MdObject) -> Vec<String> {
    match o.prop("Content") {
        Some(md_model::Value::RefList(r)) => r.iter().map(|x| x.name.clone()).collect(),
        _ => Vec::new(),
    }
}

fn on(ex: &mut Execution, name: &str, params: &Value) -> bool {
    let call = |ex: &mut Execution, with: bool| {
        let mut args = vec![Arg::Val(Value::from(name))];
        if with {
            args.push(Arg::Val(params.clone()));
        }
        ex.call_global("ПолучитьФункциональнуюОпцию", &mut args)
    };
    let given = !matches!(params, Value::Undefined);
    let r = match call(ex, given) {
        Err(_) if given => call(ex, false),
        r => r,
    };
    !matches!(r, Ok(Value::Bool(false)))
}

pub(crate) fn no_right(
    cfg: &Configuration,
    ex: &mut Execution,
    full: &str,
    params: &Value,
) -> Option<String> {
    covering(cfg, full).into_iter().find(|name| {
        let mut args = vec![Arg::Val(Value::from(name.as_str()))];
        if !matches!(params, Value::Undefined) {
            args.push(Arg::Val(params.clone()));
        }
        let mut r = ex.call_global("ПолучитьФункциональнуюОпцию", &mut args);
        if r.is_err() && args.len() > 1 {
            args.truncate(1);
            r = ex.call_global("ПолучитьФункциональнуюОпцию", &mut args);
        }
        matches!(r, Err(e) if super::exc_text(&e).contains("без права Чтение"))
    })
}

fn form_owner<'c>(cfg: &'c Configuration, form_id: &str) -> Option<(brace::Guid, &'c MdObject)> {
    let uuid = form_id.strip_prefix("urn:form:md:0:")?;
    cfg.objects.iter().find_map(|o| {
        o.forms
            .iter()
            .find(|f| f.id.to_string() == uuid)
            .map(|f| (f.id, o))
    })
}

fn options(cfg: &Configuration) -> Vec<(String, Vec<String>)> {
    cfg.objects
        .iter()
        .filter(|o| o.kind == MdKind::FunctionalOption)
        .map(|o| (o.name.clone(), content(o)))
        .filter(|(_, c)| !c.is_empty())
        .collect()
}

pub(crate) fn covering(cfg: &Configuration, full: &str) -> Vec<String> {
    options(cfg)
        .into_iter()
        .filter(|(_, c)| c.iter().any(|x| x == full))
        .map(|(n, _)| n)
        .collect()
}

pub(crate) fn of_object(cfg: &Configuration, kind: MdKind, name: &str) -> Vec<String> {
    covering(cfg, &format!("{}.{name}", kind.as_str()))
}

pub(crate) fn all_off(ex: &mut Execution, names: &[String], params: &Value) -> bool {
    !names.is_empty() && names.iter().all(|n| !on(ex, n, params))
}

pub(crate) fn common_on(
    cfg: &Configuration,
    ex: &mut Execution,
    form_id: &str,
) -> Option<(String, String)> {
    let (id, _) = form_owner(cfg, form_id)?;
    let text = super::descr::form_xml_text(cfg, id)?;
    let commands = super::elements::added_commands(&text)
        .into_iter()
        .filter(|a| !a.auto)
        .map(|a| a.command)
        .filter(|c| c.starts_with(super::autoitems::COMMON_COMMAND));
    for c in commands {
        if let Some(o) = covering(cfg, &c)
            .into_iter()
            .find(|o| on(ex, o, &Value::Undefined))
        {
            return Some((c, o));
        }
    }
    None
}

pub(crate) fn hidden(
    cfg: &Configuration,
    ex: &mut Execution,
    form_id: &str,
    params: &Value,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let options = options(cfg);
    let any_option = cfg
        .objects
        .iter()
        .any(|o| o.kind == MdKind::FunctionalOption);
    if !any_option {
        return out;
    }
    if let Some(g) = super::generated::of_urn(cfg, form_id) {
        if g.kind == super::generated::GenKind::List {
            let names = of_object(cfg, g.object.kind, &g.object.name);
            if all_off(ex, &names, params) {
                out.insert("Список".to_string());
            }
        }
        return out;
    }
    let Some((id, owner)) = form_owner(cfg, form_id) else {
        return out;
    };
    let Some(desc) = super::descr::form_desc(cfg, id) else {
        return out;
    };
    let form_text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let mut cache: BTreeMap<String, bool> = BTreeMap::new();
    let all_off_cached =
        |ex: &mut Execution, cache: &mut BTreeMap<String, bool>, names: &[String]| -> bool {
            !names.is_empty()
                && names
                    .iter()
                    .all(|n| !*cache.entry(n.clone()).or_insert_with(|| on(ex, n, params)))
        };
    let mut hidden_attrs: BTreeSet<String> = BTreeSet::new();
    let mut list_prefixes: Vec<(String, String)> = Vec::new();
    if form_text.contains("FunctionalOptions")
        && let Ok(doc) = xml_tree::parse(&form_text)
    {
        for attr in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "Attribute")
        {
            let Some(name) = attr.attribute("name") else {
                continue;
            };
            let Some(fo_node) = attr
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "FunctionalOptions")
            else {
                continue;
            };
            let names: Vec<String> = fo_node
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "Item")
                .filter_map(|c| c.text().map(str::trim))
                .filter(|t| !t.is_empty())
                .map(|t| t.strip_prefix("FunctionalOption.").unwrap_or(t).to_string())
                .collect();
            if all_off_cached(ex, &mut cache, &names) {
                hidden_attrs.insert(bsl_prim::fold_name(name));
            }
        }
    }
    let mut off_commands: BTreeSet<String> = BTreeSet::new();
    if form_text.contains("FunctionalOptions")
        && let Ok(doc) = xml_tree::parse(&form_text)
    {
        for cmd in doc.descendants().filter(|n| {
            n.tag_name().name() == "Command"
                && n.parent_element()
                    .is_some_and(|p| p.tag_name().name() == "Commands")
        }) {
            let Some(name) = cmd.attribute("name") else {
                continue;
            };
            let Some(fo_node) = cmd
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "FunctionalOptions")
            else {
                continue;
            };
            let names: Vec<String> = fo_node
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "Item")
                .filter_map(|c| c.text().map(str::trim))
                .filter(|t| !t.is_empty())
                .map(|t| t.strip_prefix("FunctionalOption.").unwrap_or(t).to_string())
                .collect();
            if all_off_cached(ex, &mut cache, &names) {
                off_commands.insert(bsl_prim::fold_name(name));
            }
        }
    }
    if !off_commands.is_empty() {
        let mut stack: Vec<&form_model::Item> = desc
            .items
            .iter()
            .chain(desc.auto_command_bar.iter())
            .collect();
        while let Some(it) = stack.pop() {
            stack.extend(it.children.iter().chain(it.parts.iter()));
            if let Some(c) = it.props.command_name.as_deref()
                && let Some(name) = c.strip_prefix("Form.Command.")
                && off_commands.contains(&bsl_prim::fold_name(name))
            {
                out.insert(it.name.clone());
            }
        }
    }
    for attr in &desc.attributes {
        if !attr.ty.types.iter().any(|t| t == "cfg:DynamicList") {
            continue;
        }
        let la = super::dlist::list_attr(&form_text, &attr.name);
        let Some(mt) = la.main_table.as_deref() else {
            continue;
        };
        let Some(obj) = super::dlist::table_object(cfg, mt) else {
            continue;
        };
        let names = of_object(cfg, obj.kind, &obj.name);
        if all_off_cached(ex, &mut cache, &names) {
            hidden_attrs.insert(bsl_prim::fold_name(&attr.name));
        } else {
            list_prefixes.push((
                bsl_prim::fold_name(&attr.name),
                format!("{}.{}", obj.kind.as_str(), obj.name),
            ));
        }
    }
    if !hidden_attrs.is_empty() || !list_prefixes.is_empty() {
        let mut stack: Vec<&form_model::Item> = desc.items.iter().collect();
        while let Some(it) = stack.pop() {
            stack.extend(it.children.iter());
            let Some(path) = it.props.data_path.as_deref() else {
                continue;
            };
            let mut parts = path.split('.');
            let Some(head) = parts.next() else {
                continue;
            };
            let head_folded = bsl_prim::fold_name(head);
            if hidden_attrs.contains(&head_folded) {
                out.insert(it.name.clone());
                continue;
            }
            if let Some(field) = parts.next()
                && parts.next().is_none()
                && let Some((_, prefix)) = list_prefixes.iter().find(|(a, _)| *a == head_folded)
            {
                let full = format!("{prefix}.Attribute.{field}");
                let names: Vec<String> = options
                    .iter()
                    .filter(|(_, c)| c.contains(&full))
                    .map(|(n, _)| n.clone())
                    .collect();
                if all_off_cached(ex, &mut cache, &names) {
                    out.insert(it.name.clone());
                }
            }
        }
    }
    {
        let off_type = |ex: &mut Execution, cache: &mut BTreeMap<String, bool>, t: &str| -> bool {
            let Some((word, name)) = t.strip_prefix("cfg:").and_then(|t| t.split_once('.')) else {
                return false;
            };
            let kind = match word {
                "CatalogRef" => MdKind::Catalog,
                "DocumentRef" => MdKind::Document,
                "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
                "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
                "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
                "ExchangePlanRef" => MdKind::ExchangePlan,
                "BusinessProcessRef" => MdKind::BusinessProcess,
                "TaskRef" => MdKind::Task,
                "EnumRef" => MdKind::Enum,
                _ => return false,
            };
            let names = of_object(cfg, kind, name);
            !names.is_empty()
                && names
                    .iter()
                    .all(|n| !*cache.entry(n.clone()).or_insert_with(|| on(ex, n, params)))
        };
        let mut stack: Vec<&form_model::Item> = desc.items.iter().collect();
        while let Some(it) = stack.pop() {
            stack.extend(it.children.iter());
            if !matches!(
                it.kind,
                form_model::ItemKind::InputField | form_model::ItemKind::LabelField
            ) {
                continue;
            }
            let Some(path) = it.props.data_path.as_deref().filter(|p| !p.contains('.')) else {
                continue;
            };
            let Some(a) = desc
                .attributes
                .iter()
                .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(path))
            else {
                continue;
            };
            let types = &a.ty.types;
            if !types.is_empty() && types.iter().all(|t| off_type(ex, &mut cache, t)) {
                out.insert(it.name.clone());
            }
        }
    }
    let Some(main) = desc
        .attributes
        .iter()
        .find(|a| a.main)
        .map(|a| a.name.clone())
    else {
        return out;
    };
    let prefix = format!("{}.{}", owner.kind.as_str(), owner.name);
    let mut stack: Vec<&form_model::Item> = desc.items.iter().collect();
    while let Some(it) = stack.pop() {
        stack.extend(it.children.iter());
        let Some(path) = it.props.data_path.as_deref() else {
            continue;
        };
        let parts: Vec<&str> = path
            .split('.')
            .map(|s| super::elements::step_and_item(s).0)
            .collect();
        let Some((m, rest)) = parts.split_first() else {
            continue;
        };
        if bsl_prim::fold_name(m) != bsl_prim::fold_name(&main) {
            continue;
        }
        let full = match rest {
            [a] => format!("{prefix}.Attribute.{a}"),
            [t, a] => format!("{prefix}.TabularSection.{t}.Attribute.{a}"),
            _ => continue,
        };
        let covering: Vec<&String> = options
            .iter()
            .filter(|(_, c)| c.contains(&full) || c.contains(&prefix))
            .map(|(n, _)| n)
            .collect();
        if covering.is_empty() {
            continue;
        }
        let all_off = covering.iter().all(|n| {
            let v = *cache
                .entry((*n).clone())
                .or_insert_with(|| on(ex, n, params));
            !v
        });
        if all_off {
            out.insert(it.name.clone());
        }
    }
    if !out.is_empty() {
        let mut all_items: Vec<&form_model::Item> = Vec::new();
        let mut stack: Vec<&form_model::Item> = desc.items.iter().collect();
        while let Some(it) = stack.pop() {
            all_items.push(it);
            stack.extend(it.children.iter());
        }
        let mut hidden_folded: BTreeSet<String> =
            out.iter().map(|n| bsl_prim::fold_name(n)).collect();
        loop {
            let mut added = false;
            for it in &all_items {
                if out.contains(&it.name) {
                    continue;
                }
                let Some(path) = it.props.data_path.as_deref() else {
                    continue;
                };
                let mut parts = path.split('.');
                let Some(first) = parts.next() else {
                    continue;
                };
                let Some(target) = parts.next() else {
                    continue;
                };
                let f = bsl_prim::fold_name(first);
                if (f == "items" || f == "элементы")
                    && hidden_folded.contains(&bsl_prim::fold_name(target))
                {
                    out.insert(it.name.clone());
                    hidden_folded.insert(bsl_prim::fold_name(&it.name));
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
    }
    out
}

pub(crate) fn disabled_additional_data_fields(
    cfg: &Configuration,
    ex: &mut Execution,
    params: &Value,
    obj: &MdObject,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let options = options(cfg);
    if options.is_empty() {
        return out;
    }
    let mut cache: BTreeMap<String, bool> = BTreeMap::new();
    let all_off_names =
        |ex: &mut Execution, cache: &mut BTreeMap<String, bool>, names: &[String]| -> bool {
            !names.is_empty()
                && names
                    .iter()
                    .all(|n| !*cache.entry(n.clone()).or_insert_with(|| on(ex, n, params)))
        };
    let direct_key_off =
        |ex: &mut Execution, cache: &mut BTreeMap<String, bool>, full: &str| -> bool {
            let names: Vec<String> = options
                .iter()
                .filter(|(_, c)| c.iter().any(|x| x == full))
                .map(|(n, _)| n.clone())
                .collect();
            all_off_names(ex, cache, &names)
        };
    let check_domain = super::session::compat_code(cfg) >= 80215;
    let domain_disabled = |ex: &mut Execution,
                           cache: &mut BTreeMap<String, bool>,
                           td: &md_model::TypeDescription|
     -> bool {
        if !check_domain || td.types.is_empty() {
            return false;
        }
        let expanded = cfg.expand_type(td);
        if expanded.types.is_empty() {
            return false;
        }
        let mut md_objects: Vec<(MdKind, &str)> = Vec::new();
        for r in &expanded.types {
            if !r.set {
                let Some((word, name)) = r
                    .name
                    .fixed_local(md_model::FixedNamespace::Cfg)
                    .and_then(|l| l.split_once('.'))
                else {
                    return false;
                };
                let kind = match word {
                    "CatalogRef" | "CatalogObject" => MdKind::Catalog,
                    "DocumentRef" | "DocumentObject" => MdKind::Document,
                    "ChartOfCharacteristicTypesRef" | "ChartOfCharacteristicTypesObject" => {
                        MdKind::ChartOfCharacteristicTypes
                    }
                    "ChartOfAccountsRef" | "ChartOfAccountsObject" => MdKind::ChartOfAccounts,
                    "ChartOfCalculationTypesRef" | "ChartOfCalculationTypesObject" => {
                        MdKind::ChartOfCalculationTypes
                    }
                    "ExchangePlanRef" | "ExchangePlanObject" => MdKind::ExchangePlan,
                    "BusinessProcessRef" | "BusinessProcessObject" => MdKind::BusinessProcess,
                    "TaskRef" | "TaskObject" => MdKind::Task,
                    "EnumRef" => MdKind::Enum,
                    _ => return false,
                };
                md_objects.push((kind, name));
            } else {
                const ALL_REFS: &[MdKind] = &[
                    MdKind::Catalog,
                    MdKind::Document,
                    MdKind::ChartOfCharacteristicTypes,
                    MdKind::ChartOfAccounts,
                    MdKind::ChartOfCalculationTypes,
                    MdKind::ExchangePlan,
                    MdKind::BusinessProcess,
                    MdKind::Task,
                    MdKind::Enum,
                ];
                let kinds: &[MdKind] = match r.name.fixed_local(md_model::FixedNamespace::Cfg) {
                    Some("AnyRef") => ALL_REFS,
                    Some("CatalogRef") => &[MdKind::Catalog],
                    Some("DocumentRef") => &[MdKind::Document],
                    Some("EnumRef") => &[MdKind::Enum],
                    Some("ExchangePlanRef") => &[MdKind::ExchangePlan],
                    Some("BusinessProcessRef") => &[MdKind::BusinessProcess],
                    Some("TaskRef") => &[MdKind::Task],
                    Some("ChartOfCharacteristicTypesRef") => &[MdKind::ChartOfCharacteristicTypes],
                    Some("ChartOfAccountsRef") => &[MdKind::ChartOfAccounts],
                    Some("ChartOfCalculationTypesRef") => &[MdKind::ChartOfCalculationTypes],
                    _ => return false,
                };
                for o in &cfg.objects {
                    if kinds.contains(&o.kind) {
                        md_objects.push((o.kind, o.name.as_str()));
                    }
                }
            }
        }
        if md_objects.is_empty() {
            return false;
        }
        md_objects.into_iter().all(|(kind, name)| {
            let names = of_object(cfg, kind, name);
            all_off_names(ex, cache, &names)
        })
    };

    let prefix = format!("{}.{}", obj.kind.as_str(), obj.name);
    for child in &obj.children {
        let tag_word = match child.tag {
            md_model::ChildTag::Attribute => "Attribute",
            md_model::ChildTag::TabularSection => "TabularSection",
            md_model::ChildTag::Column => "Column",
            md_model::ChildTag::Dimension => "Dimension",
            md_model::ChildTag::Resource => "Resource",
            _ => continue,
        };
        let full = format!("{prefix}.{tag_word}.{}", child.name);
        if direct_key_off(ex, &mut cache, &full)
            || (matches!(
                child.tag,
                md_model::ChildTag::Attribute
                    | md_model::ChildTag::Dimension
                    | md_model::ChildTag::Resource
            ) && child
                .type_desc()
                .is_some_and(|td| domain_disabled(ex, &mut cache, td)))
        {
            out.insert(child.name.clone());
        }
    }
    if obj.kind == MdKind::Catalog {
        for ca in super::generated::catalog_common_attrs(cfg, obj, true)
            .into_iter()
            .chain(super::generated::catalog_common_attrs(cfg, obj, false))
        {
            let full = format!("CommonAttribute.{}", ca.name);
            if direct_key_off(ex, &mut cache, &full)
                || super::generated::md_type_desc(ca)
                    .is_some_and(|td| domain_disabled(ex, &mut cache, td))
            {
                out.insert(ca.name.clone());
            }
        }
    }
    out
}

pub(crate) fn hidden_commands(
    cfg: &Configuration,
    ex: &mut Execution,
    elements: &str,
    params: &Value,
    hidden: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let options = options(cfg);
    if options.is_empty() && hidden.is_empty() {
        return out;
    }
    let Ok(doc) = xml_tree::parse(elements) else {
        return out;
    };
    let mut cache: BTreeMap<String, bool> = BTreeMap::new();
    let all_off_names =
        |ex: &mut Execution, cache: &mut BTreeMap<String, bool>, names: &[String]| -> bool {
            !names.is_empty()
                && names
                    .iter()
                    .all(|n| !*cache.entry(n.clone()).or_insert_with(|| on(ex, n, params)))
        };
    let param_all_off = |ex: &mut Execution,
                         cache: &mut BTreeMap<String, bool>,
                         param_type: Option<&md_model::Value>|
     -> bool {
        let Some(md_model::Value::Type(td)) = param_type else {
            return false;
        };
        if td.types.is_empty() {
            return false;
        }
        let expanded = cfg.expand_type(td);
        if expanded.types.is_empty() {
            return false;
        }
        expanded.types.iter().all(|r| {
            if r.set {
                return false;
            }
            let Some((word, name)) = r
                .name
                .fixed_local(md_model::FixedNamespace::Cfg)
                .and_then(|l| l.split_once('.'))
            else {
                return false;
            };
            let kind = match word {
                "CatalogRef" => MdKind::Catalog,
                "DocumentRef" => MdKind::Document,
                "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
                "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
                "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
                "ExchangePlanRef" => MdKind::ExchangePlan,
                "BusinessProcessRef" => MdKind::BusinessProcess,
                "TaskRef" => MdKind::Task,
                "EnumRef" => MdKind::Enum,
                _ => return false,
            };
            let names = of_object(cfg, kind, name);
            !names.is_empty()
                && names
                    .iter()
                    .all(|n| !*cache.entry(n.clone()).or_insert_with(|| on(ex, n, params)))
        })
    };
    let hidden_folded: BTreeSet<String> = hidden.iter().map(|h| bsl_prim::fold_name(h)).collect();
    for b in doc
        .descendants()
        .filter(|n| n.is_element() && n.has_tag_name((NS_LF, "button")))
    {
        let Some(name) = b.attribute("name") else {
            continue;
        };
        let Some(cmd) = b
            .children()
            .find(|c| c.has_tag_name((NS_LF, "command")))
            .and_then(|c| c.text())
        else {
            continue;
        };
        let Some((source, uuid)) = cmd.split_once(':') else {
            continue;
        };
        if let Some(prop_name) = b
            .children()
            .find(|c| c.has_tag_name((NS_LF, "propName")))
            .and_then(|c| c.text())
            && let Some(rest) = prop_name.strip_prefix("ITEMS.")
            && let Some((table, _)) = rest.split_once('.')
            && hidden_folded.contains(&bsl_prim::fold_name(table))
        {
            out.insert(name.to_string());
            continue;
        }
        if options.is_empty() {
            continue;
        }
        let hide = match source {
            "0" => {
                if let Some(o) = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == MdKind::CommonCommand && o.id.to_string() == uuid)
                {
                    let cov = covering(cfg, &format!("CommonCommand.{}", o.name));
                    all_off_names(ex, &mut cache, &cov)
                        || param_all_off(ex, &mut cache, o.prop("CommandParameterType"))
                } else if let Some((owner, c)) = cfg.objects.iter().find_map(|o| {
                    o.children
                        .iter()
                        .find(|c| c.tag == md_model::ChildTag::Command && c.id.to_string() == uuid)
                        .map(|c| (o, c))
                }) {
                    let cov = covering(
                        cfg,
                        &format!("{}.{}.Command.{}", owner.kind.as_str(), owner.name, c.name),
                    );
                    all_off_names(ex, &mut cache, &cov)
                        || all_off_names(ex, &mut cache, &of_object(cfg, owner.kind, &owner.name))
                        || param_all_off(ex, &mut cache, c.prop("CommandParameterType"))
                } else {
                    false
                }
            }
            "2" | "3" => cfg
                .objects
                .iter()
                .find(|o| o.id.to_string() == uuid)
                .is_some_and(|o| {
                    let cov = of_object(cfg, o.kind, &o.name);
                    all_off_names(ex, &mut cache, &cov)
                }),
            _ => false,
        };
        if hide {
            out.insert(name.to_string());
        }
    }
    out
}

pub(crate) fn fop_of(
    cfg: &Configuration,
    ex: &mut Execution,
    params: &Value,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if !matches!(params, Value::Object(_)) {
        return out;
    }
    for p in cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::FunctionalOptionsParameter)
    {
        let has = ex
            .call_method(
                params,
                "Свойство",
                &mut [Arg::Val(Value::from(p.name.as_str()))],
                true,
            )
            .is_ok_and(|v| matches!(v, Value::Bool(true)));
        if !has {
            continue;
        }
        let Ok(v) = ex.get_member(params, &p.name) else {
            continue;
        };
        if let Some(text) = value_of_fop(cfg, ex, &v) {
            out.push((p.name.clone(), text));
        }
    }
    out
}

const SIMPLE: [(&str, &str); 4] = [
    (super::descr::STRING, "Строка"),
    (super::descr::DATE, "Дата"),
    (super::descr::NUMBER, "Число"),
    (super::descr::BOOLEAN, "Булево"),
];

fn value_of_fop(cfg: &Configuration, ex: &mut Execution, v: &Value) -> Option<String> {
    let id = match v {
        Value::Undefined => return Some(format!("{}:", super::descr::UNDEFINED_UUID)),
        Value::String(_) => super::descr::STRING,
        Value::Date(_) => super::descr::DATE,
        Value::Number(_) => super::descr::NUMBER,
        Value::Bool(_) => super::descr::BOOLEAN,
        _ => return ref_text(cfg, ex, v),
    };
    match ex.call_global("XMLСтрока", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(text)) => Some(format!("{id}:{}", text.to_string_lossy())),
        _ => None,
    }
}

fn ref_text(cfg: &Configuration, ex: &mut Execution, v: &Value) -> Option<String> {
    let t = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .ok()?;
    let name = ex.get_member(&t, "ИмяТипа").ok()?;
    let Value::String(name) = name else {
        return None;
    };
    let name = name.to_string_lossy();
    let (word, object) = name.split_once('.')?;
    let kind = word.strip_suffix("Ref")?;
    let type_id = cfg
        .objects
        .iter()
        .find(|o| (o.kind.as_str(), o.name.as_str()) == (kind, object))?
        .generated_types
        .iter()
        .find(|g| g.category == "Ref")?
        .type_id;
    let uuid = ex
        .call_method(v, "УникальныйИдентификатор", &mut [], true)
        .ok()?;
    let uuid = ex.call_global("Строка", &mut [Arg::Val(uuid)]).ok()?;
    let Value::String(uuid) = uuid else {
        return None;
    };
    Some(format!("{type_id}:{}", uuid.to_string_lossy()))
}

pub(crate) fn params_of_query(
    cfg: &Configuration,
    ex: &mut Execution,
    fop: &[(String, String)],
) -> Value {
    if fop.is_empty() {
        return Value::Undefined;
    }
    let Ok(s) = ex.construct_by_name("Структура", &mut []) else {
        return Value::Undefined;
    };
    for (name, value) in fop {
        let Some((type_id, uuid)) = value.split_once(':') else {
            continue;
        };
        let v = if type_id == super::descr::UNDEFINED_UUID {
            Value::Undefined
        } else {
            let simple = SIMPLE.iter().find(|(id, _)| *id == type_id);
            let Some(type_name) = simple
                .map(|(_, name)| name.to_string())
                .or_else(|| super::call::ref_type_name(cfg, type_id))
            else {
                continue;
            };
            let Ok(v) = super::call::xml_value(ex, &type_name, uuid) else {
                continue;
            };
            v
        };
        let _ = ex.call_method(
            &s,
            "Вставить",
            &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
            false,
        );
    }
    s
}

struct Laid {
    name: String,
    tag: String,
    parent: Option<String>,
}

fn items_of(elements: &str) -> Vec<Laid> {
    fn walk(n: Node<'_, '_>, parent: Option<&str>, out: &mut Vec<Laid>) {
        let addition = n.tag_name().name() == "predefined"
            && n.children()
                .any(|c| c.is_element() && ADDITIONS.contains(&c.tag_name().name()));
        if addition {
            return;
        }
        for c in n.children().filter(|c| c.is_element()) {
            let named = c.tag_name().namespace() == Some(NS_LF)
                && c.attribute("name").is_some()
                && c.attribute("id").is_some();
            if !named {
                walk(c, parent, out);
                continue;
            }
            let tag = c.tag_name().name();
            if NOT_LAID_OUT.contains(&tag) {
                continue;
            }
            let name = c.attribute("name").unwrap_or("").to_string();
            out.push(Laid {
                name: name.clone(),
                tag: tag.to_string(),
                parent: parent.map(str::to_string),
            });
            walk(c, Some(&name), out);
        }
    }
    let mut out = Vec::new();
    if let Ok(doc) = xml_tree::parse(elements) {
        walk(doc.root_element(), None, &mut out);
    }
    out
}

fn write_item(out: &mut String, it: &Laid, create: bool, titles: &[(String, String)]) {
    let parent = it.parent.as_deref().unwrap_or("");
    let one = |out: &mut String, name: &str, parent: &str, title: Option<&str>, of: &str| {
        let mut attrs = vec![("name", name)];
        if create {
            attrs.push(("create", "true"));
        }
        open(out, "hlfl:item", &attrs, false);
        leaf(out, "hlfl:parent", &[], parent);
        out.push_str("<hlfl:elem>");
        match title {
            Some(t) => {
                open(out, "hlfl:e", &[("formItem", of)], false);
                leaf(out, "hlfl:title", &[], t);
                out.push_str("</hlfl:e>");
            }
            None => leaf(out, "hlfl:e", &[("formItem", of)], ""),
        }
        out.push_str("</hlfl:elem></hlfl:item>");
    };
    let title = titles
        .iter()
        .find(|(n, _)| *n == it.name)
        .map(|(_, t)| t.as_str());
    if it.tag == "field" {
        let group = format!("{}#richGroup", it.name);
        one(out, &group, parent, None, &it.name);
        one(out, &format!("{}#title", it.name), &group, None, &it.name);
        one(out, &it.name, &group, title, &it.name);
    } else {
        one(out, &it.name, parent, title, &it.name);
    }
}

fn laid_out<'a>(items: &'a [Laid], hidden: &BTreeSet<String>) -> Vec<&'a Laid> {
    let mut gone: BTreeSet<&str> = BTreeSet::new();
    let mut out = Vec::new();
    for it in items {
        let under_gone = it.parent.as_deref().is_some_and(|p| gone.contains(p));
        if under_gone || hidden.contains(&it.name) {
            gone.insert(&it.name);
            continue;
        }
        out.push(it);
    }
    out
}

pub(crate) fn layouter(
    elements: &str,
    hidden: &BTreeSet<String>,
    titles: &[(String, String)],
) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><hippo full=\"true\">\
<hlfl:item name=\"\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:Form\"/></hlfl:item>",
    );
    let items = items_of(elements);
    for it in laid_out(&items, hidden) {
        write_item(&mut out, it, true, titles);
    }
    out.push_str("</hippo></response>");
    out
}

pub(crate) fn call_changes(
    cfg: &Configuration,
    rights: &super::rights::FormRights,
    form_id: &str,
    before: &BTreeSet<String>,
    after: &BTreeSet<String>,
    live: Option<(String, String)>,
    pictures: &std::collections::BTreeMap<String, String>,
) -> (String, String) {
    if before == after {
        return Default::default();
    }
    let unseen = super::elements::user_hidden_with(cfg, form_id, rights);
    let was: BTreeSet<String> = before.union(&unseen).cloned().collect();
    let hidden: BTreeSet<String> = after.union(&unseen).cloned().collect();
    if let Some((elements, full)) = live {
        let titles = super::elements::auto_titles(cfg, form_id);
        let changes = layout_changes(&elements, &was, &hidden, &titles, Some(&full));
        let tri = if changes.is_empty() {
            String::new()
        } else {
            tri_of(&full)
        };
        return (changes, tri);
    }
    let Ok(elements) = super::elements::elements_with(cfg, form_id, &Vec::new(), rights) else {
        return Default::default();
    };
    let titles = super::elements::field_titles(cfg, form_id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden: &hidden,
        cfg,
        id: form_id,
        pictures,
    };
    let full = super::hippo::layouter_with_rights(&elements, &form, rights).ok();
    let changes = layout_changes(
        &elements,
        &was,
        &hidden,
        &super::elements::auto_titles(cfg, form_id),
        full.as_deref(),
    );
    let tri = full
        .as_deref()
        .map(tri_of)
        .filter(|_| !changes.is_empty())
        .unwrap_or_default();
    (changes, tri)
}

pub(crate) fn tri_of(full: &str) -> String {
    match (full.find("<tri>"), full.find("</tri>")) {
        (Some(a), Some(b)) if a < b => full[a..b + "</tri>".len()].to_string(),
        _ => String::new(),
    }
}

pub(crate) fn form_tri(
    cfg: &Configuration,
    ex: &mut Execution,
    rights: &super::rights::FormRights,
    form_id: &str,
    hidden: &BTreeSet<String>,
    pictures: &std::collections::BTreeMap<String, String>,
) -> String {
    static CACHE: super::descr::ConfigCache<
        (String, Vec<String>, super::rights::FormRights),
        Option<std::sync::Arc<str>>,
    > = super::descr::ConfigCache::new();
    let laid = || {
        let elements = super::elements::elements_with(cfg, form_id, &Vec::new(), rights).ok()?;
        let mut hidden = hidden.clone();
        hidden.extend(super::elements::user_hidden_with(cfg, form_id, rights));
        let titles = super::elements::field_titles(cfg, form_id);
        let form = super::hippo::Form {
            titles: &titles,
            hidden: &hidden,
            cfg,
            id: form_id,
            pictures,
        };
        let layout = super::hippo::layouter_with_rights(&elements, &form, rights).ok()?;
        Some(std::sync::Arc::from(tri_of(&layout)))
    };
    let by = if rights.has_element_overrides() {
        rights.clone()
    } else {
        Default::default()
    };
    let key = (form_id.to_string(), hidden.iter().cloned().collect(), by);
    let of_all = CACHE.get_or_insert_with(cfg, key, laid);
    match of_all {
        Some(tri) => tri.to_string(),
        None => super::query::opening_layout_in(cfg, ex, form_id, pictures, rights)
            .map(|(_, layout)| tri_of(&layout))
            .unwrap_or_default(),
    }
}

fn created_parent(doc: &Document, parent: &str, created: &BTreeSet<&str>) -> bool {
    const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    doc.descendants()
        .filter(|n| n.has_tag_name((HL, "item")) && n.attribute("name") == Some(parent))
        .filter_map(|n| n.children().find(|c| c.has_tag_name((HL, "elem"))))
        .filter_map(|e| e.children().find(|c| c.has_tag_name((HL, "e"))))
        .filter_map(|e| e.attribute("formItem"))
        .any(|f| created.contains(f))
}

pub(crate) fn client_changes(
    cfg: &Configuration,
    rights: &super::rights::FormRights,
    form_id: &str,
    hidden: &BTreeSet<String>,
    changes: &[(String, bool, bool)],
    pictures: &std::collections::BTreeMap<String, String>,
) -> String {
    const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let Ok(elements) = super::elements::elements_with(cfg, form_id, &Vec::new(), rights) else {
        return String::new();
    };
    let mut hidden = hidden.clone();
    hidden.extend(super::elements::user_hidden_with(cfg, form_id, rights));
    let titles = super::elements::field_titles(cfg, form_id);
    let form = super::hippo::Form {
        titles: &titles,
        hidden: &hidden,
        cfg,
        id: form_id,
        pictures,
    };
    let full = super::hippo::layouter_with_rights(&elements, &form, rights).unwrap_or_default();
    let doc = xml_tree::parse(full.trim_start_matches('\u{feff}')).ok();
    let all = items_of(&elements);
    let seen: BTreeSet<&str> = laid_out(&all, &hidden)
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    let mut items = String::new();
    for (name, visible, bar) in changes {
        if all.iter().any(|i| i.name == *name) && !seen.contains(name.as_str()) {
            continue;
        }
        let laid = doc.as_ref().and_then(|doc| {
            doc.descendants()
                .filter(|n| {
                    n.has_tag_name((HL, "item"))
                        && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
                        && n.attribute("name") == Some(name.as_str())
                })
                .find_map(|n| n.children().find(|c| c.has_tag_name((HL, "elem"))))
                .and_then(|e| e.attribute((XSI, "type")))
                .map(str::to_string)
        });
        let Some(kind) = laid.or_else(|| bar.then(|| "hlfl:Command".to_string())) else {
            continue;
        };
        items.push_str("<hlfl:item name=\"");
        super::xml::escape(name, &mut items);
        items.push_str(&format!(
            "\"><hlfl:elem xsi:type=\"{kind}\"><hlfl:e visible=\"{visible}\"/></hlfl:elem></hlfl:item>"
        ));
    }
    if items.is_empty() {
        return String::new();
    }
    format!("<hippo><key/><pre>{items}</pre></hippo>")
}

const POST_ATTRS: &[&str] = &["wrap", "autoChoice", "autoMark", "choice", "choiceHistory"];

fn created_from(full: &str, of: &str, created: &BTreeSet<&str>) -> Vec<(String, String)> {
    const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let full = full.trim_start_matches('\u{feff}');
    let Ok(doc) = xml_tree::parse(full) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in doc.descendants().filter(|n| {
        n.has_tag_name((HL, "item")) && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
    }) {
        let Some(elem) = item.children().find(|c| c.has_tag_name((HL, "elem"))) else {
            continue;
        };
        let mine = elem
            .children()
            .find(|c| c.has_tag_name((HL, "e")))
            .and_then(|e| e.attribute("formItem"))
            == Some(of);
        let Some(name) = item.attribute("name") else {
            continue;
        };
        if !mine || name.is_empty() {
            continue;
        }
        let mut pre = full[item.range()].to_string();
        let parent = item
            .children()
            .find(|c| c.has_tag_name((HL, "parent")))
            .and_then(|p| p.text());
        if let Some(parent) = parent
            && !created_parent(&doc, parent, created)
        {
            let siblings: Vec<(&str, bool)> = doc
                .root_element()
                .descendants()
                .filter(|n| {
                    n.has_tag_name((HL, "item"))
                        && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
                        && n.children()
                            .find(|c| c.has_tag_name((HL, "parent")))
                            .and_then(|p| p.text())
                            == Some(parent)
                })
                .filter_map(|n| {
                    let form_item = n
                        .children()
                        .find(|c| c.has_tag_name((HL, "elem")))
                        .and_then(|e| e.children().find(|c| c.has_tag_name((HL, "e"))))
                        .and_then(|e| e.attribute("formItem"));
                    let new = form_item.is_some_and(|f| created.contains(f));
                    Some((n.attribute("name")?, new))
                })
                .collect();
            if let Some(k) = siblings.iter().position(|(x, _)| *x == name)
                && siblings[k + 1..].iter().any(|(_, new)| !new)
            {
                pre = pre.replacen(
                    " create=\"true\"",
                    &format!(" create=\"true\" index=\"{k}\""),
                    1,
                );
            }
        }
        let at = pre.find("<hlfl:elem").unwrap_or(0);
        let Some(end) = pre[at..].find('>').map(|z| at + z) else {
            continue;
        };
        let mut tag = pre[at..end].to_string();
        let mut later = String::new();
        for attr in POST_ATTRS {
            if let Some(v) = elem.attribute(*attr) {
                let a = format!(" {attr}=\"{v}\"");
                if tag.contains(&a) {
                    tag = tag.replacen(&a, "", 1);
                    later.push_str(&a);
                }
            }
        }
        pre.replace_range(at..end, &tag);
        let mut marks = String::new();
        if let Some(e) = elem.children().find(|c| c.has_tag_name((HL, "e")))
            && let Some(from) = pre.find("<hlfl:e ")
            && let Some(to) = pre[from..].find('>').map(|z| from + z)
        {
            let mut tag = pre[from..to].to_string();
            for attr in ["readOnly", "skip", "def"] {
                if let Some(v) = e.attribute(attr) {
                    let a = format!(" {attr}=\"{v}\"");
                    if tag.contains(&a) {
                        tag = tag.replacen(&a, "", 1);
                        marks.push_str(&a);
                    }
                }
            }
            pre.replace_range(from..to, &tag);
        }
        let mut tooltip = String::new();
        for c in elem
            .children()
            .filter(|c| c.has_tag_name((HL, "brdClr")) || c.has_tag_name((HL, "tooltip")))
        {
            let part = &full[c.range()];
            pre = pre.replacen(part, "", 1);
            tooltip.push_str(&part.replace("d5p1", "d6p1"));
        }
        if !marks.is_empty() {
            tooltip.push_str(&format!("<hlfl:e{marks}/>"));
        }
        let post = if later.is_empty() && tooltip.is_empty() {
            String::new()
        } else {
            let kind = elem.attribute((XSI, "type")).unwrap_or("");
            let mut p = String::new();
            p.push_str("<hlfl:item name=\"");
            super::xml::escape(name, &mut p);
            p.push_str("\"><hlfl:elem xsi:type=\"");
            p.push_str(kind);
            p.push('"');
            p.push_str(&later);
            if tooltip.is_empty() {
                p.push_str("/></hlfl:item>");
            } else {
                p.push('>');
                p.push_str(&tooltip);
                p.push_str("</hlfl:elem></hlfl:item>");
            }
            p
        };
        out.push((pre, post));
    }
    out
}

pub(crate) fn layout_changes(
    elements: &str,
    before: &BTreeSet<String>,
    after: &BTreeSet<String>,
    titles: &[(String, String)],
    full: Option<&str>,
) -> String {
    if before == after {
        return String::new();
    }
    let items = items_of(elements);
    let was: BTreeSet<&str> = laid_out(&items, before)
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    let now: BTreeSet<&str> = laid_out(&items, after)
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    let created: BTreeSet<&str> = now.difference(&was).copied().collect();
    let mut out = String::from("<hippo><key/><pre>");
    let mut post = String::new();
    for it in &items {
        let name = it.name.as_str();
        let parent_removed = it
            .parent
            .as_deref()
            .is_some_and(|p| was.contains(p) && !now.contains(p));
        if was.contains(name) && !now.contains(name) && !parent_removed {
            let removed = if it.tag == "field" {
                format!("{name}#richGroup")
            } else {
                name.to_string()
            };
            leaf(
                &mut out,
                "hlfl:item",
                &[("name", &removed), ("remove", "true")],
                "",
            );
        } else if now.contains(name) && !was.contains(name) {
            let from_full = full
                .map(|f| created_from(f, name, &created))
                .unwrap_or_default();
            if from_full.is_empty() {
                write_item(&mut out, it, true, titles);
            }
            for (pre, p) in from_full {
                out.push_str(&pre);
                post.push_str(&p);
            }
        }
    }
    out.push_str("</pre>");
    if !post.is_empty() {
        out.push_str("<post>");
        out.push_str(&post);
        out.push_str("</post>");
    }
    out.push_str("</hippo>");
    out
}

pub(crate) fn with_created(
    hippo: String,
    created: &[(String, Option<String>, Option<String>)],
) -> String {
    if created.is_empty() {
        return hippo;
    }
    let mut parts = String::new();
    let mut titles = Vec::new();
    for (name, parent, title) in created {
        if let Some(t) = title {
            titles.push((name.clone(), t.clone()));
        }
        let it = Laid {
            name: name.clone(),
            tag: "field".to_string(),
            parent: parent.clone(),
        };
        write_item(&mut parts, &it, true, &titles);
    }
    match hippo.rfind("</pre></hippo>") {
        Some(k) => format!("{}{parts}{}", &hippo[..k], &hippo[k..]),
        None => format!("<hippo><key/><pre>{parts}</pre></hippo>"),
    }
}

pub(crate) fn write_fop(out: &mut String, fop: &[(String, String)]) {
    for (name, value) in fop {
        out.push_str("<fop>");
        leaf(out, "name", &[], name);
        leaf(out, "value", &[], value);
        out.push_str("</fop>");
    }
}
