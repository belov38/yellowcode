use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use appobj::Application;
use appobj::model::ObjKind;
use bsl_compiler::CompiledModule;
use bsl_prim::fold_name;
use bsl_vm::{Arg, Exception, Execution, ModuleContext, ModuleInstanceRef, Place, Value};
use form_model::{FormDesc, TypeDesc};
use md_model::{MdKind, SubKind};
use platform_catalog::messages::Lang;

use crate::data;
use crate::form::{FormFillAttr, FormParts, ServerFormObject};
use crate::items;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    NoForm(String),
    NoDescription(String),
    Compile(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::NoForm(n) => write!(f, "no form {n}"),
            OpenError::NoDescription(n) => write!(f, "the description of the form {n} is not read"),
            OpenError::Compile(e) => write!(f, "the form module does not compile: {e}"),
        }
    }
}

impl std::error::Error for OpenError {}

pub struct FormSpec {
    pub name: String,
    config_form: bool,
    compat: u32,
    cfg: std::sync::Arc<md_model::Configuration>,
    command_actions: Vec<(String, String)>,
    command_ids: Vec<(String, usize)>,
    command_pictures: Vec<(String, String)>,
    pub(crate) described_appearance: Option<String>,
    no_auto_time: bool,
    saved_data: Vec<String>,
    pub(crate) item_extras: std::collections::HashMap<String, crate::described::Extras>,
    pub(crate) size: (i64, i64),
    pub module_name: String,
    pub desc: FormDesc,
    pub parameters: Vec<String>,
    parameter_types: Vec<(String, TypeDesc)>,
    parameter_fields: Vec<(String, FieldType)>,
    key_parameters: Vec<String>,
    list_queries: Vec<ListSpec>,
    additional_columns: Vec<(String, String, form_model::TypeDesc)>,
    section_titles: Vec<(String, Vec<SectionTitles>)>,
    column_titles: Vec<(String, String, String)>,
    planner_settings: Vec<(String, String)>,
    module: Option<Arc<CompiledModule>>,
    ext_modules: Vec<Arc<CompiledModule>>,
    ext_safe: Vec<bool>,
    ext_hooks: Result<Vec<(u32, bsl_vm::intercept::Interceptor)>, String>,
    ext_events: Vec<Vec<(String, String, u8)>>,
    object_options: Vec<String>,
    constants: Vec<(String, Vec<String>)>,
    record_checks: Vec<(String, String)>,
    record_given: Vec<String>,
    data_settings: Vec<String>,
    saving: [String; 2],
    document: crate::form::DocumentForm,
    report_props: Vec<(&'static str, String)>,
    variant_appearance: Option<String>,
    ext_object_module: Option<Arc<CompiledModule>>,
    set_domains: Vec<(String, Option<Domain>)>,
    field_types: Vec<(String, FieldType)>,
    wide_types: Vec<(String, Rc<WideType>)>,
    fill_attrs: Vec<FormFillAttr>,
    pub(crate) read_only: bool,
    auto_fill_check: bool,
    command_bar_location: Option<String>,
}

fn form_command_bar_location(described: Option<&str>) -> Option<Value> {
    let name = match described {
        None => "Auto",
        Some(v @ ("Auto" | "Top" | "Bottom" | "None")) => v,
        Some(_) => return None,
    };
    bsl_stdlib::api::system_enum_value("ПоложениеКоманднойПанелиФормы", name)
}

fn form_fill_attrs(text: &str) -> Vec<FormFillAttr> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let Some(attrs) = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Attributes")
    else {
        return Vec::new();
    };
    let title_of = |node: roxmltree::Node, fallback: &str| -> String {
        let Some(t) = node
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "Title")
        else {
            return fallback.to_string();
        };
        let mut first: Option<String> = None;
        for item in t
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "item")
        {
            let lang = item
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "lang")
                .and_then(|c| c.text())
                .map(str::trim)
                .unwrap_or_default();
            let content = item
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "content")
                .and_then(|c| c.text())
                .map(str::trim)
                .unwrap_or_default();
            if content.is_empty() {
                continue;
            }
            if lang == "ru" {
                return content.to_string();
            }
            if first.is_none() {
                first = Some(content.to_string());
            }
        }
        first.unwrap_or_else(|| fallback.to_string())
    };
    let has_show_error = |node: roxmltree::Node| -> bool {
        node.children().any(|c| {
            c.is_element()
                && c.tag_name().name() == "FillCheck"
                && c.text().map(str::trim) == Some("ShowError")
        })
    };
    let mut out = Vec::new();
    for a in attrs
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "Attribute")
    {
        let Some(name) = a.attribute("name") else {
            continue;
        };
        let is_main = a.children().any(|c| {
            c.is_element()
                && c.tag_name().name() == "MainAttribute"
                && c.text().map(str::trim) == Some("true")
        });
        let mut columns = Vec::new();
        if let Some(cols) = a
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "Columns")
        {
            for col in cols
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "Column")
            {
                let Some(cn) = col.attribute("name") else {
                    continue;
                };
                columns.push((cn.to_string(), title_of(col, cn), has_show_error(col)));
            }
        }
        out.push(FormFillAttr {
            name: name.to_string(),
            title: title_of(a, name),
            fill_check: has_show_error(a),
            is_main,
            columns,
        });
    }
    out
}

struct ExtAppNames<'a> {
    base: &'a dyn bsl_compiler::AppNames,
    is_form: bool,
    props: std::collections::HashSet<String>,
    methods: std::collections::HashSet<String>,
}

impl bsl_compiler::AppNames for ExtAppNames<'_> {
    fn global_value(
        &self,
        name: &str,
        ctx: bsl_compiler::ExecContext,
    ) -> Option<bsl_compiler::AppGlobal> {
        self.base.global_value(name, ctx)
    }

    fn application_variable(
        &self,
        name: &str,
        ctx: bsl_compiler::ExecContext,
    ) -> Option<bsl_compiler::ApplicationVariable> {
        self.base.application_variable(name, ctx)
    }

    fn global_method(
        &self,
        name: &str,
        ctx: bsl_compiler::ExecContext,
    ) -> Option<bsl_compiler::AppMethodSig> {
        self.base.global_method(name, ctx)
    }

    fn context_value(&self, _module: &str, name: &str) -> Option<bsl_compiler::ContextValue> {
        let n = fold_name(name);
        if matches!(n.as_str(), "этотобъект" | "thisobject")
            || (self.is_form && matches!(n.as_str(), "этаформа" | "thisform"))
        {
            return Some(bsl_compiler::ContextValue::ThisObject);
        }
        self.props
            .contains(&n)
            .then_some(bsl_compiler::ContextValue::Member)
    }

    fn context_method(&self, _module: &str, name: &str) -> bool {
        self.methods.contains(&fold_name(name))
    }
}

fn collect_catalog_members(
    type_names: &[&str],
    props: &mut std::collections::HashSet<String>,
    methods: &mut std::collections::HashSet<String>,
) {
    let cat = platform_catalog::catalog();
    for tn in type_names {
        let Some(idx) = cat.find_type(tn) else {
            continue;
        };
        let t = &cat.types()[idx.0 as usize];
        for p in &t.properties {
            props.insert(fold_name(&p.name_ru));
            props.insert(fold_name(&p.name_en));
        }
        for m in &t.methods {
            methods.insert(fold_name(&m.name_ru));
            methods.insert(fold_name(&m.name_en));
        }
    }
}

fn ext_form_app_names<'a>(
    base: &'a dyn bsl_compiler::AppNames,
    desc: &FormDesc,
) -> ExtAppNames<'a> {
    let mut props = std::collections::HashSet::new();
    let mut methods = std::collections::HashSet::new();
    collect_catalog_members(
        &[
            "ФормаКлиентскогоПриложения",
            "РасширениеФормыКлиентскогоПриложенияДляОтчета",
        ],
        &mut props,
        &mut methods,
    );
    for a in &desc.attributes {
        props.insert(fold_name(&a.name));
    }
    ExtAppNames {
        base,
        is_form: true,
        props,
        methods,
    }
}

fn ext_object_app_names<'a>(
    base: &'a dyn bsl_compiler::AppNames,
    ext: &crate::proto::extmd::LoadedExtMd,
) -> ExtAppNames<'a> {
    let mut props = std::collections::HashSet::new();
    let mut methods = std::collections::HashSet::new();
    collect_catalog_members(
        &[
            "ВнешнийОтчетОбъект",
            "ОтчетОбъект",
            "ВнешняяОбработкаОбъект",
            "ОбработкаОбъект",
        ],
        &mut props,
        &mut methods,
    );
    for p in [
        "КомпоновщикНастроек",
        "SettingsComposer",
        "СхемаКомпоновкиДанных",
        "DataCompositionSchema",
        "ИспользуемоеИмяФайла",
        "UsedFileName",
    ] {
        props.insert(fold_name(p));
    }
    for m in ["Метаданные", "Metadata", "ПолучитьМакет", "GetTemplate"] {
        methods.insert(fold_name(m));
    }
    for ch in &ext.object.children {
        if matches!(
            ch.tag,
            md_model::ChildTag::Attribute | md_model::ChildTag::TabularSection
        ) {
            props.insert(fold_name(&ch.name));
        }
    }
    ExtAppNames {
        base,
        is_form: false,
        props,
        methods,
    }
}

fn additional_columns(text: &str) -> Vec<(String, String, form_model::TypeDesc)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for t in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "AdditionalColumns")
    {
        let Some(table) = t.attribute("table") else {
            continue;
        };
        for c in t.children().filter(|n| n.tag_name().name() == "Column") {
            let Some(name) = c.attribute("name") else {
                continue;
            };
            let ty = c
                .children()
                .find(|n| n.tag_name().name() == "Type")
                .map(column_type)
                .unwrap_or_default();
            out.push((table.to_string(), name.to_string(), ty));
        }
    }
    out
}

fn column_titles(text: &str) -> Vec<(String, String, String)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| {
            n.tag_name().name() == "Column"
                && n.parent()
                    .is_some_and(|p| p.tag_name().name() == "AdditionalColumns")
        })
        .filter_map(|c| {
            let title = c.children().find(|n| n.tag_name().name() == "Title")?;
            Some((
                c.parent()?.attribute("table")?.to_string(),
                c.attribute("name")?.to_string(),
                crate::proto::title_text(title)?,
            ))
        })
        .collect()
}

fn column_type(node: roxmltree::Node) -> form_model::TypeDesc {
    let mut ty = form_model::TypeDesc::default();
    for c in node.children().filter(|c| c.is_element()) {
        let part = |name: &str| {
            c.children()
                .find(|x| x.tag_name().name() == name)
                .and_then(|x| x.text())
                .map(str::trim)
        };
        let number = |name: &str| part(name).and_then(|t| t.parse().ok());
        match c.tag_name().name() {
            "Type" | "TypeSet" => ty.types.extend(c.text().map(|t| t.trim().to_string())),
            "StringQualifiers" => ty.string_len = number("Length"),
            "NumberQualifiers" => {
                ty.number = Some((
                    number("Digits").unwrap_or(0),
                    number("FractionDigits").unwrap_or(0),
                ));
            }
            "DateQualifiers" => {
                ty.date = Some(match part("DateFractions") {
                    Some("Date") => form_model::DateParts::Date,
                    Some("Time") => form_model::DateParts::Time,
                    _ => form_model::DateParts::DateTime,
                });
            }
            _ => {}
        }
    }
    ty
}

pub(crate) struct ListSpec {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) manual: bool,
    pub(crate) user_ids: crate::items::ListUserIds,
    pub(crate) cfg: Option<Arc<md_model::Configuration>>,
}

fn command_actions(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| {
            n.tag_name().name() == "Command"
                && n.parent()
                    .is_some_and(|p| p.tag_name().name() == "Commands")
        })
        .filter_map(|c| {
            let action = c
                .children()
                .find(|x| x.tag_name().name() == "Action")
                .and_then(|x| x.text())?;
            Some((c.attribute("name")?.to_string(), action.to_string()))
        })
        .collect()
}

fn command_ids(text: &str) -> Vec<(String, usize)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| {
            n.tag_name().name() == "Command"
                && n.parent()
                    .is_some_and(|p| p.tag_name().name() == "Commands")
        })
        .filter_map(|c| {
            Some((
                c.attribute("name")?.to_string(),
                c.attribute("id")?.parse().ok()?,
            ))
        })
        .collect()
}

fn command_pictures(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let child = |n: roxmltree::Node<'_, '_>, name: &str| {
        n.children()
            .find(|x| x.tag_name().name() == name)
            .map(|x| x.text().unwrap_or("").to_string())
    };
    doc.descendants()
        .filter(|n| {
            n.tag_name().name() == "Command"
                && n.parent()
                    .is_some_and(|p| p.tag_name().name() == "Commands")
        })
        .filter_map(|c| {
            let picture = match c.children().find(|x| x.tag_name().name() == "Picture") {
                None => String::new(),
                Some(p) if child(p, "LoadTransparent").as_deref() == Some("false") => {
                    let r = child(p, "Ref")?;
                    r.strip_prefix("StdPicture.")
                        .or_else(|| r.strip_prefix("CommonPicture."))?
                        .to_string()
                }
                Some(_) => return None,
            };
            Some((c.attribute("name")?.to_string(), picture))
        })
        .collect()
}

fn list_queries(text: &str) -> Vec<ListSpec> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "Attribute")
    {
        let Some(s) = a.children().find(|c| c.tag_name().name() == "Settings") else {
            continue;
        };
        let child = |n: &str| {
            s.children()
                .find(|c| c.tag_name().name() == n)
                .and_then(|c| c.text())
                .unwrap_or("")
                .to_string()
        };
        if s.children().all(|c| {
            c.tag_name().name() != "DynamicDataRead"
                && c.tag_name().name() != "MainTable"
                && c.tag_name().name() != "QueryText"
        }) {
            continue;
        }
        let list = s.children().find(|c| c.tag_name().name() == "ListSettings");
        let part_id = |part: &str| {
            list.and_then(|l| l.children().find(|c| c.tag_name().name() == part))
                .and_then(|p| {
                    p.children()
                        .find(|c| c.tag_name().name() == "userSettingID")
                })
                .and_then(|c| c.text())
                .unwrap_or("")
                .to_string()
        };
        let items_id = list
            .and_then(|l| {
                l.children()
                    .find(|c| c.tag_name().name() == "itemsUserSettingID")
            })
            .and_then(|c| c.text())
            .unwrap_or("")
            .to_string();
        out.push(ListSpec {
            name: a.attribute("name").unwrap_or("").to_string(),
            text: child("QueryText"),
            manual: child("ManualQuery") == "true",
            cfg: None,
            user_ids: crate::items::ListUserIds {
                filter: part_id("filter"),
                order: part_id("order"),
                appearance: part_id("conditionalAppearance"),
                items: items_id,
                given: list.map(given_parts).unwrap_or_default(),
            },
        });
    }
    out
}

fn given_parts(settings: roxmltree::Node) -> String {
    let parts: Vec<_> = (settings.children())
        .filter(|c| matches!(c.tag_name().name(), "filter" | "order"))
        .collect();
    let Some(first) = parts.first() else {
        return String::new();
    };
    let mut out =
        String::from("<Settings xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\"");
    for ns in first.namespaces() {
        if let Some(p) = ns.name().filter(|p| *p != "xml") {
            out.push_str(&format!(" xmlns:{p}=\"{}\"", ns.uri()));
        }
    }
    out.push('>');
    for p in parts {
        out.push_str(&p.document().input_text()[p.range()]);
    }
    out.push_str("</Settings>");
    out
}

fn planner_settings(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in doc
        .descendants()
        .filter(|n| n.tag_name().name() == "Attribute")
    {
        let Some(s) = a.children().find(|c| {
            c.tag_name().name() == "Settings"
                && c.attribute((NS_XSI, "type"))
                    .and_then(|t| t.rsplit_once(':'))
                    .is_some_and(|(p, l)| {
                        l == "Planner" && c.lookup_namespace_uri(Some(p)) == Some(NS_PLANNER)
                    })
        }) else {
            continue;
        };
        let mut wrapped = String::from("<w");
        for ns in s.namespaces() {
            match ns.name() {
                Some(p) => wrapped.push_str(&format!(" xmlns:{p}=\"{}\"", ns.uri())),
                None => wrapped.push_str(&format!(" xmlns=\"{}\"", ns.uri())),
            }
        }
        wrapped.push('>');
        wrapped.push_str(&text[s.range()]);
        wrapped.push_str("</w>");
        out.push((a.attribute("name").unwrap_or("").to_string(), wrapped));
    }
    out
}

const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_PLANNER: &str = "http://v8.1c.ru/8.3/data/planner";

#[derive(Default, Clone)]
pub struct OpenParams {
    pub key: Option<Value>,
    pub params: Vec<(String, Value)>,
    pub uuid: Option<String>,
    pub read_only: bool,
    pub posted_read_only: bool,
}

fn close_posted(form: &ServerFormObject, params: &OpenParams, main: Option<&str>) {
    let posted = || {
        let data = form.attribute(main?)?;
        let data = data
            .as_object()?
            .as_any()
            .downcast_ref::<data::FormStruct>()?;
        data.field("Проведен").or_else(|| data.field("Posted"))
    };
    if params.posted_read_only && matches!(posted(), Some(Value::Bool(true))) {
        form.set_read_only(true);
    }
}

pub enum OpenOutcome {
    Opened(ServerForm),
    Cancelled,
}

struct FormHooks {
    module_name: String,
    safe: Vec<bool>,
    over: Result<Vec<(u32, bsl_vm::intercept::Interceptor)>, String>,
}

impl FormHooks {
    fn of(spec: &FormSpec) -> Self {
        FormHooks {
            module_name: spec.module_name.clone(),
            safe: spec.ext_safe.clone(),
            over: spec.ext_hooks.clone(),
        }
    }

    fn attach(
        &self,
        ex: &mut Execution,
        inst: Option<&ModuleInstanceRef>,
        ext: &[ModuleInstanceRef],
    ) -> Result<(), Exception> {
        let Some(inst) = inst else {
            return Ok(());
        };
        let refuse = |why: &str| {
            bsl_vm::HostError::not_implemented(
                "Перехват расширения",
                &format!("{}: {why}", self.module_name),
            )
        };
        let hooks = match &self.over {
            Ok(hooks) if hooks.is_empty() => return Ok(()),
            Ok(hooks) => hooks,
            Err(why) => return Err(ex.error(refuse(why))),
        };
        let layers = ext
            .iter()
            .zip(&self.safe)
            .map(|(inst, &safe)| bsl_vm::intercept::Layer {
                inst: inst.clone(),
                safe,
            })
            .collect();
        inst.attach_layers(layers, hooks)
            .map_err(|e| ex.error(refuse(&e.to_string())))
    }
}

pub struct ServerForm {
    pub form: Rc<ServerFormObject>,
    instance: std::cell::RefCell<Option<ModuleInstanceRef>>,
    ext_instances: std::cell::RefCell<Vec<ModuleInstanceRef>>,
    hooks: Box<FormHooks>,
    fill_attrs: Vec<FormFillAttr>,
    auto_fill_check: bool,
    pub(crate) compat: u32,
    pub(crate) cfg: std::sync::Arc<md_model::Configuration>,
    pub(crate) list_columns: std::cell::RefCell<Vec<ListColumn>>,
    nodes: std::cell::RefCell<std::collections::HashMap<String, String>>,
}

pub(crate) struct ListColumn {
    pub(crate) path: String,
    pub(crate) data: Option<String>,
    pub(crate) title: String,
}

pub fn form_names(app: &Application) -> Vec<String> {
    let cfg = &app.model().config;
    let mut out = Vec::new();
    for o in &cfg.objects {
        if o.kind == MdKind::CommonForm {
            out.push(format!("ОбщаяФорма.{}", o.name));
            continue;
        }
        let Some(word) = owner_word(o.kind) else {
            continue;
        };
        for f in o.forms.iter().filter(|f| f.kind == SubKind::Form) {
            out.push(format!("{word}.{}.Форма.{}", o.name, f.name));
        }
    }
    out
}

fn owner_word(kind: MdKind) -> Option<&'static str> {
    match kind {
        MdKind::SettingsStorage => Some("ХранилищеНастроек"),
        MdKind::FilterCriterion => Some("КритерийОтбора"),
        k => ObjKind::of_md(k).map(|k| k.name(Lang::Ru)),
    }
}

fn owner_kind(word: &str) -> Option<MdKind> {
    match fold_name(word).as_str() {
        "хранилищенастроек" | "settingsstorage" => Some(MdKind::SettingsStorage),
        "критерийотбора" | "filtercriterion" => Some(MdKind::FilterCriterion),
        _ => ObjKind::from_word(word).map(ObjKind::md_kind),
    }
}

impl FormSpec {
    pub(crate) fn key_parameters(&self) -> Vec<(&str, Option<&TypeDesc>)> {
        self.key_parameters
            .iter()
            .map(|n| {
                let ty = self
                    .parameter_types
                    .iter()
                    .find(|(p, _)| p == n)
                    .map(|(_, t)| t);
                (n.as_str(), ty)
            })
            .collect()
    }

    pub(crate) fn parameter_value(
        &self,
        ex: &mut Execution,
        name: &str,
        v: &Value,
    ) -> Result<Value, Exception> {
        let field = (self.parameter_fields.iter()).find(|(p, _)| fold_name(p) == fold_name(name));
        let types = match field {
            Some((_, f)) => attribute_description(ex, f)?,
            None => None,
        };
        match types {
            Some(t) => ex.call_method(&t, "ПривестиЗначение", &mut [Arg::Val(v.clone())], true),
            None => Ok(v.clone()),
        }
    }

    pub(crate) fn parameter_names(&self) -> &[String] {
        &self.parameters
    }

