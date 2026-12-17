use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock, Weak};

use md_model::{
    ChildTag, Configuration, DateFractions, MdKind, MdObject, SubKind, TypeDescription, Value,
};

use super::xml::{NS_UO, end, leaf, open, response_open};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescrError {
    UnknownForm,
    Unobserved(String),
}

pub(crate) const STRING: &str = "9b6abf8b-0173-48e5-b0a0-83b21fcf63c5";
pub(crate) const NUMBER: &str = "b0be78f2-0ee6-4d31-a3bb-77dd32ba5bec";
pub(crate) const BOOLEAN: &str = "5d4125ad-f6e7-4313-be32-f71d0ab60915";
pub(crate) const DATE: &str = "aae38c48-a877-411c-a6d3-fbaa1f83c4bd";
pub(crate) const DYNAMIC_LIST: &str = "65abad24-838b-4987-8b35-ed9e2bd4d9c8";
pub(crate) const VALUE_LIST: &str = "4772b3b4-f4a3-49c0-a1a5-8cb5961511a3";
pub(crate) const STANDARD_PERIOD: &str = "2fdc88ec-7c9b-43cd-8ba5-873f043bdd88";
pub(crate) const FORMATTED_STRING: &str = "140b5ff4-37b1-4df5-b5ec-a0bfd2b94f8f";
pub(crate) const PICTURE: &str = "e6f51714-91cb-4dce-94fe-90ae3e3e1ad1";
pub(crate) const UUID: &str = "fc01b5df-97fe-449b-83d4-218a090e681e";
const CATALOG_M12: &str = UUID;
const VALUE_STORAGE: &str = "e199ca70-93cf-46ce-a54b-6edc88c3a296";
const DATA_VERSION_ID: &str = "0:d76ce62e-8a83-411b-a657-26aefb7346c8";
pub(crate) const SOURCE_LINE_ID: &str = "0:ea567876-4490-492c-9f16-52943bd0db4c";
pub(crate) const RECORD_TYPE: &str = "5a49abd5-936d-4f46-8499-9cb204efe378";
const COMPARISON_TYPE: &str = "b1b064f3-ae38-49bf-8c6d-390c65fd94af";
const RECORD_KEY: &str = "60ea359f-3a6e-48bb-8e71-d2a457572918";
const FILTER_ITEM: &str = "49010936-bd5c-494c-b1e0-b2d01c5424f1";
const SOURCE_RECORD_KEY_ID: &str = "0:bb84ad53-8e32-47c9-a4b1-b979acdc342b";
pub(crate) const RECORD_SET_LINE: &str = "-4";
const RECORD_MANAGER_KEY_ID: &str = "0:2dfd32bb-e9f9-4e53-b764-b686238c571d";
pub(crate) const DCS_AVAILABLE_FIELDS: &str = "9d9f5b23-a154-4b09-8a43-d8f7cbcff42e";
pub(crate) const DCS_FIELD: &str = "913e8016-6e90-47a0-b2a0-4513f4edad61";
pub(crate) const DCS_GROUP_ITEM_FIELD: &str = "6bdb31c2-941c-447a-aafc-24048fc0660e";
pub(crate) const DCS_COND_APPEARANCE_ITEM: &str = "27abef2f-b82f-4076-8402-0f977fffd0ab";
pub(crate) const ARRAY: &str = "4772b3b4-f4a3-49c0-a1a5-8cb5961511a3";
pub(crate) const TYPE_DESCRIPTION: &str = "f5c65050-3bbb-11d5-b988-0050bae0a95d";
const SECTION_LINE: &str = "-2";

#[derive(Default)]
pub(crate) struct FieldType {
    pub(crate) ids: Vec<String>,
    pub(crate) length: Option<u32>,
    pub(crate) fixed_length: bool,
    pub(crate) number: Option<(u32, u32, bool)>,
    pub(crate) date: Option<DateFractions>,
    pub(crate) type_set: Option<String>,
}

impl FieldType {
    pub(crate) fn of(ids: &[&str]) -> FieldType {
        FieldType {
            ids: ids.iter().map(|s| s.to_string()).collect(),
            ..FieldType::default()
        }
    }
    fn string(length: u32) -> FieldType {
        FieldType {
            length: Some(length),
            ..FieldType::of(&[STRING])
        }
    }
    fn number(digits: u32, fraction: u32, nonnegative: bool) -> FieldType {
        FieldType {
            number: Some((digits, fraction, nonnegative)),
            ..FieldType::of(&[NUMBER])
        }
    }

    fn attrs(&self) -> Vec<(&'static str, String)> {
        let mut a = Vec::new();
        if let Some(l) = self.length {
            a.push(("length", l.to_string()));
        }
        if let Some((d, f, nonneg)) = self.number {
            if d != 10 {
                a.push(("digits", d.to_string()));
            }
            if f != 0 {
                a.push(("precision", f.to_string()));
            }
            if nonneg {
                a.push(("unsigned", "true".to_string()));
            }
        }
        match self.date {
            Some(DateFractions::Date) => a.push(("dateFraction", "Date".to_string())),
            Some(DateFractions::Time) => a.push(("dateFraction", "Time".to_string())),
            _ => {}
        }
        a
    }
}

pub(crate) struct Field {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) name_ru: Option<String>,
    pub(crate) read_only: bool,
    pub(crate) ty: FieldKind,
}

pub(crate) enum FieldKind {
    Value(FieldType),
    Object(String),
}

pub(crate) struct Structure {
    pub(crate) name: String,
    pub(crate) fields: Vec<Field>,
}

pub(crate) struct Collection {
    pub(crate) name: String,
    pub(crate) item: String,
    pub(crate) line_no: Option<&'static str>,
}

#[derive(Default)]
pub(crate) struct Descr {
    pub(crate) structures: Vec<Structure>,
    pub(crate) collections: Vec<Collection>,
    pub(crate) trees: Vec<Collection>,
}

fn std_field(id: &str, en: &str, ru: &str, read_only: bool, ty: FieldType) -> Field {
    Field {
        id: id.to_string(),
        name: Some(en.to_string()),
        name_ru: Some(ru.to_string()),
        read_only,
        ty: FieldKind::Value(ty),
    }
}

fn text_prop<'a>(o: &'a MdObject, name: &str) -> Option<&'a str> {
    match o.prop(name)? {
        Value::Text(t) => Some(t.as_str()),
        _ => None,
    }
}

fn num_prop(o: &MdObject, name: &str) -> Option<u32> {
    text_prop(o, name)?.parse().ok()
}

fn bool_prop(o: &MdObject, name: &str) -> bool {
    match o.prop(name) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Text(t)) => t == "true",
        _ => false,
    }
}

pub(crate) const REPORT_COMPOSER: &str = "0:b9754f01-29e9-11d6-a3c7-0050bae0a776";
pub(crate) const REPORT_TYPE_ID: &str = "0:b1391e73-2b56-4abb-8799-096c10b79242";

fn catalog_type_id(name: &str) -> Option<String> {
    let c = platform_catalog::catalog();
    let g = c.types().get(usize::from(c.find_type(name)?.0))?.guid?;
    let h: String = g.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        h.get(0..8)?,
        h.get(8..12)?,
        h.get(12..16)?,
        h.get(16..20)?,
        h.get(20..32)?
    ))
}

fn platform_type_id(q: &str) -> Option<String> {
    let local = q.rsplit_once(':')?.1;
    let c = platform_catalog::catalog();
    let mut found = c
        .types()
        .iter()
        .filter(|t| t.xdto.as_ref().is_some_and(|x| x.name == local));
    let t = found.next()?;
    if found.next().is_some() {
        return None;
    }
    catalog_type_id(&t.name_ru)
}

