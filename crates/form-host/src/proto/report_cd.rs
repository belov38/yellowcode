use super::dcs::{Field, Kind};
use super::query::QueryError;
use appobj::Application;
use dcs_objects::UserFieldExpr;
use md_model::{Configuration, MdKind};

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_CORE: &str = "http://v8.1c.ru/8.1/data/core";
const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
const NS_ENT: &str = "http://v8.1c.ru/8.1/data/enterprise";
const NS_UI: &str = "http://v8.1c.ru/8.1/data/ui";
const NS_DCSCOR: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const NS_DCSSCH: &str = "http://v8.1c.ru/8.1/data-composition-system/schema";
const CURRENT_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum XmlNsMode {
    Ccd,
    ChildFields,
}

fn refuse(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!("the class report: {}", what.into()))
}

fn prefix(ns: Option<&str>) -> Result<&'static str, QueryError> {
    Ok(match ns {
        Some(NS_CORE) => "v8:",
        Some(NS_XS) => "xs:",
        Some(XSI) => "xsi:",
        Some(CURRENT_CONFIG) => "cfg:",
        Some(NS_ENT) => "ent:",
        Some(NS_UI) => "v8ui:",
        Some(NS_DCSCOR) => "dcscor:",
        Some(NS_DCSSCH) | None => "",
        Some(other) => return Err(refuse(format!("the namespace {other}"))),
    })
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

fn rewrite_qname(
    node: roxmltree::Node,
    raw: &str,
    mode: XmlNsMode,
) -> (String, Option<(&'static str, &'static str)>) {
    let trimmed = raw.trim();
    let Some((p, local)) = trimmed.split_once(':') else {
        return (trimmed.to_string(), None);
    };
    let ns = node.lookup_namespace_uri(Some(p));
    match (ns, mode) {
        (Some(CURRENT_CONFIG), XmlNsMode::Ccd) => (format!("cfg:{local}"), None),
        (Some(CURRENT_CONFIG), XmlNsMode::ChildFields) => {
            (format!("d4p1:{local}"), Some(("d4p1", CURRENT_CONFIG)))
        }
        (Some(NS_CORE), XmlNsMode::Ccd) => (format!("v8:{local}"), None),
        (Some(NS_CORE), XmlNsMode::ChildFields) => (format!("v8:{local}"), Some(("v8", NS_CORE))),
        (Some(NS_ENT), XmlNsMode::Ccd) => (format!("ent:{local}"), None),
        (Some(NS_ENT), XmlNsMode::ChildFields) => (format!("d4p1:{local}"), Some(("d4p1", NS_ENT))),
        (Some(NS_UI), XmlNsMode::Ccd) => (format!("v8ui:{local}"), None),
        (Some(NS_UI), XmlNsMode::ChildFields) => (format!("d4p1:{local}"), Some(("d4p1", NS_UI))),
        (Some(NS_XS), _) => (format!("xs:{local}"), None),
        (Some(NS_DCSCOR), _) => (format!("dcscor:{local}"), Some(("dcscor", NS_DCSCOR))),
        _ => (trimmed.to_string(), None),
    }
}

fn content(node: roxmltree::Node, out: &mut String) -> Result<(), QueryError> {
    let elements: Vec<_> = node.children().filter(|c| c.is_element()).collect();
    if elements.is_empty() {
        escape(node.text().unwrap_or(""), out);
        return Ok(());
    }
    for c in elements {
        element(c, c.tag_name().name(), out)?;
    }
    Ok(())
}

fn element(node: roxmltree::Node, name: &str, out: &mut String) -> Result<(), QueryError> {
    let tag = format!("{}{name}", prefix(node.tag_name().namespace())?);
    let has_kids = node.children().any(|c| c.is_element());
    let text = node.text().unwrap_or("");
    out.push('<');
    out.push_str(&tag);
    for a in node.attributes() {
        if a.namespace() == Some(XSI) && a.name() == "type" {
            let (qname, extra_ns) = rewrite_qname(node, a.value(), XmlNsMode::Ccd);
            if let Some((ep, euri)) = extra_ns {
                out.push_str(&format!(" xmlns:{ep}=\"{euri}\""));
            }
            out.push_str(" xsi:type=\"");
            escape(&qname, out);
            out.push('"');
            continue;
        }
        out.push(' ');
        out.push_str(prefix(a.namespace())?);
        out.push_str(a.name());
        out.push_str("=\"");
        escape(a.value(), out);
        out.push('"');
    }
    if !has_kids && text.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    content(node, out)?;
    out.push_str("</");
    out.push_str(&tag);
    out.push('>');
    Ok(())
}

pub(super) fn name_to_synonym(name: &str) -> String {
    name.split('.')
        .map(|seg| {
            let mut out = String::new();
            let mut prev_lower = false;
            for c in seg.chars() {
                if c.is_uppercase() && prev_lower {
                    out.push(' ');
                }
                prev_lower = c.is_lowercase();
                out.push(c);
            }
            out
        })
        .collect::<Vec<_>>()
        .join(".")
}