    pub fn of(app: &Application, name: &str) -> Result<FormSpec, OpenError> {
        let ext_active = crate::proto::extmd::active_ext();
        let cfg = ext_active
            .as_deref()
            .map(|e| e.overlay_cfg.as_ref())
            .unwrap_or(&app.model().config);
        let parts: Vec<&str> = name.split('.').collect();
        let no = || OpenError::NoForm(name.to_string());
        let mut own_report = None;
        let (id, summary, module_name, xml_path) = match parts.as_slice() {
            [w, n] if matches!(fold_name(w).as_str(), "общаяформа" | "commonform") => {
                let o = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == MdKind::CommonForm && fold_name(&o.name) == fold_name(n))
                    .ok_or_else(no)?;
                let path = o
                    .kind
                    .folder()
                    .map(|d| Path::new(d).join(&o.name).join("Ext").join("Form.xml"));
                (
                    o.id,
                    o.form.as_ref(),
                    format!("ОбщаяФорма.{}.Форма", o.name),
                    path,
                )
            }
            [w, n, f, form] if matches!(fold_name(f).as_str(), "форма" | "form") => {
                let kind = owner_kind(w).ok_or_else(no)?;
                let o = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == kind && fold_name(&o.name) == fold_name(n))
                    .ok_or_else(no)?;
                let word = owner_word(kind).ok_or_else(no)?;
                if kind == MdKind::Report {
                    own_report = Some(o.name.clone());
                }
                let sub = o
                    .forms
                    .iter()
                    .find(|x| x.kind == SubKind::Form && fold_name(&x.name) == fold_name(form))
                    .ok_or_else(no)?;
                let path = o.kind.folder().map(|d| {
                    Path::new(d)
                        .join(&o.name)
                        .join("Forms")
                        .join(&sub.name)
                        .join("Ext")
                        .join("Form.xml")
                });
                (
                    sub.id,
                    sub.form.as_ref(),
                    format!("{word}.{}.Форма.{}.Форма", o.name, sub.name),
                    path,
                )
            }
            _ => return Err(no()),
        };
        let text: Arc<str> = crate::proto::extmd::form_xml(id)
            .or_else(|| crate::proto::descr::mdconf_form_xml_cached(cfg, id))
            .or_else(|| {
                let file = cfg.xml_origin.as_ref()?.get(xml_path.as_deref()?)?;
                let text = std::str::from_utf8(file.bytes()).ok()?;
                Some(Arc::from(text.trim_start_matches('\u{feff}')))
            })
            .map(|t| crate::proto::adopted::merge_xml(cfg, id, t))
            .ok_or_else(|| OpenError::NoDescription(name.to_string()))?;
        let cached_desc = crate::proto::descr::form_desc(cfg, id);
        let mut spec = Self::build(
            app,
            name,
            module_name,
            &text,
            cached_desc.as_deref(),
            summary,
            true,
            Some(id),
        )?;
        if let Some(report) = own_report {
            for a in spec.desc.attributes.iter_mut().filter(|a| a.main) {
                if a.ty.types.len() == 1 && a.ty.types[0] == "cfg:ReportObject" {
                    a.ty.types[0] = format!("cfg:ReportObject.{report}");
                }
            }
        }
        Ok(spec)
    }

    pub(crate) fn from_text(
        app: &Application,
        name: &str,
        text: &str,
    ) -> Result<FormSpec, OpenError> {
        Self::build(
            app,
            name,
            format!("{name}.Форма"),
            text,
            None,
            None,
            false,
            None,
        )
    }

    pub(crate) fn for_owner(
        app: &Application,
        name: &str,
        common: &md_model::MdObject,
        text: &str,
    ) -> Result<FormSpec, OpenError> {
        Self::build(
            app,
            name,
            format!("ОбщаяФорма.{}.Форма", common.name),
            text,
            None,
            common.form.as_ref(),
            true,
            Some(common.id),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        app: &Application,
        name: &str,
        module_name: String,
        text: &str,
        cached_desc: Option<&FormDesc>,
        summary: Option<&md_model::forms::Form>,
        config_form: bool,
        form_id: Option<brace::Guid>,
    ) -> Result<FormSpec, OpenError> {
        let mut desc = match cached_desc {
            Some(d) => d.clone(),
            None => form_model::parse_form_xml(text)
                .map_err(|_| OpenError::NoDescription(name.to_string()))?,
        };
        crate::proto::descr::drop_unavailable_list_buttons(&mut desc);
        crate::proto::descr::drop_excluded_command_buttons(&mut desc, text);
        let parameter_types = parameter_types(text);
        let mut list_queries = list_queries(text);
        let list_cfg = crate::proto::extmd::active_ext()
            .as_ref()
            .map_or_else(|| app.model().config.clone(), |e| e.overlay_cfg.clone());
        let parameter_fields = parameter_fields(&list_cfg, text, &parameter_types);
        for q in &mut list_queries {
            q.cfg = Some(list_cfg.clone());
        }
        let mut additional_columns = additional_columns(text);
        let planner_settings = planner_settings(text);
        let constants = desc
            .attributes
            .iter()
            .filter(|a| a.ty.types.len() == 1 && a.ty.types[0] == "cfg:ConstantsSet")
            .map(|a| {
                (
                    a.name.clone(),
                    crate::consts::used_in(&desc.items, &a.name, text),
                )
            })
            .collect();
        let parameters = summary
            .map(|s| s.parameters.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        let key_parameters = summary
            .map(|s| {
                s.parameters
                    .iter()
                    .filter(|p| p.key)
                    .map(|p| p.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let ext_active = crate::proto::extmd::active_ext();
        let module = match app.modules().module_ref(&module_name) {
            Some(r) => Some(
                app.modules()
                    .compiled(r)
                    .map_err(|e| OpenError::Compile(format!("{e:?}")))?,
            ),
            None => {
                if let Some(ext) = ext_active.as_deref()
                    && let Some(form) = ext.forms.iter().find(|f| {
                        let expected_ru = format!(
                            "{}.{}.Форма.{}.Форма",
                            ext.kind.overlay_prefix_ru(),
                            ext.name,
                            f.name
                        );
                        fold_name(&expected_ru) == fold_name(&module_name)
                    })
                    && !form.source.is_empty()
                {
                    let raw = String::from_utf8_lossy(&form.source);
                    let src_text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
                    let names = ext_form_app_names(app.names().as_ref(), &desc);
                    let mut opts =
                        app.compile_options(&module_name, bsl_compiler::ModuleKind::Form);
                    opts.app = &names;
                    let src = bsl_syntax::source::SourceText::from_module_utf8(
                        &module_name,
                        src_text.as_bytes(),
                    );
                    let compiled = bsl_compiler::compile(&src, &opts)
                        .map_err(|e| OpenError::Compile(format!("{e:?}")))?;
                    Some(compiled)
                } else {
                    None
                }
            }
        };
        let ext_object_module = if let Some(ext) = ext_active.as_deref()
            && !ext.object_module.is_empty()
        {
            let raw = String::from_utf8_lossy(&ext.object_module);
            let src_text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
            let mod_name = format!("{}.МодульОбъекта", ext.full_name_ru());
            let names = ext_object_app_names(app.names().as_ref(), ext);
            let mut opts = app.compile_options(&mod_name, bsl_compiler::ModuleKind::Object);
            opts.app = &names;
            let src =
                bsl_syntax::source::SourceText::from_module_utf8(&mod_name, src_text.as_bytes());
            let compiled = bsl_compiler::compile(&src, &opts)
                .map_err(|e| OpenError::Compile(format!("{e:?}")))?;
            Some(compiled)
        } else {
            None
        };
        let cfg = ext_active
            .as_deref()
            .map(|e| e.overlay_cfg.as_ref())
            .unwrap_or(&app.model().config);
        let mut ext_modules = Vec::new();
        let mut ext_safe = Vec::new();
        let mut ext_hooks = Ok(Vec::new());
        let mut ext_events = Vec::new();
        if let Some(fid) = form_id
            && let Some(layers) = crate::proto::adopted::layers(cfg, fid)
        {
            let attr_names: Vec<String> = desc.attributes.iter().map(|a| a.name.clone()).collect();
            for layer in layers.iter() {
                let compiled = app
                    .modules()
                    .compile_extension_form(
                        &layer.ext_name,
                        &module_name,
                        &layer.source,
                        &attr_names,
                    )
                    .map_err(|e| OpenError::Compile(format!("{e:?}")))?;
                ext_modules.push(compiled);
                ext_safe.push(layer.safe_mode);
                let evs = layer
                    .events
                    .iter()
                    .filter_map(|ev| {
                        crate::proto::elements::event_name_by_guid(&ev.event_guid.to_string())
                            .map(|ev_name| (ev_name.to_string(), ev.handler.clone(), ev.call_type))
                    })
                    .collect();
                ext_events.push(evs);
            }
            if let Some(base) = &module {
                let over: Vec<_> = layers
                    .iter()
                    .zip(&ext_modules)
                    .map(|(l, m)| (&*l.ext_name, &*l.source, &**m, l.safe_mode))
                    .collect();
                ext_hooks = app.modules().form_hooks(&module_name, base, &over);
            }
        }
        let object_options = match desc.attributes.iter().find(|a| a.main).map(|a| a.ty.kind()) {
            Some(form_model::TypeKind::Other(t)) => match applied(&t) {
                Some((kind, "Object", object)) => {
                    crate::proto::fo::of_object(cfg, kind.md_kind(), object)
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let record_checks = record_checks(cfg, &desc);
        let record_given = record_given(cfg, &desc);
        let section_titles = section_titles(cfg, &desc);
        let mut set_domains = Vec::new();
        for a in &desc.attributes {
            if let Some(d) = type_domain(cfg, &a.ty) {
                set_domains.push((a.name.clone(), d));
            }
            for c in &a.columns {
                if let Some(d) = type_domain(cfg, &c.ty) {
                    set_domains.push((format!("{}.{}", a.name, c.name), d));
                }
            }
        }
        for (n, t) in &parameter_types {
            if let Some(d) = type_domain(cfg, t) {
                set_domains.push((format!("?{n}"), d));
            }
        }
        let field_types = field_types(cfg, text, &desc, &additional_columns);
        let wide_types = wide_types(cfg, &desc, &additional_columns);
        for (_, _, ty) in &mut additional_columns {
            if let Some(Some(d)) = type_domain(cfg, ty) {
                *ty = d.ty;
            }
        }
        Ok(FormSpec {
            name: name.to_string(),
            config_form,
            compat: crate::proto::session::compat_code(&app.model().config),
            cfg: list_cfg,
            command_actions: command_actions(text),
            command_ids: command_ids(text),
            command_pictures: command_pictures(text),
            section_titles,
            column_titles: column_titles(text),
            described_appearance: crate::proto::appearance::described_settings(text),
            read_only: crate::proto::elements::form_top_props(text)
                .iter()
                .any(|(k, v)| k == "ReadOnly" && v == "true"),
            no_auto_time: crate::proto::elements::form_top_props(text)
                .iter()
                .any(|(k, v)| k == "AutoTime" && v == "DontUse"),
            saved_data: crate::proto::query::saved_data(text),
            item_extras: crate::described::of_text(text),
            size: crate::described::form_size(text),
            module_name,
            desc,
            parameters,
            parameter_types,
            parameter_fields,
            key_parameters,
            list_queries,
            additional_columns,
            planner_settings,
            module,
            ext_modules,
            ext_safe,
            ext_hooks,
            ext_events,
            object_options,
            constants,
            record_checks,
            record_given,
            data_settings: crate::data_settings::fields_of(text, cfg),
            saving: crate::data_settings::described(text),
            document: crate::form::DocumentForm::of(text),
            report_props: REPORT_PROPS
                .iter()
                .filter_map(|(tag, _, _)| {
                    crate::proto::elements::form_prop(text, tag).map(|v| (*tag, v))
                })
                .collect(),
            variant_appearance: crate::proto::elements::form_prop(text, "VariantAppearance")
                .filter(|a| !a.is_empty()),
            ext_object_module,
            set_domains,
            field_types,
            wide_types,
            fill_attrs: form_fill_attrs(text),
            auto_fill_check: crate::proto::elements::form_prop(text, "AutoFillCheck").as_deref()
                != Some("false"),
            command_bar_location: crate::proto::elements::form_prop(text, "CommandBarLocation"),
        })
    }

    fn field_type(&self, path: &str) -> Option<&FieldType> {
        (self.field_types.iter())
            .find(|(k, _)| k == path)
            .map(|(_, t)| t)
    }

    fn domain(&self, key: &str) -> Option<&Option<Domain>> {
        self.set_domains
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, d)| d)
    }

    fn plain_initial(
        &self,
        ex: &mut Execution,
        key: &str,
        own: &TypeDesc,
    ) -> Result<Value, Exception> {
        match self.domain(key) {
            Some(Some(d)) => domain_initial(ex, d),
            Some(None) => Ok(Value::Undefined),
            None => initial(ex, own, &[], None, None, None, None, &[], None),
        }
    }

    pub(crate) fn data_settings(&self) -> &[String] {
        &self.data_settings
    }

    pub(crate) fn saving(&self) -> &[String; 2] {
        &self.saving
    }

    pub fn module(&self) -> Option<&Arc<CompiledModule>> {
        self.module.as_ref()
    }

    pub(crate) fn ext_modules(&self) -> &[Arc<CompiledModule>] {
        &self.ext_modules
    }

    pub fn handler(&self, event: &str) -> Option<&str> {
        self.desc
            .events
            .iter()
            .find(|(e, _)| e == event)
            .map(|(_, h)| h.as_str())
    }
}

fn applied(t: &str) -> Option<(ObjKind, &str, &str)> {
    let rest = t.strip_prefix("cfg:")?;
    let (head, name) = rest.split_once('.')?;
    for suffix in ["RecordManager", "RecordSet", "Object", "Ref"] {
        if let Some(k) = head.strip_suffix(suffix).and_then(ObjKind::from_en) {
            return Some((k, suffix, name));
        }
    }
    None
}

fn report_parameters(
    ex: &mut Execution,
    name: &str,
) -> Result<Vec<(&'static str, Value)>, Exception> {
    let schema = if let Some(ext) = crate::proto::extmd::active_ext().filter(|e| e.name == name) {
        match &ext.main_dcs_xml {
            Some(xml) => dcs_objects::schema_from_xml(ex, xml).map_err(|e| ex.call_error(e))?,
            None => ex.construct_by_name("СхемаКомпоновкиДанных", &mut [])?,
        }
    } else {
        let md = ex.global_property("Метаданные")?;
        let reports = ex.get_member(&md, "Отчеты")?;
        let meta = ex.get_member(&reports, name)?;
        let main_schema = ex.get_member(&meta, "ОсновнаяСхемаКомпоновкиДанных")?;
        if matches!(main_schema, Value::Undefined) {
            ex.construct_by_name("СхемаКомпоновкиДанных", &mut [])?
        } else {
            let m = manager(ex, ObjKind::Report, name)?;
            let object = new_processor(ex, &m)?;
            ex.get_member(&object, "СхемаКомпоновкиДанных")?
        }
    };
    let source = ex.construct_by_name(
        "ИсточникДоступныхНастроекКомпоновкиДанных",
        &mut [Arg::Val(schema)],
    )?;
    let filter = ex.construct_by_name("Структура", &mut [])?;
    Ok(vec![
        ("КлючНазначенияИспользования", Value::from("")),
        ("КлючВарианта", Value::Undefined),
        ("ПредставлениеВарианта", Value::Undefined),
        ("Вариант", Value::Undefined),
        ("ПользовательскиеНастройки", Value::Undefined),
        ("КлючПользовательскихНастроек", Value::Undefined),
        ("ПредставлениеПользовательскихНастроек", Value::Undefined),
        ("ФиксированныеНастройки", Value::Undefined),
        ("СформироватьПриОткрытии", Value::Undefined),
        ("СкомпоноватьПриОткрытии", Value::Undefined),
        ("Отбор", filter),
        ("Расшифровка", Value::Undefined),
        ("ТолькоПросмотр", Value::Undefined),
        ("ЗакрыватьПриВыборе", Value::Undefined),
        ("ИсточникДоступныхНастроек", source),
    ])
}

const REPORT_PROPS: [(&str, &str, &str); 4] = [
    ("ReportFormType", "ТипФормыОтчета", "Main"),
    (
        "ReportResultViewMode",
        "РежимОтображенияРезультатаОтчета",
        "Auto",
    ),
    ("AutoShowState", "РежимАвтоОтображенияСостояния", "Auto"),
    (
        "ViewModeApplicationOnSetReportResult",
        "ПрименениеРежимаОтображенияПриУстановкеРезультатаОтчета",
        "Auto",
    ),
];

pub(crate) fn system_enum_value(
    ex: &mut Execution,
    ty: &str,
    name: &str,
) -> Result<Value, Exception> {
    let types = ex.runtime().types();
    let Some(t) = types.by_name(ty).and_then(|t| types.catalog_type(t)) else {
        return Err(ex.error(bsl_vm::HostError::not_implemented(
            ty,
            "системное перечисление",
        )));
    };
    let manager = ex.system_enum(t)?;
    if matches!(manager, Value::Undefined) {
        return Err(ex.error(bsl_vm::HostError::not_implemented(
            ty,
            "системное перечисление",
        )));
    }
    ex.get_member(&manager, name)
}

fn report_extension(
    ex: &mut Execution,
    spec: &FormSpec,
    main: &str,
    report: &str,
    purpose: &str,
) -> Result<(crate::form::ReportExtension, bool), Exception> {
    let ext_active = crate::proto::extmd::active_ext().filter(|e| e.name == report);
    let object = match &ext_active {
        Some(ext) => ext.full_name_ru(),
        None => format!("Отчет.{report}"),
    };
    let suffix = if purpose.is_empty() {
        String::new()
    } else {
        format!("/{purpose}")
    };
    let storage = ex.global_property("ХранилищеСистемныхНастроек")?;
    let load = |ex: &mut Execution, key: String| {
        ex.call_method(
            &storage,
            "Загрузить",
            &mut [
                Arg::Val(Value::from(key.as_str())),
                Arg::Val(Value::from("")),
            ],
            true,
        )
    };
    let saved = load(ex, format!("{object}{suffix}/КлючТекущегоВарианта"))?;
    let saved_user = match &saved {
        Value::Undefined => Value::Undefined,
        Value::String(k) => load(
            ex,
            format!(
                "{object}/{}{suffix}/КлючТекущихПользовательскихНастроек",
                k.to_string_lossy()
            ),
        )?,
        _ => {
            return Err(ex.error(bsl_vm::HostError::not_implemented(
                crate::form::FORM,
                "КлючТекущегоВарианта: сохранённый ключ не строкой",
            )));
        }
    };
    let first = if let Some(ext) = &ext_active {
        match &ext.main_dcs_xml {
            Some(xml) => {
                let schema = dcs_objects::schema_from_xml(ex, xml).map_err(|e| ex.call_error(e))?;
                let list = ex.get_member(&schema, "ВариантыНастроек")?;
                let count = ex.call_method(&list, "Количество", &mut [], true)?;
                if bsl_vm::ops::equal(&count, &Value::from(0)) {
                    None
                } else {
                    let v =
                        ex.call_method(&list, "Получить", &mut [Arg::Val(Value::from(0))], true)?;
                    let name = ex.get_member(&v, "Имя")?;
                    let presentation = match ex.get_member(&v, "Представление")? {
                        Value::String(s) => s.to_string_lossy(),
                        _ => String::new(),
                    };
                    Some((name, presentation))
                }
            }
            None => None,
        }
    } else {
        let md = ex.global_property("Метаданные")?;
        let reports = ex.get_member(&md, "Отчеты")?;
        let meta = ex.get_member(&reports, report)?;
        let main_schema = ex.get_member(&meta, "ОсновнаяСхемаКомпоновкиДанных")?;
        if matches!(main_schema, Value::Undefined) {
            None
        } else {
            let m = manager(ex, ObjKind::Report, report)?;
            let o = new_processor(ex, &m)?;
            let schema = ex.get_member(&o, "СхемаКомпоновкиДанных")?;
            let list = ex.get_member(&schema, "ВариантыНастроек")?;
            let count = ex.call_method(&list, "Количество", &mut [], true)?;
            if bsl_vm::ops::equal(&count, &Value::from(0)) {
                None
            } else {
                let v = ex.call_method(&list, "Получить", &mut [Arg::Val(Value::from(0))], true)?;
                let name = ex.get_member(&v, "Имя")?;
                let presentation = match ex.get_member(&v, "Представление")? {
                    Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                };
                Some((name, presentation))
            }
        }
    };
    let (variant_key, variant_presentation, mirrored) = match (&saved, first) {
        (Value::Undefined, Some((n, p))) => (n, p, true),
        (Value::Undefined, None) => (Value::Undefined, String::new(), false),
        (s, Some((n, p))) if bsl_vm::ops::equal(s, &n) => (s.clone(), p, true),
        (s, _) => (s.clone(), String::new(), false),
    };
    let mut values = Vec::with_capacity(REPORT_PROPS.len());
    for (tag, ty, default) in REPORT_PROPS {
        let name = spec
            .report_props
            .iter()
            .find(|(t, _)| *t == tag)
            .map_or(default, |(_, v)| v.as_str());
        values.push(system_enum_value(ex, ty, name)?);
    }
    let mut values = values.into_iter();
    let mut next = || values.next().unwrap_or(Value::Undefined);
    Ok((
        crate::form::ReportExtension {
            variant_key,
            variant_presentation,
            variant_attr: spec.variant_appearance.clone(),
            main: main.to_string(),
            object: object.clone(),
            user_settings_key: saved_user,
            user_settings_presentation: String::new(),
            variant_modified: false,
            user_settings_modified: false,
            user_settings_unread: false,
            form_type: next(),
            view_mode: next(),
            auto_show: next(),
            view_application: next(),
            quick_items: None,
            broken: false,
        },
        mirrored,
    ))
}

fn report_variants(ex: &mut Execution, report: &str) -> Result<Vec<(String, String)>, Exception> {
    let schema = if let Some(ext) = crate::proto::extmd::active_ext().filter(|e| e.name == report) {
        let Some(xml) = &ext.main_dcs_xml else {
            return Ok(Vec::new());
        };
        dcs_objects::schema_from_xml(ex, xml).map_err(|e| ex.call_error(e))?
    } else {
        let md = ex.global_property("Метаданные")?;
        let reports = ex.get_member(&md, "Отчеты")?;
        let meta = ex.get_member(&reports, report)?;
        if matches!(
            ex.get_member(&meta, "ОсновнаяСхемаКомпоновкиДанных")?,
            Value::Undefined
        ) {
            return Ok(Vec::new());
        }
        let m = manager(ex, ObjKind::Report, report)?;
        let o = new_processor(ex, &m)?;
        ex.get_member(&o, "СхемаКомпоновкиДанных")?
    };
    let list = ex.get_member(&schema, "ВариантыНастроек")?;
    let count = match ex.call_method(&list, "Количество", &mut [], true)? {
        Value::Number(n) => n.to_i64().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::new();
    for k in 0..count {
        let v = ex.call_method(&list, "Получить", &mut [Arg::Val(Value::from(k))], true)?;
        let text = |v: Value| match v {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        let name = text(ex.get_member(&v, "Имя")?);
        let presentation = text(ex.get_member(&v, "Представление")?);
        out.push((name, presentation));
    }
    Ok(out)
}

const REPORT_EVENTS: [&str; 5] = [
    "BeforeLoadVariantAtServer",
    "OnLoadVariantAtServer",
    "BeforeLoadUserSettingsAtServer",
    "OnLoadUserSettingsAtServer",
    "OnUpdateUserSettingSetAtServer",
];

fn report_after_create(
    ex: &mut Execution,
    spec: &FormSpec,
    form: &Rc<ServerFormObject>,
    inst: Option<&ModuleInstanceRef>,
    params: &OpenParams,
    main: &str,
    report: &str,
) -> Result<(), Exception> {
    let refuse = |ex: &mut Execution, what: &str| {
        ex.error(bsl_vm::HostError::not_implemented(
            crate::form::FORM,
            &format!("открытие формы отчета: {what}"),
        ))
    };
    let param = |name: &str| {
        params
            .params
            .iter()
            .find(|(n, _)| crate::names::same(n, name))
            .map(|(_, v)| v.clone())
    };
    let find_pair = |en: &str, ru: &str| -> Option<(usize, Value)> {
        if let Some(v) = param(en) {
            Some((0, v))
        } else {
            param(ru).map(|v| (1, v))
        }
    };
    let find_by_lang = |en: &str, ru: &str, lang: usize| -> Option<Value> {
        if lang == 0 { param(en) } else { param(ru) }
    };
    let val_str = |ex: &mut Execution, v: &Value| -> String {
        match v {
            Value::Undefined => String::new(),
            Value::String(s) => s.to_string_lossy(),
            other => ex
                .present(other)
                .map(|s| s.to_string_lossy())
                .unwrap_or_default(),
        }
    };
    for name in ["Расшифровка", "ФиксированныеНастройки"] {
        if param(name).is_some_and(|v| !matches!(v, Value::Undefined)) {
            return Err(refuse(ex, &format!("параметр {name} (не наблюдалось)")));
        }
    }
    let handles = REPORT_EVENTS.iter().any(|e| spec.handler(e).is_some());
    if handles && let Some(f) = param("Отбор") {
        let n = ex.call_method(&f, "Количество", &mut [], true)?;
        if !bsl_vm::ops::equal(&n, &Value::from(0)) {
            return Err(refuse(ex, "параметр Отбор с событиями варианта"));
        }
    }
    if handles && param("СформироватьПриОткрытии").is_some_and(|v| matches!(v, Value::Bool(true)))
    {
        return Err(refuse(
            ex,
            "СформироватьПриОткрытии с событиями варианта (не наблюдалось)",
        ));
    }
    let fire =
        |ex: &mut Execution, event: &str, args: Vec<Value>| -> Result<Vec<Value>, Exception> {
            match (spec.handler(event), inst) {
                (Some(h), Some(inst)) => call_handler(ex, inst, h, args),
                _ => Ok(Vec::new()),
            }
        };
    let variants = report_variants(ex, report)?;
    let (left, user_key) = {
        let r = form.report_state();
        let Some(r) = r.as_ref() else {
            return Ok(());
        };
        (r.variant_key.clone(), r.user_settings_key.clone())
    };
    let attr = form.attribute(main).unwrap_or(Value::Undefined);
    let full = match crate::proto::extmd::active_ext().filter(|e| e.name == report) {
        Some(ext) => ext.full_name_ru(),
        None => format!("Отчет.{report}"),
    };
    let composer = ex.get_member(&attr, "КомпоновщикНастроек").ok();

    let mut loaded = false;
    let mut loaded_settings: Option<Value> = None;
    if let (Some(comp), Some((_, v))) = (&composer, find_pair("Variant", "Вариант")) {
        if dcs_objects::is_settings(&v) {
            fire(ex, "BeforeLoadVariantAtServer", vec![v.clone()])?;
            ex.call_method(
                comp,
                "ЗагрузитьНастройки",
                &mut [Arg::Val(v.clone())],
                false,
            )?;
            loaded = true;
            loaded_settings = Some(v);
        } else if !matches!(v, Value::Undefined) {
            let addr = val_str(ex, &v);
            if !addr.is_empty() {
                if addr.to_ascii_lowercase().starts_with("e1cib/tempstorage/") {
                    let stored = ex.call_global(
                        "ПолучитьИзВременногоХранилища",
                        &mut [Arg::Val(Value::from(addr.as_str()))],
                    )?;
                    if dcs_objects::is_settings(&stored) {
                        fire(ex, "BeforeLoadVariantAtServer", vec![stored.clone()])?;
                        ex.call_method(
                            comp,
                            "ЗагрузитьНастройки",
                            &mut [Arg::Val(stored.clone())],
                            false,
                        )?;
                        loaded = true;
                        loaded_settings = Some(stored);
                    }
                } else {
                    return Err(ex.error(bsl_vm::HostError::text(
                        &format!("Неверный адрес временного хранилища: {addr}"),
                        &format!("Invalid temporary storage address: {addr}"),
                    )));
                }
            }
        }
    }

    let mut given: Option<String> = None;
    if let Some((lang, vk)) = find_pair("VariantKey", "КлючВарианта") {
        let pres = find_by_lang("VariantPresentation", "ПредставлениеВарианта", lang)
            .unwrap_or(Value::Undefined);
        if matches!(vk, Value::Undefined) {
            if loaded && let Some(r) = form.report_state().as_mut() {
                r.variant_key = Value::Undefined;
            }
            if !matches!(pres, Value::Undefined) {
                let p = val_str(ex, &pres);
                form.set_variant_presentation(ex, p)
                    .map_err(|e| ex.call_error(e))?;
            }
        } else {
            let vk_str = match &vk {
                Value::String(s) => s.to_string_lossy(),
                _ if !loaded => {
                    return Err(refuse(ex, "КлючВарианта не строкой (не наблюдалось)"));
                }
                other => val_str(ex, other),
            };
            given = Some(vk_str.clone());
            let resolved_pres = if matches!(pres, Value::Undefined) {
                let storage = ex.global_property("ХранилищеВариантовОтчетов")?;
                let desc = ex
                    .call_method(
                        &storage,
                        "ПолучитьОписание",
                        &mut [
                            Arg::Val(Value::from(full.as_str())),
                            Arg::Val(Value::from(vk_str.as_str())),
                        ],
                        true,
                    )
                    .unwrap_or(Value::Undefined);
                if matches!(desc, Value::Undefined) {
                    String::new()
                } else {
                    let p = ex
                        .get_member(&desc, "Представление")
                        .unwrap_or(Value::Undefined);
                    val_str(ex, &p)
                }
            } else {
                val_str(ex, &pres)
            };
            if let Some(r) = form.report_state().as_mut() {
                r.variant_key = vk;
            }
            form.set_variant_presentation(ex, resolved_pres)
                .map_err(|e| ex.call_error(e))?;
        }
    }

    let mut no_variant = false;
    let reset = !loaded && given.is_none() && matches!(left, Value::Undefined);
    if loaded {
        fire(
            ex,
            "OnLoadVariantAtServer",
            vec![loaded_settings.unwrap_or(Value::Undefined)],
        )?;
    } else if variants.is_empty() {
        let key = match (&given, &left) {
            (Some(k), _) => Some(k.clone()),
            (None, Value::Undefined) => None,
            (None, other) => Some(val_str(ex, other)),
        };
        match key {
            None => no_variant = true,
            Some(key) => {
                if let Some(r) = form.report_state().as_mut() {
                    r.variant_key = Value::from(key.as_str());
                }
                let purpose = form.purpose();
                let object = if purpose.is_empty() {
                    format!("{full}/КлючТекущегоВарианта")
                } else {
                    format!("{full}/{purpose}/КлючТекущегоВарианта")
                };
                let system = ex.global_property("ХранилищеСистемныхНастроек")?;
                ex.call_method(
                    &system,
                    "Сохранить",
                    &mut [
                        Arg::Val(Value::from(object.as_str())),
                        Arg::Val(Value::from("")),
                        Arg::Val(Value::from(key.as_str())),
                    ],
                    false,
                )?;
                let storage = ex.global_property("ХранилищеВариантовОтчетов")?;
                let settings = ex.call_method(
                    &storage,
                    "Загрузить",
                    &mut [
                        Arg::Val(Value::from(full.as_str())),
                        Arg::Val(Value::from(key.as_str())),
                    ],
                    true,
                )?;
                let settings = if dcs_objects::is_settings(&settings) {
                    settings
                } else {
                    Value::Undefined
                };
                let mut presentation = String::new();
                if !matches!(settings, Value::Undefined) {
                    let desc = ex.call_method(
                        &storage,
                        "ПолучитьОписание",
                        &mut [
                            Arg::Val(Value::from(full.as_str())),
                            Arg::Val(Value::from(key.as_str())),
                        ],
                        true,
                    )?;
                    if !matches!(desc, Value::Undefined) {
                        let p = ex.get_member(&desc, "Представление")?;
                        presentation = val_str(ex, &p);
                    }
                }
                fire(ex, "BeforeLoadVariantAtServer", vec![settings.clone()])?;
                let settings = if matches!(settings, Value::Undefined) {
                    settings
                } else {
                    let comp = match &composer {
                        Some(c) => c.clone(),
                        None => ex.get_member(&attr, "КомпоновщикНастроек")?,
                    };
                    let settings = dcs_objects::restore_variant_settings(ex, &comp, &settings)
                        .map_err(|e| ex.call_error(e))?;
                    ex.call_method(
                        &comp,
                        "ЗагрузитьНастройки",
                        &mut [Arg::Val(settings.clone())],
                        false,
                    )?;
                    settings
                };
                form.set_variant_presentation(ex, presentation)
                    .map_err(|e| ex.call_error(e))?;
                if let Some(r) = form.report_state().as_mut() {
                    r.variant_modified = false;
                }
                fire(ex, "OnLoadVariantAtServer", vec![settings])?;
            }
        }
    } else {
        let key = match (given, &left) {
            (Some(k), _) => k,
            (None, Value::String(s)) => s.to_string_lossy(),
            (None, _) => variants.first().map(|(n, _)| n.clone()).unwrap_or_default(),
        };
        let (settings, presentation, _) =
            crate::proto::report_form::variant_settings(ex, &variants, &attr, &full, &key)
                .map_err(|e| refuse(ex, &e.told()))?;
        if let Some(r) = form.report_state().as_mut() {
            r.variant_key = Value::from(key.as_str());
        }
        let purpose = form.purpose();
        let object = if purpose.is_empty() {
            format!("{full}/КлючТекущегоВарианта")
        } else {
            format!("{full}/{purpose}/КлючТекущегоВарианта")
        };
        let storage = ex.global_property("ХранилищеСистемныхНастроек")?;
        ex.call_method(
            &storage,
            "Сохранить",
            &mut [
                Arg::Val(Value::from(object.as_str())),
                Arg::Val(Value::from("")),
                Arg::Val(Value::from(key.as_str())),
            ],
            false,
        )?;
        fire(ex, "BeforeLoadVariantAtServer", vec![settings.clone()])?;
        let comp = match &composer {
            Some(c) => c.clone(),
            None => ex.get_member(&attr, "КомпоновщикНастроек")?,
        };
        let settings = dcs_objects::restore_variant_settings(ex, &comp, &settings)
            .map_err(|e| ex.call_error(e))?;
        ex.call_method(
            &comp,
            "ЗагрузитьНастройки",
            &mut [Arg::Val(settings.clone())],
            false,
        )?;
        form.set_variant_presentation(ex, presentation)
            .map_err(|e| ex.call_error(e))?;
        if let Some(r) = form.report_state().as_mut() {
            r.variant_modified = false;
        }
        fire(ex, "OnLoadVariantAtServer", vec![settings])?;
    }

    let mut us_loaded = false;
    let mut loaded_us: Option<Value> = None;
    if let (Some(comp), Some((_, u))) = (
        &composer,
        find_pair("UserSettings", "ПользовательскиеНастройки"),
    ) && dcs_objects::is_user_settings(&u)
    {
        fire(
            ex,
            "BeforeLoadUserSettingsAtServer",
            vec![u.clone(), Value::Bool(false)],
        )?;
        ex.call_method(
            comp,
            "ЗагрузитьПользовательскиеНастройки",
            &mut [Arg::Val(u.clone())],
            false,
        )?;
        us_loaded = true;
        loaded_us = Some(u);
    }

    if let Some((lang, usk)) = find_pair("UserSettingsKey", "КлючПользовательскихНастроек")
        && !matches!(usk, Value::Undefined)
    {
        if let Some(r) = form.report_state().as_mut() {
            r.user_settings_key = usk.clone();
        }
        if let Some(usp) = find_by_lang(
            "UserSettingsPresentation",
            "ПредставлениеПользовательскихНастроек",
            lang,
        ) {
            let p = val_str(ex, &usp);
            if let Some(r) = form.report_state().as_mut() {
                r.user_settings_presentation = p;
            }
        } else if let Some(vk) = find_by_lang("VariantKey", "КлючВарианта", lang)
            && !matches!(vk, Value::Undefined)
        {
            let vkey = form
                .report_state()
                .as_ref()
                .map(|r| val_str(ex, &r.variant_key))
                .unwrap_or_default();
            let obj_key = format!("{full}/{vkey}");
            let usk_str = val_str(ex, &usk);
            if let Ok(storage) = ex.global_property("ХранилищеНастроекОтчетов")
                && let Ok(desc) = ex.call_method(
                    &storage,
                    "ПолучитьОписание",
                    &mut [
                        Arg::Val(Value::from(obj_key.as_str())),
                        Arg::Val(Value::from(usk_str.as_str())),
                    ],
                    true,
                )
                && !matches!(desc, Value::Undefined)
                && let Ok(p) = ex.get_member(&desc, "Представление")
            {
                let pres = val_str(ex, &p);
                if let Some(r) = form.report_state().as_mut() {
                    r.user_settings_presentation = pres;
                }
            }
        }
    }

    if us_loaded {
        fire(
            ex,
            "OnLoadUserSettingsAtServer",
            vec![loaded_us.unwrap_or(Value::Undefined), Value::Bool(false)],
        )?;
        fire(
            ex,
            "OnUpdateUserSettingSetAtServer",
            vec![Value::Bool(true)],
        )?;
    } else if no_variant {
        fire(
            ex,
            "OnUpdateUserSettingSetAtServer",
            vec![Value::Bool(true)],
        )?;
    } else {
        let cur_user_key = form
            .report_state()
            .as_ref()
            .map(|r| r.user_settings_key.clone())
            .unwrap_or(user_key);
        let comp = match &composer {
            Some(c) => c.clone(),
            None => ex.get_member(&attr, "КомпоновщикНастроек")?,
        };
        if !matches!(cur_user_key, Value::Undefined) {
            let vkey = form
                .report_state()
                .as_ref()
                .map(|r| r.variant_key.clone())
                .unwrap_or(Value::Undefined);
            let object = format!("{full}/{}", val_str(ex, &vkey));
            let storage = crate::proto::report_form::user_settings_storage(ex, report)?;
            let saved = ex.call_method(
                &storage,
                "Загрузить",
                &mut [
                    Arg::Val(Value::from(object.as_str())),
                    Arg::Val(cur_user_key.clone()),
                ],
                true,
            )?;
            let mut presentation = String::new();
            let (user, standard) = if dcs_objects::is_user_settings(&saved) {
                let desc = ex.call_method(
                    &storage,
                    "ПолучитьОписание",
                    &mut [
                        Arg::Val(Value::from(object.as_str())),
                        Arg::Val(cur_user_key.clone()),
                    ],
                    true,
                )?;
                if !matches!(desc, Value::Undefined) {
                    let p = ex.get_member(&desc, "Представление")?;
                    presentation = val_str(ex, &p);
                }
                (saved, false)
            } else if matches!(saved, Value::Undefined) {
                (ex.get_member(&comp, "ПользовательскиеНастройки")?, true)
            } else {
                return Err(refuse(
                    ex,
                    "сохраненные пользовательские настройки не того типа (не наблюдалось)",
                ));
            };
            fire(
                ex,
                "BeforeLoadUserSettingsAtServer",
                vec![user.clone(), Value::Bool(standard)],
            )?;
            if !standard {
                ex.call_method(
                    &comp,
                    "ЗагрузитьПользовательскиеНастройки",
                    &mut [Arg::Val(user.clone())],
                    false,
                )?;
            }
            if let Some(r) = form.report_state().as_mut() {
                r.user_settings_presentation = presentation;
                r.user_settings_modified = false;
            }
            fire(
                ex,
                "OnLoadUserSettingsAtServer",
                vec![user, Value::Bool(standard)],
            )?;
            fire(
                ex,
                "OnUpdateUserSettingSetAtServer",
                vec![Value::Bool(true)],
            )?;
            return Ok(());
        }
        let vkey = form.report_state().as_ref().map(|r| r.variant_key.clone());
        let vkey = val_str(ex, &vkey.unwrap_or(Value::Undefined));
        let last = last_user_settings(ex, &full, &vkey, &form.purpose())?;
        if let LastSettings::Unread(why) = &last {
            unread_settings(ex, &full, &vkey, why)?;
            if let Some(r) = form.report_state().as_mut() {
                r.user_settings_unread = true;
            }
        }
        for _ in 0..if reset { 2 } else { 1 } {
            let (user, standard) = match &last {
                LastSettings::Read(v) => (v.clone(), false),
                _ => (ex.get_member(&comp, "ПользовательскиеНастройки")?, true),
            };
            fire(
                ex,
                "BeforeLoadUserSettingsAtServer",
                vec![user.clone(), Value::Bool(standard)],
            )?;
            if !standard {
                ex.call_method(
                    &comp,
                    "ЗагрузитьПользовательскиеНастройки",
                    &mut [Arg::Val(user.clone())],
                    false,
                )?;
            }
            if let Some(r) = form.report_state().as_mut() {
                r.user_settings_modified = false;
            }
            fire(
                ex,
                "OnLoadUserSettingsAtServer",
                vec![user, Value::Bool(standard)],
            )?;
            fire(
                ex,
                "OnUpdateUserSettingSetAtServer",
                vec![Value::Bool(true)],
            )?;
        }
    }
    Ok(())
}

pub(crate) enum LastSettings {
    None,
    Read(Value),
    Unread(String),
}

pub(crate) fn unread_settings(
    ex: &mut Execution,
    report: &str,
    variant: &str,
    why: &str,
) -> Result<(), Exception> {
    eprintln!(
        "yellowcode: warning: {report}/{variant}: the last settings of the user are not read and stay as they are: {why}"
    );
    let text = "Сохраненные настройки отчета не прочитаны, показаны стандартные. Прежние настройки не изменены.";
    ex.call_global("Сообщить", &mut [Arg::Val(Value::from(text))])?;
    Ok(())
}

pub(crate) fn last_settings_key(report: &str, variant: &str, purpose: &str) -> String {
    let purpose = match purpose {
        "" => String::new(),
        p => format!("/{p}"),
    };
    format!("{report}/{variant}{purpose}/ТекущиеПользовательскиеНастройки")
}

pub(crate) fn last_user_settings(
    ex: &mut Execution,
    report: &str,
    variant: &str,
    purpose: &str,
) -> Result<LastSettings, Exception> {
    let storage = ex.global_property("ХранилищеСистемныхНастроек")?;
    let key = last_settings_key(report, variant, purpose);
    let loaded = ex.call_method(
        &storage,
        "Загрузить",
        &mut [
            Arg::Val(Value::from(key.as_str())),
            Arg::Val(Value::from("")),
        ],
        true,
    );
    Ok(match loaded {
        Ok(v) if dcs_objects::is_user_settings(&v) => LastSettings::Read(v),
        Ok(Value::Undefined) => LastSettings::None,
        Ok(_) => LastSettings::Unread("a value of another type".into()),
        Err(e) => LastSettings::Unread(crate::proto::exc_text(&e)),
    })
}

fn manager(ex: &mut Execution, kind: ObjKind, name: &str) -> Result<Value, Exception> {
    let coll = ex.global_property(kind.collection(Lang::Ru))?;
    ex.get_member(&coll, name)
}

fn new_processor(ex: &mut Execution, manager: &Value) -> Result<Value, Exception> {
    match appobj::objects::processor_of_form(ex, manager) {
        Some(made) => made.map_err(|e| ex.call_error(e)),
        None => ex.call_method(manager, "Создать", &mut [], true),
    }
}

fn create_method(kind: ObjKind) -> Option<&'static str> {
    Some(match kind {
        ObjKind::Catalog | ObjKind::ChartOfCharacteristicTypes => "СоздатьЭлемент",
        ObjKind::Document => "СоздатьДокумент",
        ObjKind::DataProcessor | ObjKind::Report => "Создать",
        ObjKind::ExchangePlan => "СоздатьУзел",
        ObjKind::ChartOfAccounts => "СоздатьСчет",
        ObjKind::ChartOfCalculationTypes => "СоздатьВидРасчета",
        ObjKind::BusinessProcess => "СоздатьБизнесПроцесс",
        ObjKind::Task => "СоздатьЗадачу",
        _ => return None,
    })
}

enum Seed {
    Fill(Value, Option<String>),
    Copy(Value),
    Folder(Value),
}

fn new_record_period(
    ex: &mut Execution,
    v: &Value,
    given: Option<&Value>,
    from_given: bool,
) -> Result<(), Exception> {
    let empty = |v: &Value| !matches!(v, Value::Date(d) if *d != bsl_prim::BslDate::EMPTY);
    let Ok(period) = ex.get_member(v, "Период") else {
        return Ok(());
    };
    let key = given.and_then(|s| {
        bsl_stdlib::structure_get(s, "Период").or_else(|| bsl_stdlib::structure_get(s, "Period"))
    });
    if let Some(key) = key.filter(|k| !empty(k)) {
        if from_given {
            return ex.set_member(v, "Период", key);
        }
        if !empty(&period) {
            return Ok(());
        }
    }
    let now = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
    ex.set_member(v, "Период", now)
}

fn record_manager_of(ty: &TypeDesc) -> Option<&str> {
    match ty.types.as_slice() {
        [t] => t.strip_prefix("cfg:InformationRegisterRecordManager."),
        _ => None,
    }
}

fn empty_record(ex: &mut Execution, register: &str) -> Result<Value, Exception> {
    let m = manager(ex, ObjKind::InformationRegister, register)?;
    let v = ex.call_method(&m, "СоздатьМенеджерЗаписи", &mut [], true)?;
    for field in data::record_manager_names(ex, &v, register)? {
        ex.set_member(&v, &field, Value::Undefined)?;
    }
    data::to_form(ex, &v)
}

fn plain_type(t: &str) -> bool {
    t.starts_with("xs:")
        || matches!(
            t,
            "v8:UUID" | "v8:StandardPeriod" | "v8:StandardBeginningDate"
        )
        || t.strip_prefix("cfg:")
            .is_some_and(|n| n.split_once('.').is_some_and(|(k, _)| k.ends_with("Ref")))
}

pub(crate) fn type_description(
    ex: &mut Execution,
    ty: &TypeDesc,
) -> Result<Option<Value>, Exception> {
    field_description(
        ex,
        &FieldType {
            ty: ty.clone(),
            fixed: false,
            nonnegative: false,
        },
    )
}

#[derive(Clone)]
pub(crate) struct FieldType {
    pub(crate) ty: TypeDesc,
    fixed: bool,
    nonnegative: bool,
}

pub(crate) fn field_qualifiers(text: &str) -> std::collections::HashMap<String, (bool, bool)> {
    let mut described: std::collections::HashMap<String, (bool, bool)> = Default::default();
    if let Ok(doc) = xml_tree::parse(text) {
        for q in doc.descendants() {
            let fixed = match (q.tag_name().name(), q.text().map(str::trim)) {
                ("AllowedLength", Some("Fixed")) => true,
                ("AllowedSign", Some("Nonnegative")) => false,
                _ => continue,
            };
            let mut up = q.ancestors().filter_map(|a| match a.tag_name().name() {
                "Attribute" | "Column" => a.attribute("name").map(str::to_string),
                "AdditionalColumns" => a.attribute("table").map(str::to_string),
                "Parameter" => a.attribute("name").map(|n| format!("?{n}")),
                _ => None,
            });
            let Some(own) = up.next() else { continue };
            let path = up
                .next()
                .map_or_else(|| own.clone(), |of| format!("{of}.{own}"));
            let flags = described.entry(path).or_default();
            if fixed {
                flags.0 = true;
            } else {
                flags.1 = true;
            }
        }
    }
    described
}

fn field_types(
    cfg: &md_model::Configuration,
    text: &str,
    desc: &form_model::FormDesc,
    additional: &[(String, String, TypeDesc)],
) -> Vec<(String, FieldType)> {
    let described = field_qualifiers(text);
    let columns = desc.attributes.iter().flat_map(|a| {
        (a.columns.iter()).map(move |c| (format!("{}.{}", a.name, c.name), c.ty.clone()))
    });
    let own = desc
        .attributes
        .iter()
        .map(|a| (a.name.clone(), a.ty.clone()));
    let added = additional
        .iter()
        .map(|(table, name, ty)| (format!("{table}.{name}"), ty.clone()));
    own.chain(columns)
        .chain(added)
        .filter(|(_, ty)| !ty.types.is_empty())
        .map(|(path, ty)| {
            let (fixed, nonnegative) = described.get(&path).copied().unwrap_or_default();
            let own = FieldType {
                ty,
                fixed,
                nonnegative,
            };
            let field = match type_set(cfg, &own) {
                Some(set) if !set.many && !set.field.ty.types.is_empty() => set.field,
                _ => own,
            };
            (path, field)
        })
        .collect()
}

pub(crate) struct WideType {
    field: FieldType,
    sets: Vec<String>,
    described: std::cell::OnceCell<Option<Value>>,
}

fn value_type(t: &str) -> Option<&'static str> {
    match t {
        "v8:ValueListType" => Some("СписокЗначений"),
        "v8ui:Picture" => Some("Картинка"),
        "v8:TypeDescription" => Some("ОписаниеТипов"),
        _ => None,
    }
}

fn names_a_kind(t: &str) -> bool {
    (t.strip_prefix("cfg:")).is_some_and(|name| name.ends_with("Ref") && !name.contains('.'))
}

fn wide_types(
    cfg: &md_model::Configuration,
    desc: &form_model::FormDesc,
    additional: &[(String, String, TypeDesc)],
) -> Vec<(String, Rc<WideType>)> {
    let own = desc
        .attributes
        .iter()
        .flat_map(|a| (a.columns.iter()).map(move |c| (format!("{}.{}", a.name, c.name), &c.ty)));
    let added = (additional.iter()).map(|(table, name, ty)| (format!("{table}.{name}"), ty));
    own.chain(added)
        .filter_map(|(path, ty)| {
            let whole = FieldType {
                ty: ty.clone(),
                fixed: false,
                nonnegative: false,
            };
            let (mut field, mut sets) = match type_set(cfg, &whole) {
                Some(set) => (set.field, set.sets),
                None => (whole, Vec::new()),
            };
            field.ty.types.retain(|t| {
                let set = names_a_kind(t) || value_type(t).is_some();
                if set {
                    sets.push(t.clone());
                }
                !set
            });
            (!sets.is_empty()).then(|| {
                (
                    path,
                    Rc::new(WideType {
                        field,
                        sets,
                        described: Default::default(),
                    }),
                )
            })
        })
        .collect()
}

pub(crate) fn wide_description(
    ex: &mut Execution,
    wide: &WideType,
) -> Result<Option<Value>, Exception> {
    if let Some(known) = wide.described.get() {
        return Ok(known.clone());
    }
    let made = describe_wide(ex, wide)?;
    Ok(wide.described.get_or_init(|| made).clone())
}

fn describe_wide(ex: &mut Execution, wide: &WideType) -> Result<Option<Value>, Exception> {
    let list = ex.construct_by_name("Массив", &mut [])?;
    for set in &wide.sets {
        if let Some(name) = value_type(set) {
            let t = ex.call_global("Тип", &mut [Arg::Val(Value::from(name))])?;
            ex.call_method(&list, "Добавить", &mut [Arg::Val(t)], false)?;
            continue;
        }
        let name = set.strip_prefix("cfg:").unwrap_or(set);
        let Some(types) = bsl_stdlib::types_of_set(ex, name)? else {
            return Ok(None);
        };
        for t in types {
            ex.call_method(&list, "Добавить", &mut [Arg::Val(Value::Type(t))], false)?;
        }
    }
    described_types(ex, &wide.field, list, |_| None)
}

pub(crate) fn field_description(
    ex: &mut Execution,
    field: &FieldType,
) -> Result<Option<Value>, Exception> {
    description_of(ex, field, |_| None)
}

pub(crate) fn attribute_description(
    ex: &mut Execution,
    field: &FieldType,
) -> Result<Option<Value>, Exception> {
    description_of(ex, field, attribute_type)
}

fn attribute_type(t: &str) -> Option<&'static str> {
    Some(match t {
        "v8:ValueTable" => "ТаблицаЗначений",
        "v8:ValueTree" => "ДеревоЗначений",
        "v8:ValueListType" => "СписокЗначений",
        "v8:TypeDescription" => "ОписаниеТипов",
        "v8ui:FormattedString" => "ФорматированнаяСтрока",
        "v8ui:Color" => "Цвет",
        "v8ui:Font" => "Шрифт",
        "v8ui:Picture" => "Картинка",
        _ => match t.split_once(':')? {
            ("xs" | "cfg" | "v8" | "v8ui", _) => return None,
            (_, "SpreadsheetDocument") => "ТабличныйДокумент",
            (_, "TextDocument") => "ТекстовыйДокумент",
            (_, "FormattedDocument") => "ФорматированныйДокумент",
            _ => return None,
        },
    })
}

fn description_of(
    ex: &mut Execution,
    field: &FieldType,
    named: fn(&str) -> Option<&'static str>,
) -> Result<Option<Value>, Exception> {
    if field.ty.types.is_empty() {
        return Ok(None);
    }
    let list = ex.construct_by_name("Массив", &mut [])?;
    described_types(ex, field, list, named)
}

fn described_types(
    ex: &mut Execution,
    field: &FieldType,
    list: Value,
    named: fn(&str) -> Option<&'static str>,
) -> Result<Option<Value>, Exception> {
    let ty = &field.ty;
    for t in &ty.types {
        let Some((prefix, local)) = t.split_once(':') else {
            return Ok(None);
        };
        let own = named(t);
        let ns = match prefix {
            _ if own.is_some() => "",
            "xs" => "http://www.w3.org/2001/XMLSchema",
            "cfg" => "http://v8.1c.ru/8.1/data/enterprise/current-config",
            "v8" => "http://v8.1c.ru/8.1/data/core",
            "v8ui" => "http://v8.1c.ru/8.1/data/ui",
            _ => return Ok(None),
        };
        let by_name = match t.as_str() {
            _ if own.is_some() => own,
            "v8:StandardPeriod" => Some("СтандартныйПериод"),
            "v8:StandardBeginningDate" => Some("СтандартнаяДатаНачала"),
            "v8:UUID" => Some("УникальныйИдентификатор"),
            _ if prefix == "cfg" => Some(local),
            _ => None,
        };
        let found = if let Some(name) = by_name {
            ex.call_global("Тип", &mut [Arg::Val(Value::from(name))])
        } else {
            ex.call_global(
                "ИзXMLТипа",
                &mut [Arg::Val(Value::from(local)), Arg::Val(Value::from(ns))],
            )
        };
        let found = match found {
            Ok(Value::Undefined) => return Ok(None),
            Ok(t) => t,
            Err(e @ Exception::Fatal(_)) => return Err(e),
            Err(_) => return Ok(None),
        };
        ex.call_method(&list, "Добавить", &mut [Arg::Val(found)], false)?;
    }
    let (digits, fraction) = ty.number.unwrap_or((0, 0));
    let mut numbers = vec![
        Arg::Val(Value::from(i64::from(digits))),
        Arg::Val(Value::from(i64::from(fraction))),
    ];
    if field.nonnegative {
        let sign = system_enum_value(ex, "ДопустимыйЗнак", "Неотрицательный")?;
        numbers.push(Arg::Val(sign));
    }
    let numbers = ex.construct_by_name("КвалификаторыЧисла", &mut numbers)?;
    let mut strings = vec![Arg::Val(Value::from(i64::from(ty.string_len.unwrap_or(0))))];
    if field.fixed {
        let length = system_enum_value(ex, "ДопустимаяДлина", "Фиксированная")?;
        strings.push(Arg::Val(length));
    }
    let strings = ex.construct_by_name("КвалификаторыСтроки", &mut strings)?;
    let part = system_enum_value(
        ex,
        "ЧастиДаты",
        match ty.date {
            Some(form_model::DateParts::Date) => "Дата",
            Some(form_model::DateParts::Time) => "Время",
            _ => "ДатаВремя",
        },
    )?;
    let dates = ex.construct_by_name("КвалификаторыДаты", &mut [Arg::Val(part)])?;
    Ok(Some(ex.construct_by_name(
        "ОписаниеТипов",
        &mut [
            Arg::Val(list),
            Arg::Val(numbers),
            Arg::Val(strings),
            Arg::Val(dates),
        ],
    )?))
}

fn type_domain(cfg: &md_model::Configuration, ty: &TypeDesc) -> Option<Option<Domain>> {
    let own = FieldType {
        ty: ty.clone(),
        fixed: false,
        nonnegative: false,
    };
    let TypeSet {
        field: FieldType { ty: out, .. },
        many,
        fixed,
        binary,
        ..
    } = type_set(cfg, &own)?;
    Some((!many && out.types.len() == 1).then(|| {
        let fill = match out.types[0].as_str() {
            "xs:string" => fixed.map(Fill::Spaces),
            "xs:base64Binary" => Some(Fill::Zeros(binary.unwrap_or(0))),
            _ => None,
        };
        Domain { ty: out, fill }
    }))
}

struct TypeSet {
    field: FieldType,
    many: bool,
    sets: Vec<String>,
    fixed: Option<u32>,
    binary: Option<u32>,
}

fn type_set(cfg: &md_model::Configuration, own: &FieldType) -> Option<TypeSet> {
    let ty = &own.ty;
    fn set_of<'a>(
        cfg: &'a md_model::Configuration,
        name: &str,
    ) -> Option<Option<&'a md_model::TypeDescription>> {
        let (kind, object) = if let Some(n) = name.strip_prefix("cfg:DefinedType.") {
            (MdKind::DefinedType, n)
        } else {
            (
                MdKind::ChartOfCharacteristicTypes,
                name.strip_prefix("cfg:Characteristic.")?,
            )
        };
        Some(cfg.find(kind, object).and_then(|o| match o.prop("Type") {
            Some(md_model::Value::Type(t)) => Some(t),
            _ => None,
        }))
    }
    if !ty.types.iter().any(|t| set_of(cfg, t).is_some()) {
        return None;
    }
    let mut out = TypeDesc {
        types: Vec::new(),
        string_len: ty.string_len,
        number: ty.number,
        date: ty.date,
    };
    let (mut string_fixed, mut nonnegative) = (own.fixed, own.nonnegative);
    let mut many = false;
    let mut sets: Vec<String> = Vec::new();
    let mut fixed: Option<u32> = None;
    let mut binary: Option<u32> = None;
    let mut seen: Vec<String> = Vec::new();
    let mut stack: Vec<String> = ty.types.iter().rev().cloned().collect();
    while let Some(t) = stack.pop() {
        if let Some(inner) = set_of(cfg, &t) {
            if seen.contains(&t) {
                continue;
            }
            seen.push(t);
            let Some(inner) = inner else { continue };
            if let Some(q) = inner.string {
                out.string_len = Some(q.length);
                string_fixed = q.fixed;
                fixed = q.fixed.then_some(q.length);
            }
            if let Some(q) = inner.binary {
                binary = Some(if q.fixed { q.length } else { 0 });
            }
            if let Some(q) = inner.number {
                out.number = Some((q.digits, q.fraction));
                nonnegative = q.nonnegative;
            }
            if let Some(d) = inner.date {
                out.date = Some(match d {
                    md_model::DateFractions::Date => form_model::DateParts::Date,
                    md_model::DateFractions::Time => form_model::DateParts::Time,
                    md_model::DateFractions::DateTime => form_model::DateParts::DateTime,
                });
            }
            for r in inner.types.iter().rev() {
                if r.set {
                    many = true;
                    sets.push(r.name.to_string());
                } else {
                    stack.push(r.name.to_string());
                }
            }
            continue;
        }
        if t == "v8:Undefined" {
            continue;
        }
        if t.starts_with("cfg:") && !t.contains('.') {
            many = true;
            sets.push(t);
            continue;
        }
        if !out.types.contains(&t) {
            out.types.push(t);
        }
    }
    Some(TypeSet {
        field: FieldType {
            ty: out,
            fixed: string_fixed,
            nonnegative,
        },
        many,
        sets,
        fixed,
        binary,
    })
}

struct Domain {
    ty: TypeDesc,
    fill: Option<Fill>,
}

enum Fill {
    Spaces(u32),
    Zeros(u32),
}

fn domain_initial(ex: &mut Execution, d: &Domain) -> Result<Value, Exception> {
    match d.fill {
        Some(Fill::Spaces(n)) => Ok(Value::from(" ".repeat(n as usize).as_str())),
        Some(Fill::Zeros(n)) => {
            let n = n as usize;
            let mut b64 = "AAAA".repeat(n / 3);
            match n % 3 {
                1 => b64.push_str("AA=="),
                2 => b64.push_str("AAA="),
                _ => {}
            }
            ex.call_global("Base64Значение", &mut [Arg::Val(Value::from(b64.as_str()))])
        }
        None => initial(ex, &d.ty, &[], None, None, None, None, &[], None),
    }
}

const COMMON_PARAMETERS: [(&str, &str); 9] = [
    ("КлючНазначенияИспользования", "PurposeUseKey"),
    ("ЗакрыватьПриЗакрытииВладельца", "CloseOnOwnerClose"),
    (
        "ПараметрыФункциональныхОпций",
        "FunctionalOptionsParameters",
    ),
    ("ТолькоПросмотр", "ReadOnly"),
    ("ОтображениеТаблицы", "TableRepresentation"),
    ("РазрешитьВыборКорня", "AllowRootChoice"),
    ("ПользовательскиеНастройки", "UserSettings"),
    ("КлючПользовательскихНастроек", "UserSettingsKey"),
    ("ФиксированныеНастройки", "FixedSettings"),
];

fn empty_value(ex: &mut Execution, t: &str) -> Option<Result<Value, Exception>> {
    let (name, arg) = match t.rsplit(':').next()? {
        "FormattedString" => ("ФорматированнаяСтрока", Some(Value::from(""))),
        "Picture" => ("Картинка", None),
        "Color" => {
            let mut zero = [0i64; 3].map(|n| Arg::Val(Value::from(n)));
            return Some(ex.construct_by_name("Цвет", &mut zero));
        }
        "StandardBeginningDate" => ("СтандартнаяДатаНачала", None),
        "TypeDescription" => ("ОписаниеТипов", Some(Value::from(""))),
        "ValueStorage" => ("ХранилищеЗначения", Some(Value::Undefined)),
        "TextDocument" => ("ТекстовыйДокумент", None),
        "Font" => {
            let fonts = ex.system_enum(crate::names::type_idx("WindowsFonts"));
            return Some(fonts.and_then(|f| ex.get_member(&f, "ШрифтДиалоговИМеню")));
        }
        "base64Binary" => {
            return Some(ex.call_global("Base64Значение", &mut [Arg::Val(Value::from(""))]));
        }
        _ => return None,
    };
    let mut args: Vec<Arg> = arg.into_iter().map(Arg::Val).collect();
    Some(ex.construct_by_name(name, &mut args))
}

#[allow(clippy::too_many_arguments)]
fn initial(
    ex: &mut Execution,
    ty: &TypeDesc,
    columns: &[(String, Value)],
    main_table: Option<&str>,
    key: Option<&Value>,
    query: Option<&ListSpec>,
    fill: Option<&Seed>,
    record_given: &[String],
    ext_obj_mod: Option<&Arc<CompiledModule>>,
) -> Result<Value, Exception> {
    use form_model::TypeKind as K;
    Ok(match ty.kind() {
        K::String(_) => Value::from(""),
        K::Number { .. } => Value::from(0),
        K::Boolean => Value::Bool(false),
        K::Date(_) => Value::Date(bsl_prim::BslDate::EMPTY),
        K::ValueTable => Value::Object(data::new_coll_with(columns.to_vec(), false)),
        K::ValueTree => Value::Object(data::new_coll_with(columns.to_vec(), true)),
        K::ValueList => ex.construct_by_name("СписокЗначений", &mut [])?,
        K::Ref(t) | K::Enum(t) => match applied(&t) {
            Some((kind, "Ref", name)) => {
                let m = manager(ex, kind, name)?;
                ex.call_method(&m, "ПустаяСсылка", &mut [], true)?
            }
            _ => Value::Undefined,
        },
        K::Other(t) if t == "v8:UUID" => bsl_stdlib::values::new_uuid([0; 16]),
        K::Other(t) if t == "v8:StandardPeriod" => {
            ex.construct_by_name("СтандартныйПериод", &mut [])?
        }
        K::Other(t) if let Some(v) = empty_value(ex, &t) => v?,
        K::Other(t) => match applied(&t) {
            Some((kind, "Object", name)) => {
                if matches!(kind, ObjKind::Report | ObjKind::DataProcessor)
                    && let Some(ext) = crate::proto::extmd::active_ext().filter(|e| e.name == name)
                {
                    let object = crate::extmd_obj::ExternalReportObject::create(
                        ex,
                        ext,
                        ext_obj_mod.cloned(),
                    )?;
                    return data::to_form(ex, &object);
                }
                let object = match key {
                    Some(k) if !matches!(k, Value::Undefined) => {
                        let obj = ex.call_method(k, "ПолучитьОбъект", &mut [], true)?;
                        if matches!(obj, Value::Undefined | Value::Null) {
                            return Err(ex.error(bsl_vm::HostError::text(
                                "Объект не найден",
                                "Object not found",
                            )));
                        }
                        obj
                    }
                    _ if let Some(Seed::Copy(source)) = fill.filter(|_| kind.is_reference()) => {
                        ex.call_method(source, "Скопировать", &mut [], true)?
                    }
                    _ => {
                        let folder = matches!(fill, Some(Seed::Folder(_)))
                            && matches!(
                                kind,
                                ObjKind::Catalog | ObjKind::ChartOfCharacteristicTypes
                            );
                        let method = if folder {
                            Some("СоздатьГруппу")
                        } else {
                            create_method(kind)
                        };
                        let made = match method {
                            Some("Создать") => {
                                manager(ex, kind, name).and_then(|m| new_processor(ex, &m))
                            }
                            Some(method) => manager(ex, kind, name)
                                .and_then(|m| ex.call_method(&m, method, &mut [], true)),
                            None => return Ok(Value::Undefined),
                        };
                        match made {
                            Ok(o) => {
                                match fill.filter(|_| kind.is_reference()) {
                                    Some(Seed::Fill(data, Some(text))) => {
                                        appobj::objects::fill_with_text(
                                            ex,
                                            &o,
                                            data.clone(),
                                            text,
                                        )?;
                                    }
                                    Some(Seed::Fill(data, None) | Seed::Folder(data)) => {
                                        ex.call_method(
                                            &o,
                                            "Заполнить",
                                            &mut [Arg::Val(data.clone())],
                                            false,
                                        )?;
                                    }
                                    _ => {}
                                }
                                o
                            }
                            Err(e) => {
                                return data::from_metadata(ex, kind.collection(Lang::Ru), name, e);
                            }
                        }
                    }
                };
                data::to_form(ex, &object)?
            }
            Some((kind, suffix @ ("RecordManager" | "RecordSet"), name)) => {
                let m = manager(ex, kind, name)?;
                let method = if suffix == "RecordSet" {
                    "СоздатьНаборЗаписей"
                } else {
                    "СоздатьМенеджерЗаписи"
                };
                let v = ex.call_method(&m, method, &mut [], true)?;
                if suffix == "RecordSet" {
                    return Ok(v);
                }
                let record_key = key.filter(|k| !matches!(k, Value::Undefined));
                let copied = match fill {
                    Some(Seed::Copy(c)) if !matches!(c, Value::Undefined) => Some(c),
                    _ => None,
                };
                if suffix == "RecordManager"
                    && kind == ObjKind::InformationRegister
                    && let Some(k) = record_key.or(copied)
                {
                    let fields = match data::record_key_fields(ex, k) {
                        Some(f) => f?,
                        None => {
                            return Err(ex.error(bsl_vm::HostError::not_implemented(
                                "Ключ",
                                "форма записи с ключом, который не ключ записи регистра сведений",
                            )));
                        }
                    };
                    for (_, ru, value, _) in fields {
                        ex.set_member(&v, &ru, value)?;
                    }
                    ex.call_method(&v, "Прочитать", &mut [], false)?;
                    if !matches!(
                        ex.call_method(&v, "Выбран", &mut [], true)?,
                        Value::Bool(true)
                    ) {
                        return Err(ex.error(bsl_vm::HostError::not_implemented(
                            "Ключ",
                            "форма записи с ключом записи, которой нет",
                        )));
                    }
                    if record_key.is_none() {
                        let fresh = ex.call_method(&m, method, &mut [], true)?;
                        for field in data::record_manager_names(ex, &v, name)? {
                            let val = ex.get_member(&v, &field)?;
                            ex.set_member(&fresh, &field, val)?;
                        }
                        return data::to_form(ex, &fresh);
                    }
                    return data::to_form_of_record(ex, &v, k);
                }
                if suffix == "RecordManager" && kind == ObjKind::InformationRegister {
                    let given = match fill {
                        Some(Seed::Fill(given, _)) => Some(given),
                        _ => None,
                    };
                    for field in record_given.iter().filter(|f| *f != PERIOD) {
                        let key = given.and_then(|g| bsl_stdlib::structure_get(g, field));
                        if let Some(value) = key {
                            ex.set_member(&v, field, value)?;
                        }
                    }
                    let from_given = record_given.iter().any(|f| f == PERIOD);
                    new_record_period(ex, &v, given, from_given)?;
                }
                data::to_form(ex, &v)?
            }
            _ if t.ends_with(":FormattedDocument") => {
                let id = ex.construct_by_name("УникальныйИдентификатор", &mut [])?;
                let id = ex.present(&id)?.to_string_lossy();
                crate::opaque::formatted_document(&t, id)
            }
            _ if t.rsplit(':').next() == Some("Chart") => crate::chart::new_chart(),
            _ => crate::opaque::value(&t),
        },
        K::DynamicList => Value::Object(items::dynamic_list(
            main_table,
            query.map_or("", |q| q.text.as_str()),
            query.is_some_and(|q| q.manual),
            query.map(|q| q.user_ids.clone()).unwrap_or_default(),
            query.and_then(|q| q.cfg.clone()),
        )),
        K::None | K::Composite => Value::Undefined,
    })
}

fn parameter_fields(
    cfg: &md_model::Configuration,
    text: &str,
    types: &[(String, TypeDesc)],
) -> Vec<(String, FieldType)> {
    let described = field_qualifiers(text);
    (types.iter())
        .filter(|(_, ty)| !ty.types.is_empty())
        .filter_map(|(name, ty)| {
            let (fixed, nonnegative) =
                (described.get(&format!("?{name}")).copied()).unwrap_or_default();
            let own = FieldType {
                ty: ty.clone(),
                fixed,
                nonnegative,
            };
            let mut field = match type_set(cfg, &own) {
                Some(set) if set.many || set.field.ty.types.is_empty() => return None,
                Some(set) => set.field,
                None => own,
            };
            if let [q] = field.ty.types.as_mut_slice()
                && let Some(only) = crate::proto::descr::only_type_of_set(cfg, q)
            {
                *q = only;
            }
            let general = |t: &String| crate::proto::descr::is_general_set(t);
            (!field.ty.types.iter().any(general)).then(|| (name.clone(), field))
        })
        .collect()
}

fn parameter_types(text: &str) -> Vec<(String, TypeDesc)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in doc.descendants().filter(|n| {
        n.tag_name().name() == "Parameter"
            && n.parent_element()
                .is_some_and(|e| e.tag_name().name() == "Parameters")
    }) {
        let Some(name) = p.attribute("name") else {
            continue;
        };
        let Some(t) = p.children().find(|c| c.tag_name().name() == "Type") else {
            continue;
        };
        let text_of = |n: &str| {
            t.descendants()
                .find(|c| c.tag_name().name() == n)
                .and_then(|c| c.text())
                .map(str::trim)
        };
        let types: Vec<String> = t
            .children()
            .filter(|c| matches!(c.tag_name().name(), "Type" | "TypeSet"))
            .filter_map(|c| c.text())
            .map(|s| s.trim().to_string())
            .collect();
        let ty = TypeDesc {
            types,
            string_len: text_of("Length").and_then(|v| v.parse().ok()),
            number: text_of("Digits")
                .and_then(|d| Some((d.parse().ok()?, text_of("FractionDigits")?.parse().ok()?))),
            date: text_of("DateFractions").map(|f| match f {
                "Date" => form_model::DateParts::Date,
                "Time" => form_model::DateParts::Time,
                _ => form_model::DateParts::DateTime,
            }),
        };
        out.push((name.to_string(), ty));
    }
    out
}

fn planner(ex: &mut Execution, settings: Option<&(String, String)>) -> Result<Value, Exception> {
    use yellowcode_core::remote::planner;
    let leaves = Rc::new(planner::VmLeaves);
    if let Some((_, text)) = settings
        && let Ok(doc) = xml_tree::parse(text)
        && let Some(s) = doc.root_element().first_element_child()
    {
        return Ok(planner::from_xml(leaves, s));
    }
    let today = match ex.call_global("ТекущаяДатаСеанса", &mut [])? {
        Value::Date(d) => d,
        _ => bsl_prim::BslDate::EMPTY,
    };
    Ok(planner::new(leaves, today))
}

fn constants_set(ex: &mut Execution, names: &[String], main: bool) -> Result<Value, Exception> {
    let m = ex.global_property("Константы")?;
    let list = Value::from(names.join(",").as_str());
    let set = ex.call_method(&m, "СоздатьНабор", &mut [Arg::Val(list)], true)?;
    if main {
        ex.call_method(&set, "Прочитать", &mut [], false)?;
    }
    let mut fields = Vec::with_capacity(names.len());
    let Value::Object(o) = &set else {
        return Ok(set);
    };
    for n in data::property_names(ex, o)? {
        let v = ex.get_member(&set, &n)?;
        fields.push((n, v));
    }
    Ok(Value::Object(data::new_struct(fields, Some(set.clone()))))
}

pub(crate) fn call_handler(
    ex: &mut Execution,
    inst: &ModuleInstanceRef,
    handler: &str,
    values: Vec<Value>,
) -> Result<Vec<Value>, Exception> {
    let Some((_, method)) = inst.module().method(handler) else {
        return Ok(values);
    };
    let n = method.params.len();
    let given = values.len().min(n);
    let missing = (method.params.iter().skip(given))
        .take_while(|p| p.default.is_none())
        .count();
    let places: Vec<Place> = (values.into_iter().take(n))
        .chain(std::iter::repeat_n(Value::Undefined, missing))
        .map(Place::temp)
        .collect();
    let mut args: Vec<Arg> = places.iter().cloned().map(Arg::Place).collect();
    ex.call(inst, handler, &mut args)?;
    Ok(places
        .iter()
        .map(|p| p.temp_value().unwrap_or_default())
        .collect())
}

fn fill_data(params: &OpenParams) -> Option<Seed> {
    let given = |name: &str| {
        params
            .params
            .iter()
            .find(|(n, _)| fold_name(n) == fold_name(name))
            .map(|(_, v)| v.clone())
            .filter(|v| !matches!(v, Value::Undefined))
    };
    if let Some(source) = given("ЗначениеКопирования") {
        return Some(Seed::Copy(source));
    }
    if matches!(given("ЭтоГруппа"), Some(Value::Bool(true))) {
        return Some(Seed::Folder(
            given("Основание")
                .or_else(|| given("ЗначенияЗаполнения"))
                .unwrap_or(Value::Undefined),
        ));
    }
    let text = given("ЗначенияЗаполнения")
        .and(given("ТекстЗаполнения"))
        .and_then(|t| match t {
            Value::String(s) => Some(s.to_string_lossy()).filter(|t| !t.is_empty()),
            _ => None,
        });
    Some(Seed::Fill(
        given("Основание")
            .or_else(|| given("ЗначенияЗаполнения"))
            .unwrap_or(Value::Undefined),
        text,
    ))
}

pub(crate) fn shown_registers(items: &[form_model::Item], attr: &str) -> Vec<String> {
    fn walk(items: &[form_model::Item], attr: &str, out: &mut Vec<String>) {
        for it in items {
            let rest = it
                .props
                .data_path
                .as_deref()
                .and_then(|p| p.strip_prefix(attr))
                .and_then(|r| r.strip_prefix('.'))
                .and_then(|r| {
                    r.strip_prefix("RegisterRecords.")
                        .or_else(|| r.strip_prefix("Движения."))
                });
            if let Some(rest) = rest {
                let name = rest.split('.').next().unwrap_or(rest).to_string();
                if !out
                    .iter()
                    .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
                {
                    out.push(name);
                }
            }
            walk(&it.children, attr, out);
        }
    }
    let mut out = Vec::new();
    walk(items, attr, &mut out);
    out
}

pub(crate) fn read_movements(
    ex: &mut Execution,
    data: &Value,
    registers: &[String],
) -> Result<(), Exception> {
    if registers.is_empty() {
        return Ok(());
    }
    let Some(object) = data::object_of(ex, data)? else {
        return Ok(());
    };
    let Ok(movements) = ex.get_member(&object, "Движения") else {
        return Ok(());
    };
    for name in registers {
        let set = ex.get_member(&movements, name)?;
        ex.call_method(&set, "Прочитать", &mut [], false)?;
    }
    Ok(())
}

fn tables_of_collections(desc: &FormDesc) -> Vec<String> {
    fn walk<'a>(items: &'a [form_model::Item], out: &mut Vec<&'a form_model::Item>) {
        for i in items {
            if i.kind == form_model::ItemKind::Table {
                out.push(i);
            }
            walk(&i.children, out);
        }
    }
    let mut tables = Vec::new();
    walk(&desc.items, &mut tables);
    tables
        .into_iter()
        .filter(|t| {
            let Some(path) = t.props.data_path.as_deref() else {
                return false;
            };
            let mut steps = path.split('.');
            let head = steps.next().unwrap_or("");
            let rest = steps.count();
            desc.attributes
                .iter()
                .find(|a| a.name == head)
                .is_some_and(|a| {
                    a.ty.types.iter().any(|t| match rest {
                        0 => t == "v8:ValueTable" || t.contains("RecordSet."),
                        1 => {
                            t.starts_with("cfg:")
                                && t.split_once('.')
                                    .is_some_and(|(k, _)| k.ends_with("Object"))
                        }
                        _ => false,
                    })
                })
        })
        .map(|t| t.name.clone())
        .collect()
}