pub(crate) fn settings_composer_type_id() -> Option<String> {
    catalog_type_id("КомпоновщикНастроекКомпоновкиДанных")
}

pub(crate) fn planner_type_id() -> Option<String> {
    yellowcode_core::remote::planner::type_guid()
}

pub(crate) fn is_chart(t: &FieldType) -> bool {
    t.ids.len() == 1 && platform_type_id("d5p1:Chart").is_some_and(|c| t.ids[0] == c)
}

pub(crate) fn is_planner(t: &FieldType) -> bool {
    t.ids.len() == 1 && planner_type_id().is_some_and(|p| t.ids[0] == p)
}

fn type_id(cfg: &Configuration, name: &str) -> Option<String> {
    cfg.index
        .types
        .iter()
        .find(|(_, n)| n.as_str() == name)
        .map(|(id, _)| id.to_string())
}

fn type_of(cfg: &Configuration, t: &TypeDescription) -> Result<FieldType, DescrError> {
    if let [r] = t.types.as_slice()
        && r.set
        && let Some(chart_name) = r.name.to_string().strip_prefix("cfg:Characteristic.")
    {
        let chart = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.name == chart_name)
            .ok_or_else(|| DescrError::Unobserved(format!("type set {}", r.name)))?;
        let Some(Value::Type(ct)) = chart.prop("Type") else {
            return Err(DescrError::Unobserved(format!(
                "type set {} without Type",
                r.name
            )));
        };
        let mut out = type_of(cfg, ct)?;
        out.ids.sort();
        out.ids.dedup();
        out.type_set = Some(r.name.to_string());
        return Ok(out);
    }
    let mut out = FieldType::default();
    for r in &t.types {
        let q = r.name.to_string();
        let id = match q.as_str() {
            "xs:string" => {
                out.length = Some(t.string.map_or(0, |s| s.length));
                out.fixed_length = t.string.is_some_and(|s| s.fixed);
                STRING.to_string()
            }
            "xs:decimal" => {
                let n = t.number;
                out.number =
                    Some(n.map_or((10, 0, false), |n| (n.digits, n.fraction, n.nonnegative)));
                NUMBER.to_string()
            }
            "xs:boolean" => BOOLEAN.to_string(),
            "xs:dateTime" => {
                out.date = Some(t.date.unwrap_or(DateFractions::DateTime));
                DATE.to_string()
            }
            "v8:UUID" => UUID.to_string(),
            "v8:ValueStorage" => VALUE_STORAGE.to_string(),
            "v8:ValueListType" => VALUE_LIST.to_string(),
            q => match q.strip_prefix("cfg:") {
                Some(applied) => type_id(cfg, applied)
                    .ok_or_else(|| DescrError::Unobserved(format!("type {q}")))?,
                None => return Err(DescrError::Unobserved(format!("type {q}"))),
            },
        };
        out.ids.push(id);
    }
    Ok(out)
}

fn any_ref_ids(cfg: &Configuration) -> Vec<String> {
    const KINDS: [&str; 10] = [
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
    ];
    cfg.index
        .types
        .iter()
        .filter(|(_, n)| KINDS.iter().any(|k| n.starts_with(k)))
        .map(|(id, _)| id.to_string())
        .collect()
}

fn exchange_plan_ref_ids(cfg: &Configuration) -> Vec<String> {
    cfg.index
        .types
        .iter()
        .filter(|(_, n)| n.starts_with("ExchangePlanRef."))
        .map(|(id, _)| id.to_string())
        .collect()
}

pub(crate) fn added_type(
    cfg: &Configuration,
    ex: &bsl_vm::Execution,
    types: &bsl_vm::Value,
) -> Result<FieldType, DescrError> {
    use bsl_vm::TypeId;
    let mut out = FieldType::default();
    let Some(td) = bsl_stdlib::type_description_of(types) else {
        return Ok(out);
    };
    for &t in td.types() {
        let id = match t {
            TypeId::STRING => {
                out.length = Some(td.string().length);
                STRING.to_string()
            }
            TypeId::NUMBER => {
                let n = td.number();
                out.number = Some((
                    n.digits,
                    n.fraction,
                    n.sign == bsl_stdlib::AllowedSign::Nonnegative,
                ));
                NUMBER.to_string()
            }
            TypeId::BOOL => BOOLEAN.to_string(),
            TypeId::DATE => {
                out.date = Some(match td.date().parts {
                    bsl_stdlib::DateParts::Date => DateFractions::Date,
                    bsl_stdlib::DateParts::Time => DateFractions::Time,
                    bsl_stdlib::DateParts::DateTime => DateFractions::DateTime,
                });
                DATE.to_string()
            }
            t if t == crate::names::type_id("СписокЗначений") => {
                VALUE_LIST.to_string()
            }
            t => ex
                .runtime()
                .types()
                .app_type(t)
                .and_then(|i| type_id(cfg, &i.name_en))
                .ok_or_else(|| DescrError::Unobserved("the type of an added attribute".into()))?,
        };
        out.ids.push(id);
    }
    Ok(out)
}

pub(crate) fn type_element(out: &mut String, t: &FieldType) {
    let mut ids = t.ids.clone();
    ids.sort();
    let a = t.attrs();
    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
    leaf(out, "uo:type", &a, &ids.join(" "));
}

fn form_type(cfg: &Configuration, t: &form_model::TypeDesc) -> Result<FieldType, DescrError> {
    let mut out = FieldType::default();
    for q in &t.types {
        let id = match q.as_str() {
            "xs:string" => {
                out.length = Some(t.string_len.unwrap_or(0));
                STRING.to_string()
            }
            "xs:decimal" => {
                let (d, f) = t.number.unwrap_or((10, 0));
                out.number = Some((d, f, false));
                NUMBER.to_string()
            }
            "xs:boolean" => BOOLEAN.to_string(),
            "xs:dateTime" => {
                out.date = Some(match t.date {
                    Some(form_model::DateParts::Date) => DateFractions::Date,
                    Some(form_model::DateParts::Time) => DateFractions::Time,
                    _ => DateFractions::DateTime,
                });
                DATE.to_string()
            }
            "cfg:DynamicList" => DYNAMIC_LIST.to_string(),
            "v8:UUID" => UUID.to_string(),
            "v8:ValueStorage" => VALUE_STORAGE.to_string(),
            "v8:ValueListType" => VALUE_LIST.to_string(),
            "v8:StandardPeriod" => STANDARD_PERIOD.to_string(),
            "v8:TypeDescription" => TYPE_DESCRIPTION.to_string(),
            "v8ui:Picture" => PICTURE.to_string(),
            "dcsset:SettingsComposer" => settings_composer_type_id()
                .ok_or_else(|| DescrError::Unobserved("the type of a settings composer".into()))?,
            "dcsset:AvailableFields" => DCS_AVAILABLE_FIELDS.to_string(),
            "dcscor:Field" => DCS_FIELD.to_string(),
            "dcsset:GroupItemField" => DCS_GROUP_ITEM_FIELD.to_string(),
            "dcsset:ConditionalAppearanceItem" => DCS_COND_APPEARANCE_ITEM.to_string(),
            "v8:Array" => ARRAY.to_string(),
            "cfg:AnyIBRef" => {
                out.ids.extend(any_ref_ids(cfg));
                if t.types.len() == 1 {
                    out.type_set = Some("cfg:AnyRef".to_string());
                }
                continue;
            }
            "cfg:AnyRef" => {
                out.ids.extend(any_ref_ids(cfg));
                out.type_set = Some("cfg:AnyRef".to_string());
                continue;
            }
            "cfg:ExchangePlanRef" => {
                out.ids.extend(exchange_plan_ref_ids(cfg));
                if t.types.len() == 1 {
                    out.type_set = Some("cfg:ExchangePlanRef".to_string());
                }
                continue;
            }
            "cfg:DocumentRef" | "cfg:CatalogRef" => {
                let prefix = format!("{}.", &q[4..]);
                out.ids.extend(
                    cfg.index
                        .types
                        .iter()
                        .filter(|(_, n)| n.starts_with(&prefix))
                        .map(|(id, _)| id.to_string()),
                );
                if t.types.len() == 1 {
                    out.type_set = Some(q.to_string());
                }
                continue;
            }
            q => match q.strip_prefix("cfg:") {
                Some(applied) if applied.contains("Ref.") => type_id(cfg, applied)
                    .ok_or_else(|| DescrError::Unobserved(format!("type {q}")))?,
                None => platform_type_id(q)
                    .ok_or_else(|| DescrError::Unobserved(format!("form attribute type {q}")))?,
                _ => return Err(DescrError::Unobserved(format!("form attribute type {q}"))),
            },
        };
        out.ids.push(id);
    }
    Ok(out)
}

