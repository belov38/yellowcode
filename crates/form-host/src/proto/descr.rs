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
const COLOR: &str = "9cd510c7-abfc-11d4-9434-004095e12fc7";
pub(crate) const UUID: &str = "fc01b5df-97fe-449b-83d4-218a090e681e";
const CATALOG_M12: &str = UUID;
pub(crate) const VALUE_STORAGE: &str = "e199ca70-93cf-46ce-a54b-6edc88c3a296";
const BINARY_DATA: &str = "87126200-3e98-44e0-b931-ccb1d7edc497";
pub(crate) const UNDEFINED_UUID: &str = "ee8d3e7c-f930-4a76-8aad-4ff9083a6ea6";
const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";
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
pub(crate) const EXT_DIMENSIONS_LINE: &str = "-12";
pub(crate) const EXT_DIMENSION_TYPE: &str = "-13";
pub(crate) const EXT_DIMENSION_PREDEFINED: &str = "-14";
const EXT_DIMENSION_TURNOVERS: &str = "-15";
pub(crate) const ACCOUNT_UUID_FIELD: &str = "-27";
pub(crate) const ACCOUNT_TYPE: &str = "872f7198-7083-4e3e-b57e-a2a9802c769e";
const SECTION_LINE: &str = "-2";

#[derive(Clone, Default)]
pub(crate) struct FieldType {
    pub(crate) ids: Vec<String>,
    pub(crate) length: Option<u32>,
    pub(crate) fixed_length: bool,
    pub(crate) number: Option<(u32, u32, bool)>,
    pub(crate) date: Option<DateFractions>,
    pub(crate) binary: Option<(u32, bool)>,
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
    pub(crate) fn number(digits: u32, fraction: u32, nonnegative: bool) -> FieldType {
        FieldType {
            number: Some((digits, fraction, nonnegative)),
            ..FieldType::of(&[NUMBER])
        }
    }

    fn attrs(&self) -> Vec<(&'static str, String)> {
        if self.ids.is_empty() {
            return Vec::new();
        }
        let has_num = self.ids.iter().any(|id| id == NUMBER);
        let has_str = self.ids.iter().any(|id| id == STRING);
        let has_date = self.ids.iter().any(|id| id == DATE);
        let has_bin = self.ids.iter().any(|id| id == BINARY_DATA);
        let mut a = Vec::new();
        if has_num && let Some((d, f, nonneg)) = self.number {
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
        if has_str {
            if let Some(l) = self.length {
                a.push(("length", l.to_string()));
            }
            if self.fixed_length {
                a.push(("fixed", "true".to_string()));
            }
        }
        if has_date {
            match self.date {
                Some(DateFractions::Date) => a.push(("dateFraction", "Date".to_string())),
                Some(DateFractions::Time) => a.push(("dateFraction", "Time".to_string())),
                _ => {}
            }
        }
        if has_bin && let Some((len, fixed)) = self.binary {
            if len != 0 {
                a.push(("binaryLength", len.to_string()));
            }
            if fixed {
                a.push(("binaryFixed", "true".to_string()));
            }
        }
        a
    }
}

#[derive(Clone)]
pub(crate) struct Field {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) name_ru: Option<String>,
    pub(crate) read_only: bool,
    pub(crate) ty: FieldKind,
}

#[derive(Clone)]
pub(crate) enum FieldKind {
    Value(FieldType),
    Object(String),
}

#[derive(Clone)]
pub(crate) struct Structure {
    pub(crate) name: String,
    pub(crate) fields: Vec<Field>,
}

#[derive(Clone)]
pub(crate) struct Collection {
    pub(crate) name: String,
    pub(crate) item: String,
    pub(crate) line_no: Option<&'static str>,
}

#[derive(Clone, Default)]
pub(crate) struct Descr {
    pub(crate) structures: Vec<Structure>,
    pub(crate) collections: Vec<Collection>,
    pub(crate) trees: Vec<Collection>,
    pub(crate) modes: FieldModes,
}

pub(crate) type FieldModes =
    std::sync::Arc<std::collections::HashMap<(String, String), super::rights::FieldIMode>>;

pub(crate) struct LiveDescr {
    of: Descr,
    next: std::cell::OnceCell<Box<LiveDescr>>,
}

impl LiveDescr {
    fn latest(&self) -> &LiveDescr {
        let mut at = self;
        while let Some(n) = at.next.get() {
            at = n;
        }
        at
    }

    pub(crate) fn replace(&self, mut d: Descr) {
        d.modes = self.latest().of.modes.clone();
        let _ = self.latest().next.set(Box::new(d.into()));
    }
}

impl From<Descr> for LiveDescr {
    fn from(of: Descr) -> Self {
        LiveDescr {
            of,
            next: std::cell::OnceCell::new(),
        }
    }
}