pub fn open_on_server(
    ex: &mut Execution,
    spec: &FormSpec,
    params: &OpenParams,
) -> Result<OpenOutcome, Exception> {
    let mut attrs = Vec::with_capacity(spec.desc.attributes.len());
    let mut main_object = None;
    for a in &spec.desc.attributes {
        let mut columns: Vec<(String, Value)> = Vec::with_capacity(a.columns.len());
        for c in &a.columns {
            let d = spec
                .plain_initial(ex, &format!("{}.{}", a.name, c.name), &c.ty)
                .unwrap_or_default();
            columns.push((c.name.clone(), d));
        }
        let key = if a.main { params.key.as_ref() } else { None };
        let v = if a.ty.types.len() == 1 && a.ty.types[0] == "cfg:ConstantsSet" {
            let used = spec
                .constants
                .iter()
                .find(|c| c.0 == a.name)
                .map(|c| c.1.clone())
                .unwrap_or_default();
            constants_set(ex, &used, a.main)?
        } else if a.ty.types.len() == 1 && a.ty.types[0].ends_with(":Planner") {
            planner(ex, spec.planner_settings.iter().find(|(n, _)| *n == a.name))?
        } else if let form_model::TypeKind::Other(t) = a.ty.kind()
            && !a.main
            && let Some((kind, "RecordSet", name)) = applied(&t)
        {
            let m = manager(ex, kind, name)?;
            let set = ex.call_method(&m, "СоздатьНаборЗаписей", &mut [], true)?;
            Value::Object(crate::record_set::to_form(ex, &set, false)?)
        } else if let Some(register) = (!a.main).then(|| record_manager_of(&a.ty)).flatten() {
            empty_record(ex, register)?
        } else if spec.domain(&a.name).is_some() {
            spec.plain_initial(ex, &a.name, &a.ty)?
        } else {
            let q = spec.list_queries.iter().find(|q| q.name == a.name);
            let fill = if a.main { fill_data(params) } else { None };
            initial(
                ex,
                &a.ty,
                &columns,
                a.main_table.as_deref(),
                key,
                q,
                fill.as_ref(),
                if a.main { &spec.record_given } else { &[] },
                if a.main {
                    spec.ext_object_module.as_ref()
                } else {
                    None
                },
            )?
        };
        if !a.columns.is_empty()
            && let Value::Object(o) = &v
            && let Some(c) = o.as_any().downcast_ref::<crate::data::FormColl>()
        {
            let mut types = Vec::with_capacity(a.columns.len());
            for col in &a.columns {
                let path = format!("{}.{}", a.name, col.name);
                let Some(ty) = spec.field_type(&path) else {
                    continue;
                };
                if let Some(t) = field_description(ex, ty)? {
                    types.push((col.name.clone(), t));
                }
            }
            c.set_column_types(types);
            let of = format!("{}.", a.name);
            c.set_wide_types(
                (spec.wide_types.iter())
                    .filter_map(|(path, t)| Some((path.strip_prefix(&of)?.to_string(), t.clone())))
                    .filter(|(name, _)| !name.contains('.'))
                    .collect(),
            );
            for col in &a.columns {
                if !matches!(col.ty.kind(), form_model::TypeKind::ValueTable) {
                    continue;
                }
                let table = format!("{}.{}", a.name, col.name);
                let mut nested = Vec::new();
                for (t, name, ty) in &spec.additional_columns {
                    if *t != table {
                        continue;
                    }
                    let d =
                        initial(ex, ty, &[], None, None, None, None, &[], None).unwrap_or_default();
                    nested.push((name.clone(), d));
                }
                c.set_nested(&col.name, nested);
            }
        }
        if a.main {
            if let form_model::TypeKind::Other(t) = a.ty.kind()
                && let Some((kind, "RecordSet", reg_name)) = applied(&t)
            {
                let filter_param = params
                    .params
                    .iter()
                    .find(|(n, _)| fold_name(n) == "отбор" || fold_name(n) == "filter")
                    .map(|(_, v)| v.clone());
                let flt = match filter_param {
                    Some(f) if !matches!(f, Value::Undefined) => f,
                    _ => ex.construct_by_name("Структура", &mut [])?,
                };
                apply_record_set_filter(ex, &v, kind, reg_name, &flt)?;
                ex.call_method(&v, "Прочитать", &mut [], false)?;
            } else if key.is_some_and(|k| !matches!(k, Value::Undefined)) {
                read_movements(ex, &v, &shown_registers(&spec.desc.items, &a.name))?;
            }
            main_object = Some(v.clone());
        }
        for (table, col, ty) in &spec.additional_columns {
            let Some(section) = table
                .strip_prefix(&format!("{}.", a.name))
                .and_then(|t| (!t.contains('.')).then_some(t))
            else {
                continue;
            };
            let coll = match &v {
                Value::Object(o) => o
                    .as_any()
                    .downcast_ref::<crate::data::FormStruct>()
                    .and_then(|st| st.fields.value(section)),
                _ => None,
            };
            if let Some(Value::Object(c)) = coll
                && let Some(c) = c.as_any().downcast_ref::<crate::data::FormColl>()
            {
                let d = initial(ex, ty, &[], None, None, None, None, &[], None).unwrap_or_default();
                c.add_column(col, d);
                let described = match spec.field_type(&format!("{table}.{col}")) {
                    Some(t) => field_description(ex, t)?,
                    None => type_description(ex, ty)?,
                };
                if let Some(t) = described {
                    c.add_column_type(col, t);
                }
                let path = format!("{table}.{col}");
                if let Some((_, t)) = spec.wide_types.iter().find(|(p, _)| *p == path) {
                    c.add_wide_type(col, t.clone());
                }
            }
        }
        attrs.push((a.name.clone(), v));
    }
    let mut pfields: Vec<(String, Value)> = Vec::with_capacity(spec.parameters.len());
    for p in &spec.parameters {
        let v = match spec.parameter_types.iter().find(|(n, _)| n == p) {
            Some((_, ty)) => spec
                .plain_initial(ex, &format!("?{p}"), ty)
                .unwrap_or_default(),
            None => Value::Undefined,
        };
        pfields.push((p.clone(), v));
    }
    let main = spec.desc.attributes.iter().find(|a| a.main);
    let mut standard: Vec<(&str, Value)> = Vec::new();
    let mut key = params.key.clone();
    match main.map(|a| a.ty.kind()) {
        Some(form_model::TypeKind::Other(t)) => {
            if let Some((ObjKind::Report, "Object", name)) = applied(&t) {
                standard.extend(report_parameters(ex, name)?);
            } else if matches!(applied(&t), Some((_, "RecordSet", _))) {
                let filter = ex.construct_by_name("Структура", &mut [])?;
                standard.push(("Отбор", filter));
            } else if let Some((kind, "Object", name)) = applied(&t) {
                if kind.is_reference() {
                    let m = manager(ex, kind, name)?;
                    let empty = ex.call_method(&m, "ПустаяСсылка", &mut [], true)?;
                    if key.is_none() {
                        key = Some(empty.clone());
                    }
                    let structure = |ex: &mut Execution| ex.construct_by_name("Структура", &mut []);
                    standard.extend([
                        ("Ключ", Value::Undefined),
                        ("ЗначениеКопирования", empty),
                        ("ЗначенияЗаполнения", structure(ex)?),
                        ("Основание", Value::Undefined),
                        ("ТекстЗаполнения", Value::from("")),
                        ("РежимВыбора", Value::Bool(false)),
                        ("ДополнительныеПараметры", structure(ex)?),
                        ("ПараметрыВыбора", structure(ex)?),
                        ("НомерВерсииДляПереходаВИсториюДанных", Value::Undefined),
                    ]);
                }
            } else if let Some((kind @ ObjKind::InformationRegister, "RecordManager", name)) =
                applied(&t)
            {
                let m = manager(ex, kind, name)?;
                let empty = ex.call_method(&m, "ПустойКлюч", &mut [], true)?;
                standard.extend([
                    ("Ключ", empty.clone()),
                    ("ЗначениеКопирования", empty),
                    (
                        "ЗначенияЗаполнения",
                        ex.construct_by_name("Структура", &mut [])?,
                    ),
                ]);
            } else if t == "cfg:ConstantsSet" {
                standard.push(("Ключ", Value::Undefined));
            }
        }
        Some(form_model::TypeKind::DynamicList) => {
            let filter = ex.construct_by_name("Структура", &mut [])?;
            let additional = ex.construct_by_name("Структура", &mut [])?;
            standard.extend([
                ("РежимВыбора", Value::Bool(false)),
                ("МножественныйВыбор", Value::Undefined),
                ("ТекущаяСтрока", Value::Undefined),
                ("ВыборГруппИЭлементов", Value::Undefined),
                ("Отбор", filter),
                ("ДополнительныеПараметры", additional),
                ("ОтображениеТаблицы", Value::Undefined),
                ("РазрешитьВыборКорня", Value::Undefined),
                ("ПользовательскиеНастройки", Value::Undefined),
                ("КлючПользовательскихНастроек", Value::Undefined),
                ("ФиксированныеНастройки", Value::Undefined),
            ]);
        }
        _ => {}
    }
    standard.extend([
        ("КлючНазначенияИспользования", Value::from("")),
        ("ЗакрыватьПриВыборе", Value::Undefined),
        ("ЗакрыватьПриЗакрытииВладельца", Value::Undefined),
        (
            "ПараметрыФункциональныхОпций",
            ex.construct_by_name("Структура", &mut [])?,
        ),
        ("ТолькоПросмотр", Value::Undefined),
    ]);
    for (std_name, v) in standard {
        if !pfields
            .iter()
            .any(|(n, _)| fold_name(n) == fold_name(std_name))
        {
            pfields.push((std_name.to_string(), v));
        }
    }
    let key_param = key.map(|k| ("Ключ".to_string(), k));
    for (n, v) in params.params.iter().chain(key_param.iter()) {
        let n = COMMON_PARAMETERS
            .iter()
            .find(|(_, en)| fold_name(en) == fold_name(n))
            .map_or_else(|| n.clone(), |(ru, _)| (*ru).to_string());
        let n = &n;
        let declared = spec
            .parameter_types
            .iter()
            .find(|(p, _)| fold_name(p) == fold_name(n))
            .map(|(_, ty)| ty);
        if let Some(ty) = declared
            && matches!(ty.kind(), form_model::TypeKind::Ref(t) if t.contains("Ref."))
            && let Some(f) = pfields
                .iter_mut()
                .find(|(x, _)| fold_name(x) == fold_name(n))
        {
            if matches!(v, Value::Undefined) {
                continue;
            }
            if f.1.type_id() != v.type_id()
                && appobj::values::refs::as_ref(v).is_some()
                && appobj::values::refs::as_ref(&f.1).is_some()
            {
                continue;
            }
            if f.1.type_id() != v.type_id() {
                return Err(ex.error(bsl_vm::HostError::not_implemented(
                    "Параметры формы",
                    &format!("{n} (значение другого типа, чем объявлен)"),
                )));
            }
            f.1 = v.clone();
        } else if let Some(f) = pfields
            .iter_mut()
            .find(|(x, _)| fold_name(x) == fold_name(n))
        {
            f.1 = v.clone();
        } else {
            pfields.push((n.clone(), v.clone()));
        }
    }
    let parameters = Value::Object(data::new_struct(pfields, None));
    let lists = |name: &str| {
        spec.desc
            .attributes
            .iter()
            .any(|a| a.name == name && a.ty.kind() == form_model::TypeKind::DynamicList)
    };
    let mut extras = spec.item_extras.clone();
    for name in tables_of_collections(&spec.desc) {
        extras.entry(name).or_default().row_filter = true;
    }
    let all = items::all_items(
        &spec.desc.items,
        spec.desc.auto_command_bar.as_ref(),
        &lists,
        &extras,
    );
    let command_bar = spec
        .desc
        .auto_command_bar
        .as_ref()
        .and_then(|b| all.by_name(&b.name))
        .map(|b| Value::Object(b as bsl_vm::ObjRef));
    let top_names: Vec<&str> = spec.desc.items.iter().map(|i| i.name.as_str()).collect();
    let children = Value::Object(all.top(&top_names));
    let all_items = all.clone();
    let items = Value::Object(all);
    let described: Vec<(String, String, String, bool)> = spec
        .desc
        .commands
        .iter()
        .map(|c| {
            let action = spec
                .command_actions
                .iter()
                .find(|(n, _)| *n == c.name)
                .map(|(_, a)| a.clone())
                .unwrap_or_default();
            (
                c.name.clone(),
                c.title
                    .as_ref()
                    .and_then(|t| t.any())
                    .unwrap_or("")
                    .to_string(),
                action,
                c.modifies_saved_data,
            )
        })
        .collect();
    let commands = Value::Object(crate::commands::form_commands(
        ex,
        &described,
        &spec.command_ids,
        &spec.command_pictures,
    )?);
    let title = spec.desc.title.as_ref().and_then(|t| t.any()).unwrap_or("");
    let uuid = match &params.uuid {
        Some(u) => ex.construct_by_name(
            "УникальныйИдентификатор",
            &mut [Arg::Val(Value::from(u.as_str()))],
        )?,
        None => ex.construct_by_name("УникальныйИдентификатор", &mut [])?,
    };
    let form_name = spec.config_form.then_some(spec.name.as_str());
    let form = ServerFormObject::new(
        attrs,
        items,
        parameters,
        title,
        uuid,
        FormParts {
            name: form_name,
            command_bar,
            children,
            commands,
            size: spec.size,
            purpose: params
                .params
                .iter()
                .find(|(n, _)| {
                    crate::names::same(n, "КлючНазначенияИспользования")
                        || crate::names::same(n, "PurposeUseKey")
                })
                .and_then(|(_, v)| match v {
                    Value::String(s) => Some(s.to_string_lossy()),
                    _ => None,
                })
                .unwrap_or_default(),
            described_appearance: spec.described_appearance.clone(),
        },
    );
    let choice = params
        .params
        .iter()
        .find(|(n, _)| crate::names::same(n, "РежимВыбора") || crate::names::same(n, "ChoiceMode"));
    if let Some((_, v @ Value::Bool(true))) = choice {
        form.set_property("РежимВыбора", v.clone());
    }
    if let Some(v) = form_command_bar_location(spec.command_bar_location.as_deref()) {
        form.set_property("ПоложениеКоманднойПанели", v);
    }
    {
        let o: Rc<dyn bsl_vm::HostObject> = form.clone();
        all_items.set_form(Rc::downgrade(&o));
    }
    form.set_described_attributes(described_attributes(spec), spec.column_titles.clone());
    form.set_fill_attrs(spec.fill_attrs.clone());
    let main_kind = spec.desc.attributes.iter().find(|a| a.main).and_then(|a| {
        let ty = a.ty.types.first()?.strip_prefix("cfg:")?;
        let (kind, _) = ty.split_once("Object.")?;
        Some(appobj::model::ObjKind::from_word(kind)?.md_kind())
    });
    form.set_form_events(spec.desc.events.clone(), spec.ext_events.clone(), main_kind);
    if let Some(m) = main {
        form.set_write_spec(
            &m.name,
            spec.object_options.clone(),
            spec.record_checks.clone(),
            shown_registers(&spec.desc.items, &m.name),
            spec.document,
        );
    }
    if let Some(report) = main.and_then(|m| {
        m.ty.types
            .iter()
            .find_map(|t| t.strip_prefix("cfg:ReportObject."))
    }) {
        let purpose = form.purpose();
        let (ext, mirrored) = report_extension(
            ex,
            spec,
            main.map_or("", |m| m.name.as_str()),
            report,
            &purpose,
        )?;
        let presentation = ext.variant_presentation.clone();
        form.set_report_form(ext);
        if mirrored {
            form.set_variant_presentation(ex, presentation)
                .map_err(|e| ex.call_error(e))?;
        }
    }
    for ((name, ty, ..), value) in crate::data_settings::PROPERTIES.iter().zip(&spec.saving) {
        let value = system_enum_value(ex, ty, value)?;
        form.put_prop(name, value);
    }
    form.set_date_parts(
        spec.desc
            .attributes
            .iter()
            .filter_map(|a| match a.ty.date {
                Some(p @ (form_model::DateParts::Date | form_model::DateParts::Time)) => {
                    Some((a.name.clone(), p))
                }
                _ => None,
            })
            .collect(),
    );
    form.set_only_dates(
        spec.desc
            .attributes
            .iter()
            .filter(|a| a.ty.date.is_some() && a.ty.types.len() == 1)
            .map(|a| a.name.clone())
            .collect(),
    );
    form.set_only_numbers(
        spec.desc
            .attributes
            .iter()
            .filter(|a| a.ty.number.is_some() && a.ty.types.len() == 1)
            .map(|a| a.name.clone())
            .collect(),
    );
    form.set_plain_types(
        spec.desc
            .attributes
            .iter()
            .filter_map(|a| {
                spec.field_type(&a.name)
                    .map(|t| (a.name.clone(), t.clone()))
            })
            .filter(|(_, t)| {
                t.ty.types == ["v8:ValueListType"] || t.ty.types.iter().all(|t| plain_type(t))
            })
            .collect(),
    );
    form.set_untyped(
        spec.desc
            .attributes
            .iter()
            .filter(|a| a.ty.types.is_empty())
            .map(|a| a.name.clone())
            .collect(),
    );
    form.set_string_columns(
        spec.desc
            .attributes
            .iter()
            .filter_map(|a| {
                let cols: Vec<String> = a
                    .columns
                    .iter()
                    .filter(|c| {
                        c.ty.types.len() == 1
                            && c.ty.types[0] == "xs:string"
                            && c.ty.string_len.unwrap_or(0) == 0
                    })
                    .map(|c| c.name.clone())
                    .collect();
                (!cols.is_empty()).then(|| (a.name.clone(), cols))
            })
            .collect(),
    );
    form.set_composite_columns(
        spec.desc
            .attributes
            .iter()
            .filter_map(|a| {
                let cols: Vec<(String, Vec<String>)> = a
                    .columns
                    .iter()
                    .filter(|c| c.ty.types.len() > 1 && c.ty.types.iter().any(|t| t == "xs:string"))
                    .map(|c| (c.name.clone(), c.ty.types.clone()))
                    .collect();
                (!cols.is_empty()).then(|| (a.name.clone(), cols))
            })
            .collect(),
    );
    if spec.read_only {
        form.set_read_only_known(true);
    }
    if let Some((_, v)) = params
        .params
        .iter()
        .filter(|(_, v)| !matches!(v, Value::Undefined))
        .find(|(n, _)| crate::names::same(n, "ТолькоПросмотр") || crate::names::same(n, "ReadOnly"))
    {
        let on = crate::items::boolean_value(ex, v).map_err(|e| match e {
            bsl_vm::CallError::Exc(e) => e,
            bsl_vm::CallError::Host(h) => ex.error(h),
        })?;
        form.set_read_only(on);
    }
    if params.read_only {
        form.set_read_only(true);
    }
    let has_key = params
        .key
        .as_ref()
        .is_some_and(|k| !matches!(k, Value::Undefined));
    if spec.module.is_none() && spec.ext_modules.is_empty() {
        close_posted(&form, params, main.map(|m| m.name.as_str()));
        load_data_settings(ex, spec, &form, None)?;
        if !has_key && let Some(m) = main {
            date_new_document(ex, spec, &form, m)?;
        }
        if let Some(m) = main
            && let Some(report) =
                m.ty.types
                    .iter()
                    .find_map(|t| t.strip_prefix("cfg:ReportObject."))
        {
            report_after_create(ex, spec, &form, None, params, &m.name, report)?;
        }
        form.set_created();
        return Ok(OpenOutcome::Opened(ServerForm {
            compat: spec.compat,
            cfg: spec.cfg.clone(),
            list_columns: std::cell::RefCell::new(Vec::new()),
            nodes: Default::default(),
            form,
            instance: Default::default(),
            ext_instances: Default::default(),
            hooks: Box::new(FormHooks::of(spec)),
            fill_attrs: spec.fill_attrs.clone(),
            auto_fill_check: spec.auto_fill_check,
        }));
    }
    let inst = match &spec.module {
        Some(module) => Some(ex.instantiate(module, ModuleContext::Form(form.clone()))?),
        None => None,
    };
    let mut ext_instances = Vec::with_capacity(spec.ext_modules.len());
    for em in &spec.ext_modules {
        ext_instances.push(ex.instantiate(em, ModuleContext::Form(form.clone()))?);
    }
    let hooks = Box::new(FormHooks::of(spec));
    hooks.attach(ex, inst.as_ref(), &ext_instances)?;
    let _running = RunningGuard::enter(&form, inst.clone(), ext_instances.clone());
    let is_record_set_main = main.is_some_and(|m| {
        matches!(m.ty.kind(), form_model::TypeKind::Other(t) if matches!(applied(&t), Some((_, "RecordSet", _))))
    });
    seed_empty_states(&form, &spec.desc.items);
    let existing = is_record_set_main || has_key;
    if existing
        && (form.handler("OnReadAtServer").is_some()
            || spec
                .ext_events
                .iter()
                .any(|evs| evs.iter().any(|(e, _, _)| e == "OnReadAtServer")))
    {
        let current = match &main_object {
            Some(v) => data::from_form(ex, v)?.unwrap_or_else(|| v.clone()),
            None => Value::Undefined,
        };
        let _ = run_event_onion(
            ex,
            inst.as_ref(),
            &ext_instances,
            form.handler("OnReadAtServer").as_deref(),
            &spec.ext_events,
            "OnReadAtServer",
            vec![current],
            false,
        )?;
    }
    close_posted(&form, params, main.map(|m| m.name.as_str()));
    form.count_operations_from_here();
    let create_out = run_event_onion(
        ex,
        inst.as_ref(),
        &ext_instances,
        form.handler("OnCreateAtServer").as_deref(),
        &spec.ext_events,
        "OnCreateAtServer",
        vec![Value::Bool(false), Value::Bool(true)],
        true,
    )?;
    if matches!(create_out.first(), Some(Value::Bool(true))) {
        return Ok(OpenOutcome::Cancelled);
    }
    let standard = !matches!(create_out.get(1), Some(Value::Bool(false)));
    load_data_settings(ex, spec, &form, inst.as_ref())?;
    if !existing && let Some(m) = main {
        date_new_document(ex, spec, &form, m)?;
    }
    if standard
        && let Some(m) = main
        && let Some(report) =
            m.ty.types
                .iter()
                .find_map(|t| t.strip_prefix("cfg:ReportObject."))
    {
        report_after_create(ex, spec, &form, inst.as_ref(), params, &m.name, report)?;
    }
    form.set_created();
    drop(_running);
    Ok(OpenOutcome::Opened(ServerForm {
        compat: spec.compat,
        cfg: spec.cfg.clone(),
        list_columns: std::cell::RefCell::new(Vec::new()),
        nodes: Default::default(),
        form,
        instance: std::cell::RefCell::new(inst),
        ext_instances: std::cell::RefCell::new(ext_instances),
        hooks,
        fill_attrs: spec.fill_attrs.clone(),
        auto_fill_check: spec.auto_fill_check,
    }))
}