fn own_fields(
    cfg: &Configuration,
    o: &MdObject,
    path: &str,
    line_digits: u32,
    d: &mut Descr,
) -> Result<Vec<Field>, DescrError> {
    let mut fields = Vec::new();
    for c in o.children.iter().filter(|c| c.tag == ChildTag::Attribute) {
        let t = c.type_desc().ok_or_else(|| {
            DescrError::Unobserved(format!("attribute {} without a type", c.name))
        })?;
        fields.push(Field {
            id: format!("0:{}", c.id),
            name: Some(c.name.clone()),
            name_ru: None,
            read_only: false,
            ty: FieldKind::Value(type_of(cfg, t)?),
        });
    }
    for ts in o
        .children
        .iter()
        .filter(|c| c.tag == ChildTag::TabularSection)
    {
        let name = format!("{path}.{}", ts.name);
        let item = format!("{name}.item");
        let digits = match ts.prop("LineNumberLength") {
            Some(Value::Text(t)) => t.parse().unwrap_or(line_digits),
            _ => line_digits,
        };
        let mut items = vec![std_field(
            "-2",
            "LineNumber",
            "НомерСтроки",
            true,
            FieldType::number(digits, 0, true),
        )];
        for c in ts.children.iter().filter(|c| c.tag == ChildTag::Attribute) {
            let t = c.type_desc().ok_or_else(|| {
                DescrError::Unobserved(format!("attribute {} without a type", c.name))
            })?;
            items.push(Field {
                id: format!("0:{}", c.id),
                name: Some(c.name.clone()),
                name_ru: None,
                read_only: false,
                ty: FieldKind::Value(type_of(cfg, t)?),
            });
        }
        items.push(std_field(
            SOURCE_LINE_ID,
            "SourceLineNumber",
            "ИсходныйНомерСтроки",
            true,
            FieldType::number(0, 0, false),
        ));
        d.structures.push(Structure {
            name: item.clone(),
            fields: items,
        });
        d.collections.push(Collection {
            name: name.clone(),
            item,
            line_no: Some(SECTION_LINE),
        });
        fields.push(Field {
            id: format!("0:{}", ts.id),
            name: Some(ts.name.clone()),
            name_ru: None,
            read_only: false,
            ty: FieldKind::Object(name),
        });
    }
    Ok(fields)
}

fn data_version() -> Field {
    std_field(
        DATA_VERSION_ID,
        "DataVersion",
        "ВерсияДанных",
        true,
        FieldType::string(0),
    )
}

fn object_structure(
    cfg: &Configuration,
    o: &MdObject,
    path: &str,
    movements: bool,
    d: &mut Descr,
) -> Result<(), DescrError> {
    let own_ref = || {
        let word = match o.kind {
            MdKind::Catalog => "CatalogRef",
            MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
            _ => "DocumentRef",
        };
        type_id(cfg, &format!("{word}.{}", o.name))
            .map(|id| FieldType::of(&[id.as_str()]))
            .ok_or_else(|| DescrError::Unobserved(format!("the reference type of {}", o.name)))
    };
    let mut fields = Vec::new();
    match o.kind {
        MdKind::Catalog => {
            let owner = match o.prop("Owners") {
                Some(Value::RefList(l)) => {
                    let mut ids = Vec::with_capacity(l.len());
                    for r in l {
                        let applied = r.name.replacen('.', "Ref.", 1);
                        ids.push(type_id(cfg, &applied).ok_or_else(|| {
                            DescrError::Unobserved(format!(
                                "the reference type of the owner {}",
                                r.name
                            ))
                        })?);
                    }
                    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                    (!ids.is_empty()).then(|| FieldType::of(&ids))
                }
                _ => None,
            };
            fields.push(std_field("-8", "Ref", "Ссылка", true, own_ref()?));
            let code = num_prop(o, "CodeLength").unwrap_or(0);
            if code > 0 {
                let ty = match text_prop(o, "CodeType") {
                    Some("Number") => FieldType::number(code, 0, true),
                    _ => FieldType::string(code),
                };
                fields.push(std_field("-2", "Code", "Код", false, ty));
            }
            let descr = num_prop(o, "DescriptionLength").unwrap_or(0);
            if descr > 0 {
                fields.push(std_field(
                    "-3",
                    "Description",
                    "Наименование",
                    false,
                    FieldType::string(descr),
                ));
            }
            if let Some(ty) = owner {
                fields.push(std_field("-5", "Owner", "Владелец", false, ty));
            }
            if bool_prop(o, "Hierarchical") {
                fields.push(std_field("-4", "Parent", "Родитель", false, own_ref()?));
                fields.push(std_field(
                    "-6",
                    "IsFolder",
                    "ЭтоГруппа",
                    true,
                    FieldType::of(&[BOOLEAN]),
                ));
            }
            fields.push(std_field(
                "-7",
                "DeletionMark",
                "ПометкаУдаления",
                false,
                FieldType::of(&[BOOLEAN]),
            ));
            fields.push(std_field(
                "-10",
                "Predefined",
                "Предопределенный",
                true,
                FieldType::of(&[BOOLEAN]),
            ));
            fields.push(std_field(
                "-13",
                "PredefinedDataName",
                "ИмяПредопределенныхДанных",
                false,
                FieldType::string(256),
            ));
            fields.extend(own_fields(cfg, o, path, 9, d)?);
            fields.push(data_version());
            fields.push(Field {
                id: "-12".into(),
                name: None,
                name_ru: None,
                read_only: true,
                ty: FieldKind::Value(FieldType::of(&[CATALOG_M12])),
            });
        }
        MdKind::ChartOfCharacteristicTypes => {
            fields.push(std_field("-2", "Ref", "Ссылка", true, own_ref()?));
            let code = num_prop(o, "CodeLength").unwrap_or(0);
            if code > 0 {
                let ty = match text_prop(o, "CodeType") {
                    Some("Number") => FieldType::number(code, 0, true),
                    _ => FieldType::string(code),
                };
                fields.push(std_field("-8", "Code", "Код", false, ty));
            }
            let descr = num_prop(o, "DescriptionLength").unwrap_or(0);
            if descr > 0 {
                fields.push(std_field(
                    "-9",
                    "Description",
                    "Наименование",
                    false,
                    FieldType::string(descr),
                ));
            }
            fields.push(std_field(
                "-11",
                "ValueType",
                "ТипЗначения",
                false,
                FieldType::of(&[TYPE_DESCRIPTION]),
            ));
            fields.push(std_field(
                "-4",
                "DeletionMark",
                "ПометкаУдаления",
                false,
                FieldType::of(&[BOOLEAN]),
            ));
            fields.push(std_field(
                "-5",
                "Predefined",
                "Предопределенный",
                true,
                FieldType::of(&[BOOLEAN]),
            ));
            fields.push(std_field(
                "-14",
                "PredefinedDataName",
                "ИмяПредопределенныхДанных",
                false,
                FieldType::string(256),
            ));
            fields.extend(own_fields(cfg, o, path, 9, d)?);
            fields.push(data_version());
            fields.push(Field {
                id: "-13".into(),
                name: None,
                name_ru: None,
                read_only: true,
                ty: FieldKind::Value(FieldType::of(&[UUID])),
            });
        }
        MdKind::Document => {
            fields.push(std_field("-5", "Ref", "Ссылка", true, own_ref()?));
            let len = num_prop(o, "NumberLength").unwrap_or(0);
            if len > 0 {
                let ty = match text_prop(o, "NumberType") {
                    Some("Number") => FieldType::number(len, 0, true),
                    _ => FieldType::string(len),
                };
                fields.push(std_field("-2", "Number", "Номер", false, ty));
            }
            fields.push(std_field(
                "-3",
                "Date",
                "Дата",
                false,
                FieldType::of(&[DATE]),
            ));
            fields.push(std_field(
                "-7",
                "Posted",
                "Проведен",
                true,
                FieldType::of(&[BOOLEAN]),
            ));
            fields.push(std_field(
                "-4",
                "DeletionMark",
                "ПометкаУдаления",
                false,
                FieldType::of(&[BOOLEAN]),
            ));
            if movements {
                fields.push(register_records(cfg, o, path, &own_ref()?, d)?);
            }
            fields.extend(own_fields(cfg, o, path, 9, d)?);
            fields.push(data_version());
        }
        MdKind::DataProcessor => {
            fields.extend(own_fields(cfg, o, path, 5, d)?);
        }
        MdKind::Report => {
            let composer = settings_composer_type_id().ok_or_else(|| {
                DescrError::Unobserved("the type КомпоновщикНастроекКомпоновкиДанных".into())
            })?;
            fields.push(std_field(
                REPORT_COMPOSER,
                "SettingsComposer",
                "КомпоновщикНастроек",
                false,
                FieldType::of(&[composer.as_str()]),
            ));
            fields.extend(own_fields(cfg, o, path, 5, d)?);
            fields.push(std_field(
                REPORT_TYPE_ID,
                "ReportObjectTypeID",
                "ИдентификаторТипаОтчета",
                true,
                FieldType::of(&[UUID]),
            ));
        }
        k => return Err(DescrError::Unobserved(format!("the object of {k:?}"))),
    }
    d.structures.push(Structure {
        name: path.to_string(),
        fields,
    });
    Ok(())
}