impl std::ops::Deref for LiveDescr {
    type Target = Descr;
    fn deref(&self) -> &Descr {
        &self.latest().of
    }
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

fn key_string(o: &MdObject, allowed: &str, length: u32) -> FieldType {
    FieldType {
        fixed_length: text_prop(o, allowed) == Some("Fixed"),
        ..FieldType::string(length)
    }
}

pub(crate) fn standard_attribute(
    cfg: &Configuration,
    o: &MdObject,
    name: &str,
) -> Option<(String, FieldType)> {
    let mut d = Descr::default();
    object_structure(cfg, o, "object", false, &mut d).ok()?;
    let same = |n: &Option<String>| n.as_deref().is_some_and(|n| crate::names::same(n, name));
    let fields = &d.structures.iter().find(|s| s.name == "object")?.fields;
    let f = fields
        .iter()
        .find(|f| f.id.starts_with('-') && (same(&f.name) || same(&f.name_ru)))?;
    match &f.ty {
        FieldKind::Value(t) => Some((f.id.clone(), t.clone())),
        FieldKind::Object(_) => None,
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

pub(crate) fn settings_part(t: bsl_vm::TypeId) -> Option<(&'static str, &'static str)> {
    [
        ("ОтборКомпоновкиДанных", "dcsset:Filter"),
        ("ПорядокКомпоновкиДанных", "dcsset:Order"),
        ("ВыбранныеПоляКомпоновкиДанных", "dcsset:SelectedFields"),
        (
            "УсловноеОформлениеКомпоновкиДанных",
            "dcsset:ConditionalAppearance",
        ),
        ("ОформлениеКомпоновкиДанных", "dcscor:Appearance"),
    ]
    .into_iter()
    .find(|(ru, _)| t == crate::names::type_id(ru))
}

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

pub(crate) fn interface_xml_type(id: &str) -> Option<&'static str> {
    if id == PICTURE {
        return Some("v8ui:Picture");
    }
    [("Шрифт", "v8ui:Font"), ("Цвет", "v8ui:Color")]
        .into_iter()
        .find(|(name, _)| catalog_type_id(name).as_deref() == Some(id))
        .map(|(_, x)| x)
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
        .map(|(id, _)| id.to_string().to_lowercase())
}

fn general_type_set_spec(q: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match q {
        "cfg:AnyRef" | "cfg:AnyIBRef" | "ent:AnyRef" | "ent:AnyIBRef" => {
            ("280f5f0e-9c8a-49cc-bf6d-4d296cc17a63", None)
        }
        "cfg:CatalogRef" => ("e61ef7b8-f3e1-4f4b-8ac7-676e90524997", Some("CatalogRef.")),
        "cfg:CatalogObject" => (
            "e2cb8e3e-31d7-4ebb-8cd2-3187c9586dce",
            Some("CatalogObject."),
        ),
        "cfg:DocumentRef" => ("38bfd075-3e63-4aaa-a93e-94521380d579", Some("DocumentRef.")),
        "cfg:DocumentObject" => (
            "f72bc2d7-45ee-4e28-84f8-87e13876a85b",
            Some("DocumentObject."),
        ),
        "cfg:EnumRef" => ("474c3bf6-08b5-4ddc-a2ad-989cedf11583", Some("EnumRef.")),
        "cfg:ChartOfCharacteristicTypesRef" => (
            "99892482-ed55-4fb5-a7f7-20888820a758",
            Some("ChartOfCharacteristicTypesRef."),
        ),
        "cfg:ChartOfCharacteristicTypesObject" => (
            "8f03014d-120b-4706-a0d8-d914e8fb56f3",
            Some("ChartOfCharacteristicTypesObject."),
        ),
        "cfg:ChartOfAccountsRef" => (
            "ac606d60-0209-4159-8e4c-794bc091ce38",
            Some("ChartOfAccountsRef."),
        ),
        "cfg:ChartOfAccountsObject" => (
            "71b5c8fd-60d6-4b3f-abd6-99e41a45d05c",
            Some("ChartOfAccountsObject."),
        ),
        "cfg:ChartOfCalculationTypesRef" => (
            "593cd424-0877-470d-91f9-b90a982059b4",
            Some("ChartOfCalculationTypesRef."),
        ),
        "cfg:ChartOfCalculationTypesObject" => (
            "58624d2c-d2af-4161-bd55-e2c2e2f2c0e6",
            Some("ChartOfCalculationTypesObject."),
        ),
        "cfg:ExchangePlanRef" => (
            "0a52f9de-73ea-4507-81e8-66217bead73a",
            Some("ExchangePlanRef."),
        ),
        "cfg:ExchangePlanObject" => (
            "b07cb0a1-1ca9-4efd-8824-140e7c7fe683",
            Some("ExchangePlanObject."),
        ),
        "cfg:BusinessProcessRef" => (
            "214fa4d8-6ba4-4748-a5e1-6332b5887780",
            Some("BusinessProcessRef."),
        ),
        "cfg:BusinessProcessObject" => (
            "1ea9fa7c-007b-4d21-8e10-1c311e80703f",
            Some("BusinessProcessObject."),
        ),
        "cfg:BusinessProcessRoutePointRef" => (
            "11e5f865-1501-40c6-b4d4-022095a296a5",
            Some("BusinessProcessRoutePointRef."),
        ),
        "cfg:TaskRef" => ("6291e9b3-8df5-44e1-b6b2-d9fe008016c0", Some("TaskRef.")),
        "cfg:TaskObject" => ("f2e2c026-7780-42d0-8008-4d5ba4a2432e", Some("TaskObject.")),
        "cfg:ConstantValueManager" => (
            "cc48cafe-e438-41a6-a8fc-b4e5abc0f313",
            Some("ConstantValueManager."),
        ),
        "cfg:InformationRegisterRecordSet" => (
            "07a69271-b204-40d7-842e-a5ce48c0c9bc",
            Some("InformationRegisterRecordSet."),
        ),
        "cfg:AccumulationRegisterRecordSet" => (
            "90639d75-0c70-4dce-994e-17840d13a3e3",
            Some("AccumulationRegisterRecordSet."),
        ),
        "cfg:AccountingRegisterRecordSet" => (
            "725c537f-a2e4-4714-85c4-77a4e36fb9eb",
            Some("AccountingRegisterRecordSet."),
        ),
        "cfg:CalculationRegisterRecordSet" => (
            "7d1d8e6f-ac14-4591-9de5-ac13d7220fa9",
            Some("CalculationRegisterRecordSet."),
        ),
        "cfg:CalculationRegisterRecalculationRecordSet" => (
            "c18ca26c-c18e-4da0-af61-fe6160d9ad11",
            Some("CalculationRegisterRecalculationRecordSet."),
        ),
        "cfg:SequenceRecordSet" => (
            "8c14f598-c69f-412d-bc22-8bd651798244",
            Some("SequenceRecordSet."),
        ),
        _ => return None,
    })
}

fn md_type_set_target<'a>(
    cfg: &'a Configuration,
    q: &str,
) -> Option<(String, Option<&'a TypeDescription>)> {
    if let Some(name) = q.strip_prefix("cfg:Characteristic.") {
        let obj = cfg.objects.iter().find(|o| {
            o.kind == MdKind::ChartOfCharacteristicTypes && crate::names::same(&o.name, name)
        })?;
        let uuid = obj
            .generated_types
            .iter()
            .find(|g| g.category == "Characteristic")
            .map(|g| g.type_id.to_string().to_lowercase())
            .or_else(|| type_id(cfg, &format!("Characteristic.{}", obj.name)))
            .unwrap_or_else(|| obj.id.to_string().to_lowercase());
        let inner = match obj.prop("Type") {
            Some(Value::Type(td)) => Some(td),
            _ => None,
        };
        return Some((uuid, inner));
    }
    if let Some(name) = q.strip_prefix("cfg:DefinedType.") {
        let obj = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::DefinedType && crate::names::same(&o.name, name))?;
        let uuid = obj
            .generated_types
            .iter()
            .find(|g| g.category == "DefinedType")
            .map(|g| g.type_id.to_string().to_lowercase())
            .or_else(|| type_id(cfg, &format!("DefinedType.{}", obj.name)))
            .unwrap_or_else(|| obj.id.to_string().to_lowercase());
        let inner = match obj.prop("Type") {
            Some(Value::Type(td)) => Some(td),
            _ => None,
        };
        return Some((uuid, inner));
    }
    None
}

fn direct_qname_uuid(cfg: &Configuration, q: &str) -> Result<String, DescrError> {
    let id = match q {
        "xs:string" => STRING.to_string(),
        "xs:decimal" => NUMBER.to_string(),
        "xs:boolean" => BOOLEAN.to_string(),
        "xs:dateTime" => DATE.to_string(),
        "xs:base64Binary" => BINARY_DATA.to_string(),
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
        _ => {
            if let Some((uuid, _)) = general_type_set_spec(q) {
                uuid.to_string()
            } else if let Some((uuid, _)) = md_type_set_target(cfg, q) {
                uuid
            } else if let Some(applied) = q.strip_prefix("cfg:") {
                type_id(cfg, applied)
                    .ok_or_else(|| DescrError::Unobserved(format!("form attribute type {q}")))?
            } else {
                platform_type_id(q)
                    .ok_or_else(|| DescrError::Unobserved(format!("form attribute type {q}")))?
            }
        }
    };
    Ok(id)
}

fn finalize_ids(ids: &mut Vec<String>) {
    ids.retain(|id| !id.is_empty() && id != UNDEFINED_UUID && id != ZERO_UUID);
    ids.sort();
    ids.dedup();
}

