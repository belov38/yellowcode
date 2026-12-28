use crate::node::Node;
use crate::spec::{self, Init};
use bsl_vm::{Arg, CallResult, Execution, HostError, TypeId, Value};
use std::rc::Rc;

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const V8UI: &str = "http://v8.1c.ru/8.1/data/ui";
const CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
const XS: &str = "http://www.w3.org/2001/XMLSchema";
const DCSCOR: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const DCSSET: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const V8: &str = "http://v8.1c.ru/8.1/data/core";
const CHART: &str = "http://v8.1c.ru/8.2/data/chart";

const ELEMS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "DataCompositionSchema",
        "dataSource",
        "",
        "DataSources",
        "DataCompositionSchemaDataSource",
    ),
    (
        "DataCompositionSchema",
        "dataSet",
        "DataSetQuery",
        "DataSets",
        "DataCompositionSchemaDataSetQuery",
    ),
    (
        "DataCompositionSchema",
        "dataSet",
        "DataSetObject",
        "DataSets",
        "DataCompositionSchemaDataSetObject",
    ),
    (
        "DataCompositionSchema",
        "dataSet",
        "DataSetUnion",
        "DataSets",
        "DataCompositionSchemaDataSetUnion",
    ),
    (
        "DataCompositionSchemaDataSetUnion",
        "item",
        "DataSetQuery",
        "Items",
        "DataCompositionSchemaDataSetQuery",
    ),
    (
        "DataCompositionSchemaDataSetUnion",
        "item",
        "DataSetObject",
        "Items",
        "DataCompositionSchemaDataSetObject",
    ),
    (
        "DataCompositionSchema",
        "calculatedField",
        "",
        "CalculatedFields",
        "DataCompositionSchemaCalculatedField",
    ),
    (
        "DataCompositionSchema",
        "totalField",
        "",
        "TotalFields",
        "DataCompositionSchemaTotalField",
    ),
    (
        "DataCompositionSchema",
        "parameter",
        "",
        "Parameters",
        "DataCompositionSchemaParameter",
    ),
    (
        "DataCompositionSchema",
        "settingsVariant",
        "",
        "SettingVariants",
        "DataCompositionSettingsVariant",
    ),
    (
        "*DataSet",
        "field",
        "DataSetFieldField",
        "Fields",
        "DataCompositionSchemaDataSetField",
    ),
    (
        "*DataSet",
        "field",
        "DataSetFieldFolder",
        "Fields",
        "DataCompositionSchemaDataSetFieldFolder",
    ),
    (
        "*DataSet",
        "field",
        "DataSetFieldNestedDataSet",
        "Fields",
        "DataCompositionSchemaNestedDataSet",
    ),
    (
        "DataCompositionFilter",
        "item",
        "FilterItemComparison",
        "Items",
        "DataCompositionFilterItem",
    ),
    (
        "DataCompositionFilter",
        "item",
        "FilterItemGroup",
        "Items",
        "DataCompositionFilterItemGroup",
    ),
    (
        "DataCompositionFilterItemGroup",
        "item",
        "FilterItemComparison",
        "Items",
        "DataCompositionFilterItem",
    ),
    (
        "DataCompositionFilterItemGroup",
        "item",
        "FilterItemGroup",
        "Items",
        "DataCompositionFilterItemGroup",
    ),
    (
        "DataCompositionOrder",
        "item",
        "OrderItemField",
        "Items",
        "DataCompositionOrderItem",
    ),
    (
        "DataCompositionOrder",
        "item",
        "OrderItemAuto",
        "Items",
        "DataCompositionAutoOrderItem",
    ),
    (
        "DataCompositionSelectedFields",
        "item",
        "SelectedItemField",
        "Items",
        "DataCompositionSelectedField",
    ),
    (
        "DataCompositionSelectedFields",
        "item",
        "SelectedItemFolder",
        "Items",
        "DataCompositionSelectedFieldGroup",
    ),
    (
        "DataCompositionSelectedFields",
        "item",
        "SelectedItemAuto",
        "Items",
        "DataCompositionAutoSelectedField",
    ),
    (
        "DataCompositionSelectedFieldGroup",
        "item",
        "SelectedItemField",
        "Items",
        "DataCompositionSelectedField",
    ),
    (
        "DataCompositionSelectedFieldGroup",
        "item",
        "SelectedItemFolder",
        "Items",
        "DataCompositionSelectedFieldGroup",
    ),
    (
        "DataCompositionSelectedFieldGroup",
        "item",
        "SelectedItemAuto",
        "Items",
        "DataCompositionAutoSelectedField",
    ),
    (
        "DataCompositionConditionalAppearance",
        "item",
        "",
        "Items",
        "DataCompositionConditionalAppearanceItem",
    ),
    (
        "DataCompositionAppearanceFields",
        "item",
        "",
        "Items",
        "DataCompositionAppearanceField",
    ),
    (
        "DataCompositionSettings",
        "item",
        "StructureItemGroup",
        "Structure",
        "DataCompositionGroup",
    ),
    (
        "DataCompositionGroup",
        "item",
        "StructureItemGroup",
        "Structure",
        "DataCompositionGroup",
    ),
    (
        "DataCompositionSettings",
        "item",
        "StructureItemChart",
        "Structure",
        "DataCompositionChart",
    ),
    (
        "DataCompositionGroup",
        "item",
        "StructureItemChart",
        "Structure",
        "DataCompositionChart",
    ),
    (
        "DataCompositionSettings",
        "item",
        "StructureItemTable",
        "Structure",
        "DataCompositionTable",
    ),
    (
        "DataCompositionGroup",
        "item",
        "StructureItemTable",
        "Structure",
        "DataCompositionTable",
    ),
    (
        "DataCompositionTable",
        "column",
        "",
        "Columns",
        "DataCompositionTableGroup",
    ),
    (
        "DataCompositionTable",
        "row",
        "",
        "Rows",
        "DataCompositionTableGroup",
    ),
    (
        "DataCompositionSettingStructureItemCollection",
        "item",
        "StructureItemGroup",
        "",
        "DataCompositionGroup",
    ),
    (
        "DataCompositionTableGroup",
        "item",
        "",
        "Structure",
        "DataCompositionTableGroup",
    ),
    (
        "DataCompositionChart",
        "point",
        "",
        "Points",
        "DataCompositionChartGroup",
    ),
    (
        "DataCompositionChart",
        "series",
        "",
        "Series",
        "DataCompositionChartGroup",
    ),
    (
        "DataCompositionChartGroup",
        "item",
        "",
        "Structure",
        "DataCompositionChartGroup",
    ),
    (
        "DataCompositionGroupFields",
        "item",
        "GroupItemField",
        "Items",
        "DataCompositionGroupField",
    ),
    (
        "DataCompositionGroupFields",
        "item",
        "GroupItemAuto",
        "Items",
        "DataCompositionAutoGroupField",
    ),
];