fn recorders(cfg: &Configuration, register: &str) -> Vec<String> {
    let mut out: Vec<String> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Document)
        .filter(|o| {
            matches!(o.prop("RegisterRecords"), Some(Value::RefList(l)) if l.iter().any(|r| r.name == register))
        })
        .filter_map(|o| {
            o.generated_types
                .iter()
                .find(|t| t.category == "Ref")
                .map(|t| t.type_id.to_string())
        })
        .collect();
    out.sort();
    out
}

fn register_records(
    cfg: &Configuration,
    o: &MdObject,
    path: &str,
    doc_ref: &FieldType,
    d: &mut Descr,
) -> Result<Field, DescrError> {
    let doc_ids: Vec<&str> = doc_ref.ids.iter().map(String::as_str).collect();
    let set_path = format!("{path}.RegisterRecords");
    let mut sets = Vec::new();
    let names = match o.prop("RegisterRecords") {
        Some(Value::RefList(l)) => l.iter().map(|r| r.name.clone()).collect(),
        _ => Vec::new(),
    };
    for full in names {
        let unknown = || DescrError::Unobserved(format!("the record set of {full}"));
        let (kind, name) = full.split_once('.').ok_or_else(unknown)?;
        let kind = match kind {
            "AccumulationRegister" => MdKind::AccumulationRegister,
            "InformationRegister" => MdKind::InformationRegister,
            _ => return Err(unknown()),
        };
        let r = cfg.find(kind, name).ok_or_else(unknown)?;
        let recorder_ids = recorders(cfg, &full);
        let recorder_ids: Vec<&str> = if recorder_ids.is_empty() {
            doc_ids.clone()
        } else {
            recorder_ids.iter().map(String::as_str).collect()
        };
        let doc_ids = &recorder_ids;
        let mut items = vec![
            std_field(
                RECORD_SET_LINE,
                "LineNumber",
                "НомерСтроки",
                false,
                FieldType::number(9, 0, true),
            ),
            std_field(
                "-3",
                "Recorder",
                "Регистратор",
                false,
                FieldType::of(doc_ids),
            ),
            std_field(
                "-5",
                "Active",
                "Активность",
                false,
                FieldType::of(&[BOOLEAN]),
            ),
        ];
        match (
            kind,
            text_prop(r, "RegisterType"),
            text_prop(r, "InformationRegisterPeriodicity"),
        ) {
            (MdKind::AccumulationRegister, Some("Balance"), _) => {
                items.push(std_field(
                    "-2",
                    "Period",
                    "Период",
                    false,
                    FieldType::of(&[DATE]),
                ));
                items.push(std_field(
                    "-9",
                    "RecordType",
                    "ВидДвижения",
                    false,
                    FieldType::of(&[RECORD_TYPE]),
                ));
            }
            (MdKind::InformationRegister, _, Some("Day")) => items.push(std_field(
                "-2",
                "Period",
                "Период",
                false,
                FieldType {
                    date: Some(DateFractions::Date),
                    ..FieldType::of(&[DATE])
                },
            )),
            _ => return Err(unknown()),
        }
        for tag in [ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute] {
            for c in r.children.iter().filter(|c| c.tag == tag) {
                let t = c.type_desc().ok_or_else(|| {
                    DescrError::Unobserved(format!("the field {} of {full} without a type", c.name))
                })?;
                items.push(Field {
                    id: format!("0:{}", c.id),
                    name: Some(c.name.clone()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(type_of(cfg, t)?),
                });
            }
        }
        items.push(std_field(
            SOURCE_LINE_ID,
            "SourceLineNumber",
            "ИсходныйНомерСтроки",
            true,
            FieldType::number(0, 0, false),
        ));
        let set = format!("{set_path}.{name}");
        let filter = format!("{set}.Filter");
        let recorder = format!("{filter}.Recorder");
        let mut value_ids = vec![VALUE_LIST];
        value_ids.extend(doc_ids.iter().copied());
        let item = |id: &str, en: &str, ru: &str, read_only: bool, ty: FieldType| {
            std_field(&format!("{id}:{FILTER_ITEM}"), en, ru, read_only, ty)
        };
        d.structures.push(Structure {
            name: recorder.clone(),
            fields: vec![
                std_field("-2", "Value", "Значение", false, FieldType::of(&value_ids)),
                std_field(
                    "-3",
                    "Use",
                    "Использование",
                    false,
                    FieldType::of(&[BOOLEAN]),
                ),
                std_field(
                    "-4",
                    "ValueFrom",
                    "ЗначениеС",
                    false,
                    FieldType::of(doc_ids),
                ),
                std_field("-5", "ValueTo", "ЗначениеПо", false, FieldType::of(doc_ids)),
                std_field(
                    "-6",
                    "ComparisonType",
                    "ВидСравнения",
                    false,
                    FieldType::of(&[COMPARISON_TYPE]),
                ),
            ],
        });
        d.structures.push(Structure {
            name: format!("{filter}.item"),
            fields: vec![
                item(
                    "-3",
                    "Use",
                    "Использование",
                    false,
                    FieldType::of(&[BOOLEAN]),
                ),
                item("-7", "Name", "Имя", true, FieldType::string(0)),
                item(
                    "-6",
                    "ComparisonType",
                    "ВидСравнения",
                    false,
                    FieldType::of(&[COMPARISON_TYPE]),
                ),
                item("-2", "Value", "Значение", false, FieldType::default()),
                item("-4", "ValueFrom", "ЗначениеС", false, FieldType::default()),
                item("-5", "ValueTo", "ЗначениеПо", false, FieldType::default()),
                std_field(
                    SOURCE_RECORD_KEY_ID,
                    "SourceRecordKey",
                    "ИсходныйКлючЗаписи",
                    true,
                    FieldType::of(&[RECORD_KEY]),
                ),
            ],
        });
        d.structures.push(Structure {
            name: format!("{set}.item"),
            fields: items,
        });
        d.structures.push(Structure {
            name: filter.clone(),
            fields: vec![Field {
                id: "-3".into(),
                name: Some("Recorder".into()),
                name_ru: Some("Регистратор".into()),
                read_only: false,
                ty: FieldKind::Object(recorder),
            }],
        });
        d.collections.push(Collection {
            name: filter.clone(),
            item: format!("{filter}.item"),
            line_no: None,
        });
        d.structures.push(Structure {
            name: set.clone(),
            fields: vec![Field {
                id: "-60001".into(),
                name: Some("Filter".into()),
                name_ru: Some("Отбор".into()),
                read_only: true,
                ty: FieldKind::Object(filter),
            }],
        });
        d.collections.push(Collection {
            name: set.clone(),
            item: format!("{set}.item"),
            line_no: Some(RECORD_SET_LINE),
        });
        sets.push(Field {
            id: format!("0:{}", r.id),
            name: Some(name.to_string()),
            name_ru: None,
            read_only: false,
            ty: FieldKind::Object(set),
        });
    }
    d.structures.push(Structure {
        name: set_path.clone(),
        fields: sets,
    });
    Ok(Field {
        id: "-8".into(),
        name: Some("RegisterRecords".into()),
        name_ru: Some("Движения".into()),
        read_only: true,
        ty: FieldKind::Object(set_path),
    })
}

fn object_of<'a>(cfg: &'a Configuration, qname: &str) -> Option<&'a MdObject> {
    let rest = qname.strip_prefix("cfg:")?;
    let (head, name) = rest.split_once('.')?;
    let kind = match head {
        "CatalogObject" => MdKind::Catalog,
        "ChartOfCharacteristicTypesObject" => MdKind::ChartOfCharacteristicTypes,
        "DocumentObject" => MdKind::Document,
        "DataProcessorObject" => MdKind::DataProcessor,
        "ReportObject" => MdKind::Report,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

pub(crate) fn record_manager_of<'a>(cfg: &'a Configuration, qname: &str) -> Option<&'a MdObject> {
    let name = qname.strip_prefix("cfg:InformationRegisterRecordManager.")?;
    cfg.objects
        .iter()
        .find(|o| o.kind == MdKind::InformationRegister && o.name == name)
}

