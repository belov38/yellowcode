use md_model::{ChildTag, Configuration, MdKind, MdObject, Value as MdValue};

use super::query::QueryError;
use super::xml::{escape, leaf, open};

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
#[path = "dlist_keyless.rs"]
pub(crate) mod keyless;
#[path = "dlist_optional.rs"]
pub(crate) mod optional;
const PERIOD_PARAMETER: &str = "<parameter><dataPathInt>Period</dataPathInt><dataPathRus>Период</dataPathRus>\
<title>Период</title><valueType><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime\
</v8:DateFractions></v8:DateQualifiers></valueType><defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00\
</defaultValue></parameter>";
const UI_NS: &str = " xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

#[derive(Debug, Default, Clone)]
pub(crate) struct ListAttr {
    pub(crate) main: bool,
    pub(crate) manual_query: bool,
    pub(crate) table_own: bool,
    pub(crate) main_table: Option<String>,
    pub(crate) query_text: Option<String>,
    pub(crate) declared: Vec<(String, String)>,
    pub(crate) use_always: Vec<String>,
    pub(crate) list_settings: Vec<Setting>,
    pub(crate) order_items: Vec<(String, String, String)>,
    pub(crate) order_unused: Vec<usize>,
    pub(crate) order_hidden: Vec<usize>,
    pub(crate) gone: Vec<String>,
    pub(crate) filter_fields: Vec<String>,
    pub(crate) group_items: Vec<GroupItem>,
    pub(crate) user_filter_items: Vec<UserFilterItem>,
    pub(crate) quick_items: Vec<UserFilterItem>,
    pub(crate) appearance: Vec<CellAppearance>,
    pub(crate) data_params: Vec<XmlDataParam>,
    pub(crate) schema_params: Vec<SchemaParam>,
    pub(crate) server_state_items: u32,
    pub(crate) code_values: Vec<(String, bsl_vm::Value)>,
    pub(crate) no_auto_fill: bool,
}

impl ListAttr {
    pub(super) fn named_query(&self) -> Option<String> {
        (self.query_text.as_deref()).map(|q| super::dlist_names::named(q, &self.declared))
    }

    pub(super) fn renamed_settings<'f>(
        &self,
        t: &MainTable,
        file: &'f [u8],
    ) -> std::borrow::Cow<'f, [u8]> {
        let standard = t.standard.iter().map(|(en, ru)| (*en, *ru));
        match super::dlist_names::renamed_settings(file, &self.declared, standard) {
            Some(new) if self.table_own || self.manual_query => new.into(),
            _ => file.into(),
        }
    }
}

fn schema_param_value(
    ex: &mut bsl_vm::Execution,
    sp: &SchemaParam,
) -> Result<Option<bsl_vm::Value>, QueryError> {
    let Some((ty, text)) = &sp.value else {
        return Ok(None);
    };
    let type_name = match ty.as_str() {
        "xs:dateTime" => "Дата",
        "xs:string" => "Строка",
        "xs:decimal" => "Число",
        "xs:boolean" => "Булево",
        other => {
            return Err(unobserved(format!(
                "the parameter {} of a dynamic list kept by the form with a value of the type {other}",
                sp.name
            )));
        }
    };
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let t = ex
        .call_global(
            "Тип",
            &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(type_name))],
        )
        .map_err(code)?;
    ex.call_global(
        "XMLЗначение",
        &mut [
            bsl_vm::Arg::Val(t),
            bsl_vm::Arg::Val(bsl_vm::Value::from(text.as_str())),
        ],
    )
    .map(Some)
    .map_err(code)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SchemaParam {
    pub(crate) name: String,
    pub(crate) value: Option<(String, String)>,
    pub(crate) use_restriction: bool,
    pub(crate) always: bool,
    pub(crate) title: String,
    pub(crate) value_type: String,
    pub(crate) type_names: Vec<String>,
    pub(crate) value_list: bool,
    pub(crate) value_absent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum XmlParamVal {
    Nil,
    Scalar {
        ty: String,
        text: String,
    },
    StandardBeginningDate {
        variant: String,
        date: String,
    },
    StandardPeriod {
        variant: String,
        start_date: String,
        end_date: String,
    },
    Expression(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmlDataParam {
    pub(crate) name: String,
    pub(crate) user_setting_id: Option<String>,
    pub(crate) used: bool,
    pub(crate) values: Vec<XmlParamVal>,
}

#[derive(Debug, Clone)]
pub(crate) struct ListDataParam {
    pub(crate) name: String,
    pub(crate) user_setting_id: Option<String>,
    pub(crate) used: bool,
    pub(crate) value: bsl_vm::Value,
    pub(crate) explicit_value: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct StashedOwnParams {
    pub(crate) form_settings: Vec<XmlDataParam>,
    pub(crate) runtime_settings: Vec<ListDataParam>,
    pub(crate) fixed: Vec<ListDataParam>,
}

std::thread_local! {
    static OPEN_LIST_PARAMS: std::cell::RefCell<
        std::collections::HashMap<(brace::Guid, String), StashedOwnParams>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) fn stash_open_list_params(
    form_id: brace::Guid,
    attr_name: &str,
    params: StashedOwnParams,
) {
    OPEN_LIST_PARAMS.with(|m| {
        m.borrow_mut()
            .insert((form_id, attr_name.to_string()), params);
    });
}

pub(crate) fn get_open_list_params(
    form_id: brace::Guid,
    attr_name: &str,
) -> Option<StashedOwnParams> {
    OPEN_LIST_PARAMS.with(|m| m.borrow().get(&(form_id, attr_name.to_string())).cloned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CellAppearance {
    pub(crate) fields: Vec<String>,
    pub(crate) left: String,
    pub(crate) right: AppearanceRight,
    pub(crate) color: String,
    pub(crate) hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppearanceRight {
    Any,
    DesignTime(String),
    Bool(bool),
    Text(String),
    Xml(String, String),
    List(Vec<(String, String)>),
}

impl CellAppearance {
    pub(crate) fn cas_inner(&self, out: &mut String) {
        if !self.color.is_empty() {
            out.push_str("<tc>");
            escape(&self.color, out);
            out.push_str("</tc>");
        }
        if self.hidden {
            out.push_str("<fv>false</fv>");
        }
    }
}

fn cell_appearance<'a, 'i>(p: roxmltree::Node<'a, 'i>) -> Option<Vec<CellAppearance>> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    fn elems<'a, 'i>(n: roxmltree::Node<'a, 'i>) -> Vec<roxmltree::Node<'a, 'i>> {
        n.children().filter(|c| c.is_element()).collect()
    }
    let local = |n: roxmltree::Node| -> String {
        let ty = n.attribute((XSI, "type")).unwrap_or("");
        ty.rsplit(':').next().unwrap_or(ty).to_string()
    };
    let text = |n: roxmltree::Node| n.text().map(str::trim).unwrap_or("").to_string();
    let mut out = Vec::new();
    for item in elems(p) {
        if matches!(item.tag_name().name(), "viewMode" | "userSettingID") {
            continue;
        }
        if item.tag_name().name() != "item" {
            return None;
        }
        let (mut fields, mut cmp, mut color) = (Vec::new(), None, None);
        for part in elems(item) {
            match part.tag_name().name() {
                "selection" => {
                    for f in elems(part) {
                        let [field] = elems(f)[..] else { return None };
                        if f.tag_name().name() != "item" || field.tag_name().name() != "field" {
                            return None;
                        }
                        fields.push(text(field));
                    }
                }
                "filter" => {
                    let [f] = elems(part)[..] else { return None };
                    if local(f) != "FilterItemComparison" {
                        return None;
                    }
                    let (mut left, mut equal, mut right) = (None, false, None);
                    for c in elems(f) {
                        match c.tag_name().name() {
                            "left" if local(c) == "Field" => left = Some(text(c)),
                            "comparisonType" => equal = text(c) == "Equal",
                            "right" if local(c) == "DesignTimeValue" => {
                                right = Some(text(c)).filter(|r| r.starts_with("Перечисление."));
                            }
                            _ => return None,
                        }
                    }
                    cmp = Some((left?, right.filter(|_| equal)?));
                }
                "appearance" => {
                    let [a] = elems(part)[..] else { return None };
                    if local(a) != "SettingsParameterValue" {
                        return None;
                    }
                    let (mut param, mut value) = (None, None);
                    for c in elems(a) {
                        match c.tag_name().name() {
                            "parameter" => param = Some(text(c)),
                            "value" if local(c) == "Color" => value = Some(text(c)),
                            _ => return None,
                        }
                    }
                    color = value.filter(|_| param.as_deref() == Some("ЦветТекста"));
                }
                _ => return None,
            }
        }
        let (left, right) = cmp?;
        if fields.is_empty() {
            return None;
        }
        out.push(CellAppearance {
            fields,
            left,
            right: AppearanceRight::DesignTime(right),
            color: color?,
            hidden: false,
        });
    }
    Some(out)
}

#[derive(Debug, Clone)]
pub(crate) struct GroupItem {
    pub(crate) fields: Vec<(String, String, String, String, bool)>,
    pub(crate) has_children: bool,
    pub(crate) used: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct UserFilterItem {
    pub(crate) field: String,
    pub(crate) comparison: String,
    pub(crate) presentation: Option<String>,
    pub(crate) user_setting_presentation: Option<String>,
    pub(crate) group: Option<&'static str>,
    pub(crate) shown: bool,
    pub(crate) top: bool,
}

fn quick_items(filter: roxmltree::Node, out: &mut Vec<UserFilterItem>) {
    for it in filter.children().filter(|c| c.tag_name().name() == "item") {
        let text = |n: &str| {
            (it.children().find(|c| c.tag_name().name() == n))
                .and_then(|c| c.text())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        if text("userSettingID").is_some() {
            let ty = it
                .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                .unwrap_or("");
            let group =
                ty.ends_with("FilterItemGroup")
                    .then(|| match text("groupType").as_deref() {
                        Some("OrGroup") => "Группа Или",
                        Some("NotGroup") => "Группа Не",
                        _ => "Группа И",
                    });
            let field = text("left").unwrap_or_default();
            let hidden = matches!(text("viewMode").as_deref(), Some("Normal" | "Inaccessible"));
            out.push(UserFilterItem {
                shown: !hidden && (group.is_some() || !field.is_empty()),
                field,
                comparison: text("comparisonType").unwrap_or_else(|| "Equal".into()),
                presentation: super::list_quick::child_string_value(it, "presentation"),
                user_setting_presentation: super::list_quick::child_string_value(
                    it,
                    "userSettingPresentation",
                ),
                group,
                top: filter.tag_name().name() == "filter",
            });
        }
        quick_items(it, out);
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Setting {
    pub(crate) name: String,
    pub(crate) xml: String,
    pub(crate) user_id: Option<String>,
    pub(crate) has_items: bool,
}

impl ListAttr {
    fn shows_comparison(&self) -> bool {
        !self.user_filter_items.is_empty()
            || !self.manual_query
                && self
                    .quick_items
                    .iter()
                    .any(|q| q.shown && q.group.is_none())
    }

    fn shows_filter(&self) -> bool {
        self.shows_comparison() || !self.manual_query && self.quick_items.iter().any(|q| q.shown)
    }
}

fn has_user_settings(attr: &ListAttr) -> bool {
    attr.list_settings.iter().any(|s| s.user_id.is_some())
}

pub(crate) fn list_attr(text: &str, name: &str) -> ListAttr {
    let mut out = ListAttr::default();
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    let Some(a) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(name))
    else {
        return out;
    };
    out.main = a
        .children()
        .any(|c| c.tag_name().name() == "MainAttribute" && c.text() == Some("true"));
    if let Some(u) = a.children().find(|c| c.tag_name().name() == "UseAlways") {
        out.use_always = u
            .children()
            .filter(|c| c.tag_name().name() == "Field")
            .filter_map(|c| c.text())
            .filter(|t| !t.trim().starts_with('~'))
            .map(|t| {
                let t = t.trim();
                t.strip_prefix(name)
                    .and_then(|r| r.strip_prefix('.'))
                    .unwrap_or(t)
                    .to_string()
            })
            .collect();
    }
    let Some(s) = a.children().find(|c| c.tag_name().name() == "Settings") else {
        return out;
    };
    let child = |n: &str| {
        s.children()
            .find(|c| c.tag_name().name() == n)
            .and_then(|c| c.text())
            .map(str::trim)
    };
    out.manual_query = child("ManualQuery") == Some("true");
    out.no_auto_fill = child("AutoFillAvailableFields") == Some("false");
    out.query_text = s
        .children()
        .find(|c| c.tag_name().name() == "QueryText")
        .and_then(|c| c.text())
        .map(str::to_string);
    out.main_table = child("MainTable")
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    out.declared = super::dlist_names::declared(s);
    out.server_state_items = s
        .children()
        .filter(|c| {
            matches!(
                c.tag_name().name(),
                "Field" | "CalculatedField" | "Parameter"
            )
        })
        .count() as u32;
    for p in s.children().filter(|c| c.tag_name().name() == "Parameter") {
        let kid = |n: &str| p.children().find(|c| c.tag_name().name() == n);
        let Some(name) = kid("name").and_then(|c| c.text()).map(str::trim) else {
            continue;
        };
        let value = kid("value").and_then(|v| {
            let xsi = "http://www.w3.org/2001/XMLSchema-instance";
            if v.attribute((xsi, "nil")) == Some("true") {
                return None;
            }
            let ty = v.attribute((xsi, "type")).unwrap_or("").to_string();
            Some((ty, v.text().unwrap_or("").to_string()))
        });
        let title = kid("title")
            .map(|t| {
                t.descendants()
                    .find(|c| c.tag_name().name() == "content")
                    .and_then(|c| c.text())
                    .unwrap_or_else(|| t.text().unwrap_or(""))
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        let mut value_type = String::new();
        let mut type_names = Vec::new();
        if let Some(vt) = kid("valueType") {
            fn write(n: roxmltree::Node, out: &mut String) {
                for c in n.children().filter(|c| c.is_element()) {
                    let tag = c.tag_name().name();
                    out.push_str(&format!("<v8:{tag}>"));
                    if c.children().any(|k| k.is_element()) {
                        write(c, out);
                    } else {
                        escape(c.text().unwrap_or("").trim(), out);
                    }
                    out.push_str(&format!("</v8:{tag}>"));
                }
            }
            write(vt, &mut value_type);
            type_names = vt
                .children()
                .filter(|c| c.tag_name().name() == "Type")
                .filter_map(|c| c.text())
                .map(|t| t.trim().to_string())
                .collect();
        }
        out.schema_params.push(SchemaParam {
            name: name.to_string(),
            value,
            use_restriction: kid("useRestriction").and_then(|c| c.text()).map(str::trim)
                == Some("true"),
            always: kid("use").and_then(|c| c.text()).map(str::trim) == Some("Always"),
            title,
            value_type,
            type_names,
            value_list: kid("valueListAllowed")
                .and_then(|c| c.text())
                .map(str::trim)
                == Some("true"),
            value_absent: kid("value").is_none(),
        });
    }
    if out.manual_query
        && out.main_table.as_deref().is_some_and(|t| {
            t.starts_with("DocumentJournal.")
                || t.starts_with("Document.")
                || t.starts_with("BusinessProcess.")
                || t.starts_with("InformationRegister.")
                || t.starts_with("AccumulationRegister.")
                || t.starts_with("AccountingRegister.")
                || t.starts_with("Task.")
        })
    {
        out.manual_query = false;
        out.table_own = true;
    }
    if let Some(ls) = s.children().find(|c| c.tag_name().name() == "ListSettings") {
        for p in ls.children().filter(|c| c.is_element()) {
            let user_id = p
                .children()
                .find(|c| c.tag_name().name() == "userSettingID")
                .and_then(|c| c.text())
                .map(str::to_string);
            let has_items = p.children().any(|c| c.tag_name().name() == "item");
            if p.tag_name().name() == "filter" {
                for it in p.children().filter(|c| c.tag_name().name() == "item") {
                    let ty = it
                        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        .unwrap_or("");
                    let ty = ty.rsplit(':').next().unwrap_or(ty);
                    if ty != "FilterItemComparison" {
                        continue;
                    }
                    if !it.children().any(|c| {
                        c.tag_name().name() == "userSettingID"
                            && c.text().is_some_and(|t| !t.trim().is_empty())
                    }) {
                        continue;
                    }
                    let view_mode = it
                        .children()
                        .find(|c| c.tag_name().name() == "viewMode")
                        .and_then(|c| c.text())
                        .map(str::trim);
                    if matches!(view_mode, Some("Normal" | "Inaccessible")) {
                        continue;
                    }
                    let text = |n: &str| {
                        it.children()
                            .find(|c| c.tag_name().name() == n)
                            .and_then(|c| c.text())
                            .map(|s| s.trim().to_string())
                    };
                    let Some(field) = text("left").filter(|s| !s.is_empty()) else {
                        continue;
                    };
                    let comparison = text("comparisonType").unwrap_or_else(|| "Equal".into());
                    let presentation = super::list_quick::child_string_value(it, "presentation");
                    let user_setting_presentation =
                        super::list_quick::child_string_value(it, "userSettingPresentation");
                    out.user_filter_items.push(UserFilterItem {
                        field,
                        comparison,
                        presentation,
                        user_setting_presentation,
                        group: None,
                        shown: true,
                        top: true,
                    });
                }
                quick_items(p, &mut out.quick_items);
            }
            if p.tag_name().name() == "order" {
                for it in p.children().filter(|c| c.tag_name().name() == "item") {
                    let ty = it
                        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        .unwrap_or("");
                    let ty = ty.rsplit(':').next().unwrap_or(ty).to_string();
                    let text = |n: &str| {
                        it.children()
                            .find(|c| c.tag_name().name() == n)
                            .and_then(|c| c.text())
                            .unwrap_or("")
                            .trim()
                            .to_string()
                    };
                    if text("use") == "false" {
                        out.order_unused.push(out.order_items.len());
                    }
                    if text("viewMode") == "Inaccessible" {
                        out.order_hidden.push(out.order_items.len());
                    }
                    out.order_items.push((ty, text("field"), text("orderType")));
                }
            }
            if p.tag_name().name() == "item" {
                let ty = p
                    .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or("");
                let ty = ty.rsplit(':').next().unwrap_or(ty);
                if ty == "StructureItemGroup" {
                    let used = p
                        .children()
                        .find(|c| c.tag_name().name() == "use")
                        .and_then(|c| c.text())
                        .map(str::trim)
                        != Some("false");
                    let has_children = p.children().any(|c| c.tag_name().name() == "item");
                    let mut fields = Vec::new();
                    if let Some(gi) = p.children().find(|c| c.tag_name().name() == "groupItems") {
                        for it in gi.children().filter(|c| c.tag_name().name() == "item") {
                            let ity = it
                                .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                                .unwrap_or("");
                            let ity = ity.rsplit(':').next().unwrap_or(ity).to_string();
                            let text = |n: &str| {
                                it.children()
                                    .find(|c| c.tag_name().name() == n)
                                    .and_then(|c| c.text())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string()
                            };
                            let item_used = text("use") != "false";
                            fields.push((
                                ity,
                                text("field"),
                                text("groupType"),
                                text("periodAdditionType"),
                                item_used,
                            ));
                        }
                    }
                    out.group_items.push(GroupItem {
                        fields,
                        has_children,
                        used,
                    });
                }
            }
            if p.tag_name().name() == "conditionalAppearance" {
                out.appearance = cell_appearance(p).unwrap_or_default();
            }
            if p.tag_name().name() == "dataParameters" {
                out.data_params = parse_xml_data_params(p);
            }
            out.list_settings.push(Setting {
                name: p.tag_name().name().to_string(),
                xml: dcs_xml(p),
                user_id,
                has_items,
            });
        }
    }
    out
}

pub(crate) fn parse_xml_data_params(container: roxmltree::Node) -> Vec<XmlDataParam> {
    let mut out = Vec::new();
    for it in container
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        if let Some(p) = parse_xml_data_param_item(it) {
            out.push(p);
        }
    }
    out
}

pub(crate) fn parse_xml_data_param_item(it: roxmltree::Node) -> Option<XmlDataParam> {
    let child_text = |n: &str| {
        it.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    };
    let name = child_text("parameter").unwrap_or_default();
    let user_setting_id = child_text("userSettingID").filter(|s| !s.is_empty());
    if name.is_empty() && user_setting_id.is_none() {
        return None;
    }
    let used = child_text("use").as_deref() != Some("false");
    let mut values = Vec::new();
    for v in it
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "value")
    {
        let nil = v.attribute(("http://www.w3.org/2001/XMLSchema-instance", "nil")) == Some("true");
        if nil {
            values.push(XmlParamVal::Nil);
            continue;
        }
        let raw_ty = v
            .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            .unwrap_or("");
        let ty = normalize_xsi_type(v, raw_ty);
        let local = ty.rsplit(':').next().unwrap_or(&ty);
        if local == "StandardBeginningDate" {
            let sub = |n: &str| {
                v.children()
                    .find(|c| c.is_element() && c.tag_name().name() == n)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            values.push(XmlParamVal::StandardBeginningDate {
                variant: sub("variant"),
                date: sub("date"),
            });
        } else if local == "StandardPeriod" {
            let sub = |n: &str| {
                v.children()
                    .find(|c| c.is_element() && c.tag_name().name() == n)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            values.push(XmlParamVal::StandardPeriod {
                variant: sub("variant"),
                start_date: sub("startDate"),
                end_date: sub("endDate"),
            });
        } else if local == "DataCompositionExpression" {
            values.push(XmlParamVal::Expression(
                v.text().unwrap_or("").trim().to_string(),
            ));
        } else {
            values.push(XmlParamVal::Scalar {
                ty,
                text: v.text().unwrap_or("").to_string(),
            });
        }
    }
    Some(XmlDataParam {
        name,
        user_setting_id,
        used,
        values,
    })
}

fn normalize_xsi_type(node: roxmltree::Node, raw: &str) -> String {
    if let Some((pfx, local)) = raw.split_once(':') {
        if let Some(uri) = node.lookup_namespace_uri(Some(pfx))
            && let Some(canon) = prefix_of(uri)
        {
            return format!("{canon}:{local}");
        }
        return raw.to_string();
    }
    raw.to_string()
}

fn dcs_xml(n: roxmltree::Node) -> String {
    let mut out = String::new();
    write_node(n, &mut out);
    out
}

pub(crate) fn prefix_of(uri: &str) -> Option<&'static str> {
    Some(match uri {
        NS_DCS_SETTINGS => "dcsset",
        "http://v8.1c.ru/8.1/data-composition-system/core" => "dcscor",
        "http://v8.1c.ru/8.1/data/core" => "v8",
        "http://v8.1c.ru/8.1/data/ui" => "v8ui",
        "http://www.w3.org/2001/XMLSchema" => "xs",
        "http://www.w3.org/2001/XMLSchema-instance" => "xsi",
        "http://v8.1c.ru/8.1/data/enterprise/current-config" => "cfg",
        "http://v8.1c.ru/8.1/data/ui/style" => "style",
        "http://v8.1c.ru/8.1/data/ui/colors/web" => "web",
        "http://v8.1c.ru/8.1/data/ui/colors/windows" => "win",
        "http://v8.1c.ru/8.1/data/ui/fonts/system" => "sys",
        "http://v8.1c.ru/8.2/managed-application/dynamic-list" => "dl",
        "http://v8.1c.ru/8.2/uobjects" => "uo",
        "http://v8.1c.ru/8.2/managed-application/modules" => "m",
        "http://v8.1c.ru/8.2/managed-application/logform" => "lf",
        "http://v8.1c.ru/8.1/data/enterprise" => "ent",
        _ => return None,
    })
}

fn qname(n: roxmltree::Node, uri: Option<&str>, local: &str) -> String {
    match uri.and_then(prefix_of) {
        Some(p) => format!("{p}:{local}"),
        None => {
            let _ = n;
            local.to_string()
        }
    }
}

pub(crate) fn write_xml(n: roxmltree::Node, out: &mut String) {
    write_node(n, out);
}

fn is_v8_type_elem(n: roxmltree::Node) -> bool {
    const V8_NS: &str = "http://v8.1c.ru/8.1/data/core";
    if n.tag_name().name() == "Type" && n.tag_name().namespace() == Some(V8_NS) {
        return true;
    }
    if let Some(t) = n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")) {
        let (p, local) = t.split_once(':').map_or((None, t), |(p, l)| (Some(p), l));
        if local == "Type" && n.lookup_namespace_uri(p) == Some(V8_NS) {
            return true;
        }
    }
    false
}

fn resolve_v8_type_text<'a>(
    elem: roxmltree::Node<'a, '_>,
    text: &'a str,
) -> Option<(Option<(&'a str, &'a str)>, String)> {
    let trimmed = text.trim();
    if let Some((uri, local)) = trimmed.strip_prefix('{').and_then(|r| r.split_once('}')) {
        if let Some(prefix) = prefix_of(uri) {
            return Some((None, format!("{prefix}:{local}")));
        }
        if !uri.is_empty() {
            return Some((Some(("d8p1", uri)), format!("d8p1:{local}")));
        }
    }
    if let Some((p, local)) = trimmed.split_once(':')
        && let Some(uri) = elem.lookup_namespace_uri(Some(p))
    {
        if let Some(prefix) = prefix_of(uri) {
            return Some((None, format!("{prefix}:{local}")));
        }
        return Some((Some((p, uri)), format!("{p}:{local}")));
    }
    None
}

const REFERENCE_KINDS: [(&str, &str, MdKind); 9] = [
    ("Справочник", "Catalog", MdKind::Catalog),
    ("Документ", "Document", MdKind::Document),
    ("Перечисление", "Enum", MdKind::Enum),
    (
        "ПланВидовХарактеристик",
        "ChartOfCharacteristicTypes",
        MdKind::ChartOfCharacteristicTypes,
    ),
    ("ПланСчетов", "ChartOfAccounts", MdKind::ChartOfAccounts),
    (
        "ПланВидовРасчета",
        "ChartOfCalculationTypes",
        MdKind::ChartOfCalculationTypes,
    ),
    ("ПланОбмена", "ExchangePlan", MdKind::ExchangePlan),
    ("БизнесПроцесс", "BusinessProcess", MdKind::BusinessProcess),
    ("Задача", "Task", MdKind::Task),
];

fn reference_kind(kind: &str) -> Option<&'static str> {
    (REFERENCE_KINDS.iter())
        .find(|(word, ..)| *word == kind)
        .map(|(_, en, _)| *en)
}

fn keep_unknown_types(cfg: &Configuration, attr: &mut ListAttr) {
    const TYPE: &str = "xsi:type=\"v8:Type\">cfg:";
    for s in &mut attr.list_settings {
        let mut out = String::with_capacity(s.xml.len());
        let mut rest = s.xml.as_str();
        while let Some((before, tail)) = rest.split_once(TYPE) {
            out.push_str(before);
            let text = tail.split('<').next().unwrap_or("");
            let absent = text.split_once("Ref.").and_then(|(en, name)| {
                let (word, _, kind) = REFERENCE_KINDS.iter().find(|(_, k, _)| *k == en)?;
                let mut of_kind = cfg.objects.iter().filter(|o| o.kind == *kind);
                (!of_kind.any(|o| same_word(&o.name, name))).then_some((word, name))
            });
            match absent {
                Some((word, name)) => {
                    out.push_str(&format!(
                        "xsi:type=\"dcscor:DesignTimeValue\">{word}.{name}"
                    ));
                    rest = tail.strip_prefix(text).unwrap_or(tail);
                }
                None => {
                    out.push_str(TYPE);
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        s.xml = out;
    }
}

fn write_node(n: roxmltree::Node, out: &mut String) {
    if n.is_text() {
        let text = n.text().unwrap_or("");
        if let Some(parent) = n.parent_element()
            && is_v8_type_elem(parent)
            && let Some((_, rewritten)) = resolve_v8_type_text(parent, text)
        {
            escape(&rewritten, out);
            return;
        }
        escape(text, out);
        return;
    }
    if !n.is_element() {
        return;
    }
    let name = qname(n, n.tag_name().namespace(), n.tag_name().name());
    if matches!(
        n.tag_name().name(),
        "userSettingPresentation" | "presentation" | "value"
    ) && matches!(
        n.tag_name().namespace(),
        Some(NS_DCS_SETTINGS | "http://v8.1c.ru/8.1/data-composition-system/core")
    ) && let Some(t) = n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        && t.rsplit(':').next() == Some("LocalStringType")
    {
        let mut chosen: Option<&str> = None;
        for it in n
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "item")
        {
            let lang = it
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "lang")
                .and_then(|c| c.text())
                .map(str::trim);
            let content = it
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "content")
                .and_then(|c| c.text())
                .unwrap_or("");
            if lang == Some("ru") {
                chosen = Some(content);
                break;
            }
            if chosen.is_none() {
                chosen = Some(content);
            }
        }
        let text = chosen.unwrap_or("");
        out.push('<');
        out.push_str(&name);
        if text.is_empty() {
            out.push_str(" xsi:type=\"xs:string\"/>");
        } else {
            out.push_str(" xsi:type=\"xs:string\">");
            escape(text, out);
            out.push_str("</");
            out.push_str(&name);
            out.push('>');
        }
        return;
    }
    if let Some(t) = n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        && let Some((p, "DesignTimeValue")) = t.split_once(':')
        && n.lookup_namespace_uri(Some(p))
            == Some("http://v8.1c.ru/8.1/data-composition-system/core")
        && let Some(rest) = n
            .text()
            .map(str::trim)
            .and_then(|v| v.strip_prefix("Перечисление."))
        && let Some((enum_name, value)) = rest.split_once('.')
        && !value.contains('.')
        && n.attributes().count() == 1
    {
        out.push('<');
        out.push_str(&name);
        out.push_str(" xsi:type=\"cfg:EnumRef.");
        escape(enum_name, out);
        out.push_str("\">");
        escape(value, out);
        out.push_str("</");
        out.push_str(&name);
        out.push('>');
        return;
    }
    if let Some(t) = n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        && let Some((p, "DesignTimeValue")) = t.split_once(':')
        && n.lookup_namespace_uri(Some(p))
            == Some("http://v8.1c.ru/8.1/data-composition-system/core")
        && let Some((kind, of)) = n.text().map(str::trim).and_then(|v| v.split_once('.'))
        && !of.is_empty()
        && !of.contains('.')
        && let Some(kind) = reference_kind(kind)
        && n.attributes().count() == 1
    {
        out.push('<');
        out.push_str(&name);
        out.push_str(" xsi:type=\"v8:Type\">cfg:");
        out.push_str(kind);
        out.push_str("Ref.");
        escape(of, out);
        out.push_str("</");
        out.push_str(&name);
        out.push('>');
        return;
    }
    out.push('<');
    out.push_str(&name);
    if is_v8_type_elem(n)
        && let Some(text) = n.text()
        && let Some((Some((p, uri)), _)) = resolve_v8_type_text(n, text)
    {
        out.push_str(" xmlns:");
        out.push_str(p);
        out.push_str("=\"");
        escape(uri, out);
        out.push('"');
    }
    for a in n.attributes() {
        let an = qname(n, a.namespace(), a.name());
        let mut v = a.value().to_string();
        if an == "xsi:type" {
            let (p, local) = v
                .split_once(':')
                .map_or((None, v.as_str()), |(p, l)| (Some(p), l));
            if let Some(q) = n
                .lookup_namespace_uri(p)
                .map(|uri| qname(n, Some(uri), local))
            {
                v = q;
            }
        }
        out.push(' ');
        out.push_str(&an);
        out.push_str("=\"");
        escape(&v, out);
        out.push('"');
    }
    let children: Vec<_> = n
        .children()
        .filter(|c| c.is_element() || (c.is_text() && !c.text().unwrap_or("").trim().is_empty()))
        .collect();
    if children.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for c in children {
        write_node(c, out);
    }
    out.push_str("</");
    out.push_str(&name);
    out.push('>');
}

#[derive(Debug, Clone)]
pub(crate) struct ListField {
    pub(crate) id: u32,
    pub(crate) en: Option<&'static str>,
    pub(crate) ru: String,
    pub(crate) always: bool,
}

impl ListField {
    pub(crate) fn name_en(&self) -> &str {
        self.en.unwrap_or(&self.ru)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CharColumn {
    pub(crate) item: String,
    pub(crate) kind: String,
    pub(crate) id: u32,
    pub(crate) ref_id: u32,
    pub(crate) attr_id: String,
    pub(crate) attr: String,
    pub(crate) table: i32,
    pub(crate) table_name: String,
    pub(crate) multiple: bool,
    pub(crate) title: String,
    pub(crate) tooltip: Option<String>,
    pub(crate) types: Vec<String>,
    pub(crate) auto_cell_height: bool,
    pub(crate) values: Option<CharValues>,
    pub(crate) via: Option<String>,
    pub(crate) tdp: String,
    pub(crate) td: Option<md_model::TypeDescription>,
    pub(crate) after: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CharValues {
    pub(crate) table: String,
    pub(crate) object: String,
    pub(crate) kind: String,
    pub(crate) value: String,
    pub(crate) order: Option<String>,
    pub(crate) chart: String,
}

impl CharColumn {
    pub(crate) fn en(&self) -> String {
        match &self.via {
            Some(v) => format!("{v}.[{}]", self.kind),
            None => format!("Ref.[{}]", self.kind),
        }
    }

    pub(crate) fn ru(&self) -> String {
        match &self.via {
            Some(v) => format!("{v}.[{}]", self.kind),
            None => format!("Ссылка.[{}]", self.kind),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OwnRoleField {
    pub(crate) col: String,
    pub(crate) attr: Option<String>,
    pub(crate) en: String,
    pub(crate) ru: String,
}

#[derive(Clone, Debug)]
pub(crate) struct OwnCol {
    pub(crate) name: String,
    pub(crate) en: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub(crate) struct OwnQueryParam {
    pub(crate) int_name: String,
    pub(crate) rus_name: String,
    pub(crate) title: String,
    pub(crate) hidden: bool,
    pub(crate) is_vt_implicit: bool,
    pub(crate) ty: md_model::TypeDescription,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OwnQueryMeta {
    pub(crate) gone: Vec<String>,
    pub(crate) filter_only: Vec<(String, String)>,
    pub(crate) prelude: String,
    pub(crate) exec_query: String,
    pub(crate) allowed: bool,
    pub(crate) columns: Vec<OwnCol>,
    pub(crate) closed: super::rights::ClosedFields,
    pub(crate) key: Option<OwnRoleField>,
    pub(crate) marked: Option<OwnRoleField>,
    pub(crate) period: Option<OwnRoleField>,
    pub(crate) posted: Option<OwnRoleField>,
    pub(crate) registrator: Option<OwnRoleField>,
    pub(crate) owner: Option<OwnRoleField>,
    pub(crate) main_field: Option<OwnRoleField>,
    pub(crate) line_number_col: Option<String>,
    pub(crate) active_col: Option<String>,
    pub(crate) record_type_col: Option<String>,
    pub(crate) state_cols: Option<(String, String)>,
    pub(crate) dim_cols: Vec<(String, String)>,
    pub(crate) param_names: Vec<String>,
    pub(crate) auto_fill: bool,
    pub(crate) available_params: Vec<OwnQueryParam>,
}

pub(crate) struct MainTable<'a> {
    pub(crate) object: &'a MdObject,
    pub(crate) closed: super::rights::ClosedFields,
    pub(crate) fields: Vec<ListField>,
    pub(crate) standard: Vec<(&'static str, &'static str)>,
    pub(crate) order: &'static str,
    pub(crate) order_fields: &'static [&'static str],
    pub(crate) key_type: String,
    pub(crate) hierarchical: bool,
    pub(crate) slice_last: bool,
    pub(crate) records_with_ext_dims: bool,
    pub(crate) by_executive: Option<md_model::TypeDescription>,
    pub(crate) computed: Vec<(String, md_model::TypeDescription)>,
    pub(crate) own_query: Option<String>,
    pub(crate) own: Option<OwnQueryMeta>,
    pub(crate) own_types: Vec<(String, md_model::TypeDescription)>,
    pub(crate) own_virtual: bool,
    pub(crate) cond: Vec<String>,
}

impl MainTable<'_> {
    pub(crate) fn closes(
        &self,
        closed: &super::rights::ClosedFields,
        en: Option<&str>,
        ru: &str,
    ) -> bool {
        let closed = if self.closed.is_empty() {
            closed
        } else {
            &self.closed
        };
        match &self.own {
            None => closed.has(en, ru),
            Some(own) => own.closed.has(None, ru) || en.is_some_and(|en| closed.has(Some(en), en)),
        }
    }

    pub(crate) fn closes_path(&self, path: &str) -> bool {
        let first = path.split('.').next().unwrap_or(path);
        let pair = standard_pair(self, first);
        [Some(first), pair].into_iter().flatten().any(|n| {
            let en = (self.standard.iter()).find(|(en, ru)| same_word(en, n) || same_word(ru, n));
            self.closes(&Default::default(), en.map(|(en, _)| *en), n)
        })
    }
}

pub(crate) fn closed_setting(what: &str, path: &str) -> QueryError {
    QueryError::Code(format!("Не найдено поле {what} \"{path}\""))
}

fn field_matches(f: &ListField, field: &str) -> bool {
    if f.ru == field || f.en == Some(field) {
        return true;
    }
    if f.en.is_none() {
        if let Some(base) = field.strip_suffix("Dr")
            && f.ru.strip_suffix("Дт") == Some(base)
        {
            return true;
        }
        if let Some(base) = field.strip_suffix("Cr")
            && f.ru.strip_suffix("Кт") == Some(base)
        {
            return true;
        }
    }
    false
}

fn accnt_ext_dim_std(kind: u8, idx: u32) -> Option<(&'static str, &'static str)> {
    macro_rules! pair_table {
        ($en:literal, $ru:literal, $($n:literal),+ $(,)?) => {
            &[$( (concat!($en, $n), concat!($ru, $n)) ),+]
        };
    }
    const EXT: &[(&str, &str)] = pair_table!(
        "ExtDimension",
        "Субконто",
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        25,
        26,
        27,
        28,
        29,
        30,
        31,
        32,
        33,
        34,
        35,
        36,
        37,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50
    );
    const EXT_TYPE: &[(&str, &str)] = pair_table!(
        "ExtDimensionType",
        "ВидСубконто",
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        25,
        26,
        27,
        28,
        29,
        30,
        31,
        32,
        33,
        34,
        35,
        36,
        37,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50
    );
    const EXT_DR: &[(&str, &str)] = pair_table!(
        "ExtDimensionDr",
        "СубконтоДт",
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        25,
        26,
        27,
        28,
        29,
        30,
        31,
        32,
        33,
        34,
        35,
        36,
        37,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50
    );
    const EXT_TYPE_DR: &[(&str, &str)] = pair_table!(
        "ExtDimensionTypeDr",
        "ВидСубконтоДт",
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        25,
        26,
        27,
        28,
        29,
        30,
        31,
        32,
        33,
        34,
        35,
        36,
        37,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50
    );
    const EXT_CR: &[(&str, &str)] = pair_table!(
        "ExtDimensionCr",
        "СубконтоКт",
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        25,
        26,
        27,
        28,
        29,
        30,
        31,
        32,
        33,
        34,
        35,
        36,
        37,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50
    );
    const EXT_TYPE_CR: &[(&str, &str)] = pair_table!(
        "ExtDimensionTypeCr",
        "ВидСубконтоКт",
        1,
        2,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
        16,
        17,
        18,
        19,
        20,
        21,
        22,
        23,
        24,
        25,
        26,
        27,
        28,
        29,
        30,
        31,
        32,
        33,
        34,
        35,
        36,
        37,
        38,
        39,
        40,
        41,
        42,
        43,
        44,
        45,
        46,
        47,
        48,
        49,
        50
    );
    let table = match kind {
        0 => EXT,
        1 => EXT_TYPE,
        2 => EXT_DR,
        3 => EXT_TYPE_DR,
        4 => EXT_CR,
        5 => EXT_TYPE_CR,
        _ => return None,
    };
    table.get(idx.checked_sub(1)? as usize).copied()
}

impl MainTable<'_> {
    pub(crate) fn missing(&self, field: &str) -> bool {
        !self.fields.iter().any(|f| field_matches(f, field))
            && !self
                .standard
                .iter()
                .any(|(en, ru)| *en == field || *ru == field)
            && !self.object.children.iter().any(|c| c.name == field)
    }
}

pub(crate) fn text_prop<'a>(o: &'a MdObject, name: &str) -> Option<&'a str> {
    match o.prop(name)? {
        MdValue::Text(t) => Some(t.as_str()),
        _ => None,
    }
}

pub(crate) fn num_prop(o: &MdObject, name: &str) -> u32 {
    text_prop(o, name).and_then(|t| t.parse().ok()).unwrap_or(0)
}

pub(crate) fn bool_prop(o: &MdObject, name: &str) -> bool {
    match o.prop(name) {
        Some(MdValue::Bool(b)) => *b,
        Some(MdValue::Text(t)) => t == "true",
        _ => false,
    }
}

pub(super) fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

pub(crate) fn generated(o: &MdObject, category: &str) -> Option<String> {
    o.generated_types
        .iter()
        .find(|g| g.category == category)
        .map(|g| g.type_id.to_string())
}

pub(crate) fn criterion_refusal(o: &MdObject) -> Option<String> {
    let refs_only = matches!(o.prop("Type"), Some(MdValue::Type(t)) if !t.types.is_empty()
        && t.types.iter().all(|r| r.name.legacy_qname().is_some_and(|q| q.starts_with("cfg:") && q.contains("Ref."))));
    if !refs_only {
        return Some(format!(
            "the list of the filter criterion {} of other than reference types",
            o.name
        ));
    }
    let documents = matches!(o.prop("Content"), Some(MdValue::RefList(l)) if !l.is_empty()
        && l.iter().all(|r| r.name.starts_with("Document.") && r.name.contains(".Attribute.")));
    if !documents {
        return Some(format!(
            "the list of the filter criterion {} of a content other than attributes of documents",
            o.name
        ));
    }
    None
}

pub(crate) fn criterion_content<'a>(
    cfg: &'a Configuration,
    o: &MdObject,
) -> Vec<(&'a MdObject, String)> {
    let Some(MdValue::RefList(list)) = o.prop("Content") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|r| {
            let rest = r.name.strip_prefix("Document.")?;
            let (doc, attr) = rest.split_once(".Attribute.")?;
            let d = cfg
                .objects
                .iter()
                .find(|d| d.kind == MdKind::Document && d.name == doc)?;
            Some((d, attr.to_string()))
        })
        .collect()
}

pub(crate) fn criterion_documents<'a>(cfg: &'a Configuration, o: &MdObject) -> Vec<&'a MdObject> {
    let mut out: Vec<&MdObject> = Vec::new();
    for (d, _) in criterion_content(cfg, o) {
        if !out.iter().any(|x| std::ptr::eq(*x, d)) {
            out.push(d);
        }
    }
    out
}

pub(crate) fn journal_documents<'a>(cfg: &'a Configuration, o: &MdObject) -> Vec<&'a MdObject> {
    let Some(MdValue::RefList(list)) = o.prop("RegisteredDocuments") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|r| {
            let name = r
                .name
                .strip_prefix("Document.")
                .or_else(|| r.name.strip_prefix("Документ."))?;
            cfg.objects
                .iter()
                .find(|d| d.kind == MdKind::Document && d.name == name)
        })
        .collect()
}

pub(crate) fn journal_column_type(
    cfg: &Configuration,
    o: &MdObject,
    name: &str,
) -> Option<md_model::TypeDescription> {
    let col = o
        .children
        .iter()
        .find(|c| c.tag == ChildTag::Column && c.name == name)?;
    let Some(MdValue::RefList(refs)) = col.prop("References") else {
        return None;
    };
    let mut merged = md_model::TypeDescription::default();
    for r in refs {
        let parts: Vec<&str> = r.name.split('.').collect();
        let td = match parts.as_slice() {
            [
                "Document" | "Документ",
                doc_name,
                "Attribute" | "Реквизит",
                attr_name,
            ] => cfg
                .objects
                .iter()
                .find(|d| d.kind == MdKind::Document && d.name == *doc_name)
                .and_then(|d| d.attributes().find(|a| a.name == *attr_name))
                .and_then(|a| a.type_desc())?,
            _ => return None,
        };
        for tr in &td.types {
            let s = tr.name.to_string();
            if !merged.types.iter().any(|x| x.name.to_string() == s) {
                merged.types.push(tr.clone());
            }
        }
        if let Some(n) = td.number {
            merged.number = Some(match merged.number {
                None => n,
                Some(prev) => md_model::NumberQualifiers {
                    digits: prev.digits.max(n.digits),
                    fraction: prev.fraction.max(n.fraction),
                    nonnegative: prev.nonnegative && n.nonnegative,
                },
            });
        }
        if let Some(q) = td.string {
            merged.string = Some(match merged.string {
                None => q,
                Some(prev) => md_model::StringQualifiers {
                    length: prev.length.max(q.length),
                    fixed: prev.fixed && q.fixed,
                },
            });
        }
        if merged.date.is_none() {
            merged.date = td.date;
        }
    }
    (!merged.types.is_empty()).then_some(merged)
}

pub(crate) const REF_FIELD: u32 = 9000;

pub(crate) fn main_table<'a>(
    cfg: &'a Configuration,
    name: &str,
) -> Result<MainTable<'a>, QueryError> {
    let (kind, obj) = name
        .split_once('.')
        .ok_or_else(|| unobserved(format!("the main table {name} of a dynamic list")))?;
    let kind = match kind {
        "Catalog" | "Справочник" => MdKind::Catalog,
        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => {
            MdKind::ChartOfCharacteristicTypes
        }
        "ChartOfAccounts" | "ПланСчетов" => MdKind::ChartOfAccounts,
        "BusinessProcess" | "БизнесПроцесс" => MdKind::BusinessProcess,
        "Task" | "Задача" => MdKind::Task,
        "Document" | "Документ" => MdKind::Document,
        "DocumentJournal" | "ЖурналДокументов" => MdKind::DocumentJournal,
        "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
        "AccumulationRegister" | "РегистрНакопления" => {
            MdKind::AccumulationRegister
        }
        "AccountingRegister" | "РегистрБухгалтерии" => MdKind::AccountingRegister,
        "FilterCriterion" | "КритерийОтбора" => MdKind::FilterCriterion,
        _ => {
            return Err(unobserved(format!(
                "a dynamic list of the main table {name}"
            )));
        }
    };
    let (obj, slice_last, records_with_ext_dims, by_executive) = match obj.rsplit_once('.') {
        Some((o, "SliceLast" | "СрезПоследних")) if kind == MdKind::InformationRegister => {
            (o, true, false, false)
        }
        Some((o, "RecordsWithExtDimensions" | "ДвиженияССубконто"))
            if kind == MdKind::AccountingRegister =>
        {
            (o, false, true, false)
        }
        Some((o, "TasksByExecutive" | "ЗадачиПоИсполнителю")) if kind == MdKind::Task => {
            (o, false, false, true)
        }
        _ => (obj, false, false, false),
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == obj)
        .ok_or_else(|| unobserved(format!("no main table {name}")))?;
    let attrs = |first: u32, tags: &[ChildTag]| -> Vec<ListField> {
        let mut out = Vec::new();
        let mut names: Vec<&str> = o
            .children
            .iter()
            .filter(|c| tags.contains(&c.tag))
            .map(|c| c.name.as_str())
            .collect();
        names.sort_by_key(|n| collation_key(n));
        for (id, n) in (first..).zip(names) {
            out.push(ListField {
                id,
                en: None,
                ru: n.to_string(),
                always: false,
            });
        }
        out
    };
    let std = |id, en, ru: &str| ListField {
        id,
        en: Some(en),
        ru: ru.to_string(),
        always: false,
    };
    Ok(match kind {
        MdKind::FilterCriterion => {
            if let Some(why) = criterion_refusal(o) {
                return Err(unobserved(why));
            }
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields: vec![std(1, "Ref", "Ссылка")],
                standard: vec![("Ref", "Ссылка")],
                order: "",
                order_fields: &[],
                key_type: String::new(),
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes => {
            let owned = matches!(o.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty());
            let hierarchical = bool_prop(o, "Hierarchical");
            let mut standard = Vec::new();
            if num_prop(o, "CodeLength") > 0 {
                standard.push(("Code", "Код"));
            }
            if num_prop(o, "DescriptionLength") > 0 {
                standard.push(("Description", "Наименование"));
            }
            standard.push(("DeletionMark", "ПометкаУдаления"));
            if owned {
                standard.push(("Owner", "Владелец"));
            }
            if hierarchical {
                if !matches!(o.prop("HierarchyType"), Some(MdValue::Text(t)) if t == "HierarchyOfItems")
                {
                    standard.push(("IsFolder", "ЭтоГруппа"));
                }
                standard.push(("Parent", "Родитель"));
            }
            standard.push(("Predefined", "Предопределенный"));
            standard.push(("PredefinedDataName", "ИмяПредопределенныхДанных"));
            standard.push(("Ref", "Ссылка"));
            if kind == MdKind::ChartOfCharacteristicTypes {
                standard.push(("ValueType", "ТипЗначения"));
            }
            standard.sort_by_key(|(en, _)| *en);
            let place = |en: &str| {
                standard
                    .iter()
                    .position(|(e, _)| *e == en)
                    .and_then(|p| u32::try_from(p + 1).ok())
                    .unwrap_or(0)
            };
            let mut fields = Vec::new();
            if num_prop(o, "CodeLength") > 0 {
                fields.push(std(place("Code"), "Code", "Код"));
            }
            if num_prop(o, "DescriptionLength") > 0 {
                fields.push(std(place("Description"), "Description", "Наименование"));
            }
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
            if owned {
                fields.push(std(place("Owner"), "Owner", "Владелец"));
            }
            if kind == MdKind::Catalog {
                if hierarchical {
                    if !matches!(o.prop("HierarchyType"), Some(MdValue::Text(t)) if t == "HierarchyOfItems")
                    {
                        fields.push(std(place("IsFolder"), "IsFolder", "ЭтоГруппа"));
                    }
                    fields.push(std(place("Parent"), "Parent", "Родитель"));
                }
                fields.push(std(
                    place("DeletionMark"),
                    "DeletionMark",
                    "ПометкаУдаления",
                ));
                fields.push(std(place("Predefined"), "Predefined", "Предопределенный"));
                fields.push(std(
                    place("PredefinedDataName"),
                    "PredefinedDataName",
                    "ИмяПредопределенныхДанных",
                ));
            }
            if kind == MdKind::ChartOfCharacteristicTypes {
                fields.push(std(place("ValueType"), "ValueType", "ТипЗначения"));
            }
            let first_attribute = u32::try_from(standard.len() + 1).unwrap_or(u32::MAX);
            let mut names: Vec<(&str, bool)> = o
                .children
                .iter()
                .filter(|c| matches!(c.tag, ChildTag::Attribute | ChildTag::TabularSection))
                .map(|c| (c.name.as_str(), c.tag == ChildTag::Attribute))
                .collect();
            if kind == MdKind::Catalog {
                for ca in super::generated::catalog_common_attrs(cfg, o, true)
                    .into_iter()
                    .chain(super::generated::catalog_common_attrs(cfg, o, false))
                {
                    names.push((ca.name.as_str(), true));
                }
            }
            names.sort_by_key(|(n, _)| collation_key(n));
            for (id, (n, attribute)) in (first_attribute..).zip(names) {
                if attribute {
                    fields.push(ListField {
                        id,
                        en: None,
                        ru: n.to_string(),
                        always: false,
                    });
                }
            }
            let order: &'static [&'static str] = if kind == MdKind::Catalog {
                let as_code = matches!(
                    o.prop("DefaultPresentation"),
                    Some(MdValue::Text(t)) if t == "AsCode"
                );
                if as_code {
                    if num_prop(o, "CodeLength") > 0 {
                        &["Код"]
                    } else {
                        &[]
                    }
                } else if num_prop(o, "DescriptionLength") > 0 {
                    &["Наименование"]
                } else {
                    &[]
                }
            } else if num_prop(o, "DescriptionLength") > 0 {
                &["Наименование"]
            } else {
                &["Код"]
            };
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: order.first().copied().unwrap_or(""),
                order_fields: order,
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::ChartOfAccounts => {
            let len_or = |prop: &str, default: u32| {
                text_prop(o, prop)
                    .and_then(|t| t.parse::<u32>().ok())
                    .unwrap_or(default)
            };
            let code_len = len_or("CodeLength", 9);
            let descr_len = len_or("DescriptionLength", 25);
            let order_len = num_prop(o, "OrderLength");
            let max_ext_dim = num_prop(o, "MaxExtDimensionCount");
            let auto_order_by_code = bool_prop(o, "AutoOrderByCode");
            let as_desc = matches!(
                o.prop("DefaultPresentation"),
                Some(MdValue::Text(t)) if t == "AsDescription"
            );
            let mut standard = Vec::new();
            if code_len > 0 {
                standard.push(("Code", "Код"));
            }
            standard.push(("DeletionMark", "ПометкаУдаления"));
            if descr_len > 0 {
                standard.push(("Description", "Наименование"));
            }
            if max_ext_dim > 0 {
                standard.push(("ExtDimensionTypes", "ВидыСубконто"));
            }
            standard.push(("OffBalance", "Забалансовый"));
            if order_len > 0 {
                standard.push(("Order", "Порядок"));
            }
            standard.push(("Parent", "Родитель"));
            standard.push(("Predefined", "Предопределенный"));
            if super::session::compat_code(cfg) >= 80303 {
                standard.push(("PredefinedDataName", "ИмяПредопределенныхДанных"));
            }
            standard.push(("Ref", "Ссылка"));
            standard.push(("Type", "Вид"));
            standard.sort_by_key(|(en, _)| *en);
            let place = |en: &str| {
                standard
                    .iter()
                    .position(|(e, _)| *e == en)
                    .and_then(|p| u32::try_from(p + 1).ok())
                    .unwrap_or(0)
            };
            let mut fields = Vec::new();
            if code_len > 0 {
                fields.push(std(place("Code"), "Code", "Код"));
            }
            if descr_len > 0 {
                fields.push(std(place("Description"), "Description", "Наименование"));
            }
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
            fields.push(std(
                place("DeletionMark"),
                "DeletionMark",
                "ПометкаУдаления",
            ));
            fields.push(std(place("OffBalance"), "OffBalance", "Забалансовый"));
            if order_len > 0 {
                fields.push(std(place("Order"), "Order", "Порядок"));
            }
            fields.push(std(place("Parent"), "Parent", "Родитель"));
            fields.push(std(place("Predefined"), "Predefined", "Предопределенный"));
            if super::session::compat_code(cfg) >= 80303 {
                fields.push(std(
                    place("PredefinedDataName"),
                    "PredefinedDataName",
                    "ИмяПредопределенныхДанных",
                ));
            }
            fields.push(std(place("Type"), "Type", "Вид"));
            let first_attribute = u32::try_from(standard.len() + 1).unwrap_or(u32::MAX);
            let mut names: Vec<(&str, bool)> = o
                .children
                .iter()
                .filter(|c| {
                    matches!(
                        c.tag,
                        ChildTag::Attribute | ChildTag::AccountingFlag | ChildTag::TabularSection
                    )
                })
                .map(|c| {
                    (
                        c.name.as_str(),
                        matches!(c.tag, ChildTag::Attribute | ChildTag::AccountingFlag),
                    )
                })
                .collect();
            for ca in super::generated::catalog_common_attrs(cfg, o, true)
                .into_iter()
                .chain(super::generated::catalog_common_attrs(cfg, o, false))
            {
                names.push((ca.name.as_str(), true));
            }
            names.sort_by_key(|(n, _)| collation_key(n));
            for (id, (n, selectable)) in (first_attribute..).zip(names) {
                if selectable {
                    fields.push(ListField {
                        id,
                        en: None,
                        ru: n.to_string(),
                        always: false,
                    });
                }
            }
            let order: &'static [&'static str] = if order_len > 0 {
                if auto_order_by_code {
                    if !as_desc && code_len > 0 {
                        &["Код", "Порядок"]
                    } else {
                        &["Порядок"]
                    }
                } else {
                    &["Порядок", "Порядок"]
                }
            } else if !as_desc && code_len > 0 {
                &["Код"]
            } else if as_desc && descr_len > 0 {
                &["Наименование"]
            } else {
                &[]
            };
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: order.first().copied().unwrap_or(""),
                order_fields: order,
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical: true,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::Task => {
            let performer = if by_executive {
                Some(performer_type(cfg, o)?)
            } else {
                None
            };
            let len_or = |prop: &str, default: u32| {
                text_prop(o, prop)
                    .and_then(|t| t.parse::<u32>().ok())
                    .unwrap_or(default)
            };
            let num_len = len_or("NumberLength", 9);
            let descr_len = len_or("DescriptionLength", 25);
            let has_bp = !super::generated::task_business_processes(cfg, o).is_empty();
            let mut standard = Vec::new();
            if has_bp {
                standard.push(("BusinessProcess", "БизнесПроцесс"));
            }
            standard.push(("Date", "Дата"));
            standard.push(("DeletionMark", "ПометкаУдаления"));
            if descr_len > 0 {
                standard.push(("Description", "Наименование"));
            }
            standard.push(("Executed", "Выполнена"));
            if num_len > 0 {
                standard.push(("Number", "Номер"));
            }
            standard.push(("Ref", "Ссылка"));
            if has_bp {
                standard.push(("RoutePoint", "ТочкаМаршрута"));
            }
            standard.sort_by_key(|(en, _)| *en);
            let place = |en: &str| {
                standard
                    .iter()
                    .position(|(e, _)| *e == en)
                    .and_then(|p| u32::try_from(p + 1).ok())
                    .unwrap_or(0)
            };
            let mut fields = Vec::new();
            if has_bp {
                fields.push(std(
                    place("BusinessProcess"),
                    "BusinessProcess",
                    "БизнесПроцесс",
                ));
            }
            fields.push(std(place("Date"), "Date", "Дата"));
            fields.push(std(
                place("DeletionMark"),
                "DeletionMark",
                "ПометкаУдаления",
            ));
            if descr_len > 0 {
                fields.push(std(place("Description"), "Description", "Наименование"));
            }
            fields.push(std(place("Executed"), "Executed", "Выполнена"));
            if num_len > 0 {
                fields.push(std(place("Number"), "Number", "Номер"));
            }
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
            if has_bp {
                fields.push(std(place("RoutePoint"), "RoutePoint", "ТочкаМаршрута"));
            }
            let first_attribute = u32::try_from(standard.len() + 1).unwrap_or(u32::MAX);
            let mut names: Vec<(&str, bool)> = o
                .children
                .iter()
                .filter(|c| {
                    matches!(
                        c.tag,
                        ChildTag::Attribute
                            | ChildTag::AddressingAttribute
                            | ChildTag::TabularSection
                    ) && !(by_executive && c.tag == ChildTag::TabularSection)
                })
                .map(|c| {
                    (
                        c.name.as_str(),
                        matches!(c.tag, ChildTag::Attribute | ChildTag::AddressingAttribute),
                    )
                })
                .collect();
            for ca in super::generated::catalog_common_attrs(cfg, o, true)
                .into_iter()
                .chain(super::generated::catalog_common_attrs(cfg, o, false))
            {
                names.push((ca.name.as_str(), true));
            }
            names.sort_by_key(|(n, _)| collation_key(n));
            for (id, (n, selectable)) in (first_attribute..).zip(names) {
                if selectable {
                    fields.push(ListField {
                        id,
                        en: None,
                        ru: n.to_string(),
                        always: false,
                    });
                }
            }
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: "Дата",
                order_fields: &["Дата"],
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: performer,
            }
        }
        MdKind::Document => {
            let mut fields = vec![std(1, "Date", "Дата")];
            let mut standard = vec![("Date", "Дата")];
            if num_prop(o, "NumberLength") > 0 {
                fields.push(std(3, "Number", "Номер"));
                standard.push(("Number", "Номер"));
            }
            standard.extend([
                ("DeletionMark", "ПометкаУдаления"),
                ("PointInTime", "МоментВремени"),
                ("Posted", "Проведен"),
                ("Ref", "Ссылка"),
            ]);
            standard.sort_by_key(|(en, _)| *en);
            let first = if o.tabular_sections().next().is_some() {
                8
            } else {
                7
            };
            fields.extend(attrs(first, &[ChildTag::Attribute]));
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: "Дата",
                order_fields: &["Дата"],
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::BusinessProcess => {
            let mut fields = vec![std(1, "Date", "Дата")];
            let mut standard = vec![("Date", "Дата")];
            if num_prop(o, "NumberLength") > 0 {
                fields.push(std(3, "Number", "Номер"));
                standard.push(("Number", "Номер"));
            }
            standard.extend([
                ("Completed", "Завершен"),
                ("DeletionMark", "ПометкаУдаления"),
                ("HeadTask", "ВедущаяЗадача"),
                ("Ref", "Ссылка"),
                ("Started", "Стартован"),
            ]);
            standard.sort_by_key(|(en, _)| *en);
            fields.extend([
                std(4, "Completed", "Завершен"),
                std(5, "HeadTask", "ВедущаяЗадача"),
                std(6, "Started", "Стартован"),
            ]);
            fields.extend(attrs(9, &[ChildTag::Attribute]));
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: "Дата",
                order_fields: &["Дата"],
                key_type: generated(o, "Ref")
                    .ok_or_else(|| unobserved("the reference type of the main table"))?,
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::DocumentJournal => {
            let mut fields = vec![
                std(1, "Date", "Дата"),
                std(3, "Number", "Номер"),
                std(7, "Type", "Тип"),
            ];
            let mut standard = vec![
                ("Date", "Дата"),
                ("DeletionMark", "ПометкаУдаления"),
                ("Number", "Номер"),
                ("PointInTime", "МоментВремени"),
                ("Posted", "Проведен"),
                ("Ref", "Ссылка"),
                ("Type", "Тип"),
            ];
            standard.sort_by_key(|(en, _)| *en);
            fields.extend(attrs(8, &[ChildTag::Column]));
            fields.push(std(REF_FIELD, "Ref", "Ссылка"));
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: "Дата",
                order_fields: &["Дата"],
                key_type: String::new(),
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::AccumulationRegister => {
            let balance = match text_prop(o, "RegisterType") {
                Some("Balance") => true,
                Some("Turnovers") => false,
                _ => {
                    return Err(unobserved(
                        "a dynamic list of an accumulation register of an unknown type",
                    ));
                }
            };
            let mut fields = vec![
                std(2, "LineNumber", "НомерСтроки"),
                std(3, "Period", "Период"),
                std(5, "Recorder", "Регистратор"),
            ];
            fields.extend(attrs(
                if balance { 7 } else { 6 },
                &[ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute],
            ));
            let mut standard = vec![
                ("Active", "Активность"),
                ("LineNumber", "НомерСтроки"),
                ("Period", "Период"),
                ("PointInTime", "МоментВремени"),
                ("Recorder", "Регистратор"),
            ];
            if balance {
                standard.push(("RecordType", "ВидДвижения"));
            }
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: "Период",
                order_fields: &["Период"],
                key_type: generated(o, "RecordKey")
                    .ok_or_else(|| unobserved("the record key type of the main table"))?,
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
        MdKind::AccountingRegister => {
            let coa = super::generated::accnt_chart_of_accounts(cfg, o);
            let max_ext = super::generated::accnt_max_ext_dims(cfg, o);
            let corr = bool_prop(o, "Correspondence");
            let has_adj = num_prop(o, "PeriodAdjustmentLength") > 0;
            let mut standard: Vec<(&'static str, &'static str)> = vec![
                ("Active", "Активность"),
                ("LineNumber", "НомерСтроки"),
                ("Period", "Период"),
                ("PointInTime", "МоментВремени"),
                ("Recorder", "Регистратор"),
            ];
            if has_adj {
                standard.push(("PeriodAdjustment", "УточнениеПериода"));
            }
            if coa.is_some() {
                if corr {
                    standard.push(("AccountCr", "СчетКт"));
                    standard.push(("AccountDr", "СчетДт"));
                    for k in 1..=max_ext {
                        if let Some(p) = accnt_ext_dim_std(2, k) {
                            standard.push(p);
                        }
                        if let Some(p) = accnt_ext_dim_std(3, k) {
                            standard.push(p);
                        }
                        if let Some(p) = accnt_ext_dim_std(4, k) {
                            standard.push(p);
                        }
                        if let Some(p) = accnt_ext_dim_std(5, k) {
                            standard.push(p);
                        }
                    }
                } else {
                    standard.push(("Account", "Счет"));
                    for k in 1..=max_ext {
                        if let Some(p) = accnt_ext_dim_std(0, k) {
                            standard.push(p);
                        }
                        if let Some(p) = accnt_ext_dim_std(1, k) {
                            standard.push(p);
                        }
                    }
                }
            }
            if coa.is_none() || !corr {
                standard.push(("RecordType", "ВидДвижения"));
            }
            standard.sort_by_key(|(en, _)| *en);
            let mut fields: Vec<ListField> = Vec::new();
            for (idx, &(en, ru)) in standard.iter().enumerate() {
                if let Ok(id) = u32::try_from(idx + 1) {
                    fields.push(std(id, en, ru));
                }
            }
            let first_cfg = u32::try_from(standard.len() + 1).unwrap_or(u32::MAX);
            let mut cfg_names: Vec<String> = Vec::new();
            for c in &o.children {
                match c.tag {
                    ChildTag::Dimension | ChildTag::Resource => {
                        let bal = matches!(c.prop("Balance"), Some(MdValue::Bool(true)));
                        if corr && !bal {
                            cfg_names.push(format!("{}Дт", c.name));
                            cfg_names.push(format!("{}Кт", c.name));
                        } else {
                            cfg_names.push(c.name.clone());
                        }
                    }
                    ChildTag::Attribute => cfg_names.push(c.name.clone()),
                    _ => {}
                }
            }
            for ca in super::generated::catalog_common_attrs(cfg, o, true)
                .into_iter()
                .chain(super::generated::catalog_common_attrs(cfg, o, false))
            {
                cfg_names.push(ca.name.clone());
            }
            cfg_names.sort_by_key(|n| collation_key(n));
            for (id, name) in (first_cfg..).zip(cfg_names) {
                fields.push(ListField {
                    id,
                    en: None,
                    ru: name,
                    always: false,
                });
            }
            let order_fields: &'static [&'static str] = if has_adj {
                &["Период", "УточнениеПериода"]
            } else {
                &["Период"]
            };
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: "Период",
                order_fields,
                key_type: generated(o, "RecordKey")
                    .ok_or_else(|| unobserved("the record key type of the main table"))?,
                hierarchical: false,
                slice_last: false,
                records_with_ext_dims,
                by_executive: None,
            }
        }
        _ => {
            let periodic = text_prop(o, "InformationRegisterPeriodicity")
                .is_some_and(|p| p != "Nonperiodical");
            if text_prop(o, "WriteMode").is_some_and(|m| m != "Independent") {
                if !periodic || slice_last {
                    return Err(unobserved(
                        "a dynamic list of a nonperiodic information register subordinate to a recorder",
                    ));
                }
                let by_position = text_prop(o, "InformationRegisterPeriodicity")
                    .is_some_and(|p| p == "RecorderPosition");
                let recorder = if by_position { 5 } else { 4 };
                let mut fields = vec![
                    std(2, "LineNumber", "НомерСтроки"),
                    std(3, "Period", "Период"),
                    std(recorder, "Recorder", "Регистратор"),
                ];
                let mut standard = vec![
                    ("Active", "Активность"),
                    ("LineNumber", "НомерСтроки"),
                    ("Period", "Период"),
                    ("Recorder", "Регистратор"),
                ];
                if by_position {
                    standard.insert(3, ("PointInTime", "МоментВремени"));
                }
                fields.extend(attrs(
                    recorder + 1,
                    &[ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute],
                ));
                return Ok(MainTable {
                    closed: Default::default(),
                    computed: Vec::new(),
                    own_query: None,
                    own: None,
                    own_types: Vec::new(),
                    own_virtual: false,
                    cond: Vec::new(),
                    object: o,
                    fields,
                    standard,
                    order: "Период",
                    order_fields: &["Период"],
                    key_type: generated(o, "RecordKey")
                        .ok_or_else(|| unobserved("the record key type of the main table"))?,
                    hierarchical: false,
                    slice_last: false,
                    records_with_ext_dims: false,
                    by_executive: None,
                });
            }
            if !periodic && slice_last {
                return Err(unobserved(
                    "a dynamic list of SliceLast of a nonperiodical information register",
                ));
            }
            let (fields, standard, order): (
                Vec<ListField>,
                Vec<(&'static str, &'static str)>,
                &'static [&'static str],
            ) = if periodic {
                let mut f = vec![std(1, "Period", "Период")];
                f.extend(attrs(
                    2,
                    &[ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute],
                ));
                (f, vec![("Period", "Период")], &["Период"])
            } else {
                (
                    attrs(
                        1,
                        &[ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute],
                    ),
                    Vec::new(),
                    &[],
                )
            };
            MainTable {
                closed: Default::default(),
                computed: Vec::new(),
                own_query: None,
                own: None,
                own_types: Vec::new(),
                own_virtual: false,
                cond: Vec::new(),
                object: o,
                fields,
                standard,
                order: order.first().copied().unwrap_or(""),
                order_fields: order,
                key_type: generated(o, "RecordKey")
                    .ok_or_else(|| unobserved("the record key type of the main table"))?,
                hierarchical: false,
                slice_last,
                records_with_ext_dims: false,
                by_executive: None,
            }
        }
    })
}

pub(crate) fn used_fields(
    t: &MainTable,
    items: &[form_model::Item],
    attr: &str,
    use_always: &[String],
    own: bool,
    stored: Option<&[(String, u32)]>,
) -> Result<Vec<ListField>, QueryError> {
    used_fields_with_rights(
        t,
        items,
        attr,
        use_always,
        own,
        stored,
        &super::rights::FormRights::default(),
    )
}

pub(crate) fn standard_pair(t: &MainTable, name: &str) -> Option<&'static str> {
    t.standard.iter().find_map(|(en, ru)| {
        same_word(en, name)
            .then_some(*ru)
            .or_else(|| same_word(ru, name).then_some(*en))
    })
}

pub(super) fn query_has_column(text: &str, name: &str) -> bool {
    let clean = strip_query_comments(text);
    let Ok((_, main)) = split_batch(&clean) else {
        return false;
    };
    let tokens = words(&main);
    let select = selection(&tokens);
    select_items(select)
        .iter()
        .any(|i| i.last().is_some_and(|c| same_word(c, name)))
}

pub(crate) fn known_by_query(
    cfg: &Configuration,
    t: &MainTable,
    known: Vec<(String, u32)>,
) -> Vec<(String, u32)> {
    let Some(own) = &t.own else {
        return known;
    };
    let named = super::session::compat_code(cfg) >= 80318;
    known
        .into_iter()
        .map(|(n, id)| {
            let pair = t.standard.iter().find(|(en, ru)| *en == n || *ru == n);
            let column = pair.and_then(|(_, ru)| own.columns.iter().find(|c| c.name == *ru));
            match (pair, column) {
                (Some((_, ru)), Some(c)) if named || c.en.is_none() => (ru.to_string(), id),
                (Some((en, _)), Some(_)) => (en.to_string(), id),
                _ => (n, id),
            }
        })
        .collect()
}

pub(crate) fn used_fields_with_rights(
    t: &MainTable,
    items: &[form_model::Item],
    attr: &str,
    use_always: &[String],
    own: bool,
    stored: Option<&[(String, u32)]>,
    rights: &super::rights::FormRights,
) -> Result<Vec<ListField>, QueryError> {
    fields_of(t, items, attr, use_always, false, own, stored, rights)
}

pub(crate) fn row_fields_with_rights(
    t: &MainTable,
    items: &[form_model::Item],
    attr: &str,
    use_always: &[String],
    own: bool,
    stored: Option<&[(String, u32)]>,
    rights: &super::rights::FormRights,
) -> Result<Vec<ListField>, QueryError> {
    fields_of(t, items, attr, use_always, true, own, stored, rights)
}

pub(crate) fn field_numbers(all: &[&str], order: &[&str]) -> Vec<u32> {
    let key = |n: &str| bsl_prim::fold_name(n);
    let all: Vec<String> = all.iter().map(|a| key(a)).collect();
    let mut walked: Vec<String> = Vec::new();
    let mut n = 0u32;
    let mut out = Vec::with_capacity(order.len());
    for f in order {
        let k = key(f);
        let before = all
            .iter()
            .filter(|a| **a < k && !walked.contains(a))
            .count();
        n += u32::try_from(before).unwrap_or(u32::MAX) + 1;
        out.push(n);
        walked.push(k);
    }
    out
}

fn own_data<'t>(t: &'t MainTable<'t>) -> Vec<&'t str> {
    if let Some(own) = &t.own {
        return own
            .columns
            .iter()
            .map(|c| c.en.unwrap_or(c.name.as_str()))
            .collect();
    }
    let mut all: Vec<&str> = t
        .standard
        .iter()
        .map(|(en, _)| *en)
        .filter(|en| !(t.object.kind == MdKind::DocumentJournal && *en == "PointInTime"))
        .collect();
    all.extend(
        t.fields
            .iter()
            .filter(|f| f.en.is_none())
            .map(|f| f.ru.as_str()),
    );
    all.extend(
        t.object
            .children
            .iter()
            .filter(|c| c.tag == ChildTag::TabularSection)
            .map(|c| c.name.as_str()),
    );
    all
}

#[allow(clippy::too_many_arguments)]
fn fields_of(
    t: &MainTable,
    items: &[form_model::Item],
    attr: &str,
    use_always: &[String],
    shown_only: bool,
    own: bool,
    stored: Option<&[(String, u32)]>,
    rights: &super::rights::FormRights,
) -> Result<Vec<ListField>, QueryError> {
    fn walk(
        items: &[form_model::Item],
        shown_only: bool,
        invisible: bool,
        rights: &super::rights::FormRights,
        out: &mut Vec<String>,
    ) {
        for it in items {
            if rights.unviewable_items.contains(&it.name) {
                continue;
            }
            let hidden_by_user_vis = (it.props.user_visible_common == Some(false)
                && !rights.user_shown_items.contains(&it.name))
                || rights.user_hidden_items.contains(&it.name);
            if shown_only && hidden_by_user_vis {
                continue;
            }
            if let Some(p) = &it.props.data_path
                && !(shown_only && invisible && it.props.visible == Some(false))
            {
                out.push(p.clone());
            }
            walk(&it.children, shown_only, invisible, rights, out);
        }
    }
    let invisible = t.own_query.is_some();
    let mut paths = Vec::new();
    walk(items, false, invisible, rights, &mut paths);
    let mut shown = Vec::new();
    walk(items, true, invisible, rights, &mut shown);
    let in_items: Vec<String> = paths
        .iter()
        .filter_map(|p| p.strip_prefix(attr).and_then(|r| r.strip_prefix('.')))
        .map(|r| r.split('.').next().unwrap_or(r).to_string())
        .collect();
    for f in use_always {
        let field = f.split('.').next().unwrap_or(f);
        if t.missing(field) {
            return Err(unobserved(format!(
                "the field {field} of a dynamic list used always that its main table does not have"
            )));
        }
        let p = format!("{attr}.{f}");
        shown.push(p.clone());
        paths.push(p);
    }
    let mut used: Vec<ListField> = Vec::new();
    let mut visible: Vec<u32> = Vec::new();
    for p in paths {
        let Some(rest) = p.strip_prefix(attr).and_then(|r| r.strip_prefix('.')) else {
            continue;
        };
        let field = rest.split('.').next().unwrap_or(rest);
        if t.missing(field) {
            continue;
        }
        let of_data;
        let f = match t
            .fields
            .iter()
            .find(|f| field_matches(f, field))
            .or_else(|| {
                let other = standard_pair(t, field)?;
                t.fields.iter().find(|f| field_matches(f, other))
            }) {
            Some(f) => f,
            None => {
                of_data = standard_of_document(t, field)
                    .ok_or_else(|| unobserved(format!("the field {field} of a dynamic list")))?;
                &of_data
            }
        };
        if shown.contains(&p) {
            visible.push(f.id);
        }
        if !used.iter().any(|u| u.id == f.id) {
            used.push(ListField {
                always: !in_items.iter().any(|i| field_matches(f, i)),
                ..f.clone()
            });
        }
    }
    let ids: Vec<u32> = if own {
        let order: Vec<&str> = used.iter().map(ListField::name_en).collect();
        field_numbers(&own_data(t), &order)
    } else {
        used.iter().map(|f| f.id).collect()
    };
    let ids: Vec<u32> = used
        .iter()
        .zip(ids)
        .map(|(f, id)| {
            let unmapped = || stored.and_then(|m| unmapped_number(m, t, f.name_en()));
            match stored_number(stored, f.name_en(), stored_number(stored, &f.ru, 0)) {
                0 => unmapped().unwrap_or(id),
                n => n,
            }
        })
        .collect();
    let mut out: Vec<ListField> = used
        .into_iter()
        .zip(ids)
        .filter(|(f, _)| !shown_only || visible.contains(&f.id))
        .map(|(f, id)| ListField { id, ..f })
        .collect();
    out.sort_by_key(|f| f.id);
    Ok(out)
}

fn standard_of_document(t: &MainTable, field: &str) -> Option<ListField> {
    if t.object.kind != MdKind::Document || t.own_query.is_some() {
        return None;
    }
    let (en, ru) = *(t.standard.iter()).find(|(en, ru)| *en == field || *ru == field)?;
    let id = match en {
        "DeletionMark" => 2,
        "Posted" => 5,
        _ => return None,
    };
    Some(ListField {
        id,
        en: Some(en),
        ru: ru.to_string(),
        always: false,
    })
}

pub(crate) fn table_object<'a>(cfg: &'a Configuration, name: &str) -> Option<&'a MdObject> {
    let (kind, obj) = name.split_once('.')?;
    if kind == "FilterCriterion" || kind == "КритерийОтбора" {
        return cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::FilterCriterion && o.name == obj);
    }
    let kind = appobj::model::ObjKind::from_word(kind)?.md_kind();
    let obj = match obj.rsplit_once('.') {
        Some((o, "SliceLast" | "СрезПоследних")) if kind == MdKind::InformationRegister => {
            o
        }
        Some((o, "TasksByExecutive" | "ЗадачиПоИсполнителю")) if kind == MdKind::Task => {
            o
        }
        Some((o, "RecordsWithExtDimensions" | "ДвиженияССубконто"))
            if kind == MdKind::AccountingRegister =>
        {
            o
        }
        _ => obj,
    };
    cfg.objects.iter().find(|o| o.kind == kind && o.name == obj)
}

pub(crate) fn find_table<'i>(
    items: &'i [form_model::Item],
    attr: &str,
) -> Option<&'i form_model::Item> {
    for it in items {
        if matches!(it.kind, form_model::ItemKind::Table)
            && it
                .props
                .data_path
                .as_deref()
                .is_some_and(|d| crate::names::same(d, attr))
        {
            return Some(it);
        }
        if let Some(t) = find_table(&it.children, attr) {
            return Some(t);
        }
    }
    None
}

fn table_event(items: &[form_model::Item], attr: &str, event: &str) -> Option<(String, String)> {
    items.iter().find_map(|it| {
        if it.kind == form_model::ItemKind::Table
            && it.props.data_path.as_deref() == Some(attr)
            && let Some((_, h)) = it.props.events.iter().find(|(e, _)| e == event)
        {
            return Some((it.name.clone(), h.clone()));
        }
        table_event(&it.children, attr, event)
    })
}

pub(crate) fn table_id(items: &[form_model::Item], attr: &str) -> Option<i32> {
    for it in items {
        if it.kind == form_model::ItemKind::Table && it.props.data_path.as_deref() == Some(attr) {
            return Some(it.id);
        }
        if let Some(id) = table_id(&it.children, attr) {
            return Some(id);
        }
    }
    None
}

fn is_leaf_field(kind: &form_model::ItemKind) -> bool {
    use form_model::ItemKind as K;
    !matches!(
        kind,
        K::Table
            | K::UsualGroup
            | K::Pages
            | K::Page
            | K::ColumnGroup
            | K::ButtonGroup
            | K::CommandBar
            | K::Popup
            | K::Button
            | K::AutoCommandBar
            | K::ContextMenu
            | K::ExtendedTooltip
            | K::LabelDecoration
            | K::PictureDecoration
            | K::SearchStringAddition
            | K::SearchControlAddition
            | K::ViewStatusAddition
    )
}

fn item_visible(it: &form_model::Item, runtime: Option<&crate::items::ItemsObject>) -> bool {
    if let Some(bsl_vm::Value::Bool(b)) = runtime
        .and_then(|a| a.by_name(&it.name))
        .and_then(|o| o.property("Видимость"))
    {
        return b;
    }
    it.props.visible != Some(false)
}

fn item_user_visible(
    it: &form_model::Item,
    runtime: Option<&crate::items::ItemsObject>,
    user_hidden: &std::collections::BTreeSet<String>,
    rights: &super::rights::FormRights,
) -> bool {
    if let Some(bsl_vm::Value::Bool(b)) = runtime
        .and_then(|a| a.by_name(&it.name))
        .and_then(|o| o.property("ПользовательскаяВидимость"))
    {
        return b;
    }
    !user_hidden.contains(&it.name)
        && (it.props.user_visible_common != Some(false)
            || rights.user_shown_items.contains(&it.name))
}

pub(crate) fn table_connected(
    items: &[form_model::Item],
    runtime_items: Option<&bsl_vm::Value>,
    fo_hidden: &std::collections::BTreeSet<String>,
    user_hidden: &std::collections::BTreeSet<String>,
    rights: &super::rights::FormRights,
    attr: &str,
) -> bool {
    use form_model::ItemKind as K;
    let runtime = runtime_items
        .and_then(bsl_vm::Value::as_object)
        .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>());
    let pass1_uvis = |it: &form_model::Item| -> bool {
        !fo_hidden.contains(&it.name)
            && !rights.unviewable_items.contains(&it.name)
            && item_user_visible(it, runtime, user_hidden, rights)
    };
    fn find_live_table<'i>(
        items: &'i [form_model::Item],
        attr: &str,
        pass1_uvis: &impl Fn(&form_model::Item) -> bool,
    ) -> Option<&'i str> {
        for it in items {
            if !pass1_uvis(it) {
                continue;
            }
            if it.kind == K::Table
                && it
                    .props
                    .data_path
                    .as_deref()
                    .is_some_and(|p| same_word(p, attr))
            {
                return Some(it.name.as_str());
            }
            if let Some(name) = find_live_table(&it.children, attr, pass1_uvis) {
                return Some(name);
            }
        }
        None
    }
    let Some(table_name) = find_live_table(items, attr, &pass1_uvis) else {
        return false;
    };
    fn has_visible_field(
        items: &[form_model::Item],
        attr: &str,
        table_name: &str,
        runtime: Option<&crate::items::ItemsObject>,
        pass1_uvis: &impl Fn(&form_model::Item) -> bool,
    ) -> bool {
        for it in items {
            if !pass1_uvis(it) || !item_visible(it, runtime) {
                continue;
            }
            if is_leaf_field(&it.kind)
                && let Some(dp) = it.props.data_path.as_deref()
            {
                let parts: Vec<&str> = dp.split('.').collect();
                if parts.len() >= 2 && same_word(parts[0], attr) {
                    return true;
                }
                if parts.len() >= 4
                    && (same_word(parts[0], "Items") || same_word(parts[0], "Элементы"))
                    && same_word(parts[1], table_name)
                    && (same_word(parts[2], "CurrentData") || same_word(parts[2], "ТекущиеДанные"))
                {
                    return true;
                }
            }
            if has_visible_field(&it.children, attr, table_name, runtime, pass1_uvis) {
                return true;
            }
        }
        false
    }
    has_visible_field(items, attr, table_name, runtime, &pass1_uvis)
}

pub(crate) fn table_visible_for_dsfd(
    items: &[form_model::Item],
    runtime_items: Option<&bsl_vm::Value>,
    fo_hidden: &std::collections::BTreeSet<String>,
    user_hidden: &std::collections::BTreeSet<String>,
    rights: &super::rights::FormRights,
    attr: &str,
) -> bool {
    use form_model::ItemKind as K;
    let runtime = runtime_items
        .and_then(bsl_vm::Value::as_object)
        .and_then(|o| o.as_any().downcast_ref::<crate::items::ItemsObject>());
    fn walk(
        items: &[form_model::Item],
        attr: &str,
        runtime: Option<&crate::items::ItemsObject>,
        fo_hidden: &std::collections::BTreeSet<String>,
        user_hidden: &std::collections::BTreeSet<String>,
        rights: &super::rights::FormRights,
    ) -> bool {
        for it in items {
            if fo_hidden.contains(&it.name)
                || rights.unviewable_items.contains(&it.name)
                || !item_user_visible(it, runtime, user_hidden, rights)
                || !item_visible(it, runtime)
            {
                continue;
            }
            if it.kind == K::Table
                && it
                    .props
                    .data_path
                    .as_deref()
                    .is_some_and(|p| same_word(p, attr))
            {
                return true;
            }
            if walk(&it.children, attr, runtime, fo_hidden, user_hidden, rights) {
                return true;
            }
        }
        false
    }
    walk(items, attr, runtime, fo_hidden, user_hidden, rights)
}

pub(crate) fn table_representation<'i>(
    items: &'i [form_model::Item],
    attr: &str,
) -> Option<&'i str> {
    for it in items {
        if it.kind == form_model::ItemKind::Table && it.props.data_path.as_deref() == Some(attr) {
            return it.props.representation.as_deref();
        }
        if let Some(r) = table_representation(&it.children, attr) {
            return Some(r);
        }
    }
    None
}

fn table_text(form_text: &str, attr: &str, tag: &str) -> Option<String> {
    let doc = xml_tree::parse(form_text).ok()?;
    let text = |n: roxmltree::Node, t: &str| {
        n.children()
            .find(|c| c.tag_name().name() == t)
            .and_then(|c| c.text())
            .map(str::trim)
            .map(str::to_string)
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Table")
        .find(|n| text(*n, "DataPath").as_deref() == Some(attr))
        .and_then(|n| text(n, tag))
}

pub(crate) fn customized_value(
    cfg: &Configuration,
    l: &super::rows::ListRef,
    items: &[form_model::Item],
    hidden: &[String],
    version: u32,
) -> Result<String, QueryError> {
    fn walk(items: &[form_model::Item], hidden: &[String], out: &mut Vec<String>) {
        for it in items {
            if hidden.contains(&it.name)
                && let Some(p) = &it.props.data_path
            {
                out.push(p.clone());
            }
            walk(&it.children, hidden, out);
        }
    }
    if l.manual.is_some() {
        return Err(unobserved(
            "the settings of the form of a list with a query of its own",
        ));
    }
    let t = main_table(cfg, &l.main)?;
    let mut paths = Vec::new();
    walk(items, hidden, &mut paths);
    let gone: Vec<u32> = paths
        .iter()
        .filter_map(|p| {
            p.strip_prefix(l.attr.as_str())
                .and_then(|r| r.strip_prefix('.'))
        })
        .map(|r| r.split('.').next().unwrap_or(r))
        .filter_map(|f| {
            let own = standard_of_document(&t, f)
                .and_then(|x| l.used.borrow().iter().find(|u| u.en == x.en).map(|u| u.id));
            own.or_else(|| Some(t.fields.iter().find(|x| x.ru == f || x.en == Some(f))?.id))
        })
        .collect();
    let rows: Vec<ListField> = l
        .used
        .borrow()
        .iter()
        .filter(|u| !l.hidden.borrow().contains(&u.id) && !gone.contains(&u.id))
        .cloned()
        .collect();
    let more = 2 * l.chars.len() as u32;
    let mut out = format!(
        "<uo:v><DynamicList xmlns=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" ChangeState=\"{}\">",
        40 + more
    );
    if !l.chars.is_empty() {
        let named: Vec<(String, u32)> = match super::descr::stored_field_map(cfg, l.form, &l.attr)?
        {
            Some(m) => m,
            None => l
                .used
                .borrow()
                .iter()
                .map(|f| (f.name_en().to_string(), f.id))
                .collect(),
        };
        let used = named
            .iter()
            .map(|(n, id)| (n.clone(), *id))
            .chain(l.chars.iter().map(|c| (c.en(), c.id)));
        for (name, id) in used {
            out.push_str(&format!("<UsedField ID=\"{id}\" Name=\""));
            escape(&name, &mut out);
            out.push_str("\"/>");
        }
        for c in &l.chars {
            out.push_str(&format!(
                "<DataPaths><id>{}</id><id>{}</id></DataPaths>",
                c.ref_id, c.id
            ));
        }
    }
    out.push_str("<DataPaths><id>10000000</id></DataPaths><SettingsComposer/><AdditionalData>");
    out.push_str(&base64_lines(&additional_data(
        &t,
        &rows,
        &l.chars,
        Some(l.table),
        &std::collections::BTreeSet::new(),
        &l.closed,
    )));
    out.push_str(&format!(
        "</AdditionalData><ChangesVersion>{}</ChangesVersion></DynamicList></uo:v>",
        version + more
    ));
    Ok(out)
}

fn additional_data(
    t: &MainTable,
    used: &[ListField],
    chars: &[CharColumn],
    table: Option<i32>,
    fo_disabled: &std::collections::BTreeSet<String>,
    closed: &super::rights::ClosedFields,
) -> Vec<u8> {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let l = BinNode::List;
    let mut names: Vec<BinNode> = Vec::new();
    let mut count = 0;
    let mut push = |names: &mut Vec<BinNode>, en: Option<&str>, ru: &str| {
        if t.closes(closed, en, ru) {
            return;
        }
        count += 1;
        match en {
            Some(en) => {
                names.push(s(en));
                names.push(s(ru));
            }
            None => {
                names.push(s(ru));
                names.push(i(0));
            }
        }
    };
    let journal = t.object.kind == MdKind::DocumentJournal;
    if let Some(own) = &t.own {
        let shown: Vec<&ListField> = used.iter().filter(|f| f.en != Some("Ref")).collect();
        let mut pass1: Vec<(Option<&str>, &str)> = shown
            .iter()
            .filter(|f| f.en.is_some() || !fo_disabled.contains(&f.ru))
            .map(|f| (f.en, f.ru.as_str()))
            .collect();
        pass1.sort_by_key(|(en, ru)| collation_key(en.unwrap_or(ru)));
        for (en, ru) in &pass1 {
            push(&mut names, *en, ru);
        }
        let mut pass2: Vec<(Option<&str>, &str)> = own
            .columns
            .iter()
            .filter(|c| !fo_disabled.contains(&c.name))
            .filter(|c| {
                !pass1.iter().any(|(en, ru)| match (c.en, *en) {
                    (Some(a), Some(b)) => a == b,
                    _ => same_word(&c.name, ru),
                })
            })
            .map(|c| (c.en, c.name.as_str()))
            .collect();
        pass2.sort_by_key(|(en, ru)| collation_key(en.unwrap_or(ru)));
        for (en, ru) in pass2 {
            push(&mut names, en, ru);
        }
        if t.own_virtual || !own.param_names.is_empty() || !own.available_params.is_empty() {
            push(&mut names, Some("DataParameters"), "ПараметрыДанных");
        }
    } else {
        let shown: Vec<&ListField> = used.iter().filter(|f| f.en != Some("Ref")).collect();
        let mut standard_used: Vec<&ListField> =
            shown.iter().copied().filter(|f| f.en.is_some()).collect();
        standard_used.sort_by_key(|f| f.en.unwrap_or(""));
        let mut own_used: Vec<&ListField> = shown
            .iter()
            .copied()
            .filter(|f| f.en.is_none() && !fo_disabled.contains(&f.ru))
            .collect();
        own_used.sort_by_key(|f| collation_key(&f.ru));
        let char_names: Vec<(String, String)> = chars
            .iter()
            .filter(|c| c.via.is_none())
            .map(|c| (c.en(), c.ru()))
            .collect();
        let mut standard_names: Vec<(&str, &str)> = standard_used
            .iter()
            .map(|f| (f.en.unwrap_or(""), f.ru.as_str()))
            .chain(char_names.iter().map(|(en, ru)| (en.as_str(), ru.as_str())))
            .collect();
        standard_names.sort_by_key(|(en, _)| *en);
        for (en, ru) in standard_names {
            push(&mut names, Some(en), ru);
        }
        let via_names: Vec<String> = chars
            .iter()
            .filter(|c| c.via.is_some())
            .map(CharColumn::en)
            .collect();
        let mut own_names: Vec<(Option<&str>, &str)> = own_used
            .iter()
            .map(|f| (f.en, f.ru.as_str()))
            .chain(via_names.iter().map(|n| (None, n.as_str())))
            .collect();
        own_names.sort_by_key(|(_, n)| collation_key(n));
        for (en, ru) in own_names {
            push(&mut names, en, ru);
        }
        for (en, ru) in &t.standard {
            if journal && *en == "PointInTime" {
                continue;
            }
            if !shown.iter().any(|f| f.en == Some(*en)) {
                push(&mut names, Some(en), ru);
            }
        }
        if t.object.kind == MdKind::FilterCriterion || t.records_with_ext_dims {
            push(&mut names, Some("DataParameters"), "ПараметрыДанных");
        }
        let mut own: Vec<&str> = t
            .fields
            .iter()
            .filter(|f| f.en.is_none())
            .map(|f| f.ru.as_str())
            .chain(
                t.object
                    .children
                    .iter()
                    .filter(|c| {
                        matches!(
                            c.tag,
                            ChildTag::Attribute | ChildTag::AccountingFlag | ChildTag::Column
                        )
                    })
                    .map(|c| c.name.as_str()),
            )
            .filter(|n| !used.iter().any(|u| u.en.is_none() && u.ru == *n))
            .chain(
                t.object
                    .children
                    .iter()
                    .filter(|c| c.tag == ChildTag::TabularSection)
                    .map(|c| c.name.as_str()),
            )
            .filter(|n| !fo_disabled.contains(*n))
            .collect();
        own.sort_by_key(|n| collation_key(n));
        own.dedup();
        for n in own {
            push(&mut names, None, n);
        }
        if t.own_virtual {
            push(&mut names, Some("DataParameters"), "ПараметрыДанных");
        }
    }
    let mut list = vec![i(count)];
    list.extend(names);
    let unlimited: Vec<&str> = used
        .iter()
        .filter(|f| f.en.is_none())
        .filter(|f| {
            let unlimited_string = |td: &md_model::TypeDescription| {
                td.types.len() == 1
                    && td.types.iter().all(|x| x.name.to_string() == "xs:string")
                    && td.string.is_some_and(|q| q.length == 0)
            };
            t.object
                .attributes()
                .any(|a| a.name == f.ru && a.type_desc().is_some_and(unlimited_string))
                || t.own_types
                    .iter()
                    .chain(t.computed.iter())
                    .any(|(n, td)| *n == f.ru && unlimited_string(td))
        })
        .map(|f| f.ru.as_str())
        .collect();
    let unlimited: Vec<&str> = (journal && used.iter().any(|f| f.en == Some("Type")))
        .then_some("Тип")
        .into_iter()
        .chain(unlimited)
        .collect();
    let char_ru: Vec<String> = chars
        .iter()
        .filter(|c| c.multiple)
        .map(CharColumn::ru)
        .collect();
    let mut entries: Vec<(&str, i128)> = unlimited.iter().map(|n| (*n, 2)).collect();
    entries.extend(char_ru.iter().map(|n| (n.as_str(), 3)));
    let mut first = vec![i(entries.len() as i128)];
    first.extend(entries.iter().map(|(n, b)| l(vec![s(n), i(*b), i(0)])));
    let in_group = |bit: i128| -> Vec<BinNode> {
        entries
            .iter()
            .enumerate()
            .filter(|(_, (_, b))| b & bit != 0)
            .map(|(k, _)| i(k as i128))
            .collect()
    };
    let one = in_group(1);
    let indexes = in_group(2);
    let table_part = match table {
        Some(id) => l(vec![
            i(1),
            i(i128::from(id)),
            l(vec![
                i(1),
                l(vec![
                    l(first),
                    l(vec![
                        i(one.len() as i128),
                        l(one),
                        i(indexes.len() as i128),
                        l(indexes),
                        i(0),
                        l(vec![]),
                    ]),
                ]),
            ]),
        ]),
        None => l(vec![i(0)]),
    };
    brace::binary::encode_all(&[l(vec![i(1), l(list), table_part, i(0)])])
}

pub(crate) fn collation_key(n: &str) -> String {
    bsl_prim::fold_name(n).replace('ё', "е")
}

pub(crate) fn base64_lines(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut flat = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        flat.push(A[(n >> 18) as usize & 63] as char);
        flat.push(A[(n >> 12) as usize & 63] as char);
        flat.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        flat.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    let mut out = String::with_capacity(flat.len() + flat.len() / 64);
    for (k, ch) in flat.chars().enumerate() {
        out.push(ch);
        if (k + 1) % 64 == 0 {
            out.push('\n');
        }
    }
    out
}

fn auto_order_items(fields: &[&str]) -> String {
    let mut s = String::new();
    for (i, field) in fields.iter().enumerate() {
        s.push_str(&format!(
            "<dcsset:item xsi:type=\"dcsset:OrderItemField\" iID=\"{}\"><dcsset:field>",
            i + 1
        ));
        escape(field, &mut s);
        s.push_str("</dcsset:field><dcsset:orderType>Asc</dcsset:orderType></dcsset:item>");
    }
    s
}

fn order_items(order: &[(String, String)]) -> String {
    let mut s = String::new();
    for (i, (field, kind)) in order.iter().enumerate() {
        s.push_str(&format!(
            "<dcsset:item xsi:type=\"dcsset:OrderItemField\" iID=\"{}\"><dcsset:field>",
            i + 1
        ));
        escape(field, &mut s);
        s.push_str("</dcsset:field><dcsset:orderType>");
        escape(kind, &mut s);
        s.push_str("</dcsset:orderType></dcsset:item>");
    }
    s
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the opening of one list"
)]
pub(crate) fn loaded_user_settings(
    app: &appobj::Application,
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    form: &str,
    purpose: &str,
    form_id: brace::Guid,
    items: &[form_model::Item],
    form_text: &str,
    name: &str,
) -> Option<LoadedVariant> {
    let table = item_named(items, table_id(items, name)?)?;
    if !reads_user_settings(cfg, &list_attr(form_text, name), form_id) {
        return None;
    }
    kept_user_settings(
        app,
        ex,
        cfg,
        (form, &table, purpose),
        form_id,
        form_text,
        name,
    )
    .ok()?
    .filter(|v| !v.order.is_empty() || v.wire.is_some())
}

fn reads_user_settings(cfg: &Configuration, attr: &ListAttr, form: brace::Guid) -> bool {
    !attr.manual_query
        && !attr.shows_filter()
        && attr
            .list_settings
            .iter()
            .any(|s| s.name == "order" && s.user_id.is_some())
        && !super::call::list_settings_events(cfg, form)
}

pub(crate) struct Unread {
    pub(crate) order_alone: bool,
    pub(crate) file: Option<Vec<u8>>,
}

type Files = Vec<(String, Vec<u8>)>;

fn kept_settings_files(
    app: &appobj::Application,
    ex: &mut bsl_vm::Execution,
    (form, table_name, purpose): (&str, &str, &str),
) -> Result<Option<Files>, Unread> {
    const UNKNOWN: Unread = Unread {
        order_alone: false,
        file: None,
    };
    let object = if purpose.is_empty() {
        format!("{form}.{table_name}/ТекущиеПользовательскиеНастройки")
    } else {
        format!("{form}.{table_name}/{purpose}/ТекущиеПользовательскиеНастройки")
    };
    let user = match ex.call_global("ИмяПользователя", &mut []) {
        Ok(bsl_vm::Value::String(s)) => s.to_string_lossy(),
        _ => return Err(UNKNOWN),
    };
    Ok(
        match appobj::system_settings_files(app, &object, "", &user).map_err(|_| UNKNOWN)? {
            Some(f) => Some(f),
            None => {
                let key_object = object.replace(
                    "/ТекущиеПользовательскиеНастройки",
                    "/КлючТекущихПользовательскихНастроек",
                );
                let record = appobj::system_settings_record(app, &key_object, "", &user)
                    .map_err(|_| UNKNOWN)?;
                let Some(text) = record.and_then(|r| r.text).filter(|t| t != "{\"U\"}") else {
                    return Ok(None);
                };
                let key = text
                    .strip_prefix("{\"S\",\"")
                    .and_then(|t| t.strip_suffix("\"}"))
                    .ok_or(UNKNOWN)?
                    .replace("\"\"", "\"");
                appobj::settings_files_in(
                    app,
                    "DynListSettings",
                    &format!("{form}.{table_name}"),
                    &key,
                    &user,
                )
                .map_err(|_| UNKNOWN)?
            }
        },
    )
}

pub(crate) fn list_presentation(cfg: &Configuration, main: Option<&str>, other: &str) -> String {
    main.and_then(|m| main_table(cfg, m).ok()).map_or_else(
        || other.to_owned(),
        |t| super::query::extended_list_presentation(t.object),
    )
}

std::thread_local! {
    static ONCE: std::cell::RefCell<std::collections::HashMap<String, String>> = std::cell::RefCell::default();
}

pub(crate) fn told_once(text: &str) -> Option<String> {
    ONCE.with(|o| o.borrow().get(text).cloned())
}

pub(crate) fn forget_told_once() {
    ONCE.with(|o| o.borrow_mut().clear());
}

pub(crate) fn tell_once(
    ex: &mut bsl_vm::Execution,
    form: &str,
    text: String,
) -> Result<(), QueryError> {
    ex.call_global("Сообщить", &mut [bsl_vm::Arg::Val(text.as_str().into())])
        .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
    ONCE.with(|o| o.borrow_mut().insert(text, form.to_owned()));
    Ok(())
}

pub(crate) fn tell_not_applied(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    (form, main): (&str, Option<&str>),
    what: &str,
    why: &str,
) -> Result<(), QueryError> {
    let list = list_presentation(cfg, main, form);
    tell_once(
        ex,
        form,
        format!("{what} списка «{list}» не применены: {why}."),
    )
}

pub(crate) fn tell_not_read(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    (form, main): (&str, Option<&str>),
) -> Result<(), QueryError> {
    let list = list_presentation(cfg, main, form);
    let text = format!(
        "Строки списка «{list}» не показаны: Yellowcode не смог применить сохранённый отбор."
    );
    match tell_once(ex, form, text) {
        Err(e) if !super::list_told::ends_opening(&e) => {
            eprintln!(
                "yellowcode: {form}: the list without rows is not told: {}",
                e.told()
            );
            Ok(())
        }
        told => told,
    }
}

pub(crate) fn keeps_user_settings(
    app: &appobj::Application,
    ex: &mut bsl_vm::Execution,
    table: (&str, &str, &str),
) -> bool {
    !matches!(kept_settings_files(app, ex, table), Ok(None))
}

pub(crate) fn kept_user_settings_value(
    app: &appobj::Application,
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    table: (&str, &str, &str),
    attr: &ListAttr,
) -> Result<Option<bsl_vm::Value>, QueryError> {
    let unread = |ex: &mut bsl_vm::Execution, why: &str| {
        eprintln!(
            "yellowcode: {}.{}: the user settings kept for the list are not applied: {why}",
            table.0, table.1
        );
        tell_not_applied(
            ex,
            cfg,
            (table.0, attr.main_table.as_deref()),
            "Сохранённые настройки",
            "Yellowcode не удалось их прочитать",
        )
    };
    let files = match kept_settings_files(app, ex, table) {
        Ok(Some(files)) => files,
        Ok(None) => return Ok(None),
        Err(_) => {
            unread(ex, "their record is not read")?;
            return Ok(None);
        }
    };
    let Some((_, file)) = files.iter().find(|(n, _)| n == "f0000000001") else {
        unread(ex, "a record without settings")?;
        return Ok(None);
    };
    let file = match attr.main_table.as_deref().map(|m| main_table(cfg, m)) {
        Some(Ok(main)) => attr.renamed_settings(&main, file),
        _ => file.into(),
    };
    match dcs_objects::user_settings_from_xml(ex, &file) {
        Ok(v) => Ok(Some(v)),
        Err(e) => {
            let e = ex.call_error(e);
            unread(ex, &super::exc_text(&e))?;
            Ok(None)
        }
    }
}

pub(crate) fn kept_user_settings(
    app: &appobj::Application,
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    (form, table_name, purpose): (&str, &str, &str),
    form_id: brace::Guid,
    form_text: &str,
    name: &str,
) -> Result<Option<LoadedVariant>, Unread> {
    let attr = list_attr(form_text, name);
    let Some(files) = kept_settings_files(app, ex, (form, table_name, purpose))? else {
        return Ok(None);
    };
    let applied = || {
        if !reads_user_settings(cfg, &attr, form_id) {
            return None;
        }
        let main = main_table(cfg, attr.main_table.as_deref()?).ok()?;
        applied_user_settings(cfg, &attr, &main, &files)
    };
    applied().map(Some).ok_or_else(|| {
        let file = files.iter().find(|(n, _)| n == "f0000000001");
        Unread {
            order_alone: file.is_some_and(|f| super::rows::stored_order_items(&f.1).is_some()),
            file: file.map(|f| f.1.clone()),
        }
    })
}

fn applied_user_settings(
    cfg: &Configuration,
    attr: &ListAttr,
    main: &MainTable,
    files: &[(String, Vec<u8>)],
) -> Option<LoadedVariant> {
    let stream = files.iter().find(|(n, _)| n == "$Stream$")?;
    let head = std::str::from_utf8(&stream.1).ok()?;
    if !head.starts_with("{\"#\",f099bb57-e8a1-4f0e-928a-13f46a57e9b0,")
        || !head.contains("{#file:f0000000001}")
    {
        return None;
    }
    let file = files.iter().find(|(n, _)| n == "f0000000001")?;
    let file = attr.renamed_settings(main, &file.1);
    let all = super::rows::wire_user_settings_of(&file).ok()?;
    let (parts, _) = super::rows::variant_parts(&all).ok()?;
    let uses = cache_uses(&parts).ok()?;
    let mut v = match super::rows::stored_user_order(&file) {
        Some(order) => LoadedVariant {
            order,
            user: super::rows::UserFilter::of(&parts),
            ..LoadedVariant::default()
        },
        None => variant_settings(attr, main, &file).ok()?,
    };
    let valid = v.order.iter().all(|(field, kind)| {
        matches!(kind.as_str(), "Asc" | "Desc")
            && !field.is_empty()
            && !field.contains('.')
            && !main.missing(field)
    });
    if !valid {
        return None;
    }
    super::dcs::cached_fields(cfg, main, &uses).ok()?;
    v.cache_uses = uses;
    v.all = all;
    Some(v)
}

fn item_named(items: &[form_model::Item], id: i32) -> Option<String> {
    items.iter().find_map(|i| {
        if i.id == id {
            Some(i.name.clone())
        } else {
            item_named(&i.children, id).or_else(|| item_named(&i.parts, id))
        }
    })
}

fn with_order(s: &Setting, order: &[&str]) -> String {
    if s.name != "order" || s.has_items || order.is_empty() {
        return s.xml.clone();
    }
    let items = auto_order_items(order);
    match s.xml.find('>') {
        Some(k) if !s.xml[..=k].ends_with("/>") => {
            format!("{}{}{}", &s.xml[..=k], items, &s.xml[k + 1..])
        }
        _ => format!("<dcsset:order>{items}</dcsset:order>"),
    }
}

fn without_hidden(part: &str) -> String {
    const END: &str = "</dcsset:item>";
    let Some(from) = part.find("<dcsset:item ") else {
        return part.to_string();
    };
    let (head, items) = part.split_at(from);
    let shown = (items.split_inclusive(END))
        .filter(|i| !i.contains("<dcsset:viewMode>Inaccessible</dcsset:viewMode>"));
    std::iter::once(head).chain(shown).collect()
}

fn items_of(xml: &str) -> String {
    let mut s = xml.to_string();
    for tag in [
        "dcsset:viewMode",
        "dcsset:userSettingID",
        "dcsset:userSettingPresentation",
    ] {
        loop {
            let pos = s
                .find(&format!("<{tag}>"))
                .or_else(|| s.find(&format!("<{tag} ")));
            let Some(a) = pos else { break };
            let close = format!("</{tag}>");
            if let Some(gt) = s[a..].find('>')
                && s[a..a + gt].ends_with('/')
            {
                s.replace_range(a..a + gt + 1, "");
                continue;
            }
            let Some(b) = s[a..].find(&close) else { break };
            s.replace_range(a..a + b + close.len(), "");
        }
    }
    let Some(k) = s.find('>') else {
        return String::new();
    };
    if s[..=k].ends_with("/>") {
        return String::new();
    }
    let Some(e) = s.rfind("</") else {
        return String::new();
    };
    s[k + 1..e].to_string()
}

pub(crate) fn source_data(fid: &str, opening: &str) -> String {
    let text = format!("{}{}SchemeCreationParamSuffix", fid.to_uppercase(), opening);
    base64_lines(text.as_bytes())
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the opening of one form"
)]
pub(crate) fn write(
    out: &mut String,
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    desc: &form_model::FormDesc,
    form_text: &str,
    name: &str,
    fid: &str,
    form_id: brace::Guid,
    list: Option<&bsl_vm::Value>,
    open_filter: &[(String, String, String)],
    generated: bool,
    rights: &super::rights::FormRights,
    chars: &[CharColumn],
    loaded: Option<&LoadedVariant>,
    from_pool: bool,
    connected: bool,
    fo_params: &bsl_vm::Value,
    known: Option<&[(String, u32)]>,
) -> Result<(), QueryError> {
    let mut attr = list_attr(form_text, name);
    keep_unknown_types(cfg, &mut attr);
    let stored = match known {
        Some(k) => Some(k.to_vec()),
        None => super::descr::stored_field_map(cfg, form_id, name)?,
    };
    if (keyless::is_keyless(&attr) || !attr.manual_query)
        && list.is_some_and(|v| {
            !crate::items::list_required(v).is_empty() || crate::items::list_fields_matter(v)
        })
    {
        return Err(unobserved(
            "the required use of a field the code set to a dynamic list that is not of a catalog with a query of its own",
        ));
    }
    if let Some(list) = list {
        drop_unknown_fields(ex, cfg, &attr, list, fo_params)?;
        without_gone(&mut attr, list);
    }
    if keyless::is_keyless(&attr) {
        return keyless::write(
            out,
            ex,
            cfg,
            &desc.items,
            &attr,
            stored.as_deref(),
            form_text,
            name,
            fid,
            list,
            connected,
        );
    }
    if attr.manual_query {
        let list = list.ok_or_else(|| {
            unobserved("a dynamic list with a query of its own without its value")
        })?;
        let mut l = manual_list(ex, cfg, &desc.items, form_text, name, Some(list))?;
        let off = super::fo::disabled_additional_data_fields(cfg, ex, fo_params, l.table.object);
        if !off.is_empty() {
            let tokens = words(&strip_query_comments(&l.query));
            let select = selection(&tokens);
            l.fo_disabled = l
                .names
                .iter()
                .filter(|c| {
                    field_of_column(select, l.alias.as_deref(), c)
                        .is_some_and(|f| off.iter().any(|o| same_word(o, &f)))
                })
                .cloned()
                .collect();
        }
        l.set_map(stored, || {
            let described = super::elements::without_added_columns(&desc.items);
            Ok(manual_list(ex, cfg, &described, form_text, name, None)?.ids())
        })?;
        l.connected = connected;
        return write_manual(
            out,
            &attr,
            &l,
            if connected {
                table_id(&desc.items, name)
            } else {
                None
            },
            name,
            fid,
        );
    }
    let main = attr
        .main_table
        .as_deref()
        .ok_or_else(|| unobserved("a dynamic list without a main table"))?;
    let mut t = main_table(cfg, main)?;
    let own = with_runtime_text(ex, &attr, list);
    with_own_query(ex, &mut t, &own)?;
    let used = used_fields_with_rights(
        &t,
        &desc.items,
        name,
        &attr.use_always,
        !generated,
        stored.as_deref(),
        rights,
    )?;
    let table = table_id(&desc.items, name);
    let mut a: Vec<(&str, String)> = vec![
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core".into(),
        ),
        ("xmlns:dcsset", NS_DCS_SETTINGS.into()),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list".into(),
        ),
        ("FormUUID", fid.to_string()),
        ("MainTable", t.object.id.to_string()),
    ];
    if !t.key_type.is_empty() {
        a.push(("KeyType", t.key_type.clone()));
    }
    a.push((
        "MainTableCategory",
        if t.by_executive.is_some() { "2" } else { "1" }.into(),
    ));
    if attr.table_own {
        a.push(("ManualQuery", "true".into()));
    }
    if t.hierarchical {
        a.push(("HierAvailable", "true".into()));
    }
    let criterion = t.object.kind == MdKind::FilterCriterion;
    if criterion {
        a.push(("StaticQuery", "true".into()));
    }
    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(out, "uo:v", &a, false);
    let named: Vec<(String, u32)> = match &stored {
        Some(m) => {
            let more = used
                .iter()
                .filter(|f| !m.iter().any(|(_, id)| *id == f.id))
                .map(|f| (f.name_en().to_string(), f.id));
            m.iter().cloned().chain(more).collect()
        }
        None => used
            .iter()
            .map(|f| (f.name_en().to_string(), f.id))
            .collect(),
    };
    for (name, id) in &named {
        let id = id.to_string();
        leaf(out, "dl:UsedField", &[("ID", &id), ("Name", name)], "");
    }
    for c in chars {
        leaf(
            out,
            "dl:UsedField",
            &[("ID", &c.id.to_string()), ("Name", &c.en())],
            "",
        );
    }
    for c in chars {
        out.push_str(&format!(
            "<dl:DataPaths><dl:id>{}</dl:id><dl:id>{}</dl:id></dl:DataPaths>",
            c.ref_id, c.id
        ));
    }
    if let Some(rp) = super::rows::row_picture_path(form_text, name) {
        if rp.ends_with(".DefaultPicture") || rp.ends_with(".СтандартнаяКартинка")
        {
            out.push_str("<dl:DataPaths><dl:id>10000000</dl:id></dl:DataPaths>");
        } else if let Some((_, field)) = rp.split_once('.')
            && let Some((_, id)) = named.iter().find(|(n, _)| same_word(n, field))
        {
            out.push_str(&format!("<dl:DataPaths><dl:id>{id}</dl:id></dl:DataPaths>"));
        }
    }
    let (runtime_settings_params, fixed_data_params) = match list {
        Some(v) => (
            read_list_data_params(ex, v, DataParamSlot::Settings)?,
            read_list_data_params(ex, v, DataParamSlot::Fixed)?,
        ),
        None => (Vec::new(), Vec::new()),
    };
    stash_open_list_params(
        form_id,
        name,
        StashedOwnParams {
            form_settings: attr.data_params.clone(),
            runtime_settings: runtime_settings_params,
            fixed: fixed_data_params.clone(),
        },
    );
    let code_filter = match list.filter(|_| t.object.kind != MdKind::FilterCriterion) {
        Some(v) => super::query::list_code_filter(ex, v, open_filter)?,
        None => super::query::CodeFilter::default(),
    };
    let mut fixed_inner = match (&code_filter.fixed, open_filter.is_empty()) {
        (Some(f), _) => f.clone(),
        (None, true) => String::new(),
        (None, false) => open_filter_xml(open_filter),
    };
    let filled_fixed: Vec<&ListDataParam> = fixed_data_params
        .iter()
        .filter(|p| p.used || !matches!(p.value, bsl_vm::Value::Undefined))
        .collect();
    if !filled_fixed.is_empty() {
        fixed_inner.push_str("<dcsset:dataParameters>");
        for p in filled_fixed {
            fixed_inner.push_str("<dcscor:item xsi:type=\"dcsset:SettingsParameterValue\">");
            if !p.used {
                fixed_inner.push_str("<dcscor:use>false</dcscor:use>");
            }
            fixed_inner.push_str("<dcscor:parameter>");
            escape(&p.name, &mut fixed_inner);
            fixed_inner.push_str("</dcscor:parameter>");
            write_param_value_xml(&mut fixed_inner, ex, &p.value)?;
            fixed_inner.push_str("</dcscor:item>");
        }
        fixed_inner.push_str("</dcsset:dataParameters>");
    }
    let fixed = if fixed_inner.is_empty() {
        format!("<dcsset:fixedSettings{UI_NS}/>")
    } else {
        format!("<dcsset:fixedSettings{UI_NS}>{fixed_inner}</dcsset:fixedSettings>")
    };
    let loaded = loaded.filter(|_| !criterion);
    let pooled = if from_pool && !criterion {
        pool_cache(cfg, &attr, &t, loaded)
    } else {
        None
    };
    let (fixed, cache) = if criterion {
        criterion_settings(t.object, open_filter)?
    } else if let Some(cache) = pooled.clone() {
        (fixed, cache)
    } else if loaded.is_some() {
        (fixed, "<item/>".to_string())
    } else {
        let mut cache_inner = String::new();
        if let Some(own) = &t.own {
            for p in &own.available_params {
                write_available_param(&mut cache_inner, p);
            }
        } else if t.own_virtual {
            cache_inner.push_str(PERIOD_PARAMETER);
        }
        if attr.shows_comparison() {
            if list.is_some_and(crate::items::list_restricted) {
                return Err(unobserved(super::host::RESTRICTED));
            }
            let fields =
                super::dcs::cached_filter_fields(cfg, &t).unwrap_or_else(|_| "<item/>".to_string());
            if let Some(inner) = fields
                .strip_prefix("<item>")
                .and_then(|s| s.strip_suffix("</item>"))
            {
                cache_inner.push_str(inner);
            }
        }
        let cache = if cache_inner.is_empty() {
            "<item/>".to_string()
        } else {
            format!("<item>{cache_inner}</item>")
        };
        (fixed, cache)
    };
    let user_order = loaded
        .filter(|v| !v.order.is_empty())
        .map(|v| order_items(&v.order));
    let ordered = !attr.order_items.is_empty();
    let left_order = match list {
        Some(list) if !criterion && (connected || ordered) => {
            super::dlist_order::changed(ex, &attr, list)?
        }
        _ => None,
    };
    let code_order = match list {
        Some(list)
            if !connected
                && !ordered
                && !criterion
                && loaded.is_none()
                && !from_pool
                && super::dlist_order::changed(ex, &attr, list)?.is_some() =>
        {
            let own = |field: &str| !field.contains('.') && !t.missing(field);
            code_order_of(ex, list, &own)?
        }
        _ => None,
    };
    let mut settings = composer(
        &attr,
        if code_order.is_some() {
            &[]
        } else {
            t.order_fields
        },
        fid,
        name,
        connected.then_some(cache.as_str()),
        &fixed,
        user_order.as_deref(),
        loaded.and_then(|v| v.wire.as_deref()),
    )?;
    if let Some(o) = &code_order {
        apply_code_order(&mut settings, &attr, o)?;
    }
    if let Some(o) = &left_order {
        if !(o.settings.is_empty() && o.user.as_deref().unwrap_or_default().is_empty()) {
            super::dlist_order::apply(&mut settings, o, loaded.is_some())?;
        }
    }
    apply_code_filter(
        &mut settings,
        &code_filter,
        loaded.is_some_and(|v| v.wire.is_some()),
    )?;
    out.push_str(&settings);
    out.push_str("<dl:AdditionalData>");
    let rows = if connected {
        row_fields_with_rights(
            &t,
            &desc.items,
            name,
            &[],
            !generated,
            stored.as_deref(),
            rights,
        )?
    } else {
        Vec::new()
    };
    let fo_disabled = super::fo::disabled_additional_data_fields(cfg, ex, fo_params, t.object);
    out.push_str(&base64_lines(&additional_data(
        &t,
        &rows,
        chars,
        if connected { table } else { None },
        &fo_disabled,
        &rights.closed_in(name),
    )));
    out.push_str("</dl:AdditionalData>");
    out.push_str("<dl:EmptyParentValue xsi:nil=\"true\"/>");
    let bsl_changes = list.map_or(0, crate::items::list_changes_delta);
    let k_auto = u32::try_from(t.order_fields.len()).unwrap_or(0);
    let base_version: u32 = if criterion {
        30
    } else if generated {
        28 + 6 * k_auto
    } else if has_user_settings(&attr) {
        34
    } else {
        32
    };
    let explicit_order_skip: u32 =
        if !criterion && !generated && !t.order_fields.is_empty() && !attr.order_items.is_empty() {
            6
        } else {
            0
        };
    let closed_order_skip: u32 = if !criterion && !generated && closed_main(ex, t.object) {
        6
    } else {
        0
    };
    let extra_auto_order: u32 =
        if !criterion && !generated && attr.order_items.is_empty() && k_auto > 1 {
            6 * (k_auto - 1)
        } else {
            0
        };
    let version = (base_version
        .saturating_sub(if query_numbering(cfg) { 2 } else { 0 })
        .saturating_sub(explicit_order_skip + closed_order_skip)
        + extra_auto_order
        + bsl_changes
        + 2 * chars.len() as u32)
        .saturating_sub(if pooled.is_some() { 4 } else { 0 })
        .saturating_sub(if connected { 0 } else { 2 });
    out.push_str(&format!("<dl:ChangesVersion>{version}</dl:ChangesVersion>"));
    out.push_str("</uo:v>");
    Ok(())
}

fn criterion_settings(
    o: &MdObject,
    open_filter: &[(String, String, String)],
) -> Result<(String, String), QueryError> {
    let types = criterion_types(o);
    let first = types
        .first()
        .ok_or_else(|| unobserved(format!("the type of the filter criterion {}", o.name)))?;
    let (_, ty, value) = match open_filter {
        [(field, ty, value)] if field == "Значение" || field == "Value" => ((), ty, value),
        _ => {
            return Err(unobserved(format!(
                "the list of the filter criterion {} opened without its value",
                o.name
            )));
        }
    };
    let mut cache = String::from(
        "<item><parameter><dataPathInt>Value</dataPathInt><dataPathRus>Значение</dataPathRus><title>Значение</title>\
<valueType>",
    );
    for t in &types {
        cache.push_str("<v8:Type>");
        escape(t, &mut cache);
        cache.push_str("</v8:Type>");
    }
    cache.push_str("</valueType><defaultValue xsi:type=\"");
    escape(first, &mut cache);
    cache.push_str("\">00000000-0000-0000-0000-000000000000</defaultValue></parameter></item>");
    let mut fixed = format!(
        "<dcsset:fixedSettings{UI_NS}><dcsset:dataParameters><dcscor:item xsi:type=\"dcsset:SettingsParameterValue\">\
<dcscor:parameter>Значение</dcscor:parameter><dcscor:value xsi:type=\""
    );
    escape(ty, &mut fixed);
    fixed.push_str("\">");
    escape(value, &mut fixed);
    fixed.push_str("</dcscor:value></dcscor:item></dcsset:dataParameters></dcsset:fixedSettings>");
    Ok((fixed, cache))
}

pub(crate) fn criterion_types(o: &MdObject) -> Vec<String> {
    match o.prop("Type") {
        Some(MdValue::Type(t)) => t
            .types
            .iter()
            .filter_map(|r| r.name.legacy_qname())
            .collect(),
        _ => Vec::new(),
    }
}

fn query_param_xml(ty: &md_model::TypeDescription) -> (String, String) {
    const NO_DEFAULT: &str = "<defaultValue xsi:nil=\"true\"/>";
    if ty.types.is_empty() {
        return ("<valueType/>".to_string(), NO_DEFAULT.to_string());
    }
    let names: Vec<String> = ty.types.iter().map(|t| t.name.to_string()).collect();
    let has = |n: &str| names.iter().any(|t| t == n);
    let mut types: String = (names.iter())
        .map(|n| format!("<v8:Type>{n}</v8:Type>"))
        .collect();
    if has("xs:decimal") {
        let q = ty.number.unwrap_or(md_model::NumberQualifiers {
            digits: 0,
            fraction: 0,
            nonnegative: false,
        });
        let sign = if q.nonnegative { "Nonnegative" } else { "Any" };
        types.push_str(&format!(
            "<v8:NumberQualifiers><v8:Digits>{}</v8:Digits><v8:FractionDigits>{}</v8:FractionDigits>\
<v8:AllowedSign>{sign}</v8:AllowedSign></v8:NumberQualifiers>",
            q.digits, q.fraction
        ));
    }
    if has("xs:string") {
        let q = ty.string.unwrap_or(md_model::StringQualifiers {
            length: 0,
            fixed: false,
        });
        let allowed = if q.fixed { "Fixed" } else { "Variable" };
        types.push_str(&format!(
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{allowed}</v8:AllowedLength></v8:StringQualifiers>",
            q.length
        ));
    }
    if has("xs:dateTime") {
        let fractions = match ty.date {
            Some(md_model::DateFractions::Date) => "Date",
            Some(md_model::DateFractions::Time) => "Time",
            _ => "DateTime",
        };
        types.push_str(&format!(
            "<v8:DateQualifiers><v8:DateFractions>{fractions}</v8:DateFractions></v8:DateQualifiers>"
        ));
    }
    let default = match names.as_slice() {
        [tn] => match tn.as_str() {
            "xs:decimal" => "<defaultValue xsi:type=\"xs:decimal\">0</defaultValue>".to_string(),
            "xs:boolean" => {
                "<defaultValue xsi:type=\"xs:boolean\">false</defaultValue>".to_string()
            }
            "xs:dateTime" => {
                "<defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue>"
                    .to_string()
            }
            tn if tn == "xs:string" || tn.starts_with("cfg:EnumRef.") => {
                format!("<defaultValue xsi:type=\"{tn}\"/>")
            }
            tn => format!(
                "<defaultValue xsi:type=\"{tn}\">00000000-0000-0000-0000-000000000000</defaultValue>"
            ),
        },
        _ => NO_DEFAULT.to_string(),
    };
    (format!("<valueType>{types}</valueType>"), default)
}

fn default_parts(d: &str) -> (Option<String>, Option<String>) {
    let Some(rest) = d.strip_prefix("<defaultValue xsi:type=\"") else {
        return (None, None);
    };
    let Some((t, rest)) = rest.split_once('"') else {
        return (None, None);
    };
    let text = rest
        .strip_prefix('>')
        .and_then(|r| r.strip_suffix("</defaultValue>"))
        .unwrap_or("");
    (Some(t.to_string()), Some(text.to_string()))
}

type DefaultParts = (Option<String>, Option<String>);
fn schema_empty(sp: &SchemaParam) -> Result<DefaultParts, QueryError> {
    let [tn] = sp.type_names.as_slice() else {
        return Ok((None, None));
    };
    let text = match tn.as_str() {
        "xs:boolean" => "false",
        "xs:dateTime" => "0001-01-01T00:00:00",
        "xs:string" => "",
        "xs:decimal" => "0",
        t if t.starts_with("cfg:EnumRef.") => "",
        t if t.starts_with("cfg:") => "00000000-0000-0000-0000-000000000000",
        _ => {
            return Err(unobserved(format!(
                "the empty value of the parameter {} of a dynamic list of the type {tn}",
                sp.name
            )));
        }
    };
    Ok((Some(tn.clone()), Some(text.to_string())))
}

pub(crate) fn closed_main(ex: &mut bsl_vm::Execution, o: &MdObject) -> bool {
    let (Some(app), Some(read)) = (
        appobj::application(ex),
        md_model::parts::Right::from_name("Read"),
    ) else {
        return false;
    };
    read.is_applicable(o.kind)
        && !app.session_md_right(ex, appobj::RightTarget::Object(o.id), appobj::Right(read))
}

fn write_manual(
    out: &mut String,
    attr: &ListAttr,
    l: &ManualList,
    table: Option<i32>,
    name: &str,
    fid: &str,
) -> Result<(), QueryError> {
    let t = &l.table;
    let mut a: Vec<(&str, String)> = vec![
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core".into(),
        ),
        ("xmlns:dcsset", NS_DCS_SETTINGS.into()),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list".into(),
        ),
        ("FormUUID", fid.to_string()),
        ("MainTable", t.object.id.to_string()),
    ];
    if l.has_table {
        a.push(("KeyType", t.key_type.clone()));
    }
    a.push((
        "MainTableCategory",
        if t.by_executive.is_some() { "2" } else { "1" }.into(),
    ));
    a.push(("ManualQuery", "true".into()));
    if t.hierarchical && l.has_table {
        a.push(("HierAvailable", "true".into()));
    }
    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(out, "uo:v", &a, false);
    let used_fields = l.used_fields();
    for (f, id) in &used_fields {
        let id = format!("{id}");
        leaf(out, "dl:UsedField", &[("ID", &id), ("Name", f)], "");
    }
    if l.picture {
        out.push_str("<dl:DataPaths><dl:id>10000000</dl:id></dl:DataPaths>");
    } else if let Some(pf) = &l.picture_field
        && let Some((_, id)) = used_fields.iter().find(|(f, _)| same_word(f, pf))
    {
        out.push_str(&format!("<dl:DataPaths><dl:id>{id}</dl:id></dl:DataPaths>"));
    }
    let mut cache = String::from("<item>");
    let is_period = |n: &str| same_word(n, "Period") || same_word(n, "Период");
    let mut period_taken = false;
    let mut taken: Vec<&str> = Vec::new();
    for sp in &attr.schema_params {
        let query = l.params.iter().find(|(p, _)| same_word(p, &sp.name));
        let period = l.virtual_table && is_period(&sp.name);
        period_taken |= period;
        if let Some((p, _)) = query {
            taken.push(p);
        }
        cache.push_str("<parameter><dataPathInt>");
        escape(&sp.name, &mut cache);
        cache.push_str("</dataPathInt><dataPathRus/><title>");
        let title = if sp.title.is_empty() {
            title_of(&sp.name)
        } else {
            sp.title.clone()
        };
        escape(&title, &mut cache);
        cache.push_str("</title>");
        let from_query = match query {
            Some((_, ty)) => Some(query_param_xml(ty)),
            None if period => Some((
                "<valueType><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime\
</v8:DateFractions></v8:DateQualifiers></valueType>"
                    .to_string(),
                "<defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue>".to_string(),
            )),
            None => None,
        };
        let value_type = if sp.value_type.is_empty() {
            from_query
                .as_ref()
                .map_or_else(|| "<valueType/>".to_string(), |(t, _)| t.clone())
        } else {
            format!("<valueType>{}</valueType>", sp.value_type)
        };
        cache.push_str(&value_type);
        let type_inner = value_type
            .strip_prefix("<valueType>")
            .and_then(|t| t.strip_suffix("</valueType>"))
            .unwrap_or("");
        let (default_type, default_text) = match &sp.value {
            Some((t, x)) => (Some(t.clone()), Some(x.clone())),
            None => match &from_query {
                Some((_, d)) => default_parts(d),
                None => schema_empty(sp)?,
            },
        };
        if sp.value_list && sp.value_absent {
            cache.push_str(&format!(
                "<defaultValue xsi:type=\"v8:ValueListType\"><v8:valueType>{type_inner}</v8:valueType>\
<v8:lastId xsi:type=\"xs:decimal\">-1</v8:lastId></defaultValue><valueListAllowed>true</valueListAllowed>"
            ));
        } else if sp.value_list {
            let [tn] = sp.type_names.as_slice() else {
                return Err(unobserved(format!(
                    "a list of values of the parameter {} of a dynamic list of several types",
                    sp.name
                )));
            };
            let catalog = tn.starts_with("cfg:CatalogRef.");
            if !catalog && !tn.starts_with("cfg:EnumRef.") && tn != "xs:string" {
                return Err(unobserved(format!(
                    "a list of values of the parameter {} of a dynamic list of the type {tn}",
                    sp.name
                )));
            }
            cache.push_str(&format!(
                "<defaultValue xsi:type=\"v8:ValueListType\"><v8:valueType>{type_inner}</v8:valueType>\
<v8:lastId xsi:type=\"xs:decimal\">0</v8:lastId><v8:item>"
            ));
            let empty_ref = default_text
                .as_deref()
                .is_none_or(|x| x.is_empty() || x == "00000000-0000-0000-0000-000000000000");
            if empty_ref && catalog {
                cache.push_str(&format!(
                    "<v8:value xsi:type=\"{tn}\">00000000-0000-0000-0000-000000000000</v8:value>"
                ));
            } else if empty_ref {
                cache.push_str(&format!("<v8:value xsi:type=\"{tn}\"/>"));
            } else {
                cache.push_str(&format!("<v8:value xsi:type=\"{tn}\">"));
                escape(default_text.as_deref().unwrap_or(""), &mut cache);
                cache.push_str("</v8:value>");
            }
            cache.push_str(
                "<v8:id xsi:type=\"xs:decimal\">0</v8:id></v8:item></defaultValue><valueListAllowed>true</valueListAllowed>",
            );
        } else {
            match (default_type, default_text) {
                (Some(t), Some(x)) if x.is_empty() => {
                    cache.push_str(&format!("<defaultValue xsi:type=\"{t}\"/>"));
                }
                (Some(t), Some(x)) => {
                    cache.push_str(&format!("<defaultValue xsi:type=\"{t}\">"));
                    escape(&x, &mut cache);
                    cache.push_str("</defaultValue>");
                }
                _ => cache.push_str("<defaultValue xsi:nil=\"true\"/>"),
            }
        }
        if sp.use_restriction {
            cache.push_str("<visible>false</visible>");
        }
        cache.push_str("</parameter>");
    }
    if l.virtual_table && !period_taken {
        cache.push_str(PERIOD_PARAMETER);
    }
    for (p, ty) in &l.params {
        if taken.contains(&p.as_str()) {
            continue;
        }
        cache.push_str("<parameter><dataPathInt>");
        escape(p, &mut cache);
        cache.push_str("</dataPathInt><dataPathRus/><title>");
        escape(&title_of(p), &mut cache);
        cache.push_str("</title>");
        let (t, d) = query_param_xml(ty);
        cache.push_str(&t);
        let list = (l.list_params.iter().any(|n| same_word(n, p)))
            .then(|| keyless::list_default(&t, &d))
            .flatten();
        cache.push_str(&list.unwrap_or(d));
        cache.push_str("<visible>false</visible></parameter>");
    }
    cache.push_str("</item>");
    if cache == "<item></item>" {
        cache = "<item/>".to_string();
    }
    let mut fixed = format!("<dcsset:fixedSettings{UI_NS}>");
    if !l.fixed_unused.is_empty() {
        fixed.push_str("<dcsset:filter>");
        write_unused_filter_items(&mut fixed, &l.fixed_unused);
        fixed.push_str("</dcsset:filter>");
    }
    if let Some(f) = &l.code_filter.fixed {
        fixed.push_str(f);
    }
    if !l.filter.is_empty() || !l.filter_groups.is_empty() {
        fixed.push_str("<dcsset:filter>");
        let last = l
            .filter
            .iter()
            .map(|f| f.pos)
            .chain(l.filter_groups.iter().map(|g| g.pos))
            .max()
            .unwrap_or(0);
        for pos in 0..=last {
            if let Some(g) = l.filter_groups.iter().find(|g| g.pos == pos) {
                fixed.push_str(&format!(
                    "<dcsset:item xsi:type=\"dcsset:FilterItemGroup\" iID=\"{}\">{}</dcsset:item>",
                    pos + 1,
                    g.body
                ));
                continue;
            }
            let Some(f) = l.filter.iter().find(|f| f.pos == pos) else {
                continue;
            };
            fixed.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"{}\"><dcsset:left xsi:type=\"dcscor:Field\">",
                pos + 1
            ));
            escape(&f.path, &mut fixed);
            fixed.push_str("</dcsset:left>");
            leaf(&mut fixed, "dcsset:comparisonType", &[], &f.comparison);
            fixed.push_str(&f.right_xml);
            if f.view_mode != "QuickAccess" {
                leaf(&mut fixed, "dcsset:viewMode", &[], &f.view_mode);
            }
            fixed.push_str("</dcsset:item>");
        }
        fixed.push_str("</dcsset:filter>");
    }
    if !l.fixed.is_empty() {
        fixed.push_str("<dcsset:dataParameters>");
        for (k, (p, tn, id)) in l.fixed.iter().enumerate() {
            let first = k == 0 || l.fixed[k - 1].0 != *p;
            let last = l.fixed.get(k + 1).is_none_or(|(q, _, _)| q != p);
            if first {
                fixed.push_str(
                    "<dcscor:item xsi:type=\"dcsset:SettingsParameterValue\"><dcscor:parameter>",
                );
                escape(p, &mut fixed);
                fixed.push_str("</dcscor:parameter>");
            }
            if tn.is_empty() {
                fixed.push_str("<dcscor:value xsi:nil=\"true\"/>");
            } else if id.is_empty() {
                fixed.push_str(&format!("<dcscor:value xsi:type=\"{tn}\"/>"));
            } else {
                fixed.push_str(&format!("<dcscor:value xsi:type=\"{tn}\">"));
                escape(id, &mut fixed);
                fixed.push_str("</dcscor:value>");
            }
            if last {
                fixed.push_str("</dcscor:item>");
            }
        }
        fixed.push_str("</dcsset:dataParameters>");
    }
    write_code_appearance(&mut fixed, &l.code_appearance);
    fixed.push_str("</dcsset:fixedSettings>");
    if fixed == format!("<dcsset:fixedSettings{UI_NS}></dcsset:fixedSettings>") {
        fixed = format!("<dcsset:fixedSettings{UI_NS}/>");
    }
    if !l.has_table {
        if fixed != format!("<dcsset:fixedSettings{UI_NS}/>")
            || l.code_order.is_some()
            || l.bsl_changes != 0
            || l.server_state_items != 0
        {
            return Err(unobserved(
                "the changes the code made to a dynamic list with a query of its own that no table shows",
            ));
        }
        fixed.clear();
    }
    let mut structure_k = 0usize;
    let numbered = ListAttr {
        list_settings: attr
            .list_settings
            .iter()
            .map(|s| Setting {
                xml: if s.name == "order" {
                    numbered_items(&s.xml)
                } else if s.name == "item" {
                    structure_k += 1;
                    numbered_structure_item(&s.xml, Some(structure_k))
                } else {
                    s.xml.clone()
                },
                ..s.clone()
            })
            .collect(),
        ..ListAttr::default()
    };
    let auto_order_buf = [l.order.as_str()];
    let auto_order: &[&str] = if l.code_order.is_some() || l.order.is_empty() || !l.has_table {
        &[]
    } else {
        &auto_order_buf
    };
    let mut settings = composer(
        &numbered,
        auto_order,
        fid,
        name,
        l.connected.then_some(cache.as_str()),
        &fixed,
        None,
        None,
    )?;
    if let Some(o) = &l.code_order {
        apply_code_order(&mut settings, &numbered, o)?;
    }
    if !l.extra.is_empty() {
        let mut p = String::from("<dcsset:additionalProperties>");
        for (n, ty, v) in &l.extra {
            p.push_str("<v8:Property name=\"");
            escape(n, &mut p);
            p.push_str(&format!("\"><v8:Value xsi:type=\"{ty}\">"));
            escape(v, &mut p);
            p.push_str("</v8:Value></v8:Property>");
        }
        p.push_str("</dcsset:additionalProperties>");
        let end = settings
            .find("</dcsset:settings>")
            .ok_or_else(|| unobserved("the settings of a dynamic list without their end"))?;
        let at = settings[..end]
            .find("<dcsset:itemsViewMode>")
            .unwrap_or(end);
        settings.insert_str(at, &p);
    }
    if !l.settings_groups.is_empty() {
        let mut items = String::new();
        for (k, body) in l.settings_groups.iter().enumerate() {
            items.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:FilterItemGroup\" iID=\"{}\">{body}</dcsset:item>",
                k + 1
            ));
        }
        let at = settings
            .find("<dcsset:filter>")
            .filter(|a| settings.find("</dcsset:settings>").is_some_and(|e| *a < e))
            .ok_or_else(|| {
                unobserved("a filter item of the code in settings without a filter part")
            })?;
        settings.insert_str(at + "<dcsset:filter>".len(), &items);
    }
    if !l.settings_unused.is_empty() {
        if l.settings_filter.is_some() {
            return Err(unobserved(
                "used and unused filter items the code put into the settings of a dynamic list",
            ));
        }
        let mut items = String::new();
        write_unused_filter_items(&mut items, &l.settings_unused);
        let at = settings
            .find("<dcsset:filter>")
            .filter(|a| settings.find("</dcsset:settings>").is_some_and(|e| *a < e))
            .ok_or_else(|| {
                unobserved("a filter item of the code in settings without a filter part")
            })?;
        settings.insert_str(at + "<dcsset:filter>".len(), &items);
        let mut user = String::new();
        write_unused_user_items(&mut user, &l.settings_unused);
        let open = format!("<dcsset:userSettings{UI_NS}>");
        let at = settings.find(&open).ok_or_else(|| {
            unobserved("a filter item of the code in a list without user settings")
        })?;
        settings.insert_str(at + open.len(), &user);
    }
    if let Some(f) = &l.settings_filter {
        let mut item = String::from(
            "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"1\"><dcsset:left xsi:type=\"dcscor:Field\">",
        );
        escape(&f.column, &mut item);
        item.push_str("</dcsset:left>");
        leaf(&mut item, "dcsset:comparisonType", &[], &f.comparison);
        leaf(&mut item, "dcsset:viewMode", &[], "Normal");
        leaf(&mut item, "dcsset:userSettingID", &[], &f.user_setting_id);
        item.push_str("</dcsset:item>");
        let at = settings
            .find("<dcsset:filter>")
            .filter(|a| settings.find("</dcsset:settings>").is_some_and(|e| *a < e))
            .ok_or_else(|| {
                unobserved("a filter item of the code in settings without a filter part")
            })?;
        settings.insert_str(at + "<dcsset:filter>".len(), &item);
        let mut user = String::from("<dcsset:item xsi:type=\"dcsset:FilterItemComparison\">");
        leaf(&mut user, "dcsset:comparisonType", &[], &f.comparison);
        leaf(&mut user, "dcsset:userSettingID", &[], &f.user_setting_id);
        user.push_str("</dcsset:item>");
        let open = format!("<dcsset:userSettings{UI_NS}>");
        let at = settings.find(&open).ok_or_else(|| {
            unobserved("a filter item of the code in a list without user settings")
        })?;
        settings.insert_str(at + open.len(), &user);
    }
    apply_code_filter(&mut settings, &l.code_filter, false)?;
    out.push_str(&settings);
    out.push_str("<dl:AdditionalData>");
    out.push_str(&base64_lines(&manual_additional_data(l, table)));
    out.push_str("</dl:AdditionalData>");
    out.push_str("<dl:EmptyParentValue xsi:nil=\"true\"/>");
    let version = manual_changes_version(l);
    out.push_str(&format!("<dl:ChangesVersion>{version}</dl:ChangesVersion>"));
    out.push_str("</uo:v>");
    Ok(())
}

fn numbered_structure_item(xml: &str, outer_id: Option<usize>) -> String {
    let Some(gt) = xml.find('>') else {
        return xml.to_string();
    };
    let head = &xml[..gt];
    let body = &xml[gt..];
    let clean_head = if let Some(at) = head.find(" iID=\"") {
        let after = &head[at + 6..];
        match after.find('"') {
            Some(end) => format!("{}{}", &head[..at], &after[end + 1..]),
            None => head.to_string(),
        }
    } else {
        head.to_string()
    };
    let new_head = match outer_id {
        Some(k) if !clean_head.ends_with('/') => format!("{clean_head} iID=\"{k}\""),
        _ => clean_head,
    };
    format!("{new_head}{}", numbered_items(body))
}

fn numbered_part(s: &Setting, xml: &str) -> String {
    if s.name == "order" && s.has_items {
        numbered_items(xml)
    } else if matches!(s.name.as_str(), "filter" | "conditionalAppearance") && s.has_items {
        numbered_nested_items(xml)
    } else {
        xml.to_string()
    }
}

fn numbered_nested_items(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len() + 64);
    let mut counts: Vec<u32> = vec![0];
    let mut rest = xml;
    while let Some(a) = rest.find('<') {
        out.push_str(&rest[..a]);
        rest = &rest[a..];
        let Some(b) = rest.find('>') else {
            break;
        };
        let tag = &rest[..=b];
        rest = &rest[b + 1..];
        if tag.starts_with("</") {
            counts.pop();
            out.push_str(tag);
            continue;
        }
        let closed = tag.ends_with("/>") || tag.starts_with("<?") || tag.starts_with("<!");
        if (tag.starts_with("<dcsset:item ") || tag.starts_with("<dcsset:item>"))
            && !closed
            && !tag.contains(" iID=")
        {
            let k = counts.last_mut().map_or(1, |c| {
                *c += 1;
                *c
            });
            out.push_str(&tag[..tag.len() - 1]);
            out.push_str(&format!(" iID=\"{k}\">"));
        } else {
            out.push_str(tag);
        }
        if !closed {
            counts.push(0);
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn numbered_items(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    let mut k = 0;
    while let Some(a) = rest.find("<dcsset:item ") {
        let b = rest[a..].find('>').map_or(rest.len(), |b| a + b);
        out.push_str(&rest[..b]);
        let head = &rest[a..b];
        if !head.contains(" iID=") && !head.ends_with('/') {
            k += 1;
            out.push_str(&format!(" iID=\"{k}\""));
        }
        rest = &rest[b..];
    }
    out.push_str(rest);
    out
}

fn manual_additional_data(l: &ManualList, table: Option<i32>) -> Vec<u8> {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let lst = BinNode::List;
    let mut names: Vec<BinNode> = Vec::new();
    let mut count = 0;
    if l.table.hierarchical {
        hierarchical_names(l, &mut names, &mut count);
    } else {
        plain_names(l, &mut names, &mut count);
    }
    if !l.closed.is_empty() {
        let open = |pair: &[BinNode]| {
            !pair
                .iter()
                .any(|n| matches!(n, BinNode::Atom(a) if a.as_str().is_some_and(|n| l.closed.has(None, &n))))
        };
        names = names
            .chunks(2)
            .filter(|p| open(p))
            .flatten()
            .cloned()
            .collect();
        count = names.len() as i128 / 2;
    }
    if !l.params.is_empty() {
        count += 1;
        names.push(s("DataParameters"));
        names.push(s("ПараметрыДанных"));
    }
    let mut list = vec![i(count)];
    list.extend(names);
    let restricted = if l.aliased {
        restricted_fields(l)
    } else {
        Vec::new()
    };
    let mut fields = vec![i(restricted.len() as i128)];
    for (n, flags) in &restricted {
        fields.push(lst(vec![s(n), i(i128::from(*flags)), i(0)]));
    }
    let positions = |bit: u8| -> Vec<BinNode> {
        restricted
            .iter()
            .enumerate()
            .filter(|(_, (_, f))| f & bit != 0)
            .map(|(k, _)| i(k as i128))
            .collect()
    };
    let grouping = positions(1);
    let ordering = positions(2);
    let table_part = match table {
        Some(id) => lst(vec![
            i(1),
            i(i128::from(id)),
            lst(vec![
                i(1),
                lst(vec![
                    lst(fields),
                    lst(vec![
                        i(grouping.len() as i128),
                        lst(grouping),
                        i(ordering.len() as i128),
                        lst(ordering),
                        i(0),
                        lst(vec![]),
                    ]),
                ]),
            ]),
        ]),
        None => lst(vec![i(0)]),
    };
    brace::binary::encode_all(&[lst(vec![i(1), lst(list), table_part, i(0)])])
}

fn manual_changes_version(l: &ManualList) -> u32 {
    let stage1: u32 = if l.has_user_settings { 22 } else { 20 };
    if !l.has_table {
        return stage1 + l.bsl_changes + 2 * l.server_state_items;
    }
    let first_src: u32 = 2;
    let auto_order_blocked = l.code_restricted.iter().any(|c| same_word(c, &l.order))
        && l.code
            .as_deref()
            .is_none_or(|code| l.code_restricted.iter().any(|c| same_word(c, code)));
    let (stage2_auto, stage4_invalid): (u32, u32) = if !l.has_order {
        let auto: u32 = if auto_order_blocked || l.order.is_empty() {
            0
        } else {
            6
        };
        let non_main: u32 = if !l.main && !l.old_compat && l.has_user_settings {
            2
        } else {
            0
        };
        (auto.saturating_sub(non_main), 0)
    } else {
        let invalid_order = l.order_column.as_deref().is_some_and(|o| {
            restricted_fields(l)
                .iter()
                .any(|(c, f)| same_word(c, o) && f & 2 != 0)
        });
        let invalid = if invalid_order {
            2 + if auto_order_blocked { 0 } else { 6 }
        } else {
            0
        };
        (0, invalid)
    };
    let load_us: u32 = if l.old_compat { 0 } else { 2 };
    let table_connected: u32 = if l.connected { 2 } else { 0 };
    let server_state = 2 * l.server_state_items;
    stage1
        + first_src
        + stage2_auto
        + l.bsl_changes
        + stage4_invalid
        + load_us
        + table_connected
        + server_state
}

fn restricted_fields(l: &ManualList) -> Vec<(String, u8)> {
    let mut out: Vec<(String, u8)> = l
        .columns
        .iter()
        .filter(|(c, t)| l.shown.contains(c) && !l.hidden.contains(c) && unlimited_string(t))
        .map(|(c, _)| (c.clone(), 2))
        .collect();
    for c in &l.code_restricted {
        match out.iter_mut().find(|(n, _)| n == c) {
            Some((_, f)) => *f |= 3,
            None => out.push((c.clone(), 3)),
        }
    }
    out.sort_by_key(|(n, _)| collation_key(n));
    out
}

fn unlimited_string(t: &md_model::TypeDescription) -> bool {
    t.types.len() == 1
        && t.types[0].name.to_string() == "xs:string"
        && t.string.is_none_or(|q| q.length == 0)
}

const PLAIN_SERVICE: [(&str, &str); 3] = [
    ("DeletionMark", "ПометкаУдаления"),
    ("Predefined", "Предопределенный"),
    ("Ref", "Ссылка"),
];

fn plain_names(l: &ManualList, names: &mut Vec<brace::binary::BinNode>, count: &mut i128) {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    if l.by_column.is_some() {
        names_by_column(l, names, count);
        return;
    }
    if l.implicit_service {
        implicit_names(l, names, count);
        return;
    }
    if l.aliased {
        aliased_names(l, names, count);
        return;
    }
    let seen = |c: &String| l.connected && l.shown.contains(c) && !l.hidden.contains(c);
    let mut shown: Vec<(&str, Option<&str>)> = l
        .shown
        .iter()
        .filter(|c| seen(c))
        .map(|c| {
            if l.description_std && *c == l.description {
                ("Description", Some("Наименование"))
            } else if let Some((_, en, ru)) = l.std_shown.iter().find(|(x, _, _)| x == c) {
                (*en, Some(*ru))
            } else {
                (c.as_str(), None)
            }
        })
        .collect();
    shown.sort_by_key(|(n, _)| collation_key(n));
    for (n, ru) in shown {
        *count += 1;
        names.push(s(n));
        names.push(ru.map_or_else(|| i(0), s));
    }
    let code_std =
        l.code.as_deref() == Some("Код") && (!l.connected || !l.shown.iter().any(|x| x == "Код"));
    let not_shown =
        |ru: &str| l.names.iter().any(|c| c == ru) && !l.shown.iter().any(|c| c == ru && seen(c));
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if code_std {
        pairs.push(("Code", "Код"));
    }
    if not_shown("ВерсияДанных") {
        pairs.push(("DataVersion", "ВерсияДанных"));
    }
    let description_std = (l.owner_column || !l.connected)
        && l.description == "Наименование"
        && not_shown("Наименование");
    if description_std {
        pairs.push(("Description", "Наименование"));
    }
    if l.owner_column && l.owner.as_deref() == Some("Владелец") && not_shown("Владелец")
    {
        pairs.push(("Owner", "Владелец"));
    }
    for (en, ru) in PLAIN_SERVICE {
        if not_shown(ru) {
            pairs.push((en, ru));
        }
    }
    pairs.sort_by_key(|(en, _)| *en);
    for (en, ru) in &pairs {
        *count += 1;
        names.push(s(en));
        names.push(s(ru));
    }
    let mut other: Vec<&str> = l
        .names
        .iter()
        .map(String::as_str)
        .filter(|c| {
            !l.shown.iter().any(|x| x == c && seen(x))
                && !pairs.iter().any(|(_, ru)| ru == c)
                && !same_word(c, "Представление")
        })
        .collect();
    other.sort_by_key(|n| collation_key(n));
    for c in other {
        *count += 1;
        names.push(s(c));
        names.push(i(0));
    }
}

fn aliased_names(l: &ManualList, names: &mut Vec<brace::binary::BinNode>, count: &mut i128) {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let seen = |c: &String| {
        l.connected
            && ((l.shown.contains(c) && !l.hidden.contains(c))
                || l.picture_field
                    .as_deref()
                    .is_some_and(|pf| same_word(pf, c)))
    };
    let available = l.names.iter().filter(|c| !l.fo_disabled.contains(c));
    let mut shown: Vec<&str> = available
        .clone()
        .filter(|c| seen(c))
        .map(String::as_str)
        .collect();
    shown.sort_by_key(|n| collation_key(n));
    let mut other: Vec<&str> = available.filter(|c| !seen(c)).map(String::as_str).collect();
    other.sort_by_key(|n| collation_key(n));
    for n in shown.into_iter().chain(other) {
        *count += 1;
        names.push(s(n));
        names.push(i(0));
    }
}

fn stored_number(stored: Option<&[(String, u32)]>, name: &str, id: u32) -> u32 {
    stored
        .and_then(|m| m.iter().find(|(n, _)| crate::names::same(n, name)))
        .map_or(id, |(_, n)| *n)
}

pub(crate) fn unmapped_number(map: &[(String, u32)], t: &MainTable, name: &str) -> Option<u32> {
    let all: Vec<(&str, &str)> = match &t.own {
        Some(own) => own
            .columns
            .iter()
            .map(|c| (c.en.unwrap_or(c.name.as_str()), c.name.as_str()))
            .collect(),
        None => own_data(t)
            .into_iter()
            .map(|n| (n, standard_pair(t, n).unwrap_or(n)))
            .collect(),
    };
    unmapped_among(map, &all, name)
}

fn unmapped_among(map: &[(String, u32)], all: &[(&str, &str)], name: &str) -> Option<u32> {
    let max = map.iter().map(|(_, n)| *n).max()?;
    let mapped = |n: &str| map.iter().any(|(m, _)| crate::names::same(m, n));
    let (sought, _) = all
        .iter()
        .find(|(a, b)| crate::names::same(a, name) || crate::names::same(b, name))?;
    let key = collation_key(sought);
    let before = all
        .iter()
        .filter(|(a, b)| !mapped(a) && !mapped(b) && collation_key(a) < key)
        .count();
    Some(max + 1 + u32::try_from(before).ok()?)
}

fn implicit_name(l: &ManualList, c: &str) -> (String, Option<&'static str>) {
    if l.implicit_named {
        return (c.to_string(), None);
    }
    if l.description_std && c == l.description {
        ("Description".to_string(), Some("Наименование"))
    } else if l.code.as_deref() == Some(c) && c == "Код" {
        ("Code".to_string(), Some("Код"))
    } else if l.owner.as_deref() == Some(c) {
        ("Owner".to_string(), Some("Владелец"))
    } else {
        (c.to_string(), None)
    }
}

fn query_numbering(cfg: &Configuration) -> bool {
    let mode = cfg
        .props
        .iter()
        .find(|p| p.name == "CompatibilityMode")
        .and_then(|p| match &p.value {
            MdValue::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .unwrap_or_default();
    let digits: Vec<u32> = mode
        .trim_start_matches("Version")
        .split('_')
        .filter_map(|p| p.parse().ok())
        .collect();
    matches!(digits.as_slice(), [8, 3, n] if *n <= 12)
}

fn implicit_names(l: &ManualList, names: &mut Vec<brace::binary::BinNode>, count: &mut i128) {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let named = |c: &str| implicit_name(l, c);
    let mut shown: Vec<(String, Option<&str>)> = if l.connected {
        l.shown.iter().map(|c| named(c)).collect()
    } else {
        Vec::new()
    };
    shown.sort_by_key(|(n, _)| collation_key(n));
    let mut rest: Vec<(String, Option<&str>)> = l
        .names
        .iter()
        .filter(|c| !l.connected || !l.shown.contains(c))
        .map(|c| named(c))
        .collect();
    rest.retain(|(n, _)| !(l.mark_selected && n == "ПометкаУдаления"));
    rest.push(("DeletionMark".to_string(), Some("ПометкаУдаления")));
    rest.push(("Ref".to_string(), Some("Ссылка")));
    let named = |(n, _): &(String, Option<&str>)| n == "Owner";
    if l.owner.is_some() && !l.owner_column && !rest.iter().chain(&shown).any(named) {
        rest.push(("Owner".to_string(), Some("Владелец")));
    }
    rest.sort_by_key(|(n, _)| collation_key(n));
    for (n, ru) in shown.into_iter().chain(rest) {
        *count += 1;
        names.push(s(&n));
        names.push(ru.map_or_else(|| i(0), s));
    }
}

fn columns_without_names(
    select: &[String],
    alias: Option<&str>,
    table: &MainTable,
) -> Vec<(String, &'static str, &'static str)> {
    (table.standard.iter())
        .filter(|(_, ru)| explicit_alias_of(select, alias, ru) == Some(false))
        .filter_map(|(en, ru)| Some((column_of(select, alias, ru)?, *en, *ru)))
        .collect()
}

impl ManualList<'_> {
    pub(crate) fn added_service(&self) -> Vec<(&'static str, &'static str)> {
        let tokens = words(&strip_query_comments(&self.query));
        let select = selection(&tokens);
        let folders = self.table.hierarchical;
        [
            ("DeletionMark", "ПометкаУдаления", true),
            ("IsFolder", "ЭтоГруппа", folders && !self.items_hierarchy),
            ("Owner", "Владелец", self.owned()),
            ("Parent", "Родитель", folders),
            ("Ref", "Ссылка", true),
        ]
        .into_iter()
        .filter(|(_, ru, has)| *has && column_of(select, self.alias.as_deref(), ru).is_none())
        .map(|(en, ru, _)| (en, ru))
        .collect()
    }

    pub(crate) fn owned(&self) -> bool {
        matches!(self.table.object.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty())
    }

    pub(crate) fn service_column(&self, ru: &str) -> (String, bool) {
        let tokens = words(&strip_query_comments(&self.query));
        let select = selection(&tokens);
        match column_of(select, self.alias.as_deref(), ru) {
            Some(c) => {
                let named = !(self.by_column.iter().flatten()).any(|(column, ..)| *column == c);
                (c, named)
            }
            None => (ru.to_string(), false),
        }
    }
}

fn names_by_column(l: &ManualList, names: &mut Vec<brace::binary::BinNode>, count: &mut i128) {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let named = |c: &String| -> (String, Option<&'static str>) {
        match (l.by_column.iter().flatten()).find(|(column, ..)| column == c) {
            Some((_, en, ru)) => (en.to_string(), Some(*ru)),
            None => (c.clone(), None),
        }
    };
    let seen = |c: &&String| l.connected && l.shown.contains(c) && !l.hidden.contains(c);
    let mut shown: Vec<_> = l.names.iter().filter(seen).map(named).collect();
    let mut rest: Vec<_> = (l.names.iter()).filter(|c| !seen(c)).map(named).collect();
    rest.extend((l.added_service().into_iter()).map(|(en, ru)| (en.to_string(), Some(ru))));
    shown.sort_by_key(|(n, _)| collation_key(n));
    rest.sort_by_key(|(n, _)| collation_key(n));
    for (n, ru) in shown.into_iter().chain(rest) {
        *count += 1;
        names.push(s(&n));
        names.push(ru.map_or_else(|| BinNode::Atom(Atom::int(0)), s));
    }
}

fn hierarchical_names(l: &ManualList, names: &mut Vec<brace::binary::BinNode>, count: &mut i128) {
    if l.by_column.is_some() {
        names_by_column(l, names, count);
        return;
    }
    if l.aliased {
        aliased_names(l, names, count);
        return;
    }
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let own = |c: &str| !(l.folder_selected && c == "ЭтоГруппа");
    let std_of = |c: &str| l.std_shown.iter().find(|(x, _, _)| x == c);
    let ref_std = std_of("Ссылка").is_some();
    let seen =
        |c: &str| l.connected && l.shown.iter().any(|x| x == c) && !l.hidden.iter().any(|x| x == c);
    let mut shown: Vec<(&str, Option<&str>)> = l
        .shown
        .iter()
        .map(String::as_str)
        .filter(|c| own(c) && seen(c) && !(ref_std && *c == "Ссылка"))
        .map(|c| match std_of(c) {
            Some((_, en, ru)) => (*en, Some(*ru)),
            None => (c, None),
        })
        .collect();
    shown.sort_by_key(|(n, _)| collation_key(n));
    for (c, ru) in &shown {
        *count += 1;
        names.push(s(c));
        names.push(ru.map_or_else(|| i(0), s));
    }
    let mut rest: Vec<(&str, Option<&str>)> = MANUAL_SERVICE
        .iter()
        .copied()
        .filter(|(en, _)| {
            !(*en == "Ref" && l.ref_selected && !ref_std && !l.service_selected.contains(&"Ссылка"))
        })
        .filter(|(en, _)| !(*en == "IsFolder" && l.items_hierarchy))
        .map(|(en, ru)| (en, Some(ru)))
        .collect();
    for (en, ru) in [
        ("Predefined", "Предопределенный"),
        ("DataVersion", "ВерсияДанных"),
    ] {
        let shown_std = l.std_shown.iter().any(|(c, _, _)| c == ru) && seen(ru);
        if !shown_std && l.service_selected.contains(&ru) {
            rest.push((en, Some(ru)));
        }
    }
    let service_column = |c: &str| l.service_selected.contains(&c) || (ref_std && c == "Ссылка");
    rest.extend(
        l.names
            .iter()
            .map(String::as_str)
            .filter(|c| own(c) && !seen(c) && !service_column(c))
            .map(|c| match std_of(c) {
                Some((_, en, ru)) => (*en, Some(*ru)),
                None => match l.std_selected.iter().find(|(_, ru)| *ru == c) {
                    Some((en, ru)) => (*en, Some(*ru)),
                    None => (c, None),
                },
            }),
    );
    rest.sort_by_key(|(n, _)| collation_key(n));
    for (c, ru) in rest {
        *count += 1;
        names.push(s(c));
        names.push(ru.map_or_else(|| i(0), s));
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the settings composer of one list"
)]
fn composer(
    attr: &ListAttr,
    order: &[&str],
    fid: &str,
    name: &str,
    cache: Option<&str>,
    fixed: &str,
    user_order: Option<&str>,
    user_wire: Option<&str>,
) -> Result<String, QueryError> {
    let mut c = String::new();
    c.push_str("<dl:SettingsComposer>");
    c.push_str(&format!("<dcsset:settings{UI_NS}>"));
    if attr.list_settings.iter().any(|s| s.name == "order") {
        for s in &attr.list_settings {
            c.push_str(&numbered_part(s, &with_order(s, order)));
        }
    } else {
        if !order.is_empty() {
            c.push_str(&format!(
                "<dcsset:order>{}</dcsset:order>",
                auto_order_items(order)
            ));
        }
        for s in &attr.list_settings {
            c.push_str(&numbered_part(s, &s.xml));
        }
    }
    c.push_str("</dcsset:settings>");
    let opening = super::session::uuid_of(format!("dl-source:{fid}:{name}").as_bytes());
    c.push_str(&format!(
        "<dcsset:source behaviour=\"2\"><dcsset:sourceID xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>0</dl:kind>\
<dl:formUUID>{fid}</dl:formUUID><dl:data>{}</dl:data>",
        source_data(fid, &opening)
    ));
    if let Some(cache) = cache {
        c.push_str(&format!(
            "<dl:availableSettingsCache xsi:type=\"DCSAvailableSettingsInfoCache\"><item><setupObject/>{cache}</item></dl:availableSettingsCache>"
        ));
    }
    c.push_str("</dcsset:sourceID></dcsset:source>");
    match user_wire {
        Some(wire) => c.push_str(&format!(
            "<dcsset:userSettings{UI_NS}>{}</dcsset:userSettings>",
            super::rows::prefixed_user_settings_content(wire)?
        )),
        None => c.push_str(&user_settings(attr, order, user_order)?),
    }
    c.push_str(fixed);
    c.push_str("</dl:SettingsComposer>");
    Ok(c)
}

fn user_settings(
    attr: &ListAttr,
    order: &[&str],
    user_order: Option<&str>,
) -> Result<String, QueryError> {
    let mut c = String::new();
    let user: Vec<&Setting> = attr
        .list_settings
        .iter()
        .filter(|s| s.user_id.is_some())
        .collect();
    let filter = (attr.list_settings.iter())
        .find(|s| s.name == "filter")
        .map_or(Ok(UserFilterCopy::default()), |s| user_filter_copy(&s.xml))?;
    if user.is_empty()
        && filter.single.is_empty()
        && !attr
            .list_settings
            .iter()
            .any(|s| s.name == "itemsUserSettingID")
    {
        c.push_str(&format!("<dcsset:userSettings{UI_NS}/>"));
    } else {
        c.push_str(&format!("<dcsset:userSettings{UI_NS}>"));
        c.push_str(&filter.single);
        for s in &user {
            let ty = match s.name.as_str() {
                "filter" => "Filter",
                "order" => "Order",
                "conditionalAppearance" => "ConditionalAppearance",
                other => {
                    return Err(unobserved(format!(
                        "a user setting of the list settings {other}"
                    )));
                }
            };
            let items = if s.name == "filter" {
                items_of(&format!("<dcsset:filter>{}</dcsset:filter>", filter.whole))
            } else if let Some(items) = user_order.filter(|_| s.name == "order") {
                items.to_string()
            } else {
                let part = numbered_part(s, &with_order(s, order));
                if s.name == "order" {
                    items_of(&without_hidden(&part))
                } else {
                    items_of(&part)
                }
            };
            c.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:{ty}\">{items}<dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                s.user_id.as_deref().unwrap_or("")
            ));
        }
        if let Some(s) = attr
            .list_settings
            .iter()
            .find(|s| s.name == "itemsUserSettingID")
        {
            let structure_items: String = attr
                .list_settings
                .iter()
                .filter(|x| x.name == "item")
                .map(|x| numbered_structure_item(&x.xml, None))
                .collect();
            c.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:SettingStructure\">{structure_items}<dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                items_text(&s.xml)
            ));
        }
        c.push_str("</dcsset:userSettings>");
    }
    Ok(c)
}

pub(crate) fn standard_settings_value(
    cfg: &Configuration,
    form_text: &str,
    l: &super::rows::ListRef,
    elements_changed: bool,
) -> Result<String, QueryError> {
    settings_value(cfg, form_text, l, None, elements_changed, None)
}

pub(crate) fn current_user_settings(
    cfg: &Configuration,
    form_text: &str,
    l: &super::rows::ListRef,
) -> Result<String, QueryError> {
    for whole in [&l.sent_settings, &l.variant_xml] {
        if let Some(xml) = whole.borrow().as_ref() {
            return Ok(xml.clone());
        }
    }
    let attr = list_attr(form_text, &l.attr);
    let chosen = chosen_order(l);
    if let Some(m) = &l.manual {
        let order = [m.order.as_str()];
        let order: &[&str] = if m.order.is_empty() { &[] } else { &order };
        return user_settings(&attr, order, chosen.as_deref());
    }
    let t = main_table(cfg, &l.main)?;
    user_settings(&attr, t.order_fields, chosen.as_deref())
}

fn chosen_order(l: &super::rows::ListRef) -> Option<String> {
    let order: Vec<(String, String)> = l
        .user_order
        .borrow()
        .iter()
        .map(|(f, desc)| (f.clone(), if *desc { "Desc" } else { "Asc" }.to_string()))
        .collect();
    (!order.is_empty()).then(|| order_items(&order))
}

pub(crate) fn loaded_settings_value(
    cfg: &Configuration,
    form_text: &str,
    l: &super::rows::ListRef,
    elements_changed: bool,
) -> Result<String, QueryError> {
    let chosen: Vec<(String, String)> = l
        .user_order
        .borrow()
        .iter()
        .map(|(f, desc)| (f.clone(), if *desc { "Desc" } else { "Asc" }.to_string()))
        .collect();
    let before = l.sent_version.get();
    settings_value(
        cfg,
        form_text,
        l,
        Some(&chosen),
        elements_changed,
        Some(before),
    )
}

pub(crate) fn pool_cache(
    cfg: &Configuration,
    attr: &ListAttr,
    t: &MainTable,
    loaded: Option<&LoadedVariant>,
) -> Option<String> {
    if attr.shows_comparison()
        || t.own_virtual
        || t.object.kind == MdKind::FilterCriterion
        || loaded.is_none() && has_parameters(attr)
    {
        return None;
    }
    let uses = match loaded {
        Some(v) => v.cache_uses.clone(),
        None => {
            let own = user_settings(attr, t.order_fields, None).ok()?;
            let wire = super::rows::wire_user_settings_of(
                &super::rows::stored_user_settings_of(&own).ok()?,
            )
            .ok()?;
            cache_uses(&super::rows::variant_parts(&wire).ok()?.0).ok()?
        }
    };
    super::dcs::cached_fields(cfg, t, &uses).ok()
}

fn has_parameters(attr: &ListAttr) -> bool {
    let query = attr.named_query().unwrap_or_default();
    attr.table_own
        && (words(&strip_query_comments(&query)).windows(2)).any(|w| w[0] == "&" && is_ident(&w[1]))
}

pub(crate) fn pool_cache_of(
    cfg: &Configuration,
    form_text: &str,
    name: &str,
    loaded: Option<&LoadedVariant>,
) -> Option<String> {
    let attr = list_attr(form_text, name);
    let t = main_table(cfg, attr.main_table.as_deref()?).ok()?;
    pool_cache(cfg, &attr, &t, loaded)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LoadedVariant {
    pub(crate) order: Vec<(String, String)>,
    pub(crate) user: super::rows::UserFilter,
    pub(crate) wire: Option<String>,
    pub(crate) all: String,
    pub(crate) cache_uses: Vec<u8>,
}

fn cache_uses(parts: &[super::rows::UserPart]) -> Result<Vec<u8>, QueryError> {
    let with = |kind: &str| parts.iter().any(|p| p.kind == kind && p.items > 0);
    if with("SettingStructure") {
        return Err(unobserved(
            "the cache of the available fields of loaded user settings with a structure",
        ));
    }
    let appearance = with("ConditionalAppearance");
    let mut uses = Vec::new();
    if appearance {
        uses.push(0);
    }
    if with("Order") {
        uses.push(5);
    }
    if with("Filter") {
        uses.push(2);
    }
    if appearance {
        uses.push(4);
    }
    Ok(uses)
}

pub(crate) fn stored_variant(
    cfg: &Configuration,
    form_text: &str,
    l: &super::rows::ListRef,
    file: &[u8],
) -> Result<LoadedVariant, QueryError> {
    let attr = list_attr(form_text, &l.attr);
    let t = main_table(cfg, &l.main)?;
    variant_settings(&attr, &t, &attr.renamed_settings(&t, file))
}

fn variant_settings(
    attr: &ListAttr,
    t: &MainTable,
    file: &[u8],
) -> Result<LoadedVariant, QueryError> {
    let wire = super::rows::wire_user_settings_of(file)?;
    let (parts, reduced) = super::rows::variant_parts(&wire)?;
    let mut order = Vec::new();
    let mut whole = false;
    for p in &parts {
        match p.kind.as_str() {
            "Order" => {
                whole |= p.items != p.order.len() || (p.items > 0 && !p.plain);
                for (field, kind) in &p.order {
                    if !matches!(kind.as_str(), "Asc" | "Desc")
                        || field.is_empty()
                        || field.contains('.')
                        || t.missing(field)
                    {
                        return Err(unobserved(
                            "a variant of the user settings of a list with an order item not observed",
                        ));
                    }
                    order.push((field.clone(), kind.clone()));
                }
            }
            "Filter" => {
                whole |= p.items > 0;
            }
            _ => {}
        }
    }
    let items = (!order.is_empty()).then(|| order_items(&order));
    let ours = user_settings(attr, t.order_fields, items.as_deref())?;
    let ours = super::rows::wire_user_settings_of(&super::rows::stored_user_settings_of(&ours)?)?;
    if super::rows::variant_parts(&ours)?.1 != reduced {
        return Err(unobserved(
            "a variant of the user settings of a list with more than an order and a filter",
        ));
    }
    Ok(LoadedVariant {
        order,
        user: super::rows::UserFilter::of(&parts),
        wire: whole.then(|| wire.clone()),
        all: wire,
        cache_uses: Vec::new(),
    })
}

pub(crate) fn settings_value(
    cfg: &Configuration,
    form_text: &str,
    l: &super::rows::ListRef,
    order: Option<&[(String, String)]>,
    elements_changed: bool,
    loaded_after: Option<Option<u32>>,
) -> Result<String, QueryError> {
    let attr = list_attr(form_text, &l.attr);
    let t = main_table(cfg, &l.main)?;
    let journal = match t.object.kind {
        MdKind::Catalog
        | MdKind::Document
        | MdKind::InformationRegister
        | MdKind::AccumulationRegister
        | MdKind::AccountingRegister
        | MdKind::ChartOfCharacteristicTypes
        | MdKind::ChartOfAccounts
        | MdKind::Task
        | MdKind::BusinessProcess
        | MdKind::FilterCriterion => false,
        MdKind::DocumentJournal => true,
        other => {
            return Err(unobserved(format!(
                "the standard settings of a list of {other:?}"
            )));
        }
    };
    let chosen = order.filter(|o| !o.is_empty()).map(order_items);
    let inner = match (order.is_some(), l.user_settings_xml.borrow().as_deref()) {
        (true, Some(xml)) => {
            let wire =
                super::rows::wire_user_settings_of(&super::rows::stored_user_settings_of(xml)?)?;
            wire.strip_prefix(&format!(
                "<userSettings{}>",
                super::rows::SETTINGS_COMPOSER_NS
            ))
            .and_then(|r| r.strip_suffix("</userSettings>"))
            .map(str::to_string)
            .ok_or_else(|| unobserved("the user settings of a loaded variant"))?
        }
        _ => {
            let opened = user_settings(&attr, t.order_fields, chosen.as_deref())?;
            let Some(inner) = opened
                .strip_prefix(&format!("<dcsset:userSettings{UI_NS}>"))
                .and_then(|r| r.strip_suffix("</dcsset:userSettings>"))
            else {
                return Err(unobserved(
                    "the standard settings of a list without user settings",
                ));
            };
            inner
                .replace("<dcsset:", "<")
                .replace("</dcsset:", "</")
                .replace("xsi:type=\"dcsset:", "xsi:type=\"")
        }
    };
    let mut v = String::from(
        "<DynamicList xmlns=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" ChangeState=\"",
    );
    let whole = journal || elements_changed;
    v.push_str(if whole { "41\">" } else { "1\">" });
    if whole && l.picture {
        v.push_str("<DataPaths><id>10000000</id></DataPaths>");
    }
    v.push_str(&format!(
        "<SettingsComposer><userSettings xmlns=\"{NS_DCS_SETTINGS}\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\">{inner}</userSettings></SettingsComposer>"
    ));
    if whole {
        v.push_str("<AdditionalData>");
        v.push_str(&base64_lines(&additional_data(
            &t,
            &l.used.borrow(),
            &l.chars,
            Some(l.table),
            &std::collections::BTreeSet::new(),
            &l.closed,
        )));
        v.push_str("</AdditionalData>");
    }
    let standard = match t.object.kind {
        MdKind::DocumentJournal => 56,
        MdKind::FilterCriterion => 42,
        MdKind::ChartOfCharacteristicTypes => 46,
        _ if l.group_field.is_some() => 46,
        _ => 50,
    } - if l.from_pool { 4 } else { 0 };
    let changed = if elements_changed && !journal { 4 } else { 0 };
    let version = match loaded_after {
        None => standard + changed,
        Some(before) => before.unwrap_or(standard) + 2 + changed,
    };
    l.sent_version.set(Some(version));
    v.push_str(&format!("<ChangesVersion>{version}</ChangesVersion>"));
    v.push_str("</DynamicList>");
    Ok(v)
}

#[derive(Default)]
struct UserFilterCopy {
    single: String,
    whole: String,
}

fn user_filter_copy(xml: &str) -> Result<UserFilterCopy, QueryError> {
    fn items<'a, 'i>(n: roxmltree::Node<'a, 'i>) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
        n.children().filter(|c| c.tag_name().name() == "item")
    }
    fn text<'a>(n: roxmltree::Node<'a, '_>, tag: &str) -> Option<&'a str> {
        (n.children().find(|c| c.tag_name().name() == tag))
            .and_then(|c| c.text())
            .map(str::trim)
            .filter(|t| !t.is_empty())
    }
    fn single(out: &mut String, doc: &str, n: roxmltree::Node) {
        for it in items(n) {
            if let Some(id) = text(it, "userSettingID") {
                let group = it
                    .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .is_some_and(|t| t.ends_with("FilterItemGroup"));
                out.push_str(if group {
                    "<dcsset:item xsi:type=\"dcsset:FilterItemGroup\">"
                } else {
                    "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\">"
                });
                if text(it, "use") == Some("false") {
                    leaf(out, "dcsset:use", &[], "false");
                }
                if group {
                    leaf(out, "dcsset:groupType", &[], "AndGroup");
                } else {
                    let kind = text(it, "comparisonType").unwrap_or("Equal");
                    leaf(out, "dcsset:comparisonType", &[], kind);
                    for right in it.children().filter(|c| c.tag_name().name() == "right") {
                        out.push_str(&doc[right.range()]);
                    }
                }
                leaf(out, "dcsset:userSettingID", &[], id);
                out.push_str("</dcsset:item>");
            }
            single(out, doc, it);
        }
    }
    fn holds_id(n: roxmltree::Node) -> bool {
        text(n, "userSettingID").is_some() || items(n).any(holds_id)
    }
    let text_of = format!("<r {}>{xml}</r>", super::rows::answer_ns());
    let doc = xml_tree::parse(&text_of)
        .map_err(|e| unobserved(format!("the filter of the settings of a list: {e}")))?;
    let mut out = UserFilterCopy::default();
    let Some(filter) = doc.root_element().first_element_child() else {
        return Ok(out);
    };
    single(&mut out.single, &text_of, filter);
    let whole: String = items(filter)
        .filter(|it| text(*it, "viewMode") != Some("Inaccessible") && !holds_id(*it))
        .map(|it| &text_of[it.range()])
        .collect();
    out.whole = numbered_nested_items(&whole);
    Ok(out)
}

pub(crate) fn user_settings_elchs(
    cfg: &Configuration,
    desc: &form_model::FormDesc,
    form_text: &str,
    only: Option<&str>,
    last_id: impl FnOnce() -> Option<i32>,
) -> (String, Vec<QuickItems>) {
    const BASE_ID: i32 = 20_000;

    let mut made = Vec::new();
    let compat_code = super::session::compat_code(cfg);
    if compat_code < 80303 || form_text.is_empty() {
        return (String::new(), made);
    }
    let Ok(doc) = xml_tree::parse(form_text) else {
        return (String::new(), made);
    };
    let v85 = super::session::window_interface(cfg) == "Версия8_5";
    let mut out = String::new();
    let mut last_id = Some(last_id);
    let mut next_id = BASE_ID;
    for tbl in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Table")
    {
        let Some(group_name) = tbl
            .children()
            .find(|c| c.tag_name().name() == "UserSettingsGroup")
            .and_then(|c| c.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(data_path) = tbl
            .children()
            .find(|c| c.tag_name().name() == "DataPath")
            .and_then(|c| c.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if only.is_some_and(|o| o != data_path) {
            continue;
        }
        let Some(group_item) = desc.find(group_name) else {
            continue;
        };
        if group_item.kind != form_model::ItemKind::UsualGroup {
            continue;
        }
        let Some(attr_desc) = desc.attributes.iter().find(|a| a.name == data_path) else {
            continue;
        };
        if !attr_desc.ty.types.iter().any(|t| t == "cfg:DynamicList") {
            continue;
        }
        let attr = list_attr(form_text, data_path);
        let quick: Vec<(usize, &UserFilterItem)> = (attr.quick_items.iter().enumerate())
            .filter(|(_, q)| q.shown && (!attr.manual_query || q.top && q.group.is_none()))
            .collect();
        if quick.is_empty() {
            continue;
        }
        let mt_table = attr
            .main_table
            .as_deref()
            .and_then(|mt| main_table(cfg, mt).ok());
        let owner = attr
            .main_table
            .as_deref()
            .and_then(|mt| main_table_object(cfg, mt));
        let attr_id = attr_desc.id;
        if let Some(f) = last_id.take() {
            next_id = f().map_or(BASE_ID, |l| l + 1);
        }
        let specs: Vec<super::list_quick::QuickItemSpec> = quick
            .into_iter()
            .map(|(idx, f)| {
                let (field_title, base_choice) = mt_table
                    .as_ref()
                    .and_then(|t| super::dcs::filter_field(cfg, t, &f.field).ok())
                    .unwrap_or_else(|| {
                        let title = owner
                            .and_then(|o| o.children.iter().find(|c| c.name == f.field))
                            .and_then(|c| {
                                c.synonym
                                    .0
                                    .iter()
                                    .find(|(l, _)| l == "ru")
                                    .or_else(|| c.synonym.0.first())
                                    .map(|(_, t)| t.as_str())
                                    .filter(|t| !t.is_empty())
                            })
                            .unwrap_or(&f.field)
                            .to_string();
                        (title, "FoldersAndItems".to_string())
                    });
                let title = f
                    .user_setting_presentation
                    .as_deref()
                    .or(f.presentation.as_deref())
                    .or(f.group)
                    .map(str::to_string)
                    .unwrap_or(field_title);
                let kind = if f.presentation.is_some() || f.group.is_some() {
                    super::list_quick::QuickItemKind::CheckBoxOnly
                } else {
                    super::list_quick::QuickItemKind::FilterComparison {
                        comparison: f.comparison.clone(),
                        choice: super::list_quick::effective_choice(&base_choice, &f.comparison),
                    }
                };
                super::list_quick::QuickItemSpec {
                    index: idx,
                    title,
                    kind,
                }
            })
            .collect();
        let built = super::list_quick::build_quick_elchs(
            &specs,
            &super::list_quick::QuickBuildOpts {
                group_id: group_item.id,
                attr_id,
                attr_name: data_path,
                first_id: next_id,
                v85,
                compat_code,
                screen_width: 0,
            },
        );
        out.push_str(&built.elchs);
        next_id = built.next_id;
        made.push(QuickItems {
            data_path: data_path.to_string(),
            deleted: built.deleted,
            next_id: built.next_id,
        });
    }
    (out, made)
}

#[derive(Debug, Clone)]
pub(crate) struct QuickItems {
    pub(crate) data_path: String,
    deleted: Vec<i32>,
    next_id: i32,
}

impl QuickItems {
    pub(crate) fn deleted(&self) -> Vec<i32> {
        self.deleted.clone()
    }

    pub(crate) fn next(&self) -> i32 {
        self.next_id
    }
}

fn main_table_object<'a>(cfg: &'a Configuration, main_table: &str) -> Option<&'a MdObject> {
    let (k, name) = main_table.split_once('.')?;
    let kind = match k {
        "Catalog" => MdKind::Catalog,
        "Document" => MdKind::Document,
        "DocumentJournal" => MdKind::DocumentJournal,
        "InformationRegister" => MdKind::InformationRegister,
        "AccumulationRegister" => MdKind::AccumulationRegister,
        "AccountingRegister" => MdKind::AccountingRegister,
        "ChartOfCharacteristicTypes" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfAccounts" => MdKind::ChartOfAccounts,
        "Task" => MdKind::Task,
        "FilterCriterion" => MdKind::FilterCriterion,
        _ => return None,
    };
    let name = match name.rsplit_once('.') {
        Some((o, "SliceLast" | "СрезПоследних")) if kind == MdKind::InformationRegister => {
            o
        }
        Some((o, "RecordsWithExtDimensions" | "ДвиженияССубконто"))
            if kind == MdKind::AccountingRegister =>
        {
            o
        }
        _ => name,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn items_text(xml: &str) -> String {
    let Some(k) = xml.find('>') else {
        return String::new();
    };
    let Some(e) = xml.rfind("</") else {
        return String::new();
    };
    if e <= k {
        return String::new();
    }
    xml[k + 1..e].to_string()
}

pub(crate) struct ManualList<'a> {
    list_params: Vec<String>,
    pub(crate) auto_fill: bool,
    pub(crate) table: MainTable<'a>,
    pub(crate) owner: Option<String>,
    pub(crate) query_numbers: bool,
    pub(crate) old_compat: bool,
    pub(crate) has_order: bool,
    pub(crate) main: bool,
    pub(crate) stored: Option<Vec<(String, u32)>>,
    pub(crate) implicit_named: bool,
    pub(crate) owner_column: bool,
    pub(crate) alias: Option<String>,
    pub(crate) query: String,
    pub(crate) prelude: String,
    pub(crate) fo_disabled: Vec<String>,
    pub(crate) list_view: bool,
    pub(crate) unset: Vec<(String, bsl_vm::Value)>,
    pub(crate) names: Vec<String>,
    pub(crate) columns: Vec<(String, md_model::TypeDescription)>,
    pub(crate) shown: Vec<String>,
    pub(crate) always: Vec<String>,
    pub(crate) folder_selected: bool,
    pub(crate) service_selected: Vec<&'static str>,
    pub(crate) std_selected: Vec<(&'static str, &'static str)>,
    pub(crate) by_column: Option<Vec<(String, &'static str, &'static str)>>,
    pub(crate) items_hierarchy: bool,
    pub(crate) ref_selected: bool,
    pub(crate) picture: bool,
    pub(crate) order: String,
    pub(crate) main_field_selected: bool,
    pub(crate) description: String,
    pub(crate) own: Vec<String>,
    pub(crate) description_std: bool,
    pub(crate) code: Option<String>,
    pub(crate) std_shown: Vec<(String, &'static str, &'static str)>,
    pub(crate) rows_order: Vec<(String, bool)>,
    pub(crate) implicit_service: bool,
    pub(crate) mark_selected: bool,
    pub(crate) filter: Vec<ListFilter>,
    pub(crate) virtual_table: bool,
    pub(crate) params: Vec<(String, md_model::TypeDescription)>,
    pub(crate) values: Vec<(String, bsl_vm::Value)>,
    pub(crate) fixed: Vec<(String, String, String)>,
    pub(crate) group_field: Option<String>,
    pub(crate) aliased: bool,
    pub(crate) closed: super::rights::ClosedFields,
    pub(crate) hidden: Vec<String>,
    pub(crate) always_hidden: Vec<String>,
    pub(crate) code_restricted: Vec<String>,
    pub(crate) has_user_settings: bool,
    pub(crate) server_state_items: u32,
    pub(crate) bsl_changes: u32,
    pub(crate) required: Vec<String>,
    pub(crate) text_changed: bool,
    pub(crate) extra: Vec<(String, String, String)>,
    pub(crate) on_get: Option<(String, String)>,
    pub(crate) settings_filter: Option<SettingsFilter>,
    pub(crate) code_filter: super::query::CodeFilter,
    pub(crate) filter_conds: Vec<String>,
    pub(crate) settings_unused: Vec<UnusedFilterItem>,
    pub(crate) settings_groups: Vec<String>,
    pub(crate) fixed_unused: Vec<UnusedFilterItem>,
    pub(crate) filter_groups: Vec<FilterGroup>,
    pub(crate) code_order: Option<CodeOrder>,
    pub(crate) form_order: Option<CodeOrder>,
    pub(crate) closed_order: Vec<String>,
    pub(crate) code_appearance: Vec<CellAppearance>,
    pub(crate) tree_no_expand: bool,
    pub(crate) folders_unfiltered: bool,
    pub(crate) order_column: Option<String>,
    pub(crate) has_table: bool,
    pub(crate) connected: bool,
    pub(crate) picture_field: Option<String>,
}

impl ManualList<'_> {
    fn used_name<'s>(&'s self, c: &'s str) -> &'s str {
        if let Some((_, en, _)) = (self.by_column.iter().flatten()).find(|(column, ..)| column == c)
        {
            return en;
        }
        if self.description_std && c == self.description {
            "Description"
        } else if let Some((_, en, _)) = self.std_shown.iter().find(|(x, _, _)| x == c) {
            en
        } else {
            c
        }
    }

    pub(crate) fn ids(&self) -> Vec<(String, u32)> {
        use brace::binary::BinNode;
        let mut names = Vec::new();
        let mut count = 0;
        if self.table.hierarchical {
            hierarchical_names(self, &mut names, &mut count);
        } else {
            plain_names(self, &mut names, &mut count);
        }
        let data: Vec<String> = names
            .iter()
            .step_by(2)
            .filter_map(|n| match n {
                BinNode::Atom(a) => a.as_str(),
                _ => None,
            })
            .collect();
        let data: Vec<String> = if self.query_numbers {
            self.names
                .iter()
                .map(|c| implicit_name(self, c).0)
                .collect()
        } else {
            data
        };
        let data: Vec<&str> = data.iter().map(String::as_str).collect();
        let mut order: Vec<&str> = self
            .shown
            .iter()
            .map(|c| self.used_name(c))
            .chain(self.always.iter().map(String::as_str))
            .collect();
        if let Some(pf) = self.picture_field.as_deref()
            && !order.iter().any(|c| same_word(c, pf))
        {
            order.push(pf);
        }
        let ids = field_numbers(&data, &order);
        order
            .into_iter()
            .zip(ids)
            .map(|(name, id)| {
                let number = match stored_number(self.stored.as_deref(), name, 0) {
                    0 => self.stored.as_deref().and_then(|m| {
                        let names = self.names.iter().map(|n| (n.as_str(), n.as_str()));
                        unmapped_among(m, &names.collect::<Vec<_>>(), name)
                    }),
                    n => Some(n),
                };
                (name.to_string(), number.unwrap_or(id))
            })
            .collect()
    }

    pub(crate) fn set_map(
        &mut self,
        stored: Option<Vec<(String, u32)>>,
        described: impl FnOnce() -> Result<Vec<(String, u32)>, QueryError>,
    ) -> Result<(), QueryError> {
        self.stored = stored;
        if self.required.is_empty() && !self.text_changed {
            return Ok(());
        }
        let mut map = match &self.stored {
            Some(m) => m.clone(),
            None => described()?,
        };
        for name in &self.required {
            if map.iter().any(|(n, _)| crate::names::same(n, name)) {
                continue;
            }
            let id = map
                .iter()
                .map(|(_, id)| *id)
                .max()
                .map_or(2, |m| m.max(1) + 1);
            map.push((name.clone(), id));
            self.bsl_changes += 1;
        }
        self.stored = Some(map);
        Ok(())
    }

    pub(crate) fn used_fields(&self) -> Vec<(String, u32)> {
        match &self.stored {
            Some(m) => {
                let max = m.iter().map(|(_, id)| *id).max().unwrap_or(0);
                let mut out = m.clone();
                for (name, id) in self.ids() {
                    if id > max && !m.iter().any(|(n, _)| same_word(n, &name)) {
                        out.push((name, id));
                    }
                }
                out
            }
            None => self.ids(),
        }
    }
}

pub(crate) struct SettingsFilter {
    pub(crate) column: String,
    pub(crate) comparison: String,
    pub(crate) user_setting_id: String,
}

pub(crate) struct CodeOrder {
    pub(crate) items: Vec<CodeOrderItem>,
    pub(crate) user_setting_id: String,
    pub(crate) folders_first: bool,
}

pub(crate) struct CodeOrderItem {
    pub(crate) field: String,
    pub(crate) desc: bool,
    pub(crate) used: bool,
    pub(crate) view_mode: String,
}

fn code_order_of(
    ex: &mut bsl_vm::Execution,
    list: &bsl_vm::Value,
    own: &dyn Fn(&str) -> bool,
) -> Result<Option<CodeOrder>, QueryError> {
    use bsl_vm::{Arg, Value};
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let order = ex.get_member(list, "Порядок").map_err(code)?;
    let items = ex.get_member(&order, "Элементы").map_err(code)?;
    let n = match ex
        .call_method(&items, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    if n == 0 {
        return Ok(None);
    }
    let enum_name = |v: &Value| {
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
            .map(bsl_stdlib::enums::EnumValue::name_en)
            .unwrap_or("")
            .to_string()
    };
    let catalog = platform_catalog::catalog();
    let item_type = catalog
        .find_type("DataCompositionOrderItem")
        .or_else(|| catalog.find_type(&bsl_prim::fold_name("DataCompositionOrderItem")));
    let mut out = Vec::new();
    for i in 0..n {
        let it = ex
            .call_method(
                &items,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        if !item_type.is_some_and(|t| it.type_id() == bsl_vm::TypeId::of_catalog(t)) {
            return Err(unobserved(
                "an item of the order the code set to a dynamic list that is not a field",
            ));
        }
        let mut get = |m: &str| ex.get_member(&it, m).map_err(code);
        let used = matches!(get("Использование")?, Value::Bool(true));
        let mode = enum_name(&get("РежимОтображения")?);
        let user_id = match get("ИдентификаторПользовательскойНастройки")
        {
            Ok(Value::String(t)) => t.to_string_lossy(),
            _ => String::new(),
        };
        let observed = match mode.as_str() {
            "Inaccessible" => true,
            "QuickAccess" => used,
            _ => false,
        };
        if !observed || !user_id.is_empty() {
            return Err(unobserved(format!(
                "an item of the order the code set to a dynamic list: used {used}, view mode {mode}, user setting \
                 {user_id}"
            )));
        }
        let field = dcs_objects::field_path(&get("Поле")?).ok_or_else(|| {
            unobserved("an item of the order the code set to a dynamic list without a field")
        })?;
        if !own(&field) {
            return Err(unobserved(format!(
                "the order the code set to a dynamic list by {field}, not a field of its main table selected under its \
                 name"
            )));
        }
        let desc = match enum_name(&get("ТипУпорядочивания")?).as_str() {
            "Asc" => false,
            "Desc" => true,
            other => {
                return Err(unobserved(format!(
                    "the order type {other} of the order the code set to a dynamic list"
                )));
            }
        };
        out.push(CodeOrderItem {
            field,
            desc,
            used,
            view_mode: mode,
        });
    }
    let user_setting_id = match ex
        .get_member(&order, "ИдентификаторПользовательскойНастройки")
        .or_else(|_| ex.get_member(&order, "UserSettingID"))
        .map_err(code)?
    {
        Value::String(t) => t.to_string_lossy(),
        _ => String::new(),
    };
    Ok(Some(CodeOrder {
        items: out,
        user_setting_id,
        folders_first: false,
    }))
}

pub(crate) fn enum_ref_xml(
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<Option<(String, String)>, QueryError> {
    let mut xml = String::new();
    if write_param_value_xml(&mut xml, ex, v).is_err() {
        return Ok(None);
    }
    let Some(rest) = xml.strip_prefix("<dcscor:value xsi:type=\"cfg:EnumRef.") else {
        return Ok(None);
    };
    let Some((name, tail)) = rest.split_once("\">") else {
        return Ok(None);
    };
    let text = tail.strip_suffix("</dcscor:value>").unwrap_or(tail);
    Ok(Some((format!("cfg:EnumRef.{name}"), text.to_string())))
}

fn color_text(ex: &mut bsl_vm::Execution, v: &bsl_vm::Value) -> Option<String> {
    if let Some(name) = super::created::style_color_name(ex, v) {
        return Some(format!("style:{name}"));
    }
    match bsl_stdlib::api::ui_wire_parts(v) {
        Some(("Color", _, Some(bsl_stdlib::api::WirePart::Plain(t)))) if t.starts_with('#') => {
            Some(t)
        }
        _ => None,
    }
}

pub(crate) fn appearance_not_applied(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
    list: &bsl_vm::Value,
) -> bool {
    let items = ex
        .get_member(list, "УсловноеОформление")
        .ok()
        .and_then(|ca| collection_items(ex, &ca).ok());
    items.is_some_and(|i| !i.is_empty() && i.len() != attr.appearance.len())
}

fn code_appearance_of(
    ex: &mut bsl_vm::Execution,
    list: &bsl_vm::Value,
) -> Result<Vec<CellAppearance>, QueryError> {
    use bsl_vm::Value;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let enum_name = |v: &Value| {
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
            .map(bsl_stdlib::enums::EnumValue::name_en)
            .unwrap_or("")
            .to_string()
    };
    let text = |v: &Value| match v {
        Value::String(s) => Some(s.to_string_lossy()),
        _ => None,
    };
    let refuse = |what: &str| {
        unobserved(format!(
            "the conditional appearance the code set to a dynamic list with a query of its own: {what}"
        ))
    };
    let ca = ex.get_member(list, "УсловноеОформление").map_err(code)?;
    let mut out = Vec::new();
    for item in collection_items(ex, &ca)? {
        if !matches!(
            ex.get_member(&item, "Использование").map_err(code)?,
            Value::Bool(true)
        ) {
            return Err(refuse("an item not used"));
        }
        if enum_name(&ex.get_member(&item, "РежимОтображения").map_err(code)?) != "QuickAccess"
        {
            return Err(refuse("an item of another view mode"));
        }
        for m in ["Представление", "ИдентификаторПользовательскойНастройки"]
        {
            if text(&ex.get_member(&item, m).map_err(code)?).is_none_or(|t| !t.is_empty()) {
                return Err(refuse(&format!("an item with {m}")));
            }
        }
        let mut fields = Vec::new();
        let selection = ex.get_member(&item, "Поля").map_err(code)?;
        for f in collection_items(ex, &selection)? {
            if !matches!(
                ex.get_member(&f, "Использование").map_err(code)?,
                Value::Bool(true)
            ) {
                return Err(refuse("a field of an item not used"));
            }
            let path = dcs_objects::field_path(&ex.get_member(&f, "Поле").map_err(code)?)
                .ok_or_else(|| refuse("a field of an item that is not a field"))?;
            fields.push(path);
        }
        let filter = ex.get_member(&item, "Отбор").map_err(code)?;
        let conditions = collection_items(ex, &filter)?;
        let [cond] = conditions.as_slice() else {
            return Err(refuse("an item without one comparison in its filter"));
        };
        let comparison = platform_catalog::catalog()
            .find_type("DataCompositionFilterItem")
            .or_else(|| {
                platform_catalog::catalog()
                    .find_type(&bsl_prim::fold_name("DataCompositionFilterItem"))
            });
        if !comparison.is_some_and(|t| cond.type_id() == bsl_vm::TypeId::of_catalog(t)) {
            return Err(refuse("a group in the filter of an item"));
        }
        let mut get = |m: &str| ex.get_member(cond, m).map_err(code);
        if !matches!(get("Использование")?, Value::Bool(true)) {
            return Err(refuse("a comparison not used"));
        }
        let what = enum_name(&get("ВидСравнения")?);
        if what != "Equal" && what != "InList" {
            return Err(refuse("a comparison other than Равно or ВСписке"));
        }
        if enum_name(&get("РежимОтображения")?) != "QuickAccess"
            || enum_name(&get("Применение")?) != "Items"
        {
            return Err(refuse("a comparison of another view mode or application"));
        }
        for m in ["Представление", "ИдентификаторПользовательскойНастройки"]
        {
            if text(&get(m)?).is_none_or(|t| !t.is_empty()) {
                return Err(refuse(&format!("a comparison with {m}")));
            }
        }
        let left = dcs_objects::field_path(&get("ЛевоеЗначение")?)
            .ok_or_else(|| refuse("a comparison whose left value is not a field"))?;
        let value = get("ПравоеЗначение")?;
        let right = match (what.as_str(), &value) {
            ("Equal", Value::Bool(b)) => AppearanceRight::Bool(*b),
            ("Equal", Value::String(s)) => AppearanceRight::Text(s.to_string_lossy()),
            ("Equal", Value::Object(_)) => match enum_ref_xml(ex, &value)? {
                Some((t, x)) => AppearanceRight::Xml(t, x),
                None => return Err(refuse("a comparison with a value of another type")),
            },
            ("InList", _) => {
                let Some(items) = array_items(ex, &value)? else {
                    return Err(refuse("ВСписке of a value that is not an array"));
                };
                let mut list = Vec::new();
                for v in &items {
                    let Some(x) = enum_ref_xml(ex, v)? else {
                        return Err(refuse("ВСписке of values that are not of an enumeration"));
                    };
                    list.push(x);
                }
                AppearanceRight::List(list)
            }
            _ => {
                return Err(refuse(
                    "a comparison with a value neither Boolean nor string",
                ));
            }
        };
        let mut hidden = false;
        let mut color = String::new();
        let appearance = ex.get_member(&item, "Оформление").map_err(code)?;
        for p in collection_items(ex, &appearance)? {
            if !matches!(
                ex.get_member(&p, "Использование").map_err(code)?,
                Value::Bool(true)
            ) {
                continue;
            }
            let param = ex.get_member(&p, "Параметр").map_err(code)?;
            let name = ex.present(&param).map_err(code)?.to_string_lossy();
            let value = ex.get_member(&p, "Значение").map_err(code)?;
            match (name.as_str(), &value) {
                ("Видимость", Value::Bool(false)) if !hidden => hidden = true,
                ("ЦветТекста", Value::Object(_)) if color.is_empty() => {
                    color = color_text(ex, &value)
                        .ok_or_else(|| refuse("a color of the text of another kind"))?;
                }
                _ => return Err(refuse(&format!("the parameter {name} of an appearance"))),
            }
        }
        if !hidden && color.is_empty() {
            return Err(refuse("an item without `Видимость` `Ложь` or `ЦветТекста`"));
        }
        out.push(CellAppearance {
            fields,
            left,
            right,
            color,
            hidden,
        });
    }
    Ok(out)
}

pub(crate) fn design_filter_items(attr: &ListAttr) -> usize {
    let Some(f) = attr.list_settings.iter().find(|s| s.name == "filter") else {
        return 0;
    };
    let text = format!(
        "<r xmlns:dcsset=\"s\" xmlns:dcscor=\"c\" xmlns:xsi=\"x\" xmlns:v8=\"v\" xmlns:xs=\"t\" xmlns:cfg=\"g\" \
xmlns:ent=\"e\" xmlns:v8ui=\"u\">{}</r>",
        f.xml
    );
    xml_tree::parse(&text).map_or(0, |d| {
        d.root_element()
            .first_element_child()
            .into_iter()
            .flat_map(|n| n.children())
            .filter(|c| c.is_element() && c.tag_name().name() == "item")
            .count()
    })
}

fn open_filter_xml(open_filter: &[(String, String, String)]) -> String {
    let mut out = String::from("<dcsset:filter>");
    for (i, (field, ty, val)) in open_filter.iter().enumerate() {
        out.push_str(&format!(
            "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"{}\">\
<dcsset:left xsi:type=\"dcscor:Field\">",
            i + 1
        ));
        escape(field, &mut out);
        out.push_str(
            "</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type=\"",
        );
        escape(ty, &mut out);
        out.push_str("\">");
        escape(val, &mut out);
        out.push_str("</dcsset:right></dcsset:item>");
    }
    out.push_str("</dcsset:filter>");
    out
}

fn apply_code_filter(
    settings: &mut String,
    f: &super::query::CodeFilter,
    loaded: bool,
) -> Result<(), QueryError> {
    let refused = || unobserved("the filter the code put into the settings of a dynamic list");
    let Some(f) = &f.changed else {
        return Ok(());
    };
    const ITEM_END: &str = "</dcsset:item>";
    let end = settings.find("</dcsset:settings>").ok_or_else(refused)?;
    if let Some(from) = settings[..end].find("<dcsset:filter>") {
        let from = from + "<dcsset:filter>".len();
        let to = from
            + settings[from..end]
                .find("</dcsset:filter>")
                .ok_or_else(refused)?;
        let to = settings[from..to]
            .rfind(ITEM_END)
            .map_or(from, |i| from + i + ITEM_END.len());
        settings.replace_range(from..to, &f.settings);
    } else if !f.settings.is_empty() {
        let at = settings.find("<dcsset:settings").ok_or_else(refused)?;
        let at = at + settings[at..].find('>').ok_or_else(refused)? + 1;
        settings.insert_str(
            at,
            &format!("<dcsset:filter>{}</dcsset:filter>", f.settings),
        );
    }
    if loaded || (f.own.is_empty() && f.whole.is_none()) {
        return Ok(());
    }
    let at = settings.find("<dcsset:userSettings").ok_or_else(refused)?;
    let begin = at + settings[at..].find('>').ok_or_else(refused)? + 1;
    if settings[..begin].ends_with("/>") {
        settings.replace_range(
            begin - 2..begin,
            &format!(">{}</dcsset:userSettings>", f.own),
        );
        return Ok(());
    }
    let end = begin
        + settings[begin..]
            .find("</dcsset:userSettings>")
            .ok_or_else(refused)?;
    let part = |kind: &str| {
        settings[begin..end]
            .find(&format!("<dcsset:item xsi:type=\"dcsset:{kind}\""))
            .map(|i| begin + i)
    };
    let after = ["Order", "ConditionalAppearance", "SettingStructure"]
        .iter()
        .filter_map(|k| part(k))
        .min()
        .unwrap_or(end);
    let whole = part("Filter").filter(|w| *w < after);
    let mut items = f.own.clone();
    if let (Some(w), Some(own)) = (whole, &f.whole) {
        let id = w + settings[w..after]
            .rfind("<dcsset:userSettingID>")
            .ok_or_else(refused)?;
        items.push_str("<dcsset:item xsi:type=\"dcsset:Filter\">");
        items.push_str(own);
        items.push_str(&settings[id..after]);
    }
    settings.replace_range(begin..after, &items);
    Ok(())
}

fn apply_code_order(
    settings: &mut String,
    attr: &ListAttr,
    o: &CodeOrder,
) -> Result<(), QueryError> {
    if attr
        .list_settings
        .iter()
        .any(|s| s.name == "order" && s.has_items)
    {
        return Err(unobserved(
            "the order the code set to a dynamic list whose description has an order",
        ));
    }
    let end = settings
        .find("</dcsset:settings>")
        .unwrap_or(settings.len());
    let at = settings[..end].find("<dcsset:order>").ok_or_else(|| {
        unobserved("the order the code set to a dynamic list whose description has no order part")
    })?;
    let mut items = String::new();
    let mut copies = String::new();
    for (k, it) in o.items.iter().enumerate() {
        let head = format!(
            "<dcsset:item xsi:type=\"dcsset:OrderItemField\" iID=\"{}\">",
            k + 1
        );
        items.push_str(&head);
        if !it.used {
            items.push_str("<dcsset:use>false</dcsset:use>");
        }
        let mut body = String::new();
        leaf(&mut body, "dcsset:field", &[], &it.field);
        leaf(
            &mut body,
            "dcsset:orderType",
            &[],
            if it.desc { "Desc" } else { "Asc" },
        );
        items.push_str(&body);
        if it.view_mode != "QuickAccess" {
            leaf(&mut items, "dcsset:viewMode", &[], &it.view_mode);
        }
        items.push_str("</dcsset:item>");
        if it.view_mode != "Inaccessible" {
            copies.push_str(&head);
            copies.push_str(&body);
            copies.push_str("</dcsset:item>");
        }
    }
    settings.insert_str(at + "<dcsset:order>".len(), &items);
    let user_open = "<dcsset:item xsi:type=\"dcsset:Order\">";
    if !copies.is_empty()
        && let Some(a) = settings.find(user_open)
    {
        settings.insert_str(a + user_open.len(), &copies);
    }
    if !o.user_setting_id.is_empty() {
        let close = "</dcsset:order>";
        let end = settings
            .find("</dcsset:settings>")
            .unwrap_or(settings.len());
        let order_end = settings[..end].find(close).ok_or_else(|| {
            unobserved("the order part of the settings of a dynamic list is not closed")
        })?;
        let tag = "<dcsset:userSettingID>";
        let Some(u) = settings[..order_end].rfind(tag) else {
            return Err(unobserved(
                "the order the code named of a dynamic list whose order has no user setting id",
            ));
        };
        let old_end = order_end;
        let mut id = String::new();
        escape(&o.user_setting_id, &mut id);
        settings.replace_range(
            u + tag.len()..old_end - "</dcsset:userSettingID>".len(),
            &id,
        );
        let user_open = "<dcsset:item xsi:type=\"dcsset:Order\">";
        if let Some(a) = settings.find(user_open) {
            let from = a + user_open.len();
            if let Some(b) = settings[from..].find(tag) {
                let v = from + b + tag.len();
                if let Some(c) = settings[v..].find("</dcsset:userSettingID>") {
                    settings.replace_range(v..v + c, &id);
                }
            }
        }
    }
    Ok(())
}

fn write_code_comparison(out: &mut String, a: &CellAppearance) {
    out.push_str(
        "<dcsset:filter><dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"1\"><dcsset:left xsi:type=\"dcscor:Field\">",
    );
    escape(&a.left, out);
    let what = if matches!(a.right, AppearanceRight::List(_)) {
        "InList"
    } else {
        "Equal"
    };
    out.push_str(&format!(
        "</dcsset:left><dcsset:comparisonType>{what}</dcsset:comparisonType>"
    ));
    match &a.right {
        AppearanceRight::Any => {}
        AppearanceRight::Xml(t, x) => {
            out.push_str(&format!("<dcsset:right xsi:type=\"{t}\">"));
            escape(x, out);
            out.push_str("</dcsset:right>");
        }
        AppearanceRight::List(list) => {
            out.push_str("<dcsset:right xsi:type=\"v8:Array\">");
            for (t, x) in list {
                out.push_str(&format!("<v8:Value xsi:type=\"{t}\">"));
                escape(x, out);
                out.push_str("</v8:Value>");
            }
            out.push_str("</dcsset:right>");
        }
        AppearanceRight::Bool(b) => out.push_str(&format!(
            "<dcsset:right xsi:type=\"xs:boolean\">{b}</dcsset:right>"
        )),
        AppearanceRight::Text(s) if s.is_empty() => {
            out.push_str("<dcsset:right xsi:type=\"xs:string\"/>");
        }
        AppearanceRight::Text(s) => {
            out.push_str("<dcsset:right xsi:type=\"xs:string\">");
            escape(s, out);
            out.push_str("</dcsset:right>");
        }
        AppearanceRight::DesignTime(s) => {
            out.push_str("<dcsset:right xsi:type=\"dcscor:DesignTimeValue\">");
            escape(s, out);
            out.push_str("</dcsset:right>");
        }
    }
    out.push_str("</dcsset:item></dcsset:filter>");
}

fn write_code_appearance(out: &mut String, items: &[CellAppearance]) {
    if items.is_empty() {
        return;
    }
    out.push_str("<dcsset:conditionalAppearance>");
    for (k, a) in items.iter().enumerate() {
        out.push_str(&format!("<dcsset:item iID=\"{}\">", k + 1));
        if a.fields.is_empty() {
            out.push_str("<dcsset:selection/>");
        } else {
            out.push_str("<dcsset:selection>");
            for (j, f) in a.fields.iter().enumerate() {
                out.push_str(&format!("<dcsset:item iID=\"{}\"><dcsset:field>", j + 1));
                escape(f, out);
                out.push_str("</dcsset:field></dcsset:item>");
            }
            out.push_str("</dcsset:selection>");
        }
        if a.right == AppearanceRight::Any {
            out.push_str("<dcsset:filter/>");
        } else {
            write_code_comparison(out, a);
        }
        out.push_str("<dcsset:appearance>");
        if !a.color.is_empty() {
            out.push_str(
                "<dcscor:item xsi:type=\"dcsset:SettingsParameterValue\"><dcscor:parameter>ЦветТекста</dcscor:parameter>\
<dcscor:value xsi:type=\"v8ui:Color\">",
            );
            escape(&a.color, out);
            out.push_str("</dcscor:value></dcscor:item>");
        }
        if a.hidden {
            out.push_str(
                "<dcscor:item xsi:type=\"dcsset:SettingsParameterValue\"><dcscor:parameter>Видимость</dcscor:parameter>\
<dcscor:value xsi:type=\"xs:boolean\">false</dcscor:value></dcscor:item>",
            );
        }
        out.push_str("</dcsset:appearance></dcsset:item>");
    }
    out.push_str("</dcsset:conditionalAppearance>");
}

fn collection_items(
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<Vec<bsl_vm::Value>, QueryError> {
    use bsl_vm::{Arg, Value};
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let items = ex.get_member(v, "Элементы").map_err(code)?;
    let n = match ex
        .call_method(&items, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    (0..n)
        .map(|i| {
            ex.call_method(
                &items,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)
        })
        .collect()
}

pub(crate) struct UnusedFilterItem {
    pub(crate) left: Option<String>,
    pub(crate) comparison: String,
    pub(crate) right: Option<(&'static str, String)>,
    pub(crate) presentation: String,
    pub(crate) view_mode: String,
    pub(crate) user_setting_id: String,
}

fn unused_filter_items(
    ex: &mut bsl_vm::Execution,
    filter: &bsl_vm::Value,
) -> Result<Option<Vec<UnusedFilterItem>>, QueryError> {
    use bsl_vm::{Arg, Value};
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let items = ex.get_member(filter, "Элементы").map_err(code)?;
    let n = match ex
        .call_method(&items, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let enum_name = |v: &Value| {
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
            .map(bsl_stdlib::enums::EnumValue::name_en)
            .unwrap_or("")
            .to_string()
    };
    let catalog = platform_catalog::catalog();
    let comparison_type = catalog
        .find_type("DataCompositionFilterItem")
        .or_else(|| catalog.find_type(&bsl_prim::fold_name("DataCompositionFilterItem")));
    let mut out = Vec::new();
    for i in 0..n {
        let it = ex
            .call_method(
                &items,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        if !comparison_type.is_some_and(|t| it.type_id() == bsl_vm::TypeId::of_catalog(t)) {
            return Ok(None);
        }
        let mut get = |m: &str| ex.get_member(&it, m).map_err(code);
        if !matches!(get("Использование")?, Value::Bool(false)) {
            return Ok(None);
        }
        let view_mode = enum_name(&get("РежимОтображения")?);
        if !matches!(view_mode.as_str(), "Normal" | "Inaccessible") {
            return Err(unobserved(format!(
                "an unused filter item of a dynamic list in the view mode {view_mode}"
            )));
        }
        let presentation = match get("Представление")? {
            Value::String(t) => t.to_string_lossy(),
            _ => {
                return Err(unobserved(
                    "an unused filter item of a dynamic list with a presentation that is not a string",
                ));
            }
        };
        let application = enum_name(&get("Применение")?);
        if application != "Items" {
            return Err(unobserved(
                "an unused filter item of a dynamic list with an application",
            ));
        }
        let left = match get("ЛевоеЗначение")? {
            Value::Undefined => None,
            v => Some(dcs_objects::field_path(&v).ok_or_else(|| {
                unobserved(
                    "the left value of an unused filter item of a dynamic list that is not a field",
                )
            })?),
        };
        let raw_right = get("ПравоеЗначение")?;
        let comparison = enum_name(&get("ВидСравнения")?);
        let user_setting_id = match get("ИдентификаторПользовательскойНастройки")?
        {
            Value::String(t) => t.to_string_lossy(),
            _ => String::new(),
        };
        let right = match raw_right {
            Value::Undefined => None,
            Value::Bool(b) => Some(("xs:boolean", if b { "true" } else { "false" }.to_string())),
            Value::String(t) => Some(("xs:string", t.to_string_lossy())),
            v @ Value::Date(_) => match ex.call_global("XMLСтрока", &mut [Arg::Val(v)]) {
                Ok(Value::String(t)) => Some(("xs:dateTime", t.to_string_lossy())),
                _ => {
                    return Err(unobserved(
                        "the right value of an unused filter item of a dynamic list of another type",
                    ));
                }
            },
            _ => {
                return Err(unobserved(
                    "the right value of an unused filter item of a dynamic list of another type",
                ));
            }
        };
        out.push(UnusedFilterItem {
            left,
            comparison,
            right,
            presentation,
            view_mode,
            user_setting_id,
        });
    }
    Ok((!out.is_empty()).then_some(out))
}

fn write_unused_filter_items(out: &mut String, items: &[UnusedFilterItem]) {
    for (k, f) in items.iter().enumerate() {
        out.push_str(&format!(
            "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"{}\"><dcsset:use>false</dcsset:use>",
            k + 1
        ));
        if let Some(l) = &f.left {
            out.push_str("<dcsset:left xsi:type=\"dcscor:Field\">");
            escape(l, out);
            out.push_str("</dcsset:left>");
        }
        leaf(out, "dcsset:comparisonType", &[], &f.comparison);
        if let Some((t, v)) = &f.right {
            out.push_str(&format!("<dcsset:right xsi:type=\"{t}\">"));
            escape(v, out);
            out.push_str("</dcsset:right>");
        }
        if !f.presentation.is_empty() {
            out.push_str("<dcsset:presentation xsi:type=\"xs:string\">");
            escape(&f.presentation, out);
            out.push_str("</dcsset:presentation>");
        }
        leaf(out, "dcsset:viewMode", &[], &f.view_mode);
        if !f.user_setting_id.is_empty() {
            leaf(out, "dcsset:userSettingID", &[], &f.user_setting_id);
        }
        out.push_str("</dcsset:item>");
    }
}

fn write_unused_user_items(out: &mut String, items: &[UnusedFilterItem]) {
    for f in items.iter().filter(|f| !f.user_setting_id.is_empty()) {
        out.push_str(
            "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\"><dcsset:use>false</dcsset:use>",
        );
        leaf(out, "dcsset:comparisonType", &[], &f.comparison);
        if let Some((t, v)) = &f.right {
            out.push_str(&format!("<dcsset:right xsi:type=\"{t}\">"));
            escape(v, out);
            out.push_str("</dcsset:right>");
        }
        leaf(out, "dcsset:userSettingID", &[], &f.user_setting_id);
        out.push_str("</dcsset:item>");
    }
}

pub(crate) struct ListFilter {
    pub(crate) path: String,
    pub(crate) field: String,
    pub(crate) comparison: String,
    pub(crate) param: String,
    pub(crate) right_xml: String,
    pub(crate) view_mode: String,
    pub(crate) pos: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct FilterGroup {
    pub(crate) pos: usize,
    pub(crate) body: String,
}

const FILTER_PARAM: &str = "ЗначениеОтбораСписка";

pub(crate) const MANUAL_SERVICE: [(&str, &str); 4] = [
    ("Ref", "Ссылка"),
    ("DeletionMark", "ПометкаУдаления"),
    ("Parent", "Родитель"),
    ("IsFolder", "ЭтоГруппа"),
];

pub(super) fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if !(ch.is_alphanumeric() || ch == '_' || ch.is_whitespace()) {
            out.push(ch.to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub(super) fn same_word(a: &str, b: &str) -> bool {
    bsl_prim::fold_name(a) == bsl_prim::fold_name(b)
}

pub(super) fn is_ident(tok: &str) -> bool {
    !tok.is_empty()
        && tok
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
}

pub(super) fn strip_query_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_str = false;
    while let Some(ch) = chars.next() {
        if in_str {
            out.push(ch);
            if ch == '"' {
                if chars.peek() == Some(&'"')
                    && let Some(next_q) = chars.next()
                {
                    out.push(next_q);
                } else {
                    in_str = false;
                }
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'/') {
            for c in chars.by_ref() {
                if c == '\n' {
                    out.push('\n');
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn split_batch(text: &str) -> Result<(String, String), QueryError> {
    let clean = strip_query_comments(text);
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    for ch in clean.chars() {
        if ch == '"' {
            in_str = !in_str;
        }
        if ch == ';' && !in_str {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    parts.push(cur);
    let parts: Vec<String> = parts.into_iter().filter(|p| !p.trim().is_empty()).collect();
    if parts.len() <= 1 {
        return Ok((String::new(), text.to_string()));
    }
    let into = |p: &str| {
        let mut depth = 0usize;
        words(p).iter().any(|w| {
            match w.as_str() {
                "(" => depth += 1,
                ")" => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0 && (same_word(w, "ПОМЕСТИТЬ") || same_word(w, "INTO"))
        })
    };
    let first = |p: &str| words(p).into_iter().next().unwrap_or_default();
    let is_select = |p: &str| same_word(&first(p), "ВЫБРАТЬ") || same_word(&first(p), "SELECT");
    let Some(main) = parts.iter().rposition(|p| is_select(p) && !into(p)) else {
        return Err(unobserved(
            "a dynamic list whose batch of queries has no query without ПОМЕСТИТЬ",
        ));
    };
    if main + 1 != parts.len() {
        return Err(unobserved(
            "a dynamic list whose batch of queries has a statement after its main query",
        ));
    }
    let mut prelude = String::new();
    for p in parts.iter().take(main) {
        prelude.push_str(p.trim());
        prelude.push_str(
            "
;
",
        );
    }
    Ok((prelude, parts[main].trim().to_string()))
}

pub(crate) fn main_query(text: &str) -> String {
    split_batch(text).map_or_else(|_| text.to_string(), |(_, main)| main)
}

fn top_level_where(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut prev_word = false;
    for (i, ch) in text.char_indices() {
        if in_str {
            if ch == '"' {
                in_str = false;
            }
            prev_word = false;
            continue;
        }
        match ch {
            '"' => in_str = true,
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        let word = ch.is_alphanumeric() || ch == '_';
        if depth == 0 && word && !prev_word && text[i..].starts_with("ГДЕ") {
            let end = i + "ГДЕ".len();
            if !text[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                return Some(i);
            }
        }
        prev_word = word;
    }
    None
}

fn before_optional_where(text: &str) -> (&str, &str) {
    let mut depth = 0usize;
    let mut in_str = false;
    for (i, ch) in text.char_indices() {
        match ch {
            '"' => in_str = !in_str,
            _ if in_str => {}
            '{' if depth == 0 => {
                let inner = text[i + 1..].trim_start();
                let word = inner
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .map_or(inner, |e| &inner[..e]);
                if same_word(word, "ГДЕ") || same_word(word, "WHERE") {
                    return text.split_at(i);
                }
                depth += 1;
            }
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    (text, "")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SelectModifiers {
    allowed: bool,
    distinct: bool,
    top: Option<u64>,
    consumed_tokens: usize,
}

impl SelectModifiers {
    fn outer_prefix(self) -> String {
        let mut out = String::from("ВЫБРАТЬ");
        if self.allowed {
            out.push_str(" РАЗРЕШЕННЫЕ");
        }
        if self.distinct {
            out.push_str(" РАЗЛИЧНЫЕ");
        }
        if let Some(n) = self.top {
            out.push_str(&format!(" ПЕРВЫЕ {n}"));
        }
        out
    }

    fn inner_prefix(self) -> String {
        let mut out = String::from("ВЫБРАТЬ");
        if self.distinct {
            out.push_str(" РАЗЛИЧНЫЕ");
        }
        if let Some(n) = self.top {
            out.push_str(&format!(" ПЕРВЫЕ {n}"));
        }
        out
    }
}

fn split_select_header(text: &str) -> Option<(SelectModifiers, &str)> {
    fn take_word(src: &str) -> (&str, &str) {
        let end = src
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
            .map_or(src.len(), |(i, _)| i);
        (&src[..end], &src[end..])
    }
    let s = text.trim_start();
    let (w, mut rest) = take_word(s);
    if !(same_word(w, "ВЫБРАТЬ") || same_word(w, "SELECT")) {
        return None;
    }
    let mut mods = SelectModifiers {
        consumed_tokens: 1,
        ..Default::default()
    };
    loop {
        let trimmed = rest.trim_start();
        let (kw, after_kw) = take_word(trimmed);
        if same_word(kw, "РАЗРЕШЕННЫЕ") || same_word(kw, "ALLOWED") {
            mods.allowed = true;
            mods.consumed_tokens += 1;
            rest = after_kw;
        } else if same_word(kw, "РАЗЛИЧНЫЕ") || same_word(kw, "DISTINCT") {
            mods.distinct = true;
            mods.consumed_tokens += 1;
            rest = after_kw;
        } else if same_word(kw, "ПЕРВЫЕ") || same_word(kw, "TOP") {
            let after_top_ws = after_kw.trim_start();
            let (num, after_num) = take_word(after_top_ws);
            if !num.is_empty()
                && num.chars().all(|c| c.is_ascii_digit())
                && let Ok(n) = num.parse::<u64>()
            {
                mods.top = Some(n);
                mods.consumed_tokens += 2;
                rest = after_num;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    Some((mods, rest))
}

fn select_items(select: &[String]) -> Vec<&[String]> {
    let mut body = match select.first() {
        Some(w) if same_word(w, "ВЫБРАТЬ") || same_word(w, "SELECT") => &select[1..],
        _ => select,
    };
    loop {
        match body.first() {
            Some(w)
                if same_word(w, "РАЗРЕШЕННЫЕ")
                    || same_word(w, "ALLOWED")
                    || same_word(w, "РАЗЛИЧНЫЕ")
                    || same_word(w, "DISTINCT") =>
            {
                body = &body[1..];
            }
            Some(w)
                if (same_word(w, "ПЕРВЫЕ") || same_word(w, "TOP"))
                    && body.get(1).is_some_and(|n| {
                        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
                    }) =>
            {
                body = &body[2..];
            }
            _ => break,
        }
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (i, t) in body.iter().enumerate() {
        match t.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                out.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < body.len() {
        out.push(&body[start..]);
    }
    out
}

fn item_field_and_alias<'a>(item: &'a [String], alias: Option<&str>) -> Option<(&'a str, &'a str)> {
    let rest = match alias {
        Some(a) => {
            if item.len() >= 3 && same_word(&item[0], a) && item[1] == "." {
                &item[2..]
            } else {
                return None;
            }
        }
        None => item,
    };
    match rest {
        [field] if is_ident(field) => Some((field.as_str(), field.as_str())),
        [field, kw, col]
            if is_ident(field)
                && (same_word(kw, "КАК") || same_word(kw, "AS"))
                && is_ident(col) =>
        {
            Some((field.as_str(), col.as_str()))
        }
        [field, col]
            if is_ident(field)
                && is_ident(col)
                && !same_word(col, "КАК")
                && !same_word(col, "AS") =>
        {
            Some((field.as_str(), col.as_str()))
        }
        _ => None,
    }
}

pub(crate) fn owner_field_aliases(
    cfg: &Configuration,
    attr: &ListAttr,
    o: &MdObject,
) -> Vec<String> {
    let auto_alias = super::session::compat_code(cfg) >= 80318;
    if !attr.manual_query && !attr.table_own {
        return if auto_alias {
            vec!["Владелец".to_string()]
        } else {
            Vec::new()
        };
    }
    let Some(query) = attr.query_text.as_deref() else {
        return Vec::new();
    };
    let tokens = words(query);
    let alias = catalog_table(&tokens, "Справочник", &o.name)
        .or_else(|| catalog_table(&tokens, "Catalog", &o.name));
    let Some(alias) = alias else {
        return Vec::new();
    };
    let select = selection(&tokens);
    let mut out = Vec::new();
    for item in select_items(select) {
        let rest = match alias.as_deref() {
            Some(a) if item.len() >= 3 && same_word(&item[0], a) && item[1] == "." => &item[2..],
            Some(_) => continue,
            None => item,
        };
        let is_owner = |f: &str| same_word(f, "Владелец") || same_word(f, "Owner");
        match rest {
            [field] if is_owner(field) => {
                if auto_alias {
                    out.push("Владелец".to_string());
                }
            }
            [field, kw, col]
                if is_owner(field)
                    && (same_word(kw, "КАК") || same_word(kw, "AS"))
                    && is_ident(col) =>
            {
                out.push(col.clone());
            }
            [field, col]
                if is_owner(field)
                    && is_ident(col)
                    && !same_word(col, "КАК")
                    && !same_word(col, "AS") =>
            {
                out.push(col.clone());
            }
            _ => {}
        }
    }
    out
}

fn column_of(tokens: &[String], alias: Option<&str>, field: &str) -> Option<String> {
    for item in select_items(tokens) {
        if let Some((f, col)) = item_field_and_alias(item, alias)
            && same_word(f, field)
        {
            return Some(col.to_string());
        }
    }
    None
}

fn explicit_alias_of(tokens: &[String], alias: Option<&str>, field: &str) -> Option<bool> {
    select_items(tokens).into_iter().find_map(|item| {
        let (f, _) = item_field_and_alias(item, alias)?;
        same_word(f, field).then(|| {
            let rest = if alias.is_some() { &item[2..] } else { item };
            rest.len() > 1
        })
    })
}

const STANDARD_FIELDS: [&str; 20] = [
    "Ссылка",
    "Ref",
    "Код",
    "Code",
    "Наименование",
    "Description",
    "Родитель",
    "Parent",
    "Владелец",
    "Owner",
    "ЭтоГруппа",
    "IsFolder",
    "ПометкаУдаления",
    "DeletionMark",
    "Предопределенный",
    "Predefined",
    "ВерсияДанных",
    "DataVersion",
    "ТипЗначения",
    "ValueType",
];

fn explicit_aliases(tokens: &[String], alias: Option<&str>) -> Option<bool> {
    let mut with = false;
    let mut without = false;
    let mut plain_attribute = false;
    for item in select_items(tokens) {
        if let Some((field, _)) = item_field_and_alias(item, alias) {
            let rest = if alias.is_some() { &item[2..] } else { item };
            if rest.len() > 1 {
                with = true;
            } else if STANDARD_FIELDS.iter().any(|s| same_word(s, field)) {
                without = true;
            } else {
                plain_attribute = true;
            }
        }
    }
    without |= plain_attribute && !with;
    match (with, without) {
        (true, true) => None,
        (w, _) => Some(w),
    }
}

fn catalog_table(tokens: &[String], kind_word: &str, name: &str) -> Option<Option<String>> {
    catalog_table_vt(tokens, kind_word, name, &[])
}

fn refused_word(tokens: &[String]) -> Option<&'static str> {
    const WORDS: [&str; 17] = [
        "ПЕРВЫЕ",
        "РАЗРЕШЕННЫЕ",
        "ALLOWED",
        "ОБЪЕДИНИТЬ",
        "СГРУППИРОВАТЬ",
        "ПОМЕСТИТЬ",
        "ИТОГИ",
        "УПОРЯДОЧИТЬ",
        "ИМЕЮЩИЕ",
        "TOP",
        "UNION",
        "GROUP",
        "INTO",
        "TOTALS",
        "ORDER",
        "HAVING",
        ";",
    ];
    let mut depth = 0usize;
    let mut before = "";
    for x in tokens {
        let named = before == "." || same_word(before, "КАК") || same_word(before, "AS");
        before = x;
        match x.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth > 0 || named => {}
            _ => {
                if let Some(w) = WORDS.into_iter().find(|w| same_word(x, w)) {
                    return Some(w);
                }
            }
        }
    }
    None
}

fn first_table(tokens: &[String], kind_word: &str, name: &str) -> Option<Option<String>> {
    let (mut depth, mut from, mut aliases) = (0usize, false, Vec::new());
    for (i, x) in tokens.iter().enumerate() {
        match x.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            _ if same_word(x, "ИЗ") || same_word(x, "FROM") => from = true,
            _ if same_word(x, "ГДЕ") || same_word(x, "WHERE") => break,
            _ if from
                && same_word(x, kind_word)
                && tokens.get(i + 1).is_some_and(|d| d == ".")
                && tokens.get(i + 2).is_some_and(|n| same_word(n, name))
                && tokens.get(i + 3).is_none_or(|d| d != ".") =>
            {
                let named =
                    (tokens.get(i + 3)).is_some_and(|k| same_word(k, "КАК") || same_word(k, "AS"));
                aliases.push(tokens.get(i + 4).filter(|a| named && is_ident(a))?.clone());
            }
            _ => {}
        }
    }
    (aliases.len() > 1).then(|| aliases.into_iter().next())
}

fn catalog_table_vt(
    tokens: &[String],
    kind_word: &str,
    name: &str,
    vt: &[&str],
) -> Option<Option<String>> {
    let mut depth = 0usize;
    let from = tokens.iter().position(|t| {
        if t == "(" {
            depth += 1;
            false
        } else if t == ")" {
            depth = depth.saturating_sub(1);
            false
        } else {
            depth == 0 && (same_word(t, "ИЗ") || same_word(t, "FROM"))
        }
    })?;
    let tail = &tokens[from + 1..];
    let mut matches: Vec<Option<String>> = Vec::new();
    let mut i = 0usize;
    let mut d = 0usize;
    while i + 2 < tail.len() {
        if tail[i] == "(" {
            d += 1;
            i += 1;
            continue;
        }
        if tail[i] == ")" {
            d = d.saturating_sub(1);
            i += 1;
            continue;
        }
        if d == 0
            && same_word(&tail[i], kind_word)
            && tail[i + 1] == "."
            && same_word(&tail[i + 2], name)
        {
            let mut end = i + 3;
            if !vt.is_empty() {
                let is_vt = tail.get(end).is_some_and(|t| t == ".")
                    && tail
                        .get(end + 1)
                        .is_some_and(|t| vt.iter().any(|v| same_word(t, v)));
                if !is_vt {
                    i += 1;
                    continue;
                }
                end += 2;
                if tail.get(end).is_some_and(|t| t == "(") {
                    let mut depth = 0usize;
                    while let Some(t) = tail.get(end) {
                        end += 1;
                        if t == "(" {
                            depth += 1;
                        } else if t == ")" {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                break;
                            }
                        }
                    }
                }
            } else if tail.get(end).is_some_and(|t| t == ".") {
                i = end;
                continue;
            }
            match (tail.get(end), tail.get(end + 1)) {
                (Some(kw), Some(alias))
                    if (same_word(kw, "КАК") || same_word(kw, "AS")) && is_ident(alias) =>
                {
                    matches.push(Some(alias.clone()));
                    i = end + 2;
                    continue;
                }
                (next, _) => {
                    let clause_end = next.is_none_or(|t| {
                        t == ";"
                            || t == ")"
                            || [
                                "ГДЕ",
                                "WHERE",
                                "УПОРЯДОЧИТЬ",
                                "ORDER",
                                "СГРУППИРОВАТЬ",
                                "GROUP",
                                "ИТОГИ",
                                "TOTALS",
                                "ИМЕЮЩИЕ",
                                "HAVING",
                                "ОБЪЕДИНИТЬ",
                                "UNION",
                            ]
                            .iter()
                            .any(|k| same_word(t, k))
                    });
                    let has_join_or_comma = tail
                        .iter()
                        .any(|t| same_word(t, "СОЕДИНЕНИЕ") || same_word(t, "JOIN") || t == ",");
                    if i == 0 && clause_end && !has_join_or_comma {
                        matches.push(None);
                        i = end;
                        continue;
                    }
                    return None;
                }
            }
        }
        i += 1;
    }
    match matches.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

fn selection(tokens: &[String]) -> &[String] {
    let mut depth = 0usize;
    let from = tokens
        .iter()
        .position(|t| {
            if t == "(" {
                depth += 1;
                false
            } else if t == ")" {
                depth = depth.saturating_sub(1);
                false
            } else {
                depth == 0 && (same_word(t, "ИЗ") || same_word(t, "FROM"))
            }
        })
        .unwrap_or(tokens.len());
    &tokens[..from]
}

pub(crate) fn same_named_attribute(query: &str, name: &str, column: &str) -> Option<String> {
    let tokens = words(&main_query(query));
    let alias = catalog_table(&tokens, "Справочник", name)
        .or_else(|| catalog_table(&tokens, "ПланВидовХарактеристик", name))?;
    let field = field_of_column(selection(&tokens), alias.as_deref(), column)?;
    same_word(&field, column).then_some(field)
}

pub(crate) fn column_sources(query: &str, column: &str) -> Vec<(String, String)> {
    let tokens = words(&main_query(query));
    let mut branches: Vec<&[String]> = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        match tokens[i].as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            t if depth == 0 && (same_word(t, "ОБЪЕДИНИТЬ") || same_word(t, "UNION")) => {
                branches.push(&tokens[start..i]);
                i += 1;
                if tokens
                    .get(i)
                    .is_some_and(|n| same_word(n, "ВСЕ") || same_word(n, "ALL"))
                {
                    i += 1;
                }
                start = i;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    branches.push(&tokens[start..]);

    let col_matches = |sel_col: &str| -> bool {
        if same_word(sel_col, column) {
            return true;
        }
        const PAIRS: &[(&str, &str)] = &[
            ("Code", "Код"),
            ("Description", "Наименование"),
            ("Ref", "Ссылка"),
            ("Owner", "Владелец"),
            ("Parent", "Родитель"),
            ("DeletionMark", "ПометкаУдаления"),
            ("IsFolder", "ЭтоГруппа"),
            ("Predefined", "Предопределенный"),
            ("PredefinedDataName", "ИмяПредопределенныхДанных"),
            ("Date", "Дата"),
            ("Number", "Номер"),
            ("Posted", "Проведен"),
            ("Period", "Период"),
            ("Recorder", "Регистратор"),
            ("LineNumber", "НомерСтроки"),
            ("Active", "Активность"),
            ("ValueType", "ТипЗначения"),
            ("Order", "Порядок"),
            ("Type", "Вид"),
            ("OffBalance", "Забалансовый"),
        ];
        PAIRS.iter().any(|(en, ru)| {
            (same_word(column, en) && same_word(sel_col, ru))
                || (same_word(column, ru) && same_word(sel_col, en))
        })
    };

    let mut out = Vec::new();
    let mut col_index: Option<usize> = None;
    for (b_idx, branch) in branches.iter().enumerate() {
        let select = selection(branch);
        let items = select_items(select);
        let target_item = if b_idx == 0 {
            items.iter().enumerate().find_map(|(idx, item)| {
                let col_name = match *item {
                    [_, dot, f] if dot == "." && is_ident(f) => Some(f.as_str()),
                    [_, dot, f, kw, c]
                        if dot == "."
                            && is_ident(f)
                            && (same_word(kw, "КАК") || same_word(kw, "AS"))
                            && is_ident(c) =>
                    {
                        Some(c.as_str())
                    }
                    [_, dot, f, c]
                        if dot == "."
                            && is_ident(f)
                            && is_ident(c)
                            && !same_word(c, "КАК")
                            && !same_word(c, "AS") =>
                    {
                        Some(c.as_str())
                    }
                    [f] if is_ident(f) => Some(f.as_str()),
                    [f, kw, c]
                        if is_ident(f)
                            && (same_word(kw, "КАК") || same_word(kw, "AS"))
                            && is_ident(c) =>
                    {
                        Some(c.as_str())
                    }
                    [.., kw, c] if (same_word(kw, "КАК") || same_word(kw, "AS")) && is_ident(c) => {
                        Some(c.as_str())
                    }
                    _ => None,
                };
                if col_name.is_some_and(col_matches) {
                    col_index = Some(idx);
                    Some(*item)
                } else {
                    None
                }
            })
        } else {
            col_index.and_then(|idx| items.get(idx).copied())
        };
        let Some(item) = target_item else {
            continue;
        };
        let direct: Option<(Option<&str>, &str)> = match item {
            [a, dot, f] if dot == "." && is_ident(a) && is_ident(f) => {
                Some((Some(a.as_str()), f.as_str()))
            }
            [a, dot, f, kw, c]
                if dot == "."
                    && is_ident(a)
                    && is_ident(f)
                    && (same_word(kw, "КАК") || same_word(kw, "AS"))
                    && is_ident(c) =>
            {
                Some((Some(a.as_str()), f.as_str()))
            }
            [a, dot, f, c]
                if dot == "."
                    && is_ident(a)
                    && is_ident(f)
                    && is_ident(c)
                    && !same_word(c, "КАК")
                    && !same_word(c, "AS") =>
            {
                Some((Some(a.as_str()), f.as_str()))
            }
            [f] if is_ident(f) => Some((None, f.as_str())),
            [f, kw, c]
                if is_ident(f) && (same_word(kw, "КАК") || same_word(kw, "AS")) && is_ident(c) =>
            {
                Some((None, f.as_str()))
            }
            _ => None,
        };
        let Some((alias, field)) = direct else {
            continue;
        };
        let Some(from) = branch
            .iter()
            .position(|t| same_word(t, "ИЗ") || same_word(t, "FROM"))
        else {
            continue;
        };
        let tail = &branch[from + 1..];
        let mut ti = 0usize;
        while ti + 2 < tail.len() {
            if is_ident(&tail[ti]) && tail[ti + 1] == "." && is_ident(&tail[ti + 2]) {
                let table = format!("{}.{}", tail[ti], tail[ti + 2]);
                let table_name = tail[ti + 2].as_str();
                let mut j = ti + 3;
                if tail.get(j).is_some_and(|t| t == ".")
                    && tail.get(j + 1).is_some_and(|t| is_ident(t))
                {
                    j += 2;
                }
                if tail.get(j).is_some_and(|t| t == "(") {
                    let mut d = 0usize;
                    while j < tail.len() {
                        match tail[j].as_str() {
                            "(" => d += 1,
                            ")" => {
                                d -= 1;
                                if d == 0 {
                                    j += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                }
                let matched = match alias {
                    Some(a) => {
                        if tail
                            .get(j)
                            .is_some_and(|t| same_word(t, "КАК") || same_word(t, "AS"))
                        {
                            tail.get(j + 1).is_some_and(|t| same_word(t, a))
                        } else {
                            same_word(table_name, a)
                        }
                    }
                    None => true,
                };
                if matched {
                    out.push((table, field.to_string()));
                    break;
                }
                ti = j.max(ti + 1);
                continue;
            }
            ti += 1;
        }
    }
    out
}

fn with_key(order: &[(String, bool)]) -> Vec<(&str, bool)> {
    let mut fields: Vec<(&str, bool)> = order.iter().map(|(f, desc)| (f.as_str(), *desc)).collect();
    fields.push(("Ссылка", fields.last().is_some_and(|(_, desc)| *desc)));
    fields
}

fn field_of_column(tokens: &[String], alias: Option<&str>, column: &str) -> Option<String> {
    for item in select_items(tokens) {
        if let Some((f, col)) = item_field_and_alias(item, alias)
            && same_word(col, column)
        {
            return Some(f.to_string());
        }
    }
    None
}

fn expression_of_column(tokens: &[String], column: &str) -> Option<String> {
    let item = select_items(tokens)
        .into_iter()
        .find(|i| i.last().is_some_and(|c| same_word(c, column)))?;
    let [expr @ .., kw, _] = item else {
        return None;
    };
    let refused = [
        "\"",
        "ВЫБРАТЬ",
        "SELECT",
        "СУММА",
        "SUM",
        "КОЛИЧЕСТВО",
        "COUNT",
        "МАКСИМУМ",
        "MAX",
        "МИНИМУМ",
        "MIN",
        "СРЕДНЕЕ",
        "AVG",
    ];
    if expr.is_empty()
        || !(same_word(kw, "КАК") || same_word(kw, "AS"))
        || expr.iter().any(|t| refused.iter().any(|r| same_word(t, r)))
    {
        return None;
    }
    let mut out = String::from("(");
    let mut last = ".";
    for t in expr {
        let joined = t == "."
            || matches!(last, "." | "&")
            || matches!((last, t.as_str()), ("<", "=" | ">") | (">", "="));
        if !joined {
            out.push(' ');
        }
        out.push_str(t);
        last = t;
    }
    out.push(')');
    Some(out)
}

type ParamValues = Vec<(String, bsl_vm::Value)>;

fn code_filter(
    ex: &mut bsl_vm::Execution,
    list: &bsl_vm::Value,
    select: &[String],
    alias: Option<&str>,
) -> Result<(Vec<ListFilter>, ParamValues, Vec<FilterGroup>), QueryError> {
    use bsl_vm::Value;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let filter = ex.get_member(list, "Отбор").map_err(code)?;
    let items = collection_items(ex, &filter)?;
    if items.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    let group_type = catalog_type_id("DataCompositionFilterItemGroup");
    let mut groups = Vec::new();
    let catalog = platform_catalog::catalog();
    let comparison = catalog
        .find_type("DataCompositionFilterItem")
        .or_else(|| catalog.find_type(&bsl_prim::fold_name("DataCompositionFilterItem")));
    let enum_name = |v: &Value| {
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
            .map(bsl_stdlib::enums::EnumValue::name_en)
            .unwrap_or("")
            .to_string()
    };
    let text = |v: &Value| match v {
        Value::String(s) => Some(s.to_string_lossy()),
        _ => None,
    };
    let mut out = Vec::new();
    let mut values = Vec::new();
    for (pos, it) in items.iter().enumerate() {
        if group_type.is_some_and(|t| it.type_id() == t) {
            groups.push(FilterGroup {
                pos,
                body: unused_filter_group(ex, it)?,
            });
            continue;
        }
        if !comparison.is_some_and(|t| it.type_id() == bsl_vm::TypeId::of_catalog(t)) {
            return Err(unobserved(
                "a group of items in the filter the code set to a dynamic list",
            ));
        }
        let mut get = |m: &str| ex.get_member(it, m).map_err(code);
        if !matches!(get("Использование")?, Value::Bool(true)) {
            return Err(unobserved(
                "an unused item of the filter the code set to a dynamic list among used ones",
            ));
        }
        let what = enum_name(&get("ВидСравнения")?);
        if what != "Equal" && what != "NotEqual" {
            return Err(unobserved(format!(
                "the comparison {what} in the filter the code set to a dynamic list"
            )));
        }
        let view_mode = enum_name(&get("РежимОтображения")?);
        let application = enum_name(&get("Применение")?);
        if application != "Items" {
            return Err(unobserved(format!(
                "the application {application} of the filter the code set to a dynamic list"
            )));
        }
        for m in ["Представление", "ИдентификаторПользовательскойНастройки"]
        {
            if text(&get(m)?).is_none_or(|t| !t.is_empty()) {
                return Err(unobserved(format!(
                    "{m} of the filter the code set to a dynamic list"
                )));
            }
        }
        let path = dcs_objects::field_path(&get("ЛевоеЗначение")?).ok_or_else(|| {
            unobserved(
                "the left value of the filter the code set to a dynamic list that is not a field",
            )
        })?;
        let value = get("ПравоеЗначение")?;
        let simple = matches!(value, Value::String(_) | Value::Bool(_) | Value::Number(_));
        let reference = matches!(&value, Value::Object(_))
            && ex
                .call_global("XMLТип", &mut [bsl_vm::Arg::Val(value.clone())])
                .ok()
                .and_then(|x| ex.get_member(&x, "ИмяТипа").ok())
                .and_then(|n| match n {
                    Value::String(s) => Some(s.to_string_lossy()),
                    _ => None,
                })
                .is_some_and(|n| n.contains("Ref."));
        if !simple && !reference {
            return Err(unobserved(
                "the right value of the filter the code set to a dynamic list of another type",
            ));
        }
        let mut right_xml = String::new();
        write_param_value_xml(&mut right_xml, ex, &value)?;
        let right_xml = right_xml
            .replacen("<dcscor:value", "<dcsset:right", 1)
            .replace("</dcscor:value>", "</dcsset:right>");
        let field = field_of_column(select, alias, &path).ok_or_else(|| {
            unobserved(format!(
                "the filter the code set to a dynamic list by {path}, not a field of its main table"
            ))
        })?;
        let param = if out.is_empty() {
            FILTER_PARAM.to_string()
        } else {
            format!("{FILTER_PARAM}{}", out.len())
        };
        values.push((param.clone(), value));
        out.push(ListFilter {
            path,
            field,
            comparison: what,
            param,
            right_xml,
            view_mode,
            pos,
        });
    }
    Ok((out, values, groups))
}

fn catalog_type_id(name: &str) -> Option<bsl_vm::TypeId> {
    let catalog = platform_catalog::catalog();
    catalog
        .find_type(name)
        .or_else(|| catalog.find_type(&bsl_prim::fold_name(name)))
        .map(bsl_vm::TypeId::of_catalog)
}

fn unused_filter_group(
    ex: &mut bsl_vm::Execution,
    group: &bsl_vm::Value,
) -> Result<String, QueryError> {
    use bsl_vm::Value;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let enum_name = |v: &Value| {
        v.as_object()
            .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
            .map(bsl_stdlib::enums::EnumValue::name_en)
            .unwrap_or("")
            .to_string()
    };
    let mut get = |m: &str| ex.get_member(group, m).map_err(code);
    if !matches!(get("Использование")?, Value::Bool(true)) {
        return Err(unobserved(
            "an unused group of items in the filter the code set to a dynamic list",
        ));
    }
    let kind = enum_name(&get("ТипГруппы")?);
    let view_mode = enum_name(&get("РежимОтображения")?);
    let presentation = match get("Представление")? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let user_id = match get("ИдентификаторПользовательскойНастройки")?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let application = enum_name(&get("Применение")?);
    if !user_id.is_empty() || application != "Items" {
        return Err(unobserved(
            "a group of items in the filter the code set to a dynamic list with a user setting or an application",
        ));
    }
    let Some(inner) = unused_filter_items(ex, group)? else {
        return Err(unobserved(
            "a group of items in the filter the code set to a dynamic list with a used item",
        ));
    };
    let mut out = String::new();
    leaf(&mut out, "dcsset:groupType", &[], &kind);
    write_unused_filter_items(&mut out, &inner);
    if !presentation.is_empty() {
        out.push_str("<dcsset:presentation xsi:type=\"xs:string\">");
        escape(&presentation, &mut out);
        out.push_str("</dcsset:presentation>");
    }
    if view_mode != "Auto" {
        leaf(&mut out, "dcsset:viewMode", &[], &view_mode);
    }
    Ok(out)
}

pub(crate) fn title_of(name: &str) -> String {
    dcs_objects::title_of_name(name)
}

fn md_type(
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<md_model::TypeDescription, QueryError> {
    use bsl_stdlib::typedesc::{AllowedLength, AllowedSign, DateParts};
    let td = bsl_stdlib::typedesc::type_description_of(v)
        .ok_or_else(|| unobserved("a type of a query column that is not an ОписаниеТипов"))?;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let mut types = Vec::new();
    for t in td.types() {
        let x = ex
            .call_global("XMLТип", &mut [bsl_vm::Arg::Val(bsl_vm::Value::Type(*t))])
            .map_err(code)?;
        if matches!(x, bsl_vm::Value::Undefined) {
            return Err(unobserved("a type of a query column without its XML type"));
        }
        let text = |ex: &mut bsl_vm::Execution, m: &str| -> Result<String, QueryError> {
            match ex.get_member(&x, m).map_err(code)? {
                bsl_vm::Value::String(s) => Ok(s.to_string_lossy()),
                _ => Err(unobserved("a type of a query column without its XML name")),
            }
        };
        let (local, mut uri) = (text(ex, "ИмяТипа")?, text(ex, "URIПространстваИмен")?);
        if uri == "http://v8.1c.ru/data" && local == "Null" {
            continue;
        }
        if uri.is_empty()
            && [
                "CatalogRef.",
                "DocumentRef.",
                "EnumRef.",
                "ChartOfCharacteristicTypesRef.",
                "ChartOfAccountsRef.",
                "ChartOfCalculationTypesRef.",
                "ExchangePlanRef.",
                "BusinessProcessRef.",
                "BusinessProcessRoutePointRef.",
                "TaskRef.",
            ]
            .iter()
            .any(|p| local.starts_with(p))
        {
            uri = "http://v8.1c.ru/8.1/data/enterprise/current-config".to_string();
        }
        if uri == "http://v8.1c.ru/data"
            && [
                "Type",
                "UUID",
                "TypeDescription",
                "ValueStorage",
                "ObjectVersion",
                "CompositeID",
                "Array",
                "FixedArray",
                "Structure",
                "FixedStructure",
                "Map",
                "FixedMap",
                "ValueListType",
                "ValueTable",
                "ValueTree",
                "StandardPeriod",
                "StandardBeginningDate",
                "LocalStringType",
                "LocalFormattedStringType",
                "AllowedSign",
                "AllowedLength",
                "DateFractions",
                "NumberQualifiers",
                "StringQualifiers",
                "BinaryDataQualifiers",
                "DateQualifiers",
                "LocalStringItemType",
                "ValueListItemType",
                "FillCheckErrorStatus",
                "FillChecking",
                "MainClientApplicationWindowMode",
                "SearchDirection",
                "DataFillError",
                "DataFillErrors",
                "KeyAndValue",
                "ValueTableColumn",
                "ValueTableIndex",
                "ValueTableRow",
                "ValueTreeColumn",
                "ValueTreeRow",
                "StandardBeginningDateVariant",
                "StandardPeriodVariant",
                "GenericException",
                "Exception",
                "ErrorCategory",
            ]
            .contains(&local.as_str())
        {
            uri = "http://v8.1c.ru/8.1/data/core".to_string();
        }
        if !(uri == "http://www.w3.org/2001/XMLSchema"
            || uri == "http://v8.1c.ru/8.1/data/enterprise/current-config"
            || uri == "http://v8.1c.ru/8.1/data/core"
            || uri == "http://v8.1c.ru/8.1/data/enterprise"
            || uri == "http://v8.1c.ru/8.1/data/ui")
        {
            return Err(unobserved(format!(
                "the type {{{uri}}}{local} of a query column"
            )));
        }
        let name = md_model::XmlTypeName {
            namespace: match md_model::FixedNamespace::from_uri(&uri) {
                Some(ns) => md_model::TypeNamespace::Fixed(ns),
                None => md_model::TypeNamespace::Uri(uri.clone()),
            },
            local,
        };
        types.push(md_model::TypeRef {
            name,
            set: false,
            type_id: None,
        });
    }
    let n = td.number();
    let s = td.string();
    Ok(md_model::TypeDescription {
        types,
        number: Some(md_model::NumberQualifiers {
            digits: n.digits,
            fraction: n.fraction,
            nonnegative: n.sign == AllowedSign::Nonnegative,
        }),
        string: Some(md_model::StringQualifiers {
            length: s.length,
            fixed: s.allowed == AllowedLength::Fixed,
        }),
        date: Some(match td.date().parts {
            DateParts::Date => md_model::DateFractions::Date,
            DateParts::Time => md_model::DateFractions::Time,
            DateParts::DateTime => md_model::DateFractions::DateTime,
        }),
        binary: None,
    })
}

fn fixed_values(
    ex: &mut bsl_vm::Execution,
    values: &[(String, bsl_vm::Value)],
) -> Result<Vec<(String, String, String)>, QueryError> {
    let code_err = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let mut fixed = Vec::new();
    for (n, v) in values {
        if matches!(v, bsl_vm::Value::Undefined | bsl_vm::Value::Null) {
            fixed.push((n.clone(), String::new(), String::new()));
            continue;
        }
        let items = match array_items(ex, v)? {
            Some(items) => items,
            None => vec![v.clone()],
        };
        for v in &items {
            let x = ex
                .call_global("XMLТипЗнч", &mut [bsl_vm::Arg::Val(v.clone())])
                .map_err(code_err)?;
            let tname = match ex.get_member(&x, "ИмяТипа").map_err(code_err)? {
                bsl_vm::Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            let xml_type = if tname.contains("Ref.") {
                format!("cfg:{tname}")
            } else if tname == "decimal" {
                "xs:decimal".to_string()
            } else if tname == "UUID" {
                "v8:UUID".to_string()
            } else if tname == "boolean" {
                "xs:boolean".to_string()
            } else if tname == "string" {
                "xs:string".to_string()
            } else if tname == "dateTime" {
                "xs:dateTime".to_string()
            } else {
                return Err(unobserved(format!(
                    "the value of the parameter {n} of a dynamic list that is not a catalog reference or a Boolean"
                )));
            };
            let text = match ex
                .call_global("XMLСтрока", &mut [bsl_vm::Arg::Val(v.clone())])
                .map_err(code_err)?
            {
                bsl_vm::Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            fixed.push((n.clone(), xml_type, text));
        }
    }
    Ok(fixed)
}

pub(crate) fn query_names_parameter(text: &str, name: &str) -> bool {
    (words(&strip_query_comments(text)).windows(2)).any(|w| w[0] == "&" && same_word(&w[1], name))
}

fn set_values(
    ex: &mut bsl_vm::Execution,
    list: &bsl_vm::Value,
    names: &[&str],
) -> Result<Vec<(String, bsl_vm::Value)>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let params = ex.get_member(list, "Параметры").map_err(code)?;
    let mut out = Vec::new();
    for name in names {
        let it = ex
            .call_method(
                &params,
                "НайтиЗначениеПараметра",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(*name))],
                true,
            )
            .map_err(code)?;
        if matches!(it, bsl_vm::Value::Undefined)
            || !matches!(
                ex.get_member(&it, "Использование").map_err(code)?,
                bsl_vm::Value::Bool(true)
            )
        {
            continue;
        }
        let v = ex.get_member(&it, "Значение").map_err(code)?;
        out.push(((*name).to_string(), v));
    }
    out.sort_by_key(|(n, _)| collation_key(n));
    Ok(out)
}

pub(crate) fn rows_query(l: &ManualList) -> String {
    rows_query_with_added(l).0
}

pub(crate) fn rows_query_of(ex: &bsl_vm::Execution, l: &ManualList, asked: &[&str]) -> String {
    let q = main_rows_query(l);
    let mut used: Vec<String> = asked.iter().map(|c| (*c).to_string()).collect();
    used.extend(q.added.iter().chain(&q.ordered).cloned());
    let text = optional::query(ex, l.auto_fill, &q.text, &used);
    format!("{}{text}{}", l.prelude, q.order)
}

fn rows_query_with_added(l: &ManualList) -> (String, usize) {
    let q = main_rows_query(l);
    (format!("{}{}{}", l.prelude, q.text, q.order), q.added.len())
}

struct RowsQuery {
    text: String,
    order: String,
    added: Vec<String>,
    ordered: Vec<String>,
}

fn main_rows_query(l: &ManualList) -> RowsQuery {
    let qual = |f: &str| match &l.alias {
        Some(a) => format!("{a}.{f}"),
        None => f.to_string(),
    };
    let filter = if l.filter.is_empty() && l.filter_conds.is_empty() {
        String::new()
    } else {
        let conds: Vec<String> = l
            .filter
            .iter()
            .map(|f| {
                let op = if f.comparison == "NotEqual" {
                    "<>"
                } else {
                    "="
                };
                format!("{} {op} &{}", qual(&f.field), f.param)
            })
            .chain(l.filter_conds.iter().cloned())
            .collect();
        if l.folders_unfiltered {
            format!("({})\n\tИЛИ {}", conds.join("\n\tИ "), qual("ЭтоГруппа"))
        } else {
            conds.join("\n\tИ ")
        }
    };
    let clean = strip_query_comments(&l.query);
    let (mods, rest) = split_select_header(&clean).unwrap_or((SelectModifiers::default(), &clean));
    let (body, optional) = before_optional_where(rest);
    let own_where = top_level_where(body);
    let (rest, filter): (std::borrow::Cow<str>, String) = match (filter.is_empty(), own_where) {
        (true, _) => (rest.into(), String::new()),
        (false, Some(at)) => (
            format!("{}ГДЕ ({}", &body[..at], &body[at + "ГДЕ".len()..]).into(),
            format!(")\n\tИ ({filter})\n{optional}"),
        ),
        (false, None) => (body.into(), format!("\nГДЕ {filter}\n{optional}")),
    };
    let rest = rest.as_ref();
    let sel_kw = mods.outer_prefix();
    let clean_tokens = words(&clean);
    let select = selection(&clean_tokens);
    let mut add: Vec<String> = Vec::new();
    let mut added_fields: Vec<String> = Vec::new();
    let mut push_service = |ru: &str| {
        add.push(format!("{} КАК {ru}", qual(ru)));
        added_fields.push(ru.to_string());
    };
    let ensure_distinct_order_fields =
        |fields: &[(&str, bool)], add: &mut Vec<String>, added_fields: &mut Vec<String>| {
            if !mods.distinct {
                return;
            }
            let mut ord_idx = 1usize;
            for (f, _) in fields {
                let in_select = column_of(select, l.alias.as_deref(), f).is_some();
                let in_added = added_fields.iter().any(|a| same_word(a, f));
                if !in_select && !in_added {
                    let mut ord_alias = format!("{f}ПолеУпорядочивания{ord_idx}");
                    while clean_tokens.iter().any(|t| same_word(t, &ord_alias)) {
                        ord_idx += 1;
                        ord_alias = format!("{f}ПолеУпорядочивания{ord_idx}");
                    }
                    add.push(format!("{} КАК {ord_alias}", qual(f)));
                    added_fields.push((*f).to_string());
                    ord_idx += 1;
                }
            }
        };
    let format_order = |fields: &[(&str, bool)]| -> String {
        fields
            .iter()
            .map(|(f, desc)| format!("{}{}", qual(f), if *desc { " УБЫВ" } else { "" }))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let whole = |fields: &[(&str, bool)], add: &[String]| -> RowsQuery {
        let head = if add.is_empty() {
            String::new()
        } else {
            format!(" {},", add.join(", "))
        };
        let name = |c: &String| c.rsplit(" КАК ").next().unwrap_or(c).to_string();
        let ordered = fields
            .iter()
            .filter(|_| mods.distinct)
            .filter_map(|(f, _)| column_of(select, l.alias.as_deref(), f));
        RowsQuery {
            text: format!("{sel_kw}{head}{rest}{filter}"),
            order: format!("\nУПОРЯДОЧИТЬ ПО {}", format_order(fields)),
            added: add.iter().map(name).collect(),
            ordered: ordered.collect(),
        }
    };
    if l.by_column.is_some() && !l.table.hierarchical {
        for (_, ru) in l.added_service() {
            push_service(ru);
        }
    }
    if l.implicit_service {
        push_service("Ссылка");
        if !l.mark_selected {
            push_service("ПометкаУдаления");
        }
        if l.owned() && column_of(select, l.alias.as_deref(), "Владелец").is_none() {
            push_service("Владелец");
        }
        let order_fields = with_key(&l.rows_order);
        ensure_distinct_order_fields(&order_fields, &mut add, &mut added_fields);
        return whole(&order_fields, &add);
    }
    if !l.rows_order.is_empty() {
        let order_fields = with_key(&l.rows_order);
        ensure_distinct_order_fields(&order_fields, &mut add, &mut added_fields);
        return whole(&order_fields, &add);
    }
    if !l.table.hierarchical {
        let order_fields = [("Ссылка", false)];
        ensure_distinct_order_fields(&order_fields, &mut add, &mut added_fields);
        return whole(&order_fields, &add);
    }
    for (en, ru) in MANUAL_SERVICE {
        let selected = match en {
            "IsFolder" if l.items_hierarchy => true,
            _ if l.aliased || l.by_column.is_some() => {
                column_of(select, l.alias.as_deref(), ru).is_some()
            }
            "Ref" => l.ref_selected,
            "IsFolder" => l.folder_selected,
            _ => l.service_selected.contains(&ru),
        };
        if !selected {
            push_service(ru);
        }
    }
    if let Some(o) = l.code_order.as_ref().or(l.form_order.as_ref()) {
        let mut order_fields: Vec<(&str, bool)> = Vec::new();
        if o.folders_first {
            order_fields.push(("ЭтоГруппа", true));
        }
        let open = |it: &&CodeOrderItem| it.used && !l.closed_order.contains(&it.field);
        for it in o.items.iter().filter(open) {
            order_fields.push((it.field.as_str(), it.desc));
        }
        if !o.items.iter().any(|it| open(&it)) && !l.order.is_empty() {
            order_fields.push((l.order.as_str(), false));
        }
        let last = order_fields.last().is_some_and(|(_, d)| *d);
        order_fields.push(("Ссылка", last));
        let mut seen: Vec<String> = Vec::new();
        order_fields.retain(|(f, _)| {
            let key = bsl_prim::fold_name(f);
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        ensure_distinct_order_fields(&order_fields, &mut add, &mut added_fields);
        return whole(&order_fields, &add);
    }
    let mut order_fields: Vec<(&str, bool)> = Vec::new();
    if !l.items_hierarchy {
        order_fields.push(("ЭтоГруппа", true));
    }
    order_fields.push(("Наименование", false));
    order_fields.push(("Ссылка", false));
    ensure_distinct_order_fields(&order_fields, &mut add, &mut added_fields);
    whole(&order_fields, &add)
}

pub(crate) fn on_hidden_page(items: &[form_model::Item], all: &bsl_vm::Value, attr: &str) -> bool {
    tables_on_pages(items, all, attr)
        .first()
        .is_some_and(|(_, hidden)| *hidden)
}

pub(crate) fn by_table(dsfd: &str) -> String {
    const OPEN: &str = "<dsfd id=\"";
    let mut parts: Vec<(i32, &str)> = Vec::new();
    let mut rest = dsfd;
    while let Some(at) = rest.find(OPEN) {
        let next = rest[at + OPEN.len()..]
            .find(OPEN)
            .map_or(rest.len(), |n| at + OPEN.len() + n);
        let id = rest[at + OPEN.len()..]
            .split('"')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(i32::MAX);
        parts.push((id, &rest[at..next]));
        rest = &rest[next..];
    }
    parts.sort_by_key(|(id, _)| *id);
    parts.into_iter().map(|(_, p)| p).collect()
}

pub(crate) fn tables_on_pages(
    items: &[form_model::Item],
    all: &bsl_vm::Value,
    attr: &str,
) -> Vec<(i32, bool)> {
    use crate::items::{ItemObject, ItemsObject};
    fn walk(
        items: &[form_model::Item],
        all: Option<&ItemsObject>,
        attr: &str,
        hidden: bool,
        out: &mut Vec<(i32, bool)>,
    ) {
        for it in items {
            if it.kind == form_model::ItemKind::Table && it.props.data_path.as_deref() == Some(attr)
            {
                out.push((it.id, hidden));
                continue;
            }
            let current = if it.kind == form_model::ItemKind::Pages {
                all.and_then(|a| a.by_name(&it.name))
                    .and_then(|g| g.property("ТекущаяСтраница"))
                    .and_then(|v| match v {
                        bsl_vm::Value::Object(o) => o
                            .as_any()
                            .downcast_ref::<ItemObject>()
                            .map(|p| p.name().to_string()),
                        _ => None,
                    })
                    .or_else(|| {
                        it.children
                            .iter()
                            .find(|c| c.kind == form_model::ItemKind::Page)
                            .map(|c| c.name.clone())
                    })
            } else {
                None
            };
            for c in &it.children {
                let off = current
                    .as_ref()
                    .is_some_and(|cur| c.kind == form_model::ItemKind::Page && c.name != *cur);
                walk(std::slice::from_ref(c), all, attr, hidden || off, out);
            }
        }
    }
    let all = all
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>());
    let mut out = Vec::new();
    walk(items, all, attr, false, &mut out);
    out
}

pub(crate) fn write_dsfd_not_shown(out: &mut String, table: i32) {
    out.push_str(&format!(
        "<dsfd id=\"{table}\"><answer xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" \
level=\"-1\"><normalizeKeys>true</normalizeKeys></answer></dsfd>"
    ));
}

pub(crate) fn run_query(
    ex: &mut bsl_vm::Execution,
    text: &str,
    values: &[(String, bsl_vm::Value)],
) -> Result<bsl_vm::Value, QueryError> {
    let q = query_of(ex, text, values)?;
    execute(ex, &q)
}

pub(crate) fn run_list_query(
    ex: &mut bsl_vm::Execution,
    text: &str,
    values: &[(String, bsl_vm::Value)],
) -> Result<bsl_vm::Value, QueryError> {
    let text = only_allowed(ex, text);
    run_query(ex, &text, values)
}

pub(crate) fn only_allowed<'t>(
    ex: &mut bsl_vm::Execution,
    text: &'t str,
) -> std::borrow::Cow<'t, str> {
    if !appobj::reads_under_rights(ex) {
        return text.into();
    }
    with_allowed(text)
}

fn with_allowed(text: &str) -> std::borrow::Cow<'_, str> {
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        if c == '"' {
            at += rest[1..].find('"').map_or(rest.len(), |n| n + 2);
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if c.is_alphanumeric() || c == '_' {
            let n = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            if words.len() < 2 {
                words.push((at, &rest[..n]));
            }
            at += n;
        } else {
            if c == ';' && with_words(&rest[1..]) {
                words.clear();
            } else if words.len() == 1 && !c.is_whitespace() {
                words.push((at, ""));
            }
            at += c.len_utf8();
        }
    }
    let Some((start, first)) = words.first().copied() else {
        return text.into();
    };
    let word = if same_word(first, "ВЫБРАТЬ") {
        " РАЗРЕШЕННЫЕ"
    } else if same_word(first, "SELECT") {
        " ALLOWED"
    } else {
        return text.into();
    };
    if words
        .get(1)
        .is_some_and(|(_, w)| same_word(w, "РАЗРЕШЕННЫЕ") || same_word(w, "ALLOWED"))
    {
        return text.into();
    }
    let (head, tail) = text.split_at(start + first.len());
    format!("{head}{word}{tail}").into()
}

fn with_words(text: &str) -> bool {
    text.lines().any(|l| {
        l.split("//")
            .next()
            .is_some_and(|code| code.chars().any(char::is_alphanumeric))
    })
}

pub(crate) fn execute(
    ex: &mut bsl_vm::Execution,
    q: &bsl_vm::Value,
) -> Result<bsl_vm::Value, QueryError> {
    ex.call_method(q, "Выполнить", &mut [], true).map_err(|e| {
        let text = super::exc_text(&e);
        if appobj::query_rows_failed(q) {
            QueryError::Rows(text)
        } else {
            QueryError::Code(text)
        }
    })
}

fn query_of(
    ex: &mut bsl_vm::Execution,
    text: &str,
    values: &[(String, bsl_vm::Value)],
) -> Result<bsl_vm::Value, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let q = ex
        .construct_by_name("Запрос", &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(text))])
        .map_err(code)?;
    for (n, v) in values {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [
                bsl_vm::Arg::Val(bsl_vm::Value::from(n.as_str())),
                bsl_vm::Arg::Val(v.clone()),
            ],
            false,
        )
        .map_err(code)?;
    }
    Ok(q)
}

pub(crate) fn query_columns(
    ex: &mut bsl_vm::Execution,
    text: &str,
    values: &[(String, bsl_vm::Value)],
    has_allowed: bool,
) -> Result<bsl_vm::Value, QueryError> {
    let text = only_allowed(ex, text);
    let q = query_of(ex, &text, values)?;
    let mut columns = appobj::query_columns(ex, &q);
    if columns.is_err() && appobj::query_rows_failed(&q) {
        columns = ex.privileged(|ex| appobj::query_columns(ex, &q));
    }
    match columns {
        Ok(columns) => Ok(columns),
        Err(e) => {
            let call = platform_catalog::messages::text_key("bsl:IDS_RTE_CONTEXTCALL", ex.lang())
                .unwrap_or_default();
            let why = super::exc_text(&ex.call_error(e));
            checked(
                Err(QueryError::Code(format!("{call} (Выполнить) <- {why}"))),
                has_allowed,
            )
        }
    }
}

pub(crate) fn run_query_checked(
    ex: &mut bsl_vm::Execution,
    text: &str,
    values: &[(String, bsl_vm::Value)],
    has_allowed: bool,
) -> Result<bsl_vm::Value, QueryError> {
    checked(run_list_query(ex, text, values), has_allowed)
}

fn checked(
    result: Result<bsl_vm::Value, QueryError>,
    has_allowed: bool,
) -> Result<bsl_vm::Value, QueryError> {
    match result {
        Ok(v) => Ok(v),
        Err(QueryError::Code(msg)) if has_allowed && msg.contains("P6-RecordLevelRestriction") => {
            Err(unobserved(format!(
                "a dynamic list whose query has РАЗРЕШЕННЫЕ under record-level restrictions: {msg}"
            )))
        }
        Err(e) => Err(e),
    }
}
fn shown_by_table(items: &[form_model::Item], name: &str) -> bool {
    items.iter().any(|it| {
        (it.kind == form_model::ItemKind::Table
            && it
                .props
                .data_path
                .as_deref()
                .is_some_and(|p| same_word(p, name)))
            || shown_by_table(&it.children, name)
    })
}

pub(crate) fn manual_list<'a>(
    ex: &mut bsl_vm::Execution,
    cfg: &'a Configuration,
    items: &[form_model::Item],
    form_text: &str,
    name: &str,
    list: Option<&bsl_vm::Value>,
) -> Result<ManualList<'a>, QueryError> {
    let mut attr = list_attr(form_text, name);
    if let Some(v) = list {
        without_gone(&mut attr, v);
    }
    let mut text_changed = false;
    if let Some(v) = list
        && let Ok(bsl_vm::Value::String(s)) = ex.get_member(v, "ТекстЗапроса")
    {
        let text = s.to_string_lossy();
        if !text.trim().is_empty() {
            let lines = |t: &str| t.replace("\r\n", "\n");
            text_changed = attr.query_text.as_deref().map(lines) != Some(lines(&text));
            attr.query_text = Some(text);
        }
    }
    if list.is_some_and(crate::items::list_fields_matter) {
        return Err(unobserved(
            "the fields the code added to a dynamic list that name one of its query or restrict its use",
        ));
    }
    let required = list.map(crate::items::list_required).unwrap_or_default();
    for (n, on) in &required {
        let at = attr.use_always.iter().position(|f| same_word(f, n));
        match (at, on) {
            (None, true) => attr.use_always.push(n.clone()),
            (Some(k), false) => {
                attr.use_always.remove(k);
            }
            _ => {}
        }
    }
    let set_by_code = (
        required.into_iter().map(|(n, _)| n).collect::<Vec<_>>(),
        text_changed,
    );
    let described = attr.named_query() != attr.query_text;
    let named = manual_list_of(ex, cfg, items, form_text, name, list, &attr, &set_by_code);
    match named {
        Err(QueryError::Unobserved(_)) if described => {
            attr.declared.clear();
            manual_list_of(ex, cfg, items, form_text, name, list, &attr, &set_by_code).or(named)
        }
        named => named,
    }
}

#[allow(clippy::too_many_arguments)]
fn manual_list_of<'a>(
    ex: &mut bsl_vm::Execution,
    cfg: &'a Configuration,
    items: &[form_model::Item],
    form_text: &str,
    name: &str,
    list: Option<&bsl_vm::Value>,
    attr: &ListAttr,
    set_by_code: &(Vec<String>, bool),
) -> Result<ManualList<'a>, QueryError> {
    let main = attr
        .main_table
        .as_deref()
        .ok_or_else(|| unobserved("a dynamic list with a query of its own without a main table"))?;
    let table = main_table(cfg, main)?;
    let has_table = shown_by_table(items, name);
    if !matches!(
        table.object.kind,
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes
    ) {
        return Err(unobserved(format!(
            "a dynamic list with a query of its own whose main table is {main} (only a catalog is given)"
        )));
    }
    let (kind_word, kind_en) = if table.object.kind == MdKind::ChartOfCharacteristicTypes {
        ("ПланВидовХарактеристик", "ChartOfCharacteristicTypes")
    } else {
        ("Справочник", "Catalog")
    };
    let owned = matches!(table.object.prop("Owners"), Some(MdValue::RefList(l)) if !l.is_empty());
    let plain = !table.hierarchical;
    let batch = attr.named_query().unwrap_or_default();
    let (prelude, query) = split_batch(&batch)?;
    let clean_query = strip_query_comments(&query);
    let tokens = words(&clean_query);
    let Some((mods, _)) = split_select_header(&clean_query) else {
        return Err(unobserved(
            "a dynamic list whose query does not start with ВЫБРАТЬ",
        ));
    };
    if mods.top.is_some() {
        return Err(unobserved("a dynamic list whose query has ПЕРВЫЕ"));
    }
    let has_allowed = mods.allowed;
    let tail_tokens = &tokens[mods.consumed_tokens.min(tokens.len())..];
    if let Some(w) = refused_word(tail_tokens) {
        return Err(unobserved(format!("a dynamic list whose query has {w}")));
    }
    let full = format!("{kind_word}.{}", table.object.name);
    let Some(alias) = catalog_table(&tokens, kind_word, &table.object.name)
        .or_else(|| catalog_table(&tokens, kind_en, &table.object.name))
    else {
        return Err(unobserved(format!(
            "a dynamic list whose query reads its main table {full} not once under an alias"
        )));
    };
    let query = without_section_stars(&query, alias.as_deref(), &sections_of(table.object));
    let batch = format!("{prelude}{query}");
    let clean_query = strip_query_comments(&query);
    let tokens = words(&clean_query);
    let by_form = attr.named_query() != attr.query_text;
    let select = selection(&tokens);
    let computed_description = !plain
        && select_items(select).into_iter().any(|item| {
            item_field_and_alias(item, alias.as_deref()).is_none()
                && item.len() > 2
                && same_word(&item[item.len() - 2], "КАК")
                && same_word(&item[item.len() - 1], "Наименование")
        });
    let mut own_names = false;
    let description = match column_of(select, alias.as_deref(), "Наименование") {
        Some(c) => c,
        None if computed_description => "Наименование".to_string(),
        None => {
            own_names = true;
            String::new()
        }
    };
    let main_field_selected =
        !(computed_description && column_of(select, alias.as_deref(), "Наименование").is_none());
    let ref_col = column_of(select, alias.as_deref(), "Ссылка");
    let folder_col = column_of(select, alias.as_deref(), "ЭтоГруппа");
    let code_col = column_of(select, alias.as_deref(), "Код");
    let mark_selected = plain
        && column_of(select, alias.as_deref(), "ПометкаУдаления").as_deref()
            == Some("ПометкаУдаления")
        && explicit_alias_of(select, alias.as_deref(), "ПометкаУдаления") != Some(true);
    let implicit_service = plain
        && PLAIN_SERVICE.iter().all(|(_, ru)| {
            column_of(select, alias.as_deref(), ru).is_none()
                || (*ru == "ПометкаУдаления" && mark_selected)
        });
    let mark_selected = implicit_service && mark_selected;
    let aliased = plain
        && !implicit_service
        && PLAIN_SERVICE
            .iter()
            .any(|(_, ru)| explicit_alias_of(select, alias.as_deref(), ru) == Some(true));
    if aliased && explicit_aliases(select, alias.as_deref()) != Some(true) {
        own_names = true;
    }
    let aliased = aliased && {
        ["Ссылка", "ПометкаУдаления"]
            .iter()
            .all(|ru| column_of(select, alias.as_deref(), ru).as_deref() == Some(*ru))
            && column_of(select, alias.as_deref(), "Предопределенный")
                .is_none_or(|c| c == "Предопределенный")
    };
    let items_hierarchy = matches!(
        table.object.prop("HierarchyType"),
        Some(MdValue::Text(t)) if t == "HierarchyOfItems"
    );
    let hier_aliased = !plain
        && explicit_aliases(select, alias.as_deref()) == Some(true)
        && MANUAL_SERVICE
            .iter()
            .all(|(_, ru)| match column_of(select, alias.as_deref(), ru) {
                None => {
                    matches!(*ru, "ПометкаУдаления" | "ЭтоГруппа") || by_form && *ru == "Родитель"
                }
                Some(c) => {
                    c == *ru && explicit_alias_of(select, alias.as_deref(), ru) == Some(true)
                }
            })
        && column_of(select, alias.as_deref(), "Ссылка").is_some();
    let aliased = aliased || hier_aliased;
    let implicit_named =
        implicit_service && explicit_aliases(select, alias.as_deref()) == Some(true);
    let owner_col = column_of(select, alias.as_deref(), "Владелец");
    let own_owner = owned
        && plain
        && !aliased
        && !implicit_service
        && owner_col.as_deref() == Some("Владелец")
        && explicit_alias_of(select, alias.as_deref(), "Владелец") != Some(true);
    let (owner, owner_column) = if own_names && plain {
        (None, false)
    } else if own_owner {
        (Some("Владелец".to_string()), true)
    } else if owned {
        if !plain
            || aliased
            || !implicit_service
            || (!implicit_named && owner_col.as_deref().is_some_and(|c| c != "Владелец"))
        {
            return Err(unobserved(format!(
                "a dynamic list with a query of its own whose main table is the subordinate catalog {main} (only a \
                 flat one whose query selects none of its service fields is given)"
            )));
        }
        match owner_col {
            Some(c) if implicit_named => (Some(c), true),
            _ => (Some("Владелец".to_string()), false),
        }
    } else {
        (None, false)
    };
    if plain
        && !implicit_service
        && !aliased
        && PLAIN_SERVICE.iter().any(|(_, ru)| {
            let c = column_of(select, alias.as_deref(), ru);
            c.as_deref() != Some(*ru) && !(*ru == "Предопределенный" && c.is_none())
        })
    {
        own_names = true;
    }
    if own_names && owned && !plain {
        return Err(unobserved(
            "a dynamic list of a subordinate catalog with folders whose query does not select its description or names some of its \
             service fields and not others",
        ));
    }
    let (owner, owner_column) = if own_names {
        (None, false)
    } else {
        (owner, owner_column)
    };
    let by_column = own_names.then(|| columns_without_names(select, alias.as_deref(), &table));
    let (aliased, implicit_service, mark_selected) = if own_names {
        (false, false, false)
    } else {
        (aliased, implicit_service, mark_selected)
    };
    let own_name = |ru: &str| {
        column_of(select, alias.as_deref(), ru).is_none_or(|c| c == ru)
            && explicit_alias_of(select, alias.as_deref(), ru) != Some(true)
    };
    if !plain
        && !aliased
        && !own_names
        && (!own_name("ПометкаУдаления")
            || !own_name("Родитель")
            || ref_col.as_deref().is_some_and(|c| c != "Ссылка")
            || folder_col.as_deref().is_some_and(|c| c != "ЭтоГруппа"))
    {
        return Err(unobserved(
            "a dynamic list whose query selects a service field of its main table under another name",
        ));
    }
    let virtual_table = tokens.windows(3).any(|w| {
        w[0] == "."
            && [
                "Остатки",
                "Обороты",
                "ОстаткиИОбороты",
                "СрезПоследних",
                "СрезПервых",
            ]
            .iter()
            .any(|v| same_word(&w[1], v))
            && w[2] == "("
    });
    let own_field = |ru: &str| {
        column_of(select, alias.as_deref(), ru).as_deref() == Some(ru)
            && explicit_alias_of(select, alias.as_deref(), ru) != Some(true)
    };
    let always: Vec<String> = attr
        .use_always
        .iter()
        .map(|f| match f.as_str() {
            "IsFolder" if !plain => Ok("IsFolder".to_string()),
            "DeletionMark" if !plain => Ok("DeletionMark".to_string()),
            "Ref" if !plain => Ok("Ref".to_string()),
            "Predefined" if !plain && !aliased && own_field("Предопределенный") => {
                Ok("Predefined".to_string())
            }
            "Parent" if !plain && !aliased && own_field("Родитель") => {
                Ok("Parent".to_string())
            }
            "Description" if !plain && !aliased && own_field("Наименование") => {
                Ok("Description".to_string())
            }
            "Code" if !plain && !aliased && own_field("Код") => Ok("Code".to_string()),
            other if plain || aliased => Ok(other.to_string()),
            other
                if !MANUAL_SERVICE.iter().any(|(en, _)| *en == other)
                    && !["Predefined", "DataVersion", "Code", "Description", "Owner"]
                        .contains(&other) =>
            {
                Ok(other.to_string())
            }
            other => Err(unobserved(format!(
                "the field {other} of a dynamic list used always"
            ))),
        })
        .collect::<Result<_, _>>()?;
    let folder_selected = folder_col.is_some();
    let folder_pair = folder_col.as_deref() == Some("ЭтоГруппа")
        && ["Ссылка", "ПометкаУдаления", "Родитель"].iter().all(|ru| {
            column_of(select, alias.as_deref(), ru).as_deref() == Some(*ru)
                && explicit_alias_of(select, alias.as_deref(), ru) != Some(true)
        });
    if folder_selected
        && !aliased
        && !own_names
        && !folder_pair
        && !always.iter().any(|f| f == "IsFolder")
    {
        return Err(unobserved(
            "a dynamic list whose query selects ЭтоГруппа that is not used always",
        ));
    }
    let code_err = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let q = ex
        .construct_by_name(
            "Запрос",
            &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(batch.as_str()))],
        )
        .map_err(code_err)?;
    let found = ex
        .call_method(&q, "НайтиПараметры", &mut [], true)
        .map_err(code_err)?;
    let n = match ex
        .call_method(&found, "Количество", &mut [], true)
        .map_err(code_err)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut params = Vec::new();
    let mut defaults = Vec::new();
    for i in 0..n {
        let p = ex
            .index_get(&found, &bsl_vm::Value::from(i as i64))
            .map_err(code_err)?;
        let pname = match ex.get_member(&p, "Имя").map_err(code_err)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        let vm_ty = ex.get_member(&p, "ТипЗначения").map_err(code_err)?;
        let ty = md_type(ex, &vm_ty)?;
        let empty = ex
            .call_method(&vm_ty, "ПривестиЗначение", &mut [], true)
            .map_err(code_err)?;
        defaults.push((pname.clone(), empty));
        let boolean = ty.types.len() == 1 && ty.types[0].name.to_string() == "xs:boolean";
        let string = ty.types.len() == 1 && ty.types[0].name.to_string() == "xs:string";
        let date = ty.types.len() == 1 && ty.types[0].name.to_string() == "xs:dateTime";
        let untyped = ty.types.is_empty();
        let composite = !ty.types.is_empty()
            && ty.types.iter().all(|t| {
                let n = t.name.to_string();
                n.starts_with("cfg:")
                    || [
                        "xs:boolean",
                        "xs:string",
                        "xs:dateTime",
                        "xs:decimal",
                        "v8:UUID",
                    ]
                    .contains(&n.as_str())
            });
        if !(boolean || string || date || untyped || composite) {
            return Err(unobserved(format!(
                "the parameter {pname} of the query of a dynamic list of a type other than a catalog reference ({})",
                ty.types
                    .iter()
                    .map(|t| t.name.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        params.push((pname, ty));
    }
    params.sort_by_key(|(n, _)| collation_key(n));
    let names: Vec<&str> = params.iter().map(|(n, _)| n.as_str()).collect();
    let empties = defaults.clone();
    let values = match list {
        Some(list) => set_values(ex, list, &names)?,
        None => {
            defaults.sort_by_key(|(n, _)| collation_key(n));
            defaults
        }
    };
    let fixed = fixed_values(ex, &values)?;
    let mut schema_values = Vec::new();
    let mut unset = Vec::new();
    for (n, _) in &params {
        if values.iter().any(|(v, _)| same_word(v, n)) {
            continue;
        }
        let Some(sp) = attr
            .schema_params
            .iter()
            .find(|p| same_word(&p.name, n) && (p.use_restriction || p.always))
        else {
            let empty = empties.iter().find(|(e, _)| e == n).map(|(_, v)| v.clone());
            unset.push((n.clone(), empty.unwrap_or(bsl_vm::Value::Undefined)));
            continue;
        };
        let v = match schema_param_value(ex, sp)? {
            Some(v) => v,
            None if !sp.value_absent && sp.value_type.is_empty() => bsl_vm::Value::Undefined,
            None => {
                return Err(unobserved(format!(
                    "the parameter {n} of a dynamic list kept by the form without a value and not set"
                )));
            }
        };
        schema_values.push((n.clone(), v));
    }
    let own: Vec<String> = table
        .object
        .children
        .iter()
        .filter(|c| c.tag == ChildTag::Attribute)
        .filter_map(|c| column_of(select, alias.as_deref(), &c.name))
        .collect();
    let raw_group_field: Option<String> = if attr.group_items.is_empty() {
        None
    } else {
        if !plain {
            return Err(unobserved(
                "a grouped dynamic list with a query of its own over a hierarchical catalog",
            ));
        }
        single_group_field(attr)?
    };
    let by_code = matches!(
        table.object.prop("DefaultPresentation"),
        Some(MdValue::Text(t)) if t == "AsCode"
    );
    let in_use: Vec<_> = attr
        .order_items
        .iter()
        .enumerate()
        .filter(|(k, _)| !attr.order_unused.contains(k))
        .map(|(_, item)| item)
        .collect();
    let mut rows_order: Vec<(String, bool)> = if !plain {
        Vec::new()
    } else if in_use.is_empty() {
        let code = by_code
            .then(|| field_of_column(select, alias.as_deref(), "Код"))
            .flatten();
        if code.is_some() && !implicit_service && !own_owner {
            return Err(unobserved(
                "a dynamic list with a query of its own of a catalog without folders presented by its code without \
                     an item of order in its settings",
            ));
        }
        if by_code && !implicit_service {
            Vec::new()
        } else {
            field_of_column(select, alias.as_deref(), &description)
                .or_else(|| own_names.then(|| "Наименование".to_string()))
                .map(|f| (f, false))
                .into_iter()
                .collect()
        }
    } else if known_off(ex, cfg, table.object, list) {
        Vec::new()
    } else {
        in_use
            .into_iter()
            .map(|(ty, field, order)| {
                if ty != "OrderItemField" || !(order == "Asc" || order == "Desc") {
                    return Err(unobserved(format!(
                        "the order item {ty} {order} of a dynamic list with a query of its own"
                    )));
                }
                let f = field_of_column(select, alias.as_deref(), field).ok_or_else(|| {
                    unobserved(format!(
                        "the order of a dynamic list with a query of its own by {field}, not a field of its main table"
                    ))
                })?;
                Ok((f, order == "Desc"))
            })
            .collect::<Result<_, _>>()?
    };
    if let Some(at) = rows_order.iter().position(|(f, _)| f == "Ссылка") {
        let desc = rows_order.get(at).is_some_and(|(_, d)| *d);
        rows_order.truncate(at);
        if by_code {
            return Err(unobserved(
                "a dynamic list with a query of its own of a catalog presented by its code ordered by the reference",
            ));
        }
        let shown = field_of_column(select, alias.as_deref(), &description).ok_or_else(|| {
            unobserved(
                "a dynamic list with a query of its own ordered by the reference without the description in it",
            )
        })?;
        rows_order.push((shown, desc));
    }
    let mut any_filter = false;
    let fixed_unused = match list {
        Some(list) => {
            let f = ex
                .get_member(list, "Отбор")
                .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
            match unused_filter_items(ex, &f) {
                Ok(items) => items.unwrap_or_default(),
                Err(QueryError::Unobserved(_)) => {
                    any_filter = true;
                    Vec::new()
                }
                Err(e) => return Err(e),
            }
        }
        None => Vec::new(),
    };
    let (filter, filter_values, filter_groups) = match list {
        Some(list) if fixed_unused.is_empty() && !any_filter => {
            match code_filter(ex, list, select, alias.as_deref()) {
                Ok(simple) => simple,
                Err(QueryError::Unobserved(_)) => {
                    any_filter = true;
                    Default::default()
                }
                Err(e) => return Err(e),
            }
        }
        _ => Default::default(),
    };
    let described = !attr.order_items.is_empty();
    let same_order = match list.filter(|_| described && !plain && !aliased) {
        Some(list) => super::dlist_order::changed(ex, attr, list)?.is_none(),
        None => !described,
    };
    let code_order = match list.filter(|_| !plain && !aliased && !(described && same_order)) {
        Some(list) => {
            let own = |field: &str| {
                column_of(select, alias.as_deref(), field).as_deref() == Some(field)
                    && explicit_alias_of(select, alias.as_deref(), field) != Some(true)
            };
            code_order_of(ex, list, &own)?
        }
        None => None,
    };
    let code_appearance = match list.filter(|_| !plain) {
        Some(list) => code_appearance_of(ex, list)?,
        None => Vec::new(),
    };
    if let Some(f) = filter
        .iter()
        .find(|f| params.iter().any(|(n, _)| same_word(n, &f.param)))
    {
        return Err(unobserved(format!(
            "a dynamic list whose query has the parameter {}",
            f.param
        )));
    }
    let mut values = values;
    values.extend(filter_values);
    values.extend(schema_values);
    let std_selected: Vec<(&'static str, &'static str)> = if plain || aliased {
        Vec::new()
    } else {
        [
            ("Description", "Наименование"),
            ("Code", "Код"),
            ("ValueType", "ТипЗначения"),
        ]
        .into_iter()
        .filter(|(en, _)| {
            *en != "ValueType" || table.object.kind == MdKind::ChartOfCharacteristicTypes
        })
        .filter(|(_, ru)| {
            column_of(select, alias.as_deref(), ru).as_deref() == Some(*ru)
                && explicit_alias_of(select, alias.as_deref(), ru) != Some(true)
        })
        .collect()
    };
    let service_selected: Vec<&'static str> = if plain || aliased {
        Vec::new()
    } else {
        [
            "Ссылка",
            "ПометкаУдаления",
            "Родитель",
            "Предопределенный",
            "ВерсияДанных",
        ]
        .into_iter()
        .filter(|ru| {
            column_of(select, alias.as_deref(), ru).as_deref() == Some(*ru)
                && explicit_alias_of(select, alias.as_deref(), ru) != Some(true)
        })
        .collect()
    };
    let tree_no_expand = !plain
        && !aliased
        && table_representation(items, name) == Some("Tree")
        && table_text(form_text, name, "InitialTreeView").is_none_or(|v| v == "NoExpand")
        && table_text(form_text, name, "ShowRoot").is_none_or(|v| v != "false");
    let picture_path = super::rows::row_picture_path(form_text, name);
    let picture = picture_path
        .as_deref()
        .is_some_and(|t| t.ends_with(".DefaultPicture") || t.ends_with(".СтандартнаяКартинка"));
    let picture_field = if picture {
        None
    } else {
        picture_path
            .as_deref()
            .and_then(|t| t.split_once('.'))
            .filter(|(head, _)| same_word(head, name))
            .map(|(_, field)| field.to_string())
    };
    let mut l = ManualList {
        closed: Default::default(),
        auto_fill: !attr.no_auto_fill,
        unset,
        table,
        alias,
        query,
        prelude,
        list_params: if super::session::compat_code(cfg) > 80311 {
            keyless::list_params(attr.query_text.as_deref().unwrap_or_default())
        } else {
            Vec::new()
        },
        fo_disabled: Vec::new(),
        list_view: false,
        names: Vec::new(),
        columns: Vec::new(),
        shown: Vec::new(),
        always,
        folder_selected,
        service_selected,
        std_selected,
        by_column,
        items_hierarchy,
        ref_selected: ref_col.is_some(),
        picture,
        picture_field,
        connected: true,
        has_table,
        order: description.clone(),
        main_field_selected,
        description,
        description_std: false,
        code: code_col,
        std_shown: Vec::new(),
        rows_order,
        implicit_service,
        mark_selected,
        filter,
        own,
        virtual_table,
        params,
        values,
        fixed,
        group_field: None,
        aliased,
        hidden: Vec::new(),
        always_hidden: Vec::new(),
        code_restricted: Vec::new(),
        has_user_settings: has_user_settings(attr),
        server_state_items: attr.server_state_items,
        bsl_changes: list.map(crate::items::list_changes_delta).unwrap_or(0),
        required: set_by_code.0.clone(),
        text_changed: set_by_code.1,
        extra: Vec::new(),
        on_get: None,
        settings_filter: None,
        code_filter: super::query::CodeFilter::default(),
        filter_conds: Vec::new(),
        settings_unused: Vec::new(),
        settings_groups: Vec::new(),
        fixed_unused,
        filter_groups,
        code_order,
        form_order: None,
        closed_order: Vec::new(),
        code_appearance,
        tree_no_expand,
        folders_unfiltered: false,
        order_column: attr.order_items.first().map(|(_, f, _)| f.clone()),
        owner,
        query_numbers: implicit_service && query_numbering(cfg),
        old_compat: query_numbering(cfg),
        has_order: !attr.order_items.is_empty(),
        main: attr.main,
        stored: None,
        implicit_named,
        owner_column,
    };
    if let Some(list) = list {
        let design = attr
            .list_settings
            .iter()
            .filter(|s| s.name == "filter")
            .map(|s| s.xml.matches("<dcsset:item ").count())
            .sum::<usize>();
        any_filter |= design > 0;
        if !any_filter && crate::items::list_settings_changed(list) {
            let f = super::query::list_code_filter(ex, list, &[])?;
            any_filter =
                f.base.nodes(None).is_empty() && !f.base.nodes(f.user_filter.as_ref()).is_empty();
        }
        let items = (|| -> Result<Vec<bsl_vm::Value>, bsl_vm::Exception> {
            let c = ex.get_member(list, "КомпоновщикНастроек")?;
            let st = ex.get_member(&c, "Настройки")?;
            let f = ex.get_member(&st, "Отбор")?;
            let items = ex.get_member(&f, "Элементы")?;
            let n = match ex.call_method(&items, "Количество", &mut [], true)? {
                bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
                _ => 0,
            };
            let mut out = Vec::new();
            for i in 0..n {
                out.push(ex.call_method(
                    &items,
                    "Получить",
                    &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                    true,
                )?);
            }
            Ok(out)
        })()
        .unwrap_or_default();
        let group_type = catalog_type_id("DataCompositionFilterItemGroup");
        if design == 0
            && !items.is_empty()
            && items
                .iter()
                .all(|it| group_type.is_some_and(|t| it.type_id() == t))
        {
            for it in &items {
                match unused_filter_group(ex, it) {
                    Ok(g) => l.settings_groups.push(g),
                    Err(QueryError::Unobserved(_)) => any_filter = true,
                    Err(e) => return Err(e),
                }
            }
        }
        let unused = if any_filter || !l.settings_groups.is_empty() {
            None
        } else if design == 0 && !items.is_empty() {
            let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
            let c = ex.get_member(list, "КомпоновщикНастроек").map_err(code)?;
            let st = ex.get_member(&c, "Настройки").map_err(code)?;
            let f = ex.get_member(&st, "Отбор").map_err(code)?;
            match unused_filter_items(ex, &f) {
                Err(QueryError::Unobserved(_)) => {
                    any_filter = true;
                    None
                }
                other => other?,
            }
        } else {
            None
        };
        if let Some(u) = unused {
            l.settings_unused = u;
        } else if any_filter || design > 0 && !items.is_empty() || items.len() > 1 {
            any_filter |= l.settings_groups.is_empty();
        } else if let ([item], true) = (items.as_slice(), l.settings_groups.is_empty()) {
            'simple: {
                let enum_name = |v: &bsl_vm::Value| {
                    v.as_object()
                        .and_then(|o| o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>())
                        .map(bsl_stdlib::enums::EnumValue::name_en)
                        .unwrap_or("")
                        .to_string()
                };
                let catalog = platform_catalog::catalog();
                let comparison_type =
                    catalog.find_type("DataCompositionFilterItem").or_else(|| {
                        catalog.find_type(&bsl_prim::fold_name("DataCompositionFilterItem"))
                    });
                if !comparison_type.is_some_and(|t| item.type_id() == bsl_vm::TypeId::of_catalog(t))
                {
                    any_filter = true;
                    break 'simple;
                }
                let member =
                    |ex: &mut bsl_vm::Execution, n: &str| ex.get_member(item, n).map_err(code_err);
                let left = member(ex, "ЛевоеЗначение")?;
                let field = match ex.call_global("Строка", &mut [bsl_vm::Arg::Val(left)]) {
                    Ok(bsl_vm::Value::String(s)) => s.to_string_lossy(),
                    _ => String::new(),
                };
                let comparison = enum_name(&member(ex, "ВидСравнения")?);
                let mode = enum_name(&member(ex, "РежимОтображения")?);
                let used = matches!(member(ex, "Использование")?, bsl_vm::Value::Bool(true));
                let user_id = match member(ex, "ИдентификаторПользовательскойНастройки")?
                {
                    bsl_vm::Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                };
                let column =
                    column_of(select, l.alias.as_deref(), &field).filter(|c| same_word(c, &field));
                match (
                    comparison.as_str(),
                    mode.as_str(),
                    used,
                    user_id.is_empty(),
                    column,
                ) {
                    ("NotFilled", "Normal", true, false, Some(c)) => {
                        l.settings_filter = Some(SettingsFilter {
                            column: c,
                            comparison,
                            user_setting_id: user_id,
                        });
                    }
                    _ => any_filter = true,
                }
            }
        }
        'filter: {
            if !any_filter {
                break 'filter;
            }
            let f = super::query::list_code_filter(ex, list, &[])?;
            let nodes = f.base.nodes(f.user_filter.as_ref());
            if nodes.is_empty() && f.fixed_nodes.is_empty() {
                l.code_filter = f;
                break 'filter;
            }
            let main = attr.main_table.as_deref().ok_or_else(|| {
                unobserved("the filter the code set to a dynamic list without a main table")
            })?;
            let mut t = main_table(cfg, main)?;
            t.closed = closed_names(ex, &t, &l.prelude, &l.query)?;
            let mut params = Vec::new();
            let alias = l.alias.clone();
            let column = |path: &str| -> Result<(String, String), QueryError> {
                let (first, rest) = path.split_at(path.find('.').unwrap_or(path.len()));
                let field = field_of_column(select, alias.as_deref(), first).or_else(|| {
                    let other = standard_pair(&t, first)?;
                    field_of_column(select, alias.as_deref(), other)
                });
                if field.is_none()
                    && rest.is_empty()
                    && let Some(e) = expression_of_column(select, first)
                {
                    return Ok((first.to_string(), e));
                }
                let named = |n: &str| query_has_column(&l.query, n);
                if field.is_none() && (named(first) || standard_pair(&t, first).is_some_and(named))
                {
                    return Err(unobserved(format!(
                        "the filter of a dynamic list by the column {path} its query computes"
                    )));
                }
                let field = field.or_else(|| {
                    let standard = t
                        .standard
                        .iter()
                        .find(|(en, ru)| same_word(en, first) || same_word(ru, first));
                    let own = || t.object.children.iter().find(|c| same_word(&c.name, first));
                    (standard.map(|(_, ru)| ru.to_string())).or_else(|| Some(own()?.name.clone()))
                });
                let field = field.ok_or_else(|| {
                        unobserved(format!(
                            "the filter the code set to a dynamic list by {path}, not a field of its main table"
                        ))
                })?;
                let col = match &alias {
                    Some(a) => format!("{a}.{field}{rest}"),
                    None => format!("{field}{rest}"),
                };
                Ok((format!("{field}{rest}"), col))
            };
            let mut conds = Vec::new();
            let read = !known_off(ex, cfg, t.object, Some(list));
            for nodes in [&nodes, &f.fixed_nodes].into_iter().filter(|_| read) {
                let field_of = |path: &str| Some(column(path).ok()?.0);
                let nodes = super::closed_columns::open_filter(ex, &t, nodes, &field_of)?;
                conds.extend(super::rows::filter_conditions(
                    ex,
                    &t,
                    &nodes,
                    &mut params,
                    &column,
                )?);
            }
            l.filter.clear();
            l.filter_groups.clear();
            l.fixed_unused.clear();
            l.settings_filter = None;
            l.settings_unused.clear();
            l.settings_groups.clear();
            l.filter_conds = conds;
            l.values.extend(params);
            l.code_filter = f;
        }
    }
    if !plain && l.code_order.is_none() {
        let o = super::dlist_order::of_description(attr, &[]);
        let items: Vec<CodeOrderItem> = (o.shown.iter().chain(&o.hidden))
            .filter_map(|(f, desc)| {
                Some(CodeOrderItem {
                    field: field_of_column(select, l.alias.as_deref(), f)?,
                    desc: *desc,
                    used: true,
                    view_mode: String::new(),
                })
            })
            .collect();
        let default = matches!(items.as_slice(), [one] if one.field == l.order && !one.desc);
        if !items.is_empty() && !default {
            l.form_order = Some(CodeOrder {
                items,
                user_setting_id: String::new(),
                folders_first: false,
            });
        }
    }
    if let Some(list) = list {
        let props = (|| -> Result<Vec<(String, bsl_vm::Value)>, bsl_vm::Exception> {
            let c = ex.get_member(list, "КомпоновщикНастроек")?;
            let st = ex.get_member(&c, "Настройки")?;
            let p = ex.get_member(&st, "ДополнительныеСвойства")?;
            let bsl_vm::Value::Object(o) = &p else {
                return Ok(Vec::new());
            };
            let mut out = Vec::new();
            for n in crate::data::property_names(ex, o)? {
                let v = ex.get_member(&p, &n)?;
                out.push((n, v));
            }
            Ok(out)
        })()
        .unwrap_or_default();
        if l.aliased {
            for (n, v) in props {
                let x = ex
                    .call_global("XMLТипЗнч", &mut [bsl_vm::Arg::Val(v.clone())])
                    .map_err(code_err)?;
                let tname = match ex.get_member(&x, "ИмяТипа").map_err(code_err)? {
                    bsl_vm::Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                };
                if !["dateTime", "string", "decimal", "boolean"].contains(&tname.as_str()) {
                    return Err(unobserved(format!(
                        "the additional property {n} of the settings of a dynamic list of the type {tname}"
                    )));
                }
                let text = match ex
                    .call_global("XMLСтрока", &mut [bsl_vm::Arg::Val(v)])
                    .map_err(code_err)?
                {
                    bsl_vm::Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                };
                l.extra.push((n, format!("xs:{tname}"), text));
            }
        }
    }
    let (rq, added) = rows_query_with_added(&l);
    let added = if l.aliased { 0 } else { added };
    let mut typed = l.values.clone();
    typed.extend(l.unset.iter().cloned());
    let cols = query_columns(ex, &rq, &typed, has_allowed)?;
    let n = match ex
        .call_method(&cols, "Количество", &mut [], true)
        .map_err(code_err)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut types = Vec::new();
    for i in added..n {
        let c = ex
            .call_method(
                &cols,
                "Получить",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                true,
            )
            .map_err(code_err)?;
        let cname = match ex.get_member(&c, "Имя").map_err(code_err)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        let ty = ex.get_member(&c, "ТипЗначения").map_err(code_err)?;
        l.names.push(cname);
        types.push(ty);
    }
    fn walk(items: &[form_model::Item], under_unseen: bool, out: &mut Vec<(String, bool)>) {
        for it in items {
            let unseen = under_unseen || it.props.user_visible_common == Some(false);
            if let Some(p) = &it.props.data_path {
                out.push((p.clone(), unseen || it.props.visible == Some(false)));
            }
            walk(&it.children, unseen, out);
        }
    }
    let mut paths = Vec::new();
    walk(items, false, &mut paths);
    for (p, hidden) in paths {
        let Some(rest) = p.strip_prefix(name).and_then(|r| r.strip_prefix('.')) else {
            continue;
        };
        let field = rest.split('.').next().unwrap_or(rest);
        if rest != field {
            return Err(unobserved(format!("the field {rest} of a dynamic list")));
        }
        if let Some(pairs) = &l.by_column {
            let column = pairs
                .iter()
                .find(|(_, en, _)| *en == field)
                .map(|(c, ..)| c.clone())
                .or_else(|| l.names.iter().find(|c| same_word(c, field)).cloned())
                .ok_or_else(|| {
                    unobserved(format!(
                        "the field {field} of a dynamic list with a query of its own that is not a column of its query"
                    ))
                })?;
            if !l.shown.contains(&column) {
                l.shown.push(column.clone());
                if hidden {
                    l.hidden.push(column);
                }
            }
            continue;
        }
        if l.aliased
            && ["Description", "Code", "Ref", "DeletionMark", "Predefined"].contains(&field)
        {
            return Err(unobserved(format!(
                "a dynamic list whose query names its fields with КАК that shows the standard field {field}"
            )));
        }
        if plain && !l.aliased {
            if field == "Description" {
                if l.description != "Наименование" {
                    return Err(unobserved(
                        "a dynamic list that shows Description of a query that selects the description under \
                         another name",
                    ));
                }
                l.description_std = true;
                if !l.shown.contains(&l.description) {
                    l.shown.push(l.description.clone());
                }
                continue;
            }
            if let Some((en, ru)) = [("Code", "Код"), ("Ref", "Ссылка"), ("Owner", "Владелец")]
                .into_iter()
                .find(|(en, _)| field == *en)
            {
                let column = match en {
                    "Code" => l.code.clone(),
                    "Owner" => (l.owner.clone())
                        .filter(|c| !l.implicit_named && l.names.iter().any(|n| n == c)),
                    _ => l.ref_selected.then(|| "Ссылка".to_string()),
                };
                if column.as_deref() != Some(ru) {
                    return Err(unobserved(format!(
                        "a dynamic list that shows {en} of a query that does not select it under the name {ru}"
                    )));
                }
                if !l.std_shown.iter().any(|(c, _, _)| c == ru) {
                    l.std_shown.push((ru.to_string(), en, ru));
                }
                if !l.shown.iter().any(|c| c == ru) {
                    l.shown.push(ru.to_string());
                    if hidden {
                        l.hidden.push(ru.to_string());
                    }
                }
                continue;
            }
            if (l.description == "Наименование"
                && same_word(field, &l.description)
                && !l.implicit_named)
                || PLAIN_SERVICE.iter().any(|(_, ru)| same_word(field, ru))
            {
                return Err(unobserved(format!(
                    "a dynamic list of a catalog without folders that shows {field} under the name of its column"
                )));
            }
        }
        if !plain
            && let Some((en, ru)) = [
                ("Description", "Наименование"),
                ("Code", "Код"),
                ("Ref", "Ссылка"),
                ("Predefined", "Предопределенный"),
                ("ValueType", "ТипЗначения"),
                ("IsFolder", "ЭтоГруппа"),
            ]
            .into_iter()
            .find(|(en, _)| field == *en)
        {
            let column = match en {
                "Description" => Some(l.description.clone()),
                "Code" => l.code.clone(),
                "Predefined" => l
                    .service_selected
                    .contains(&"Предопределенный")
                    .then(|| "Предопределенный".to_string()),
                "ValueType" => l
                    .std_selected
                    .iter()
                    .any(|(en, _)| *en == "ValueType")
                    .then(|| "ТипЗначения".to_string()),
                "IsFolder" => l.folder_selected.then(|| "ЭтоГруппа".to_string()),
                _ => l.ref_selected.then(|| "Ссылка".to_string()),
            };
            if column.as_deref() != Some(ru) {
                return Err(unobserved(format!(
                    "a dynamic list that shows {en} of a query that does not select it under the name {ru}"
                )));
            }
            if en == "IsFolder" && !l.always.iter().any(|f| f == "IsFolder") {
                return Err(unobserved(
                    "a dynamic list that shows IsFolder not used always",
                ));
            }
            if !l.std_shown.iter().any(|(c, _, _)| c == ru) {
                l.std_shown.push((ru.to_string(), en, ru));
            }
            if !l.shown.iter().any(|c| c == ru) {
                l.shown.push(ru.to_string());
            }
            continue;
        }
        let Some(c) = l.names.iter().find(|c| same_word(c, field)) else {
            if l.text_changed {
                continue;
            }
            return Err(unobserved(format!(
                "the field {field} of a dynamic list with a query of its own that is not a column of its query"
            )));
        };
        if !l.shown.contains(c) {
            l.shown.push(c.clone());
            if hidden {
                l.hidden.push(c.clone());
            }
        }
    }
    if l.aliased {
        if !l.shown.contains(&l.description) {
            l.aliased = false;
            l.implicit_named = false;
            l.by_column = Some(Vec::new());
        }
    }
    if l.aliased {
        let mut always = Vec::new();
        for f in &l.always {
            if let Some(c) = l.shown.iter().find(|c| same_word(c, f)) {
                if l.hidden.contains(c)
                    && *c != l.description
                    && !MANUAL_SERVICE.iter().any(|(_, ru)| ru == c)
                {
                    l.always_hidden.push(c.clone());
                }
                continue;
            }
            let Some(c) = l.names.iter().find(|c| same_word(c, f)) else {
                if l.text_changed || l.required.iter().any(|r| same_word(r, f)) {
                    continue;
                }
                return Err(unobserved(format!(
                    "the field {f} of a dynamic list used always that is not a column of its query"
                )));
            };
            if c == "ЭтоГруппа" && l.table.hierarchical && l.names.iter().any(|n| n == "Родитель")
            {
                continue;
            }
            if c == "Родитель"
                && l.table.hierarchical
                && table_representation(items, name) == Some("List")
            {
                always.push(c.clone());
                continue;
            }
            if MANUAL_SERVICE.iter().any(|(_, ru)| ru == c)
                || c == "ВерсияДанных"
                || c == "Предопределенный"
            {
                return Err(unobserved(format!(
                    "the service field {c} of a dynamic list whose query names its fields with КАК used always"
                )));
            }
            always.push(c.clone());
        }
        l.always = always;
        if let Some(c) = l.shown.iter().find(|c| {
            [
                "ПометкаУдаления",
                "Предопределенный",
                "Родитель",
                "ЭтоГруппа",
                "ВерсияДанных",
            ]
            .contains(&c.as_str())
                && !l.hidden.contains(c)
        }) {
            return Err(unobserved(format!(
                "a dynamic list whose query names its fields with КАК that shows {c}"
            )));
        }
        if let Some(r) = list.and_then(crate::items::list_restrictions)
            && r.iter().any(|f| !f.is_empty())
        {
            let norm = |v: &Vec<String>| {
                let mut out: Vec<String> = Vec::new();
                for f in v {
                    let Some(c) = l.names.iter().find(|c| same_word(c, f)) else {
                        return Err(unobserved(format!(
                            "the restriction of the use of the field {f} of a dynamic list that is not a column of \
                             its query"
                        )));
                    };
                    if !out.contains(c) {
                        out.push(c.clone());
                    }
                }
                out.sort_by_key(|n| collation_key(n));
                Ok(out)
            };
            let [g, o, f] = &r;
            let (g, o, f) = (norm(g)?, norm(o)?, norm(f)?);
            if g != o || o != f {
                return Err(unobserved(
                    "restrictions of the use of the fields of a dynamic list other than the same fields in grouping, \
                     order and filter",
                ));
            }
            l.code_restricted = g;
        }
    } else if plain {
        if l.has_table
            && l.by_column.is_none()
            && !l.description_std
            && !l.implicit_named
            && !(l.description != "Наименование" && l.shown.contains(&l.description))
        {
            return Err(unobserved(
                "a dynamic list of a catalog without folders that does not show Description",
            ));
        }
        let mut always = Vec::new();
        for f in &l.always {
            if l.std_shown.iter().any(|(_, en, _)| en == f) {
                continue;
            }
            let Some(c) = l.names.iter().find(|c| same_word(c, f)) else {
                if l.text_changed || l.required.iter().any(|r| same_word(r, f)) {
                    continue;
                }
                return Err(unobserved(format!(
                    "the field {f} of a dynamic list used always that is not a column of its query"
                )));
            };
            if l.shown.contains(c) && l.required.iter().any(|r| same_word(r, f)) {
                continue;
            }
            if l.shown.contains(c) || PLAIN_SERVICE.iter().any(|(_, ru)| ru == c) {
                return Err(unobserved(format!(
                    "the field {f} of a dynamic list used always and shown"
                )));
            }
            always.push(c.clone());
        }
        l.always = always;
    }
    let hierarchical_view = table_representation(items, name) != Some("List");
    l.list_view = !hierarchical_view;
    let folders_on_top = !matches!(
        l.table.object.prop("FoldersOnTop"),
        Some(MdValue::Bool(false))
    );
    if let Some(o) = &mut l.code_order
        && hierarchical_view
        && folders_on_top
        && !l.items_hierarchy
    {
        let folder_used = l.shown.iter().any(|c| c == "ЭтоГруппа")
            || l.always.iter().any(|c| c == "IsFolder" || c == "ЭтоГруппа");
        if !folder_used {
            return Err(unobserved(
                "the order the code set to a dynamic list with a query of its own of a hierarchy of folders shown \
                 hierarchically without ЭтоГруппа among its used fields",
            ));
        }
        o.folders_first = true;
    }
    if let Some(o) = &mut l.form_order {
        o.folders_first = hierarchical_view && !l.items_hierarchy;
    }
    l.folders_unfiltered = !plain && hierarchical_view && !l.items_hierarchy;
    if let Some(gf) = raw_group_field {
        let Some(c) = l.names.iter().find(|c| same_word(c, &gf)) else {
            return Err(unobserved(format!(
                "the grouping field {gf} of a dynamic list that is not a column of its query"
            )));
        };
        l.group_field = Some(c.clone());
    }
    if l.text_changed {
        let named = |f: &String| l.names.iter().any(|c| same_word(c, f));
        let standard = |f: &String| l.table.standard.iter().any(|(en, _)| *en == f.as_str());
        l.always.retain(|f| named(f) || standard(f));
    }
    for (c, ty) in l.names.clone().into_iter().zip(types) {
        if c == l.description
            || l.shown.contains(&c)
            || l.always.contains(&c)
            || l.group_field.as_deref() == Some(c.as_str())
            || l.picture_field.as_deref() == Some(c.as_str())
        {
            let ty = md_type(ex, &ty)?;
            l.columns.push((c, ty));
        }
    }
    if l.aliased
        && let Some(c) = l
            .rows_order
            .iter()
            .filter_map(|(f, _)| column_of(select, l.alias.as_deref(), f))
            .find(|c| l.columns.iter().any(|(n, t)| n == c && unlimited_string(t)))
    {
        return Err(unobserved(format!(
            "a dynamic list whose query names its fields with КАК ordered by the string of unlimited length {c}"
        )));
    }
    if let Some(ev) = table_event(items, name, "OnGetDataAtServer") {
        if !l.aliased {
            return Err(unobserved(
                "the event OnGetDataAtServer of a table of a dynamic list with a query of its own",
            ));
        }
        l.on_get = Some(ev);
    }
    l.closed = super::closed_columns::closed(ex, &(l.prelude.clone() + &l.query))?;
    if closed_main(ex, l.table.object) {
        l.order.clear();
        l.table.order = "";
        l.table.order_fields = &[];
        l.closed = l
            .closed
            .and(&super::closed_columns::of_object(ex, l.table.object));
    }
    let of_table = super::closed_columns::of_object(ex, l.table.object);
    if of_table.has(Some("Owner"), "Владелец") {
        let names = ["Owner", "Владелец"].map(bsl_prim::fold_name);
        l.table.closed = super::rights::ClosedFields::of(names.into_iter().collect());
    }
    if !l.filter.is_empty()
        && let Some(main) = attr.main_table.as_deref()
    {
        let mut t = main_table(cfg, main)?;
        t.closed = closed_names(ex, &t, &l.prelude, &l.query)?;
        l.filter.retain(|f| !t.closes_path(&f.path));
    }
    l.closed_order = closed_order(ex, &l)?;
    let ordered = l.rows_order.len();
    l.rows_order.retain(|(f, _)| !l.closed_order.contains(f));
    if ordered > 0 && l.rows_order.is_empty() {
        let by = field_of_column(select, l.alias.as_deref(), &l.description);
        l.rows_order.extend(by.map(|f| (f, false)));
    }
    l.group_field.take_if(|c| l.closed.has(None, c));
    l.settings_filter.take_if(|f| l.closed.has(None, &f.column));
    for a in &mut l.code_appearance {
        if l.closed.has(None, &a.left) {
            a.right = AppearanceRight::Any;
        }
    }
    let filtered =
        !l.filter.is_empty() || !l.filter_conds.is_empty() || l.settings_filter.is_some();
    let of_filter = |name: &str| {
        let name = bsl_prim::fold_name(name);
        let number = name.strip_prefix('п');
        number.is_some_and(|n| {
            n.is_empty() || !n.starts_with('0') && n.parse::<u32>().is_ok_and(|n| n > 1)
        })
    };
    if let Some((name, _)) = l.unset.iter().find(|(n, _)| filtered && of_filter(n)) {
        return Err(unobserved(format!(
            "the parameter {name} without a value of the query of a dynamic list with a filter"
        )));
    }
    Ok(l)
}

fn closed_names(
    ex: &mut bsl_vm::Execution,
    t: &MainTable,
    prelude: &str,
    query: &str,
) -> Result<super::rights::ClosedFields, QueryError> {
    let own = super::closed_columns::of_object(ex, t.object).without(|name| {
        query_has_column(query, name)
            || standard_pair(t, name).is_some_and(|n| query_has_column(query, n))
    });
    let columns = super::closed_columns::closed(ex, &format!("{prelude}{query}"))?;
    Ok(own.and(&columns))
}

fn closed_order(ex: &mut bsl_vm::Execution, l: &ManualList) -> Result<Vec<String>, QueryError> {
    let of_rows = l.rows_order.iter().map(|(f, _)| f);
    let orders = l.code_order.iter().chain(&l.form_order);
    let fields = of_rows.chain(orders.flat_map(|o| o.items.iter().map(|it| &it.field)));
    let own = super::closed_columns::of_object(ex, l.table.object);
    let mut out = Vec::new();
    for field in fields {
        if own.has(None, field) || super::closed_columns::closes(ex, &l.table, field)? {
            out.push(field.clone());
        }
    }
    Ok(out)
}

pub(crate) fn single_group_field(attr: &ListAttr) -> Result<Option<String>, QueryError> {
    if attr.group_items.is_empty() {
        return Ok(None);
    }
    let [g] = attr.group_items.as_slice() else {
        return Err(unobserved(
            "a dynamic list with more than one top-level grouping item",
        ));
    };
    if !g.used || g.has_children {
        return Err(unobserved(
            "a dynamic list with an unused or nested grouping item",
        ));
    }
    let [(ty, field, group_type, period_add, item_used)] = g.fields.as_slice() else {
        return Err(unobserved(
            "a dynamic list grouping with a number of fields other than one",
        ));
    };
    if ty != "GroupItemField"
        || !*item_used
        || group_type != "Items"
        || period_add != "None"
        || field.is_empty()
    {
        return Err(unobserved(format!(
            "the grouping item {ty} ({group_type}/{period_add}) of a dynamic list"
        )));
    }
    Ok(Some(field.clone()))
}

pub(crate) fn with_own_query(
    ex: &mut bsl_vm::Execution,
    t: &mut MainTable,
    attr: &ListAttr,
) -> Result<(), QueryError> {
    t.closed = super::closed_columns::of_object(ex, t.object);
    if closed_main(ex, t.object) {
        t.order = "";
        t.order_fields = &[];
    }
    if !attr.table_own {
        return Ok(());
    }
    let query = attr.named_query().unwrap_or_default();
    let (prelude, main) = split_batch(&query)?;
    let batch_tokens = words(&strip_query_comments(&query));
    let clean = strip_query_comments(&main);
    let tokens = words(&clean);
    let Some((mods, after_select)) = split_select_header(&clean) else {
        return Err(unobserved(
            "a list of a document, journal or register whose query does not start with ВЫБРАТЬ",
        ));
    };
    if mods.top.is_some() {
        return Err(unobserved(
            "a list of a document, journal or register whose query has ПЕРВЫЕ",
        ));
    }
    let has_allowed = mods.allowed;
    let tail_tokens = &tokens[mods.consumed_tokens.min(tokens.len())..];
    if let Some(w) = refused_word(tail_tokens) {
        return Err(unobserved(format!(
            "a list of a document, journal or register whose query has {w}"
        )));
    }
    let mut param_names: Vec<String> = Vec::new();
    for w in batch_tokens.windows(2) {
        if w[0] == "&" && is_ident(&w[1]) && !param_names.iter().any(|p| same_word(p, &w[1])) {
            param_names.push(w[1].clone());
        }
    }
    let mut params: Vec<(String, bsl_vm::Value)> = Vec::new();
    for p in &param_names {
        let set = attr
            .code_values
            .iter()
            .find(|(n, _)| same_word(n, p))
            .map(|(_, v)| v.clone())
            .filter(|v| {
                matches!(
                    v,
                    bsl_vm::Value::Bool(_)
                        | bsl_vm::Value::Number(_)
                        | bsl_vm::Value::String(_)
                        | bsl_vm::Value::Date(_)
                )
            });
        let kept = match set {
            Some(v) => Some(v),
            None => match attr.schema_params.iter().find(|sp| same_word(&sp.name, p)) {
                Some(sp) => schema_param_value(ex, sp).ok().flatten(),
                None => None,
            },
        };
        params.push((p.clone(), kept.unwrap_or(bsl_vm::Value::Undefined)));
    }
    let (kind_ru, kind_en) = match t.object.kind {
        MdKind::DocumentJournal => ("ЖурналДокументов", "DocumentJournal"),
        MdKind::InformationRegister => ("РегистрСведений", "InformationRegister"),
        MdKind::AccumulationRegister => ("РегистрНакопления", "AccumulationRegister"),
        MdKind::AccountingRegister => ("РегистрБухгалтерии", "AccountingRegister"),
        MdKind::Task => ("Задача", "Task"),
        MdKind::Document => ("Документ", "Document"),
        MdKind::BusinessProcess => ("БизнесПроцесс", "BusinessProcess"),
        other => {
            return Err(unobserved(format!(
                "a list with a query of its own whose main table is {other:?}"
            )));
        }
    };
    let vt: &[&str] = if t.by_executive.is_some() {
        &["ЗадачиПоИсполнителю", "TasksByExecutive"]
    } else {
        &[]
    };
    let first = |kind: &str| {
        (t.object.kind == MdKind::InformationRegister && vt.is_empty())
            .then(|| first_table(&tokens, kind, &t.object.name))
            .flatten()
    };
    let alias = catalog_table_vt(&tokens, kind_ru, &t.object.name, vt)
        .or_else(|| catalog_table_vt(&tokens, kind_en, &t.object.name, vt))
        .or_else(|| first(kind_ru))
        .or_else(|| first(kind_en))
        .ok_or_else(|| {
            unobserved(format!(
                "a list whose query reads its main table {kind_ru}.{} not once under an alias",
                t.object.name
            ))
        })?;
    let qual = |f: &str| match &alias {
        Some(a) => format!("{a}.{f}"),
        None => f.to_string(),
    };
    let select = selection(&tokens);
    let (clean_after_select, nested_tables) = if mods.distinct {
        (after_select.to_string(), Vec::new())
    } else {
        strip_nested_tables(after_select, alias.as_deref(), &sections_of(t.object))
    };
    let inner_prefix = mods.inner_prefix();
    let inner_base = format!("{inner_prefix}{clean_after_select}");
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let unset: Vec<String> = params
        .iter()
        .filter(|(_, v)| matches!(v, bsl_vm::Value::Undefined))
        .map(|(n, _)| n.clone())
        .collect();
    let typed = optional::for_types(&inner_base, &unset);
    let probe = format!(
        "{prelude}ВЫБРАТЬ {}ПЕРВЫЕ 0 * ИЗ ({typed}) КАК _П",
        if has_allowed {
            "РАЗРЕШЕННЫЕ "
        } else {
            ""
        }
    );
    let cols = query_columns(ex, &probe, &params, has_allowed)?;
    let n = match ex
        .call_method(&cols, "Количество", &mut [], true)
        .map_err(code)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut orig_cols: Vec<(String, bsl_vm::Value)> = Vec::with_capacity(n);
    for i in 0..n {
        let c = ex
            .call_method(
                &cols,
                "Получить",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let name = match ex.get_member(&c, "Имя").map_err(code)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        let ty = ex.get_member(&c, "ТипЗначения").map_err(code)?;
        orig_cols.push((name, ty));
    }

    let mut taken: Vec<String> = orig_cols
        .iter()
        .map(|(n, _)| n.clone())
        .chain(nested_tables.iter().cloned())
        .collect();
    let mut add_select: Vec<String> = Vec::new();
    let mut added_source_cols: Vec<(Option<&'static str>, String)> = Vec::new();

    let mut resolve_role =
        |std_en: Option<&'static str>, std_ru: &str, in_source: bool| -> OwnRoleField {
            let found = column_of(select, alias.as_deref(), std_ru)
                .map(|c| (c, explicit_alias_of(select, alias.as_deref(), std_ru)))
                .or_else(|| {
                    std_en.and_then(|en| {
                        column_of(select, alias.as_deref(), en)
                            .map(|c| (c, explicit_alias_of(select, alias.as_deref(), en)))
                    })
                });
            if let Some((col, explicit)) = found {
                let (en, ru) = match (explicit, std_en) {
                    (Some(false), Some(en)) => (en.to_string(), std_ru.to_string()),
                    _ => (col.clone(), col.clone()),
                };
                let col = orig_cols
                    .iter()
                    .find(|(n, _)| same_word(n, &col))
                    .map_or(col, |(n, _)| n.clone());
                return OwnRoleField {
                    col: col.clone(),
                    attr: Some(col),
                    en,
                    ru,
                };
            }
            if !taken.iter().any(|x| same_word(x, std_ru)) {
                taken.push(std_ru.to_string());
                add_select.push(format!("{} КАК {std_ru}", qual(std_ru)));
                if in_source {
                    added_source_cols.push((std_en, std_ru.to_string()));
                }
                return OwnRoleField {
                    col: std_ru.to_string(),
                    attr: Some(std_ru.to_string()),
                    en: std_en.unwrap_or(std_ru).to_string(),
                    ru: std_ru.to_string(),
                };
            }
            let mut internal = format!("__{std_ru}");
            let mut idx = 1usize;
            while taken.iter().any(|x| same_word(x, &internal)) {
                internal = format!("__{std_ru}{idx}");
                idx += 1;
            }
            taken.push(internal.clone());
            add_select.push(format!("{} КАК {internal}", qual(std_ru)));
            OwnRoleField {
                col: internal,
                attr: None,
                en: std_en.unwrap_or(std_ru).to_string(),
                ru: std_ru.to_string(),
            }
        };

    let mut meta = OwnQueryMeta {
        allowed: has_allowed,
        param_names,
        auto_fill: !attr.no_auto_fill,
        ..Default::default()
    };

    match t.object.kind {
        MdKind::Task => {
            meta.key = Some(resolve_role(Some("Ref"), "Ссылка", true));
            if t.by_executive.is_none() {
                meta.marked = Some(resolve_role(Some("DeletionMark"), "ПометкаУдаления", true));
            }
            meta.period = Some(resolve_role(Some("Date"), "Дата", true));
            if t.by_executive.is_none() && num_prop(t.object, "DescriptionLength") > 0 {
                meta.main_field = Some(resolve_role(Some("Description"), "Наименование", true));
            }
        }
        MdKind::Document | MdKind::BusinessProcess => {
            meta.key = Some(resolve_role(Some("Ref"), "Ссылка", true));
            meta.marked = Some(resolve_role(Some("DeletionMark"), "ПометкаУдаления", true));
            meta.period = Some(resolve_role(Some("Date"), "Дата", true));
            if t.object.kind == MdKind::Document {
                meta.posted = Some(resolve_role(Some("Posted"), "Проведен", true));
            } else {
                let started = resolve_role(Some("Started"), "Стартован", false).col;
                let completed = resolve_role(Some("Completed"), "Завершен", false).col;
                meta.state_cols = Some((started, completed));
            }
            if num_prop(t.object, "NumberLength") > 0 {
                meta.main_field = Some(resolve_role(Some("Number"), "Номер", true));
            }
        }
        MdKind::DocumentJournal => {
            let key = resolve_role(Some("Ref"), "Ссылка", true);
            meta.owner = Some(key.clone());
            meta.key = Some(key);
            meta.marked = Some(resolve_role(Some("DeletionMark"), "ПометкаУдаления", true));
            meta.period = Some(resolve_role(Some("Date"), "Дата", true));
            meta.posted = Some(resolve_role(Some("Posted"), "Проведен", true));
            let has_num = journal_documents_has_number(t.object, &orig_cols)
                || column_of(select, alias.as_deref(), "Номер").is_some();
            if has_num {
                meta.main_field = Some(resolve_role(Some("Number"), "Номер", true));
            }
        }
        MdKind::InformationRegister => {
            let periodic = text_prop(t.object, "InformationRegisterPeriodicity")
                .is_some_and(|p| p != "Nonperiodical");
            let subordinate =
                text_prop(t.object, "WriteMode").is_some_and(|m| m == "RecorderSubordinate");
            if periodic {
                let p = resolve_role(Some("Period"), "Период", true);
                meta.main_field = Some(p.clone());
                meta.period = Some(p);
            }
            if subordinate {
                let rec = resolve_role(Some("Recorder"), "Регистратор", true);
                meta.owner = Some(rec.clone());
                meta.registrator = Some(rec);
                let line = resolve_role(Some("LineNumber"), "НомерСтроки", true);
                meta.line_number_col = Some(line.col);
                let act = resolve_role(Some("Active"), "Активность", false);
                meta.active_col = Some(act.col);
            }
            let mut first_master: Option<OwnRoleField> = None;
            for dim in t
                .object
                .children
                .iter()
                .filter(|c| c.tag == ChildTag::Dimension)
            {
                let d = resolve_role(None, &dim.name, true);
                meta.dim_cols.push((dim.name.clone(), d.col.clone()));
                if !subordinate
                    && first_master.is_none()
                    && matches!(dim.prop("Master"), Some(MdValue::Bool(true)))
                {
                    first_master = Some(d);
                }
            }
            if !subordinate {
                meta.owner = first_master;
            }
        }
        MdKind::AccumulationRegister => {
            meta.period = Some(resolve_role(Some("Period"), "Период", true));
            let rec = resolve_role(Some("Recorder"), "Регистратор", true);
            meta.owner = Some(rec.clone());
            meta.main_field = Some(rec.clone());
            meta.registrator = Some(rec);
            let line = resolve_role(Some("LineNumber"), "НомерСтроки", true);
            meta.line_number_col = Some(line.col);
            let act = resolve_role(Some("Active"), "Активность", false);
            meta.active_col = Some(act.col);
            if matches!(t.object.prop("RegisterType"), Some(MdValue::Text(s)) if s == "Balance") {
                let rt = resolve_role(Some("RecordType"), "ВидДвижения", false);
                meta.record_type_col = Some(rt.col);
            }
        }
        MdKind::AccountingRegister => {
            if !t.records_with_ext_dims {
                meta.period = Some(resolve_role(Some("Period"), "Период", true));
                let rec = resolve_role(Some("Recorder"), "Регистратор", true);
                meta.owner = Some(rec.clone());
                meta.main_field = Some(rec.clone());
                meta.registrator = Some(rec);
            } else {
                let _ = resolve_role(Some("Recorder"), "Регистратор", true);
            }
            let line = resolve_role(Some("LineNumber"), "НомерСтроки", true);
            meta.line_number_col = Some(line.col);
            let act = resolve_role(Some("Active"), "Активность", false);
            meta.active_col = Some(act.col);
            let corr = bool_prop(t.object, "Correspondence");
            let has_coa = matches!(
                t.object.prop("ChartOfAccounts"),
                Some(MdValue::Ref(r)) if r.id.is_some() || !r.name.is_empty()
            );
            if !has_coa || !corr {
                let rt = resolve_role(Some("RecordType"), "ВидДвижения", false);
                meta.record_type_col = Some(rt.col);
            }
        }
        _ => {}
    }

    let std_list = t.standard.clone();
    let mut new_fields: Vec<ListField> = Vec::new();
    let mut next = t.fields.iter().map(|f| f.id).max().unwrap_or(0) + 1;
    let mut alloc_id = || {
        let id = next;
        next += 1;
        id
    };

    for (name, ty) in &orig_cols {
        let src_field = field_of_column(select, alias.as_deref(), name);
        let explicit = src_field
            .as_deref()
            .and_then(|f| explicit_alias_of(select, alias.as_deref(), f));
        if explicit == Some(false)
            && src_field
                .as_deref()
                .is_some_and(|f| same_word(f, "ВерсияДанных") || same_word(f, "DataVersion"))
        {
            continue;
        }
        let std_match = src_field.as_deref().and_then(|f| {
            std_list
                .iter()
                .find(|(en, ru)| same_word(f, ru) || same_word(f, en))
                .copied()
        });
        let std_pair = if explicit == Some(false) {
            std_match
        } else {
            None
        };
        meta.columns.push(OwnCol {
            name: std_pair.map_or_else(|| name.clone(), |(_, ru)| ru.to_string()),
            en: std_pair.map(|(en, _)| en),
        });
        if let Some((en, ru)) = std_pair {
            if let Some(existing) = t.fields.iter().find(|f| f.en == Some(en)) {
                new_fields.push(existing.clone());
            } else {
                new_fields.push(ListField {
                    id: alloc_id(),
                    en: Some(en),
                    ru: ru.to_string(),
                    always: false,
                });
            }
        } else {
            let id = t
                .fields
                .iter()
                .find(|f| f.en.is_none() && same_word(&f.ru, name))
                .map(|f| f.id)
                .unwrap_or_else(&mut alloc_id);
            new_fields.push(ListField {
                id,
                en: None,
                ru: name.clone(),
                always: false,
            });
            let is_std_or_version = std_match.is_some()
                || src_field
                    .as_deref()
                    .is_some_and(|f| same_word(f, "ВерсияДанных") || same_word(f, "DataVersion"));
            if is_std_or_version {
                if let Ok(td) = md_type(ex, ty) {
                    t.own_types.push((name.clone(), td));
                }
            } else {
                let td = md_type(ex, ty)?;
                if src_field.is_some() {
                    t.own_types.push((name.clone(), td));
                } else {
                    t.computed.push((name.clone(), td));
                }
            }
        }
    }
    for nt in &nested_tables {
        meta.columns.push(OwnCol {
            name: nt.clone(),
            en: None,
        });
    }
    for (en_opt, ru) in &added_source_cols {
        meta.columns.push(OwnCol {
            name: ru.clone(),
            en: *en_opt,
        });
        if let Some(en) = en_opt
            && !new_fields.iter().any(|f| f.en == Some(*en))
        {
            if let Some(existing) = t.fields.iter().find(|f| f.en == Some(*en)) {
                new_fields.push(existing.clone());
            } else {
                new_fields.push(ListField {
                    id: alloc_id(),
                    en: Some(*en),
                    ru: ru.clone(),
                    always: false,
                });
            }
        } else if en_opt.is_none() && !new_fields.iter().any(|f| same_word(&f.ru, ru)) {
            let id = t
                .fields
                .iter()
                .find(|f| same_word(&f.ru, ru))
                .map(|f| f.id)
                .unwrap_or_else(&mut alloc_id);
            new_fields.push(ListField {
                id,
                en: None,
                ru: ru.clone(),
                always: false,
            });
        }
    }
    t.fields = new_fields;
    let mut available_params = collect_own_query_params(
        ex,
        &batch_tokens,
        &format!("{prelude}{inner_base}"),
        &meta.param_names,
    );
    if let Some(ty) = &t.by_executive
        && let Some(p) = performer_param(ty, &tokens)
    {
        available_params.push(p);
        available_params.sort_by_key(|p| collation_key(&p.int_name));
    }
    t.own_virtual = available_params.iter().any(|p| p.is_vt_implicit);
    meta.available_params = available_params;
    let distinct = |t: &String| same_word(t, "РАЗЛИЧНЫЕ") || same_word(t, "DISTINCT");
    if !select.iter().any(distinct) {
        for f in described_filter_fields(attr) {
            let mine = t.object.children.iter().find(|c| c.name == f);
            let known = |x: &String| same_word(x, &f);
            if mine.is_none() || taken.iter().any(known) {
                continue;
            }
            let column = format!("__О_{f}");
            add_select.push(format!("{} КАК {column}", qual(&f)));
            taken.push(column.clone());
            meta.filter_only.push((f, column));
        }
    }
    let augmented = if add_select.is_empty() {
        inner_base
    } else {
        format!(
            "{inner_prefix} {},{clean_after_select}",
            add_select.join(", ")
        )
    };
    meta.exec_query = augmented;
    meta.gone = attr.gone.clone();
    meta.prelude = prelude;
    let read = format!("{}{}", meta.prelude, meta.exec_query);
    meta.closed = super::closed_columns::closed(ex, &read)?;
    t.own = Some(meta);
    t.own_query = Some(query);
    Ok(())
}

fn sections_of(o: &MdObject) -> Vec<&str> {
    (o.children.iter())
        .filter(|c| c.tag == ChildTag::TabularSection)
        .map(|c| c.name.as_str())
        .collect()
}

fn without_section_stars(query: &str, alias: Option<&str>, sections: &[&str]) -> String {
    let mut out = String::with_capacity(query.len());
    for (i, part) in query.split('"').enumerate() {
        if i > 0 {
            out.push('"');
        }
        let mut from = 0;
        for (at, _) in part.match_indices(".*") {
            let path = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
            let start = part[..at]
                .char_indices()
                .rev()
                .take_while(|(_, c)| path(*c))
                .last()
                .map_or(at, |(i, _)| i);
            let section = match alias {
                Some(a) => part[start..at]
                    .split_once('.')
                    .filter(|(t, _)| same_word(t, a))
                    .map(|(_, s)| s),
                None => Some(&part[start..at]),
            };
            if i % 2 == 0 && section.is_some_and(|s| sections.iter().any(|x| same_word(x, s))) {
                out.push_str(&part[from..at]);
                from = at + ".*".len();
            }
        }
        out.push_str(&part[from..]);
    }
    out
}

fn whole_section(item: &[String], alias: Option<&str>, sections: &[&str]) -> Option<String> {
    let path = match (alias, item) {
        (Some(a), [t, dot, rest @ ..]) if same_word(t, a) && dot == "." => rest,
        (Some(_), _) => return None,
        (None, _) => item,
    };
    let (name, rest) = path.split_first()?;
    let rest = match rest {
        [dot, star, rest @ ..] if dot == "." && star == "*" => rest,
        rest => rest,
    };
    let whole = match rest {
        [] => true,
        [kw, _] => same_word(kw, "КАК") || same_word(kw, "AS"),
        [_] => rest.iter().all(|w| is_ident(w)),
        _ => false,
    };
    (whole && sections.iter().any(|s| same_word(s, name))).then(|| name.clone())
}

fn strip_nested_tables(
    after_select: &str,
    alias: Option<&str>,
    sections: &[&str],
) -> (String, Vec<String>) {
    let bytes = after_select.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut i = 0usize;
    let mut from_pos: Option<usize> = None;
    let mut commas: Vec<usize> = Vec::new();
    while let Some(ch) = after_select[i..].chars().next() {
        let clen = ch.len_utf8();
        if in_str {
            if ch == '"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    i += 2;
                    continue;
                }
                in_str = false;
            }
            i += clen;
            continue;
        }
        if ch == '"' {
            in_str = true;
            i += clen;
            continue;
        }
        if ch == '(' {
            depth += 1;
            i += clen;
            continue;
        }
        if ch == ')' {
            depth = depth.saturating_sub(1);
            i += clen;
            continue;
        }
        if depth == 0 && ch == ',' {
            commas.push(i);
            i += clen;
            continue;
        }
        if depth == 0 && (ch.is_alphabetic() || ch == '_') {
            let start = i;
            while let Some(c) = after_select[i..].chars().next() {
                if c.is_alphanumeric() || c == '_' {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            let word = &after_select[start..i];
            if same_word(word, "ИЗ") || same_word(word, "FROM") {
                from_pos = Some(start);
                break;
            }
            continue;
        }
        i += clen;
    }
    let Some(from_at) = from_pos else {
        return (after_select.to_string(), Vec::new());
    };
    let select_part = &after_select[..from_at];
    let rest_part = &after_select[from_at..];
    let mut bounds = Vec::with_capacity(commas.len() + 2);
    bounds.push(0usize);
    bounds.extend(commas);
    bounds.push(select_part.len());

    let mut kept: Vec<&str> = Vec::new();
    let mut nested: Vec<String> = Vec::new();
    for pair in bounds.windows(2) {
        let start = if pair[0] == 0 { 0 } else { pair[0] + 1 };
        let item = &select_part[start..pair[1]];
        let item_toks = words(item);
        let mut d = 0usize;
        let mut has_nested = false;
        let mut nested_prefix: Option<String> = None;
        for idx in 0..item_toks.len() {
            let tok = &item_toks[idx];
            if d == 0 && tok == "." && item_toks.get(idx + 1).is_some_and(|n| n == "(") {
                has_nested = true;
                if idx > 0 && is_ident(&item_toks[idx - 1]) {
                    nested_prefix = Some(item_toks[idx - 1].clone());
                }
                break;
            }
            if tok == "(" {
                d += 1;
            } else if tok == ")" {
                d = d.saturating_sub(1);
            }
        }
        if !has_nested && let Some(section) = whole_section(&item_toks, alias, sections) {
            has_nested = true;
            nested_prefix = Some(section);
        }
        if has_nested {
            let mut top_alias: Option<String> = None;
            let mut ad = 0usize;
            for idx in 0..item_toks.len() {
                let tok = &item_toks[idx];
                if tok == "(" {
                    ad += 1;
                } else if tok == ")" {
                    ad = ad.saturating_sub(1);
                } else if ad == 0
                    && (same_word(tok, "КАК") || same_word(tok, "AS"))
                    && let Some(next) = item_toks.get(idx + 1)
                    && is_ident(next)
                {
                    top_alias = Some(next.clone());
                }
            }
            if let Some(name) = top_alias.or(nested_prefix) {
                nested.push(name);
            }
        } else {
            kept.push(item);
        }
    }
    if nested.is_empty() || kept.is_empty() {
        return (after_select.to_string(), Vec::new());
    }
    let mut out = String::new();
    if !kept[0].starts_with(char::is_whitespace) {
        out.push(' ');
    }
    out.push_str(&kept.join(","));
    if !out.ends_with(char::is_whitespace) {
        out.push('\n');
    }
    out.push_str(rest_part);
    (out, nested)
}

fn journal_documents_has_number(
    _journal: &MdObject,
    orig_cols: &[(String, bsl_vm::Value)],
) -> bool {
    let _ = orig_cols;
    true
}

pub(crate) fn form_appearance_fields(form_text: &str, attr: &str) -> Vec<String> {
    let Ok(doc) = xml_tree::parse(form_text.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let Some(ca) = doc.root_element().descendants().find(|n| {
        n.is_element()
            && n.tag_name().name() == "ConditionalAppearance"
            && n.parent_element()
                .is_some_and(|p| p == doc.root_element() || p.tag_name().name() == "Attributes")
    }) else {
        return Vec::new();
    };
    let prefix = format!("{attr}.");
    let mut out: Vec<String> = Vec::new();
    for item in ca.children().filter(|n| n.is_element()) {
        let used = item
            .children()
            .find(|c| c.tag_name().name() == "use")
            .and_then(|c| c.text())
            .is_none_or(|t| t.trim() != "false");
        if !used {
            continue;
        }
        for left in item.descendants().filter(|n| {
            n.tag_name().name() == "left"
                && n.attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with(":Field"))
        }) {
            let Some(f) = left
                .text()
                .map(str::trim)
                .and_then(|t| t.strip_prefix(&prefix))
            else {
                continue;
            };
            let f = f.split('.').next().unwrap_or(f).to_string();
            if !out.iter().any(|o| same_word(o, &f)) {
                out.push(f);
            }
        }
    }
    out.sort_by_key(|n| collation_key(n));
    out
}

fn array_items(
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<Option<Vec<bsl_vm::Value>>, QueryError> {
    let code_err = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let ty = ex
        .call_global("ТипЗнч", &mut [bsl_vm::Arg::Val(v.clone())])
        .map_err(code_err)?;
    let name = match ex
        .call_global("Строка", &mut [bsl_vm::Arg::Val(ty)])
        .map_err(code_err)?
    {
        bsl_vm::Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    if name != "Массив" {
        return Ok(None);
    }
    let n = match ex
        .call_method(v, "Количество", &mut [], true)
        .map_err(code_err)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        out.push(
            ex.index_get(v, &bsl_vm::Value::from(i as i64))
                .map_err(code_err)?,
        );
    }
    Ok(Some(out))
}

pub(crate) fn ref_xml_type(o: &MdObject) -> String {
    match o.kind {
        MdKind::ChartOfCharacteristicTypes => {
            format!("cfg:ChartOfCharacteristicTypesRef.{}", o.name)
        }
        MdKind::ChartOfAccounts => format!("cfg:ChartOfAccountsRef.{}", o.name),
        MdKind::Task => format!("cfg:TaskRef.{}", o.name),
        MdKind::BusinessProcess => format!("cfg:BusinessProcessRef.{}", o.name),
        _ => format!("cfg:CatalogRef.{}", o.name),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Has {
    Yes,
    Off,
    No,
}

fn known_off(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    o: &MdObject,
    list: Option<&bsl_vm::Value>,
) -> bool {
    match list.and_then(crate::items::list_table_off) {
        Some(off) => off,
        None => table_off(ex, cfg, o, &bsl_vm::Value::Undefined),
    }
}

fn table_off(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    o: &MdObject,
    fo_params: &bsl_vm::Value,
) -> bool {
    let options = super::fo::of_object(cfg, o.kind, &o.name);
    super::fo::all_off(ex, &options, fo_params)
}

fn drop_unknown_fields(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    attr: &ListAttr,
    list: &bsl_vm::Value,
    fo_params: &bsl_vm::Value,
) -> Result<(), QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let composer = crate::items::list_composer(list);
    let of_description = |s: &&Setting| match s.name.as_str() {
        "conditionalAppearance" => true,
        name => matches!(name, "filter" | "order") && composer.is_none(),
    };
    let mut paths = std::collections::BTreeMap::new();
    for s in attr.list_settings.iter().filter(of_description) {
        without_items(&s.xml, &mut |path| {
            paths.insert(gone_key(&s.name, path), Has::Yes);
            false
        });
    }
    let parts = match &composer {
        Some(c) => {
            let settings = ex.get_member(c, "Настройки").map_err(code)?;
            let fixed = (ex.get_member(c, "ФиксированныеНастройки")).map_err(code)?;
            for s in [&settings, &fixed] {
                settings_paths(ex, s, &mut paths).map_err(code)?;
            }
            Some((settings, fixed))
        }
        None => None,
    };
    if paths.is_empty() {
        return Ok(());
    }
    let mut own = with_runtime_text(ex, attr, Some(list));
    if !(own.manual_query || own.table_own) {
        own.query_text = None;
    }
    let table = match own.main_table.as_deref() {
        Some(main) => Some(main_table(cfg, main)?.object),
        None => None,
    };
    if let Some(o) = table {
        let off = table_off(ex, cfg, o, fo_params);
        crate::items::set_list_table_off(list, off);
        if off {
            return Ok(());
        }
    }
    type Column<'a> = (String, Has, Vec<String>, Vec<&'a MdObject>);
    let mut columns: Vec<Column> = Vec::new();
    let mut unread = false;
    if let Some(text) = own.query_text.as_deref() {
        let tokens = words(&strip_query_comments(&main_query(text)));
        let main = table.and_then(|o| {
            let kinds = [super::autoitems::kind_word(o), o.kind.as_str()];
            (kinds.iter()).find_map(|k| catalog_table(&tokens, k, &o.name))
        });
        for item in select_items(selection(&tokens)) {
            if item.last().is_some_and(|t| t == "*") {
                return Ok(());
            }
            let Some(name) = item.last().filter(|t| is_ident(t)) else {
                continue;
            };
            if item.len() > 3 && item[item.len() - 2] == "." {
                continue;
            }
            let read = (main.as_ref())
                .and_then(|a| item_field_and_alias(item, a.as_deref()))
                .map(|(f, _)| vec![f.to_string()])
                .unwrap_or_default();
            columns.push((name.clone(), Has::Yes, read, Vec::new()));
        }
        let known = dcs_objects::query_columns(ex, text);
        if known.is_none() {
            unread = true;
            eprintln!(
                "yellowcode: the columns of the query of a list of {} are not read: the items of its settings stay",
                own.main_table.as_deref().unwrap_or("-")
            );
        }
        for of in known.unwrap_or_default() {
            let has = if of.off { Has::Off } else { Has::Yes };
            let to: Vec<&MdObject> = (cfg.objects.iter())
                .filter(|o| {
                    (of.types.iter()).any(|t| {
                        t.split_once("Ref.")
                            .is_some_and(|(kind, name)| o.name == name && o.kind.as_str() == kind)
                    })
                })
                .collect();
            match columns.iter_mut().find(|c| same_word(&c.0, &of.name)) {
                Some(c) => {
                    if of.off {
                        c.1 = has;
                    }
                    c.3 = to;
                }
                None => columns.push((of.name, has, Vec::new(), to)),
            }
        }
    }
    let of_main = |ex: &mut bsl_vm::Execution, path: &[String]| match table {
        Some(o) => object_has(ex, cfg, fo_params, &[o], path),
        None => Ok(Has::No),
    };
    for (key, has) in &mut paths {
        let path = key.strip_prefix(ORDER_KEY).unwrap_or(key);
        let parts: Vec<String> = path.split('.').map(str::to_string).collect();
        let first = parts[0].as_str();
        let service = [
            "ПараметрыДанных",
            "DataParameters",
            "СистемныеПоля",
            "SystemFields",
        ];
        if service.iter().any(|s| same_word(s, first)) {
            continue;
        }
        *has = match columns.iter().find(|c| same_word(&c.0, first)) {
            Some((_, _, read, _))
                if (read.first()).is_some_and(|f| {
                    same_word(f, "Представление") || same_word(f, "Presentation")
                }) =>
            {
                Has::No
            }
            Some((_, Has::Yes, read, _)) if !read.is_empty() => match of_main(ex, read)? {
                Has::Off => Has::Off,
                Has::Yes if parts.len() > 1 => {
                    let mut full = read.clone();
                    full.extend_from_slice(&parts[1..]);
                    of_main(ex, &full)?
                }
                Has::Yes | Has::No => Has::Yes,
            },
            Some((_, Has::Yes, _, to)) if parts.len() > 1 && !to.is_empty() => {
                object_has(ex, cfg, fo_params, to, &parts[1..])?
            }
            Some((_, has, _, _)) => *has,
            None if path.len() == key.len()
                && own.query_text.is_none()
                && table.is_some_and(|o| o.kind == MdKind::Document)
                && (same_word(first, "МоментВремени") || same_word(first, "PointInTime")) =>
            {
                Has::No
            }
            None => match of_main(ex, &parts)? {
                Has::Yes
                    if path.len() < key.len()
                        && own.query_text.is_some()
                        && table.is_some_and(|o| {
                            o.kind == MdKind::Catalog
                                && o.children.iter().any(|c| same_word(&c.name, first))
                        }) =>
                {
                    Has::No
                }
                has => has,
            },
        };
        if unread && *has == Has::No {
            *has = Has::Yes;
        }
    }
    let is = |path: &str, has: Has| paths.get(path) == Some(&has);
    let known = crate::items::list_gone(list);
    let already = |path: &str| known.iter().any(|k| k == path);
    let mut counted = 0u32;
    for s in attr.list_settings.iter().filter(of_description) {
        let key = |p: &str| gone_key(&s.name, p);
        let (xml, _) = without_items(&s.xml, &mut |p| is(&key(p), Has::Off) || already(&key(p)));
        counted += without_items(&xml, &mut |p| is(&key(p), Has::No)).1;
    }
    let gone: Vec<String> = (paths.iter())
        .filter(|(p, has)| **has != Has::Yes && !already(p))
        .map(|(p, _)| p.clone())
        .collect();
    if !gone.is_empty() {
        let absent: Vec<&str> = (gone.iter())
            .filter(|p| is(p, Has::No))
            .map(|p| p.strip_prefix(ORDER_KEY).unwrap_or(p))
            .collect();
        if !absent.is_empty() {
            eprintln!(
                "yellowcode: the settings of a list of {} name fields it has not, their items are left out: {}",
                own.main_table.as_deref().unwrap_or("-"),
                absent.join(", ")
            );
        }
        let off: Vec<&str> = (gone.iter())
            .filter(|p| is(p, Has::Off))
            .map(|p| p.strip_prefix(ORDER_KEY).unwrap_or(p))
            .collect();
        if !off.is_empty() {
            eprintln!(
                "yellowcode: the functional options turn off fields the settings of a list of {} name, their items are left out: {}",
                own.main_table.as_deref().unwrap_or("-"),
                off.join(", ")
            );
        }
        crate::items::leave_out_of_list(list, &gone, counted);
    }
    if let (Some(composer), Some((settings, fixed))) = (&composer, &parts) {
        let not_off = |path: &str| !is(path, Has::Off);
        let before = dcs_objects::composer_notifications(composer);
        let changed = dcs_objects::composer_changes(composer).unwrap_or_default();
        drop_from_settings(ex, settings, &not_off).map_err(code)?;
        drop_from_settings(ex, fixed, &not_off).map_err(code)?;
        dcs_objects::set_composer_notifications(composer, before);
        drop_from_settings(ex, settings, &|path: &str| !is(path, Has::No)).map_err(code)?;
        let clean = !(changed.settings || changed.user_settings || changed.fixed_settings);
        if clean && changed.source.is_none() {
            dcs_objects::reset_composer_changes(composer);
        }
    } else if let Some(composer) = crate::items::list_composer(list) {
        let settings = ex.get_member(&composer, "Настройки").map_err(code)?;
        let changed = dcs_objects::composer_changes(&composer).is_some_and(|c| c.settings);
        let before = dcs_objects::composer_notifications(&composer);
        drop_from_settings(ex, &settings, &|p: &str| {
            !(is(p, Has::Off) || is(p, Has::No))
        })
        .map_err(code)?;
        dcs_objects::set_composer_notifications(&composer, before);
        if !changed {
            dcs_objects::reset_composer_changes(&composer);
        }
    }
    Ok(())
}

const ORDER_KEY: &str = "\u{1}";

pub(crate) fn gone_key(part: &str, path: &str) -> String {
    match part {
        "order" => format!("{ORDER_KEY}{path}"),
        _ => path.to_string(),
    }
}

fn without_gone(attr: &mut ListAttr, list: &bsl_vm::Value) {
    attr.gone = crate::items::list_gone(list);
    if attr.gone.is_empty() {
        return;
    }
    let gone = |path: &str| attr.gone.iter().any(|g| g == path);
    let mut unused = Vec::new();
    let mut hidden = Vec::new();
    let mut left = Vec::new();
    for (k, item) in attr.order_items.iter().enumerate() {
        if gone(&gone_key("order", &item.1)) {
            continue;
        }
        if attr.order_unused.contains(&k) {
            unused.push(left.len());
        }
        if attr.order_hidden.contains(&k) {
            hidden.push(left.len());
        }
        left.push(item.clone());
    }
    attr.order_items = left;
    attr.order_unused = unused;
    attr.order_hidden = hidden;
    attr.user_filter_items.retain(|u| !gone(&u.field));
    attr.quick_items.retain(|u| !gone(&u.field));
    attr.appearance.retain_mut(|a| {
        a.fields.retain(|f| !gone(f));
        !gone(&a.left) && !a.fields.is_empty()
    });
    for s in &mut attr.list_settings {
        if !matches!(
            s.name.as_str(),
            "filter" | "order" | "conditionalAppearance"
        ) {
            continue;
        }
        s.xml = numbered_part(s, &s.xml);
        s.xml = without_items(&s.xml, &mut |p| gone(&gone_key(&s.name, p))).0;
        s.xml = (s.xml).replace("<dcsset:filter></dcsset:filter>", "<dcsset:filter/>");
        s.has_items = s.xml.contains("<dcsset:item");
    }
}

fn without_items(xml: &str, gone: &mut dyn FnMut(&str) -> bool) -> (String, u32) {
    let mut wrapped = String::from("<r");
    for (prefix, uri) in PART_NAMESPACES {
        wrapped.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
    }
    wrapped.push('>');
    let at = wrapped.len();
    wrapped.push_str(xml);
    wrapped.push_str("</r>");
    let Ok(doc) = xml_tree::parse(&wrapped) else {
        return (xml.to_string(), 0);
    };
    let mut cut: Vec<std::ops::Range<usize>> = Vec::new();
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        items_to_cut(n, gone, &mut cut);
    }
    let count = u32::try_from(cut.len()).unwrap_or(u32::MAX);
    let outer = |r: &std::ops::Range<usize>| {
        !(cut.iter()).any(|k| k != r && k.start <= r.start && r.end <= k.end)
    };
    let mut whole: Vec<_> = cut.iter().filter(|r| outer(r)).cloned().collect();
    whole.sort_by_key(|r| std::cmp::Reverse(r.start));
    let mut out = xml.to_string();
    for r in whole {
        out.replace_range(r.start - at..r.end - at, "");
    }
    (out, count)
}

fn items_to_cut(
    owner: roxmltree::Node,
    gone: &mut dyn FnMut(&str) -> bool,
    cut: &mut Vec<std::ops::Range<usize>>,
) -> bool {
    let (mut all, mut lost) = (0, 0);
    for item in owner
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        all += 1;
        let child =
            |name: &str| (item.children()).find(|c| c.is_element() && c.tag_name().name() == name);
        if let Some(filter) = child("filter") {
            items_to_cut(filter, gone, cut);
            if child("selection").is_some_and(|s| items_to_cut(s, gone, cut)) {
                lost += 1;
                cut.push(item.range());
            }
            continue;
        }
        let dead = if child("groupType").is_some() && child("left").is_none() {
            items_to_cut(item, gone, cut)
        } else {
            let mut dead = false;
            for name in ["left", "right", "field"] {
                let Some(c) = child(name) else { continue };
                let ty = c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"));
                let path = c.text().map(str::trim).unwrap_or_default();
                let field = name == "field" || ty.is_some_and(|t| t.ends_with(":Field"));
                if field && !path.is_empty() {
                    dead |= gone(path);
                }
            }
            dead
        };
        if dead {
            lost += 1;
            cut.push(item.range());
        }
    }
    all > 0 && all == lost
}

const PART_NAMESPACES: &[(&str, &str)] = &[
    ("dcsset", NS_DCS_SETTINGS),
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
    ("cfg", "http://v8.1c.ru/8.1/data/enterprise/current-config"),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("dl", "http://v8.1c.ru/8.2/managed-application/dynamic-list"),
];

fn described_filter_fields(attr: &ListAttr) -> Vec<String> {
    let mut out: Vec<String> = attr.filter_fields.clone();
    for s in attr.list_settings.iter().filter(|s| s.name == "filter") {
        for tail in s.xml.split("xsi:type=\"dcscor:Field\">").skip(1) {
            let path = tail.split('<').next().unwrap_or_default();
            let first = path.split('.').next().unwrap_or_default().trim();
            if is_ident(first) && !out.iter().any(|x| x == first) {
                out.push(first.to_string());
            }
        }
    }
    out
}

fn object_has(
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    fo_params: &bsl_vm::Value,
    objects: &[&MdObject],
    path: &[String],
) -> Result<Has, QueryError> {
    let Some((field, rest)) = path.split_first() else {
        return Ok(Has::Yes);
    };
    let mut out = Has::No;
    for o in objects {
        let Ok(t) = main_table(cfg, &format!("{}.{}", o.kind.as_str(), o.name)) else {
            return Ok(Has::Yes);
        };
        for kind in ["Attribute", "Dimension", "Resource"] {
            let full = format!("{}.{}.{kind}.{field}", o.kind.as_str(), o.name);
            if let Some(name) = super::fo::no_right(cfg, ex, &full, fo_params) {
                return Err(QueryError::Code(format!(
                    "Ошибка при получении значения функциональной опции \"{name}\"."
                )));
            }
        }
        let has = if ["Ссылка", "Ref", "Родитель", "Parent"]
            .iter()
            .any(|s| same_word(s, field))
        {
            object_has(ex, cfg, fo_params, &[o], rest)?
        } else if lacks(&t, field) {
            Has::No
        } else if super::fo::disabled_additional_data_fields(cfg, ex, fo_params, o)
            .iter()
            .any(|x| same_word(x, field))
        {
            Has::Off
        } else {
            let to = (o.children.iter())
                .find(|c| same_word(&c.name, field))
                .and_then(|c| referred(cfg, c));
            match to {
                Some(to) if !to.is_empty() => object_has(ex, cfg, fo_params, &to, rest)?,
                _ => Has::Yes,
            }
        };
        match has {
            Has::Yes => return Ok(Has::Yes),
            Has::Off => out = Has::Off,
            Has::No => {}
        }
    }
    Ok(out)
}

fn lacks(t: &MainTable, field: &str) -> bool {
    const OTHERS: &[&str] = &[
        "Предопределенный",
        "Predefined",
        "ИмяПредопределенныхДанных",
        "PredefinedDataName",
    ];
    let known = |name: &str| same_word(name, field);
    t.missing(field)
        && !OTHERS.iter().any(|n| known(n))
        && !(t.fields.iter()).any(|f| known(&f.ru) || f.en.is_some_and(known))
        && !(t.standard.iter()).any(|(en, ru)| known(en) || known(ru))
        && !t.object.children.iter().any(|c| known(&c.name))
}

fn referred<'a>(cfg: &'a Configuration, c: &md_model::Child) -> Option<Vec<&'a MdObject>> {
    let td = c.type_desc()?;
    let mut out = Vec::new();
    for r in &cfg.expand_type(td).types {
        if r.set {
            return None;
        }
        let Some(local) = r.name.fixed_local(md_model::FixedNamespace::Cfg) else {
            continue;
        };
        let (word, name) = local.split_once('.')?;
        let kind = word.strip_suffix("Ref")?;
        out.push((cfg.objects.iter()).find(|o| o.name == name && o.kind.as_str() == kind)?);
    }
    Some(out)
}

fn settings_paths(
    ex: &mut bsl_vm::Execution,
    settings: &bsl_vm::Value,
    out: &mut std::collections::BTreeMap<String, Has>,
) -> Result<(), bsl_vm::Exception> {
    let mut seen = std::cell::RefCell::new(Vec::new());
    drop_from_settings(ex, settings, &|path: &str| {
        seen.borrow_mut().push(path.to_string());
        true
    })?;
    out.extend(seen.get_mut().drain(..).map(|p| (p, Has::Yes)));
    Ok(())
}

pub(crate) fn drop_from_settings(
    ex: &mut bsl_vm::Execution,
    settings: &bsl_vm::Value,
    known: &dyn Fn(&str) -> bool,
) -> Result<(), bsl_vm::Exception> {
    let filter = ex.get_member(settings, "Отбор")?;
    drop_from_filter(ex, &filter, known)?;
    let order = ex.get_member(settings, "Порядок")?;
    drop_items(ex, &order, &mut |ex, item| {
        Ok(match field_text(ex, item, "Поле") {
            Some(f) => !known(&gone_key("order", &f)),
            None => false,
        })
    })?;
    let appearance = ex.get_member(settings, "УсловноеОформление")?;
    drop_items(ex, &appearance, &mut |ex, item| {
        let filter = ex.get_member(item, "Отбор")?;
        drop_from_filter(ex, &filter, known)?;
        let fields = ex.get_member(item, "Поля")?;
        let (mut all, mut lost) = (0, 0);
        drop_items(ex, &fields, &mut |ex, field| {
            all += 1;
            let dead = field_text(ex, field, "Поле").is_some_and(|f| !known(&f));
            lost += i32::from(dead);
            Ok(dead)
        })?;
        Ok(all > 0 && all == lost)
    })
}

pub(crate) type Compared = (Vec<String>, Vec<String>);

pub(crate) fn described_compared(attr: &ListAttr) -> Vec<Compared> {
    fn elems<'a, 'i>(n: roxmltree::Node<'a, 'i>) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
        n.children().filter(|c| c.is_element())
    }
    fn part<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
        n.children().find(|c| c.tag_name().name() == name)
    }
    let used =
        |n: roxmltree::Node| part(n, "use").and_then(|u| u.text()).map(str::trim) != Some("false");
    fn compared(n: roxmltree::Node, used: &dyn Fn(roxmltree::Node) -> bool, out: &mut Vec<String>) {
        for item in elems(n).filter(|c| c.tag_name().name() == "item" && used(*c)) {
            compared(item, used, out);
            for side in ["left", "right"].iter().filter_map(|s| part(item, s)) {
                let field = side
                    .attributes()
                    .any(|a| a.name() == "type" && a.value().rsplit(':').next() == Some("Field"));
                out.extend(side.text().filter(|_| field).map(|t| t.trim().to_string()));
            }
        }
    }
    let Some(ca) = (attr.list_settings.iter()).find(|s| s.name == "conditionalAppearance") else {
        return Vec::new();
    };
    let text = format!(
        "<r xmlns:dcsset=\"s\" xmlns:dcscor=\"c\" xmlns:xsi=\"x\" xmlns:v8=\"v\" xmlns:xs=\"t\" xmlns:cfg=\"g\" \
xmlns:ent=\"e\" xmlns:v8ui=\"u\" xmlns:style=\"y\" xmlns:web=\"w\" xmlns:win=\"n\" xmlns:sys=\"f\" xmlns:pal=\"p\">{}</r>",
        ca.xml
    );
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    let Some(root) = doc.root_element().first_element_child() else {
        return Vec::new();
    };
    elems(root)
        .filter(|c| c.tag_name().name() == "item" && used(*c))
        .map(|item| {
            let shown = (part(item, "selection").into_iter().flat_map(elems))
                .filter(|c| used(*c))
                .filter_map(|c| part(c, "field")?.text())
                .map(|t| t.trim().to_string())
                .collect();
            let mut names = Vec::new();
            if let Some(filter) = part(item, "filter") {
                compared(filter, &used, &mut names);
            }
            (shown, names)
        })
        .collect()
}

pub(crate) fn compared_fields(
    ex: &mut bsl_vm::Execution,
    settings: &bsl_vm::Value,
) -> Result<Vec<Compared>, bsl_vm::Exception> {
    let used = |ex: &mut bsl_vm::Execution, item: &bsl_vm::Value| -> bool {
        !matches!(
            ex.get_member(item, "Использование"),
            Ok(bsl_vm::Value::Bool(false))
        )
    };
    fn of_filter(
        ex: &mut bsl_vm::Execution,
        owner: &bsl_vm::Value,
        used: &dyn Fn(&mut bsl_vm::Execution, &bsl_vm::Value) -> bool,
        out: &mut Vec<String>,
    ) -> Result<(), bsl_vm::Exception> {
        for item in elements_of(ex, owner)? {
            if !used(ex, &item) {
                continue;
            }
            if ex.get_member(&item, "ТипГруппы").is_ok() {
                of_filter(ex, &item, used, out)?;
                continue;
            }
            for side in ["ЛевоеЗначение", "ПравоеЗначение"] {
                out.extend(field_text(ex, &item, side));
            }
        }
        Ok(())
    }
    let appearance = ex.get_member(settings, "УсловноеОформление")?;
    let mut out = Vec::new();
    for item in elements_of(ex, &appearance)? {
        if !used(ex, &item) {
            continue;
        }
        let fields = ex.get_member(&item, "Поля")?;
        let mut shown = Vec::new();
        for field in elements_of(ex, &fields)? {
            if used(ex, &field) {
                shown.extend(field_text(ex, &field, "Поле"));
            }
        }
        let filter = ex.get_member(&item, "Отбор")?;
        let mut compared = Vec::new();
        of_filter(ex, &filter, &used, &mut compared)?;
        out.push((shown, compared));
    }
    Ok(out)
}

fn elements_of(
    ex: &mut bsl_vm::Execution,
    owner: &bsl_vm::Value,
) -> Result<Vec<bsl_vm::Value>, bsl_vm::Exception> {
    let items = ex.get_member(owner, "Элементы")?;
    let n = match ex.call_method(&items, "Количество", &mut [], true)? {
        bsl_vm::Value::Number(n) => n.to_string().parse().unwrap_or(0),
        _ => 0,
    };
    (0..n)
        .map(|i| {
            let at = bsl_vm::Value::from(i as i64);
            ex.call_method(&items, "Получить", &mut [bsl_vm::Arg::Val(at)], true)
        })
        .collect()
}

pub(crate) fn described_composer(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
) -> Result<Option<bsl_vm::Value>, QueryError> {
    let more = |s: &Setting| s.name == "item" || s.name == "conditionalAppearance" && s.has_items;
    if !attr.list_settings.iter().any(more) {
        return Ok(None);
    }
    let mut xml = String::from("<dcsset:settings");
    for (prefix, uri) in PART_NAMESPACES {
        xml.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
    }
    xml.push('>');
    xml.extend(attr.list_settings.iter().map(|s| s.xml.as_str()));
    xml.push_str("</dcsset:settings>");
    let failed = |e| QueryError::Code(super::exc_text(&e));
    let settings = match dcs_objects::settings_from_xml(ex, xml.as_bytes()) {
        Ok(v) => v,
        Err(e) => return Err(failed(ex.call_error(e))),
    };
    let composer =
        (ex.construct_by_name("КомпоновщикНастроекКомпоновкиДанных", &mut [])).map_err(failed)?;
    let mut args = [bsl_vm::Arg::Val(settings)];
    ex.call_method(&composer, "ЗагрузитьНастройки", &mut args, false)
        .map_err(failed)?;
    Ok(Some(composer))
}

pub(crate) type SettingNames = std::collections::HashMap<String, Vec<String>>;

pub(crate) fn user_setting_names(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
    list: &bsl_vm::Value,
) -> SettingNames {
    let mut names = SettingNames::new();
    for s in &attr.list_settings {
        let mut wrapped = String::from("<r");
        for (prefix, uri) in PART_NAMESPACES {
            wrapped.push_str(&format!(" xmlns:{prefix}=\"{uri}\""));
        }
        wrapped.push_str(&format!(">{}</r>", s.xml));
        let Ok(doc) = xml_tree::parse(&wrapped) else {
            continue;
        };
        for item in doc.descendants().filter(|n| n.tag_name().name() == "item") {
            let text = |names: &[&str]| {
                item.children()
                    .find(|c| names.contains(&c.tag_name().name()))
                    .and_then(|c| c.text())
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
            };
            let Some(id) = text(&["userSettingID"]) else {
                continue;
            };
            if let Some(name) = text(&["left", "parameter"]) {
                names.insert(id, vec![name]);
            } else if is_group(item) {
                let fields = (item.descendants())
                    .filter(|n| n.tag_name().name() == "left")
                    .filter_map(|n| n.text())
                    .map(|t| t.trim().to_string());
                names.insert(id, fields.collect());
            }
        }
    }
    let of_code = (ex.get_member(list, "КомпоновщикНастроек"))
        .and_then(|c| ex.get_member(&c, "Настройки"))
        .and_then(|s| ex.get_member(&s, "Отбор"));
    if let Ok(filter) = of_code {
        let _ = names_of_filter(ex, &filter, &mut names);
    }
    names
}

fn user_setting_id(ex: &mut bsl_vm::Execution, item: &bsl_vm::Value) -> Option<String> {
    match ex.get_member(item, "ИдентификаторПользовательскойНастройки")
    {
        Ok(bsl_vm::Value::String(s)) => Some(s.to_string_lossy()).filter(|s| !s.is_empty()),
        _ => None,
    }
}

fn is_group(n: roxmltree::Node) -> bool {
    n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .is_some_and(|t| t.ends_with("FilterItemGroup"))
}

fn names_of_filter(
    ex: &mut bsl_vm::Execution,
    owner: &bsl_vm::Value,
    names: &mut SettingNames,
) -> Result<Vec<String>, bsl_vm::Exception> {
    let mut fields = Vec::new();
    drop_items(ex, owner, &mut |ex, item| {
        let of_item = if ex.get_member(item, "ТипГруппы").is_ok() {
            names_of_filter(ex, item, names)?
        } else {
            Vec::from_iter(field_text(ex, item, "ЛевоеЗначение"))
        };
        if let Some(id) = user_setting_id(ex, item) {
            names.insert(id, of_item.iter().rev().cloned().collect());
        }
        fields.extend(of_item);
        Ok(false)
    })?;
    Ok(fields)
}

fn field_text(ex: &mut bsl_vm::Execution, item: &bsl_vm::Value, property: &str) -> Option<String> {
    let v = ex.get_member(item, property).ok()?;
    dcs_objects::field_path(&v).filter(|s| !s.is_empty())
}

fn drop_items(
    ex: &mut bsl_vm::Execution,
    owner: &bsl_vm::Value,
    gone: &mut dyn FnMut(&mut bsl_vm::Execution, &bsl_vm::Value) -> Result<bool, bsl_vm::Exception>,
) -> Result<(), bsl_vm::Exception> {
    let items = ex.get_member(owner, "Элементы")?;
    let count = |ex: &mut bsl_vm::Execution| -> Result<usize, bsl_vm::Exception> {
        Ok(match ex.call_method(&items, "Количество", &mut [], true)? {
            bsl_vm::Value::Number(n) => n.to_string().parse().unwrap_or(0),
            _ => 0,
        })
    };
    for i in (0..count(ex)?).rev() {
        let at = bsl_vm::Value::from(i as i64);
        let item = ex.call_method(&items, "Получить", &mut [bsl_vm::Arg::Val(at)], true)?;
        if gone(ex, &item)? {
            ex.call_method(&items, "Удалить", &mut [bsl_vm::Arg::Val(item)], false)?;
        }
    }
    Ok(())
}

fn drop_from_filter(
    ex: &mut bsl_vm::Execution,
    owner: &bsl_vm::Value,
    known: &dyn Fn(&str) -> bool,
) -> Result<(), bsl_vm::Exception> {
    let filled =
        |ex: &mut bsl_vm::Execution, group: &bsl_vm::Value| -> Result<bool, bsl_vm::Exception> {
            let items = ex.get_member(group, "Элементы")?;
            let n = ex.call_method(&items, "Количество", &mut [], true)?;
            Ok(!matches!(n, bsl_vm::Value::Number(n) if n.to_string() == "0"))
        };
    drop_items(ex, owner, &mut |ex, item| {
        if ex.get_member(item, "ТипГруппы").is_ok() {
            if !filled(ex, item)? {
                return Ok(false);
            }
            drop_from_filter(ex, item, known)?;
            return Ok(!filled(ex, item)?);
        }
        for side in ["ЛевоеЗначение", "ПравоеЗначение"] {
            if let Some(f) = field_text(ex, item, side)
                && !known(&f)
            {
                return Ok(true);
            }
        }
        Ok(false)
    })
}

pub(crate) fn with_runtime_text(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
    list: Option<&bsl_vm::Value>,
) -> ListAttr {
    let mut out = attr.clone();
    if let Some(v) = list {
        without_gone(&mut out, v);
    }
    if !attr.table_own {
        return out;
    }
    if let Some(v) = list
        && let Ok(bsl_vm::Value::String(s)) = ex.get_member(v, "ТекстЗапроса")
    {
        let text = s.to_string_lossy();
        if !text.trim().is_empty() {
            out.query_text = Some(text);
        }
    }
    if let Some(v) = list
        && let Ok(bsl_vm::Value::Bool(b)) = ex.get_member(v, "АвтоЗаполнениеДоступныхПолей")
    {
        out.no_auto_fill = !b;
    }
    if let Some(v) = list
        && let Some(text) = out.query_text.clone()
    {
        let tokens = words(&strip_query_comments(&text));
        let mut names: Vec<&str> = Vec::new();
        for w in tokens.windows(2) {
            if w[0] == "&" && is_ident(&w[1]) && !names.iter().any(|n| same_word(n, &w[1])) {
                names.push(&w[1]);
            }
        }
        if let Ok(values) = set_values(ex, v, &names) {
            out.code_values = values;
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DataParamSlot {
    Settings,
    Fixed,
}

pub(crate) fn read_list_data_params(
    ex: &mut bsl_vm::Execution,
    list: &bsl_vm::Value,
    slot: DataParamSlot,
) -> Result<Vec<ListDataParam>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let params = match slot {
        DataParamSlot::Fixed => ex.get_member(list, "Параметры").map_err(code)?,
        DataParamSlot::Settings => {
            let composer = ex.get_member(list, "КомпоновщикНастроек").map_err(code)?;
            let settings = ex.get_member(&composer, "Настройки").map_err(code)?;
            ex.get_member(&settings, "ПараметрыДанных").map_err(code)?
        }
    };
    let items = ex.get_member(&params, "Элементы").map_err(code)?;
    let n = match ex
        .call_method(&items, "Количество", &mut [], true)
        .map_err(code)?
    {
        bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let it = ex
            .call_method(
                &items,
                "Получить",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let param_obj = ex.get_member(&it, "Параметр").map_err(code)?;
        let name = match ex
            .call_global("Строка", &mut [bsl_vm::Arg::Val(param_obj)])
            .map_err(code)?
        {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        if name.is_empty() {
            continue;
        }
        let used = matches!(
            ex.get_member(&it, "Использование").map_err(code)?,
            bsl_vm::Value::Bool(true)
        );
        let value = ex.get_member(&it, "Значение").map_err(code)?;
        let user_setting_id = ex
            .get_member(&it, "ИдентификаторПользовательскойНастройки")
            .ok()
            .and_then(|v| match v {
                bsl_vm::Value::String(s) => {
                    let t = s.to_string_lossy();
                    (!t.is_empty()).then_some(t)
                }
                _ => None,
            });
        out.push(ListDataParam {
            name,
            user_setting_id,
            used,
            value,
            explicit_value: true,
        });
    }
    Ok(out)
}

pub(crate) fn write_param_value_xml(
    out: &mut String,
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<(), QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    if matches!(v, bsl_vm::Value::Undefined | bsl_vm::Value::Null) {
        out.push_str("<dcscor:value xsi:nil=\"true\"/>");
        return Ok(());
    }
    if ex.runtime().types().by_name("ValueList") == Some(v.type_id()) {
        let n = match ex
            .call_method(v, "Количество", &mut [], true)
            .map_err(code)?
        {
            bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
            _ => 0,
        };
        for i in 0..n {
            let item = ex
                .call_method(
                    v,
                    "Получить",
                    &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                    true,
                )
                .map_err(code)?;
            let inner = ex.get_member(&item, "Значение").map_err(code)?;
            write_param_value_xml(out, ex, &inner)?;
        }
        return Ok(());
    }
    if let Some(items) = array_items(ex, v)? {
        for item in &items {
            write_param_value_xml(out, ex, item)?;
        }
        return Ok(());
    }
    if ex.runtime().types().by_name("StandardBeginningDate") == Some(v.type_id()) {
        let var = ex.get_member(v, "Вариант").map_err(code)?;
        let var_txt = bsl_stdlib::api::system_enum_names(&var)
            .map(|(_, en)| en)
            .unwrap_or("Custom");
        let dt = ex.get_member(v, "Дата").map_err(code)?;
        let dt_txt = match ex
            .call_global("XMLСтрока", &mut [bsl_vm::Arg::Val(dt)])
            .map_err(code)?
        {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => "0001-01-01T00:00:00".to_string(),
        };
        out.push_str("<dcscor:value xsi:type=\"v8:StandardBeginningDate\"><v8:variant xsi:type=\"v8:StandardBeginningDateVariant\">");
        escape(var_txt, out);
        out.push_str("</v8:variant>");
        if var_txt == "Custom" {
            out.push_str("<v8:date>");
            escape(&dt_txt, out);
            out.push_str("</v8:date>");
        }
        out.push_str("</dcscor:value>");
        return Ok(());
    }
    if ex.runtime().types().by_name("StandardPeriod") == Some(v.type_id()) {
        let var = ex.get_member(v, "Вариант").map_err(code)?;
        let var_txt = bsl_stdlib::api::system_enum_names(&var)
            .map(|(_, en)| en)
            .unwrap_or("Custom");
        out.push_str("<dcscor:value xsi:type=\"v8:StandardPeriod\"><v8:variant xsi:type=\"v8:StandardPeriodVariant\">");
        escape(var_txt, out);
        out.push_str("</v8:variant>");
        if var_txt == "Custom" {
            for (prop, tag) in [
                ("ДатаНачала", "v8:startDate"),
                ("ДатаОкончания", "v8:endDate"),
            ] {
                if let Ok(d) = ex.get_member(v, prop)
                    && let Ok(bsl_vm::Value::String(s)) =
                        ex.call_global("XMLСтрока", &mut [bsl_vm::Arg::Val(d)])
                {
                    let txt = s.to_string_lossy();
                    if !txt.is_empty() && txt != "0001-01-01T00:00:00" {
                        out.push_str(&format!("<{tag}>"));
                        escape(&txt, out);
                        out.push_str(&format!("</{tag}>"));
                    }
                }
            }
        }
        out.push_str("</dcscor:value>");
        return Ok(());
    }
    let x = ex
        .call_global("XMLТипЗнч", &mut [bsl_vm::Arg::Val(v.clone())])
        .map_err(code)?;
    let tname = match ex.get_member(&x, "ИмяТипа").map_err(code)? {
        bsl_vm::Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let uri = match ex.get_member(&x, "URIПространстваИмен").map_err(code)? {
        bsl_vm::Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let xml_type = match uri.as_str() {
        "http://v8.1c.ru/8.1/data/enterprise/current-config" => format!("cfg:{tname}"),
        "http://www.w3.org/2001/XMLSchema" => format!("xs:{tname}"),
        "http://v8.1c.ru/8.1/data/core" | "http://v8.1c.ru/data" => format!("v8:{tname}"),
        "http://v8.1c.ru/8.1/data/enterprise" => format!("ent:{tname}"),
        _ if tname.contains("Ref.") => format!("cfg:{tname}"),
        _ if matches!(
            tname.as_str(),
            "decimal" | "boolean" | "string" | "dateTime"
        ) =>
        {
            format!("xs:{tname}")
        }
        _ if tname == "UUID" => "v8:UUID".to_string(),
        _ => {
            return Err(unobserved(format!(
                "a dynamic list data parameter value of XML type {{{uri}}}{tname}"
            )));
        }
    };
    let text = match ex
        .call_global("XMLСтрока", &mut [bsl_vm::Arg::Val(v.clone())])
        .map_err(code)?
    {
        bsl_vm::Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    if text.is_empty() {
        out.push_str("<dcscor:value xsi:type=\"");
        escape(&xml_type, out);
        out.push_str("\"/>");
    } else {
        out.push_str("<dcscor:value xsi:type=\"");
        escape(&xml_type, out);
        out.push_str("\">");
        escape(&text, out);
        out.push_str("</dcscor:value>");
    }
    Ok(())
}

fn write_available_param(out: &mut String, p: &OwnQueryParam) {
    out.push_str("<parameter><dataPathInt>");
    escape(&p.int_name, out);
    out.push_str("</dataPathInt>");
    if p.rus_name.is_empty() {
        out.push_str("<dataPathRus/>");
    } else {
        out.push_str("<dataPathRus>");
        escape(&p.rus_name, out);
        out.push_str("</dataPathRus>");
    }
    out.push_str("<title>");
    escape(&p.title, out);
    out.push_str("</title>");
    let ty = &p.ty;
    if ty.types.is_empty() {
        out.push_str("<valueType/><defaultValue xsi:nil=\"true\"/>");
    } else {
        out.push_str("<valueType>");
        for t in &ty.types {
            out.push_str("<v8:Type>");
            escape(&t.name.to_string(), out);
            out.push_str("</v8:Type>");
        }
        let has_ty = |wanted: &str| ty.types.iter().any(|t| t.name.to_string() == wanted);
        if has_ty("xs:decimal")
            && let Some(q) = ty.number
        {
            let sign = if q.nonnegative { "Nonnegative" } else { "Any" };
            out.push_str(&format!(
                "<v8:NumberQualifiers><v8:Digits>{}</v8:Digits><v8:FractionDigits>{}</v8:FractionDigits>\
<v8:AllowedSign>{sign}</v8:AllowedSign></v8:NumberQualifiers>",
                q.digits, q.fraction
            ));
        }
        if has_ty("xs:string")
            && let Some(q) = ty.string
        {
            let allowed = if q.fixed { "Fixed" } else { "Variable" };
            out.push_str(&format!(
                "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{allowed}</v8:AllowedLength>\
</v8:StringQualifiers>",
                q.length
            ));
        }
        if has_ty("xs:dateTime")
            && let Some(d) = ty.date
        {
            let fractions = match d {
                md_model::DateFractions::Date => "Date",
                md_model::DateFractions::Time => "Time",
                md_model::DateFractions::DateTime => "DateTime",
            };
            out.push_str(&format!(
                "<v8:DateQualifiers><v8:DateFractions>{fractions}</v8:DateFractions></v8:DateQualifiers>"
            ));
        }
        out.push_str("</valueType>");
        if ty.types.len() > 1 {
            out.push_str("<defaultValue xsi:nil=\"true\"/>");
        } else if let Some(first) = ty.types.first() {
            let tn = first.name.to_string();
            match tn.as_str() {
                "xs:string" => out.push_str("<defaultValue xsi:type=\"xs:string\"/>"),
                "xs:dateTime" => out.push_str(
                    "<defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue>",
                ),
                "xs:decimal" => {
                    out.push_str("<defaultValue xsi:type=\"xs:decimal\">0</defaultValue>")
                }
                "xs:boolean" => {
                    out.push_str("<defaultValue xsi:type=\"xs:boolean\">false</defaultValue>")
                }
                _ if tn.starts_with("cfg:EnumRef.") => {
                    out.push_str("<defaultValue xsi:type=\"");
                    escape(&tn, out);
                    out.push_str("\"/>");
                }
                _ => {
                    out.push_str("<defaultValue xsi:type=\"");
                    escape(&tn, out);
                    out.push_str("\">00000000-0000-0000-0000-000000000000</defaultValue>");
                }
            }
        }
    }
    if p.hidden {
        out.push_str("<visible>false</visible>");
    }
    out.push_str("</parameter>");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnVtPeriodKind {
    SinglePeriod,
    PeriodRange,
}

fn own_vt_period_kind(name: &str) -> Option<OwnVtPeriodKind> {
    let f = bsl_prim::fold_name(name);
    match f.as_str() {
        "остатки" | "balances" | "срезпоследних" | "slicelast" | "срезпервых" | "slicefirst" => {
            Some(OwnVtPeriodKind::SinglePeriod)
        }
        "обороты"
        | "turnovers"
        | "остаткииобороты"
        | "balancesandturnovers"
        | "оборотыдткт"
        | "turnoversdrcr"
        | "drcrturnovers"
        | "движенияссубконто"
        | "recordswithextdimensions"
        | "фактическийпериоддействия"
        | "actualactionperiod"
        | "базовыеданные"
        | "basedata" => Some(OwnVtPeriodKind::PeriodRange),
        _ => None,
    }
}

fn date_time_type_desc() -> md_model::TypeDescription {
    md_model::TypeDescription {
        types: vec![md_model::TypeRef {
            name: md_model::XmlTypeName {
                namespace: md_model::TypeNamespace::Fixed(md_model::FixedNamespace::Xs),
                local: "dateTime".to_string(),
            },
            set: false,
            type_id: None,
        }],
        date: Some(md_model::DateFractions::DateTime),
        ..Default::default()
    }
}

fn performer_type(
    cfg: &Configuration,
    task: &MdObject,
) -> Result<md_model::TypeDescription, QueryError> {
    let session = match task.prop("CurrentPerformer") {
        Some(MdValue::Ref(r)) => r.name.strip_prefix("SessionParameter.").and_then(|n| {
            cfg.objects
                .iter()
                .find(|o| o.kind == MdKind::SessionParameter && o.name == n)
        }),
        _ => None,
    };
    match session.and_then(|s| s.prop("Type")) {
        Some(MdValue::Type(t)) => Ok(t.clone()),
        _ => Err(unobserved(
            "the virtual table of the tasks by executive of a task without a current performer",
        )),
    }
}

fn performer_param(ty: &md_model::TypeDescription, tokens: &[String]) -> Option<OwnQueryParam> {
    let at = tokens.iter().enumerate().position(|(i, t)| {
        i > 0
            && tokens.get(i - 1).map(String::as_str) == Some(".")
            && (same_word(t, "ЗадачиПоИсполнителю") || same_word(t, "TasksByExecutive"))
    })?;
    if tokens.get(at + 1).map(String::as_str) == Some("(")
        && !matches!(tokens.get(at + 2).map(String::as_str), Some(")" | ","))
    {
        return None;
    }
    Some(OwnQueryParam {
        int_name: "Performer".to_string(),
        rus_name: "Исполнитель".to_string(),
        title: "Исполнитель".to_string(),
        hidden: false,
        is_vt_implicit: true,
        ty: ty.clone(),
    })
}

fn collect_own_query_params(
    ex: &mut bsl_vm::Execution,
    tokens: &[String],
    inner_base: &str,
    token_param_names: &[String],
) -> Vec<OwnQueryParam> {
    let mut out: Vec<OwnQueryParam> = Vec::new();
    let mut add_or_merge = |p: OwnQueryParam| {
        if let Some(existing) = out.iter_mut().find(|e| {
            same_word(&e.int_name, &p.int_name)
                || (!e.rus_name.is_empty() && same_word(&e.rus_name, &p.int_name))
                || (!p.rus_name.is_empty() && same_word(&e.int_name, &p.rus_name))
        }) {
            existing.hidden &= p.hidden;
            existing.is_vt_implicit |= p.is_vt_implicit;
            if existing.ty.types.is_empty() && !p.ty.types.is_empty() {
                existing.ty = p.ty;
            }
        } else {
            out.push(p);
        }
    };

    let mut i = 0usize;
    while i + 1 < tokens.len() {
        if tokens[i] == "."
            && let Some(kind) = own_vt_period_kind(&tokens[i + 1])
        {
            let (slot0_empty, slot1_empty) = if tokens.get(i + 2).map(String::as_str) == Some("(") {
                let mut depth = 1usize;
                let mut arg_idx = 0usize;
                let mut arg_has_tok = false;
                let mut empty = [false; 2];
                let mut j = i + 3;
                while j < tokens.len() && depth > 0 {
                    match tokens[j].as_str() {
                        "(" => {
                            depth += 1;
                            arg_has_tok = true;
                        }
                        ")" => {
                            depth -= 1;
                            if depth == 0 && arg_idx < 2 && !arg_has_tok {
                                empty[arg_idx] = true;
                            }
                        }
                        "," if depth == 1 => {
                            if arg_idx < 2 && !arg_has_tok {
                                empty[arg_idx] = true;
                            }
                            arg_idx += 1;
                            arg_has_tok = false;
                        }
                        _ => {
                            arg_has_tok = true;
                        }
                    }
                    j += 1;
                }
                (empty[0], empty[1] || arg_idx == 0)
            } else {
                (true, true)
            };
            match kind {
                OwnVtPeriodKind::SinglePeriod => {
                    if slot0_empty {
                        add_or_merge(OwnQueryParam {
                            int_name: "Period".to_string(),
                            rus_name: "Период".to_string(),
                            title: "Период".to_string(),
                            hidden: false,
                            is_vt_implicit: true,
                            ty: date_time_type_desc(),
                        });
                    }
                }
                OwnVtPeriodKind::PeriodRange => {
                    if slot0_empty {
                        add_or_merge(OwnQueryParam {
                            int_name: "BeginOfPeriod".to_string(),
                            rus_name: "НачалоПериода".to_string(),
                            title: "Начало периода".to_string(),
                            hidden: false,
                            is_vt_implicit: true,
                            ty: date_time_type_desc(),
                        });
                    }
                    if slot1_empty {
                        add_or_merge(OwnQueryParam {
                            int_name: "EndOfPeriod".to_string(),
                            rus_name: "КонецПериода".to_string(),
                            title: "Конец периода".to_string(),
                            hidden: false,
                            is_vt_implicit: true,
                            ty: date_time_type_desc(),
                        });
                    }
                }
            }
        }
        i += 1;
    }

    if let Ok(q) = ex.construct_by_name(
        "Запрос",
        &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(inner_base))],
    ) && let Ok(found) = ex.call_method(&q, "НайтиПараметры", &mut [], true)
        && let Ok(bsl_vm::Value::Number(cnt)) = ex.call_method(&found, "Количество", &mut [], true)
    {
        let n = cnt.to_string().parse::<usize>().unwrap_or(0);
        for idx in 0..n {
            let Ok(p) = ex.index_get(&found, &bsl_vm::Value::from(idx as i64)) else {
                continue;
            };
            let Ok(bsl_vm::Value::String(s)) = ex.get_member(&p, "Имя") else {
                continue;
            };
            let pname = s.to_string_lossy();
            if pname.is_empty() {
                continue;
            }
            let ty = ex
                .get_member(&p, "ТипЗначения")
                .ok()
                .and_then(|v| md_type(ex, &v).ok())
                .unwrap_or_default();
            add_or_merge(OwnQueryParam {
                title: title_of(&pname),
                int_name: pname,
                rus_name: String::new(),
                hidden: true,
                is_vt_implicit: false,
                ty,
            });
        }
    }
    for pname in token_param_names {
        add_or_merge(OwnQueryParam {
            title: title_of(pname),
            int_name: pname.clone(),
            rus_name: String::new(),
            hidden: true,
            is_vt_implicit: false,
            ty: md_model::TypeDescription::default(),
        });
    }

    out.sort_by_key(|p| collation_key(&p.int_name));
    out
}

pub(crate) fn xml_param_val_to_bsl(
    ex: &mut bsl_vm::Execution,
    val: &XmlParamVal,
) -> Result<bsl_vm::Value, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    match val {
        XmlParamVal::Nil => Ok(bsl_vm::Value::Undefined),
        XmlParamVal::Scalar { ty, text } => {
            if ty == "xs:string" {
                Ok(bsl_vm::Value::from(text.as_str()))
            } else if ty == "xs:boolean" {
                Ok(bsl_vm::Value::Bool(text.trim() == "true"))
            } else if matches!(
                ty.as_str(),
                "xs:decimal" | "xs:int" | "xs:integer" | "xs:double"
            ) {
                let t = text.trim();
                super::call::xml_value(ex, "Число", if t.is_empty() { "0" } else { t })
            } else if ty == "xs:dateTime" {
                let t = text.trim();
                super::call::xml_value(
                    ex,
                    "Дата",
                    if t.is_empty() {
                        "0001-01-01T00:00:00"
                    } else {
                        t
                    },
                )
            } else if ty.is_empty() {
                Ok(bsl_vm::Value::Undefined)
            } else {
                super::query::param_value(ex, ty, text.trim())
            }
        }
        XmlParamVal::StandardBeginningDate { variant, date } => {
            if variant == "Custom" {
                let d = super::call::xml_value(
                    ex,
                    "Дата",
                    if date.is_empty() {
                        "0001-01-01T00:00:00"
                    } else {
                        date
                    },
                )?;
                ex.construct_by_name("СтандартнаяДатаНачала", &mut [bsl_vm::Arg::Val(d)])
                    .map_err(code)
            } else {
                let ev =
                    bsl_stdlib::api::system_enum_value("ВариантСтандартнойДатыНачала", variant)
                        .ok_or_else(|| {
                            unobserved(format!("StandardBeginningDateVariant {variant}"))
                        })?;
                ex.construct_by_name("СтандартнаяДатаНачала", &mut [bsl_vm::Arg::Val(ev)])
                    .map_err(code)
            }
        }
        XmlParamVal::StandardPeriod {
            variant,
            start_date,
            end_date,
        } => {
            if variant == "Custom" {
                let s = super::call::xml_value(
                    ex,
                    "Дата",
                    if start_date.is_empty() {
                        "0001-01-01T00:00:00"
                    } else {
                        start_date
                    },
                )?;
                let e = super::call::xml_value(
                    ex,
                    "Дата",
                    if end_date.is_empty() {
                        "0001-01-01T00:00:00"
                    } else {
                        end_date
                    },
                )?;
                ex.construct_by_name(
                    "СтандартныйПериод",
                    &mut [bsl_vm::Arg::Val(s), bsl_vm::Arg::Val(e)],
                )
                .map_err(code)
            } else {
                let ev = bsl_stdlib::api::system_enum_value("ВариантСтандартногоПериода", variant)
                    .ok_or_else(|| unobserved(format!("StandardPeriodVariant {variant}")))?;
                ex.construct_by_name("СтандартныйПериод", &mut [bsl_vm::Arg::Val(ev)])
                    .map_err(code)
            }
        }
        XmlParamVal::Expression(expr) => {
            if same_word(expr, "CurrentDate") || same_word(expr, "ТекущаяДата") {
                ex.call_global("ТекущаяДатаСеанса", &mut [])
                    .or_else(|_| ex.call_global("ТекущаяДата", &mut []))
                    .map_err(code)
            } else {
                Ok(bsl_vm::Value::from(expr.as_str()))
            }
        }
    }
}

pub(crate) fn xml_data_param_to_list_param(
    ex: &mut bsl_vm::Execution,
    p: &XmlDataParam,
) -> Result<ListDataParam, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let (value, explicit_value) = match p.values.as_slice() {
        [] => (bsl_vm::Value::Undefined, false),
        [one] => (xml_param_val_to_bsl(ex, one)?, true),
        many => {
            let vl = ex
                .construct_by_name("СписокЗначений", &mut [])
                .map_err(code)?;
            for v in many {
                let item_val = xml_param_val_to_bsl(ex, v)?;
                ex.call_method(&vl, "Добавить", &mut [bsl_vm::Arg::Val(item_val)], false)
                    .map_err(code)?;
            }
            (vl, true)
        }
    };
    Ok(ListDataParam {
        name: p.name.clone(),
        user_setting_id: p.user_setting_id.clone(),
        used: p.used,
        value,
        explicit_value,
    })
}

fn default_value_for_param(
    ex: &mut bsl_vm::Execution,
    p: &OwnQueryParam,
) -> Result<bsl_vm::Value, QueryError> {
    if p.ty.types.len() != 1 {
        return Ok(bsl_vm::Value::Undefined);
    }
    let Some(first) = p.ty.types.first() else {
        return Ok(bsl_vm::Value::Undefined);
    };
    let tn = first.name.to_string();
    match tn.as_str() {
        "xs:string" => Ok(bsl_vm::Value::from("")),
        "xs:boolean" => Ok(bsl_vm::Value::Bool(false)),
        "xs:decimal" => super::call::xml_value(ex, "Число", "0"),
        "xs:dateTime" => super::call::xml_value(ex, "Дата", "0001-01-01T00:00:00"),
        _ if tn.starts_with("cfg:EnumRef.") => super::query::param_value(ex, &tn, ""),
        _ => super::query::param_value(ex, &tn, "00000000-0000-0000-0000-000000000000"),
    }
}

pub(crate) fn eval_dynamic_param_value(
    ex: &mut bsl_vm::Execution,
    v: &bsl_vm::Value,
) -> Result<bsl_vm::Value, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let types = ex.runtime().types();
    if types.by_name("StandardBeginningDate") == Some(v.type_id()) {
        return ex.get_member(v, "Дата").map_err(code);
    }
    if types.by_name("StandardPeriod") == Some(v.type_id()) {
        let s = ex.get_member(v, "ДатаНачала").map_err(code)?;
        let e = ex.get_member(v, "ДатаОкончания").map_err(code)?;
        return ex
            .construct_by_name(
                "СтандартныйПериод",
                &mut [bsl_vm::Arg::Val(s), bsl_vm::Arg::Val(e)],
            )
            .map_err(code);
    }
    if types.by_name("DataCompositionExpression") == Some(v.type_id()) {
        let text = match ex
            .get_member(v, "Выражение")
            .or_else(|_| ex.call_global("Строка", &mut [bsl_vm::Arg::Val(v.clone())]))
            .map_err(code)?
        {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        if same_word(text.trim(), "CurrentDate") || same_word(text.trim(), "ТекущаяДата")
        {
            return ex
                .call_global("ТекущаяДатаСеанса", &mut [])
                .or_else(|_| ex.call_global("ТекущаяДата", &mut []))
                .map_err(code);
        }
    }
    Ok(v.clone())
}

#[derive(Debug, Default)]
pub(crate) struct ResolvedOwnParams {
    pub(crate) query_params: Vec<(String, bsl_vm::Value)>,
    pub(crate) vt_period: Option<String>,
    pub(crate) vt_beg: Option<String>,
    pub(crate) vt_end: Option<String>,
}

pub(crate) fn merge_own_query_params(
    ex: &mut bsl_vm::Execution,
    own: &OwnQueryMeta,
    form_settings: &[XmlDataParam],
    runtime_settings: &[ListDataParam],
    user_params: &[XmlDataParam],
    fixed_params: &[ListDataParam],
) -> Result<ResolvedOwnParams, QueryError> {
    let find_avail = |name: &str| -> Option<&OwnQueryParam> {
        own.available_params.iter().find(|p| {
            same_word(&p.int_name, name) || (!p.rus_name.is_empty() && same_word(&p.rus_name, name))
        })
    };
    let same_param = |a: &str, b: &str| -> bool {
        if same_word(a, b) {
            return true;
        }
        match (find_avail(a), find_avail(b)) {
            (Some(pa), Some(pb)) => same_word(&pa.int_name, &pb.int_name),
            _ => false,
        }
    };

    let mut merged: Vec<ListDataParam> = if !runtime_settings.is_empty() {
        runtime_settings.to_vec()
    } else {
        let mut v = Vec::with_capacity(form_settings.len());
        for fp in form_settings {
            v.push(xml_data_param_to_list_param(ex, fp)?);
        }
        v
    };

    for up in user_params {
        let lp = xml_data_param_to_list_param(ex, up)?;
        let target = merged.iter_mut().find(|m| {
            up.user_setting_id
                .as_deref()
                .is_some_and(|uid| m.user_setting_id.as_deref() == Some(uid))
                || (!up.name.is_empty() && same_param(&m.name, &up.name))
        });
        if let Some(dst) = target {
            dst.used = lp.used;
            dst.value = lp.value;
            dst.explicit_value = lp.explicit_value;
        } else if !lp.name.is_empty() {
            merged.push(lp);
        }
    }

    for fp in fixed_params {
        if !fp.used {
            continue;
        }
        let Some(avail) = find_avail(&fp.name) else {
            continue;
        };
        if let Some(dst) = merged.iter_mut().find(|m| same_param(&m.name, &fp.name)) {
            if dst.used {
                return Err(QueryError::Code(
                    "Недопустимое значение фиксированного параметра данных".to_string(),
                ));
            }
            dst.used = true;
            dst.value = fp.value.clone();
            dst.explicit_value = fp.explicit_value;
        } else {
            merged.push(ListDataParam {
                name: avail.int_name.clone(),
                user_setting_id: None,
                used: true,
                value: fp.value.clone(),
                explicit_value: fp.explicit_value,
            });
        }
    }

    let mut resolved = ResolvedOwnParams::default();
    for item in merged {
        if !item.used {
            continue;
        }
        let avail = find_avail(&item.name);
        let raw_val = if item.explicit_value {
            item.value
        } else if let Some(av) = avail {
            default_value_for_param(ex, av)?
        } else {
            bsl_vm::Value::Undefined
        };
        let evaluated = eval_dynamic_param_value(ex, &raw_val)?;
        let explicit_name = own
            .param_names
            .iter()
            .find(|q| same_param(q, &item.name))
            .cloned();
        if let Some(qname) = explicit_name {
            resolved.query_params.push((qname, evaluated.clone()));
        }
        if let Some(av) = avail
            && av.is_vt_implicit
        {
            match av.int_name.as_str() {
                "Period" => {
                    let pname = "_yc_vt_period".to_string();
                    resolved.vt_period = Some(pname.clone());
                    resolved.query_params.push((pname, evaluated));
                }
                "BeginOfPeriod" => {
                    let pname = "_yc_vt_beg".to_string();
                    resolved.vt_beg = Some(pname.clone());
                    resolved.query_params.push((pname, evaluated));
                }
                "EndOfPeriod" => {
                    let pname = "_yc_vt_end".to_string();
                    resolved.vt_end = Some(pname.clone());
                    resolved.query_params.push((pname, evaluated));
                }
                _ => {}
            }
        }
    }
    Ok(resolved)
}

pub(crate) fn inject_vt_params(
    query: &str,
    vt_period: Option<&str>,
    vt_beg: Option<&str>,
    vt_end: Option<&str>,
) -> String {
    if vt_period.is_none() && vt_beg.is_none() && vt_end.is_none() {
        return query.to_string();
    }
    let bytes = query.as_bytes();
    let mut out = String::with_capacity(query.len() + 32);
    let mut i = 0usize;
    let mut in_str = false;
    while i < query.len() {
        let Some(ch) = query[i..].chars().next() else {
            break;
        };
        let clen = ch.len_utf8();
        if in_str {
            out.push(ch);
            if ch == '"' {
                if bytes.get(i + 1) == Some(&b'"') {
                    out.push('"');
                    i += 2;
                    continue;
                }
                in_str = false;
            }
            i += clen;
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += clen;
            continue;
        }
        if ch == '.' {
            let mut k = i + 1;
            while k < query.len() {
                let Some(c2) = query[k..].chars().next() else {
                    break;
                };
                if c2.is_alphanumeric() || c2 == '_' {
                    k += c2.len_utf8();
                } else {
                    break;
                }
            }
            let ident = &query[i + 1..k];
            if let Some(kind) = own_vt_period_kind(ident) {
                out.push('.');
                out.push_str(ident);
                let mut ws = k;
                while ws < query.len() && query[ws..].starts_with([' ', '\t', '\r', '\n']) {
                    ws += 1;
                }
                if query[ws..].starts_with('(') {
                    let mut depth = 1usize;
                    let mut s = ws + 1;
                    let mut inner_str = false;
                    let mut commas = Vec::new();
                    let mut end_paren = None;
                    while s < query.len() && depth > 0 {
                        let Some(c3) = query[s..].chars().next() else {
                            break;
                        };
                        let c3len = c3.len_utf8();
                        if inner_str {
                            if c3 == '"' {
                                if bytes.get(s + 1) == Some(&b'"') {
                                    s += 2;
                                    continue;
                                }
                                inner_str = false;
                            }
                            s += c3len;
                            continue;
                        }
                        match c3 {
                            '"' => inner_str = true,
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    end_paren = Some(s);
                                    break;
                                }
                            }
                            ',' if depth == 1 => commas.push(s),
                            _ => {}
                        }
                        s += c3len;
                    }
                    if let Some(ep) = end_paren {
                        let mut parts: Vec<String> = Vec::new();
                        let mut prev = ws + 1;
                        for cp in commas {
                            parts.push(query[prev..cp].to_string());
                            prev = cp + 1;
                        }
                        parts.push(query[prev..ep].to_string());
                        match kind {
                            OwnVtPeriodKind::SinglePeriod => {
                                if let Some(p) = vt_period
                                    && parts.first().is_some_and(|a| a.trim().is_empty())
                                {
                                    parts[0] = format!("&{p}");
                                }
                            }
                            OwnVtPeriodKind::PeriodRange => {
                                if let Some(b) = vt_beg
                                    && parts.first().is_some_and(|a| a.trim().is_empty())
                                {
                                    parts[0] = format!("&{b}");
                                }
                                if let Some(e) = vt_end {
                                    if parts.len() == 1 {
                                        parts.push(format!("&{e}"));
                                    } else if parts.get(1).is_some_and(|a| a.trim().is_empty()) {
                                        parts[1] = format!("&{e}");
                                    }
                                }
                            }
                        }
                        out.push_str(&query[k..=ws]);
                        out.push_str(&parts.join(","));
                        out.push(')');
                        i = ep + 1;
                        continue;
                    }
                } else {
                    match kind {
                        OwnVtPeriodKind::SinglePeriod => {
                            if let Some(p) = vt_period {
                                out.push_str(&format!("(&{p})"));
                            }
                        }
                        OwnVtPeriodKind::PeriodRange => match (vt_beg, vt_end) {
                            (Some(b), Some(e)) => out.push_str(&format!("(&{b}, &{e})")),
                            (Some(b), None) => out.push_str(&format!("(&{b}, )")),
                            (None, Some(e)) => out.push_str(&format!("(, &{e})")),
                            (None, None) => {}
                        },
                    }
                    i = k;
                    continue;
                }
            }
        }
        out.push(ch);
        i += clen;
    }
    out
}