const RENAMES: &[(&str, &str, &str)] = &[
    ("*", "left", "LeftValue"),
    ("*", "right", "RightValue"),
    (
        "DataCompositionConditionalAppearanceItem",
        "selection",
        "Fields",
    ),
    ("DataCompositionGroup", "groupItems", "GroupFields"),
    ("DataCompositionChartGroup", "groupItems", "GroupFields"),
    ("DataCompositionTableGroup", "groupItems", "GroupFields"),
    ("*", "groupState", "State"),
    ("*", "periodAdditionType", "AdditionType"),
    ("*", "periodAdditionBegin", "BeginOfPeriod"),
    ("*", "periodAdditionEnd", "EndOfPeriod"),
    ("*", "autoFillFields", "AutoFillAvailableFields"),
    ("*", "availableAsField", "IncludeInAvailableFields"),
    (
        "DataCompositionSchemaDataSetField",
        "inputParameters",
        "EditParameters",
    ),
    (
        "DataCompositionSchemaCalculatedField",
        "inputParameters",
        "EditParameters",
    ),
    (
        "DataCompositionSchemaParameter",
        "inputParameters",
        "EditParameters",
    ),
];

pub(crate) const SKIPPED: &str = "\u{0}skipped structure items";
pub(crate) const TOTAL_GROUPS: &str = "\u{0}groupings of a resource";

pub(crate) const TEMPLATES: &str = "\u{0}layout templates";

pub(crate) const TEMPLATES_UNREAD: &str = "\u{0}layout templates unread";

pub(crate) const LINKS: &str = "\u{0}data set links";
pub(crate) const ROLE: &str = "\u{0}field role";

pub(crate) const USER_FIELDS: &str = "\u{0}user fields";
pub(crate) const VALUE_RAW: &str = "\u{0}value raw";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserFieldExpr {
    pub data_path: String,
    pub title: String,
    pub detail_expression: String,
    pub total_expression: String,
}

pub fn settings_user_field_expressions(settings: &Value) -> Vec<UserFieldExpr> {
    let Some(node) = settings.as_object().and_then(crate::node::rc_of_obj) else {
        return Vec::new();
    };
    let Some(Value::String(raw)) = node.prop_value(USER_FIELDS) else {
        return Vec::new();
    };
    let raw = raw.to_string_lossy();
    let Ok(doc) = xml_tree::parse(&raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        let ty = X(item).xsi().map(|(_, l)| l).unwrap_or_default();
        if ty != "UserFieldExpression" {
            continue;
        }
        let child = |n: &str| {
            item.children()
                .find(|c| c.is_element() && c.tag_name().name() == n)
        };
        let text = |n: &str| child(n).and_then(|c| c.text()).unwrap_or("").to_string();
        let title = child("title")
            .or_else(|| child("lwsTitle"))
            .map(local_string_xml)
            .unwrap_or_default();
        out.push(UserFieldExpr {
            data_path: text("dataPath"),
            title,
            detail_expression: text("detailExpression"),
            total_expression: text("totalExpression"),
        });
    }
    out
}

const TEMPLATE_ELEMS: &[&str] = &[
    "template",
    "fieldTemplate",
    "groupTemplate",
    "groupHeaderTemplate",
    "totalFieldsTemplate",
];

fn fail(what: &str) -> bsl_vm::CallError {
    HostError::not_implemented("СхемаКомпоновкиДанных", what).into()
}

pub fn schema_from_xml(ex: &mut Execution, xml: &[u8]) -> CallResult<Value> {
    let doc = parse(xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "DataCompositionSchema" {
        return Err(fail("корень XML не DataCompositionSchema"));
    }
    let node = Node::new_rc("DataCompositionSchema").ok_or_else(|| fail("тип"))?;
    if let Some(variants) = node.child("SettingVariants") {
        variants.drop_items();
    }
    read_into(ex, X(root), &node)?;
    node.own_variant();
    Ok(node.into_value())
}

pub fn settings_from_xml(ex: &mut Execution, xml: &[u8]) -> CallResult<Value> {
    let doc = parse(xml)?;
    let node = Node::new_rc("DataCompositionSettings").ok_or_else(|| fail("тип"))?;
    read_into(ex, X(doc.root_element()), &node)?;
    Ok(node.into_value())
}

fn user_item_spec_id(xsi: &str) -> Option<&'static str> {
    Some(match xsi {
        "Filter" => "DataCompositionFilter",
        "Order" => "DataCompositionOrder",
        "ConditionalAppearance" => "DataCompositionConditionalAppearance",
        "Selection" => "DataCompositionSelectedFields",
        "SettingStructure" => "DataCompositionSettingStructureItemCollection",
        "FilterItemComparison" => "DataCompositionFilterItem",
        "FilterItemGroup" => "DataCompositionFilterItemGroup",
        "SettingsParameterValue" => "DataCompositionSettingsParameterValue",
        "StructureItemGroup" => "DataCompositionGroup",
        "StructureItemTable" => "DataCompositionTable",
        "StructureItemChart" => "DataCompositionChart",
        "TableGroup" => "DataCompositionTableGroup",
        "ChartGroup" => "DataCompositionChartGroup",
        "ConditionalAppearanceItem" => "DataCompositionConditionalAppearanceItem",
        "SelectedItemField" => "DataCompositionSelectedField",
        "SelectedItemFolder" => "DataCompositionSelectedFieldGroup",
        "SelectedItemAuto" => "DataCompositionAutoSelectedField",
        "OrderItemField" => "DataCompositionOrderItem",
        "OrderItemAuto" => "DataCompositionAutoOrderItem",
        _ => return None,
    })
}