fn date_new_document(
    ex: &mut Execution,
    spec: &FormSpec,
    form: &ServerFormObject,
    main: &form_model::Attribute,
) -> Result<(), Exception> {
    let form_model::TypeKind::Other(t) = main.ty.kind() else {
        return Ok(());
    };
    if !matches!(applied(&t), Some((ObjKind::Document, "Object", _))) {
        return Ok(());
    }
    let Some(Value::Object(data)) = form.attribute(&main.name) else {
        return Ok(());
    };
    let Some(data) = data.as_any().downcast_ref::<crate::data::FormStruct>() else {
        return Ok(());
    };
    if !matches!(data.fields.value("Дата"), Some(Value::Date(d)) if d == bsl_prim::BslDate::EMPTY)
    {
        return Ok(());
    }
    let mut date = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
    if !spec.no_auto_time {
        date = ex.call_global("НачалоДня", &mut [Arg::Val(date)])?;
    }
    data.fields.put("Дата", date);
    Ok(())
}

fn seed_empty_states(form: &ServerFormObject, items: &[form_model::Item]) {
    let Some(all) = form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<items::ItemsObject>())
    else {
        return;
    };
    fn walk(all: &items::ItemsObject, items: &[form_model::Item]) {
        for i in items {
            if i.kind == form_model::ItemKind::SpreadSheetDocumentField
                && let (Some(it), Ok(st)) = (
                    all.by_name(&i.name),
                    crate::state_presentation::StateObject::from_client(None),
                )
            {
                it.set_state(Some(Value::Object(Rc::new(st))));
            }
            walk(all, &i.children);
            walk(all, &i.parts);
        }
    }
    walk(all, items);
}