fn expand_stage2(
    cfg: &Configuration,
    entries: &[(String, String)],
    out: &mut FieldType,
) -> Result<(), DescrError> {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (uuid, q) in sorted {
        if let Some((_, prefix)) = general_type_set_spec(&q) {
            match prefix {
                None => out.ids.extend(any_ref_ids(cfg)),
                Some(p) => out.ids.extend(
                    cfg.index
                        .types
                        .iter()
                        .filter(|(_, n)| n.starts_with(p))
                        .map(|(id, _)| id.to_string().to_lowercase()),
                ),
            }
            continue;
        }
        if let Some((_, inner_opt)) = md_type_set_target(cfg, &q) {
            let Some(inner) = inner_opt else {
                continue;
            };
            for r in &inner.types {
                let mq = r.name.to_string();
                let mid = direct_qname_uuid(cfg, &mq)?;
                out.ids.push(mid.clone());
                match mid.as_str() {
                    DATE => {
                        out.date = Some(inner.date.unwrap_or(DateFractions::DateTime));
                    }
                    NUMBER => {
                        out.number = Some(
                            inner
                                .number
                                .map_or((10, 0, false), |n| (n.digits, n.fraction, n.nonnegative)),
                        );
                    }
                    STRING => {
                        out.length = Some(inner.string.map_or(0, |s| s.length));
                        out.fixed_length = inner.string.is_some_and(|s| s.fixed);
                    }
                    BINARY_DATA => {
                        out.binary = Some((0, false));
                    }
                    _ => {}
                }
            }
            continue;
        }
        out.ids.push(uuid);
    }
    finalize_ids(&mut out.ids);
    Ok(())
}