pub(crate) fn read_user_settings_into<S: Src>(
    ex: &mut Execution,
    el: S,
    node: &Rc<Node>,
) -> CallResult<()> {
    let Some(items) = node.child("Items") else {
        return Ok(());
    };
    for c in el.kids() {
        if c.name() == "additionalProperties" {
            let extra = additional_properties(ex, c)?;
            node.set_tracked_structure("AdditionalProperties", extra);
            continue;
        }
        if c.name() != "item" {
            continue;
        }
        let xsi = c.xsi().map(|(_, l)| l).unwrap_or_default();
        let Some(spec_id) = user_item_spec_id(&xsi) else {
            continue;
        };
        let Some(child) = items.push_new(spec_id) else {
            continue;
        };
        if spec_id == "DataCompositionSettingsParameterValue" {
            child.assign("Use", Value::Bool(true));
        }
        if child.spec_prop("ViewMode").is_some()
            && let Some(auto) = platform_catalog::catalog()
                .find_type("DataCompositionSettingsItemViewMode")
                .and_then(|t| bsl_stdlib::enums::enum_value(t, "Auto"))
        {
            child.assign("ViewMode", auto);
        }
        read_into(ex, c, &child)?;
        child.set_user(true);
    }
    Ok(())
}

fn additional_properties<S: Src>(ex: &mut Execution, el: S) -> CallResult<Value> {
    if el.nil() {
        return Err(fail("ДополнительныеСвойства: не структура"));
    }
    if el.raw_is_data() {
        let v = el.object_value(ex)?;
        return match bsl_stdlib::structure_fields(&v) {
            Some(_) => Ok(v),
            None => Err(fail("ДополнительныеСвойства: не структура")),
        };
    }
    let mut fields: Vec<(String, Value)> = Vec::new();
    for p in el.kids() {
        if p.name() != "Property" {
            return Err(fail("ДополнительныеСвойства: элемент не свойство"));
        }
        let name = p
            .attr("name")
            .ok_or_else(|| fail("ДополнительныеСвойства: свойство без имени"))?;
        let v = match p.kids().into_iter().find(|k| k.name() == "Value") {
            Some(k) if k.nil() => Value::Undefined,
            Some(k) => value(ex, k)?,
            None => Value::Undefined,
        };
        fields.push((name, v));
    }
    Ok(bsl_stdlib::new_structure(
        fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect(),
    ))
}

pub fn user_settings_from_xml(ex: &mut Execution, xml: &[u8]) -> CallResult<Value> {
    let doc = parse(xml)?;
    let node = Node::new_rc("DataCompositionUserSettings").ok_or_else(|| fail("тип"))?;
    read_user_settings_into(ex, X(doc.root_element()), &node)?;
    Ok(node.into_value())
}

pub fn chart_color_keys(settings: &Value, ru: bool) -> Vec<String> {
    let Some(root) = crate::node::rc_of(settings).filter(|n| n.key() == "DataCompositionSettings")
    else {
        return Vec::new();
    };
    let base = if ru {
        "Общее/ЦветаДиаграммы"
    } else {
        "Common/ChartColors"
    };
    let mut out = Vec::new();
    if let Some(structure) = root.child("Structure") {
        collect_chart_keys(&structure, base, &mut out);
    }
    out
}

fn collect_chart_keys(coll: &Rc<Node>, base: &str, out: &mut Vec<String>) {
    for item in coll.items_rc() {
        if item.key() == "DataCompositionChart" {
            let key = chart_color_key(&item, base);
            if !key.is_empty() && !out.contains(&key) {
                out.push(key);
            }
        }
        if item.key() == "DataCompositionGroup"
            && let Some(sub) = item.child("Structure")
        {
            collect_chart_keys(&sub, base, out);
        }
    }
}