fn record_structure(
    cfg: &Configuration,
    o: &MdObject,
    path: &str,
    d: &mut Descr,
) -> Result<(), DescrError> {
    if text_prop(o, "WriteMode").is_some_and(|m| m != "Independent") {
        return Err(DescrError::Unobserved(format!(
            "a record manager of the information register {} written by a recorder",
            o.name
        )));
    }
    let mut fields = Vec::new();
    match text_prop(o, "InformationRegisterPeriodicity") {
        None | Some("Nonperiodical") => {}
        Some(p) => {
            let mut ty = FieldType::of(&[DATE]);
            ty.date = Some(if p == "Second" {
                DateFractions::DateTime
            } else {
                DateFractions::Date
            });
            fields.push(std_field("-2", "Period", "Период", false, ty));
        }
    }
    for tag in [ChildTag::Dimension, ChildTag::Resource, ChildTag::Attribute] {
        for c in o.children.iter().filter(|c| c.tag == tag) {
            let t = c.type_desc().ok_or_else(|| {
                DescrError::Unobserved(format!("field {} without a type", c.name))
            })?;
            fields.push(Field {
                id: format!("0:{}", c.id),
                name: Some(c.name.clone()),
                name_ru: None,
                read_only: false,
                ty: FieldKind::Value(type_of(cfg, t)?),
            });
        }
    }
    let key = type_id(cfg, &format!("InformationRegisterRecordKey.{}", o.name))
        .ok_or_else(|| DescrError::Unobserved(format!("the record key type of {}", o.name)))?;
    fields.push(std_field(
        RECORD_MANAGER_KEY_ID,
        "SourceRecordKey",
        "ИсходныйКлючЗаписи",
        true,
        FieldType::of(&[key.as_str()]),
    ));
    d.structures.push(Structure {
        name: path.to_string(),
        fields,
    });
    Ok(())
}

pub fn describe(cfg: &Configuration, form_id: &str, editable: bool) -> Result<String, DescrError> {
    describe_with_rights(
        cfg,
        form_id,
        editable,
        &super::rights::FormRights::default(),
    )
}

pub(crate) fn describe_with_rights(
    cfg: &Configuration,
    form_id: &str,
    editable: bool,
    rights: &super::rights::FormRights,
) -> Result<String, DescrError> {
    Ok(render(
        &descr_of(cfg, form_id)?,
        editable,
        super::pform::collections_first(form_id),
        rights,
    ))
}

pub(crate) fn descr_of(cfg: &Configuration, form_id: &str) -> Result<Descr, DescrError> {
    if let Some(f) = super::pform::by_key(form_id)
        && let Some(id) = brace::Guid::parse(f.uuid)
    {
        let mut d = described(cfg, id, Descr::default())?;
        if root_last(f.form_xml) && !d.structures.is_empty() {
            let root = d.structures.remove(0);
            d.structures.push(root);
        }
        return Ok(d);
    }
    let rest = form_id
        .strip_prefix("urn:form:md:")
        .ok_or(DescrError::UnknownForm)?;
    let (kind, uuid) = rest.split_once(':').ok_or(DescrError::UnknownForm)?;
    let mut d = Descr::default();
    let mut root = Vec::new();
    if let Some(g) = super::generated::of_urn(cfg, form_id) {
        match super::generated::form_xml(cfg, &g) {
            Ok(_) => return described(cfg, g.pseudo, d),
            Err(why) if kind != "0" => return Err(DescrError::Unobserved(why)),
            Err(_) => {}
        }
    }
    let form = cfg.objects.iter().find_map(|o| {
        if o.kind == md_model::MdKind::CommonForm && o.id.to_string() == uuid {
            return Some(o.id);
        }
        o.forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id.to_string() == uuid)
            .map(|f| f.id)
    });
    let common = cfg
        .objects
        .iter()
        .any(|o| o.kind == md_model::MdKind::CommonForm && o.id.to_string() == uuid);
    if let Some(f) = form.filter(|_| kind == "0" || kind == "7" && common) {
        return described(cfg, f, d);
    }
    let o = cfg
        .objects
        .iter()
        .find(|o| o.id.to_string() == uuid)
        .ok_or(DescrError::UnknownForm)?;
    if kind != "0" {
        return Err(DescrError::Unobserved(format!(
            "a generated form of kind {kind}"
        )));
    }
    object_structure(cfg, o, "root.Объект", false, &mut d)?;
    root.push(Field {
        id: "1".into(),
        name: Some("Объект".into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Object("root.Объект".into()),
    });
    d.structures.insert(
        0,
        Structure {
            name: "root".into(),
            fields: root,
        },
    );
    Ok(d)
}

fn root_last(form_xml: &str) -> bool {
    roxmltree::Document::parse(form_xml.trim_start_matches('\u{feff}'))
        .is_ok_and(|d| d.root_element().attribute("rootLast") == Some("true"))
}