fn type_of(cfg: &Configuration, t: &TypeDescription) -> Result<FieldType, DescrError> {
    let single_q = (t.types.len() == 1).then(|| t.types[0].name.to_string());
    let effective = if let Some(q) = single_q.as_deref()
        && q.starts_with("cfg:DefinedType.")
        && let Some((_, Some(inner))) = md_type_set_target(cfg, q)
        && !inner.types.is_empty()
    {
        inner
    } else {
        t
    };

    let mut out = FieldType {
        length: effective.string.map(|s| s.length).or_else(|| {
            effective
                .types
                .iter()
                .any(|r| r.name.to_string() == "xs:string")
                .then_some(0)
        }),
        fixed_length: effective.string.is_some_and(|s| s.fixed),
        number: effective
            .number
            .map(|n| (n.digits, n.fraction, n.nonnegative))
            .or_else(|| {
                effective
                    .types
                    .iter()
                    .any(|r| r.name.to_string() == "xs:decimal")
                    .then_some((10, 0, false))
            }),
        date: effective.date.or_else(|| {
            effective
                .types
                .iter()
                .any(|r| r.name.to_string() == "xs:dateTime")
                .then_some(DateFractions::DateTime)
        }),
        binary: effective
            .types
            .iter()
            .any(|r| r.name.to_string() == "xs:base64Binary")
            .then_some((0, false)),
        ..FieldType::default()
    };

    let mut entries = Vec::with_capacity(effective.types.len());
    for r in &effective.types {
        let q = r.name.to_string();
        let uuid = direct_qname_uuid(cfg, &q).map_err(|_| {
            if r.set {
                DescrError::Unobserved(format!("type set {q}"))
            } else {
                DescrError::Unobserved(format!("type {q}"))
            }
        })?;
        entries.push((uuid, q));
    }
    expand_stage2(cfg, &entries, &mut out)?;

    if let [r] = t.types.as_slice()
        && r.set
    {
        let q = r.name.to_string();
        if q.starts_with("cfg:Characteristic.") {
            out.type_set = Some(q);
        } else if matches!(
            q.as_str(),
            "cfg:AnyRef" | "cfg:AnyIBRef" | "ent:AnyRef" | "ent:AnyIBRef"
        ) {
            out.type_set = Some("cfg:AnyRef".to_string());
        } else if general_type_set_spec(&q).is_some() {
            out.type_set = Some(q);
        }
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
        .map(|(id, _)| id.to_string().to_lowercase())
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
    let mut entries: Vec<(String, String)> = Vec::new();
    for &t in td.types() {
        match t {
            TypeId::STRING => {
                out.length = Some(td.string().length);
                out.fixed_length = td.string().allowed == bsl_stdlib::AllowedLength::Fixed;
                entries.push((STRING.to_string(), "xs:string".to_string()));
            }
            TypeId::NUMBER => {
                let n = td.number();
                out.number = Some((
                    n.digits,
                    n.fraction,
                    n.sign == bsl_stdlib::AllowedSign::Nonnegative,
                ));
                entries.push((NUMBER.to_string(), "xs:decimal".to_string()));
            }
            TypeId::BOOL => entries.push((BOOLEAN.to_string(), "xs:boolean".to_string())),
            TypeId::DATE => {
                out.date = Some(match td.date().parts {
                    bsl_stdlib::DateParts::Date => DateFractions::Date,
                    bsl_stdlib::DateParts::Time => DateFractions::Time,
                    bsl_stdlib::DateParts::DateTime => DateFractions::DateTime,
                });
                entries.push((DATE.to_string(), "xs:dateTime".to_string()));
            }
            t if t == crate::names::type_id("СписокЗначений") => {
                entries.push((VALUE_LIST.to_string(), "v8:ValueListType".to_string()));
            }
            t if t == crate::names::type_id("СтандартныйПериод") => {
                entries.push((STANDARD_PERIOD.to_string(), "v8:StandardPeriod".to_string()));
            }
            t if t == crate::names::type_id("УникальныйИдентификатор") => {
                entries.push((UUID.to_string(), "v8:UUID".to_string()));
            }
            t if t == crate::names::type_id("ДвоичныеДанные") => {
                out.binary = Some((0, false));
                entries.push((BINARY_DATA.to_string(), "xs:base64Binary".to_string()));
            }
            t if t == crate::names::type_id("ХранилищеЗначения") => {
                entries.push((VALUE_STORAGE.to_string(), "v8:ValueStorage".to_string()));
            }
            t if t == crate::names::type_id("ОписаниеТипов") => {
                entries.push((
                    TYPE_DESCRIPTION.to_string(),
                    "v8:TypeDescription".to_string(),
                ));
            }
            t if t == crate::names::type_id("ФорматированнаяСтрока") => {
                entries.push((
                    FORMATTED_STRING.to_string(),
                    "v8ui:FormattedString".to_string(),
                ));
            }
            t if t == crate::names::type_id("Картинка") => {
                entries.push((PICTURE.to_string(), "v8ui:Picture".to_string()));
            }
            t if settings_part(t).is_some() => {
                let (ru, q) = settings_part(t).unwrap_or_default();
                let id = catalog_type_id(ru).ok_or_else(|| {
                    DescrError::Unobserved("the type of an added attribute".into())
                })?;
                entries.push((id, q.to_string()));
            }
            t if t == crate::names::type_id("Цвет") => {
                entries.push((COLOR.to_string(), "v8ui:Color".to_string()));
            }
            t if super::query::column_enumeration(t).is_some() => {
                let (name, _) = super::query::column_enumeration(t).unwrap_or_default();
                let id = catalog_type_id(name).ok_or_else(|| {
                    DescrError::Unobserved("the type of an added attribute".into())
                })?;
                entries.push((id, format!("ent:{name}")));
            }
            t => {
                let q = ex
                    .runtime()
                    .types()
                    .app_type(t)
                    .map(|i| format!("cfg:{}", i.name_en))
                    .ok_or_else(|| {
                        DescrError::Unobserved("the type of an added attribute".into())
                    })?;
                let uuid = direct_qname_uuid(cfg, &q)
                    .map_err(|_| DescrError::Unobserved("the type of an added attribute".into()))?;
                entries.push((uuid, q));
            }
        }
    }
    if let [(_, q)] = entries.as_slice()
        && q.starts_with("cfg:DefinedType.")
        && let Some((_, Some(inner))) = md_type_set_target(cfg, q)
        && !inner.types.is_empty()
    {
        return type_of(cfg, inner);
    }
    expand_stage2(cfg, &entries, &mut out)?;
    Ok(out)
}

pub(crate) fn type_element(out: &mut String, t: &FieldType) {
    let mut ids = t.ids.clone();
    finalize_ids(&mut ids);
    let a = t.attrs();
    let a: Vec<(&str, &str)> = a.iter().map(|(k, v)| (*k, v.as_str())).collect();
    leaf(out, "uo:type", &a, &ids.join(" "));
}

fn qualified(
    mut ty: FieldType,
    qualifiers: &std::collections::HashMap<String, (bool, bool)>,
    path: &str,
) -> FieldType {
    if let Some((fixed, nonnegative)) = qualifiers.get(path) {
        ty.fixed_length |= *fixed;
        if let Some((_, _, sign)) = &mut ty.number {
            *sign |= *nonnegative;
        }
    }
    ty
}

pub(crate) fn parameter_type(
    cfg: &Configuration,
    text: &str,
    name: &str,
    ty: Option<&form_model::TypeDesc>,
) -> Result<(String, FieldType), DescrError> {
    let mut own = FieldType::default();
    if let Some(ty) = ty.filter(|t| !t.types.is_empty()) {
        let qualifiers = crate::open::field_qualifiers(text);
        own = qualified(form_type(cfg, ty)?, &qualifiers, &format!("?{name}"));
    }
    let mut described = own.clone();
    described.length = described.length.filter(|l| *l != 10);
    let types = ty.map_or(&[][..], |t| t.types.as_slice());
    let set = |q: &String| is_general_set(q) || md_type_set_target(cfg, q).is_some();
    if types.iter().any(set) {
        described.ids = (types.iter())
            .map(|q| direct_qname_uuid(cfg, q))
            .collect::<Result<_, _>>()?;
        finalize_ids(&mut described.ids);
        let names = |q: &str| types.iter().any(|t| t == q);
        if !names("xs:string") {
            (described.length, described.fixed_length) = (None, false);
        }
        if !names("xs:decimal") {
            described.number = None;
        }
        if !names("xs:dateTime") {
            described.date = None;
        }
        if !names("xs:base64Binary") {
            described.binary = None;
        }
        own.ids.clear();
    }
    let mut out = String::new();
    type_element(&mut out, &described);
    Ok((out, own))
}

pub(crate) fn is_general_set(q: &str) -> bool {
    general_type_set_spec(q).is_some()
}

pub(crate) fn only_type_of_set(cfg: &Configuration, q: &str) -> Option<String> {
    let (_, prefix) = general_type_set_spec(q)?;
    let mut types = (cfg.index.types.iter()).filter(|(_, n)| match prefix {
        Some(prefix) => n.starts_with(prefix),
        None => n
            .split_once('.')
            .is_some_and(|(kind, _)| kind.ends_with("Ref")),
    });
    let (_, only) = types.next()?;
    types.next().is_none().then(|| format!("cfg:{only}"))
}

pub(crate) fn is_single_type(cfg: &Configuration, ty: Option<&form_model::TypeDesc>) -> bool {
    ty.is_some_and(|t| match t.types.as_slice() {
        [q] => !is_general_set(q) && md_type_set_target(cfg, q).is_none(),
        _ => false,
    })
}

pub(crate) fn parameter_accepts(
    cfg: &Configuration,
    ty: Option<&form_model::TypeDesc>,
    q: &str,
) -> bool {
    fn one(cfg: &Configuration, declared: &str, q: &str, depth: usize) -> bool {
        if declared == q {
            return true;
        }
        if let Some((_, prefix)) = general_type_set_spec(declared) {
            let applied = q.strip_prefix("cfg:").unwrap_or_default();
            return match prefix {
                Some(prefix) => applied.starts_with(prefix),
                None => applied
                    .split_once('.')
                    .is_some_and(|(kind, _)| kind.ends_with("Ref")),
            };
        }
        if let Some((_, inner)) = md_type_set_target(cfg, declared) {
            return depth < 8
                && inner.is_some_and(|t| {
                    (t.types.iter()).any(|t| one(cfg, &t.name.to_string(), q, depth + 1))
                });
        }
        let local = |q: &str| q.split_once(':').map(|(_, n)| n.to_string());
        !declared.starts_with("cfg:") && !q.starts_with("cfg:") && local(declared) == local(q)
    }
    ty.is_none_or(|t| t.types.is_empty() || t.types.iter().any(|d| one(cfg, d, q, 0)))
}

fn form_type(cfg: &Configuration, t: &form_model::TypeDesc) -> Result<FieldType, DescrError> {
    if let [single] = t.types.as_slice()
        && single.starts_with("cfg:DefinedType.")
        && let Some((_, Some(inner))) = md_type_set_target(cfg, single)
        && !inner.types.is_empty()
    {
        return type_of(cfg, inner);
    }

    let mut out = FieldType::default();
    let mut entries = Vec::with_capacity(t.types.len());
    for q in &t.types {
        match q.as_str() {
            "xs:string" => {
                out.length = Some(t.string_len.unwrap_or(0));
            }
            "xs:decimal" => {
                let (d, f) = t.number.unwrap_or((10, 0));
                out.number = Some((d, f, false));
            }
            "xs:dateTime" => {
                out.date = Some(match t.date {
                    Some(form_model::DateParts::Date) => DateFractions::Date,
                    Some(form_model::DateParts::Time) => DateFractions::Time,
                    _ => DateFractions::DateTime,
                });
            }
            "xs:base64Binary" => {
                out.binary = Some((0, false));
            }
            _ => {}
        }
        let uuid = direct_qname_uuid(cfg, q)?;
        entries.push((uuid, q.clone()));
    }
    expand_stage2(cfg, &entries, &mut out)?;

    if t.types.len() == 1 {
        let q = t.types[0].as_str();
        match q {
            "cfg:AnyIBRef" | "cfg:AnyRef" | "ent:AnyRef" | "ent:AnyIBRef" => {
                out.type_set = Some("cfg:AnyRef".to_string());
            }
            _ if q.starts_with("cfg:Characteristic.") || general_type_set_spec(q).is_some() => {
                out.type_set = Some(q.to_string());
            }
            _ => {}
        }
    } else if t.types.iter().any(|q| q == "cfg:AnyRef") {
        out.type_set = Some("cfg:AnyRef".to_string());
    }
    Ok(out)
}

enum TableOrTreeKind {
    Other,
    Monotype { is_tree: bool },
    CompositeExcluded,
}

fn classify_md_table_or_tree(cfg: &Configuration, t: &TypeDescription) -> TableOrTreeKind {
    let single_q = (t.types.len() == 1).then(|| t.types[0].name.to_string());
    let effective = if let Some(q) = single_q.as_deref()
        && q.starts_with("cfg:DefinedType.")
        && let Some((_, Some(inner))) = md_type_set_target(cfg, q)
        && !inner.types.is_empty()
    {
        inner
    } else {
        t
    };
    let has_table_or_tree = effective.types.iter().any(|r| {
        matches!(
            r.name.to_string().as_str(),
            "v8:ValueTable" | "v8:ValueTree"
        )
    });
    if !has_table_or_tree {
        return TableOrTreeKind::Other;
    }
    if effective.types.len() == 1 {
        let is_tree = effective.types[0].name.to_string() == "v8:ValueTree";
        TableOrTreeKind::Monotype { is_tree }
    } else {
        TableOrTreeKind::CompositeExcluded
    }
}

fn classify_form_table_or_tree(cfg: &Configuration, types: &[String]) -> TableOrTreeKind {
    if types.len() == 1
        && types[0].starts_with("cfg:DefinedType.")
        && let Some((_, Some(inner))) = md_type_set_target(cfg, &types[0])
        && !inner.types.is_empty()
    {
        return classify_md_table_or_tree(cfg, inner);
    }
    let has_table_or_tree = types
        .iter()
        .any(|t| matches!(t.as_str(), "v8:ValueTable" | "v8:ValueTree"));
    if !has_table_or_tree {
        return TableOrTreeKind::Other;
    }
    if types.len() == 1 {
        TableOrTreeKind::Monotype {
            is_tree: types[0] == "v8:ValueTree",
        }
    } else {
        TableOrTreeKind::CompositeExcluded
    }
}

fn push_empty_collection(d: &mut Descr, path: String, is_tree: bool) -> FieldKind {
    let item = format!("{path}.item");
    d.structures.push(Structure {
        name: item.clone(),
        fields: Vec::new(),
    });
    let c = Collection {
        name: path.clone(),
        item,
        line_no: None,
    };
    if is_tree {
        d.trees.push(c);
    } else {
        d.collections.push(c);
    }
    FieldKind::Object(path)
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
        let ty = match classify_md_table_or_tree(cfg, t) {
            TableOrTreeKind::CompositeExcluded => continue,
            TableOrTreeKind::Monotype { is_tree } => {
                push_empty_collection(d, format!("{path}.{}", c.name), is_tree)
            }
            TableOrTreeKind::Other => FieldKind::Value(type_of(cfg, t)?),
        };
        fields.push(Field {
            id: format!("0:{}", c.id),
            name: Some(c.name.clone()),
            name_ru: None,
            read_only: false,
            ty,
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

fn flag_fields(o: &MdObject, tag: ChildTag) -> impl Iterator<Item = Field> + '_ {
    o.children
        .iter()
        .filter(move |c| c.tag == tag)
        .map(|c| Field {
            id: format!("0:{}", c.id),
            name: Some(c.name.clone()),
            name_ru: None,
            read_only: false,
            ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
        })
}

fn ext_dimension_types(
    cfg: &Configuration,
    o: &MdObject,
    path: &str,
    d: &mut Descr,
) -> Result<Field, DescrError> {
    let kinds = match o.prop("ExtDimensionTypes") {
        Some(Value::Ref(r)) => type_id(cfg, &r.name.replacen('.', "Ref.", 1)),
        _ => None,
    }
    .ok_or_else(|| DescrError::Unobserved(format!("the kinds of ext dimensions of {}", o.name)))?;
    let name = format!("{path}.ExtDimensionTypes");
    let item = format!("{name}.item");
    let mut items = vec![
        std_field(
            EXT_DIMENSIONS_LINE,
            "LineNumber",
            "НомерСтроки",
            false,
            FieldType::number(5, 0, true),
        ),
        std_field(
            EXT_DIMENSION_TYPE,
            "ExtDimensionType",
            "ВидСубконто",
            false,
            FieldType::of(&[kinds.as_str()]),
        ),
        std_field(
            EXT_DIMENSION_PREDEFINED,
            "Predefined",
            "Предопределенное",
            false,
            FieldType::of(&[BOOLEAN]),
        ),
        std_field(
            EXT_DIMENSION_TURNOVERS,
            "TurnoversOnly",
            "ТолькоОбороты",
            false,
            FieldType::of(&[BOOLEAN]),
        ),
    ];
    items.extend(flag_fields(o, ChildTag::ExtDimensionAccountingFlag));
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
        line_no: Some(EXT_DIMENSIONS_LINE),
    });
    Ok(Field {
        id: EXT_DIMENSIONS_LINE.into(),
        name: Some("ExtDimensionTypes".into()),
        name_ru: Some("ВидыСубконто".into()),
        read_only: false,
        ty: FieldKind::Object(name),
    })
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
            MdKind::ChartOfAccounts => "ChartOfAccountsRef",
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
                    _ => key_string(o, "CodeAllowedLength", code),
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
                if text_prop(o, "HierarchyType") != Some("HierarchyOfItems") {
                    fields.push(std_field(
                        "-6",
                        "IsFolder",
                        "ЭтоГруппа",
                        true,
                        FieldType::of(&[BOOLEAN]),
                    ));
                }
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
                    _ => key_string(o, "CodeAllowedLength", code),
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
            if bool_prop(o, "Hierarchical") {
                fields.push(std_field("-6", "Parent", "Родитель", false, own_ref()?));
                fields.push(std_field(
                    "-7",
                    "IsFolder",
                    "ЭтоГруппа",
                    true,
                    FieldType::of(&[BOOLEAN]),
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
        MdKind::ChartOfAccounts => {
            if o.children.iter().any(|c| c.tag == ChildTag::TabularSection) {
                return Err(DescrError::Unobserved(format!(
                    "the object of the chart of accounts {} with a tabular section",
                    o.name
                )));
            }
            fields.push(std_field("-2", "Ref", "Ссылка", true, own_ref()?));
            for (len, id, en, ru) in [
                ("CodeLength", "-7", "Code", "Код"),
                ("DescriptionLength", "-8", "Description", "Наименование"),
                ("OrderLength", "-17", "Order", "Порядок"),
            ] {
                let n = num_prop(o, len).unwrap_or(0);
                if n > 0 {
                    fields.push(std_field(id, en, ru, false, FieldType::string(n)));
                }
            }
            fields.push(std_field("-6", "Parent", "Родитель", false, own_ref()?));
            fields.push(std_field(
                "-10",
                "Type",
                "Вид",
                false,
                FieldType::of(&[ACCOUNT_TYPE]),
            ));
            for (id, en, ru, read_only) in [
                ("-11", "OffBalance", "Забалансовый", false),
                ("-4", "DeletionMark", "ПометкаУдаления", false),
                ("-5", "Predefined", "Предопределенный", true),
            ] {
                fields.push(std_field(id, en, ru, read_only, FieldType::of(&[BOOLEAN])));
            }
            fields.push(std_field(
                "-28",
                "PredefinedDataName",
                "ИмяПредопределенныхДанных",
                false,
                FieldType::string(256),
            ));
            fields.extend(own_fields(cfg, o, path, 9, d)?);
            fields.extend(flag_fields(o, ChildTag::AccountingFlag));
            if num_prop(o, "MaxExtDimensionCount").unwrap_or(0) > 0 {
                fields.push(ext_dimension_types(cfg, o, path, d)?);
            }
            fields.push(data_version());
            fields.push(Field {
                id: ACCOUNT_UUID_FIELD.into(),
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
                    _ => key_string(o, "NumberAllowedLength", len),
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
            (MdKind::InformationRegister, _, Some("Second")) => items.push(std_field(
                "-2",
                "Period",
                "Период",
                false,
                FieldType::of(&[DATE]),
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
        "ChartOfAccountsObject" => MdKind::ChartOfAccounts,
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

pub(crate) fn record_set_of<'a>(cfg: &'a Configuration, qname: &str) -> Option<&'a MdObject> {
    let rest = qname.strip_prefix("cfg:")?;
    let (head, name) = rest.split_once('.')?;
    let kind = match head {
        "InformationRegisterRecordSet" => MdKind::InformationRegister,
        "AccumulationRegisterRecordSet" => MdKind::AccumulationRegister,
        "AccountingRegisterRecordSet" => MdKind::AccountingRegister,
        "CalculationRegisterRecordSet" => MdKind::CalculationRegister,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn record_set_structure(
    cfg: &Configuration,
    r: &MdObject,
    path: &str,
    d: &mut Descr,
) -> Result<(), DescrError> {
    let kind_en = match r.kind {
        MdKind::InformationRegister => "InformationRegister",
        MdKind::AccumulationRegister => "AccumulationRegister",
        MdKind::AccountingRegister => "AccountingRegister",
        MdKind::CalculationRegister => "CalculationRegister",
        _ => {
            return Err(DescrError::Unobserved(format!(
                "the record set of {}",
                r.name
            )));
        }
    };
    let full = format!("{kind_en}.{}", r.name);
    let subordinate = match r.kind {
        MdKind::InformationRegister => {
            text_prop(r, "WriteMode").is_some_and(|m| m == "RecorderSubordinate")
        }
        MdKind::AccumulationRegister | MdKind::AccountingRegister | MdKind::CalculationRegister => {
            true
        }
        _ => false,
    };
    let recorder_ids = if subordinate {
        recorders(cfg, &full)
    } else {
        Vec::new()
    };
    let rec_refs: Vec<&str> = recorder_ids.iter().map(String::as_str).collect();
    let period_type = || -> Option<FieldType> {
        match r.kind {
            MdKind::InformationRegister => match text_prop(r, "InformationRegisterPeriodicity") {
                None | Some("Nonperiodical") => None,
                Some("Second" | "RecorderPosition") => Some(FieldType::of(&[DATE])),
                Some(_) => Some(FieldType {
                    date: Some(DateFractions::Date),
                    ..FieldType::of(&[DATE])
                }),
            },
            MdKind::AccumulationRegister | MdKind::AccountingRegister => {
                Some(FieldType::of(&[DATE]))
            }
            MdKind::CalculationRegister => Some(FieldType::of(&[DATE])),
            _ => None,
        }
    };

    let mut items = Vec::new();
    if subordinate {
        items.push(std_field(
            RECORD_SET_LINE,
            "LineNumber",
            "НомерСтроки",
            false,
            FieldType::number(9, 0, true),
        ));
        items.push(std_field(
            "-3",
            "Recorder",
            "Регистратор",
            false,
            FieldType::of(&rec_refs),
        ));
        items.push(std_field(
            "-5",
            "Active",
            "Активность",
            false,
            FieldType::of(&[BOOLEAN]),
        ));
    }
    if let Some(pt) = period_type() {
        items.push(std_field("-2", "Period", "Период", false, pt));
    }
    if r.kind == MdKind::AccumulationRegister && text_prop(r, "RegisterType") == Some("Balance") {
        items.push(std_field(
            "-9",
            "RecordType",
            "ВидДвижения",
            false,
            FieldType::of(&[RECORD_TYPE]),
        ));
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

    let filter_path = format!("{path}.Filter");
    let mut filter_fields: Vec<Field> = Vec::new();
    let push_filter_field = |d: &mut Descr,
                             filter_fields: &mut Vec<Field>,
                             id: String,
                             name: String,
                             name_ru: Option<String>,
                             base_ty: FieldType| {
        let sub_name = format!("{filter_path}.{name}");
        let mut val_ids = base_ty.ids.clone();
        if !val_ids.iter().any(|x| x == VALUE_LIST) {
            val_ids.push(VALUE_LIST.to_string());
        }
        val_ids.sort();
        let val_ty = FieldType {
            ids: val_ids,
            ..base_ty.clone()
        };
        d.structures.push(Structure {
            name: sub_name.clone(),
            fields: vec![
                std_field("-2", "Value", "Значение", false, val_ty),
                std_field(
                    "-3",
                    "Use",
                    "Использование",
                    false,
                    FieldType::of(&[BOOLEAN]),
                ),
                std_field("-4", "ValueFrom", "ЗначениеС", false, base_ty.clone()),
                std_field("-5", "ValueTo", "ЗначениеПо", false, base_ty),
                std_field(
                    "-6",
                    "ComparisonType",
                    "ВидСравнения",
                    false,
                    FieldType::of(&[COMPARISON_TYPE]),
                ),
            ],
        });
        filter_fields.push(Field {
            id,
            name: Some(name),
            name_ru,
            read_only: false,
            ty: FieldKind::Object(sub_name),
        });
    };

    if subordinate {
        push_filter_field(
            d,
            &mut filter_fields,
            "-3".into(),
            "Recorder".into(),
            Some("Регистратор".into()),
            FieldType::of(&rec_refs),
        );
    } else {
        if let Some(pt) = period_type() {
            push_filter_field(
                d,
                &mut filter_fields,
                "-2".into(),
                "Period".into(),
                Some("Период".into()),
                pt,
            );
        }
        for c in r.children.iter().filter(|c| c.tag == ChildTag::Dimension) {
            if matches!(c.prop("MainFilter"), Some(Value::Bool(false))) {
                continue;
            }
            let t = c.type_desc().ok_or_else(|| {
                DescrError::Unobserved(format!("the dimension {} of {full} without a type", c.name))
            })?;
            push_filter_field(
                d,
                &mut filter_fields,
                format!("0:{}", c.id),
                c.name.clone(),
                None,
                type_of(cfg, t)?,
            );
        }
    }

    let item_field = |id: &str, en: &str, ru: &str, read_only: bool, ty: FieldType| {
        std_field(&format!("{id}:{FILTER_ITEM}"), en, ru, read_only, ty)
    };
    d.structures.push(Structure {
        name: format!("{filter_path}.item"),
        fields: vec![
            item_field(
                "-3",
                "Use",
                "Использование",
                false,
                FieldType::of(&[BOOLEAN]),
            ),
            item_field("-7", "Name", "Имя", true, FieldType::string(0)),
            item_field(
                "-6",
                "ComparisonType",
                "ВидСравнения",
                false,
                FieldType::of(&[COMPARISON_TYPE]),
            ),
            item_field("-2", "Value", "Значение", false, FieldType::default()),
            item_field("-4", "ValueFrom", "ЗначениеС", false, FieldType::default()),
            item_field("-5", "ValueTo", "ЗначениеПо", false, FieldType::default()),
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
        name: format!("{path}.item"),
        fields: items,
    });
    d.structures.push(Structure {
        name: filter_path.clone(),
        fields: filter_fields,
    });
    d.collections.push(Collection {
        name: filter_path.clone(),
        item: format!("{filter_path}.item"),
        line_no: None,
    });
    d.structures.push(Structure {
        name: path.to_string(),
        fields: vec![Field {
            id: "-60001".into(),
            name: Some("Filter".into()),
            name_ru: Some("Отбор".into()),
            read_only: true,
            ty: FieldKind::Object(filter_path),
        }],
    });
    d.collections.push(Collection {
        name: path.to_string(),
        item: format!("{path}.item"),
        line_no: Some(RECORD_SET_LINE),
    });
    Ok(())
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

pub(crate) fn render_changed(
    d: &Descr,
    form_id: &str,
    rights: &super::rights::FormRights,
) -> String {
    render(d, true, super::pform::collections_first(form_id), rights)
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
    xml_tree::parse(form_xml.trim_start_matches('\u{feff}'))
        .is_ok_and(|d| d.root_element().attribute("rootLast") == Some("true"))
}

fn added_columns(
    cfg: &Configuration,
    text: &str,
    attr: &str,
    path: &str,
    d: &mut Descr,
) -> Result<(), DescrError> {
    let qualifiers = crate::open::field_qualifiers(text);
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
        let ty = qualified(
            form_type(cfg, &ty)?,
            &qualifiers,
            &format!("{table}.{column}"),
        );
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

pub(crate) fn fields_out_of_data(text: &str, attr: &str) -> Vec<String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let named = |n: roxmltree::Node, name: &str| n.is_element() && n.tag_name().name() == name;
    let table_data = |table: &str| {
        doc.descendants()
            .find(|n| named(*n, "Table") && n.attribute("name") == Some(table))
            .and_then(|t| t.children().find(|c| named(*c, "DataPath")))
            .and_then(|p| p.text())
            .map(str::trim)
    };
    let covers = |text: &str, field: &str| {
        text.strip_prefix(field)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    let Some(list) = doc
        .descendants()
        .find(|n| named(*n, "Attribute") && n.attribute("name") == Some(attr))
        .and_then(|a| a.children().find(|c| named(*c, "UseAlways")))
    else {
        return Vec::new();
    };
    list.children()
        .filter(|c| named(*c, "Field"))
        .filter_map(|c| c.text().map(str::trim))
        .filter(|field| {
            !doc.descendants().any(|n| {
                n.is_element()
                    && n.parent() != Some(list)
                    && n.text().map(str::trim).is_some_and(|t| {
                        covers(t, field)
                            || t.strip_prefix("Items.")
                                .and_then(|t| t.split_once(".CurrentData."))
                                .and_then(|(table, column)| {
                                    Some(format!("{}.{column}", table_data(table)?))
                                })
                                .is_some_and(|t| covers(&t, field))
                    })
            })
        })
        .map(str::to_string)
        .collect()
}

fn not_always_used(text: &str, attr: &str, path: &str, d: &mut Descr) {
    for field in fields_out_of_data(text, attr) {
        let always = matches!(
            field.split('.').collect::<Vec<_>>().as_slice(),
            [_, "Ref" | "Date" | "DeletionMark" | "Posted"]
        );
        if always {
            continue;
        }
        let parts: Vec<&str> = field.split('.').collect();
        let (owner, name, section) = match parts.as_slice() {
            [_, name] => (path.to_string(), *name, Some(format!("{path}.{name}"))),
            [_, section, name] => (format!("{path}.{section}.item"), *name, None),
            _ => continue,
        };
        if let Some(st) = d.structures.iter_mut().find(|s| s.name == owner) {
            st.fields.retain(|f| f.name.as_deref() != Some(name));
        }
        if let Some(section) = section {
            d.collections.retain(|c| c.name != section);
            d.structures.retain(|s| s.name != format!("{section}.item"));
        }
    }
}

fn additional_columns(text: &str) -> Vec<(String, String, String, form_model::TypeDesc)> {
    let Ok(doc) = xml_tree::parse(text) else {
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
                .filter(|n| local(n, "Type") || local(n, "TypeSet"))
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
    let qualifiers = crate::open::field_qualifiers(&text);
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
                not_always_used(&text, &a.name, &path, &mut d);
                FieldKind::Object(path)
            }
            _ if matches!(
                classify_form_table_or_tree(cfg, &a.ty.types),
                TableOrTreeKind::CompositeExcluded
            ) =>
            {
                continue;
            }
            _ if matches!(
                classify_form_table_or_tree(cfg, &a.ty.types),
                TableOrTreeKind::Monotype { .. }
            ) =>
            {
                let is_tree = matches!(
                    classify_form_table_or_tree(cfg, &a.ty.types),
                    TableOrTreeKind::Monotype { is_tree: true }
                );
                let item = format!("{path}.item");
                let own = ids.get(&a.name);
                let mut fields = Vec::new();
                for (k, c) in a.columns.iter().enumerate() {
                    let id = own
                        .and_then(|l| l.iter().find(|(n, _)| *n == c.name))
                        .map_or(k as i64 + 1, |(_, id)| *id);
                    let col_ty = match classify_form_table_or_tree(cfg, &c.ty.types) {
                        TableOrTreeKind::CompositeExcluded => continue,
                        TableOrTreeKind::Monotype { is_tree: col_tree } => {
                            let nested = format!("{item}.{}", c.name);
                            let kind = push_empty_collection(&mut d, nested.clone(), col_tree);
                            let table = format!("{}.{}", a.name, c.name);
                            let nested_item = format!("{nested}.item");
                            for (t, column, column_id, ty) in additional_columns(&text) {
                                if t != table {
                                    continue;
                                }
                                let ty = qualified(
                                    form_type(cfg, &ty)?,
                                    &qualifiers,
                                    &format!("{t}.{column}"),
                                );
                                if let Some(st) =
                                    d.structures.iter_mut().find(|s| s.name == nested_item)
                                {
                                    st.fields.push(Field {
                                        id: format!("{column_id}:{ADDED_COLUMN}"),
                                        name: Some(column),
                                        name_ru: None,
                                        read_only: false,
                                        ty: FieldKind::Value(ty),
                                    });
                                }
                            }
                            kind
                        }
                        TableOrTreeKind::Other => FieldKind::Value(qualified(
                            form_type(cfg, &c.ty)?,
                            &qualifiers,
                            &format!("{}.{}", a.name, c.name),
                        )),
                    };
                    fields.push(Field {
                        id: id.to_string(),
                        name: Some(c.name.clone()),
                        name_ru: None,
                        read_only: false,
                        ty: col_ty,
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
                if is_tree {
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
            [t] if record_set_of(cfg, t).is_some() => {
                let o = record_set_of(cfg, t).ok_or(DescrError::UnknownForm)?;
                record_set_structure(cfg, o, &path, &mut d)?;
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
            _ => FieldKind::Value(qualified(form_type(cfg, &a.ty)?, &qualifiers, &a.name)),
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
    pub(crate) fn mode(&self, s: &Structure, f: &Field) -> Option<super::rights::FieldIMode> {
        if self.modes.is_empty() {
            return None;
        }
        [&f.name, &f.name_ru]
            .into_iter()
            .flatten()
            .find_map(|n| (self.modes.get(&(s.name.clone(), bsl_prim::fold_name(n)))).copied())
    }
    pub(crate) fn seen(&self, s: &Structure) -> Option<Vec<usize>> {
        let hidden = |f: &Field| self.mode(s, f) == Some(super::rights::FieldIMode::None);
        if self.modes.is_empty() || !s.fields.iter().any(hidden) {
            return None;
        }
        let seen = s.fields.iter().enumerate().filter(|(_, f)| !hidden(f));
        Some(seen.map(|(k, _)| k).collect())
    }
    pub(crate) fn is_tree(&self, name: &str) -> bool {
        self.trees.iter().any(|c| c.name == name)
    }
}

fn column_ids(text: &str) -> std::collections::HashMap<String, Vec<(String, i64)>> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text) else {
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
        drop_excluded_command_buttons(&mut desc, &text);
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
    prune_buttons(desc, &gone);
}

pub(crate) fn drop_excluded_command_buttons(desc: &mut form_model::FormDesc, text: &str) {
    if !text.contains(".StandardCommand.")
        || !(text.contains("<ExcludedCommand>") || text.contains("<Customizable>false<"))
    {
        return;
    }
    let Ok(doc) = xml_tree::parse(text) else {
        return;
    };
    fn child<'a>(n: roxmltree::Node<'a, 'a>, tag: &str) -> Option<roxmltree::Node<'a, 'a>> {
        n.children().find(|c| c.tag_name().name() == tag)
    }
    fn excluded<'a>(n: roxmltree::Node<'a, 'a>) -> Vec<&'a str> {
        child(n, "CommandSet")
            .into_iter()
            .flat_map(|c| c.children())
            .filter(|c| c.tag_name().name() == "ExcludedCommand")
            .filter_map(|c| c.text().map(str::trim))
            .collect()
    }
    let root = doc.root_element();
    let mut form = excluded(root);
    if child(root, "Customizable").and_then(|c| c.text()) == Some("false") {
        form.push("CustomizeForm");
    }
    let items: HashMap<String, Vec<&str>> = doc
        .descendants()
        .filter(|n| n.is_element())
        .filter_map(|n| Some((bsl_prim::fold_name(n.attribute("name")?), excluded(n))))
        .filter(|(_, e)| !e.is_empty())
        .collect();
    let gone = |command: &str| -> bool {
        if let Some(name) = command.strip_prefix("Form.StandardCommand.") {
            return form.contains(&name);
        }
        command
            .strip_prefix("Form.Item.")
            .and_then(|r| r.split_once(".StandardCommand."))
            .is_some_and(|(item, name)| {
                items
                    .get(&bsl_prim::fold_name(item))
                    .is_some_and(|e| e.contains(&name))
            })
    };
    prune_buttons(desc, &gone);
}

fn prune_buttons(desc: &mut form_model::FormDesc, gone: &dyn Fn(&str) -> bool) {
    fn prune(items: &mut Vec<form_model::Item>, gone: &dyn Fn(&str) -> bool) {
        items.retain(|it| !it.props.command_name.as_deref().is_some_and(gone));
        for it in items.iter_mut() {
            prune(&mut it.children, gone);
            prune(&mut it.parts, gone);
        }
    }
    prune(&mut desc.items, gone);
    if let Some(bar) = desc.auto_command_bar.as_mut() {
        prune(&mut bar.children, gone);
        prune(&mut bar.parts, gone);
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
    cap: usize,
}

impl<K: Eq + std::hash::Hash, V: Clone> ConfigCache<K, V> {
    pub(crate) const fn new() -> Self {
        Self::with_cap(FORM_CACHE_CAP)
    }

    pub(crate) const fn with_cap(cap: usize) -> Self {
        Self {
            map: OnceLock::new(),
            cap,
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
            if guard.len() >= self.cap {
                guard.retain(|_, v| v.owner.strong_count() > 0);
                if guard.len() >= self.cap {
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
            if guard.len() >= self.cap {
                guard.retain(|_, v| v.owner.strong_count() > 0);
                if guard.len() >= self.cap {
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
        mdconf::forms::form_xml(cfg, id).map(|(text, _, _)| {
            let text = text.trim_start_matches('\u{feff}');
            match stored_form(cfg, id) {
                Some(stored) => Arc::from(with_stored_composer_paths(text, &stored.paths)),
                None => Arc::from(text),
            }
        })
    })
}

pub(crate) fn with_stored_composer_paths(
    text: &str,
    stored: &[(i64, String, Vec<String>)],
) -> String {
    let named: Vec<(String, String)> = stored
        .iter()
        .filter_map(|(item, attr, steps)| {
            let [composer, settings, part, rest @ ..] = steps.as_slice() else {
                return None;
            };
            if composer != REPORT_COMPOSER || part != "1" {
                return None;
            }
            let settings = match settings.as_str() {
                "0" => "Settings",
                "2" => "FixedSettings",
                _ => return None,
            };
            let column = match rest {
                [] => String::new(),
                [n] => format!(".{}", super::elements::filter_column_name(n.parse().ok()?)?),
                _ => return None,
            };
            Some((
                item.to_string(),
                format!("{attr}.SettingsComposer.{settings}.Filter{column}"),
            ))
        })
        .collect();
    if named.is_empty() {
        return text.to_string();
    }
    let Ok(doc) = xml_tree::parse(text) else {
        return text.to_string();
    };
    let mut inserts: Vec<(usize, &str)> = doc
        .descendants()
        .filter(|n| {
            n.is_element()
                && (n.tag_name().name().ends_with("Field") || n.tag_name().name() == "Table")
        })
        .filter(|n| {
            !n.children()
                .any(|c| c.is_element() && c.tag_name().name() == "DataPath")
        })
        .filter_map(|n| {
            let id = n.attribute("id")?;
            let (_, path) = named.iter().find(|(i, _)| i == id)?;
            let start = n.range().start;
            let end = start + text.get(start..)?.find('>')? + 1;
            (!text.get(start..end)?.ends_with("/>")).then_some((end, path.as_str()))
        })
        .collect();
    inserts.sort_unstable_by_key(|x| std::cmp::Reverse(x.0));
    let mut out = text.to_string();
    for (at, path) in inserts {
        let mut el = String::from("<DataPath>");
        super::xml::escape(path, &mut el);
        el.push_str("</DataPath>");
        out.insert_str(at, &el);
    }
    out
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

pub(crate) fn stored_form(
    cfg: &Configuration,
    id: brace::Guid,
) -> Option<Arc<mdconf::forms::StoredForm>> {
    static CACHE: ConfigCache<brace::Guid, Option<Arc<mdconf::forms::StoredForm>>> =
        ConfigCache::new();
    CACHE.get_or_insert_with(cfg, id, || {
        mdconf::forms::stored_form(cfg, id).map(Arc::new)
    })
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
    if let Some(text) = super::extmd::form_xml(id) {
        return Some(text);
    }
    if let Some(g) = super::generated::of_pseudo(cfg, id) {
        return super::generated::form_xml(cfg, &g).ok().map(Arc::from);
    }
    if let Some(text) = mdconf_form_xml_cached(cfg, id) {
        return Some(super::adopted::merge_xml(cfg, id, text));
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
        let arc = Arc::from(text.trim_start_matches('\u{feff}'));
        return Some(super::adopted::merge_xml(cfg, id, arc));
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
    let arc = Arc::from(text.trim_start_matches('\u{feff}'));
    Some(super::adopted::merge_xml(cfg, id, arc))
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