fn chart_color_key(chart: &Rc<Node>, base: &str) -> String {
    let mut save_mode = 0u8;
    let mut key_str = String::new();
    if let Some(out_params) = chart.child("OutputParameters")
        && let Some(chart_type) = out_params
            .param("ChartType")
            .or_else(|| out_params.param("ТипДиаграммы"))
        && let Some(nested) = chart_type.nested_values()
    {
        for p in nested.items_rc() {
            let used = matches!(p.prop_value("Use"), Some(Value::Bool(true)));
            if !used {
                continue;
            }
            let pname = p
                .prop_value("Parameter")
                .and_then(|v| crate::field::path_of(&v, crate::field::Kind::Parameter))
                .unwrap_or_default();
            if pname.eq_ignore_ascii_case("ChartType.SaveColors")
                || pname.eq_ignore_ascii_case("SaveColors")
                || pname.eq_ignore_ascii_case("ТипДиаграммы.СпособСохраненияЦветов")
                || pname.eq_ignore_ascii_case("СпособСохраненияЦветов")
            {
                let mode_name = p
                    .prop_value("Value")
                    .and_then(|val| {
                        if let Some(ev) = bsl_stdlib::enums::as_enum_value(&val) {
                            Some(ev.name_en().to_string())
                        } else if let Value::String(s) = val {
                            Some(s.to_string_lossy())
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        p.prop_value(VALUE_RAW).and_then(|v| match v {
                            Value::String(s) => {
                                xml_tree::parse(&s.to_string_lossy()).ok().and_then(|d| {
                                    d.root_element().text().map(|t| t.trim().to_string())
                                })
                            }
                            _ => None,
                        })
                    });
                if let Some(name) = mode_name {
                    save_mode = match name.as_str() {
                        "Auto" => 0,
                        "ForUser" => 1,
                        "ForCurrentResult" => 2,
                        "ByKeyForUser" => 3,
                        "DontUse" => 4,
                        _ => 0,
                    };
                }
            }
            if (pname.eq_ignore_ascii_case("ChartType.SaveColorsKey")
                || pname.eq_ignore_ascii_case("SaveColorsKey")
                || pname.eq_ignore_ascii_case("ТипДиаграммы.КлючСохраненияЦветов")
                || pname.eq_ignore_ascii_case("КлючСохраненияЦветов"))
                && let Some(Value::String(s)) = p.prop_value("Value")
            {
                key_str = s.to_string_lossy();
            }
        }
    }
    if save_mode == 0 {
        save_mode = if key_str.is_empty() { 1 } else { 3 };
    }
    match save_mode {
        1 => base.to_string(),
        3 if !key_str.is_empty() => format!("{base}/{key_str}"),
        3 => format!("{base}/"),
        _ => String::new(),
    }
}

pub(crate) struct UserItem {
    pub id: String,
    pub kind: String,
    pub used: bool,
    pub value: Option<Value>,
    pub comparison: Option<String>,
    pub rights: Vec<Value>,
}

pub(crate) fn user_items(ex: &mut Execution, xml: &str) -> CallResult<Vec<UserItem>> {
    let doc = parse(xml.as_bytes())?;
    let mut out = Vec::new();
    for it in doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        let kid = |n: &str| {
            it.children()
                .find(|c| c.is_element() && c.tag_name().name() == n)
        };
        let kind = X(it).xsi().map(|(_, l)| l).unwrap_or_default();
        let id = kid("userSettingID")
            .and_then(|c| c.text())
            .unwrap_or("")
            .to_string();
        let used = kid("use").and_then(|c| c.text()) != Some("false");
        let vals: Vec<_> = it
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "value")
            .collect();
        let given = match vals.as_slice() {
            [] => None,
            [v] if X(*v).nil() && kind == "SettingsParameterValue" => Some(Value::Undefined),
            [v] => Some(value(ex, X(*v))?),
            many => {
                let mut list = Vec::new();
                for v in many {
                    let x = if X(*v).nil() {
                        Value::Undefined
                    } else {
                        value(ex, X(*v))?
                    };
                    list.push((x, String::new(), false));
                }
                Some(bsl_stdlib::new_value_list(list))
            }
        };
        let comparison = kid("comparisonType")
            .and_then(|c| c.text())
            .map(str::to_string);
        let mut rights = Vec::new();
        for r in it
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "right")
        {
            rights.push(value(ex, X(r))?);
        }
        out.push(UserItem {
            id,
            kind,
            used,
            value: given,
            comparison,
            rights,
        });
    }
    Ok(out)
}