fn added_columns(
    cfg: &Configuration,
    text: &str,
    attr: &str,
    path: &str,
    d: &mut Descr,
) -> Result<(), DescrError> {
    for (table, column, column_id, ty) in additional_columns(text) {
        let Some(section) = table
            .strip_prefix(&format!("{attr}."))
            .filter(|t| !t.contains('.'))
        else {
            continue;
        };
        let item = format!("{path}.{section}.item");
        let Some(st) = d.structures.iter_mut().find(|s| s.name == item) else {
            return Err(DescrError::Unobserved(format!(
                "an additional column {column} of {table}, not a tabular section"
            )));
        };
        let ty = form_type(cfg, &ty)?;
        let at = st
            .fields
            .iter()
            .position(|f| f.id == SOURCE_LINE_ID)
            .unwrap_or(st.fields.len());
        st.fields.insert(
            at,
            Field {
                id: format!("{column_id}:{ADDED_COLUMN}"),
                name: Some(column),
                name_ru: None,
                read_only: false,
                ty: FieldKind::Value(ty),
            },
        );
    }
    Ok(())
}

fn additional_columns(text: &str) -> Vec<(String, String, String, form_model::TypeDesc)> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    let local = |n: &roxmltree::Node, name: &str| n.is_element() && n.tag_name().name() == name;
    let child_text = |n: roxmltree::Node, path: &[&str]| -> Option<String> {
        let mut cur = n;
        for p in path {
            cur = cur.children().find(|c| local(c, p))?;
        }
        cur.text().map(|t| t.trim().to_string())
    };
    let mut out = Vec::new();
    for t in doc.descendants().filter(|n| local(n, "AdditionalColumns")) {
        let Some(table) = t.attribute("table") else {
            continue;
        };
        for c in t.children().filter(|n| local(n, "Column")) {
            let (Some(name), Some(ty)) =
                (c.attribute("name"), c.children().find(|n| local(n, "Type")))
            else {
                continue;
            };
            let types = ty
                .children()
                .filter(|n| local(n, "Type"))
                .filter_map(|n| n.text().map(|t| t.trim().to_string()))
                .collect();
            let num = |path: &[&str]| child_text(ty, path).and_then(|t| t.parse::<u32>().ok());
            let number = num(&["NumberQualifiers", "Digits"])
                .map(|d| (d, num(&["NumberQualifiers", "FractionDigits"]).unwrap_or(0)));
            let date =
                child_text(ty, &["DateQualifiers", "DateFractions"]).map(|f| match f.as_str() {
                    "Date" => form_model::DateParts::Date,
                    "Time" => form_model::DateParts::Time,
                    _ => form_model::DateParts::DateTime,
                });
            out.push((
                table.to_string(),
                name.to_string(),
                c.attribute("id").unwrap_or("1").to_string(),
                form_model::TypeDesc {
                    types,
                    string_len: num(&["StringQualifiers", "Length"]),
                    number,
                    date,
                },
            ));
        }
    }
    out
}

pub(crate) const ADDED_COLUMN: &str = "5bdad865-f2c5-434b-8041-ba4aad3b6687";

fn described(cfg: &Configuration, f: brace::Guid, mut d: Descr) -> Result<Descr, DescrError> {
    let mut root = Vec::new();
    let text = form_xml_arc(cfg, f)
        .ok_or_else(|| DescrError::Unobserved("the description of the form is not read".into()))?;
    let desc = form_desc(cfg, f)
        .ok_or_else(|| DescrError::Unobserved("the description of the form: parse error".into()))?;
    let ids = column_ids(&text);
    for a in &desc.attributes {
        let path = format!("root.{}", a.name);
        let ty = match a.ty.types.as_slice() {
            [t] if t == "cfg:ReportObject" => {
                let composer = settings_composer_type_id().ok_or_else(|| {
                    DescrError::Unobserved("the type КомпоновщикНастроекКомпоновкиДанных".into())
                })?;
                d.structures.push(Structure {
                    name: path.clone(),
                    fields: vec![
                        std_field(
                            REPORT_COMPOSER,
                            "SettingsComposer",
                            "КомпоновщикНастроек",
                            false,
                            FieldType::of(&[composer.as_str()]),
                        ),
                        std_field(
                            REPORT_TYPE_ID,
                            "ReportObjectTypeID",
                            "ИдентификаторТипаОтчета",
                            true,
                            FieldType::of(&[UUID]),
                        ),
                    ],
                });
                FieldKind::Object(path)
            }
            [t] if object_of(cfg, t).is_some() => {
                let o = object_of(cfg, t).ok_or(DescrError::UnknownForm)?;
                let movements = text.contains(&format!("<DataPath>{}.RegisterRecords", a.name));
                object_structure(cfg, o, &path, movements, &mut d)?;
                added_columns(cfg, &text, &a.name, &path, &mut d)?;
                FieldKind::Object(path)
            }
            [t] if t == "v8:ValueTable" || t == "v8:ValueTree" => {
                let item = format!("{path}.item");
                let own = ids.get(&a.name);
                let mut fields = Vec::new();
                for (k, c) in a.columns.iter().enumerate() {
                    let id = own
                        .and_then(|l| l.iter().find(|(n, _)| *n == c.name))
                        .map_or(k as i64 + 1, |(_, id)| *id);
                    fields.push(Field {
                        id: id.to_string(),
                        name: Some(c.name.clone()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(form_type(cfg, &c.ty)?),
                    });
                }
                d.structures.push(Structure {
                    name: item.clone(),
                    fields,
                });
                let c = Collection {
                    name: path.clone(),
                    item,
                    line_no: None,
                };
                if t == "v8:ValueTree" {
                    d.trees.push(c);
                } else {
                    d.collections.push(c);
                }
                FieldKind::Object(path)
            }
            [t] if record_manager_of(cfg, t).is_some() => {
                let o = record_manager_of(cfg, t).ok_or(DescrError::UnknownForm)?;
                record_structure(cfg, o, &path, &mut d)?;
                FieldKind::Object(path)
            }
            [t] if t == "cfg:ConstantsSet" => {
                let used = crate::consts::used_in(&desc.items, &a.name, &text);
                let mut fields = Vec::new();
                for o in cfg.objects.iter().filter(|o| {
                    o.kind == MdKind::Constant
                        && used
                            .iter()
                            .any(|u| bsl_prim::fold_name(u) == bsl_prim::fold_name(&o.name))
                }) {
                    let ty = match o.prop("Type") {
                        Some(Value::Type(t)) => type_of(cfg, t)?,
                        _ => {
                            return Err(DescrError::Unobserved(format!(
                                "the constant {} without a type",
                                o.name
                            )));
                        }
                    };
                    fields.push(Field {
                        id: format!("0:{}", o.id),
                        name: Some(o.name.clone()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(ty),
                    });
                }
                d.structures.push(Structure {
                    name: path.clone(),
                    fields,
                });
                FieldKind::Object(path)
            }
            _ => FieldKind::Value(form_type(cfg, &a.ty)?),
        };
        root.push(Field {
            id: a.id.to_string(),
            name: Some(a.name.clone()),
            name_ru: None,
            read_only: false,
            ty,
        });
    }
    d.structures.insert(
        0,
        Structure {
            name: "root".into(),
            fields: root,
        },
    );
    Ok(d)
}

impl Descr {
    pub(crate) fn structure(&self, name: &str) -> Option<&Structure> {
        self.structures.iter().find(|s| s.name == name)
    }
    pub(crate) fn collection(&self, name: &str) -> Option<&Collection> {
        self.collections
            .iter()
            .chain(self.trees.iter())
            .find(|c| c.name == name)
    }
    pub(crate) fn is_tree(&self, name: &str) -> bool {
        self.trees.iter().any(|c| c.name == name)
    }
}

fn column_ids(text: &str) -> std::collections::HashMap<String, Vec<(String, i64)>> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    for a in doc.descendants().filter(|n| {
        n.has_tag_name(("http://v8.1c.ru/8.3/xcf/logform", "Attribute"))
            || n.tag_name().name() == "Attribute"
    }) {
        let Some(name) = a.attribute("name") else {
            continue;
        };
        let Some(cols) = a.children().find(|c| c.tag_name().name() == "Columns") else {
            continue;
        };
        let list: Vec<(String, i64)> = cols
            .children()
            .filter(|c| c.tag_name().name() == "Column")
            .filter_map(|c| {
                Some((
                    c.attribute("name")?.to_string(),
                    c.attribute("id")?.parse().ok()?,
                ))
            })
            .collect();
        out.insert(name.to_string(), list);
    }
    out
}

pub(crate) fn form_desc(cfg: &Configuration, id: brace::Guid) -> Option<Arc<form_model::FormDesc>> {
    static CACHE: ConfigCache<brace::Guid, Option<Arc<form_model::FormDesc>>> = ConfigCache::new();
    CACHE.get_or_insert_with(cfg, id, || {
        let text = form_xml_arc(cfg, id)?;
        let mut desc = form_model::parse_form_xml(&text).ok()?;
        drop_unavailable_list_buttons(&mut desc);
        Some(Arc::new(desc))
    })
}

pub(crate) fn drop_unavailable_list_buttons(desc: &mut form_model::FormDesc) {
    use form_model::ItemKind;
    let uuid_of = |name: &str| {
        super::autoitems::LIST_COMMANDS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, u)| *u)
    };
    let choose: Vec<&str> = ["Choose"].iter().filter_map(|n| uuid_of(n)).collect();
    let rows: Vec<&str> = [
        "Create",
        "CreateFolder",
        "Copy",
        "SetDeletionMark",
        "Delete",
        "MoveItem",
    ]
    .iter()
    .filter_map(|n| uuid_of(n))
    .collect();
    let lists: Vec<&str> = desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
        .map(|a| a.name.as_str())
        .collect();
    let mut absent: Vec<(String, String, Vec<&str>)> = Vec::new();
    fn tables<'a>(items: &'a [form_model::Item], out: &mut Vec<&'a form_model::Item>) {
        for it in items {
            if matches!(it.kind, ItemKind::Table) {
                out.push(it);
            }
            tables(&it.children, out);
        }
    }
    let mut found = Vec::new();
    tables(&desc.items, &mut found);
    for t in found {
        let Some(path) = t.props.data_path.as_deref() else {
            continue;
        };
        if !lists
            .iter()
            .any(|l| bsl_prim::fold_name(l) == bsl_prim::fold_name(path))
        {
            continue;
        }
        let mut gone = Vec::new();
        if t.props.choice_mode != Some(true) {
            gone.extend(choose.iter().copied());
        }
        if t.props.change_row_set == Some(false) {
            gone.extend(rows.iter().copied());
        }
        if !gone.is_empty() {
            absent.push((t.id.to_string(), t.name.clone(), gone));
        }
    }
    if absent.is_empty() {
        return;
    }
    let gone = |command: &str| -> bool {
        if let Some(rest) = command.strip_prefix("Form.Item.")
            && let Some((table, name)) = rest.split_once(".StandardCommand.")
        {
            return uuid_of(name).is_some_and(|u| {
                absent.iter().any(|(_, t, g)| {
                    bsl_prim::fold_name(t) == bsl_prim::fold_name(table) && g.contains(&u)
                })
            });
        }
        command.split_once(':').is_some_and(|(table, uuid)| {
            absent
                .iter()
                .any(|(t, _, g)| t == table && g.iter().any(|x| x.eq_ignore_ascii_case(uuid)))
        })
    };
    fn prune(items: &mut Vec<form_model::Item>, gone: &dyn Fn(&str) -> bool) {
        items.retain(|it| !it.props.command_name.as_deref().is_some_and(gone));
        for it in items.iter_mut() {
            prune(&mut it.children, gone);
            prune(&mut it.parts, gone);
        }
    }
    prune(&mut desc.items, &gone);
    if let Some(bar) = desc.auto_command_bar.as_mut() {
        prune(&mut bar.children, &gone);
        prune(&mut bar.parts, &gone);
    }
}