#[allow(clippy::too_many_arguments)]
fn run_event_onion(
    ex: &mut Execution,
    base_inst: Option<&ModuleInstanceRef>,
    ext_instances: &[ModuleInstanceRef],
    base_handler: Option<&str>,
    ext_events: &[Vec<(String, String, u8)>],
    event: &str,
    mut args: Vec<Value>,
    stop_on_cancel: bool,
) -> Result<Vec<Value>, Exception> {
    let apply = |ex: &mut Execution,
                 inst: &ModuleInstanceRef,
                 handler: &str,
                 args: &mut Vec<Value>|
     -> Result<(), Exception> {
        let owner = ext_instances
            .iter()
            .rev()
            .chain(base_inst)
            .find(|i| i.module().method(handler).is_some())
            .unwrap_or(inst);
        let out = call_handler(ex, owner, handler, args.clone())?;
        for (dst, src) in args.iter_mut().zip(out) {
            *dst = src;
        }
        Ok(())
    };
    let cancelled =
        |args: &[Value]| stop_on_cancel && matches!(args.first(), Some(Value::Bool(true)));

    let found = |h: &str| {
        ext_instances
            .iter()
            .chain(base_inst)
            .any(|i| i.module().method(h).is_some())
    };
    let override_idx = ext_events.iter().enumerate().rev().find_map(|(i, evs)| {
        evs.iter()
            .any(|(e, h, ct)| e == event && *ct == 2 && found(h))
            .then_some(i)
    });
    let floor = override_idx.map(|i| i + 1).unwrap_or(0);

    for i in (floor..ext_events.len()).rev() {
        let Some(inst) = ext_instances.get(i) else {
            continue;
        };
        for (_, h, _) in ext_events[i]
            .iter()
            .filter(|(e, _, ct)| e == event && *ct == 0)
        {
            apply(ex, inst, h, &mut args)?;
            if cancelled(&args) {
                return Ok(args);
            }
        }
    }

    if let Some(oi) = override_idx {
        if let Some(inst) = ext_instances.get(oi)
            && let Some((_, h, _)) = ext_events[oi]
                .iter()
                .rev()
                .find(|(e, h, ct)| e == event && *ct == 2 && found(h))
        {
            apply(ex, inst, h, &mut args)?;
            if cancelled(&args) {
                return Ok(args);
            }
        }
    } else if let (Some(inst), Some(h)) = (base_inst, base_handler) {
        apply(ex, inst, h, &mut args)?;
        if cancelled(&args) {
            return Ok(args);
        }
    }

    for (i, evs) in ext_events.iter().enumerate().skip(floor) {
        let Some(inst) = ext_instances.get(i) else {
            continue;
        };
        for (_, h, _) in evs.iter().filter(|(e, _, ct)| e == event && *ct == 1) {
            apply(ex, inst, h, &mut args)?;
            if cancelled(&args) {
                return Ok(args);
            }
        }
    }

    Ok(args)
}