fn parse(xml: &[u8]) -> CallResult<roxmltree::Document<'_>> {
    let text = std::str::from_utf8(xml).map_err(|_| fail("XML не UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    xml_tree::parse(text).map_err(|e| fail(&format!("XML: {e}")))
}

pub(crate) trait Src: Copy {
    fn name(self) -> String;
    fn xsi(self) -> Option<(String, String)>;
    fn kids(self) -> Vec<Self>;
    fn text(self) -> String;
    fn nil(self) -> bool;
    fn object_value(self, ex: &mut Execution) -> CallResult<Value>;
    fn raw(self) -> Option<String> {
        None
    }
    fn namespace_of(self, _prefix: &str) -> Option<String> {
        None
    }
    fn type_description(self, _ex: &mut Execution) -> Option<Value> {
        None
    }
    fn attr(self, _name: &str) -> Option<String> {
        None
    }
    fn raw_is_data(self) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
struct X<'a>(roxmltree::Node<'a, 'a>);

impl Src for X<'_> {
    fn name(self) -> String {
        self.0.tag_name().name().to_owned()
    }
    fn xsi(self) -> Option<(String, String)> {
        let t = self.0.attribute((XSI, "type"))?;
        let (ns, local) = match t.split_once(':') {
            Some((prefix, local)) => (self.0.lookup_namespace_uri(Some(prefix)), local),
            None => (self.0.lookup_namespace_uri(None), t),
        };
        Some((ns.unwrap_or("").to_owned(), local.to_owned()))
    }
    fn kids(self) -> Vec<Self> {
        self.0
            .children()
            .filter(|c| c.is_element())
            .map(X)
            .collect()
    }
    fn text(self) -> String {
        self.0.text().unwrap_or("").to_owned()
    }
    fn nil(self) -> bool {
        self.0.attribute((XSI, "nil")) == Some("true")
    }
    fn object_value(self, ex: &mut Execution) -> CallResult<Value> {
        xdto_value(ex, self.0)
    }
    fn raw(self) -> Option<String> {
        fragment(self.0).ok()
    }
    fn namespace_of(self, prefix: &str) -> Option<String> {
        self.0.lookup_namespace_uri(Some(prefix)).map(str::to_owned)
    }
    fn attr(self, name: &str) -> Option<String> {
        self.0.attribute(name).map(str::to_owned)
    }
    fn type_description(self, ex: &mut Execution) -> Option<Value> {
        let text = fragment(self.0).ok()?;
        let reader_ty = platform_catalog::catalog().find_type("XMLReader")?;
        let td_ty = platform_catalog::catalog().find_type("TypeDescription")?;
        let reader = ex.construct(reader_ty, &mut []).ok()?;
        ex.call_method(
            &reader,
            "УстановитьСтроку",
            &mut [Arg::Val(Value::from(text.as_str()))],
            false,
        )
        .ok()?;
        ex.call_method(&reader, "Прочитать", &mut [], true).ok()?;
        let with = ex.global_property("СериализаторXDTO").ok()?;
        let v = ex
            .call_method(
                &with,
                "ПрочитатьXML",
                &mut [
                    Arg::Val(reader),
                    Arg::Val(Value::Type(TypeId::of_catalog(td_ty))),
                ],
                true,
            )
            .ok()?;
        bsl_stdlib::type_description_of(&v).map(|_| v)
    }
}

fn local_string<S: Src>(el: S) -> String {
    for item in el.kids().into_iter().filter(|c| c.name() == "item") {
        if let Some(c) = item.kids().into_iter().find(|c| c.name() == "content") {
            return c.text();
        }
    }
    el.text()
}

pub(crate) fn local_string_xml(el: roxmltree::Node) -> String {
    local_string(X(el))
}

pub(crate) fn value_of_xml(ex: &mut Execution, el: roxmltree::Node) -> CallResult<Value> {
    value(ex, X(el))
}

pub(crate) fn read_xml_into(
    ex: &mut Execution,
    el: roxmltree::Node,
    node: &Rc<Node>,
) -> CallResult<()> {
    read_into(ex, X(el), node)
}

fn value<S: Src>(ex: &mut Execution, el: S) -> CallResult<Value> {
    if el.nil() {
        return Ok(Value::Null);
    }
    let text = el.text();
    let Some((ns, local)) = el.xsi() else {
        return Ok(Value::from(text.as_str()));
    };
    if matches!(ns.as_str(), V8UI | DCSSET | CHART | DCSCOR)
        && let Some(t) = platform_catalog::catalog().find_type(&local)
        && platform_catalog::catalog()
            .type_info(t)
            .xdto
            .as_ref()
            .is_some_and(|x| x.namespace == ns && x.name == local)
        && let Some(v) = bsl_stdlib::enums::enum_value(t, &text)
    {
        return Ok(v);
    }
    if ns == CFG
        && let Some(v) = config_ref(ex, &local, &text)?
    {
        return Ok(v);
    }
    match (ns.as_str(), local.as_str()) {
        (DCSCOR, "DesignTimeValue") => Ok(design_time_value(ex, &text)),
        (DCSCOR, "Field") => Ok(crate::field::new_field(&text)),
        (DCSCOR, "Parameter") => Ok(crate::field::new_parameter(&text)),
        (XS, "string") => Ok(Value::from(text.as_str())),
        (V8, "LocalStringType") => Ok(Value::from(local_string(el).as_str())),
        (XS, "boolean") => Ok(Value::Bool(text == "true")),
        (XS, "decimal") => Ok(bsl_stdlib::from_xml_string(ex, TypeId::NUMBER, &text)?),
        (XS, "dateTime") => Ok(bsl_stdlib::from_xml_string(ex, TypeId::DATE, &text)?),
        (V8UI, "ChartType") => Ok(platform_catalog::catalog()
            .find_type("ChartType")
            .and_then(|t| bsl_stdlib::enums::enum_value(t, &text))
            .unwrap_or(Value::Undefined)),
        (DCSSET, "DataCompositionTextOutputType") => Ok(platform_catalog::catalog()
            .find_type("ТипВыводаТекстаКомпоновкиДанных")
            .and_then(|t| bsl_stdlib::enums::enum_value(t, &text))
            .unwrap_or(Value::Undefined)),
        (V8UI, "Color") if style_prefix(el, &text).is_some() => {
            let name = style_prefix(el, &text).unwrap_or_default();
            let t = platform_catalog::catalog()
                .find_type("ЦветаСтиля")
                .ok_or_else(|| fail("ЦветаСтиля"))?;
            let styles = ex.system_enum(t)?;
            Ok(ex.get_member(&styles, &name).unwrap_or(Value::Undefined))
        }
        _ => Ok(el.object_value(ex).unwrap_or(Value::Undefined)),
    }
}

pub(crate) fn collection_prop(key: &str, name: &str) -> Option<(&'static str, &'static str)> {
    let (coll, rest) = match key {
        "DataCompositionSettings"
        | "DataCompositionGroup"
        | "DataCompositionTableGroup"
        | "DataCompositionChartGroup" => ("Structure", name.strip_prefix("items")?),
        "DataCompositionTable" => match name.strip_prefix("rows") {
            Some(r) => ("Rows", r),
            None => ("Columns", name.strip_prefix("columns")?),
        },
        "DataCompositionChart" => match name.strip_prefix("points") {
            Some(r) => ("Points", r),
            None => ("Series", name.strip_prefix("series")?),
        },
        _ => return None,
    };
    let en = match rest {
        "ViewMode" => "ViewMode",
        "UserSettingID" => "UserSettingID",
        "UserSettingPresentation" => "UserSettingPresentation",
        _ => return None,
    };
    Some((coll, en))
}

fn config_ref(ex: &mut Execution, local: &str, text: &str) -> CallResult<Option<Value>> {
    let Some((kind, name)) = local.split_once('.') else {
        return Ok(None);
    };
    let managers = match kind {
        "CatalogRef" => "Справочники",
        "DocumentRef" => "Документы",
        "EnumRef" => "Перечисления",
        _ => return Ok(None),
    };
    let all = ex.global_property(managers)?;
    let manager = ex.get_member(&all, name)?;
    let text = text.trim();
    let empty = text.is_empty() || text == "00000000-0000-0000-0000-000000000000";
    if empty {
        return Ok(Some(ex.call_method(
            &manager,
            "ПустаяСсылка",
            &mut [],
            true,
        )?));
    }
    if kind == "EnumRef" {
        return Ok(Some(ex.get_member(&manager, text)?));
    }
    let uuid = ex.construct_by_name(
        "УникальныйИдентификатор",
        &mut [Arg::Val(Value::from(text))],
    )?;
    Ok(Some(ex.call_method(
        &manager,
        "ПолучитьСсылку",
        &mut [Arg::Val(uuid)],
        true,
    )?))
}

fn plain_value(v: &Value) -> bool {
    match v {
        Value::Object(_) => {
            bsl_stdlib::enums::as_enum_value(v).is_some() || crate::field::field_path(v).is_some()
        }
        _ => true,
    }
}

fn design_time_value(ex: &mut Execution, text: &str) -> Value {
    const MANAGERS: &[(&str, &str)] = &[
        ("Справочник", "Справочники"),
        ("Документ", "Документы"),
        ("Перечисление", "Перечисления"),
        ("ПланВидовХарактеристик", "ПланыВидовХарактеристик"),
        ("ПланСчетов", "ПланыСчетов"),
        ("ПланВидовРасчета", "ПланыВидовРасчета"),
        ("ПланОбмена", "ПланыОбмена"),
        ("БизнесПроцесс", "БизнесПроцессы"),
        ("Задача", "Задачи"),
    ];
    let parts: Vec<&str> = text.split('.').collect();
    if let [kind, name, item] = parts.as_slice()
        && let Some((_, global)) = MANAGERS.iter().find(|(k, _)| k == kind)
        && let Ok(managers) = ex.global_property(global)
        && let Ok(manager) = ex.get_member(&managers, name)
    {
        let v = if *item == "ПустаяСсылка" {
            ex.call_method(&manager, item, &mut [], true)
        } else {
            ex.get_member(&manager, item)
        };
        if let Ok(v) = v {
            return v;
        }
    }
    if let [kind, name] = parts.as_slice()
        && MANAGERS.iter().any(|(k, _)| k == kind)
        && let Ok(v @ Value::Type(_)) = ex.call_global(
            "Тип",
            &mut [Arg::Val(Value::from(
                format!("{kind}Ссылка.{name}").as_str(),
            ))],
        )
    {
        return v;
    }
    Value::from(text)
}

fn style_prefix<S: Src>(el: S, text: &str) -> Option<String> {
    let (prefix, name) = text.trim().split_once(':')?;
    (el.namespace_of(prefix).as_deref() == Some("http://v8.1c.ru/8.1/data/ui/style"))
        .then(|| name.to_string())
}

fn xdto_value(ex: &mut Execution, el: roxmltree::Node) -> CallResult<Value> {
    let text = fragment(el)?;
    let read = |ex: &mut Execution, global: &str| -> CallResult<Value> {
        let ty = platform_catalog::catalog()
            .find_type("XMLReader")
            .ok_or_else(|| fail("ЧтениеXML"))?;
        let reader = ex.construct(ty, &mut [])?;
        ex.call_method(
            &reader,
            "УстановитьСтроку",
            &mut [Arg::Val(Value::from(text.as_str()))],
            false,
        )?;
        ex.call_method(&reader, "Прочитать", &mut [], true)?;
        let with = ex.global_property(global)?;
        Ok(ex.call_method(&with, "ПрочитатьXML", &mut [Arg::Val(reader)], true)?)
    };
    match read(ex, "СериализаторXDTO") {
        Ok(v) => Ok(v),
        Err(e)
            if el
                .attribute((XSI, "type"))
                .and_then(|t| t.split_once(':'))
                .is_some_and(|(p, _)| el.lookup_namespace_uri(Some(p)) == Some(CHART)) =>
        {
            read(ex, "ФабрикаXDTO").map_err(|_| e)
        }
        Err(e) => Err(e),
    }
}

fn fragment(el: roxmltree::Node) -> CallResult<String> {
    let src = el.document().input_text();
    let fragment = src.get(el.range()).ok_or_else(|| fail("фрагмент XML"))?;
    let name_end = fragment
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .ok_or_else(|| fail("фрагмент XML"))?;
    let mut decls = String::new();
    for ns in el.namespaces() {
        let attr = match ns.name() {
            Some(p) => format!(" xmlns:{p}=\"{}\"", ns.uri()),
            None => format!(" xmlns=\"{}\"", ns.uri()),
        };
        if !fragment
            .get(..fragment.find('>').unwrap_or(0))
            .unwrap_or("")
            .contains(attr.trim_start())
        {
            decls.push_str(&attr);
        }
    }
    Ok(format!(
        "{}{}{}",
        fragment.get(..name_end).unwrap_or(""),
        decls,
        fragment.get(name_end..).unwrap_or("")
    ))
}

pub(crate) const TYPES_UNREAD: &str = "#valueType unread";
pub(crate) const EDIT_READ: &str = "#inputParameters read";

pub(crate) fn prop_name_of(container: &str, element: &str) -> Option<&'static str> {
    if let Some((_, _, p)) = RENAMES
        .iter()
        .find(|(c, e, _)| (*c == "*" || *c == container) && *e == element)
    {
        return Some(p);
    }
    let spec = spec::find(container)?;
    spec.props
        .iter()
        .find(|p| {
            let mut c = p.en.chars();
            c.next()
                .is_some_and(|f| f.to_ascii_lowercase().to_string() + c.as_str() == element)
        })
        .map(|p| p.en)
}