pub(crate) fn drop_denied_command_buttons(
    desc: &mut form_model::FormDesc,
    denied: &std::collections::HashSet<String>,
) {
    if denied.is_empty() {
        return;
    }
    fn prune(items: &mut Vec<form_model::Item>, denied: &std::collections::HashSet<String>) {
        items.retain(|it| !denied.contains(&it.name));
        for it in items.iter_mut() {
            prune(&mut it.children, denied);
            prune(&mut it.parts, denied);
        }
    }
    prune(&mut desc.items, denied);
    if let Some(bar) = desc.auto_command_bar.as_mut() {
        prune(&mut bar.children, denied);
        prune(&mut bar.parts, denied);
    }
}

pub(crate) fn generated_form_text(cfg: &Configuration, name: &str) -> Option<String> {
    let mut parts = name.split('.');
    let (word, object, role) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let kind = appobj::model::ObjKind::from_word(word)?.md_kind();
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == object)?;
    let g = super::generated::of_role(o, role)?;
    super::generated::form_xml(cfg, &g).ok()
}

struct CachedEntry<V> {
    owner: Weak<dyn md_model::CodecState>,
    value: V,
}

const FORM_CACHE_CAP: usize = 512;

type CacheMap<K, V> = HashMap<(usize, K), CachedEntry<V>>;

pub(crate) struct ConfigCache<K, V> {
    map: OnceLock<RwLock<CacheMap<K, V>>>,
}

impl<K: Eq + std::hash::Hash, V: Clone> ConfigCache<K, V> {
    pub(crate) const fn new() -> Self {
        Self {
            map: OnceLock::new(),
        }
    }

    pub(crate) fn get_or_insert_with(
        &self,
        cfg: &Configuration,
        key: K,
        compute: impl FnOnce() -> V,
    ) -> V {
        let Some(root_info) = cfg.root_info.as_ref() else {
            return compute();
        };
        let owner_key = Arc::as_ptr(root_info) as *const () as usize;
        let owner_weak = Arc::downgrade(root_info);
        let full_key = (owner_key, key);
        let map = self.map.get_or_init(|| RwLock::new(HashMap::new()));
        if let Ok(guard) = map.read()
            && let Some(entry) = guard.get(&full_key)
            && Weak::ptr_eq(&entry.owner, &owner_weak)
            && entry.owner.strong_count() > 0
        {
            return entry.value.clone();
        }
        let value = compute();
        if let Ok(mut guard) = map.write() {
            if guard.len() >= FORM_CACHE_CAP {
                guard.retain(|_, v| v.owner.strong_count() > 0);
                if guard.len() >= FORM_CACHE_CAP {
                    guard.clear();
                }
            }
            guard.insert(
                full_key,
                CachedEntry {
                    owner: owner_weak,
                    value: value.clone(),
                },
            );
        }
        value
    }

    pub(crate) fn get_or_try_insert_with<E>(
        &self,
        cfg: &Configuration,
        key: K,
        compute: impl FnOnce() -> Result<V, E>,
    ) -> Result<V, E> {
        let Some(root_info) = cfg.root_info.as_ref() else {
            return compute();
        };
        let owner_key = Arc::as_ptr(root_info) as *const () as usize;
        let owner_weak = Arc::downgrade(root_info);
        let full_key = (owner_key, key);
        let map = self.map.get_or_init(|| RwLock::new(HashMap::new()));
        if let Ok(guard) = map.read()
            && let Some(entry) = guard.get(&full_key)
            && Weak::ptr_eq(&entry.owner, &owner_weak)
            && entry.owner.strong_count() > 0
        {
            return Ok(entry.value.clone());
        }
        let value = compute()?;
        if let Ok(mut guard) = map.write() {
            if guard.len() >= FORM_CACHE_CAP {
                guard.retain(|_, v| v.owner.strong_count() > 0);
                if guard.len() >= FORM_CACHE_CAP {
                    guard.clear();
                }
            }
            guard.insert(
                full_key,
                CachedEntry {
                    owner: owner_weak,
                    value: value.clone(),
                },
            );
        }
        Ok(value)
    }
}