pub(crate) fn attribute_types(spec: &FormSpec, name: &str) -> Vec<String> {
    spec.desc
        .attributes
        .iter()
        .find(|a| crate::names::same(&a.name, name))
        .map(|a| a.ty.types.clone())
        .unwrap_or_default()
}

fn load_data_settings(
    ex: &mut Execution,
    spec: &FormSpec,
    form: &crate::form::ServerFormObject,
    inst: Option<&ModuleInstanceRef>,
) -> Result<(), Exception> {
    if crate::data_settings::now(form, crate::data_settings::AUTO) != "Use" {
        return Ok(());
    }
    let fields = spec.data_settings();
    let Some(settings) = crate::data_settings::stored(ex, &spec.name, &form.purpose())? else {
        return Ok(());
    };
    if let (Some(inst), Some(h)) = (inst, spec.handler("BeforeLoadDataFromSettingsAtServer")) {
        call_handler(ex, inst, h, vec![settings.clone()])?;
    }
    let types = |a: &str| attribute_types(spec, a);
    if !crate::data_settings::restore(ex, form, &types, fields, &settings)? {
        return Ok(());
    }
    if let (Some(inst), Some(h)) = (inst, spec.handler("OnLoadDataFromSettingsAtServer")) {
        call_handler(ex, inst, h, vec![settings])?;
    }
    Ok(())
}

pub enum WriteOutcome {
    Written(Value),
    NotFilled,
    Cancelled,
}

pub struct WriteEvents<'a> {
    pub events: &'a [(String, String)],
    pub command: bool,
    pub posting: PostingAsked,
    pub params: Option<Value>,
}

impl WriteEvents<'_> {
    fn handler(&self, event: &str) -> Option<&str> {
        self.events
            .iter()
            .find(|(e, _)| e == event)
            .map(|(_, h)| h.as_str())
    }
}

pub(crate) fn is_document(
    ex: &mut Execution,
    form: &crate::form::ServerFormObject,
    main: &str,
) -> Result<bool, Exception> {
    let Some(data) = form.attribute(main) else {
        return Ok(false);
    };
    if !data::is_struct(&data) || data::has_source_key(&data) {
        return Ok(false);
    }
    let object = data::object_of(ex, &data)?;
    Ok(object
        .and_then(|o| data::applied_name(ex, &o))
        .is_some_and(|n| n.starts_with("ДокументОбъект.")))
}

pub(crate) fn mode_of_write<'a>(
    ex: &mut Execution,
    form: &crate::form::ServerFormObject,
    main: &str,
    mode: &'a str,
) -> Result<&'a str, Exception> {
    if mode != "Write" || !form.document_form().reposts {
        return Ok(mode);
    }
    let Some(data) = form.attribute(main) else {
        return Ok(mode);
    };
    let posted = matches!(ex.get_member(&data, "Проведен"), Ok(Value::Bool(true)));
    let again = posted
        && match data::from_form(ex, &data)? {
            Some(object) => !posting_denied(ex, &object)?,
            None => false,
        };
    Ok(if again { "Posting" } else { mode })
}

fn auto_time(
    auto: crate::form::AutoTime,
    day: bsl_prim::BslDate,
    now: bsl_prim::BslDate,
    documents: Option<(bsl_prim::BslDate, bsl_prim::BslDate)>,
) -> Option<bsl_prim::BslDate> {
    use crate::form::AutoTime;
    let at = |date: bsl_prim::BslDate, n: i64| date.add_seconds(&bsl_prim::Number::from_i64(n));
    let today = now >= day && now < at(day, 86_400);
    let before = match auto {
        AutoTime::DontUse => return None,
        AutoTime::CurrentOrFirst | AutoTime::CurrentOrLast if today => return Some(now),
        AutoTime::First | AutoTime::CurrentOrFirst => true,
        AutoTime::Last | AutoTime::CurrentOrLast => false,
    };
    match documents {
        None if today => None,
        None => Some(at(day, 43_200)),
        Some((first, _)) if before && today && first > now => Some(now),
        Some((first, _)) if before => Some(at(first, -1).max(day)),
        Some((_, last)) => {
            let next = at(last, 1).min(at(day, 86_399));
            Some(if today { next.max(now) } else { next })
        }
    }
}

fn documents_of_day(
    ex: &mut Execution,
    object: &Value,
    kind: &str,
    day: bsl_prim::BslDate,
) -> Result<Option<(bsl_prim::BslDate, bsl_prim::BslDate)>, Exception> {
    let journals = appobj::journal::journals_of(object);
    let sources: Vec<String> = if journals.is_empty() {
        vec![format!("Документ.{kind}")]
    } else {
        (journals.iter().map(|j| format!("ЖурналДокументов.{j}"))).collect()
    };
    let mut found: Option<(bsl_prim::BslDate, bsl_prim::BslDate)> = None;
    for source in sources {
        if let Some((first, last)) = ex.privileged(|ex| dates_of_day(ex, &source, day))? {
            found = Some(found.map_or((first, last), |(a, b)| (a.min(first), b.max(last))));
        }
    }
    Ok(found)
}

fn dates_of_day(
    ex: &mut Execution,
    source: &str,
    day: bsl_prim::BslDate,
) -> Result<Option<(bsl_prim::BslDate, bsl_prim::BslDate)>, Exception> {
    let text = format!(
        "ВЫБРАТЬ МИНИМУМ(Т.Дата) КАК Первая, МАКСИМУМ(Т.Дата) КАК Последняя ИЗ {source} КАК Т \
ГДЕ Т.Дата МЕЖДУ &Начало И &Конец"
    );
    let query = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])?;
    let end = day.add_seconds(&bsl_prim::Number::from_i64(86_399));
    for (name, date) in [("Начало", day), ("Конец", end)] {
        let mut args = [Arg::Val(Value::from(name)), Arg::Val(Value::Date(date))];
        ex.call_method(&query, "УстановитьПараметр", &mut args, false)?;
    }
    let result = ex.call_method(&query, "Выполнить", &mut [], true)?;
    let rows = ex.call_method(&result, "Выбрать", &mut [], true)?;
    if !matches!(
        ex.call_method(&rows, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        return Ok(None);
    }
    Ok(
        match (
            ex.get_member(&rows, "Первая")?,
            ex.get_member(&rows, "Последняя")?,
        ) {
            (Value::Date(first), Value::Date(last)) => Some((first, last)),
            _ => None,
        },
    )
}

fn timed_by_form(
    ex: &mut Execution,
    form: &crate::form::ServerFormObject,
    object: &Value,
) -> Result<(), Exception> {
    use crate::form::AutoTime;
    let auto = form.document_form().auto_time;
    if auto == AutoTime::DontUse
        || !matches!(
            ex.call_method(object, "ЭтоНовый", &mut [], true)?,
            Value::Bool(true)
        )
    {
        return Ok(());
    }
    let Value::Date(date) = ex.get_member(object, "Дата")? else {
        return Ok(());
    };
    let now = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
    let day = ex.call_global("НачалоДня", &mut [Arg::Val(Value::Date(date))])?;
    let today = ex.call_global("НачалоДня", &mut [Arg::Val(now.clone())])?;
    let (Value::Date(now), Value::Date(day), Value::Date(today)) = (now, day, today) else {
        return Ok(());
    };
    if date == bsl_prim::BslDate::EMPTY || date != day {
        return Ok(());
    }
    let current = matches!(auto, AutoTime::CurrentOrFirst | AutoTime::CurrentOrLast);
    let documents = if current && day == today {
        None
    } else {
        let name = data::applied_name(ex, object);
        match name.as_deref().and_then(|n| n.split_once('.')) {
            Some((_, kind)) => documents_of_day(ex, object, kind, day)?,
            None => return Ok(()),
        }
    };
    if let Some(date) = auto_time(auto, day, now, documents) {
        ex.set_member(object, "Дата", Value::Date(date))?;
    }
    Ok(())
}