fn elem_spec(container: &str, element: &str, xsi: &str) -> Option<(&'static str, &'static str)> {
    let dataset = container.starts_with("DataCompositionSchemaDataSet")
        && container != "DataCompositionSchemaDataSets";
    ELEMS
        .iter()
        .find(|(c, e, t, _, _)| {
            (*c == container || (*c == "*DataSet" && dataset))
                && *e == element
                && (t.is_empty() || *t == xsi)
        })
        .map(|(_, _, _, coll, key)| (*coll, *key))
}

pub(crate) fn read_into<S: Src>(ex: &mut Execution, el: S, node: &Rc<Node>) -> CallResult<()> {
    let key = node.key();
    let rights: Vec<S> = el
        .kids()
        .into_iter()
        .filter(|c| c.name() == "right")
        .collect();
    let several = rights.len() > 1;
    if several {
        let ty = platform_catalog::catalog()
            .find_type("ValueList")
            .ok_or_else(|| fail("СписокЗначений"))?;
        let list = ex.construct(ty, &mut [])?;
        for r in &rights {
            let v = value(ex, *r)?;
            ex.call_method(&list, "Добавить", &mut [Arg::Val(v)], false)?;
        }
        node.assign("RightValue", list);
    }
    let is_param_val = matches!(
        key,
        "DataCompositionSettingsParameterValue"
            | "DataCompositionParameterValue"
            | "OutputParameterValue"
    );
    let param_vals: Vec<S> = if is_param_val {
        el.kids()
            .into_iter()
            .filter(|c| c.name() == "value")
            .collect()
    } else {
        Vec::new()
    };
    let several_values = param_vals.len() > 1;
    if several_values {
        let ty = platform_catalog::catalog()
            .find_type("ValueList")
            .ok_or_else(|| fail("СписокЗначений"))?;
        let list = ex.construct(ty, &mut [])?;
        for v_el in &param_vals {
            let v = if v_el.nil() {
                Value::Undefined
            } else {
                value(ex, *v_el)?
            };
            ex.call_method(&list, "Добавить", &mut [Arg::Val(v)], false)?;
        }
        node.assign("Value", list);
    }
    for c in el.kids() {
        let name = c.name();
        let name = name.as_str();
        if (name == "right" && several) || (name == "value" && several_values) {
            continue;
        }
        let xsi = c.xsi().map(|(_, l)| l).unwrap_or_default();
        let xsi = xsi.as_str();
        if let Some((coll, elem)) = elem_spec(key, name, xsi) {
            let target = if coll.is_empty() {
                Some(node.clone())
            } else {
                node.child(coll)
            };
            let Some(target) = target else { continue };
            let Some(child) = target.push_new(elem) else {
                continue;
            };
            read_into(ex, c, &child)?;
            continue;
        }
        if name == "item"
            && matches!(
                key,
                "DataCompositionSettingsParameterValue"
                    | "DataCompositionParameterValue"
                    | "OutputParameterValue"
            )
        {
            if let Some(coll) = node.nested_values()
                && let Some(item) = coll.default_elem().and_then(|e| coll.push_new(e))
            {
                item.assign("Use", Value::Bool(true));
                read_into(ex, c, &item)?;
                if item.prop_value("Value").is_some_and(|v| !plain_value(&v)) {
                    let pname = item
                        .prop_value("Parameter")
                        .and_then(|v| crate::field::path_of(&v, crate::field::Kind::Parameter))
                        .unwrap_or_default();
                    if let Some(raw) = c
                        .kids()
                        .into_iter()
                        .find(|k| k.name() == "value")
                        .and_then(Src::raw)
                    {
                        let mut all = match node.prop_value(crate::node::NESTED_RAW) {
                            Some(Value::String(s)) => s.to_string_lossy(),
                            _ => String::new(),
                        };
                        if !all.is_empty() {
                            all.push('\u{2}');
                        }
                        all.push_str(&pname);
                        all.push('\u{1}');
                        all.push_str(&raw);
                        node.assign(crate::node::NESTED_RAW, Value::from(all.as_str()));
                    }
                    coll.pop_item();
                }
            }
            continue;
        }
        if name == "item" && node.spec_methods().contains(&"SetParameterValue") {
            let pname = c
                .kids()
                .into_iter()
                .find(|x| x.name() == "parameter")
                .map(Src::text)
                .unwrap_or_default();
            let item = match node.param(&pname) {
                Some(item) => Some(item),
                None => node
                    .child("Items")
                    .and_then(|items| items.push_new(items.default_elem()?)),
            };
            if let Some(item) = item {
                item.assign("Use", Value::Bool(true));
                read_into(ex, c, &item)?;
            }
            continue;
        }
        if name == "inputParameters" {
            node.assign(EDIT_READ, Value::Bool(true));
        }
        if name == "availableValue" && key == "DataCompositionSchemaParameter" {
            let kids = c.kids();
            let known = kids
                .iter()
                .all(|k| matches!(k.name().as_str(), "value" | "presentation"));
            let v = kids.iter().find(|k| k.name() == "value");
            let read = match (known, v) {
                (true, Some(v)) => {
                    let x = value(ex, *v)?;
                    (v.nil() || !matches!(x, Value::Undefined)).then_some(x)
                }
                _ => None,
            };
            match read {
                Some(value) => {
                    let text = kids
                        .iter()
                        .find(|k| k.name() == "presentation")
                        .map(|p| local_string(*p))
                        .unwrap_or_default();
                    let mut items = node
                        .prop_value(crate::node::AVAILABLE_VALUES)
                        .and_then(|l| bsl_stdlib::value_list_items(&l))
                        .unwrap_or_default();
                    items.push((value, text, false));
                    node.assign(
                        crate::node::AVAILABLE_VALUES,
                        bsl_stdlib::new_value_list(items),
                    );
                }
                None => node.assign(crate::node::AVAILABLE_UNREAD, Value::Bool(true)),
            }
            continue;
        }
        if matches!(
            key,
            "DataCompositionSelectedField" | "DataCompositionSelectedFieldGroup"
        ) && name == "lwsTitle"
        {
            node.assign("Title", Value::from(local_string(c).as_str()));
            continue;
        }
        if key == "DataCompositionSchemaDataSetField" && name == "role" {
            let kid = |n: &str| {
                c.kids()
                    .into_iter()
                    .find(|k| k.name() == n)
                    .map(Src::text)
                    .unwrap_or_default()
            };
            let mut parts = Vec::new();
            if kid("dimension") == "true" {
                parts.push("dimension".to_string());
            }
            if kid("balance") == "true" {
                parts.push(format!(
                    "balance:{}:{}",
                    kid("balanceType"),
                    kid("balanceGroupName")
                ));
            }
            let n = kid("periodNumber");
            if !n.is_empty() {
                parts.push(format!("period:{n}:{}", kid("periodType")));
            }
            if kid("account") == "true" {
                parts.push(format!("account:{}", kid("accountTypeExpression")));
            }
            let kind = kid("accountingBalanceType");
            if !kind.is_empty() && kind != "None" {
                parts.push(format!("accounting:{kind}:{}", kid("accountField")));
            }
            if kid("required") == "true" {
                parts.push("required".to_string());
            }
            if kid("ignoreNullValues") == "true" {
                parts.push("ignoreNull".to_string());
            }
            let parent = kid("parentDimension");
            if !parent.is_empty() {
                parts.push(format!("parent:{parent}"));
            }
            node.assign(ROLE, Value::from(parts.join(";").as_str()));
            continue;
        }
        if key == "DataCompositionSettings" && name == "userFields" {
            if let Some(xml) = c.raw() {
                node.assign(USER_FIELDS, Value::from(xml.as_str()));
            }
            continue;
        }
        let raw_val = if name == "value"
            && is_param_val
            && c.xsi()
                .is_some_and(|(ns, l)| ns == V8UI && matches!(l.as_str(), "Font" | "Color"))
        {
            c.raw()
        } else {
            None
        };
        if key == "DataCompositionSchemaTotalField" && name == "group" {
            let mut v = match node.prop_value(TOTAL_GROUPS) {
                Some(Value::String(s)) => s.to_string_lossy() + "\n",
                _ => String::new(),
            };
            v.push_str(c.text().trim());
            node.assign(TOTAL_GROUPS, Value::from(v.as_str()));
            continue;
        }
        if key == "DataCompositionSchema" && name == "dataSetLink" {
            node.assign(LINKS, Value::Bool(true));
            continue;
        }
        if key == "DataCompositionSchema" && TEMPLATE_ELEMS.contains(&name) {
            match c.raw() {
                Some(xml) => {
                    let mut v = match node.prop_value(TEMPLATES) {
                        Some(Value::String(s)) => s.to_string_lossy(),
                        _ => String::new(),
                    };
                    v.push_str(&xml);
                    node.assign(TEMPLATES, Value::from(v.as_str()));
                }
                None => node.assign(TEMPLATES_UNREAD, Value::Bool(true)),
            }
            continue;
        }
        if name == "item" && xsi.starts_with("StructureItem") {
            let mut v = match node.prop_value(SKIPPED) {
                Some(Value::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            };
            if !v.is_empty() {
                v.push_str(", ");
            }
            v.push_str(xsi);
            node.assign(SKIPPED, Value::from(v.as_str()));
            continue;
        }
        if let Some((coll, en)) = collection_prop(key, name) {
            if let Some(child) = node.child(coll) {
                match en {
                    "ViewMode" => {
                        if let Some(v) = platform_catalog::catalog()
                            .find_type("DataCompositionSettingsItemViewMode")
                            .and_then(|t| bsl_stdlib::enums::enum_value(t, &c.text()))
                        {
                            child.assign(en, v);
                        }
                    }
                    _ => child.assign(en, Value::from(local_string(c).as_str())),
                }
            }
            continue;
        }
        let Some(en) = prop_name_of(key, name) else {
            continue;
        };
        let Some(prop) = node.spec_prop(en) else {
            continue;
        };
        match &prop.init {
            Init::Child(_) => {
                if let Some(child) = node.child(en) {
                    read_into(ex, c, &child)?;
                }
            }
            Init::Bool(_) | Init::Flag(_) => {
                node.assign(prop.en, Value::Bool(c.text() == "true"));
            }
            Init::Types => match c.type_description(ex) {
                Some(td) => node.assign(prop.en, td),
                None => node.assign(TYPES_UNREAD, Value::Bool(true)),
            },
            Init::Field => node.assign(prop.en, crate::field::new_field(&c.text())),
            Init::Param => node.assign(prop.en, crate::field::new_parameter(&c.text())),
            Init::Enum(t, _) => {
                let v = platform_catalog::catalog()
                    .find_type(t)
                    .and_then(|t| bsl_stdlib::enums::enum_value(t, &c.text()));
                if let Some(v) = v {
                    node.assign(prop.en, v);
                }
            }
            Init::Str(_) => node.assign(prop.en, Value::from(local_string(c).as_str())),
            Init::Undef
                if c.nil()
                    && matches!(
                        node.key(),
                        "DataCompositionSettingsParameterValue"
                            | "DataCompositionParameterValue"
                            | "OutputParameterValue"
                            | "DataCompositionSchemaParameter"
                    ) =>
            {
                node.assign(prop.en, Value::Undefined);
            }
            Init::Undef | Init::Num(_) => {
                let v = value(ex, c)?;
                if matches!(v, Value::Undefined)
                    && node.prop_value(crate::node::VALUE_UNKNOWN).is_some()
                {
                    if let Some(xml) = raw_val {
                        node.assign(VALUE_RAW, Value::from(xml.as_str()));
                    }
                    continue;
                }
                node.assign(prop.en, v);
                if let Some(xml) = raw_val {
                    node.assign(VALUE_RAW, Value::from(xml.as_str()));
                }
            }
            Init::Structure => {
                let extra = additional_properties(ex, c)?;
                node.set_tracked_structure(prop.en, extra);
            }
        }
    }
    Ok(())
}

pub(crate) fn items_of(node: &Rc<Node>) -> Vec<Rc<Node>> {
    let key = node.key();
    let coll = ELEMS
        .iter()
        .find(|(c, e, _, _, _)| *c == key && *e == "item")
        .map(|(_, _, _, coll, _)| *coll);
    let target = match coll {
        Some("") => Some(node.clone()),
        Some(c) => node.child(c),
        None => node.child("Items"),
    };
    target.map(|t| t.items_rc()).unwrap_or_default()
}

pub(crate) fn list_items(ex: &mut Execution, v: &Value) -> CallResult<Option<Vec<Value>>> {
    let Some(t) = platform_catalog::catalog().find_type("ValueList") else {
        return Ok(None);
    };
    if v.type_id() != TypeId::of_catalog(t) {
        return Ok(None);
    }
    let arr = ex.call_method(v, "ВыгрузитьЗначения", &mut [], true)?;
    let n = match ex.call_method(&arr, "Количество", &mut [], true)? {
        Value::Number(n) => n.trunc_to_i64_saturating(),
        _ => 0,
    };
    let mut out = Vec::new();
    for i in 0..n {
        out.push(ex.call_method(&arr, "Получить", &mut [Arg::Val(Value::from(i))], true)?);
    }
    Ok(Some(out))
}