pub(super) fn title_text(node: roxmltree::Node) -> Option<String> {
    if node.attribute((XSI, "type")) == Some("xs:string") {
        let t = node.text().unwrap_or("");
        return (!t.is_empty()).then(|| t.to_string());
    }
    let has_items = node
        .children()
        .any(|c| c.is_element() && c.tag_name().name() == "item");
    if !has_items {
        let t = node.text().unwrap_or("");
        return (!t.is_empty()).then(|| t.to_string());
    }
    node.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
        .find(|i| {
            i.children().any(|l| {
                l.tag_name().name() == "lang"
                    && l.text()
                        .is_some_and(|t| t.trim().eq_ignore_ascii_case("ru"))
            })
        })
        .and_then(|i| {
            i.children()
                .find(|c| c.tag_name().name() == "content")
                .map(|c| c.text().unwrap_or("").to_string())
        })
        .filter(|t| !t.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChoiceParamLink {
    pub(super) parameter: String,
    pub(super) field: String,
    pub(super) mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChoiceParamVal {
    pub(super) parameter: String,
    pub(super) value_xml: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InputParams {
    pub(super) mask: String,
    pub(super) input_format: String,
    pub(super) choice_form: String,
    pub(super) choice_form_uuid: Option<String>,
    pub(super) choice_parameter: Vec<ChoiceParamLink>,
    pub(super) choice_parameter_value: Vec<ChoiceParamVal>,
    pub(super) type_link: String,
    pub(super) type_link_item: i32,
    pub(super) quick_choice_is_auto: bool,
    pub(super) quick_choice: bool,
    pub(super) choice_folders_and_items_is_auto: bool,
    pub(super) choice_folders_and_items: String,
}

impl Default for InputParams {
    fn default() -> Self {
        Self {
            mask: String::new(),
            input_format: String::new(),
            choice_form: String::new(),
            choice_form_uuid: None,
            choice_parameter: Vec::new(),
            choice_parameter_value: Vec::new(),
            type_link: String::new(),
            type_link_item: 0,
            quick_choice_is_auto: true,
            quick_choice: false,
            choice_folders_and_items_is_auto: true,
            choice_folders_and_items: String::from("FoldersAndItems"),
        }
    }
}

impl InputParams {
    pub(super) fn is_empty(&self) -> bool {
        self.mask.is_empty()
            && self.input_format.is_empty()
            && self.choice_form.is_empty()
            && self.choice_parameter.is_empty()
            && self.choice_parameter_value.is_empty()
            && self.type_link.is_empty()
            && self.type_link_item == 0
            && self.quick_choice_is_auto
            && !self.quick_choice
            && self.choice_folders_and_items_is_auto
            && self.choice_folders_and_items == "FoldersAndItems"
    }

    pub(super) fn write_xml(&self, out: &mut String) {
        if self.is_empty() {
            return;
        }
        out.push_str("<inputParameters>");
        if !self.mask.is_empty() {
            out.push_str("<mask>");
            escape(&self.mask, out);
            out.push_str("</mask>");
        }
        if !self.input_format.is_empty() {
            out.push_str("<inputFormat>");
            escape(&self.input_format, out);
            out.push_str("</inputFormat>");
        }
        if !self.choice_form.is_empty() {
            out.push_str("<choiceForm>");
            escape(&self.choice_form, out);
            out.push_str("</choiceForm>");
        }
        if let Some(uuid) = &self.choice_form_uuid {
            out.push_str("<choiceFormUUID>");
            escape(uuid, out);
            out.push_str("</choiceFormUUID>");
        }
        for l in &self.choice_parameter {
            out.push_str("<choiceParameter><parameter>");
            escape(&l.parameter, out);
            out.push_str("</parameter><field>");
            escape(&l.field, out);
            out.push_str("</field><mode>");
            escape(&l.mode, out);
            out.push_str("</mode></choiceParameter>");
        }
        for v in &self.choice_parameter_value {
            out.push_str("<choiceParameterValue><parameter>");
            escape(&v.parameter, out);
            out.push_str("</parameter>");
            out.push_str(&v.value_xml);
            out.push_str("</choiceParameterValue>");
        }
        if !self.type_link.is_empty() {
            out.push_str("<typeLink xsi:type=\"xs:string\">");
            escape(&self.type_link, out);
            out.push_str("</typeLink>");
        }
        if self.type_link_item != 0 {
            out.push_str(&format!(
                "<typeLinkItem>{}</typeLinkItem>",
                self.type_link_item
            ));
        }
        if !self.quick_choice_is_auto {
            out.push_str(&format!("<quickChoice>{}</quickChoice>", self.quick_choice));
        }
        if !self.choice_folders_and_items_is_auto {
            out.push_str("<choiceFoldersAndItems>");
            escape(&self.choice_folders_and_items, out);
            out.push_str("</choiceFoldersAndItems>");
        }
        out.push_str("</inputParameters>");
    }
}

fn md_kind_of_dcs_prefix(kind_str: &str) -> Option<(MdKind, &'static str)> {
    match bsl_prim::fold_name(kind_str).as_str() {
        "справочник" | "catalog" => Some((MdKind::Catalog, "CatalogRef")),
        "документ" | "document" => Some((MdKind::Document, "DocumentRef")),
        "перечисление" | "enum" => Some((MdKind::Enum, "EnumRef")),
        "планвидовхарактеристик" | "chartofcharacteristictypes" => Some((
            MdKind::ChartOfCharacteristicTypes,
            "ChartOfCharacteristicTypesRef",
        )),
        "плансчетов" | "chartofaccounts" => {
            Some((MdKind::ChartOfAccounts, "ChartOfAccountsRef"))
        }
        "планвидоврасчета" | "chartofcalculationtypes" => Some((
            MdKind::ChartOfCalculationTypes,
            "ChartOfCalculationTypesRef",
        )),
        "бизнеспроцесс" | "businessprocess" => {
            Some((MdKind::BusinessProcess, "BusinessProcessRef"))
        }
        "задача" | "task" => Some((MdKind::Task, "TaskRef")),
        "планобмена" | "exchangeplan" => Some((MdKind::ExchangePlan, "ExchangePlanRef")),
        _ => None,
    }
}

fn md_kind_for_form_owner(kind_str: &str) -> Option<MdKind> {
    if let Some((k, _)) = md_kind_of_dcs_prefix(kind_str) {
        return Some(k);
    }
    match bsl_prim::fold_name(kind_str).as_str() {
        "регистрсведений" | "informationregister" => {
            Some(MdKind::InformationRegister)
        }
        "регистрнакопления" | "accumulationregister" => {
            Some(MdKind::AccumulationRegister)
        }
        "регистрбухгалтерии" | "accountingregister" => {
            Some(MdKind::AccountingRegister)
        }
        "регистррасчета" | "calculationregister" => Some(MdKind::CalculationRegister),
        "журналдокументов" | "documentjournal" => Some(MdKind::DocumentJournal),
        "отчет" | "report" => Some(MdKind::Report),
        "обработка" | "dataprocessor" => Some(MdKind::DataProcessor),
        "константа" | "constant" => Some(MdKind::Constant),
        _ => None,
    }
}

fn resolve_choice_form_uuid(cfg: Option<&Configuration>, form_name: &str) -> Option<String> {
    let cfg = cfg?;
    let parts: Vec<&str> = form_name.trim().split('.').collect();
    match parts.as_slice() {
        [kind, name]
            if matches!(
                bsl_prim::fold_name(kind).as_str(),
                "общаяформа" | "commonform"
            ) =>
        {
            let target = bsl_prim::fold_name(name);
            cfg.objects
                .iter()
                .find(|o| o.kind == MdKind::CommonForm && bsl_prim::fold_name(&o.name) == target)
                .map(|o| o.id.to_string())
        }
        [kind, obj, form_kw, form]
            if matches!(bsl_prim::fold_name(form_kw).as_str(), "форма" | "form") =>
        {
            let md_kind = md_kind_for_form_owner(kind)?;
            let obj_key = bsl_prim::fold_name(obj);
            let form_key = bsl_prim::fold_name(form);
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == md_kind && bsl_prim::fold_name(&o.name) == obj_key)?;
            o.forms
                .iter()
                .find(|f| bsl_prim::fold_name(&f.name) == form_key)
                .map(|f| f.id.to_string())
        }
        _ => None,
    }
}

fn resolve_system_enum_dtv(
    enum_type: &str,
    enum_val: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    let ty = bsl_prim::fold_name(enum_type);
    let val = bsl_prim::fold_name(enum_val);
    match ty.as_str() {
        "использованиегруппиэлементов" | "foldersanditemsuse" => {
            let v = match val.as_str() {
                "элементы" | "items" => "Items",
                "группы" | "folders" => "Folders",
                "группыиэлементы" | "foldersanditems" => "FoldersAndItems",
                _ => return None,
            };
            Some((NS_ENT, "FoldersAndItemsUse", v))
        }
        "режимизменениясвязанногозначения" | "linkedvaluechangemode" =>
        {
            let v = match val.as_str() {
                "очищать" | "clear" => "Clear",
                "неизменять" | "dontchange" => "DontChange",
                _ => return None,
            };
            Some((NS_ENT, "LinkedValueChangeMode", v))
        }
        "виддвижениянакопления" | "accumulationrecordtype" => {
            let v = match val.as_str() {
                "приход" | "receipt" => "Receipt",
                "расход" | "expense" => "Expense",
                _ => return None,
            };
            Some((NS_ENT, "AccumulationRecordType", v))
        }
        "видсчета" | "accounttype" => {
            let v = match val.as_str() {
                "активный" | "active" => "Active",
                "пассивный" | "passive" => "Passive",
                "активнопассивный" | "activepassive" => "ActivePassive",
                _ => return None,
            };
            Some((NS_ENT, "AccountType", v))
        }
        "направлениесортировки" | "sortdirection" => {
            let v = match val.as_str() {
                "возр" | "asc" => "Asc",
                "убыв" | "desc" => "Desc",
                _ => return None,
            };
            Some((NS_CORE, "SortDirection", v))
        }
        "видстандартногопериода" | "standardperiodvariant" => {
            let v = match val.as_str() {
                "произвольныйпериод" | "custom" => "Custom",
                "сегодня" | "today" => "Today",
                "этанеделя" | "thisweek" => "ThisWeek",
                "этадекада" | "thistendays" => "ThisTenDays",
                "этотмесяц" | "thismonth" => "ThisMonth",
                "этотквартал" | "thisquarter" => "ThisQuarter",
                "этополугодие" | "thishalfyear" => "ThisHalfYear",
                "этотгод" | "thisyear" => "ThisYear",
                "вчера" | "yesterday" => "Yesterday",
                "прошлаянеделя" | "lastweek" => "LastWeek",
                "прошлыймесяц" | "lastmonth" => "LastMonth",
                "прошлыйквартал" | "lastquarter" => "LastQuarter",
                "прошлыйгод" | "lastyear" => "LastYear",
                _ => return None,
            };
            Some((NS_CORE, "StandardPeriodVariant", v))
        }
        _ => None,
    }
}

#[derive(Clone, Debug)]
enum ParamVal {
    Undefined,
    Typed {
        ns_uri: &'static str,
        type_local: String,
        body: String,
        is_xml_body: bool,
    },
    RawXml {
        xsi_type_raw: Option<String>,
        xsi_type_ns: Option<String>,
        inner_xml: String,
        is_empty: bool,
    },
}

impl ParamVal {
    fn write_as(&self, tag: &str, mode: XmlNsMode, out: &mut String) {
        match self {
            ParamVal::Undefined => {
                out.push('<');
                out.push_str(tag);
                out.push_str(" xsi:nil=\"true\"/>");
            }
            ParamVal::Typed {
                ns_uri,
                type_local,
                body,
                is_xml_body,
            } => {
                let (pfx, extra_decl) = match (*ns_uri, mode) {
                    (NS_XS, _) => ("xs", None),
                    (NS_CORE, XmlNsMode::Ccd) => ("v8", None),
                    (NS_CORE, XmlNsMode::ChildFields) => ("v8", Some(("v8", NS_CORE))),
                    (CURRENT_CONFIG, XmlNsMode::Ccd) => ("cfg", None),
                    (CURRENT_CONFIG, XmlNsMode::ChildFields) => {
                        ("d4p1", Some(("d4p1", CURRENT_CONFIG)))
                    }
                    (NS_ENT, XmlNsMode::Ccd) => ("ent", None),
                    (NS_ENT, XmlNsMode::ChildFields) => ("d4p1", Some(("d4p1", NS_ENT))),
                    (NS_UI, XmlNsMode::Ccd) => ("v8ui", None),
                    (NS_UI, XmlNsMode::ChildFields) => ("d4p1", Some(("d4p1", NS_UI))),
                    (NS_DCSCOR, _) => ("dcscor", Some(("dcscor", NS_DCSCOR))),
                    _ => ("xs", None),
                };
                out.push('<');
                out.push_str(tag);
                if let Some((ep, euri)) = extra_decl {
                    out.push_str(&format!(" xmlns:{ep}=\"{euri}\""));
                }
                out.push_str(" xsi:type=\"");
                out.push_str(pfx);
                out.push(':');
                escape(type_local, out);
                if body.is_empty() {
                    out.push_str("\"/>");
                } else {
                    out.push_str("\">");
                    if *is_xml_body {
                        out.push_str(body);
                    } else {
                        escape(body, out);
                    }
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            }
            ParamVal::RawXml {
                xsi_type_raw,
                xsi_type_ns,
                inner_xml,
                is_empty,
            } => {
                out.push('<');
                out.push_str(tag);
                if let Some(ty) = xsi_type_raw {
                    let (rewritten, extra_decl) =
                        match (xsi_type_ns.as_deref(), ty.split_once(':'), mode) {
                            (Some(CURRENT_CONFIG), Some((_, l)), XmlNsMode::Ccd) => {
                                (format!("cfg:{l}"), None)
                            }
                            (Some(CURRENT_CONFIG), Some((_, l)), XmlNsMode::ChildFields) => {
                                (format!("d4p1:{l}"), Some(("d4p1", CURRENT_CONFIG)))
                            }
                            (Some(NS_CORE), Some((_, l)), XmlNsMode::Ccd) => {
                                (format!("v8:{l}"), None)
                            }
                            (Some(NS_CORE), Some((_, l)), XmlNsMode::ChildFields) => {
                                (format!("v8:{l}"), Some(("v8", NS_CORE)))
                            }
                            (Some(NS_ENT), Some((_, l)), XmlNsMode::Ccd) => {
                                (format!("ent:{l}"), None)
                            }
                            (Some(NS_ENT), Some((_, l)), XmlNsMode::ChildFields) => {
                                (format!("d4p1:{l}"), Some(("d4p1", NS_ENT)))
                            }
                            (Some(NS_UI), Some((_, l)), XmlNsMode::Ccd) => {
                                (format!("v8ui:{l}"), None)
                            }
                            (Some(NS_UI), Some((_, l)), XmlNsMode::ChildFields) => {
                                (format!("d4p1:{l}"), Some(("d4p1", NS_UI)))
                            }
                            (Some(NS_XS), Some((_, l)), _) => (format!("xs:{l}"), None),
                            (Some(NS_DCSCOR), Some((_, l)), _) => {
                                (format!("dcscor:{l}"), Some(("dcscor", NS_DCSCOR)))
                            }
                            _ => (ty.clone(), None),
                        };
                    if let Some((ep, euri)) = extra_decl {
                        out.push_str(&format!(" xmlns:{ep}=\"{euri}\""));
                    }
                    out.push_str(" xsi:type=\"");
                    escape(&rewritten, out);
                    out.push('"');
                }
                if *is_empty {
                    out.push_str("/>");
                } else {
                    out.push('>');
                    out.push_str(inner_xml);
                    out.push_str("</");
                    out.push_str(tag);
                    out.push('>');
                }
            }
        }
    }
}

fn resolve_design_time_value(
    raw: &str,
    cfg: Option<&Configuration>,
    app: Option<&Application>,
) -> ParamVal {
    let text = raw.trim();
    if text.is_empty() {
        return ParamVal::Undefined;
    }
    let parts: Vec<&str> = text.split('.').collect();
    if let [ty, val] = parts.as_slice()
        && let Some((ns_uri, type_local, en_val)) = resolve_system_enum_dtv(ty, val)
    {
        return ParamVal::Typed {
            ns_uri,
            type_local: type_local.to_string(),
            body: en_val.to_string(),
            is_xml_body: false,
        };
    }
    if let [kind_s, obj_s, item_s] = parts.as_slice()
        && let Some((md_kind, ref_prefix)) = md_kind_of_dcs_prefix(kind_s)
    {
        let obj_fold = bsl_prim::fold_name(obj_s);
        let md_obj = cfg.and_then(|c| {
            c.objects
                .iter()
                .find(|o| o.kind == md_kind && bsl_prim::fold_name(&o.name) == obj_fold)
        });
        let canon_obj = md_obj.map(|o| o.name.as_str()).unwrap_or(obj_s);
        let item_fold = bsl_prim::fold_name(item_s);
        if item_fold == "пустаяссылка" || item_fold == "emptyref" {
            let body = if md_kind == MdKind::Enum {
                String::new()
            } else {
                String::from("00000000-0000-0000-0000-000000000000")
            };
            return ParamVal::Typed {
                ns_uri: CURRENT_CONFIG,
                type_local: format!("{ref_prefix}.{canon_obj}"),
                body,
                is_xml_body: false,
            };
        }
        if md_kind == MdKind::Enum {
            let canon_val = md_obj
                .and_then(|o| {
                    o.children.iter().find(|c| {
                        c.tag == md_model::ChildTag::EnumValue
                            && bsl_prim::fold_name(&c.name) == item_fold
                    })
                })
                .map(|c| c.name.as_str())
                .unwrap_or(item_s);
            return ParamVal::Typed {
                ns_uri: CURRENT_CONFIG,
                type_local: format!("EnumRef.{canon_obj}"),
                body: canon_val.to_string(),
                is_xml_body: false,
            };
        }
        if let Some(app) = app
            && let Some(o) = md_obj
            && matches!(
                md_kind,
                MdKind::Catalog
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes
            )
            && let Some(obj_id) = app
                .model()
                .objects
                .iter()
                .find_map(|m| (m.md == o.id).then_some(m.id))
            && let Some((uuid_bytes, _)) = app
                .predefined_item_names(obj_id)
                .into_iter()
                .find(|(_, n)| bsl_prim::fold_name(n) == item_fold)
        {
            let g = brace::Guid::from_bytes(uuid_bytes);
            return ParamVal::Typed {
                ns_uri: CURRENT_CONFIG,
                type_local: format!("{ref_prefix}.{canon_obj}"),
                body: g.to_string(),
                is_xml_body: false,
            };
        }
    }
    if let [kind_s, obj_s, rp_kw, point_s] = parts.as_slice()
        && matches!(
            bsl_prim::fold_name(kind_s).as_str(),
            "бизнеспроцесс" | "businessprocess"
        )
        && matches!(
            bsl_prim::fold_name(rp_kw).as_str(),
            "точкамаршрута" | "routepoint"
        )
    {
        let obj_fold = bsl_prim::fold_name(obj_s);
        let canon_obj = cfg
            .and_then(|c| {
                c.objects.iter().find(|o| {
                    o.kind == MdKind::BusinessProcess && bsl_prim::fold_name(&o.name) == obj_fold
                })
            })
            .map(|o| o.name.as_str())
            .unwrap_or(obj_s);
        return ParamVal::Typed {
            ns_uri: CURRENT_CONFIG,
            type_local: format!("BusinessProcessRoutePointRef.{canon_obj}"),
            body: point_s.to_string(),
            is_xml_body: false,
        };
    }
    ParamVal::Typed {
        ns_uri: NS_DCSCOR,
        type_local: String::from("DesignTimeValue"),
        body: text.to_string(),
        is_xml_body: false,
    }
}

fn parse_xml_param_val(
    node: roxmltree::Node,
    cfg: Option<&Configuration>,
    app: Option<&Application>,
) -> Result<ParamVal, QueryError> {
    if node.attribute((XSI, "nil")) == Some("true") {
        return Ok(ParamVal::Undefined);
    }
    if let Some(ty) = node.attribute((XSI, "type"))
        && ty.rsplit(':').next() == Some("DesignTimeValue")
    {
        return Ok(resolve_design_time_value(
            node.text().unwrap_or(""),
            cfg,
            app,
        ));
    }
    let xsi_type_raw = node.attribute((XSI, "type")).map(str::to_string);
    let xsi_type_ns = xsi_type_raw
        .as_deref()
        .and_then(|t| t.split_once(':'))
        .and_then(|(p, _)| node.lookup_namespace_uri(Some(p)))
        .map(str::to_string);
    let has_kids = node.children().any(|c| c.is_element());
    let text = node.text().unwrap_or("");
    let is_empty = !has_kids && text.is_empty();
    let mut inner_xml = String::new();
    if !is_empty {
        content(node, &mut inner_xml)?;
    }
    Ok(ParamVal::RawXml {
        xsi_type_raw,
        xsi_type_ns,
        inner_xml,
        is_empty,
    })
}

pub(super) fn parse_input_params(
    node: roxmltree::Node,
    cfg: Option<&Configuration>,
    app: Option<&Application>,
    mode: XmlNsMode,
) -> Result<InputParams, QueryError> {
    let mut out = InputParams::default();
    let mut seen_mask = false;
    let mut seen_edit_format = false;
    let mut seen_choice_form = false;
    let mut seen_quick_choice = false;
    let mut seen_folders_and_items = false;
    let mut seen_type_link = false;

    for item in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        let kid = |name: &str| {
            item.children()
                .find(|c| c.is_element() && c.tag_name().name() == name)
        };
        if let Some(u) = kid("use")
            && u.text()
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("false"))
        {
            continue;
        }
        let Some(param_name) = kid("parameter").and_then(|p| p.text()).map(str::trim) else {
            continue;
        };
        let Some(val) = kid("value") else {
            continue;
        };
        match bsl_prim::fold_name(param_name).as_str() {
            "mask" | "маска" => {
                let s = if val.attribute((XSI, "nil")) == Some("true") {
                    String::new()
                } else {
                    val.text().unwrap_or("").to_string()
                };
                if !seen_mask {
                    out.mask = s;
                    seen_mask = true;
                } else if out.mask != s {
                    out.mask.clear();
                }
            }
            "editformat" | "форматредактирования" => {
                let s = if val.attribute((XSI, "nil")) == Some("true") {
                    String::new()
                } else {
                    title_text(val).unwrap_or_default()
                };
                if !seen_edit_format {
                    out.input_format = s;
                    seen_edit_format = true;
                } else if out.input_format != s {
                    out.input_format.clear();
                }
            }
            "choiceform" | "формавыбора" => {
                let form_name = if val.attribute((XSI, "nil")) == Some("true") {
                    String::new()
                } else {
                    val.text().unwrap_or("").trim().to_string()
                };
                if let Some(uuid) = resolve_choice_form_uuid(cfg, &form_name) {
                    if !seen_choice_form {
                        out.choice_form = form_name;
                        out.choice_form_uuid = Some(uuid);
                        seen_choice_form = true;
                    } else if out.choice_form != form_name
                        || out.choice_form_uuid.as_deref() != Some(uuid.as_str())
                    {
                        out.choice_form.clear();
                        out.choice_form_uuid = None;
                    }
                }
            }
            "choiceparameterlinks" | "связипараметроввыбора" => {
                let is_links = val
                    .attribute((XSI, "type"))
                    .is_some_and(|t| t.rsplit(':').next() == Some("ChoiceParameterLinks"))
                    || val
                        .children()
                        .any(|c| c.is_element() && c.tag_name().name() == "item");
                if !is_links {
                    continue;
                }
                for link_item in val
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "item")
                {
                    let lk = |n: &str| {
                        link_item
                            .children()
                            .find(|c| c.is_element() && c.tag_name().name() == n)
                    };
                    let parameter = lk("choiceParameter")
                        .and_then(|c| c.text())
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string();
                    let field = lk("value")
                        .and_then(|c| c.text())
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string();
                    let mode_s = match lk("mode") {
                        None => String::from("Clear"),
                        Some(m) => {
                            let resolved = parse_xml_param_val(m, cfg, app)?;
                            let raw = match &resolved {
                                ParamVal::Typed { body, .. } => body.as_str(),
                                ParamVal::RawXml { inner_xml, .. } => inner_xml.as_str(),
                                ParamVal::Undefined => "Clear",
                            };
                            match bsl_prim::fold_name(raw.trim()).as_str() {
                                "dontchange" | "неизменять" => String::from("DontChange"),
                                _ => String::from("Clear"),
                            }
                        }
                    };
                    if !out.choice_parameter.iter().any(|x| {
                        bsl_prim::fold_name(&x.parameter) == bsl_prim::fold_name(&parameter)
                            && bsl_prim::fold_name(&x.field) == bsl_prim::fold_name(&field)
                    }) {
                        out.choice_parameter.push(ChoiceParamLink {
                            parameter,
                            field,
                            mode: mode_s,
                        });
                    }
                }
            }
            "choiceparameters" | "параметрывыбора" => {
                let is_cp = val
                    .attribute((XSI, "type"))
                    .is_some_and(|t| t.rsplit(':').next() == Some("ChoiceParameters"))
                    || val
                        .children()
                        .any(|c| c.is_element() && c.tag_name().name() == "item");
                if !is_cp {
                    continue;
                }
                for cp_item in val
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "item")
                {
                    let parameter = cp_item
                        .children()
                        .find(|c| c.is_element() && c.tag_name().name() == "choiceParameter")
                        .and_then(|c| c.text())
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string();
                    let vals: Vec<_> = cp_item
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "value")
                        .collect();
                    let mut value_xml = String::new();
                    if vals.is_empty() {
                        value_xml.push_str("<value xsi:nil=\"true\"/>");
                    } else if vals.len() == 1 {
                        let pv = parse_xml_param_val(vals[0], cfg, app)?;
                        pv.write_as("value", mode, &mut value_xml);
                    } else {
                        let mut pvs = Vec::with_capacity(vals.len());
                        for vn in vals {
                            pvs.push(parse_xml_param_val(vn, cfg, app)?);
                        }
                        write_value_list_value("value", None, None, &pvs, mode, &mut value_xml)?;
                    }
                    out.choice_parameter_value.push(ChoiceParamVal {
                        parameter,
                        value_xml,
                    });
                }
            }
            "typelink" | "связьпотипу" => {
                let is_tl = val
                    .attribute((XSI, "type"))
                    .is_some_and(|t| t.rsplit(':').next() == Some("TypeLink"))
                    || val.children().any(|c| {
                        c.is_element() && matches!(c.tag_name().name(), "field" | "linkItem")
                    });
                if !is_tl {
                    continue;
                }
                let field = val
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "field")
                    .and_then(|c| c.text())
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                let link_item = val
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "linkItem")
                    .and_then(|c| c.text())
                    .and_then(|t| t.trim().parse::<i32>().ok())
                    .unwrap_or(0);
                if !seen_type_link {
                    out.type_link = field;
                    out.type_link_item = link_item;
                    seen_type_link = true;
                } else if out.type_link != field || out.type_link_item != link_item {
                    out.type_link.clear();
                    out.type_link_item = 0;
                }
            }
            "quickchoice" | "быстрыйвыбор" => {
                let b = val.text().is_some_and(|t| {
                    let s = t.trim();
                    s.eq_ignore_ascii_case("true") || s == "1"
                });
                if !seen_quick_choice {
                    out.quick_choice_is_auto = false;
                    out.quick_choice = b;
                    seen_quick_choice = true;
                }
            }
            "choicefoldersanditems" | "выборгруппиэлементов" => {
                let resolved = parse_xml_param_val(val, cfg, app)?;
                let canon = match &resolved {
                    ParamVal::Typed {
                        ns_uri,
                        type_local,
                        body,
                        ..
                    } if *ns_uri == NS_ENT && type_local == "FoldersAndItemsUse" => {
                        Some(body.as_str())
                    }
                    ParamVal::RawXml {
                        xsi_type_raw,
                        inner_xml,
                        ..
                    } if xsi_type_raw
                        .as_deref()
                        .is_some_and(|t| t.rsplit(':').next() == Some("FoldersAndItemsUse")) =>
                    {
                        match bsl_prim::fold_name(inner_xml.trim()).as_str() {
                            "items" | "элементы" => Some("Items"),
                            "folders" | "группы" => Some("Folders"),
                            "foldersanditems" | "группыиэлементы" => {
                                Some("FoldersAndItems")
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(e) = canon
                    && !seen_folders_and_items
                {
                    out.choice_folders_and_items_is_auto = false;
                    out.choice_folders_and_items = e.to_string();
                    seen_folders_and_items = true;
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

pub(super) fn write_value_type(
    ty: Option<roxmltree::Node>,
    tag: &str,
    mode: XmlNsMode,
    out: &mut String,
) -> Result<(), QueryError> {
    let Some(ty) = ty else {
        out.push('<');
        out.push_str(tag);
        out.push_str("/>");
        return Ok(());
    };
    let types: Vec<_> = ty
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
        .collect();
    let type_sets: Vec<_> = ty
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeSet")
        .collect();
    let type_ids: Vec<_> = ty
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeId")
        .collect();
    if types.is_empty() && type_sets.is_empty() && type_ids.is_empty() {
        out.push('<');
        out.push_str(tag);
        out.push_str("/>");
        return Ok(());
    }
    let child_pfx = match mode {
        XmlNsMode::Ccd => "v8:",
        XmlNsMode::ChildFields => "",
    };
    let core_ns_attr = match mode {
        XmlNsMode::Ccd => "",
        XmlNsMode::ChildFields => " xmlns=\"http://v8.1c.ru/8.1/data/core\"",
    };
    out.push('<');
    out.push_str(tag);
    out.push('>');

    let mut has_num = false;
    let mut has_str = false;
    let mut has_date = false;
    let mut has_bin = false;

    for t in &types {
        let raw = t.text().unwrap_or("").trim();
        let (qname, extra_ns) = rewrite_qname(*t, raw, mode);
        let local = qname.split_once(':').map(|(_, l)| l).unwrap_or(&qname);
        match local {
            "decimal" => has_num = true,
            "string" => has_str = true,
            "dateTime" => has_date = true,
            "base64Binary" => has_bin = true,
            _ => {}
        }
        out.push('<');
        out.push_str(child_pfx);
        out.push_str("Type");
        out.push_str(core_ns_attr);
        if let Some((ep, euri)) = extra_ns {
            out.push_str(&format!(" xmlns:{ep}=\"{euri}\""));
        }
        out.push('>');
        escape(&qname, out);
        out.push_str("</");
        out.push_str(child_pfx);
        out.push_str("Type>");
    }
    for ts in &type_sets {
        let raw = ts.text().unwrap_or("").trim();
        let (qname, extra_ns) = rewrite_qname(*ts, raw, mode);
        out.push('<');
        out.push_str(child_pfx);
        out.push_str("TypeSet");
        out.push_str(core_ns_attr);
        if let Some((ep, euri)) = extra_ns {
            out.push_str(&format!(" xmlns:{ep}=\"{euri}\""));
        }
        out.push('>');
        escape(&qname, out);
        out.push_str("</");
        out.push_str(child_pfx);
        out.push_str("TypeSet>");
    }
    for tid in &type_ids {
        let raw = tid.text().unwrap_or("").trim();
        out.push('<');
        out.push_str(child_pfx);
        out.push_str("TypeId");
        out.push_str(core_ns_attr);
        out.push('>');
        escape(raw, out);
        out.push_str("</");
        out.push_str(child_pfx);
        out.push_str("TypeId>");
    }
    let write_qual = |name: &str, out: &mut String| -> Result<(), QueryError> {
        let Some(q) = ty
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
        else {
            return Ok(());
        };
        out.push('<');
        out.push_str(child_pfx);
        out.push_str(name);
        out.push_str(core_ns_attr);
        out.push('>');
        for sub in q.children().filter(|c| c.is_element()) {
            let sn = sub.tag_name().name();
            out.push('<');
            out.push_str(child_pfx);
            out.push_str(sn);
            out.push('>');
            escape(sub.text().unwrap_or(""), out);
            out.push_str("</");
            out.push_str(child_pfx);
            out.push_str(sn);
            out.push('>');
        }
        out.push_str("</");
        out.push_str(child_pfx);
        out.push_str(name);
        out.push('>');
        Ok(())
    };
    if has_num {
        write_qual("NumberQualifiers", out)?;
    }
    if has_str {
        write_qual("StringQualifiers", out)?;
    }
    if has_date {
        write_qual("DateQualifiers", out)?;
    }
    if has_bin {
        write_qual("BinaryDataQualifiers", out)?;
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
    Ok(())
}

pub(super) fn build_available_values_inner(
    parent: roxmltree::Node,
    value_type: Option<roxmltree::Node>,
    cfg: Option<&Configuration>,
    app: Option<&Application>,
    mode: XmlNsMode,
) -> Result<Option<String>, QueryError> {
    let avs: Vec<_> = parent
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "availableValue")
        .collect();
    if avs.is_empty() {
        return Ok(None);
    }
    let mut inner = String::new();
    match mode {
        XmlNsMode::Ccd => {
            write_value_type(value_type, "v8:valueType", XmlNsMode::Ccd, &mut inner)?;
            inner.push_str(&format!(
                "<v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
                avs.len() - 1
            ));
            for (idx, av) in avs.iter().enumerate() {
                inner.push_str("<v8:item>");
                if let Some(vn) = av
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "value")
                {
                    let pv = parse_xml_param_val(vn, cfg, app)?;
                    pv.write_as("v8:value", XmlNsMode::Ccd, &mut inner);
                } else {
                    inner.push_str("<v8:value xsi:nil=\"true\"/>");
                }
                if let Some(pres) = av
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "presentation")
                    .and_then(title_text)
                {
                    inner.push_str("<v8:presentation>");
                    escape(&pres, &mut inner);
                    inner.push_str("</v8:presentation>");
                }
                inner.push_str(&format!(
                    "<v8:id xsi:type=\"xs:decimal\">{idx}</v8:id></v8:item>"
                ));
            }
        }
        XmlNsMode::ChildFields => {
            write_value_type(
                value_type,
                "valueType xmlns=\"http://v8.1c.ru/8.1/data/core\"",
                XmlNsMode::ChildFields,
                &mut inner,
            )?;
            let bad_close = "</valueType xmlns=\"http://v8.1c.ru/8.1/data/core\">";
            if inner.ends_with(bad_close) {
                let keep = inner.len() - bad_close.len();
                inner.truncate(keep);
                inner.push_str("</valueType>");
            }
            inner.push_str(&format!(
                "<lastId xmlns=\"{NS_CORE}\" xsi:type=\"xs:decimal\">{}</lastId>",
                avs.len() - 1
            ));
            for (idx, av) in avs.iter().enumerate() {
                inner.push_str(&format!("<item xmlns=\"{NS_CORE}\">"));
                if let Some(vn) = av
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "value")
                {
                    let pv = parse_xml_param_val(vn, cfg, app)?;
                    pv.write_as("value", XmlNsMode::ChildFields, &mut inner);
                } else {
                    inner.push_str("<value xsi:nil=\"true\"/>");
                }
                if let Some(pres) = av
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "presentation")
                    .and_then(title_text)
                {
                    inner.push_str("<presentation>");
                    escape(&pres, &mut inner);
                    inner.push_str("</presentation>");
                }
                inner.push_str(&format!("<id xsi:type=\"xs:decimal\">{idx}</id></item>"));
            }
        }
    }
    Ok(Some(inner))
}

fn write_value_list_value(
    tag: &str,
    value_type: Option<roxmltree::Node>,
    available_values_inner: Option<&str>,
    items: &[ParamVal],
    mode: XmlNsMode,
    out: &mut String,
) -> Result<(), QueryError> {
    match mode {
        XmlNsMode::Ccd => {
            out.push('<');
            out.push_str(tag);
            out.push_str(" xsi:type=\"v8:ValueListType\">");
            write_value_type(value_type, "v8:valueType", XmlNsMode::Ccd, out)?;
            if let Some(av_inner) = available_values_inner {
                out.push_str("<v8:availableValues>");
                out.push_str(av_inner);
                out.push_str("</v8:availableValues>");
            }
            let last_id = items.len() as isize - 1;
            out.push_str(&format!(
                "<v8:lastId xsi:type=\"xs:decimal\">{last_id}</v8:lastId>"
            ));
            for (idx, item) in items.iter().enumerate() {
                out.push_str("<v8:item>");
                item.write_as("v8:value", XmlNsMode::Ccd, out);
                out.push_str(&format!(
                    "<v8:id xsi:type=\"xs:decimal\">{idx}</v8:id></v8:item>"
                ));
            }
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
        XmlNsMode::ChildFields => {
            out.push('<');
            out.push_str(tag);
            out.push_str(&format!(
                " xmlns:v8=\"{NS_CORE}\" xsi:type=\"v8:ValueListType\">"
            ));
            write_value_type(value_type, "v8:valueType", XmlNsMode::Ccd, out)?;
            if let Some(av_inner) = available_values_inner {
                out.push_str("<v8:availableValues>");
                out.push_str(av_inner);
                out.push_str("</v8:availableValues>");
            }
            let last_id = items.len() as isize - 1;
            out.push_str(&format!(
                "<v8:lastId xsi:type=\"xs:decimal\">{last_id}</v8:lastId>"
            ));
            for (idx, item) in items.iter().enumerate() {
                out.push_str("<v8:item>");
                item.write_as("v8:value", XmlNsMode::ChildFields, out);
                out.push_str(&format!(
                    "<v8:id xsi:type=\"xs:decimal\">{idx}</v8:id></v8:item>"
                ));
            }
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
    }
    Ok(())
}

fn default_value_for_type_domain(
    cfg: Option<&Configuration>,
    ty: Option<roxmltree::Node>,
) -> ParamVal {
    let Some(ty) = ty else {
        return ParamVal::Undefined;
    };
    let mut concrete: Vec<(&'static str, String)> = Vec::new();

    for t in ty
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
    {
        let raw = t.text().unwrap_or("").trim();
        if raw.is_empty() {
            continue;
        }
        let (qname, _) = rewrite_qname(t, raw, XmlNsMode::Ccd);
        let (pfx, local) = qname.split_once(':').unwrap_or(("", &qname));
        if local == "Undefined" {
            continue;
        }
        let ns_uri = match pfx {
            "xs" => NS_XS,
            "v8" => NS_CORE,
            "cfg" => CURRENT_CONFIG,
            "ent" => NS_ENT,
            "v8ui" => NS_UI,
            _ => NS_XS,
        };
        concrete.push((ns_uri, local.to_string()));
    }
    for ts in ty
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeSet")
    {
        let raw = ts.text().unwrap_or("").trim();
        let (qname, _) = rewrite_qname(ts, raw, XmlNsMode::Ccd);
        let local = qname.split_once(':').map(|(_, l)| l).unwrap_or(&qname);
        let set_kind = match local {
            "CatalogRef" => Some((MdKind::Catalog, "CatalogRef")),
            "DocumentRef" => Some((MdKind::Document, "DocumentRef")),
            "EnumRef" => Some((MdKind::Enum, "EnumRef")),
            "ChartOfCharacteristicTypesRef" => Some((
                MdKind::ChartOfCharacteristicTypes,
                "ChartOfCharacteristicTypesRef",
            )),
            "ChartOfAccountsRef" => Some((MdKind::ChartOfAccounts, "ChartOfAccountsRef")),
            "ChartOfCalculationTypesRef" => Some((
                MdKind::ChartOfCalculationTypes,
                "ChartOfCalculationTypesRef",
            )),
            "BusinessProcessRef" => Some((MdKind::BusinessProcess, "BusinessProcessRef")),
            "TaskRef" => Some((MdKind::Task, "TaskRef")),
            "ExchangePlanRef" => Some((MdKind::ExchangePlan, "ExchangePlanRef")),
            _ => None,
        };
        if let Some((md_kind, ref_pfx)) = set_kind {
            if let Some(cfg) = cfg {
                for o in cfg.objects.iter().filter(|o| o.kind == md_kind) {
                    concrete.push((CURRENT_CONFIG, format!("{ref_pfx}.{}", o.name)));
                    if concrete.len() > 1 {
                        return ParamVal::Undefined;
                    }
                }
            } else {
                return ParamVal::Undefined;
            }
        } else {
            return ParamVal::Undefined;
        }
    }
    if concrete.len() != 1 {
        return ParamVal::Undefined;
    }
    let (ns_uri, local) = concrete.remove(0);
    match (ns_uri, local.as_str()) {
        (NS_XS, "string") => {
            let body = if let Some(sq) = ty
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "StringQualifiers")
            {
                let len = sq
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "Length")
                    .and_then(|c| c.text())
                    .and_then(|t| t.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                let fixed = sq
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "AllowedLength")
                    .and_then(|c| c.text())
                    .is_some_and(|t| t.trim() == "Fixed");
                if fixed && len > 0 {
                    " ".repeat(len)
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            ParamVal::Typed {
                ns_uri: NS_XS,
                type_local: String::from("string"),
                body,
                is_xml_body: false,
            }
        }
        (NS_XS, "decimal") => ParamVal::Typed {
            ns_uri: NS_XS,
            type_local: String::from("decimal"),
            body: String::from("0"),
            is_xml_body: false,
        },
        (NS_XS, "boolean") => ParamVal::Typed {
            ns_uri: NS_XS,
            type_local: String::from("boolean"),
            body: String::from("false"),
            is_xml_body: false,
        },
        (NS_XS, "dateTime") => ParamVal::Typed {
            ns_uri: NS_XS,
            type_local: String::from("dateTime"),
            body: String::from("0001-01-01T00:00:00"),
            is_xml_body: false,
        },
        (NS_XS, "base64Binary") => ParamVal::Typed {
            ns_uri: NS_XS,
            type_local: String::from("base64Binary"),
            body: String::new(),
            is_xml_body: false,
        },
        (NS_CORE, "UUID") => ParamVal::Typed {
            ns_uri: NS_CORE,
            type_local: String::from("UUID"),
            body: String::from("00000000-0000-0000-0000-000000000000"),
            is_xml_body: false,
        },
        (NS_CORE, "StandardPeriod") => ParamVal::Typed {
            ns_uri: NS_CORE,
            type_local: String::from("StandardPeriod"),
            body: String::from(
                "<v8:variant xsi:type=\"v8:StandardPeriodVariant\">Custom</v8:variant>\
                 <v8:startDate>0001-01-01T00:00:00</v8:startDate>\
                 <v8:endDate>0001-01-01T00:00:00</v8:endDate>",
            ),
            is_xml_body: true,
        },
        (NS_CORE, "StandardBeginningDate") => ParamVal::Typed {
            ns_uri: NS_CORE,
            type_local: String::from("StandardBeginningDate"),
            body: String::from(
                "<v8:variant xsi:type=\"v8:StandardBeginningDateVariant\">Custom</v8:variant>\
                 <v8:date>0001-01-01T00:00:00</v8:date>",
            ),
            is_xml_body: true,
        },
        (CURRENT_CONFIG, l) if l.starts_with("EnumRef.") => ParamVal::Typed {
            ns_uri: CURRENT_CONFIG,
            type_local: local,
            body: String::new(),
            is_xml_body: false,
        },
        (CURRENT_CONFIG, l) if l.contains("Ref.") => ParamVal::Typed {
            ns_uri: CURRENT_CONFIG,
            type_local: local,
            body: String::from("00000000-0000-0000-0000-000000000000"),
            is_xml_body: false,
        },
        _ => ParamVal::Undefined,
    }
}

pub(crate) fn ccd_with(
    app: &Application,
    report: &str,
    selection: bool,
    user_fields: &[UserFieldExpr],
) -> Result<String, QueryError> {
    let ext_active = super::extmd::active_ext();
    let cfg = ext_active
        .as_deref()
        .map(|e| e.overlay_cfg.as_ref())
        .unwrap_or(&app.model().config);
    let xml = if let Some(ext) = ext_active.as_deref().filter(|e| e.name == report) {
        let Some(x) = ext.main_dcs_xml.clone() else {
            return Ok(EMPTY.to_string());
        };
        x
    } else {
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::Report && o.name == report)
            .ok_or_else(|| refuse(format!("no report {report}")))?;
        let Some(id) = o
            .props
            .iter()
            .find(|p| p.name == "MainDataCompositionSchema")
            .and_then(|p| match &p.value {
                md_model::Value::Ref(r) => r.id,
                _ => None,
            })
        else {
            return Ok(EMPTY.to_string());
        };
        let body = app
            .options()
            .templates
            .as_ref()
            .ok_or_else(|| refuse("the bodies of the templates"))?
            .read(id, false)
            .map_err(refuse)?
            .ok_or_else(|| refuse("the body of the main schema"))?;
        body.files
            .iter()
            .find(|(n, _)| n == "Template.xml")
            .map(|(_, b)| b.clone())
            .ok_or_else(|| refuse("the main schema without Template.xml"))?
    };
    let mut out = params_with(Some(cfg), Some(app), &xml)?;
    const TAIL: &str = "</item></item></ccd>";
    const EMPTY_TAIL: &str = "<item/></item></ccd>";
    let mut extra = String::new();
    let cached = |xml: &[u8]| {
        if selection {
            super::report_fields::cached_selection_fields(cfg, xml)
        } else {
            super::report_fields::cached_fields(cfg, xml)
        }
    };
    if let Ok(fields) = cached(&xml) {
        extra.push_str(&fields);
    }
    if !user_fields.is_empty() {
        extra.push_str(&user_field_infos(cfg, &xml, user_fields));
    }
    if !extra.is_empty() {
        if out.ends_with(EMPTY_TAIL) {
            out.truncate(out.len() - EMPTY_TAIL.len());
            out.push_str(&format!("<item>{extra}</item></item></ccd>"));
        } else if out.ends_with(TAIL) {
            out.insert_str(out.len() - TAIL.len(), &extra);
        }
    }
    Ok(out)
}

pub(crate) fn schema_xml(app: &Application, report: &str) -> Result<Option<Vec<u8>>, QueryError> {
    if let Some(ext) = super::extmd::active_ext().filter(|e| e.name == report) {
        return Ok(ext.main_dcs_xml.clone());
    }
    let cfg = &app.model().config;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Report && o.name == report)
        .ok_or_else(|| refuse(format!("no report {report}")))?;
    let Some(id) = o
        .props
        .iter()
        .find(|p| p.name == "MainDataCompositionSchema")
        .and_then(|p| match &p.value {
            md_model::Value::Ref(r) => r.id,
            _ => None,
        })
    else {
        return Ok(None);
    };
    let body = app
        .options()
        .templates
        .as_ref()
        .ok_or_else(|| refuse("the bodies of the templates"))?
        .read(id, false)
        .map_err(refuse)?
        .ok_or_else(|| refuse("the body of the main schema"))?;
    body.files
        .iter()
        .find(|(n, _)| n == "Template.xml")
        .map(|(_, b)| Some(b.clone()))
        .ok_or_else(|| refuse("the main schema without Template.xml"))
}

pub(crate) fn variants(
    app: &Application,
    report: &str,
) -> Result<Option<Vec<(String, String)>>, QueryError> {
    let Some(xml) = schema_xml(app, report)? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&xml).map_err(|_| refuse("the schema is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = xml_tree::parse(text).map_err(|e| refuse(format!("the schema: {e}")))?;
    let mut out = Vec::new();
    for v in doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "settingsVariant")
    {
        let kid = |name: &str| v.children().find(|c| c.tag_name().name() == name);
        let name = kid("name").and_then(|n| n.text()).unwrap_or("").to_string();
        let presentation = kid("presentation")
            .map(|p| {
                p.descendants()
                    .find(|c| c.tag_name().name() == "content")
                    .and_then(|c| c.text())
                    .or_else(|| p.text())
                    .unwrap_or("")
                    .to_string()
            })
            .unwrap_or_default();
        out.push((name, presentation));
    }
    Ok(Some(out))
}

pub(crate) struct ParameterInfo {
    pub(crate) title: String,
    pub(crate) always: bool,
    pub(crate) mark: bool,
}

pub(crate) fn parameter_info(xml: &[u8], name: &str) -> Result<Option<ParameterInfo>, QueryError> {
    let text = std::str::from_utf8(xml).map_err(|_| refuse("the schema is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = xml_tree::parse(text).map_err(|e| refuse(format!("the schema: {e}")))?;
    let Some(p) = doc.root_element().children().find(|c| {
        c.is_element()
            && c.tag_name().name() == "parameter"
            && c.children()
                .find(|n| n.tag_name().name() == "name")
                .and_then(|n| n.text())
                == Some(name)
    }) else {
        return Ok(None);
    };
    let child = |n: &str| {
        p.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
    };
    let title = child("title")
        .and_then(title_text)
        .unwrap_or_else(|| name_to_synonym(name));
    Ok(Some(ParameterInfo {
        title,
        always: child("use").and_then(|u| u.text()) == Some("Always"),
        mark: child("denyIncompleteValues").and_then(|u| u.text()) == Some("true"),
    }))
}

const EMPTY: &str =
    "<ccd xsi:type=\"DCSAvailableSettingsInfoCache\"><item><setupObject/><item/></item></ccd>";

pub(crate) fn params_with(
    cfg: Option<&Configuration>,
    app: Option<&Application>,
    xml: &[u8],
) -> Result<String, QueryError> {
    let text = std::str::from_utf8(xml).map_err(|_| refuse("the schema is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = xml_tree::parse(text).map_err(|e| refuse(format!("the schema: {e}")))?;
    let mut out =
        String::from("<ccd xsi:type=\"DCSAvailableSettingsInfoCache\"><item><setupObject/>");
    let parameters: Vec<_> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "parameter")
        .collect();
    if parameters.is_empty() {
        out.push_str("<item/>");
    } else {
        out.push_str("<item>");
        for p in parameters {
            let child = |name: &str| {
                p.children()
                    .find(|c| c.is_element() && c.tag_name().name() == name)
            };
            for c in p.children().filter(|c| c.is_element()) {
                let n = c.tag_name().name();
                if !matches!(
                    n,
                    "name"
                        | "title"
                        | "valueType"
                        | "value"
                        | "useRestriction"
                        | "expression"
                        | "availableValue"
                        | "valueListAllowed"
                        | "inputParameters"
                        | "denyIncompleteValues"
                        | "use"
                        | "availableAsField"
                ) {
                    return Err(refuse(format!("a parameter with {n}")));
                }
            }
            let name = child("name")
                .and_then(|n| n.text())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| refuse("a parameter without a name"))?;
            let title = child("title")
                .and_then(title_text)
                .unwrap_or_else(|| name_to_synonym(name));
            let ty = child("valueType");

            out.push_str("<parameter><dataPathInt>");
            escape(name, &mut out);
            out.push_str("</dataPathInt><dataPathRus/><title>");
            escape(&title, &mut out);
            out.push_str("</title>");

            write_value_type(ty, "valueType", XmlNsMode::Ccd, &mut out)?;

            let avail_inner = build_available_values_inner(p, ty, cfg, app, XmlNsMode::Ccd)?;
            if let Some(av) = &avail_inner {
                out.push_str("<availableValue>");
                out.push_str(av);
                out.push_str("</availableValue>");
            }

            let value_list_allowed = child("valueListAllowed")
                .and_then(|u| u.text())
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("true"));
            let raw_values: Vec<_> = p
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "value")
                .collect();
            let saw_value = !raw_values.is_empty();
            enum Folded {
                Single(ParamVal),
                List(Vec<ParamVal>),
            }
            let mut folded = Folded::Single(ParamVal::Undefined);
            for vn in raw_values {
                let pv = parse_xml_param_val(vn, cfg, app)?;
                folded = match folded {
                    Folded::Single(ParamVal::Undefined) => Folded::Single(pv),
                    Folded::Single(prev) => Folded::List(vec![prev, pv]),
                    Folded::List(mut items) => {
                        items.push(pv);
                        Folded::List(items)
                    }
                };
            }
            if value_list_allowed {
                folded = match folded {
                    Folded::Single(_) if !saw_value => Folded::List(Vec::new()),
                    Folded::Single(v) => Folded::List(vec![v]),
                    Folded::List(items) => Folded::List(items),
                };
            } else if matches!(folded, Folded::Single(ParamVal::Undefined)) {
                folded = Folded::Single(default_value_for_type_domain(cfg, ty));
            }
            match folded {
                Folded::List(items) => {
                    let (vl_ty, vl_av) = if value_list_allowed {
                        (ty, avail_inner.as_deref())
                    } else {
                        (None, None)
                    };
                    write_value_list_value(
                        "defaultValue",
                        vl_ty,
                        vl_av,
                        &items,
                        XmlNsMode::Ccd,
                        &mut out,
                    )?;
                }
                Folded::Single(v) => {
                    v.write_as("defaultValue", XmlNsMode::Ccd, &mut out);
                }
            }

            if value_list_allowed {
                out.push_str("<valueListAllowed>true</valueListAllowed>");
            }

            if child("useRestriction")
                .and_then(|u| u.text())
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("true"))
            {
                out.push_str("<visible>false</visible>");
            }

            if let Some(ip_node) = child("inputParameters") {
                let ip = parse_input_params(ip_node, cfg, app, XmlNsMode::Ccd)?;
                ip.write_xml(&mut out);
            }

            if child("denyIncompleteValues")
                .and_then(|u| u.text())
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("true"))
            {
                out.push_str("<denyIncompleteValues>true</denyIncompleteValues>");
            }

            match child("use").and_then(|u| u.text()).map(str::trim) {
                None | Some("Auto") | Some("") => {}
                Some("Always") => out.push_str("<use>Always</use>"),
                Some(other) => {
                    return Err(refuse(format!("the parameter {name} with use {other}")));
                }
            }

            out.push_str("</parameter>");
        }
        out.push_str("</item>");
    }
    out.push_str("</item></ccd>");
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UfType {
    Str {
        len: u32,
        fixed: bool,
    },
    Num {
        digits: u32,
        fraction: u32,
        nonnegative: bool,
    },
    Date(String),
    Bool,
    Ref(String),
    Uuid,
    Binary(u32),
    SysEnum(String),
    Other(String),
}

struct SchemaParam {
    name: String,
    title: String,
    types: Vec<UfType>,
}

fn schema_params_for_uf(schema: &[u8]) -> Vec<SchemaParam> {
    let Ok(text) = std::str::from_utf8(schema) else {
        return Vec::new();
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "parameter")
    {
        let child = |n: &str| {
            p.children()
                .find(|c| c.is_element() && c.tag_name().name() == n)
        };
        let Some(name) = child("name").and_then(|n| n.text()).map(str::trim) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let title = child("title")
            .and_then(title_text)
            .unwrap_or_else(|| name.to_string());
        let types = child("valueType")
            .map(uf_types_from_xml)
            .unwrap_or_default();
        out.push(SchemaParam {
            name: name.to_string(),
            title,
            types,
        });
    }
    out
}

fn uf_types_from_xml(vt: roxmltree::Node) -> Vec<UfType> {
    let child = |n: &str| {
        vt.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
    };
    fn child_text<'a>(p: roxmltree::Node<'a, 'a>, n: &str) -> &'a str {
        p.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
            .and_then(|c| c.text())
            .map(str::trim)
            .unwrap_or("")
    }
    let mut out = Vec::new();
    for t in vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
    {
        let Some(raw) = t.text().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let (prefix, local) = raw.split_once(':').unwrap_or(("", raw));
        let ns = if prefix.is_empty() {
            None
        } else {
            t.lookup_namespace_uri(Some(prefix))
        };
        if raw == "xs:dateTime" || local == "dateTime" {
            let fr = child("DateQualifiers")
                .map(|dq| child_text(dq, "DateFractions"))
                .filter(|s| !s.is_empty())
                .unwrap_or("DateTime")
                .to_string();
            push_uf_type(&mut out, UfType::Date(fr));
        } else if raw == "xs:decimal" || local == "decimal" {
            let (digits, fraction, nonnegative) = if let Some(nq) = child("NumberQualifiers") {
                (
                    child_text(nq, "Digits").parse().unwrap_or(0),
                    child_text(nq, "FractionDigits").parse().unwrap_or(0),
                    child_text(nq, "AllowedSign") == "Nonnegative",
                )
            } else {
                (0, 0, false)
            };
            push_uf_type(
                &mut out,
                UfType::Num {
                    digits,
                    fraction,
                    nonnegative,
                },
            );
        } else if raw == "xs:boolean" || local == "boolean" {
            push_uf_type(&mut out, UfType::Bool);
        } else if raw == "xs:string" || local == "string" {
            let (len, fixed) = if let Some(sq) = child("StringQualifiers") {
                (
                    child_text(sq, "Length").parse().unwrap_or(0),
                    child_text(sq, "AllowedLength") == "Fixed",
                )
            } else {
                (0, false)
            };
            push_uf_type(&mut out, UfType::Str { len, fixed });
        } else if raw == "xs:base64Binary" || local == "base64Binary" {
            push_uf_type(&mut out, UfType::Binary(0));
        } else if local == "UUID" {
            push_uf_type(&mut out, UfType::Uuid);
        } else if ns == Some(CURRENT_CONFIG) || local.contains("Ref.") {
            push_uf_type(&mut out, UfType::Ref(local.to_string()));
        } else {
            push_uf_type(&mut out, UfType::Other(raw.to_string()));
        }
    }
    out
}

fn uf_types_from_kind(kind: &Kind) -> Vec<UfType> {
    match kind {
        Kind::Str(len) => vec![UfType::Str {
            len: *len,
            fixed: false,
        }],
        Kind::FixedStr(len) => vec![UfType::Str {
            len: *len,
            fixed: true,
        }],
        Kind::Num {
            digits,
            fraction,
            nonnegative,
        } => vec![UfType::Num {
            digits: *digits,
            fraction: *fraction,
            nonnegative: *nonnegative,
        }],
        Kind::Date(fr) => vec![UfType::Date((*fr).to_string())],
        Kind::Bool => vec![UfType::Bool],
        Kind::Ref(r) => vec![UfType::Ref(r.clone())],
        Kind::Refs(rs) => rs.iter().map(|r| UfType::Ref(r.clone())).collect(),
        Kind::RefOrFixedStr(r, len) => vec![
            UfType::Ref(r.clone()),
            UfType::Str {
                len: *len,
                fixed: true,
            },
        ],
        Kind::Uuid => vec![UfType::Uuid],
        Kind::RecordType => vec![UfType::SysEnum("ent:AccumulationRecordType".to_string())],
        Kind::PointInTime => vec![UfType::Other("ent:PointOfTime".to_string())],
        Kind::Mixed(m) => m
            .types
            .iter()
            .map(|t| match t.as_str() {
                "xs:boolean" => UfType::Bool,
                "xs:string" => {
                    let (len, fixed) = m.string.unwrap_or_default();
                    UfType::Str { len, fixed }
                }
                "xs:decimal" => {
                    let (digits, fraction, nonnegative) = m.number.unwrap_or_default();
                    UfType::Num {
                        digits,
                        fraction,
                        nonnegative,
                    }
                }
                "xs:dateTime" => UfType::Date(m.date.unwrap_or("DateTime").to_string()),
                r => UfType::Ref(r.to_string()),
            })
            .collect(),
        Kind::DocType(_) | Kind::Table | Kind::Characteristic(_) => Vec::new(),
    }
}

fn push_uf_type(list: &mut Vec<UfType>, ty: UfType) {
    match &ty {
        UfType::Str { len, fixed } => {
            if let Some(UfType::Str { len: el, fixed: ef }) =
                list.iter_mut().find(|x| matches!(x, UfType::Str { .. }))
            {
                if *el == 0 || *len == 0 {
                    *el = 0;
                    *ef = false;
                } else {
                    *el = (*el).max(*len);
                    *ef = *ef && *fixed;
                }
                return;
            }
        }
        UfType::Num {
            digits,
            fraction,
            nonnegative,
        } => {
            if let Some(UfType::Num {
                digits: ed,
                fraction: ef,
                nonnegative: en,
            }) = list.iter_mut().find(|x| matches!(x, UfType::Num { .. }))
            {
                if *ed == 0 || *digits == 0 {
                    *ed = 0;
                } else {
                    *ed = (*ed).max(*digits);
                }
                *ef = (*ef).max(*fraction);
                *en = *en && *nonnegative;
                return;
            }
        }
        UfType::Date(fr) => {
            if let Some(UfType::Date(ef)) = list.iter_mut().find(|x| matches!(x, UfType::Date(_))) {
                if ef != fr {
                    *ef = "DateTime".to_string();
                }
                return;
            }
        }
        _ => {
            if list.contains(&ty) {
                return;
            }
        }
    }
    list.push(ty);
}

fn merge_uf_types(mut a: Vec<UfType>, b: Vec<UfType>) -> Vec<UfType> {
    for t in b {
        push_uf_type(&mut a, t);
    }
    a
}

fn uf_compare_kinds(types: &[UfType]) -> u32 {
    if types
        .iter()
        .any(|t| matches!(t, UfType::Str { len: 0, .. }))
    {
        return 1_033_280;
    }
    if types.is_empty() {
        return 1_048_575;
    }
    let mut mask = 0u32;
    for t in types {
        match t {
            UfType::Binary(0) => return 0,
            UfType::Ref(_) => mask |= 64_387,
            UfType::Date(_) | UfType::Num { .. } | UfType::SysEnum(_) => mask |= 51_391,
            UfType::Bool => mask |= 49_155,
            UfType::Str { .. } => mask |= 1_035_519,
            UfType::Binary(_) | UfType::Uuid => mask |= 51_331,
            UfType::Other(_) => {}
        }
    }
    mask
}

fn write_uf_value_type(types: &[UfType], out: &mut String) {
    if types.is_empty() {
        return;
    }
    out.push_str("<valueType>");
    for t in types {
        match t {
            UfType::Date(fr) => {
                out.push_str("<v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>");
                escape(fr, out);
                out.push_str("</v8:DateFractions></v8:DateQualifiers>");
            }
            UfType::Num {
                digits,
                fraction,
                nonnegative,
            } => {
                let sign = if *nonnegative { "Nonnegative" } else { "Any" };
                out.push_str(&format!(
                    "<v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>{digits}</v8:Digits>\
                     <v8:FractionDigits>{fraction}</v8:FractionDigits><v8:AllowedSign>{sign}</v8:AllowedSign></v8:NumberQualifiers>"
                ));
            }
            UfType::Bool => {
                out.push_str("<v8:Type>xs:boolean</v8:Type>");
            }
            UfType::Str { len, fixed } => {
                let allowed = if *fixed { "Fixed" } else { "Variable" };
                out.push_str(&format!(
                    "<v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>{len}</v8:Length>\
                     <v8:AllowedLength>{allowed}</v8:AllowedLength></v8:StringQualifiers>"
                ));
            }
            UfType::Ref(r) => {
                out.push_str("<v8:Type>cfg:");
                escape(r, out);
                out.push_str("</v8:Type>");
            }
            UfType::Uuid => {
                out.push_str("<v8:Type>v8:UUID</v8:Type>");
            }
            UfType::Binary(_) => {
                out.push_str("<v8:Type>xs:base64Binary</v8:Type>");
            }
            UfType::SysEnum(name) | UfType::Other(name) => {
                out.push_str("<v8:Type>");
                escape(name, out);
                out.push_str("</v8:Type>");
            }
        }
    }
    out.push_str("</valueType>");
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn format_pres_ident(s: &str) -> String {
    if is_valid_ident(s) {
        s.to_string()
    } else {
        format!("[{s}]")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UfTok {
    Ident(String),
    Bracket(String),
    Param(String),
    Number(String),
    Str(String),
    Dot,
    Comma,
    LParen,
    RParen,
    Op(String),
}

fn tokenize_uf(input: &str) -> Result<Vec<UfTok>, ()> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '.' => {
                out.push(UfTok::Dot);
                i += 1;
            }
            ',' => {
                out.push(UfTok::Comma);
                i += 1;
            }
            '(' => {
                out.push(UfTok::LParen);
                i += 1;
            }
            ')' => {
                out.push(UfTok::RParen);
                i += 1;
            }
            '+' | '-' | '*' | '/' | '=' => {
                out.push(UfTok::Op(c.to_string()));
                i += 1;
            }
            '<' => {
                if chars.get(i + 1) == Some(&'>') {
                    out.push(UfTok::Op("<>".to_string()));
                    i += 2;
                } else if chars.get(i + 1) == Some(&'=') {
                    out.push(UfTok::Op("<=".to_string()));
                    i += 2;
                } else {
                    out.push(UfTok::Op("<".to_string()));
                    i += 1;
                }
            }
            '>' => {
                if chars.get(i + 1) == Some(&'=') {
                    out.push(UfTok::Op(">=".to_string()));
                    i += 2;
                } else {
                    out.push(UfTok::Op(">".to_string()));
                    i += 1;
                }
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while let Some(&ch) = chars.get(i) {
                    if ch == '"' {
                        if chars.get(i + 1) == Some(&'"') {
                            s.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            closed = true;
                            break;
                        }
                    } else {
                        s.push(ch);
                        i += 1;
                    }
                }
                if !closed {
                    return Err(());
                }
                out.push(UfTok::Str(s));
            }
            '[' => {
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while let Some(&ch) = chars.get(i) {
                    if ch == ']' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                if !closed || s.is_empty() {
                    return Err(());
                }
                out.push(UfTok::Bracket(s));
            }
            '&' => {
                i += 1;
                let mut s = String::new();
                if chars.get(i) == Some(&'[') {
                    i += 1;
                    let mut closed = false;
                    while let Some(&ch) = chars.get(i) {
                        if ch == ']' {
                            i += 1;
                            closed = true;
                            break;
                        }
                        s.push(ch);
                        i += 1;
                    }
                    if !closed || s.is_empty() {
                        return Err(());
                    }
                } else {
                    while let Some(&ch) = chars.get(i) {
                        if ch.is_alphanumeric() || ch == '_' {
                            s.push(ch);
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    if s.is_empty() {
                        return Err(());
                    }
                }
                out.push(UfTok::Param(s));
            }
            d if d.is_ascii_digit() => {
                let mut s = String::new();
                let mut seen_dot = false;
                while let Some(&ch) = chars.get(i) {
                    if ch.is_ascii_digit() {
                        s.push(ch);
                        i += 1;
                    } else if ch == '.'
                        && !seen_dot
                        && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                    {
                        seen_dot = true;
                        s.push('.');
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(UfTok::Number(s));
            }
            a if a.is_alphabetic() || a == '_' => {
                let mut s = String::new();
                while let Some(&ch) = chars.get(i) {
                    if ch.is_alphanumeric() || ch == '_' {
                        s.push(ch);
                        i += 1;
                    } else {
                        break;
                    }
                }
                out.push(UfTok::Ident(s));
            }
            _ => return Err(()),
        }
    }
    Ok(out)
}

struct EvalExpr {
    norm: String,
    pres: String,
    types: Vec<UfType>,
    has_agg: bool,
}

struct UfParser<'a> {
    cfg: &'a Configuration,
    fields: &'a [Field],
    params: &'a [SchemaParam],
    toks: &'a [UfTok],
    pos: usize,
    depth: usize,
}

fn kw(s: &str, ru: &str, en: &str) -> bool {
    let f = bsl_prim::fold_name(s);
    f == bsl_prim::fold_name(ru) || f == bsl_prim::fold_name(en)
}

fn is_agg_fn(name: &str) -> bool {
    let f = bsl_prim::fold_name(name);
    [
        "сумма",
        "sum",
        "количество",
        "count",
        "количестворазличные",
        "countdistinct",
        "минимум",
        "min",
        "максимум",
        "max",
        "среднее",
        "avg",
        "любой",
        "any",
        "каждый",
        "every",
        "соединитьстроки",
        "joinstrings",
    ]
    .iter()
    .any(|k| f == *k)
}

impl<'a> UfParser<'a> {
    fn peek(&self) -> Option<&'a UfTok> {
        self.toks.get(self.pos)
    }

    fn peek_ident(&self, ru: &str, en: &str) -> bool {
        matches!(self.peek(), Some(UfTok::Ident(s)) if kw(s, ru, en))
    }

    fn bump(&mut self) -> Option<&'a UfTok> {
        let t = self.toks.get(self.pos)?;
        self.pos += 1;
        Some(t)
    }

    fn inner(&mut self, read: fn(&mut Self) -> Result<EvalExpr, ()>) -> Result<EvalExpr, ()> {
        if self.depth >= super::report_fields::MAX_EXPRESSION_DEPTH {
            return Err(());
        }
        self.depth += 1;
        let read = read(self);
        self.depth -= 1;
        read
    }

    fn parse_or(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_and()?;
        while self.peek_ident("ИЛИ", "OR") {
            let Some(UfTok::Ident(op)) = self.bump() else {
                return Err(());
            };
            let rhs = self.parse_and()?;
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types: vec![UfType::Bool],
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_not()?;
        while self.peek_ident("И", "AND") {
            let Some(UfTok::Ident(op)) = self.bump() else {
                return Err(());
            };
            let rhs = self.parse_not()?;
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types: vec![UfType::Bool],
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_not(&mut self) -> Result<EvalExpr, ()> {
        if self.peek_ident("НЕ", "NOT") {
            let Some(UfTok::Ident(op)) = self.bump() else {
                return Err(());
            };
            let rhs = self.inner(Self::parse_not)?;
            return Ok(EvalExpr {
                norm: format!("{op} {}", rhs.norm),
                pres: format!("{op} {}", rhs.pres),
                types: vec![UfType::Bool],
                has_agg: rhs.has_agg,
            });
        }
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_add()?;
        loop {
            if let Some(UfTok::Op(op)) = self.peek()
                && matches!(op.as_str(), "=" | "<>" | "<" | "<=" | ">" | ">=")
            {
                let op = op.clone();
                self.bump();
                let rhs = self.parse_add()?;
                lhs = EvalExpr {
                    norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                    pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                    types: vec![UfType::Bool],
                    has_agg: lhs.has_agg || rhs.has_agg,
                };
            } else if self.peek_ident("ПОДОБНО", "LIKE") {
                let Some(UfTok::Ident(op)) = self.bump() else {
                    return Err(());
                };
                let rhs = self.parse_add()?;
                lhs = EvalExpr {
                    norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                    pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                    types: vec![UfType::Bool],
                    has_agg: lhs.has_agg || rhs.has_agg,
                };
            } else if self.peek_ident("ЕСТЬ", "IS") {
                let Some(UfTok::Ident(is_kw)) = self.bump() else {
                    return Err(());
                };
                let not_kw = if self.peek_ident("НЕ", "NOT") {
                    match self.bump() {
                        Some(UfTok::Ident(s)) => Some(s.as_str()),
                        _ => None,
                    }
                } else {
                    None
                };
                if !self.peek_ident("NULL", "NULL") {
                    return Err(());
                }
                let Some(UfTok::Ident(null_kw)) = self.bump() else {
                    return Err(());
                };
                let suffix = match not_kw {
                    Some(n) => format!("{is_kw} {n} {null_kw}"),
                    None => format!("{is_kw} {null_kw}"),
                };
                lhs = EvalExpr {
                    norm: format!("{} {suffix}", lhs.norm),
                    pres: format!("{} {suffix}", lhs.pres),
                    types: vec![UfType::Bool],
                    has_agg: lhs.has_agg,
                };
            } else {
                break;
            }
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_mul()?;
        while let Some(UfTok::Op(op)) = self.peek()
            && matches!(op.as_str(), "+" | "-")
        {
            let op = op.clone();
            self.bump();
            let rhs = self.parse_mul()?;
            let types = if op == "+"
                && lhs.types.iter().all(|t| matches!(t, UfType::Str { .. }))
                && rhs.types.iter().all(|t| matches!(t, UfType::Str { .. }))
                && !lhs.types.is_empty()
                && !rhs.types.is_empty()
            {
                vec![UfType::Str {
                    len: 0,
                    fixed: false,
                }]
            } else {
                vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }]
            };
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types,
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<EvalExpr, ()> {
        let mut lhs = self.parse_unary()?;
        while let Some(UfTok::Op(op)) = self.peek()
            && matches!(op.as_str(), "*" | "/")
        {
            let op = op.clone();
            self.bump();
            let rhs = self.parse_unary()?;
            lhs = EvalExpr {
                norm: format!("{} {op} {}", lhs.norm, rhs.norm),
                pres: format!("{} {op} {}", lhs.pres, rhs.pres),
                types: vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }],
                has_agg: lhs.has_agg || rhs.has_agg,
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<EvalExpr, ()> {
        if let Some(UfTok::Op(op)) = self.peek()
            && matches!(op.as_str(), "+" | "-")
        {
            let op = op.clone();
            self.bump();
            let rhs = self.inner(Self::parse_unary)?;
            return Ok(EvalExpr {
                norm: format!("{op}{}", rhs.norm),
                pres: format!("{op}{}", rhs.pres),
                types: vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }],
                has_agg: rhs.has_agg,
            });
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<EvalExpr, ()> {
        match self.peek() {
            Some(UfTok::LParen) => {
                self.bump();
                let inner = self.inner(Self::parse_or)?;
                if self.bump() != Some(&UfTok::RParen) {
                    return Err(());
                }
                Ok(EvalExpr {
                    norm: format!("({})", inner.norm),
                    pres: format!("({})", inner.pres),
                    types: inner.types,
                    has_agg: inner.has_agg,
                })
            }
            Some(UfTok::Number(n)) => {
                let n = n.clone();
                self.bump();
                let (digits, fraction) = match n.split_once('.') {
                    Some((i, f)) => ((i.len() + f.len()) as u32, f.len() as u32),
                    None => (n.len() as u32, 0),
                };
                Ok(EvalExpr {
                    norm: n.clone(),
                    pres: n,
                    types: vec![UfType::Num {
                        digits,
                        fraction,
                        nonnegative: true,
                    }],
                    has_agg: false,
                })
            }
            Some(UfTok::Str(s)) => {
                let s = s.clone();
                self.bump();
                let quoted = format!("\"{}\"", s.replace('"', "\"\""));
                Ok(EvalExpr {
                    norm: quoted.clone(),
                    pres: quoted,
                    types: vec![UfType::Str {
                        len: s.chars().count() as u32,
                        fixed: false,
                    }],
                    has_agg: false,
                })
            }
            Some(UfTok::Param(name)) => {
                let name = name.clone();
                self.bump();
                let p = self
                    .params
                    .iter()
                    .find(|p| bsl_prim::fold_name(&p.name) == bsl_prim::fold_name(&name))
                    .ok_or(())?;
                Ok(EvalExpr {
                    norm: format!("&{}", p.name),
                    pres: format!("&{}", format_pres_ident(&p.title)),
                    types: p.types.clone(),
                    has_agg: false,
                })
            }
            Some(UfTok::Ident(s)) if kw(s, "ВЫБОР", "CASE") => self.parse_case(),
            Some(UfTok::Ident(s)) if kw(s, "ИСТИНА", "TRUE") || kw(s, "ЛОЖЬ", "FALSE") => {
                let s = s.clone();
                self.bump();
                Ok(EvalExpr {
                    norm: s.clone(),
                    pres: s,
                    types: vec![UfType::Bool],
                    has_agg: false,
                })
            }
            Some(UfTok::Ident(s))
                if kw(s, "NULL", "NULL") || kw(s, "НЕОПРЕДЕЛЕНО", "UNDEFINED") =>
            {
                let s = s.clone();
                self.bump();
                Ok(EvalExpr {
                    norm: s.clone(),
                    pres: s,
                    types: Vec::new(),
                    has_agg: false,
                })
            }
            Some(UfTok::Ident(_)) if self.toks.get(self.pos + 1) == Some(&UfTok::LParen) => {
                self.parse_call()
            }
            Some(UfTok::Ident(_) | UfTok::Bracket(_)) => self.parse_field_path(),
            _ => Err(()),
        }
    }

    fn parse_case(&mut self) -> Result<EvalExpr, ()> {
        let Some(UfTok::Ident(case_kw)) = self.bump() else {
            return Err(());
        };
        let mut norm = case_kw.clone();
        let mut pres = case_kw.clone();
        let mut types = Vec::new();
        let mut has_agg = false;
        let mut saw_when = false;
        while self.peek_ident("КОГДА", "WHEN") {
            saw_when = true;
            let Some(UfTok::Ident(when_kw)) = self.bump() else {
                return Err(());
            };
            let cond = self.inner(Self::parse_or)?;
            if !self.peek_ident("ТОГДА", "THEN") {
                return Err(());
            }
            let Some(UfTok::Ident(then_kw)) = self.bump() else {
                return Err(());
            };
            let val = self.inner(Self::parse_or)?;
            has_agg = has_agg || cond.has_agg || val.has_agg;
            types = merge_uf_types(types, val.types);
            norm.push_str(&format!(" {when_kw} {} {then_kw} {}", cond.norm, val.norm));
            pres.push_str(&format!(" {when_kw} {} {then_kw} {}", cond.pres, val.pres));
        }
        if !saw_when {
            return Err(());
        }
        if self.peek_ident("ИНАЧЕ", "ELSE") {
            let Some(UfTok::Ident(else_kw)) = self.bump() else {
                return Err(());
            };
            let val = self.inner(Self::parse_or)?;
            has_agg = has_agg || val.has_agg;
            types = merge_uf_types(types, val.types);
            norm.push_str(&format!(" {else_kw} {}", val.norm));
            pres.push_str(&format!(" {else_kw} {}", val.pres));
        }
        if !self.peek_ident("КОНЕЦ", "END") {
            return Err(());
        }
        let Some(UfTok::Ident(end_kw)) = self.bump() else {
            return Err(());
        };
        norm.push_str(&format!(" {end_kw}"));
        pres.push_str(&format!(" {end_kw}"));
        Ok(EvalExpr {
            norm,
            pres,
            types,
            has_agg,
        })
    }

    fn parse_call(&mut self) -> Result<EvalExpr, ()> {
        let Some(UfTok::Ident(name)) = self.bump() else {
            return Err(());
        };
        let name = name.clone();
        if self.bump() != Some(&UfTok::LParen) {
            return Err(());
        }
        let mut args = Vec::new();
        if self.peek() != Some(&UfTok::RParen) {
            loop {
                args.push(self.inner(Self::parse_or)?);
                if self.peek() == Some(&UfTok::Comma) {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        if self.bump() != Some(&UfTok::RParen) {
            return Err(());
        }
        let has_agg = is_agg_fn(&name) || args.iter().any(|a| a.has_agg);
        let norm_args: Vec<&str> = args.iter().map(|a| a.norm.as_str()).collect();
        let pres_args: Vec<&str> = args.iter().map(|a| a.pres.as_str()).collect();
        let f = bsl_prim::fold_name(&name);
        let types = match f.as_str() {
            "сумма" | "sum" => {
                let frac = args
                    .first()
                    .and_then(|a| {
                        a.types.iter().find_map(|t| match t {
                            UfType::Num { fraction, .. } => Some(*fraction),
                            _ => None,
                        })
                    })
                    .unwrap_or(0);
                vec![UfType::Num {
                    digits: 38,
                    fraction: frac,
                    nonnegative: false,
                }]
            }
            "количество" | "count" | "количестворазличные" | "countdistinct" =>
            {
                vec![UfType::Num {
                    digits: 15,
                    fraction: 0,
                    nonnegative: false,
                }]
            }
            "среднее"
            | "avg"
            | "разностьдат"
            | "datediff"
            | "год"
            | "year"
            | "квартал"
            | "quarter"
            | "месяц"
            | "month"
            | "деньгода"
            | "dayofyear"
            | "день"
            | "day"
            | "деньнедели"
            | "weekday"
            | "неделя"
            | "week"
            | "час"
            | "hour"
            | "минута"
            | "minute"
            | "секунда"
            | "second" => {
                vec![UfType::Num {
                    digits: 0,
                    fraction: 0,
                    nonnegative: false,
                }]
            }
            "минимум" | "min" | "максимум" | "max" | "любой" | "any" => {
                args.first().map(|a| a.types.clone()).unwrap_or_default()
            }
            "естьnull" | "isnull" => {
                let mut merged = Vec::new();
                for a in &args {
                    merged = merge_uf_types(merged, a.types.clone());
                }
                merged
            }
            "строка"
            | "string"
            | "подстрока"
            | "substring"
            | "представление"
            | "presentation"
            | "соединитьстроки"
            | "joinstrings" => vec![UfType::Str {
                len: 0,
                fixed: false,
            }],
            "началопериода"
            | "beginofperiod"
            | "конецпериода"
            | "endofperiod"
            | "добавитькдате"
            | "dateadd"
            | "датавремя"
            | "datetime" => {
                vec![UfType::Date("DateTime".to_string())]
            }
            "каждый" | "every" => vec![UfType::Bool],
            _ => Vec::new(),
        };
        Ok(EvalExpr {
            norm: format!("{name}({})", norm_args.join(", ")),
            pres: format!("{name}({})", pres_args.join(", ")),
            types,
            has_agg,
        })
    }

    fn parse_field_path(&mut self) -> Result<EvalExpr, ()> {
        let mut segs = Vec::new();
        match self.bump() {
            Some(UfTok::Ident(s) | UfTok::Bracket(s)) => segs.push(s.clone()),
            _ => return Err(()),
        }
        while self.peek() == Some(&UfTok::Dot) {
            self.bump();
            match self.bump() {
                Some(UfTok::Ident(s) | UfTok::Bracket(s)) => segs.push(s.clone()),
                _ => return Err(()),
            }
        }
        let path = segs.join(".");
        if let Ok(Some(resolved)) =
            super::dcs::resolve_field_path(self.cfg, None, self.fields, &path)
        {
            let norm = resolved.int.clone();
            let pres = resolved
                .title
                .split('.')
                .map(format_pres_ident)
                .collect::<Vec<_>>()
                .join(".");
            return Ok(EvalExpr {
                norm,
                pres,
                types: uf_types_from_kind(&resolved.kind),
                has_agg: false,
            });
        }
        if let Some((base, _)) = super::dcs::parse_date_folder_suffix(&path)
            && let Ok(Some(resolved)) =
                super::dcs::resolve_field_path(self.cfg, None, self.fields, base)
            && let Kind::Date(fr) = resolved.kind
        {
            return Ok(EvalExpr {
                norm: path.clone(),
                pres: path
                    .split('.')
                    .map(format_pres_ident)
                    .collect::<Vec<_>>()
                    .join("."),
                types: vec![UfType::Date(fr.to_string())],
                has_agg: false,
            });
        }
        Err(())
    }
}

fn eval_uf_expr(
    cfg: &Configuration,
    fields: &[Field],
    params: &[SchemaParam],
    expr: &str,
) -> Result<EvalExpr, ()> {
    if expr.trim().is_empty() {
        return Ok(EvalExpr {
            norm: String::new(),
            pres: String::new(),
            types: Vec::new(),
            has_agg: false,
        });
    }
    let toks = tokenize_uf(expr)?;
    if toks.is_empty() {
        return Ok(EvalExpr {
            norm: String::new(),
            pres: String::new(),
            types: Vec::new(),
            has_agg: false,
        });
    }
    let mut parser = UfParser {
        cfg,
        fields,
        params,
        toks: &toks,
        pos: 0,
        depth: 0,
    };
    let res = parser.parse_or()?;
    if parser.pos != toks.len() {
        return Err(());
    }
    Ok(res)
}

pub(crate) fn user_field_infos(
    cfg: &Configuration,
    schema: &[u8],
    user_fields: &[UserFieldExpr],
) -> String {
    let fields = super::report_fields::available_fields(cfg, schema).unwrap_or_default();
    let schema_params = schema_params_for_uf(schema);
    let mut out = String::new();
    for uf in user_fields {
        let detail = eval_uf_expr(cfg, &fields, &schema_params, &uf.detail_expression);
        let total = eval_uf_expr(cfg, &fields, &schema_params, &uf.total_expression);
        out.push_str("<userFieldInfo>");
        match (detail, total) {
            (Ok(d), Ok(t)) => {
                if !d.norm.is_empty() {
                    out.push_str("<expression>");
                    escape(&d.norm, &mut out);
                    out.push_str("</expression>");
                }
                if !d.pres.is_empty() {
                    out.push_str("<presentationExpression>");
                    escape(&d.pres, &mut out);
                    out.push_str("</presentationExpression>");
                }
                if !t.norm.is_empty() {
                    out.push_str("<totalExpression>");
                    escape(&t.norm, &mut out);
                    out.push_str("</totalExpression>");
                }
                if !t.pres.is_empty() {
                    out.push_str("<totalPresentationExpression>");
                    escape(&t.pres, &mut out);
                    out.push_str("</totalPresentationExpression>");
                }
                let merged = merge_uf_types(d.types, t.types);
                write_uf_value_type(&merged, &mut out);
                let is_resource = d.has_agg || t.has_agg || !t.norm.is_empty();
                if is_resource {
                    out.push_str("<isResource>true</isResource>");
                }
                let cmp = uf_compare_kinds(&merged);
                if cmp != 0 {
                    out.push_str(&format!(
                        "<availableCompareKinds>{cmp}</availableCompareKinds>"
                    ));
                }
            }
            _ => {
                if !uf.detail_expression.is_empty() {
                    out.push_str("<expression>");
                    escape(&uf.detail_expression, &mut out);
                    out.push_str("</expression>");
                }
                if !uf.total_expression.is_empty() {
                    out.push_str("<totalExpression>");
                    escape(&uf.total_expression, &mut out);
                    out.push_str("</totalExpression>");
                }
                out.push_str("<valid>false</valid>");
            }
        }
        out.push_str("</userFieldInfo>");
    }
    out
}