pub(crate) fn allows_real_time(
    ex: &mut Execution,
    object: &Value,
) -> Result<Option<bool>, Exception> {
    let md = ex.call_method(object, "Метаданные", &mut [], true)?;
    let Ok(allowed) = ex.get_member(&md, "ОперативноеПроведение") else {
        return Ok(None);
    };
    let text = ex.present(&allowed)?.to_string_lossy();
    Ok(Some(text == "Разрешить" || text == "Allow"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostingAsked {
    Form,
    Auto,
    RealTime,
    Regular,
}

pub(crate) enum PostingMode {
    RealTime,
    Regular,
    Refused(bsl_vm::HostError),
}

pub(crate) fn posting_mode(
    ex: &mut Execution,
    form: &crate::form::ServerFormObject,
    object: &Value,
    asked: PostingAsked,
) -> Result<PostingMode, Exception> {
    let own = form.document_form();
    let strict = match asked {
        PostingAsked::Regular => return Ok(PostingMode::Regular),
        PostingAsked::Form if own.regular => return Ok(PostingMode::Regular),
        PostingAsked::RealTime => true,
        PostingAsked::Form => own.real_time,
        PostingAsked::Auto => false,
    };
    if allows_real_time(ex, object)? != Some(true) {
        return Ok(if asked == PostingAsked::RealTime {
            PostingMode::Refused(bsl_vm::HostError::not_implemented(
                crate::form::FORM,
                "Записать (РежимПроведения Оперативный: вид без оперативного проведения)",
            ))
        } else {
            PostingMode::Regular
        });
    }
    let date = ex.get_member(object, "Дата")?;
    let day = ex.call_global("НачалоДня", &mut [Arg::Val(date)])?;
    let now = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
    let today = ex.call_global("НачалоДня", &mut [Arg::Val(now)])?;
    let (Value::Date(day), Value::Date(today)) = (&day, &today) else {
        return Ok(PostingMode::Regular);
    };
    let (ru, en) = match day.cmp(today) {
        std::cmp::Ordering::Equal => return Ok(PostingMode::RealTime),
        std::cmp::Ordering::Less if !strict => return Ok(PostingMode::Regular),
        std::cmp::Ordering::Less => ("меньше", "less"),
        std::cmp::Ordering::Greater => ("больше", "greater"),
    };
    Ok(PostingMode::Refused(bsl_vm::HostError::text(
        &format!(
            "Дата оперативно проводимого документа {ru} текущей.\nДокумент не может быть проведен оперативно!"
        ),
        &format!(
            "The date of the document posted in real time is {en} than the current one.\nThe document cannot be posted in real time!"
        ),
    )))
}

impl ServerForm {
    pub(crate) fn note_layout(&self, hippo: &str) {
        let mut nodes = self.nodes.borrow_mut();
        for item in hippo.split("<hlfl:item name=\"").skip(1) {
            let Some((name, rest)) = item.split_once('"') else {
                continue;
            };
            let head = rest.split('>').next().unwrap_or_default();
            let parent = rest
                .split_once("><hlfl:parent>")
                .filter(|(h, _)| *h == head)
                .and_then(|(_, p)| p.split_once('<'))
                .map(|(p, _)| p);
            let known = parent.and_then(|_| nodes.get_mut(name));
            if head.contains(" create=\"true\"") {
                nodes.insert(name.to_string(), parent.unwrap_or_default().to_string());
            } else if let Some(moved) = known {
                *moved = parent.unwrap_or_default().to_string();
            } else if head.contains(" remove=\"true\"") {
                let mut gone = vec![name.to_string()];
                while let Some(n) = gone.pop() {
                    nodes.remove(&n);
                    nodes.remove(&format!("{n}КонтекстноеМеню"));
                    gone.extend(
                        nodes
                            .iter()
                            .filter(|(_, p)| **p == n)
                            .map(|(c, _)| c.clone()),
                    );
                }
            }
        }
    }

    pub(crate) fn note_whole_layout(&self, hippo: &str) {
        self.nodes.borrow_mut().clear();
        self.note_layout(hippo);
    }

    pub(crate) fn given_parent(&self, name: &str) -> Option<String> {
        self.nodes.borrow().get(name).cloned()
    }

    pub(crate) fn given_nodes(&self) -> std::collections::HashSet<String> {
        self.nodes.borrow().keys().cloned().collect()
    }

    pub fn write(
        &self,
        ex: &mut Execution,
        main: &str,
        mode: Option<&str>,
        ev: &WriteEvents,
    ) -> Result<WriteOutcome, Exception> {
        let _running = RunningGuard::enter(&self.form, self.instance(), self.ext_instances());
        let before = self.form.set_written_by_client(true);
        let done = write_form_with(
            ex,
            &self.form,
            self.instance(),
            main,
            mode,
            ev,
            &self.fill_attrs,
            self.auto_fill_check,
            true,
        );
        self.form.set_written_by_client(before);
        done
    }

    pub(crate) fn compose_fill_check(
        &self,
        ex: &mut Execution,
        report: &Value,
    ) -> Result<bool, Exception> {
        let passed = if self.auto_fill_check {
            let _running = RunningGuard::enter(&self.form, self.instance(), self.ext_instances());
            self.form.check_filling(ex).map_err(|e| ex.call_error(e))?
        } else {
            ex.call_method(report, "ПроверитьЗаполнение", &mut [], true)?
        };
        Ok(!matches!(passed, Value::Bool(false)))
    }

    pub(crate) fn instance(&self) -> Option<ModuleInstanceRef> {
        self.instance.borrow().clone()
    }

    fn ext_instances(&self) -> Vec<ModuleInstanceRef> {
        self.ext_instances.borrow().clone()
    }

    pub(crate) fn renew(&self, ex: &mut Execution) -> Result<(), Exception> {
        let context = || ModuleContext::Form(self.form.clone());
        let base = match self.instance() {
            Some(old) => Some(ex.instantiate(old.module(), context())?),
            None => None,
        };
        let mut ext = Vec::new();
        for old in self.ext_instances() {
            ext.push(ex.instantiate(old.module(), context())?);
        }
        self.hooks.attach(ex, base.as_ref(), &ext)?;
        *self.instance.borrow_mut() = base;
        *self.ext_instances.borrow_mut() = ext;
        Ok(())
    }

    pub(crate) fn by_val(&self, method: &str) -> Option<Vec<bool>> {
        let of = |inst: &ModuleInstanceRef| {
            inst.module()
                .method(method)
                .map(|(_, m)| m.params.iter().map(|p| p.by_val).collect())
        };
        self.ext_instances()
            .iter()
            .rev()
            .find_map(of)
            .or_else(|| self.instance().as_ref().and_then(of))
    }

    pub(crate) fn default_argument(&self, method: &str, k: usize) -> Value {
        use bsl_compiler::ir::Const;
        let of = |inst: &ModuleInstanceRef| {
            let module = inst.module();
            let (_, m) = module.method(method)?;
            let default = m.params.get(k).and_then(|p| p.default);
            Some(match default.and_then(|i| module.consts.get(i as usize)) {
                None | Some(Const::Undefined) => Value::Undefined,
                Some(Const::Null) => Value::Null,
                Some(Const::Bool(b)) => Value::Bool(*b),
                Some(Const::Date(d)) => Value::Date(*d),
                Some(Const::Number(n)) => Value::Number(n.clone()),
                Some(Const::String(units)) => Value::String(bsl_vm::Str::from_vec(units.to_vec())),
            })
        };
        self.ext_instances()
            .iter()
            .rev()
            .find_map(of)
            .or_else(|| self.instance().as_ref().and_then(of))
            .unwrap_or_default()
    }

    pub(crate) fn present_handler(&self, event: &str) -> Option<String> {
        self.form.handler(event).filter(|h| {
            self.ext_instances()
                .iter()
                .chain(&self.instance())
                .any(|i| i.module().method(h).is_some())
        })
    }

    pub(crate) fn fire(
        &self,
        ex: &mut Execution,
        event: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, Exception> {
        let Some(handler) = self.form.handler(event) else {
            return Ok(values);
        };
        let (base, ext) = (self.instance(), self.ext_instances());
        let mut instances = ext.iter().rev().chain(&base);
        let Some(inst) = instances.find(|i| i.module().method(&handler).is_some()) else {
            return Ok(values);
        };
        let _guard = RunningGuard::enter(&self.form, base.clone(), ext.clone());
        call_handler(ex, inst, &handler, values)
    }

    pub fn call(
        &self,
        ex: &mut Execution,
        method: &str,
        args: &mut [Arg],
    ) -> Result<Value, Exception> {
        for ext_inst in self.ext_instances().iter().rev() {
            if ext_inst.module().method(method).is_some() {
                let _guard = RunningGuard::enter(&self.form, self.instance(), self.ext_instances());
                return ex.call(ext_inst, method, args);
            }
        }
        match self.instance() {
            Some(inst) => {
                let _guard =
                    RunningGuard::enter(&self.form, Some(inst.clone()), self.ext_instances());
                ex.call(&inst, method, args)
            }
            None => ex.call_global(method, args),
        }
    }
}

struct RunningGuard<'a> {
    form: &'a ServerFormObject,
    prev_base: Option<ModuleInstanceRef>,
    prev_ext: Vec<ModuleInstanceRef>,
}

impl<'a> RunningGuard<'a> {
    fn enter(
        form: &'a ServerFormObject,
        base: Option<ModuleInstanceRef>,
        ext: Vec<ModuleInstanceRef>,
    ) -> Self {
        let prev_base = form.set_running(base);
        let prev_ext = form.set_running_ext(ext);
        Self {
            form,
            prev_base,
            prev_ext,
        }
    }
}

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.form.set_running(self.prev_base.take());
        self.form
            .set_running_ext(std::mem::take(&mut self.prev_ext));
    }
}

const PERIOD: &str = "Период";

fn record_given(cfg: &md_model::Configuration, desc: &FormDesc) -> Vec<String> {
    let register = desc.attributes.iter().find(|a| a.main).and_then(|a| {
        (a.ty.types.iter()).find_map(|t| t.strip_prefix("cfg:InformationRegisterRecordManager."))
    });
    let object = register.and_then(|r| {
        (cfg.objects.iter()).find(|o| o.kind == MdKind::InformationRegister && o.name == r)
    });
    let Some(object) = object else {
        return Vec::new();
    };
    let given = |props: &[md_model::Prop]| {
        let flag = props.iter().find(|p| p.name == "FillFromFillingValue");
        match flag.map(|p| &p.value) {
            Some(md_model::Value::Bool(b)) => *b,
            Some(md_model::Value::Text(t)) => t == "true",
            _ => false,
        }
    };
    let period = object.standard_attributes().iter();
    let period = period.filter(|a| a.name == "Period" && given(&a.props));
    let fields = object.children.iter().filter(|c| given(&c.props));
    (period.map(|_| PERIOD.to_string()))
        .chain(fields.map(|c| c.name.clone()))
        .collect()
}

pub(crate) type SectionTitles = (String, Vec<(String, String)>);

fn section_titles(
    cfg: &md_model::Configuration,
    desc: &FormDesc,
) -> Vec<(String, Vec<SectionTitles>)> {
    let title = |c: &md_model::Child| {
        c.synonym
            .0
            .iter()
            .find(|(l, _)| l == "ru")
            .map(|(_, t)| t.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| crate::proto::title_of_name(&c.name))
    };
    desc.attributes
        .iter()
        .filter_map(|a| {
            let [t] = a.ty.types.as_slice() else {
                return None;
            };
            let (kind, "Object", name) = applied(t)? else {
                return None;
            };
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind.md_kind() && o.name == name)?;
            let sections = o
                .children
                .iter()
                .filter(|c| c.tag == md_model::ChildTag::TabularSection)
                .map(|s| {
                    let columns = s
                        .children
                        .iter()
                        .filter(|c| c.tag == md_model::ChildTag::Attribute)
                        .map(|c| (c.name.clone(), title(c)))
                        .collect();
                    (s.name.clone(), columns)
                })
                .collect();
            Some((a.name.clone(), sections))
        })
        .collect()
}

fn record_checks(cfg: &md_model::Configuration, desc: &FormDesc) -> Vec<(String, String)> {
    let Some(o) = desc
        .attributes
        .iter()
        .find(|a| a.main)
        .and_then(|a| {
            a.ty.types.iter().find_map(|t| {
                t.strip_prefix("cfg:InformationRegisterRecordManager.")
                    .or_else(|| t.strip_prefix("cfg:InformationRegisterRecordSet."))
            })
        })
        .and_then(|r| {
            cfg.objects
                .iter()
                .find(|o| o.kind == MdKind::InformationRegister && o.name == r)
        })
    else {
        return Vec::new();
    };
    o.children
        .iter()
        .filter(|c| {
            matches!(
                c.tag,
                md_model::ChildTag::Dimension | md_model::ChildTag::Resource | md_model::ChildTag::Attribute
            ) && matches!(c.prop("FillChecking"), Some(md_model::Value::Text(t)) if t == "ShowError")
        })
        .map(|c| {
            let shown = c
                .synonym
                .0
                .iter()
                .find(|(l, _)| l == "ru")
                .or_else(|| c.synonym.0.first())
                .map(|(_, t)| t.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| c.name.clone());
            (c.name.clone(), shown)
        })
        .collect()
}

pub(crate) fn record_key_of(
    ex: &mut Execution,
    object: &Value,
    register: &str,
) -> Result<Value, Exception> {
    let key_fields = ex.construct_by_name("Структура", &mut [])?;
    if let Ok(p) = ex.get_member(object, "Период") {
        ex.call_method(
            &key_fields,
            "Вставить",
            &mut [Arg::Val(Value::from("Период")), Arg::Val(p)],
            false,
        )?;
    }
    let md = ex.global_property("Метаданные")?;
    let coll = ex.get_member(&md, "РегистрыСведений")?;
    let reg = ex.get_member(&coll, register)?;
    let rows = ex.get_member(&reg, "Измерения")?;
    let n = match ex.call_method(&rows, "Количество", &mut [], true)? {
        Value::Number(n) => n.to_string().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    for k in 0..n {
        let r = ex.call_method(&rows, "Получить", &mut [Arg::Val(Value::from(k))], true)?;
        let dim = ex.get_member(&r, "Имя")?;
        let dim = ex.present(&dim)?.to_string_lossy();
        let v = ex.get_member(object, &dim)?;
        ex.call_method(
            &key_fields,
            "Вставить",
            &mut [Arg::Val(Value::from(dim.as_str())), Arg::Val(v)],
            false,
        )?;
    }
    let regs = ex.global_property("РегистрыСведений")?;
    let manager = ex.get_member(&regs, register)?;
    ex.call_method(
        &manager,
        "СоздатьКлючЗаписи",
        &mut [Arg::Val(key_fields)],
        true,
    )
}

fn record_manager_filled(
    ex: &mut Execution,
    object: &Value,
    checks: &[(String, String)],
) -> Result<Option<bool>, Exception> {
    let Some(register) = data::applied_name(ex, object).and_then(|n| {
        n.strip_prefix("РегистрСведенийМенеджерЗаписи.")
            .map(str::to_string)
    }) else {
        return Ok(None);
    };
    let mut ok = true;
    for (name, shown) in checks {
        let v = ex.get_member(object, name)?;
        if matches!(
            ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(v)])?,
            Value::Bool(true)
        ) {
            continue;
        }
        ok = false;
        let key = record_key_of(ex, object, &register)?;
        let text = appobj::errors::render(
            appobj::errors::keys::VALUE_NOT_FILLED,
            &[shown.as_str()],
            ex.lang(),
        );
        let m = ex.construct_by_name("СообщениеПользователю", &mut [])?;
        ex.set_member(&m, "Текст", Value::from(text.as_str()))?;
        ex.set_member(&m, "Поле", Value::from(name.as_str()))?;
        ex.set_member(&m, "КлючДанных", key)?;
        ex.call_method(&m, "Сообщить", &mut [], false)?;
    }
    Ok(Some(ok))
}

fn posting_denied(ex: &mut Execution, object: &Value) -> Result<bool, Exception> {
    let md = ex.call_method(object, "Метаданные", &mut [], true)?;
    let posting = ex.get_member(&md, "Проведение")?;
    let text = ex.present(&posting)?.to_string_lossy();
    Ok(text == "Запретить" || text == "Deny")
}

pub(crate) fn apply_record_set_filter(
    ex: &mut Execution,
    rs: &Value,
    kind: ObjKind,
    reg_name: &str,
    flt: &Value,
) -> Result<(), Exception> {
    let mut ok = if kind == ObjKind::InformationRegister {
        let md = ex.global_property("Метаданные")?;
        let coll = ex.get_member(&md, "РегистрыСведений")?;
        let reg = ex.get_member(&coll, reg_name)?;
        let mode = ex.get_member(&reg, "РежимЗаписи")?;
        let text = ex.present(&mode)?.to_string_lossy();
        text == "Независимый" || text == "Independent"
    } else {
        false
    };
    let rs_filter = ex.get_member(rs, "Отбор")?;
    if let Value::Object(o) = flt {
        let n = o.iter_len(ex).unwrap_or(0);
        for i in 0..n {
            let kv = o.iter_get(ex, i).map_err(|e| ex.call_error(e))?;
            let key = match ex.get_member(&kv, "Ключ")? {
                Value::String(s) => s.to_string_lossy(),
                _ => continue,
            };
            let val = ex.get_member(&kv, "Значение")?;
            let Ok(item) = ex.get_member(&rs_filter, &key) else {
                continue;
            };
            ex.call_method(&item, "Установить", &mut [Arg::Val(val)], false)?;
            let folded = fold_name(&key);
            if folded == "регистратор" || folded == "recorder" {
                ok = true;
            }
        }
    }
    if !ok {
        return Err(ex.error(bsl_vm::HostError::text(
            "Неправильное условие отбора",
            "Wrong select condition",
        )));
    }
    Ok(())
}

fn all_off_object(ex: &mut Execution, form: &ServerFormObject) -> Result<bool, Exception> {
    let options = form.object_options();
    Ok(crate::proto::fo::all_off(ex, &options, &form.fo_params()))
}

pub(crate) fn write_form(
    ex: &mut Execution,
    form: &ServerFormObject,
    inst: Option<ModuleInstanceRef>,
    main: &str,
    mode: Option<&str>,
    ev: &WriteEvents,
) -> Result<WriteOutcome, Exception> {
    let fill_attrs = form.fill_attrs();
    write_form_with(ex, form, inst, main, mode, ev, &fill_attrs, true, false)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_check_form(
    ex: &mut Execution,
    form: &ServerFormObject,
    inst: Option<&ModuleInstanceRef>,
    ext_insts: &[ModuleInstanceRef],
    main: Option<&str>,
    events: &[(String, String)],
    ext_events: &[Vec<(String, String, u8)>],
    fill_attrs: &[FormFillAttr],
) -> Result<bool, Exception> {
    let main_obj = if let Some(main_name) = main {
        if let Some(data) = form.attribute(main_name) {
            if data::applied_name(ex, &data).is_some_and(|n| n.contains("НаборЗаписей."))
            {
                Some(data)
            } else {
                data::from_form(ex, &data)?
            }
        } else {
            None
        }
    } else {
        None
    };
    let ev = WriteEvents {
        events,
        command: false,
        posting: PostingAsked::Form,
        params: None,
    };
    check_form_filling(
        ex,
        form,
        inst,
        ext_insts,
        main,
        main_obj.as_ref(),
        &ev,
        ext_events,
        fill_attrs,
    )
}

#[allow(clippy::too_many_arguments)]
fn check_form_filling(
    ex: &mut Execution,
    form: &ServerFormObject,
    inst: Option<&ModuleInstanceRef>,
    ext_insts: &[ModuleInstanceRef],
    main: Option<&str>,
    main_obj: Option<&Value>,
    ev: &WriteEvents,
    ext_events: &[Vec<(String, String, u8)>],
    fill_attrs: &[FormFillAttr],
) -> Result<bool, Exception> {
    let mut filled = true;
    let checked_arr = ex.construct_by_name("Массив", &mut [])?;
    if fill_attrs.is_empty() {
        if let (Some(main_name), Some(_)) = (main, main_obj) {
            ex.call_method(
                &checked_arr,
                "Добавить",
                &mut [Arg::Val(Value::from(main_name))],
                false,
            )?;
        }
    } else {
        for a in fill_attrs {
            if form.attribute(&a.name).is_none() {
                continue;
            }
            if (a.is_main && main_obj.is_some()) || a.fill_check {
                ex.call_method(
                    &checked_arr,
                    "Добавить",
                    &mut [Arg::Val(Value::from(a.name.as_str()))],
                    false,
                )?;
            } else {
                for (cn, _, col_fc) in &a.columns {
                    if *col_fc {
                        let path = format!("{}.{cn}", a.name);
                        ex.call_method(
                            &checked_arr,
                            "Добавить",
                            &mut [Arg::Val(Value::from(path.as_str()))],
                            false,
                        )?;
                    }
                }
            }
        }
    }
    let has_ext_handler = ext_events.iter().any(|evs| {
        evs.iter()
            .any(|(e, _, _)| e == "FillCheckProcessingAtServer")
    });
    let base_handler = ev.handler("FillCheckProcessingAtServer");
    let checked_arr = if base_handler.is_some() || has_ext_handler {
        let out = run_event_onion(
            ex,
            inst,
            ext_insts,
            base_handler,
            ext_events,
            "FillCheckProcessingAtServer",
            vec![Value::Bool(false), checked_arr.clone()],
            false,
        )?;
        if matches!(out.first(), Some(Value::Bool(true))) {
            filled = false;
        }
        out.get(1).cloned().unwrap_or(checked_arr)
    } else {
        checked_arr
    };
    let mut set: Vec<String> = Vec::new();
    let count = match ex.call_method(&checked_arr, "Количество", &mut [], true) {
        Ok(Value::Number(n)) => n.trunc_to_i64_saturating(),
        _ => 0,
    };
    for i in 0..count {
        if let Value::String(s) = ex.call_method(
            &checked_arr,
            "Получить",
            &mut [Arg::Val(Value::from(i))],
            true,
        )? {
            set.push(fold_name(&s.to_string_lossy()));
        }
    }
    let in_set = |name: &str| {
        let f = fold_name(name);
        set.iter().any(|s| s == &f)
    };
    let main_in_set = |name: &str| {
        if in_set(name) {
            return true;
        }
        match fold_name(name).as_str() {
            "объект" => in_set("Object"),
            "object" => in_set("Объект"),
            "отчет" => in_set("Report"),
            "report" => in_set("Отчет"),
            "обработка" => in_set("DataProcessor"),
            "dataprocessor" => in_set("Обработка"),
            "запись" => in_set("Record"),
            "record" => in_set("Запись"),
            "набор" => in_set("RecordSet"),
            "recordset" => in_set("Набор"),
            _ => false,
        }
    };
    let check_main = |ex: &mut Execution, object: &Value| -> Result<Option<bool>, Exception> {
        if let Some(ok) = record_manager_filled(ex, object, &form.record_checks())? {
            return Ok(Some(ok));
        }
        if let Some(ok) = record_set_filled(ex, object, &form.record_checks())? {
            return Ok(Some(ok));
        }
        let has_iface = data::applied_name(ex, object).is_some()
            || object.type_id() == crate::names::type_id("НаборКонстант");
        if !has_iface {
            return Ok(None);
        }
        Ok(Some(matches!(
            ex.call_method(object, "ПроверитьЗаполнение", &mut [], true)?,
            Value::Bool(true)
        )))
    };
    let report_form_field =
        |ex: &mut Execution, field_path: &str, title: &str| -> Result<(), Exception> {
            let text = match ex.lang() {
                Lang::En => format!("\"{title}\" is a required field."),
                Lang::Ru => format!("Поле \"{title}\" не заполнено."),
            };
            let m = ex.construct_by_name("СообщениеПользователю", &mut [])?;
            ex.set_member(&m, "Текст", Value::from(text.as_str()))?;
            ex.set_member(&m, "Поле", Value::from(field_path))?;
            ex.call_method(&m, "Сообщить", &mut [], false)?;
            Ok(())
        };
    let added: Vec<(String, String)> = form
        .attribute_changes()
        .added
        .iter()
        .map(|a| {
            let title = if a.title.is_empty() {
                a.name.clone()
            } else {
                a.title.clone()
            };
            (a.name.clone(), title)
        })
        .collect();
    if fill_attrs.is_empty() {
        if let (Some(main_name), Some(object)) = (main, main_obj)
            && main_in_set(main_name)
        {
            match check_main(ex, object)? {
                Some(false) => filled = false,
                Some(true) => {}
                None => {
                    let val = form.attribute(main_name).unwrap_or_default();
                    if !matches!(
                        ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(val)])?,
                        Value::Bool(true)
                    ) {
                        report_form_field(ex, main_name, main_name)?;
                        filled = false;
                    }
                }
            }
        }
        for (name, title) in &added {
            if in_set(name) {
                let val = form.attribute(name).unwrap_or_default();
                if !matches!(
                    ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(val)])?,
                    Value::Bool(true)
                ) {
                    report_form_field(ex, name, title)?;
                    filled = false;
                }
            }
        }
        return Ok(filled);
    }
    for a in fill_attrs {
        if form.attribute(&a.name).is_none() {
            continue;
        }
        if a.is_main {
            if main_in_set(&a.name) {
                if let Some(object) = main_obj
                    && let Some(ok) = check_main(ex, object)?
                {
                    if !ok {
                        filled = false;
                    }
                    continue;
                }
                let val = form.attribute(&a.name).unwrap_or_default();
                if !matches!(
                    ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(val)])?,
                    Value::Bool(true)
                ) {
                    report_form_field(ex, &a.name, &a.title)?;
                    filled = false;
                }
            }
            continue;
        }
        if in_set(&a.name) {
            let val = form.attribute(&a.name).unwrap_or_default();
            if !matches!(
                ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(val)])?,
                Value::Bool(true)
            ) {
                report_form_field(ex, &a.name, &a.title)?;
                filled = false;
            }
        }
        if !a.columns.is_empty()
            && let Some(Value::Object(o)) = form.attribute(&a.name)
            && let Some(coll) = o.as_any().downcast_ref::<data::FormColl>()
        {
            let active_cols: Vec<(&str, &str)> = a
                .columns
                .iter()
                .filter(|(cn, _, _)| in_set(&format!("{}.{cn}", a.name)))
                .map(|(cn, ct, _)| (cn.as_str(), ct.as_str()))
                .collect();
            if !active_cols.is_empty() {
                for (row_idx, row) in coll.rows().iter().enumerate() {
                    for &(cn, ctitle) in &active_cols {
                        let v = row.value(cn).unwrap_or_default();
                        if !matches!(
                            ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(v)])?,
                            Value::Bool(true)
                        ) {
                            let cell_path = format!("{}[{row_idx}].{cn}", a.name);
                            report_form_field(ex, &cell_path, ctitle)?;
                            filled = false;
                        }
                    }
                }
            }
        }
    }
    for (name, title) in &added {
        if in_set(name) {
            let val = form.attribute(name).unwrap_or_default();
            if !matches!(
                ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(val)])?,
                Value::Bool(true)
            ) {
                report_form_field(ex, name, title)?;
                filled = false;
            }
        }
    }
    Ok(filled)
}