pub(crate) fn mdconf_form_xml_cached(cfg: &Configuration, id: brace::Guid) -> Option<Arc<str>> {
    static CACHE: ConfigCache<brace::Guid, Option<Arc<str>>> = ConfigCache::new();
    CACHE.get_or_insert_with(cfg, id, || {
        mdconf::forms::form_xml(cfg, id)
            .map(|(text, _, _)| Arc::from(text.trim_start_matches('\u{feff}')))
    })
}

pub(crate) fn stored_field_map(
    cfg: &Configuration,
    id: brace::Guid,
    attr: &str,
) -> Result<Option<Vec<(String, u32)>>, super::query::QueryError> {
    type Maps = Option<Result<Arc<Vec<mdconf::forms::FieldMap>>, String>>;
    static CACHE: ConfigCache<brace::Guid, Maps> = ConfigCache::new();
    let maps = CACHE.get_or_insert_with(cfg, id, || {
        mdconf::forms::dl_field_maps(cfg, id).map(|r| r.map(Arc::new))
    });
    match maps {
        None => Ok(None),
        Some(Err(e)) => Err(super::query::QueryError::Unobserved(format!(
            "the field map the form stores: {e}"
        ))),
        Some(Ok(maps)) => Ok(maps
            .iter()
            .find(|(a, _)| crate::names::same(a, attr))
            .map(|(_, f)| f.clone())),
    }
}

pub(crate) fn stored_navigator_ext_tooltip(cfg: &Configuration, id: brace::Guid) -> Option<String> {
    static CACHE: ConfigCache<brace::Guid, Option<Arc<str>>> = ConfigCache::new();
    CACHE
        .get_or_insert_with(cfg, id, || {
            mdconf::forms::navigator_ext_tooltip(cfg, id).map(Arc::from)
        })
        .map(|s| s.to_string())
}

pub(crate) fn form_xml_arc(cfg: &Configuration, id: brace::Guid) -> Option<Arc<str>> {
    if let Some(text) = super::pform::form_xml(id) {
        return Some(text);
    }
    if let Some(g) = super::generated::of_pseudo(cfg, id) {
        return super::generated::form_xml(cfg, &g).ok().map(Arc::from);
    }
    if let Some(text) = mdconf_form_xml_cached(cfg, id) {
        return Some(text);
    }
    if let Some(o) = cfg
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::CommonForm && o.id == id)
    {
        let path = std::path::Path::new(o.kind.folder()?)
            .join(&o.name)
            .join("Ext")
            .join("Form.xml");
        let file = cfg.xml_origin.as_ref()?.get(&path)?;
        let text = std::str::from_utf8(file.bytes()).ok()?;
        return Some(Arc::from(text.trim_start_matches('\u{feff}')));
    }
    let name = cfg.index.names.get(&id)?;
    let mut parts = name.split('.');
    let (_, obj, _, form) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let o = cfg
        .objects
        .iter()
        .find(|o| o.name == obj && o.forms.iter().any(|f| f.id == id))?;
    let path = std::path::Path::new(o.kind.folder()?)
        .join(obj)
        .join("Forms")
        .join(form)
        .join("Ext")
        .join("Form.xml");
    let file = cfg.xml_origin.as_ref()?.get(&path)?;
    let text = std::str::from_utf8(file.bytes()).ok()?;
    Some(Arc::from(text.trim_start_matches('\u{feff}')))
}

pub(crate) fn form_xml_text(cfg: &Configuration, id: brace::Guid) -> Option<String> {
    form_xml_arc(cfg, id).map(|s| s.to_string())
}

fn collection(out: &mut String, c: &Collection) {
    let mut a = vec![
        ("name", c.name.as_str()),
        ("maxCount", "-1"),
        ("itemType", c.item.as_str()),
    ];
    if let Some(id) = c.line_no {
        a.push(("lineNoFieldId", id));
    }
    leaf(out, "uo:collection", &a, "");
}

fn render(
    d: &Descr,
    editable: bool,
    collections_first: bool,
    rights: &super::rights::FormRights,
) -> String {
    let mut out = String::new();
    response_open(&mut out);
    out.push_str(&format!("<descr xmlns:uo=\"{NS_UO}\">"));
    let unpaired = |c: &&Collection| !d.structures.iter().any(|s| s.name == c.name);
    if collections_first {
        for c in d.collections.iter().filter(unpaired) {
            collection(&mut out, c);
        }
    }
    let paired = |name: &str| d.collections.iter().find(|c| c.name == name);
    for s in &d.structures {
        let pair = paired(&s.name);
        if pair.is_some() {
            open(
                &mut out,
                "uo:structureAndCollection",
                &[("name", &s.name)],
                false,
            );
        }
        if s.fields.is_empty() {
            open(&mut out, "uo:structure", &[("name", &s.name)], true);
        } else {
            open(&mut out, "uo:structure", &[("name", &s.name)], false);
            for f in &s.fields {
                let mut attrs: Vec<(&str, &str)> = vec![("id", &f.id)];
                if let Some(n) = &f.name {
                    attrs.push(("name", n));
                }
                if let Some(n) = &f.name_ru {
                    attrs.push(("nameRu", n));
                }
                if f.read_only {
                    attrs.push(("mode", "r"));
                }
                match rights.field_imode_of(&s.name, f.name.as_deref(), f.name_ru.as_deref()) {
                    Some(super::rights::FieldIMode::None) => attrs.push(("imode", "none")),
                    Some(super::rights::FieldIMode::ReadOnly) => attrs.push(("imode", "r")),
                    None if f.read_only || (!editable && s.name != "root") => {
                        attrs.push(("imode", "r"));
                    }
                    None => {}
                }
                open(&mut out, "uo:field", &attrs, false);
                match &f.ty {
                    FieldKind::Object(name) => leaf(
                        &mut out,
                        "uo:type",
                        &[("object", "true"), ("name", name)],
                        "",
                    ),
                    FieldKind::Value(t) => type_element(&mut out, t),
                }
                end(&mut out, "uo:field");
            }
            end(&mut out, "uo:structure");
        }
        if let Some(c) = pair {
            collection(&mut out, c);
            end(&mut out, "uo:structureAndCollection");
        }
    }
    if !collections_first {
        for c in d.collections.iter().filter(unpaired) {
            collection(&mut out, c);
        }
    }
    for c in &d.trees {
        leaf(
            &mut out,
            "uo:tree",
            &[("name", c.name.as_str()), ("itemType", c.item.as_str())],
            "",
        );
    }
    out.push_str("</descr></response>");
    out
}

pub fn unknown_form_body(base: &str) -> String {
    let core = "http://v8.1c.ru/8.1/data/core";
    format!(
        "{}<?xml-stylesheet type=\"text/xsl\" href=\"{base}/e1csys/vrscore/exception.xslt?sysver=8.5.1.1529\"?>\
<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-12\"><descr xmlns=\"{core}\">Неизвестный идентификатор формы</descr>\
<lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/><category xmlns=\"{core}\">00000000000000000000000000</category>\
<creationStack xmlns=\"{core}\"></creationStack></exception>",
        super::xml::PROLOG
    )
}