fn record_set_filled(
    ex: &mut Execution,
    object: &Value,
    checks: &[(String, String)],
) -> Result<Option<bool>, Exception> {
    let Some(name) = data::applied_name(ex, object) else {
        return Ok(None);
    };
    if !name.starts_with("РегистрСведенийНаборЗаписей.") {
        return Ok(None);
    }
    let count = match ex.call_method(object, "Количество", &mut [], true)? {
        Value::Number(n) => n.trunc_to_i64_saturating(),
        _ => 0,
    };
    let mut ok = true;
    for i in 0..count {
        let rec = ex.index_get(object, &Value::from(i))?;
        for (field, shown) in checks {
            let v = ex.get_member(&rec, field)?;
            if matches!(
                ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(v)])?,
                Value::Bool(true)
            ) {
                continue;
            }
            ok = false;
            let text = appobj::errors::render(
                appobj::errors::keys::RECORD_VALUE_NOT_FILLED,
                &[shown.as_str(), &(i + 1).to_string()],
                ex.lang(),
            );
            let m = ex.construct_by_name("СообщениеПользователю", &mut [])?;
            ex.set_member(&m, "Текст", Value::from(text.as_str()))?;
            ex.set_member(&m, "Поле", Value::from(format!("[{i}].{field}").as_str()))?;
            ex.call_method(&m, "Сообщить", &mut [], false)?;
        }
    }
    Ok(Some(ok))
}

fn refuse_extension_handlers(
    ex: &mut Execution,
    form: &ServerFormObject,
    events: &[&str],
) -> Result<(), Exception> {
    let Some((event, handler)) = form.extension_handler(events) else {
        return Ok(());
    };
    Err(ex.error(bsl_vm::HostError::not_implemented(
        crate::form::FORM,
        &format!("Записать: обработчик расширения {handler} события {event}"),
    )))
}

pub(crate) const WRITE_MODE: (&str, &str) = ("РежимЗаписи", "WriteMode");
pub(crate) const POSTING_MODE: (&str, &str) = ("РежимПроведения", "PostingMode");

pub(crate) fn write_parameter(
    params: &Value,
    names: (&'static str, &'static str),
) -> (Option<Value>, &'static str) {
    let fields = bsl_stdlib::structure_fields(params).unwrap_or_default();
    [names.1, names.0]
        .into_iter()
        .find_map(|name| {
            let (_, v) = (fields.iter()).find(|(k, _)| fold_name(k) == fold_name(name))?;
            Some((Some(v.clone()), name))
        })
        .unwrap_or((None, names.0))
}

#[doc(hidden)]
pub fn refuse_route_step(
    ex: &mut Execution,
    object: Option<&str>,
    params: &Value,
) -> Result<(), Exception> {
    let (names, what) = match object {
        Some(n) if n.starts_with("БизнесПроцессОбъект.") => {
            (("Старт", "Start"), "старт бизнес-процесса")
        }
        Some(n) if n.starts_with("ЗадачаОбъект.") => {
            (("ВыполнитьЗадачу", "ExecuteTask"), "выполнение задачи")
        }
        _ => return Ok(()),
    };
    let (Some(v), key) = write_parameter(params, names) else {
        return Ok(());
    };
    match ex.call_global("Булево", &mut [Arg::Val(v)]) {
        Ok(Value::Bool(false)) => Ok(()),
        _ => Err(ex.error(bsl_vm::HostError::not_implemented(
            crate::form::FORM,
            &format!("{what} не поддерживается, объект не записан; параметр записи {key}"),
        ))),
    }
}

struct WriteObject(Value);

impl Drop for WriteObject {
    fn drop(&mut self) {
        let object = std::mem::take(&mut self.0);
        bsl_vm::with_drop_form(bsl_vm::DropForm::Observed, || drop(object));
    }
}

#[allow(clippy::too_many_arguments)]
fn write_form_with(
    ex: &mut Execution,
    form: &ServerFormObject,
    inst: Option<ModuleInstanceRef>,
    main: &str,
    mode: Option<&str>,
    ev: &WriteEvents,
    fill_attrs: &[FormFillAttr],
    auto_fill_check: bool,
    by_client: bool,
) -> Result<WriteOutcome, Exception> {
    let depth = appobj::transaction_depth(ex);
    let done = write_form_from(
        ex,
        form,
        inst,
        main,
        mode,
        ev,
        fill_attrs,
        auto_fill_check,
        by_client,
        depth,
    );
    if !matches!(done, Ok(WriteOutcome::Written(_))) {
        appobj::end_left_open(ex, depth);
    }
    done
}

#[allow(clippy::too_many_arguments)]
fn write_form_from(
    ex: &mut Execution,
    form: &ServerFormObject,
    inst: Option<ModuleInstanceRef>,
    main: &str,
    mode: Option<&str>,
    ev: &WriteEvents,
    fill_attrs: &[FormFillAttr],
    auto_fill_check: bool,
    by_client: bool,
    depth: u32,
) -> Result<WriteOutcome, Exception> {
    refuse_extension_handlers(
        ex,
        form,
        &[
            "BeforeWriteAtServer",
            "OnWriteAtServer",
            "AfterWriteAtServer",
        ],
    )?;
    let data = form.attribute(main).unwrap_or_default();
    let is_record_set = data::applied_name(ex, &data).is_some_and(|n| n.contains("НаборЗаписей."));
    let new_record = data::is_new_record(&data);
    let new_object = ex
        .get_member(&data, "Ссылка")
        .ok()
        .and_then(|r| appobj::values::refs::as_ref(&r).map(|r| r.is_empty()))
        .unwrap_or(false);
    let is_record = data::has_source_key(&data);
    let object = if is_record_set {
        data.clone()
    } else {
        let obj = data::from_form(ex, &data)?.unwrap_or_default();
        data::taken_whole(ex, &data)?;
        if new_record
            && let Some(reg) = data::applied_name(ex, &obj).and_then(|n| {
                n.strip_prefix("РегистрСведенийМенеджерЗаписи.")
                    .map(str::to_string)
            })
        {
            let regs = ex.global_property("РегистрыСведений")?;
            let mgr = ex.get_member(&regs, &reg)?;
            let fresh = ex.call_method(&mgr, "СоздатьМенеджерЗаписи", &mut [], true)?;
            let shown: Vec<String> = match &data {
                Value::Object(o) => (data::property_names(ex, o)?.iter())
                    .map(|n| bsl_prim::fold_name(n))
                    .collect(),
                _ => Vec::new(),
            };
            for field in data::record_manager_names(ex, &fresh, &reg)? {
                if shown.contains(&bsl_prim::fold_name(&field)) {
                    let v = ex.get_member(&data, &field)?;
                    ex.set_member(&fresh, &field, v)?;
                } else {
                    eprintln!(
                        "yellowcode: {reg}.{field}: the data of the form lacks the field, the record is written with its \
                         fill value"
                    );
                }
            }
            fresh
        } else {
            obj
        }
    };
    let own = match appobj::objects::own_for_write(ex, &object) {
        Ok(own) => WriteObject(own.unwrap_or(object)),
        Err(bsl_vm::CallError::Exc(e)) => return Err(e),
        Err(bsl_vm::CallError::Host(h)) => return Err(ex.error(h)),
    };
    let object = &own.0;
    let kind = (new_object, is_record_set, is_record);
    if let Some(refused) =
        crate::interactive_rights::of_form_write(ex, form, object, kind, mode, ev.posting)?
    {
        return Err(ex.error(refused.error()));
    }
    if mode == Some("Posting") {
        appobj::objects::fresh_movements(object);
    }
    let real_time = mode == Some("Posting")
        && match posting_mode(ex, form, object, ev.posting)? {
            PostingMode::RealTime => true,
            PostingMode::Regular => false,
            PostingMode::Refused(e) => return Err(ex.error(e)),
        };
    if mode.is_some() && !real_time {
        timed_by_form(ex, form, object)?;
    }
    let mut checked = auto_fill_check
        && (mode.is_none_or(|m| m == "Posting")
            || (mode == Some("Write") && posting_denied(ex, object)?));
    if checked && all_off_object(ex, form)? {
        if !ev.command {
            return Err(ex.error(bsl_vm::HostError::not_implemented(
                crate::form::FORM,
                "Записать (объект под выключенной функциональной опцией)",
            )));
        }
        if ev.handler("FillCheckProcessingAtServer").is_some() || mode.is_some() {
            return Err(ex.error(bsl_vm::HostError::not_implemented(
                crate::form::FORM,
                "проверка заполнения при записи объекта под выключенной функциональной опцией",
            )));
        }
        checked = false;
    }
    if checked {
        refuse_extension_handlers(ex, form, &["FillCheckProcessingAtServer"])?;
    }
    if checked
        && !check_form_filling(
            ex,
            form,
            inst.as_ref(),
            &[],
            Some(main),
            Some(object),
            ev,
            &[],
            fill_attrs,
        )?
    {
        return Ok(WriteOutcome::NotFilled);
    }
    let params = match &ev.params {
        Some(given) => given.clone(),
        None => ex.construct_by_name("Структура", &mut [])?,
    };
    let doc_mode = match mode {
        Some(m) => {
            let name = match m {
                "Posting" => "Проведение",
                "UndoPosting" => "ОтменаПроведения",
                _ => "Запись",
            };
            let v = bsl_stdlib::api::system_enum_value("РежимЗаписиДокумента", name).ok_or_else(
                || {
                    ex.error(bsl_vm::HostError::text(
                        "Нет значения РежимЗаписиДокумента",
                        "no value of DocumentWriteMode",
                    ))
                },
            )?;
            ex.call_method(
                &params,
                "Вставить",
                &mut [
                    Arg::Val(Value::from(write_parameter(&params, WRITE_MODE).1)),
                    Arg::Val(v.clone()),
                ],
                false,
            )?;
            let posting = if m == "Posting" {
                let name = if real_time {
                    "Оперативный"
                } else {
                    "Неоперативный"
                };
                let p = bsl_stdlib::api::system_enum_value("РежимПроведенияДокумента", name)
                    .ok_or_else(|| {
                        ex.error(bsl_vm::HostError::text(
                            "Нет значения РежимПроведенияДокумента",
                            "no value of DocumentPostingMode",
                        ))
                    })?;
                ex.call_method(
                    &params,
                    "Вставить",
                    &mut [
                        Arg::Val(Value::from(write_parameter(&params, POSTING_MODE).1)),
                        Arg::Val(p.clone()),
                    ],
                    false,
                )?;
                real_time.then_some(p)
            } else {
                None
            };
            Some((v, posting))
        }
        None => None,
    };
    if let (Some(inst), Some(h)) = (&inst, ev.handler("BeforeWriteAtServer")) {
        let out = call_handler(
            ex,
            inst,
            h,
            vec![Value::Bool(false), object.clone(), params.clone()],
        )?;
        if matches!(out.first(), Some(Value::Bool(true))) {
            return Ok(WriteOutcome::Cancelled);
        }
    }
    let written = data::applied_name(ex, object);
    refuse_route_step(ex, written.as_deref(), &params)?;
    let constants = crate::consts::Closed::of(ex, object)?;
    if by_client {
        match appobj::end_left_open(ex, depth) {
            appobj::LeftOpen::Nothing => {}
            appobj::LeftOpen::Empty => eprintln!(
                "yellowcode: a handler before the write of a form left a transaction open, it is rolled back"
            ),
            appobj::LeftOpen::Data => {
                eprintln!("yellowcode: a write of a form is not made: {LEFT_DATA}");
                return Err(ex.error(undone(crate::form::FORM, "Записать", LEFT_DATA, false)));
            }
        }
    }
    let in_tx = appobj::begin_level(ex, by_client);
    let tx_outcome = (|| -> Result<bool, Exception> {
        match doc_mode {
            Some((m, Some(p))) => {
                ex.call_method(object, "Записать", &mut [Arg::Val(m), Arg::Val(p)], false)?
            }
            Some((m, _)) => ex.call_method(object, "Записать", &mut [Arg::Val(m)], false)?,
            None if is_record => ex.call_method(
                object,
                "Записать",
                &mut [Arg::Val(Value::Bool(false))],
                false,
            )?,
            None => match &constants {
                Some(closed) => closed.write(ex, object)?,
                None => ex.call_method(object, "Записать", &mut [], false)?,
            },
        };
        if let (Some(inst), Some(h)) = (&inst, ev.handler("OnWriteAtServer")) {
            let out = call_handler(
                ex,
                inst,
                h,
                vec![Value::Bool(false), object.clone(), params.clone()],
            )?;
            if matches!(out.first(), Some(Value::Bool(true))) {
                return Ok(false);
            }
        }
        Ok(true)
    })();
    match tx_outcome {
        Ok(true) => {
            if let Some(why) = in_tx.then(|| appobj::transaction_failed(ex)).flatten() {
                eprintln!(
                    "yellowcode: a write of a form is undone by an error a handler caught: {why}"
                );
                appobj::end_form_level(ex, depth);
                return Err(ex.error(undone(crate::form::FORM, "Записать", &why, true)));
            }
            if in_tx {
                appobj::commit_level(ex).map_err(|e| match e {
                    bsl_vm::CallError::Exc(e) => e,
                    bsl_vm::CallError::Host(h) => ex.error(h),
                })?;
            }
            if appobj::end_left_open(ex, depth) != appobj::LeftOpen::Nothing {
                eprintln!("yellowcode: a write of a form is undone: {LEFT_OPEN}");
                return Err(ex.error(undone(crate::form::FORM, "Записать", LEFT_OPEN, true)));
            }
        }
        Ok(false) => {
            if in_tx {
                appobj::end_form_level(ex, depth);
            }
            return Ok(WriteOutcome::Cancelled);
        }
        Err(e) => {
            if in_tx {
                appobj::end_form_level(ex, depth);
            }
            return Err(e);
        }
    }
    if !is_record_set && constants.as_ref().is_none_or(|c| c.any_written()) {
        data::fill_form(ex, object, &data)?;
        form.note_refilled();
        if let Some(closed) = &constants {
            closed.show(ex, object, &data)?;
        }
        let written = ex
            .get_member(object, "Ссылка")
            .or_else(|_| ex.get_member(&data, "ИсходныйКлючЗаписи"));
        if let Ok(v) = written
            && let Ok(Value::String(link)) =
                ex.call_global("ПолучитьНавигационнуюСсылку", &mut [Arg::Val(v)])
        {
            appobj::note_work_history(ex, link.to_string_lossy());
        }
    }
    if new_object {
        form.lock_data(ex).map_err(|e| match e {
            bsl_vm::CallError::Exc(e) => e,
            bsl_vm::CallError::Host(h) => ex.error(h),
        })?;
    }
    if let (Some(inst), Some(h)) = (&inst, ev.handler("AfterWriteAtServer")) {
        crate::proto::unread::object_written(&params);
        call_handler(ex, inst, h, vec![object.clone(), params])?;
    }
    Ok(WriteOutcome::Written(object.clone()))
}

pub(crate) const LEFT_OPEN: &str = "обработчик начал транзакцию и не закрыл её";

pub(crate) const LEFT_DATA: &str =
    "обработчик записал данные в транзакции, которую начал и не закрыл; ничего не записано";

pub(crate) fn undone(of: &str, method: &str, why: &str, data: bool) -> bsl_vm::HostError {
    const LACKS: &str = "Не реализовано в реплике (";
    let lacks = why.find(LACKS).map(|at| {
        let rest = &why[at..];
        let mut depth = 0usize;
        let end = rest.char_indices().find_map(|(i, c)| {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                _ => {}
            }
            None
        });
        format!(": {}", &rest[..end.unwrap_or(rest.len())])
    });
    let what = if why == LEFT_OPEN || why == LEFT_DATA {
        why
    } else {
        "ошибка в транзакции записи, которую перехватил обработчик; причина в журнале сервера"
    };
    bsl_vm::HostError::not_implemented(
        of,
        &format!(
            "{method}: {what}{}{}",
            lacks.unwrap_or_default(),
            if data {
                "; данные не записаны"
            } else {
                ""
            },
        ),
    )
}

fn described_attributes(spec: &FormSpec) -> Vec<crate::form::DescribedAttribute> {
    use crate::form::AttributeChildren;
    const PRIMITIVE: [&str; 4] = ["xs:string", "xs:decimal", "xs:boolean", "xs:dateTime"];
    let primitive = |t: &form_model::TypeDesc| {
        !t.types.is_empty() && t.types.iter().all(|x| PRIMITIVE.contains(&x.as_str()))
    };
    let field = |path: &str, ty: &TypeDesc| {
        spec.field_type(path).cloned().unwrap_or(FieldType {
            ty: ty.clone(),
            fixed: false,
            nonnegative: false,
        })
    };
    let leaf = |t: &TypeDesc| {
        primitive(t)
            || t.types.is_empty()
            || !t
                .types
                .iter()
                .any(|x| x.starts_with("cfg:") && !x.contains("Ref."))
                && t.types.len() > 1
            || matches!(t.types.as_slice(), [x] if x == "v8:UUID"
                || attribute_type(x).is_some_and(|n| !matches!(n, "ТаблицаЗначений" | "ДеревоЗначений" | "СписокЗначений")))
    };
    let title =
        |t: &Option<form_model::LStr>| t.as_ref().and_then(|l| l.any()).unwrap_or("").to_string();
    spec.desc
        .attributes
        .iter()
        .map(|a| crate::form::DescribedAttribute {
            name: a.name.clone(),
            title: title(&a.title),
            saved: spec
                .saved_data
                .iter()
                .any(|n| crate::names::same(n, &a.name)),
            children: if matches!(a.ty.types.as_slice(), [t] if t == "v8:ValueTable" || t == "v8:ValueTree")
            {
                AttributeChildren::Columns(
                    a.columns
                        .iter()
                        .map(|c| {
                            let ty = field(&format!("{}.{}", a.name, c.name), &c.ty);
                            (c.name.clone(), title(&c.title), primitive(&ty.ty), ty)
                        })
                        .collect(),
                )
            } else if leaf(&field(&a.name, &a.ty).ty) {
                AttributeChildren::Leaf
            } else if let Some((_, sections)) =
                spec.section_titles.iter().find(|(n, _)| *n == a.name)
            {
                AttributeChildren::Object(a.ty.types.join(", "), sections.clone())
            } else {
                AttributeChildren::Unseen(a.ty.types.join(", "))
            },
            ty: field(&a.name, &a.ty),
        })
        .collect()
}
