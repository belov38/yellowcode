use std::collections::BTreeSet;

use md_model::{ChildTag, Configuration, MdKind, Value};
use roxmltree::{Document, Node};

use super::xml::escape;

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";

mod commands;
pub(crate) use commands::title_and_importance as command_title_and_importance;

const PICTURES: &str = include_str!("hippo/pictures.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Bar,
    Menu,
    Search,
    GroupBar,
    TableBar,
}

impl Place {
    fn word(self) -> &'static str {
        match self {
            Place::Bar => "bar",
            Place::Menu => "menu",
            Place::Search => "search",
            Place::GroupBar => "groupbar",
            Place::TableBar => "tablebar",
        }
    }
}

fn command_elem(uuid: &str, place: Place, variants: &[&str]) -> Option<&'static str> {
    variants
        .iter()
        .find_map(|v| commands::element(uuid, &format!("{}/{v}", place.word())))
        .or_else(|| commands::element(uuid, place.word()))
        .or_else(|| {
            const BARS: [Place; 3] = [Place::Bar, Place::GroupBar, Place::TableBar];
            BARS.contains(&place)
                .then(|| {
                    BARS.iter()
                        .find_map(|bar| commands::element(uuid, bar.word()))
                })
                .flatten()
        })
}

const FORM_PICTURES: &str = include_str!("hippo/form_pictures.txt");

fn form_picture(url: &str) -> Option<&'static str> {
    let q = url.split_once('?')?.1.replace("&amp;", "&");
    let get = |k: &str| {
        q.split('&')
            .find_map(|kv| kv.strip_prefix(k)?.strip_prefix('='))
            .map(str::to_string)
    };
    let form = get("form")?;
    let uuid = form.strip_prefix("urn:form:sys:")?;
    let field = get("field")?;
    let item = field.split_once(':')?.0;
    let key = format!("{uuid}:{item}:{}", get("prop")?);
    FORM_PICTURES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix(key.as_str())?.strip_prefix('\t'))
}

pub(crate) fn platform_text(key: &str) -> Option<&'static str> {
    commands::text(key).ok()
}

const EXTRA_V85_PICTURES: &[(&str, &str)] = &[
    (
        "v8res://core/_groupClosed.zip",
        "<manifest><pic url=\"v8res://core/_groupClosed.zip\"/><extended>false</extended>\
<item name=\"_groupClosed.svg\" scale=\"LowDPI\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_columnWidth.zip",
        "<manifest><pic url=\"v8res://moxel/_columnWidth.zip\"/><extended>false</extended>\
<item name=\"_columnWidth.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_rowHeight.zip",
        "<manifest><pic url=\"v8res://moxel/_rowHeight.zip\"/><extended>false</extended>\
<item name=\"_rowHeight.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_show.zip",
        "<manifest><pic url=\"v8res://moxel/_show.zip\"/><extended>false</extended>\
<item name=\"_show.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_hide.zip",
        "<manifest><pic url=\"v8res://moxel/_hide.zip\"/><extended>false</extended>\
<item name=\"_hide.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_insertColumnsRight.zip",
        "<manifest><pic url=\"v8res://moxel/_insertColumnsRight.zip\"/><extended>false</extended>\
<item name=\"_insertColumnsRight.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_insertColumnsLeft.zip",
        "<manifest><pic url=\"v8res://moxel/_insertColumnsLeft.zip\"/><extended>false</extended>\
<item name=\"_insertColumnsLeft.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_insertRowsBelow.zip",
        "<manifest><pic url=\"v8res://moxel/_insertRowsBelow.zip\"/><extended>false</extended>\
<item name=\"_insertRowsBelow.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_insertRowsAbove.zip",
        "<manifest><pic url=\"v8res://moxel/_insertRowsAbove.zip\"/><extended>false</extended>\
<item name=\"_insertRowsAbove.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_splitCell.zip",
        "<manifest><pic url=\"v8res://moxel/_splitCell.zip\"/><extended>false</extended>\
<item name=\"_splitCell.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
    (
        "v8res://moxel/_insertCell.zip",
        "<manifest><pic url=\"v8res://moxel/_insertCell.zip\"/><extended>false</extended>\
<item name=\"_insertCell.svg\" scale=\"LowDPI\" iface=\"Version8_5\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/></manifest>",
    ),
];

pub(super) fn picture_manifest(url: &str) -> Option<&'static str> {
    PICTURES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix(url)?.strip_prefix('\t'))
        .or_else(|| {
            EXTRA_V85_PICTURES
                .iter()
                .find_map(|&(u, m)| (u == url).then_some(m))
        })
}

fn attr_of<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[at..];
    Some(&rest[..rest.find('"')?])
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    escape(s, &mut out);
    out
}

fn lf<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name((NS_LF, name)))
}

fn lf_all<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.has_tag_name((NS_LF, name)))
}

#[derive(Debug, Clone, PartialEq)]
enum FieldType {
    String(u32),
    Number(u32, u32),
    Date,
    DateTime,
    Time,
    Boolean,
    Ref,
    Enum,
    ValueList,
    CompositeRef,
    Characteristic,
    ExchangePlanRef,
    AnyRef,
    TypeDescription,
    StandardPeriod,
    RefOrString,
    ValueListOrPrimitive,
    Mixed {
        format: Option<&'static str>,
        stretch: bool,
        history: Option<bool>,
    },
    Any,
    NoDataPath,
    Uuid,
    CompositeWithUuid,
    Picture,
    PeriodBound,
    ComposerField,
}

fn is_ref_typeset(t: &str) -> bool {
    t == "cfg:AnyRef"
        || t.starts_with("cfg:Characteristic.")
        || matches!(
            t,
            "cfg:CatalogRef"
                | "cfg:DocumentRef"
                | "cfg:EnumRef"
                | "cfg:ExchangePlanRef"
                | "cfg:BusinessProcessRef"
                | "cfg:BusinessProcessRoutePointRef"
                | "cfg:TaskRef"
                | "cfg:ChartOfCharacteristicTypesRef"
                | "cfg:ChartOfAccountsRef"
                | "cfg:ChartOfCalculationTypesRef"
        )
}

fn list_column_type(c: Node) -> Result<FieldType, String> {
    let own = field_type(c);
    let mixed = own
        .as_ref()
        .ok()
        .filter(|t| matches!(t, FieldType::Mixed { .. }))
        .cloned();
    let t = own
        .and_then(|t| match t {
            FieldType::Mixed { .. } => Err(String::new()),
            t => Ok(t),
        })
        .map(|t| match t {
            FieldType::CompositeRef
            | FieldType::Characteristic
            | FieldType::ExchangePlanRef
            | FieldType::AnyRef
            | FieldType::RefOrString
            | FieldType::TypeDescription => Ok(FieldType::Ref),
            t => Ok(t),
        })
        .and_then(|t| t);
    t.or_else(|e| {
        let types: Vec<&str> = lf(c, "tdp")
            .into_iter()
            .flat_map(|t| t.children())
            .filter(|n| n.tag_name().name() == "Type")
            .filter_map(|n| n.text())
            .filter(|t| *t != "v8:Null")
            .collect();
        let type_sets: Vec<&str> = lf(c, "tdp")
            .into_iter()
            .flat_map(|t| t.children())
            .filter(|n| n.tag_name().name() == "TypeSet")
            .filter_map(|n| n.text())
            .collect();
        let reference = |t: &&str| {
            t.strip_prefix("cfg:")
                .and_then(|r| r.split_once('.'))
                .is_some_and(|(k, _)| k.ends_with("Ref"))
        };
        let ref_sets_only = !type_sets.is_empty() && type_sets.iter().all(|s| is_ref_typeset(s));
        if lf(c, "tdp").is_none() {
            return Ok(if field_has_data_path(None, c) {
                FieldType::Any
            } else {
                FieldType::NoDataPath
            });
        }
        if types == ["v8:Type"]
            || types == ["v8:TypeDescription"]
            || (!types.is_empty() && types.iter().all(reference))
            || (!types.is_empty()
                && types.iter().any(reference)
                && types.iter().all(|t| reference(t) || *t == "xs:string"))
            || (ref_sets_only && types.iter().all(|t| reference(t) || *t == "xs:string"))
        {
            Ok(FieldType::Ref)
        } else {
            mixed.ok_or(e)
        }
    })
}

fn mixed_type(tdp: Node, types: &[&str]) -> Option<FieldType> {
    let text = |name: &str| {
        tdp.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
    };
    let sets: Vec<&str> = tdp
        .children()
        .filter(|n| n.tag_name().name() == "TypeSet")
        .filter_map(|n| n.text())
        .collect();
    let primitive =
        |t: &str| matches!(t, "xs:string" | "xs:decimal" | "xs:dateTime" | "xs:boolean");
    let kind = |t: &str| {
        t.strip_prefix("cfg:")?
            .split_once('.')
            .map(|(k, _)| k.to_string())
    };
    let reference = |t: &str| kind(t).is_some_and(|k| k.ends_with("Ref"));
    if types.is_empty()
        || types.len() + sets.len() < 2
        || !types.iter().all(|t| primitive(t) || reference(t))
        || !sets
            .iter()
            .all(|s| is_ref_typeset(s) && !s.starts_with("cfg:Characteristic."))
    {
        return None;
    }
    let primitives = types.iter().filter(|t| primitive(t)).count();
    let references = types.len() - primitives + sets.len();
    let plain = sets.is_empty()
        && references > 0
        && types
            .iter()
            .all(|t| *t == "xs:string" || reference(t) && !t.starts_with("cfg:EnumRef."));
    if plain
        && (primitives > 0
            || types.iter().all(|t| {
                kind(t).is_some_and(|k| {
                    matches!(
                        k.as_str(),
                        "CatalogRef" | "DocumentRef" | "ChartOfCharacteristicTypesRef"
                    )
                })
            }))
    {
        return None;
    }
    let number = |name: &str| text(name).and_then(|t| t.parse::<u32>().ok());
    Some(FieldType::Mixed {
        format: types
            .contains(&"xs:dateTime")
            .then(|| match text("DateFractions") {
                Some("Date") => "DLF=D",
                Some("Time") => "DLF=T",
                _ => "DLF=DT",
            }),
        stretch: references > 0
            || types.contains(&"xs:string")
                && stretches(&FieldType::String(number("Length").unwrap_or(0)))
            || types.contains(&"xs:decimal") && number("Digits") == Some(0),
        history: match (primitives, references) {
            (0, _) => Some(true),
            (_, 0) => Some(false),
            _ => None,
        },
    })
}

fn field_type(item: Node) -> Result<FieldType, String> {
    let tdp = lf(item, "tdp").ok_or("a field without its type")?;
    let child = |name: &str| {
        tdp.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
    };
    let owned: Vec<String> = tdp
        .children()
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| {
            let t = n.text()?;
            Some(match t.split_once(':') {
                Some((p, local))
                    if p != "v8ui"
                        && n.lookup_namespace_uri(Some(p))
                            == Some("http://v8.1c.ru/8.1/data/ui") =>
                {
                    format!("v8ui:{local}")
                }
                _ => t.to_string(),
            })
        })
        .collect();
    let types: Vec<&str> = owned
        .iter()
        .map(String::as_str)
        .filter(|t| *t != "v8:Null" || owned.len() == 1)
        .collect();
    if let Some(mixed) = mixed_type(tdp, &types) {
        return Ok(mixed);
    }
    match types.as_slice() {
        ["xs:string"] => Ok(FieldType::String(
            child("Length").and_then(|t| t.parse().ok()).unwrap_or(0),
        )),
        ["xs:decimal"] => Ok(FieldType::Number(
            child("Digits").and_then(|t| t.parse().ok()).unwrap_or(10),
            child("FractionDigits")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0),
        )),
        ["xs:dateTime"] if child("DateFractions") == Some("Date") => Ok(FieldType::Date),
        ["xs:dateTime"] if child("DateFractions") == Some("DateTime") => Ok(FieldType::DateTime),
        ["xs:dateTime"] if child("DateFractions") == Some("Time") => Ok(FieldType::Time),
        ["xs:boolean"] => Ok(FieldType::Boolean),
        [t] if is_single_applied_ref(t) => Ok(FieldType::Ref),
        [t] if t.starts_with("cfg:EnumRef.") => Ok(FieldType::Enum),
        [t] if t.ends_with(":AccumulationRecordType") || t.ends_with(":AccountType") => {
            Ok(FieldType::Enum)
        }
        ["v8:UUID"] if !tdp.children().any(|n| n.tag_name().name() == "TypeSet") => {
            Ok(FieldType::Uuid)
        }
        _ if types.contains(&"v8:UUID")
            && (tdp.children().any(|n| n.tag_name().name() == "TypeSet")
                || types.iter().any(|t| !is_non_edit_uuid_peer(t))) =>
        {
            Ok(FieldType::CompositeWithUuid)
        }
        ["v8:ValueListType"] => Ok(FieldType::ValueList),
        [_, _, ..]
            if types.contains(&"v8:ValueListType")
                && types.iter().all(|t| {
                    matches!(
                        *t,
                        "v8:ValueListType"
                            | "xs:string"
                            | "xs:decimal"
                            | "xs:dateTime"
                            | "xs:boolean"
                    )
                })
                && !tdp.children().any(|n| n.tag_name().name() == "TypeSet") =>
        {
            Ok(FieldType::ValueListOrPrimitive)
        }
        ["v8:TypeDescription"] => Ok(FieldType::TypeDescription),
        ["v8:StandardPeriod"] => Ok(FieldType::StandardPeriod),
        ["v8ui:Picture"] => Ok(FieldType::Picture),
        [
            "dcscor:Field",
            "xs:dateTime",
            "dcscor:DataCompositionPeriodAdditionType",
        ] => Ok(FieldType::PeriodBound),
        ["dcscor:Field"] => Ok(FieldType::ComposerField),
        [t] if (t.starts_with("dcscor:") || t.starts_with("dcsset:"))
            && t.contains(":DataComposition") =>
        {
            Ok(FieldType::Enum)
        }
        [t] if t.starts_with("dcscor:") || t.starts_with("dcsset:") => Ok(FieldType::String(0)),
        [_, _, ..]
            if types.iter().all(|t| {
                t.starts_with("cfg:CatalogRef.")
                    || t.starts_with("cfg:DocumentRef.")
                    || t.starts_with("cfg:ChartOfCharacteristicTypesRef.")
            }) =>
        {
            Ok(FieldType::CompositeRef)
        }
        [] if tdp.children().any(|n| {
            n.tag_name().name() == "TypeSet"
                && n.text()
                    .is_some_and(|t| t.starts_with("cfg:Characteristic."))
        }) =>
        {
            Ok(FieldType::Characteristic)
        }
        [] if tdp
            .children()
            .any(|n| n.tag_name().name() == "TypeSet" && n.text() == Some("cfg:AnyRef")) =>
        {
            Ok(FieldType::AnyRef)
        }
        [] if tdp.children().any(|n| {
            n.tag_name().name() == "TypeSet" && n.text() == Some("cfg:ExchangePlanRef")
        }) =>
        {
            Ok(FieldType::ExchangePlanRef)
        }
        [_, _, ..]
            if types.contains(&"xs:string")
                && types.iter().all(|t| {
                    *t == "xs:string"
                        || t.strip_prefix("cfg:")
                            .and_then(|r| r.split_once('.'))
                            .is_some_and(|(k, _)| k.ends_with("Ref"))
                }) =>
        {
            Ok(FieldType::RefOrString)
        }
        [] if tdp
            .children()
            .filter(|n| n.tag_name().name() == "TypeSet")
            .all(|n| n.text().is_some_and(is_ref_typeset))
            && tdp.children().any(|n| n.tag_name().name() == "TypeSet") =>
        {
            Ok(FieldType::AnyRef)
        }
        [] if !tdp.children().any(|n| n.tag_name().name() == "TypeSet") => Ok(FieldType::Any),
        _ => Err(format!("a field of the type {}", types.join(", "))),
    }
}

fn is_single_applied_ref(t: &str) -> bool {
    t.strip_prefix("cfg:")
        .and_then(|r| r.split_once('.'))
        .is_some_and(|(k, name)| {
            !name.is_empty()
                && matches!(
                    k,
                    "CatalogRef"
                        | "DocumentRef"
                        | "ChartOfCharacteristicTypesRef"
                        | "ChartOfAccountsRef"
                        | "ChartOfCalculationTypesRef"
                        | "ExchangePlanRef"
                        | "BusinessProcessRef"
                        | "BusinessProcessRoutePointRef"
                        | "TaskRef"
                )
        })
}

pub(crate) fn is_v85_iface(cfg: &Configuration) -> bool {
    cfg.props
        .iter()
        .find(|p| p.name == "InterfaceCompatibilityMode")
        .and_then(|p| match &p.value {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .is_some_and(|iface| matches!(iface, "Version8_5EnableTaxi" | "Version8_5"))
}

fn is_v82_iface(cfg: &Configuration) -> bool {
    cfg.props
        .iter()
        .find(|p| p.name == "InterfaceCompatibilityMode")
        .and_then(|p| match &p.value {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .is_some_and(|iface| matches!(iface, "Version8_2" | "Version8_2EnableTaxi"))
}

fn field_has_data_path(desc: Option<&DescIndex<'_>>, n: Node) -> bool {
    if lf(n, "prop").is_some_and(|p| p.children().any(|c| c.is_element())) {
        return true;
    }
    if lf(n, "propName")
        .and_then(|p| p.text())
        .is_some_and(|t| !t.trim().is_empty())
    {
        return true;
    }
    let name = n.attribute("name").unwrap_or_default();
    desc_prop(desc, name, "DataPath").is_some_and(|p| !p.trim().is_empty())
}

fn field_is_current_data(desc: Option<&DescIndex<'_>>, n: Node) -> bool {
    let prop = lf(n, "propName")
        .and_then(|p| p.text())
        .map(str::to_string)
        .or_else(|| desc_prop(desc, n.attribute("name").unwrap_or_default(), "DataPath"));
    prop.is_some_and(|p| {
        let up = p.trim().to_ascii_uppercase();
        up == "CURRENTDATA" || up.ends_with(".CURRENTDATA") || p.trim().ends_with(".ТекущиеДанные")
    })
}

fn field_has_tdp(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|tdp| {
        tdp.children()
            .any(|c| matches!(c.tag_name().name(), "Type" | "TypeSet"))
    })
}

fn number_choice(fraction: u32, input: Option<Node>) -> bool {
    fraction > 0 && input.and_then(|d| d.attribute("choiceBtn")) != Some("false")
}

fn reference_types(cfg: &Configuration) -> usize {
    cfg.objects
        .iter()
        .filter(|o| {
            matches!(
                o.kind,
                MdKind::Catalog
                    | MdKind::Document
                    | MdKind::Enum
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes
                    | MdKind::ExchangePlan
                    | MdKind::BusinessProcess
                    | MdKind::Task
            )
        })
        .count()
}

fn is_non_edit_uuid_peer(t: &str) -> bool {
    matches!(
        t,
        "v8:UUID" | "v8ui:Picture" | "v8:BinaryData" | "v8:ValueStorage" | "v8ui:FormattedString"
    )
}

fn field_is_non_edit_composite_uuid(n: Node) -> bool {
    let Some(tdp) = lf(n, "tdp") else {
        return false;
    };
    if tdp.children().any(|c| c.tag_name().name() == "TypeSet") {
        return false;
    }
    let types: Vec<String> = tdp
        .children()
        .filter(|c| c.tag_name().name() == "Type")
        .filter_map(|c| {
            let t = c.text()?;
            Some(match t.split_once(':') {
                Some((p, local))
                    if p != "v8ui"
                        && c.lookup_namespace_uri(Some(p))
                            == Some("http://v8.1c.ru/8.1/data/ui") =>
                {
                    format!("v8ui:{local}")
                }
                _ => t.to_string(),
            })
        })
        .collect();
    types.len() >= 2
        && types.iter().any(|t| t == "v8:UUID")
        && types.iter().all(|t| is_non_edit_uuid_peer(t))
}

fn field_is_single_uuid(n: Node) -> bool {
    matches!(field_type(n), Ok(FieldType::Uuid))
}

fn stretches(t: &FieldType) -> bool {
    match t {
        FieldType::String(l) => *l == 0 || *l > 10,
        FieldType::Number(0, _) => true,
        FieldType::Mixed { stretch, .. } => *stretch,
        FieldType::Ref
        | FieldType::Enum
        | FieldType::ValueList
        | FieldType::TypeDescription
        | FieldType::StandardPeriod
        | FieldType::CompositeRef
        | FieldType::Characteristic
        | FieldType::ExchangePlanRef
        | FieldType::AnyRef
        | FieldType::RefOrString
        | FieldType::Any
        | FieldType::Uuid
        | FieldType::CompositeWithUuid
        | FieldType::ComposerField => true,
        _ => false,
    }
}

struct DescIndex<'d> {
    doc: &'d Document<'d>,
    by_name: std::collections::HashMap<&'d str, Vec<Node<'d, 'd>>>,
    cmd_by_id: std::collections::HashMap<&'d str, Node<'d, 'd>>,
    cmd_by_name: std::collections::HashMap<&'d str, Node<'d, 'd>>,
    attr_by_folded: std::collections::HashMap<String, Node<'d, 'd>>,
    main_attr: Option<Node<'d, 'd>>,
    list_main_tables: std::cell::RefCell<std::collections::HashMap<String, Option<String>>>,
}

impl<'d> DescIndex<'d> {
    fn is_variant_appearance(&self, prop: &str) -> bool {
        self.doc
            .root_element()
            .children()
            .find(|c| c.tag_name().name() == "VariantAppearance")
            .and_then(|c| c.text())
            .is_some_and(|a| a.trim().to_uppercase() == prop.to_uppercase())
    }

    fn list_main_table(&self, attr: &str) -> Option<String> {
        if let Some(cached) = self.list_main_tables.borrow().get(attr) {
            return cached.clone();
        }
        let la = super::dlist::list_attr(self.doc.input_text(), attr);
        let result = if la.manual_query { None } else { la.main_table };
        self.list_main_tables
            .borrow_mut()
            .insert(attr.to_string(), result.clone());
        result
    }

    fn new(doc: &'d Document<'d>) -> Self {
        let mut by_name: std::collections::HashMap<&'d str, Vec<Node<'d, 'd>>> =
            std::collections::HashMap::new();
        let mut cmd_by_id = std::collections::HashMap::new();
        let mut cmd_by_name = std::collections::HashMap::new();
        let mut attr_by_folded = std::collections::HashMap::new();
        let mut main_attr = None;
        for n in doc.descendants() {
            if let Some(name) = n.attribute("name") {
                by_name.entry(name).or_default().push(n);
            }
            match n.tag_name().name() {
                "Command" => {
                    if let Some(id) = n.attribute("id") {
                        cmd_by_id.entry(id).or_insert(n);
                    }
                    if let Some(name) = n.attribute("name") {
                        cmd_by_name.entry(name).or_insert(n);
                    }
                }
                "Attribute" => {
                    if let Some(name) = n.attribute("name") {
                        attr_by_folded.entry(bsl_prim::fold_name(name)).or_insert(n);
                    }
                    if main_attr.is_none()
                        && n.children().any(|c| {
                            c.tag_name().name() == "MainAttribute" && c.text() == Some("true")
                        })
                    {
                        main_attr = Some(n);
                    }
                }
                _ => {}
            }
        }
        Self {
            doc,
            by_name,
            cmd_by_id,
            cmd_by_name,
            attr_by_folded,
            main_attr,
            list_main_tables: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }
}

struct Out<'d> {
    xml: String,
    pictures: Vec<String>,
    command_pictures: Vec<(String, String)>,
    desc: Option<&'d DescIndex<'d>>,
    common: std::collections::BTreeMap<String, String>,
    tri: Vec<(String, String)>,
    platform: bool,
    storage: bool,
    readonly: std::collections::HashSet<String>,
    user_shown: BTreeSet<String>,
    v85: bool,
    promoted_create: bool,
}

fn form_scroll<'a>(desc: Option<&DescIndex>, root: Node<'a, '_>, v85: bool) -> Option<&'a str> {
    const BY_ITSELF_85: [&str; 8] = [
        "cfg:CatalogObject.",
        "cfg:DocumentObject.",
        "cfg:ChartOfCharacteristicTypesObject.",
        "cfg:ChartOfAccountsObject.",
        "cfg:ChartOfCalculationTypesObject.",
        "cfg:ExchangePlanObject.",
        "cfg:BusinessProcessObject.",
        "cfg:TaskObject.",
    ];
    match root.attribute("scrollMode") {
        Some("useIfNecessary") => return Some(""),
        Some(v) => return Some(v),
        None => {}
    }
    let types: Vec<&str> = desc?
        .main_attr
        .into_iter()
        .flat_map(|a| a.children())
        .filter(|c| c.tag_name().name() == "Type")
        .flat_map(|t| t.children())
        .filter_map(|t| t.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    let of = |list: &[&str], t: &str| list.iter().any(|k| t.starts_with(k));
    let of_itself = matches!(types.as_slice(), [t] if *t == "cfg:DynamicList"
        || *t == "cfg:ReportObject" || t.starts_with("cfg:ReportObject.")
        || v85 && (*t == "cfg:ConstantsSet" || of(&BY_ITSELF_85, t)));
    Some(if of_itself { "" } else { "use" })
}

pub(crate) fn storage_form(cfg: &md_model::Configuration, form_id: &str) -> bool {
    form_id.strip_prefix("urn:form:md:0:").is_some_and(|id| {
        cfg.objects.iter().any(|o| {
            o.kind == md_model::MdKind::SettingsStorage
                && o.forms
                    .iter()
                    .any(|f| f.id.to_string().eq_ignore_ascii_case(id))
        })
    })
}

impl Out<'_> {
    fn item(&mut self, name: &str, parent: Option<&str>, elem: &str) {
        self.xml.push_str(&format!(
            "<hlfl:item name=\"{}\" create=\"true\">",
            esc(name)
        ));
        match parent {
            Some("") => self.xml.push_str("<hlfl:parent/>"),
            Some(p) => self
                .xml
                .push_str(&format!("<hlfl:parent>{}</hlfl:parent>", esc(p))),
            None => {}
        }
        self.xml.push_str(elem);
        self.xml.push_str("</hlfl:item>");
        self.note_pictures(elem);
    }

    fn note_command_picture(&mut self, command: &str, elem: &str) {
        let Some(at) = elem.find("<hlfl:pic ") else {
            return;
        };
        let tag = &elem[at..at + elem[at..].find('>').unwrap_or(0)];
        let Some(r) = attr_of(tag, "ref") else {
            return;
        };
        let opaque = if tag.contains(" t=\"false\"") {
            "-t"
        } else {
            ""
        };
        let key = format!("std{opaque}:{}", r.split_once(':').map_or(r, |(_, n)| n));
        let id = command.split_once(':').map_or(command, |(i, _)| i);
        let name = self
            .desc
            .and_then(|d| d.cmd_by_id.get(id).copied())
            .and_then(|c| c.attribute("name"))
            .unwrap_or(id)
            .to_string();
        if !self.command_pictures.iter().any(|(_, k)| *k == key) {
            self.command_pictures.push((name, key));
        }
    }

    fn note_pictures(&mut self, elem: &str) {
        let mut rest = elem;
        while let Some(at) = rest
            .find("<hlfl:pic ")
            .into_iter()
            .chain(rest.find("<hlfl:hoverPic "))
            .chain(rest.find("<hlfl:rowsPic "))
            .chain(rest.find("<hlfl:headerPic ").filter(|_| !self.platform))
            .chain(rest.find("<hlfl:footerPic ").filter(|_| !self.platform))
            .chain(rest.find("<hlfl:picVal "))
            .chain(rest.find("<hlfl:pict "))
            .min()
        {
            let from_col_pic = rest[at..].starts_with("<hlfl:headerPic ")
                || rest[at..].starts_with("<hlfl:footerPic ")
                || (!self.platform && rest[at..].starts_with("<hlfl:picVal "));
            rest = &rest[at..];
            let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
            let offset = if tag.contains(" tx=\"") {
                "tx:"
            } else if tag.contains(" t=\"false\"")
                && (tag.contains("url=\"e1cib/formpict?")
                    || self.platform && tag.contains("url=\"v8res://"))
            {
                "t:"
            } else {
                ""
            };
            let key = attr_of(tag, "url")
                .map(|u| format!("{offset}{u}"))
                .or_else(|| {
                    let opaque = if tag.contains(" t=\"false\"") {
                        "-t"
                    } else {
                        ""
                    };
                    let pixel = opaque
                        .is_empty()
                        .then(|| attr_of(tag, "tx").zip(attr_of(tag, "ty")))
                        .flatten();
                    attr_of(tag, "ref").map(|r| {
                        let name = r.split_once(':').map_or(r, |(_, n)| n);
                        match pixel {
                            Some((x, y)) => format!("std-tx:{x},{y}:{name}"),
                            None => format!("std{opaque}:{name}"),
                        }
                    })
                });
            let can_resolve = |k: &str| {
                let named = k.strip_prefix("std:").or_else(|| k.strip_prefix("std-t:"));
                if let Some(name) = named
                    && self.common.contains_key(name)
                {
                    return true;
                }
                let bare = k.strip_prefix("t:").unwrap_or(k);
                if bare.starts_with("e1cib/formpict?") {
                    return form_picture(bare).is_some();
                }
                if let Some(name) = bare.strip_prefix("std-t:")
                    && picture_manifest(bare).is_none()
                {
                    return picture_manifest(&format!("std:{name}")).is_some();
                }
                picture_manifest(bare).is_some()
            };
            if let Some(key) = key
                && (!from_col_pic || can_resolve(&key))
                && !self.pictures.contains(&key)
            {
                self.pictures.push(key);
            }
            rest = &rest[tag.len()..];
        }
    }
}

pub(crate) struct Form<'a> {
    pub titles: &'a [(String, String)],
    pub hidden: &'a BTreeSet<String>,
    pub cfg: &'a Configuration,
    pub id: &'a str,
    pub pictures: &'a std::collections::BTreeMap<String, String>,
}

impl Form<'_> {
    fn report_sysform(&self) -> bool {
        super::generated::of_urn(self.cfg, self.id).is_some_and(|g| {
            matches!(
                g.kind,
                super::generated::GenKind::ReportSettings
                    | super::generated::GenKind::ReportVariant
            )
        })
    }

    fn report_variant(&self) -> bool {
        super::generated::of_urn(self.cfg, self.id)
            .is_some_and(|g| g.kind == super::generated::GenKind::ReportVariant)
    }

    fn report_settings(&self) -> bool {
        super::generated::of_urn(self.cfg, self.id)
            .is_some_and(|g| g.kind == super::generated::GenKind::ReportSettings)
    }

    fn filled_user_settings(&self) -> bool {
        !super::elements::filled_user_settings(self.cfg, self.id).is_empty()
    }

    fn is_filled_user_settings(&self, table: &str) -> bool {
        super::elements::filled_user_settings(self.cfg, self.id)
            .iter()
            .any(|t| t == table)
    }

    fn bar_variants(&self) -> &'static [&'static str] {
        let owner = super::generated::of_urn(self.cfg, self.id)
            .map(|g| g.object)
            .or_else(|| {
                let uuid = self.id.rsplit(':').next()?;
                self.cfg.objects.iter().find(|o| {
                    o.kind != MdKind::CommonForm && o.forms.iter().any(|f| f.id.to_string() == uuid)
                })
            });
        if owner.is_some_and(|o| o.kind == MdKind::SettingsStorage) {
            return &["help"];
        }
        if owner.is_none() && super::pform::is_platform(self.id) {
            return &[];
        }
        match owner.map(|o| o.prop("IncludeHelpInContents")) {
            None | Some(Some(Value::Bool(true))) => &["help"],
            Some(_) => &[],
        }
    }
}

fn colors(b: Node) -> String {
    let mut out = String::new();
    for tag in ["txtClr", "bkClr", "brdClr"] {
        if let Some(c) = lf(b, tag) {
            let text = c.text().unwrap_or_default();
            if !text.contains(':') {
                out.push_str(&format!("<hlfl:{tag}>{}</hlfl:{tag}>", esc(text)));
                continue;
            }
            let (prefix, local) = text.split_once(':').unwrap_or(("", text));
            let ns = c.lookup_namespace_uri(Some(prefix)).unwrap_or_default();
            out.push_str(&format!(
                "<hlfl:{tag} xmlns:d5p1=\"{}\">d5p1:{}</hlfl:{tag}>",
                esc(ns),
                esc(local)
            ));
        }
    }
    out
}

const FORM_COMMAND: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

fn no_conversations(desc: Option<&DescIndex<'_>>, list_form: bool) -> Result<bool, String> {
    let Some(desc) = desc else {
        return Ok(list_form);
    };
    let Some(main) = desc.main_attr else {
        return Ok(true);
    };
    let ty = main
        .descendants()
        .find(|n| n.tag_name().name() == "Type" && n.children().all(|c| !c.is_element()))
        .and_then(|n| n.text())
        .unwrap_or_default();
    let object = |prefixes: &[&str]| prefixes.iter().any(|p| ty.starts_with(p));
    if object(&[
        "cfg:CatalogObject.",
        "cfg:DocumentObject.",
        "cfg:ChartOfCharacteristicTypesObject.",
        "cfg:ChartOfAccountsObject.",
        "cfg:InformationRegisterRecordManager.",
    ]) {
        Ok(false)
    } else if ty == "cfg:DynamicList"
        || ty == "cfg:ConstantsSet"
        || ty == "dcsset:SettingsComposer"
        || ty == "cfg:ReportObject"
        || ty == "cfg:DataProcessorObject"
        || object(&["cfg:DataProcessorObject.", "cfg:ReportObject."])
        || ty == "xs:string"
    {
        Ok(true)
    } else {
        Err(format!(
            "the layout of a form whose main attribute is of the type {ty}"
        ))
    }
}

fn form_description(form: &Form) -> Option<std::sync::Arc<str>> {
    let guid = super::generated::of_urn(form.cfg, form.id)
        .map(|g| g.pseudo)
        .or_else(|| {
            super::pform::by_key(form.id)
                .filter(|_| super::pform::is_platform(form.id))
                .and_then(|f| brace::Guid::parse(f.uuid))
        })
        .or_else(|| brace::Guid::parse(form.id.rsplit(':').next()?))?;
    super::descr::form_xml_arc(form.cfg, guid)
}

fn ru_of(n: Node) -> Option<String> {
    n.children()
        .filter(|i| i.tag_name().name() == "item")
        .find(|i| {
            i.children()
                .any(|c| c.tag_name().name() == "lang" && c.text() == Some("ru"))
        })
        .and_then(|i| i.children().find(|c| c.tag_name().name() == "content"))
        .and_then(|c| c.text())
        .map(str::to_string)
}

fn resolve_command_bar_repres(
    btn_repres: Option<&str>,
    cmd_repres: &str,
    in_bar: bool,
    has_pic: bool,
) -> Result<&'static str, String> {
    if let Some(r) = btn_repres.filter(|r| !r.is_empty() && *r != "Auto") {
        return match r {
            "Text" => Ok(" repres=\"Text\""),
            "Picture" => Ok(" repres=\"Picture\""),
            "PictureAndText" | "TextPicture" => Ok(""),
            other => Err(other.to_string()),
        };
    }
    let eff = match cmd_repres {
        "" | "Auto" => {
            if in_bar {
                if has_pic { "Picture" } else { "Text" }
            } else {
                "TextPicture"
            }
        }
        "Text" => "Text",
        "Picture" => {
            if has_pic {
                "Picture"
            } else {
                "Text"
            }
        }
        "TextPicture" | "PictureAndText" => "TextPicture",
        other => return Err(other.to_string()),
    };
    Ok(match eff {
        "Text" => " repres=\"Text\"",
        "Picture" => " repres=\"Picture\"",
        _ => "",
    })
}

struct FormCmdMeta {
    title: String,
    tooltip: Option<String>,
    shortcut: String,
    picture: Option<String>,
    cmd_repres: String,
}

fn is_view_status(c: Node) -> bool {
    c.has_tag_name((NS_LF, "viewStatusRepresentationRef"))
        || c.has_tag_name((NS_LF, "viewStatusRepresentation"))
}

fn view_status_align(c: Node) -> String {
    lf_all(c, "viewStatusData")
        .find_map(|d| d.attribute("hAlign"))
        .map(|h| format!(" hAlign=\"{}\"", esc(h)))
        .unwrap_or_default()
}

fn key_name(key: &str) -> std::borrow::Cow<'_, str> {
    if key.len() == 1 && key.bytes().all(|b| b.is_ascii_digit()) {
        format!("_{key}").into()
    } else {
        key.into()
    }
}

fn format_shortcut(raw: &str, refuse: &impl Fn(&str) -> String) -> Result<String, String> {
    let mut parts: Vec<&str> = raw.split('+').collect();
    let key = parts
        .pop()
        .filter(|k| !k.is_empty())
        .ok_or_else(|| refuse(&format!("the shortcut {raw}")))?;
    let mut mods = String::new();
    for m in ["Alt", "Ctrl", "Shift"] {
        if parts.contains(&m) {
            mods.push_str(&format!(" {m}=\"true\""));
        }
    }
    if parts
        .iter()
        .any(|p| !matches!(*p, "Alt" | "Ctrl" | "Shift"))
    {
        return Err(refuse(&format!("the shortcut {raw}")));
    }
    Ok(format!(
        "<hlfl:shortCut{mods}><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></hlfl:shortCut>",
        esc(&key_name(key))
    ))
}

fn resolve_form_cmd_meta(
    desc: Option<&DescIndex<'_>>,
    b: Node,
    command: &str,
    name: &str,
) -> Result<FormCmdMeta, String> {
    let refuse = |why: &str| format!("the layout of the button {name} (command {command}: {why})");
    let (id, _) = command.split_once(':').ok_or_else(|| refuse("no id"))?;
    let desc = desc.ok_or_else(|| refuse("no description"))?;
    let c = desc
        .cmd_by_id
        .get(id)
        .copied()
        .ok_or_else(|| refuse("no command"))?;
    let child = |tag: &str| c.children().find(|n| n.tag_name().name() == tag);
    let title = lf(b, "title")
        .and_then(|n| n.text())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .or_else(|| child("Title").and_then(ru_of).filter(|t| !t.is_empty()))
        .or_else(|| c.attribute("name").map(str::to_string))
        .ok_or_else(|| refuse("no title"))?;
    let own = desc.by_name.get(name).and_then(|items| {
        items.iter().find_map(|i| {
            i.children()
                .find(|c| c.tag_name().name() == "ExtendedTooltip")?
                .children()
                .find(|c| c.tag_name().name() == "Title")
                .and_then(ru_of)
        })
    });
    let tooltip = own
        .or_else(|| child("ToolTip").and_then(ru_of))
        .filter(|t| !t.is_empty());
    let shortcut = match child("Shortcut").and_then(|n| n.text()) {
        None => String::new(),
        Some(k) => format_shortcut(k, &refuse)?,
    };
    let cmd_pic = match child("Picture") {
        None => None,
        Some(p) => {
            let r = p
                .children()
                .find(|n| n.tag_name().name() == "Ref")
                .and_then(|n| n.text())
                .unwrap_or_default();
            if r.is_empty() {
                None
            } else {
                let pic_name = r
                    .strip_prefix("StdPicture.")
                    .or_else(|| r.strip_prefix("CommonPicture."))
                    .ok_or_else(|| refuse(&format!("the picture {r}")))?;
                let opaque = p
                    .children()
                    .find(|n| n.tag_name().name() == "LoadTransparent")
                    .and_then(|n| n.text())
                    == Some("false");
                let pixel = p
                    .children()
                    .find(|n| n.tag_name().name() == "TransparentPixel")
                    .and_then(|n| Some((n.attribute("x")?, n.attribute("y")?)))
                    .filter(|_| !opaque)
                    .map(|(x, y)| format!(" tx=\"{}\" ty=\"{}\"", esc(x), esc(y)))
                    .unwrap_or_default();
                Some(format!(
                    "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{}{pixel} ref=\"d5p1:{}\"/>",
                    if opaque { " t=\"false\"" } else { "" },
                    esc(pic_name)
                ))
            }
        }
    };
    let picture = own_picture(b).or(cmd_pic);
    let cmd_repres = child("Representation")
        .and_then(|n| n.text())
        .unwrap_or("Auto")
        .to_string();
    Ok(FormCmdMeta {
        title,
        tooltip,
        shortcut,
        picture,
        cmd_repres,
    })
}

fn form_command(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    b: Node,
    command: &str,
    name: &str,
    in_bar: bool,
    platform: bool,
) -> Result<String, String> {
    let refuse = |why: &str| format!("the layout of the button {name} (command {command}: {why})");
    let meta = resolve_form_cmd_meta(desc, b, command, name)?;
    let title = meta.title.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let is_v85 = is_v85_iface(form.cfg);
    let compat = super::session::compat_code(form.cfg);
    let hyper = b.attribute("kind") == Some("CommandBarHyperlink")
        && !is_v85
        && !is_v82_iface(form.cfg)
        && compat >= 80310;
    let repres = if platform
        && b.attribute("repres").is_none()
        && meta.cmd_repres == "Text"
        && meta.picture.is_none()
    {
        ""
    } else {
        resolve_command_bar_repres(
            b.attribute("repres"),
            &meta.cmd_repres,
            in_bar,
            meta.picture.is_some(),
        )
        .map_err(|r| refuse(&format!("the representation {r}")))?
    };
    let mut colours = if is_v85 { String::new() } else { colors(b) };
    if hyper
        && compat >= 80311
        && let Some(at) = colours.find("<hlfl:brdClr")
    {
        colours.truncate(at);
    }
    let tooltip = match meta.tooltip {
        Some(t)
            if matches!(
                b.attribute("tooltipRepres"),
                None | Some("Auto") | Some("Balloon")
            ) =>
        {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t))
        }
        _ => String::new(),
    };
    let loc = if is_v85 {
        "InCommandBar"
    } else {
        "InCommandBarAndInAdditionalSubmenu"
    };
    Ok(format!(
        "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"{loc}\"{}>\
{}{}{}{}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
        if hyper { " hyper=\"true\"" } else { "" },
        tooltip,
        meta.shortcut,
        meta.picture.unwrap_or_default(),
        colours,
        esc(name),
        esc(&title)
    ))
}

fn based_on_command(form: &Form, name: &str) -> Option<String> {
    let rest = name.strip_suffix("СоздатьНаОсновании")?;
    let uuid = form.id.rsplit(':').next()?;
    let owner = super::generated::of_urn(form.cfg, form.id)
        .map(|g| g.object)
        .or_else(|| {
            form.cfg
                .objects
                .iter()
                .find(|o| o.forms.iter().any(|f| f.id.to_string() == uuid))
        });
    let owner_ref = match owner.map(|o| (&o.kind, &o.name)) {
        Some((MdKind::Catalog, n)) => Some(format!("Catalog.{n}")),
        Some((MdKind::Document, n)) => Some(format!("Document.{n}")),
        Some((MdKind::ChartOfCharacteristicTypes, n)) => {
            Some(format!("ChartOfCharacteristicTypes.{n}"))
        }
        Some((MdKind::ExchangePlan, n)) => Some(format!("ExchangePlan.{n}")),
        Some((MdKind::ChartOfAccounts, n)) => Some(format!("ChartOfAccounts.{n}")),
        Some((MdKind::BusinessProcess, n)) => Some(format!("BusinessProcess.{n}")),
        Some((MdKind::Task, n)) => Some(format!("Task.{n}")),
        Some((MdKind::ChartOfCalculationTypes, n)) => Some(format!("ChartOfCalculationTypes.{n}")),
        Some((MdKind::DocumentJournal, _)) => None,
        Some(_) => return None,
        None => None,
    };
    let journal_docs: Option<Vec<String>> = owner
        .filter(|o| o.kind == MdKind::DocumentJournal)
        .map(|o| match o.prop("RegisteredDocuments") {
            Some(Value::RefList(l)) => l.iter().map(|r| r.name.clone()).collect(),
            _ => Vec::new(),
        });
    form.cfg
        .objects
        .iter()
        .filter(|x| {
            let word = match x.kind {
                MdKind::Catalog => "Справочник",
                MdKind::Document => "Документ",
                MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристик",
                MdKind::ExchangePlan => "ПланОбмена",
                MdKind::ChartOfAccounts => "ПланСчетов",
                MdKind::BusinessProcess => "БизнесПроцесс",
                MdKind::Task => "Задача",
                MdKind::ChartOfCalculationTypes => "ПланВидовРасчета",
                _ => return false,
            };
            rest.ends_with(&format!("{word}{}", x.name))
                && matches!(x.prop("BasedOn"), Some(Value::RefList(l))
                if match (&journal_docs, &owner_ref) {
                    (Some(docs), _) => l.iter().any(|r| docs.contains(&r.name)),
                    (None, Some(o)) => l.iter().any(|r| &r.name == o),
                    (None, None) => !l.is_empty(),
                })
        })
        .max_by_key(|x| x.name.chars().count())
        .map(|x| {
            let idx = match x.kind {
                MdKind::Catalog | MdKind::ChartOfCharacteristicTypes | MdKind::ChartOfAccounts => 3,
                _ => 2,
            };
            format!("{idx}:{}", x.id)
        })
}

fn named_command(form: &Form, name: &str) -> Option<String> {
    let mut p = name.split('.');
    let (kind, object, word, command) = (p.next()?, p.next()?, p.next()?, p.next()?);
    if word != "Команда" || p.next().is_some() {
        return None;
    }
    let kind = match kind {
        "Документ" => MdKind::Document,
        "Справочник" => MdKind::Catalog,
        _ => return None,
    };
    let o = form
        .cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == object)?;
    o.children
        .iter()
        .find(|c| c.tag == ChildTag::Command && c.name == command)
        .map(|c| format!("0:{}", c.id))
}

fn user_hidden_in(desc: Option<&DescIndex<'_>>, name: &str) -> bool {
    desc.and_then(|d| d.by_name.get(name)).is_some_and(|nodes| {
        nodes
            .iter()
            .filter_map(|n| n.children().find(|c| c.tag_name().name() == "UserVisible"))
            .any(|u| {
                u.children()
                    .any(|c| c.tag_name().name() == "Common" && c.text() == Some("false"))
            })
    })
}

fn desc_prop(desc: Option<&DescIndex<'_>>, name: &str, prop: &str) -> Option<String> {
    desc?
        .by_name
        .get(name)?
        .iter()
        .find_map(|n| n.children().find(|c| c.tag_name().name() == prop))
        .and_then(|c| c.text())
        .map(str::to_string)
}

fn desc_attr(desc: Option<&DescIndex<'_>>, name: &str, attr: &str) -> Option<String> {
    desc?
        .by_name
        .get(name)?
        .iter()
        .find(|n| n.attribute("id").is_some())
        .and_then(|n| n.attribute(attr))
        .map(str::to_string)
}

fn in_compact_button_group(b: Node) -> bool {
    let mut cur = b.parent();
    while let Some(p) = cur {
        if !p.has_tag_name((NS_LF, "group")) || p.attribute("kind") != Some("ButtonGroup") {
            return false;
        }
        match lf(p, "buttonsData")
            .and_then(|d| lf(d, "repres"))
            .and_then(|r| r.text())
        {
            Some("Compact") => return true,
            Some("Usual") => return false,
            _ => cur = p.parent(),
        }
    }
    false
}

fn own_look(elem: &str, b: Node, name: &str, is_v85: bool) -> Result<String, String> {
    let mut out = elem.to_string();
    let open_end = |s: &str| s.find('>').unwrap_or(s.len());
    let is_hyper = b.attribute("kind") == Some("CommandBarHyperlink");
    let place = match b.attribute("org") {
        Some("AutoGenerated") => None,
        _ => b.attribute("locationInCommandBar"),
    };
    match place {
        None if !is_v85
            && !is_hyper
            && b.attribute("org").is_none()
            && in_compact_button_group(b)
            && out[..open_end(&out)]
                .contains("locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"")
            && !out[..open_end(&out)].contains(" sticky=") =>
        {
            let at = open_end(&out);
            out.insert_str(at, " sticky=\"true\"");
        }
        None => {}
        Some("InCommandBarAndInAdditionalSubmenu") => {
            let right = out[..open_end(&out)].contains(" right=\"true\"");
            let moved = !is_v85
                && !is_hyper
                && !right
                && (in_compact_button_group(b)
                    || b.ancestors()
                        .any(|a| a.has_tag_name((NS_LF, "autoCommandBar"))));
            let target_loc = if is_v85 {
                "InCommandBar"
            } else {
                "InCommandBarAndInAdditionalSubmenu"
            };
            out = out.replacen(" important=\"false\"", "", 1);
            let head = &out[..open_end(&out)];
            if let Some(old) = attr_of(head, "locationInCommandBar").map(str::to_string)
                && old != target_loc
            {
                out = out.replacen(
                    &format!(" locationInCommandBar=\"{old}\""),
                    &format!(" locationInCommandBar=\"{target_loc}\""),
                    1,
                );
            }
            if moved && !out[..open_end(&out)].contains(" sticky=") {
                let at = open_end(&out);
                out.insert_str(at, " sticky=\"true\"");
            }
        }
        Some("InAdditionalSubmenu") => {
            let head = &out[..open_end(&out)];
            if let Some(old) = attr_of(head, "locationInCommandBar").map(str::to_string)
                && old != "InAdditionalSubmenu"
            {
                out = out.replacen(
                    &format!(" locationInCommandBar=\"{old}\""),
                    " locationInCommandBar=\"InAdditionalSubmenu\"",
                    1,
                );
            }
            if !out[..open_end(&out)].contains(" important=") {
                out = out.replacen(
                    "xsi:type=\"hlfl:Command\"",
                    "xsi:type=\"hlfl:Command\" important=\"false\"",
                    1,
                );
            }
        }
        Some("InCommandBar") => {
            let head = &out[..open_end(&out)];
            if let Some(old) = attr_of(head, "locationInCommandBar").map(str::to_string)
                && old != "InCommandBar"
            {
                out = out.replacen(
                    &format!(" locationInCommandBar=\"{old}\""),
                    " locationInCommandBar=\"InCommandBar\"",
                    1,
                );
            }
            out = out.replacen(" important=\"false\"", "", 1);
        }
        Some("Auto") => {}
        Some(l) => return Err(format!("the layout of the button {name} in the place {l}")),
    }
    if matches!(
        b.attribute("repres"),
        Some("PictureAndText" | "TextPicture")
    ) {
        let head = &out[..open_end(&out)];
        if let Some(old) = attr_of(head, "repres").map(str::to_string) {
            out = out.replacen(&format!(" repres=\"{old}\""), "", 1);
        }
    } else if let Some(r) = b.attribute("repres").filter(|r| *r != "Auto") {
        if !matches!(r, "Picture" | "Text") {
            return Err(format!(
                "the layout of the button {name} of the representation {r}"
            ));
        }
        let head = &out[..open_end(&out)];
        out = match attr_of(head, "repres") {
            Some(old) => out.replacen(
                &format!(" repres=\"{old}\""),
                &format!(" repres=\"{r}\""),
                1,
            ),
            None => out.replacen(
                " locationInCommandBar=",
                &format!(" repres=\"{r}\" locationInCommandBar="),
                1,
            ),
        };
    }
    if let Some(t) = lf(b, "title").and_then(|t| t.text())
        && let (Some(a), Some(z)) = (out.find("<hlfl:title>"), out.find("</hlfl:title>"))
    {
        let clean = t.replace("\r\n", " ").replace(['\r', '\n'], " ");
        out.replace_range(a + "<hlfl:title>".len()..z, &esc(&clean));
    }
    if !out.contains("<hlfl:pic ")
        && let Some(pic) = lf(b, "pic").map(|p| {
            own_picture(b).unwrap_or_else(|| {
                p.document().input_text()[p.range()]
                    .replacen("<lf:pic", "<hlfl:pic", 1)
                    .replace("</lf:pic>", "</hlfl:pic>")
            })
        })
    {
        let at = ["<hlfl:txtClr", "<hlfl:bkClr", "<hlfl:brdClr", "<hlfl:e "]
            .iter()
            .filter_map(|t| out.find(t))
            .min()
            .ok_or_else(|| format!("the layout of the button {name} with a picture"))?;
        out.insert_str(at, &pic);
    }
    if !is_v85
        && !is_hyper
        && let Some(v) = b.attribute("shapeRepres").filter(|v| *v != "None")
    {
        let at = open_end(&out);
        out.insert_str(at, &format!(" shapeRepres=\"{}\"", esc(v)));
    }
    Ok(out)
}

fn ru(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, t)| lang == "ru" && !t.is_empty())
                .map(|(_, t)| t.as_str())
        }
        _ => None,
    }
}

fn unset(v: Option<&Value>) -> bool {
    match v {
        None => true,
        Some(Value::Text(t)) => t.is_empty(),
        Some(Value::LStr(l)) => l.0.iter().all(|(_, s)| s.is_empty()),
        Some(Value::Xml(x)) => x.children.is_empty() && x.text.as_deref().unwrap_or("").is_empty(),
        _ => false,
    }
}

fn command_picture(v: Option<&Value>) -> Option<String> {
    let Some(Value::Xml(x)) = v else {
        return None;
    };
    let child = |n: &str| {
        x.children
            .iter()
            .find(|c| c.name.rsplit(':').next() == Some(n))
            .and_then(|c| c.text.as_deref())
            .map(str::trim)
    };
    let r = child("Ref")?;
    let name = r
        .strip_prefix("CommonPicture.")
        .or_else(|| r.strip_prefix("StdPicture."))?;
    Some(format!(
        "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d5p1:{}\"/>",
        if child("LoadTransparent") == Some("false") {
            " t=\"false\""
        } else {
            ""
        },
        esc(name)
    ))
}

fn md_std_command_texts(o: &md_model::MdObject, source: &str) -> Option<(String, String)> {
    let synonym = o
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or(o.name.as_str(), |(_, t)| t.as_str());
    match source {
        "100" => {
            let title = ru(o.prop("ExtendedPresentation")).unwrap_or(synonym);
            let tooltip = ru(o.prop("Explanation"))
                .or_else(|| ru(o.prop("ExtendedPresentation")))
                .unwrap_or(synonym);
            Some((title.to_string(), tooltip.to_string()))
        }
        "0" => {
            if matches!(o.kind, MdKind::DataProcessor | MdKind::Report) {
                let tooltip = ru(o.prop("Explanation"))
                    .or_else(|| ru(o.prop("ExtendedPresentation")))
                    .unwrap_or(synonym);
                Some((synonym.to_string(), tooltip.to_string()))
            } else {
                let list = ru(o.prop("ListPresentation")).unwrap_or(synonym);
                let tooltip = ru(o.prop("Explanation"))
                    .or_else(|| ru(o.prop("ExtendedListPresentation")))
                    .or_else(|| ru(o.prop("ListPresentation")))
                    .unwrap_or(synonym);
                Some((list.to_string(), tooltip.to_string()))
            }
        }
        "1" => {
            let obj_pres = ru(o.prop("ObjectPresentation")).unwrap_or(synonym);
            let tooltip = ru(o.prop("Explanation"))
                .or_else(|| ru(o.prop("ExtendedObjectPresentation")))
                .or_else(|| ru(o.prop("ObjectPresentation")))
                .unwrap_or(synonym);
            Some((format!("{obj_pres}: создать"), tooltip.to_string()))
        }
        "2" if o.kind == MdKind::Catalog => {
            let list = ru(o.prop("ListPresentation")).unwrap_or(synonym);
            Some((format!("{list}: создать группу"), list.to_string()))
        }
        "2" | "3" => {
            let obj_pres = ru(o.prop("ObjectPresentation")).unwrap_or(synonym);
            let extended = ru(o.prop("ExtendedObjectPresentation")).unwrap_or(obj_pres);
            Some((
                format!("{obj_pres}: создать на основании"),
                extended.to_string(),
            ))
        }
        _ => None,
    }
}

fn config_command(
    form: &Form,
    b: Node,
    command: &str,
    name: &str,
    in_bar: bool,
) -> Result<String, String> {
    let refuse = || format!("the layout of the button {name} (command {command})");
    let (source, uuid) = command.split_once(':').ok_or_else(refuse)?;
    let cats = "<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats>";
    let is_v85 = is_v85_iface(form.cfg);
    let loc = if is_v85 {
        "InCommandBar"
    } else {
        "InCommandBarAndInAdditionalSubmenu"
    };
    let bar_colors = if is_v85 { String::new() } else { colors(b) };
    match source {
        "100" => {
            let o = form
                .cfg
                .objects
                .iter()
                .find(|o| o.id.to_string() == uuid)
                .ok_or_else(refuse)?;
            let (title, tip) = md_std_command_texts(o, "100").ok_or_else(refuse)?;
            let pic = own_picture(b);
            let repres =
                resolve_command_bar_repres(b.attribute("repres"), "Auto", in_bar, pic.is_some())
                    .map_err(|_| refuse())?;
            let tooltip = if matches!(
                b.attribute("tooltipRepres"),
                None | Some("Auto") | Some("Balloon")
            ) {
                format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&tip))
            } else {
                String::new()
            };
            Ok(format!(
                "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"{loc}\">\
{tooltip}{}{bar_colors}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>{cats}</hlfl:e></hlfl:elem>",
                pic.unwrap_or_default(),
                esc(name),
                esc(&title)
            ))
        }
        "0" => {
            if let Some(o) = form
                .cfg
                .objects
                .iter()
                .find(|o| o.kind != MdKind::CommonCommand && o.id.to_string() == uuid)
            {
                let (title, tip) = md_std_command_texts(o, "0").ok_or_else(refuse)?;
                let pic = own_picture(b);
                let repres = resolve_command_bar_repres(
                    b.attribute("repres"),
                    "Auto",
                    in_bar,
                    pic.is_some(),
                )
                .map_err(|_| refuse())?;
                return Ok(format!(
                    "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"{loc}\">\
<hlfl:tooltip>{}</hlfl:tooltip>{}{bar_colors}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>{cats}</hlfl:e></hlfl:elem>",
                    esc(&tip),
                    pic.unwrap_or_default(),
                    esc(name),
                    esc(&title)
                ));
            }
            let (cmd_name, cmd_synonym, pic_prop, rep_prop, tip_prop) = if let Some(cc) = form
                .cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::CommonCommand && o.id.to_string() == uuid)
            {
                (
                    cc.name.as_str(),
                    &cc.synonym,
                    cc.prop("Picture"),
                    cc.prop("Representation"),
                    cc.prop("ToolTip"),
                )
            } else {
                let c = form
                    .cfg
                    .objects
                    .iter()
                    .flat_map(|o| o.children.iter())
                    .find(|c| c.tag == ChildTag::Command && c.id.to_string() == uuid)
                    .ok_or_else(refuse)?;
                (
                    c.name.as_str(),
                    &c.synonym,
                    c.prop("Picture"),
                    c.prop("Representation"),
                    c.prop("ToolTip"),
                )
            };
            let cmd_pic = if unset(pic_prop) {
                None
            } else {
                Some(command_picture(pic_prop).ok_or_else(refuse)?)
            };
            let picture = own_picture(b).or(cmd_pic);
            let representation = match rep_prop {
                Some(Value::Text(r)) => r.as_str(),
                _ => "Auto",
            };
            let repres = resolve_command_bar_repres(
                b.attribute("repres"),
                representation,
                in_bar,
                picture.is_some(),
            )
            .map_err(|_| refuse())?;
            let tooltip = match tip_prop {
                Some(Value::LStr(l)) => {
                    l.0.iter()
                        .find(|(lang, t)| lang == "ru" && !t.is_empty())
                        .map(|(_, t)| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
                }
                v if unset(v) => None,
                _ => return Err(refuse()),
            };
            let title = cmd_synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.trim().is_empty())
                .map_or(cmd_name, |(_, t)| t.as_str());
            Ok(format!(
                "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"{loc}\">{}{}{bar_colors}\
<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>{cats}</hlfl:e></hlfl:elem>",
                tooltip.unwrap_or_default(),
                picture.unwrap_or_default(),
                esc(name),
                esc(title)
            ))
        }
        "2" | "3" => {
            let o = form
                .cfg
                .objects
                .iter()
                .find(|o| o.id.to_string() == uuid)
                .filter(|o| !in_bar || super::autoitems::based_on_cmd_index(o.kind) == source)
                .ok_or_else(refuse)?;
            let (title, tip) = md_std_command_texts(o, source).ok_or_else(refuse)?;
            let picture = own_picture(b);
            let repres = resolve_command_bar_repres(
                b.attribute("repres"),
                "Auto",
                in_bar,
                picture.is_some(),
            )
            .map_err(|_| refuse())?;
            Ok(format!(
                "<hlfl:elem xsi:type=\"hlfl:Command\"{repres} locationInCommandBar=\"{loc}\">\
<hlfl:tooltip>{}</hlfl:tooltip>{}{bar_colors}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>{cats}</hlfl:e>\
</hlfl:elem>",
                esc(&tip),
                picture.unwrap_or_default(),
                esc(name),
                esc(&title)
            ))
        }
        _ => Err(refuse()),
    }
}

pub(crate) fn layouter(elements: &str, form: &Form) -> Result<String, String> {
    layouter_with_rights(elements, form, &super::rights::FormRights::default())
}

pub(crate) fn layouter_with_rights(
    elements: &str,
    form: &Form,
    rights: &super::rights::FormRights,
) -> Result<String, String> {
    let desc = form_description(form);
    let out = layout_with_desc(elements, form, desc.as_deref(), rights)?;
    Ok(hidden_fields(elements, out))
}

fn hidden_fields(elements: &str, layout: String) -> String {
    let Ok(doc) = xml_tree::parse(elements.trim_start_matches('\u{feff}')) else {
        return layout;
    };
    let off: Vec<(String, &'static str)> = doc
        .descendants()
        .filter(|n| {
            (n.has_tag_name((NS_LF, "field"))
                || n.has_tag_name((NS_LF, "table"))
                || n.has_tag_name((NS_LF, "button")))
                && n.attribute("visible") == Some("false")
        })
        .filter_map(|n| n.attribute("name"))
        .map(|n| (n.to_string(), "visible"))
        .collect();
    if off.is_empty() {
        return layout;
    }
    let pre = opening_pre(&layout, &off);
    let outer: Vec<String> = doc
        .descendants()
        .filter(|n| n.has_tag_name((NS_LF, "table")) && n.attribute("visible") == Some("false"))
        .filter_map(|n| n.attribute("name"))
        .flat_map(|n| {
            ["richGroup", "group"].map(|p| format!("<hlfl:item name=\"{}#{p}\">", esc(n)))
        })
        .collect();
    let both = " visible=\"false\" groupVisible=\"false\"";
    let pre = outer
        .iter()
        .fold(pre, |pre, head| match pre.find(head.as_str()) {
            Some(at) => {
                let end = pre[at..].find("</hlfl:item>").map_or(pre.len(), |e| at + e);
                let part = &pre[at..end];
                let part = if part.contains(both) {
                    part.to_string()
                } else if part.contains(" visible=\"false\"") {
                    part.replacen(" visible=\"false\"", both, 1)
                } else {
                    part.replacen(" groupVisible=\"false\"", both, 1)
                };
                format!("{}{part}{}", &pre[..at], &pre[end..])
            }
            None => pre,
        });
    let wrapped = format!(
        "<r xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{pre}</r>"
    );
    let Ok(changes) = xml_tree::parse(&wrapped) else {
        return layout;
    };
    let mut out = layout;
    for item in changes.root_element().children().filter(|c| c.is_element()) {
        let Some(name) = item.attribute("name") else {
            continue;
        };
        let Some(e) = item.descendants().find(|d| d.tag_name().name() == "e") else {
            continue;
        };
        let head = format!("<hlfl:item name=\"{}\" create=\"true\">", esc(name));
        let Some(at) = out.find(&head) else {
            continue;
        };
        let end = out[at..]
            .find("</hlfl:elem></hlfl:item>")
            .map_or(out.len(), |e| at + e);
        let Some(e_at) = out[at..end]
            .match_indices("<hlfl:e")
            .map(|(e, _)| at + e + "<hlfl:e".len())
            .find(|&e| matches!(out.as_bytes().get(e), Some(b' ' | b'>' | b'/')))
        else {
            continue;
        };
        let tag_end = out[e_at..].find(['>', '/']).map_or(out.len(), |t| e_at + t);
        let attrs: String = e
            .attributes()
            .filter(|a| !out[e_at..tag_end].contains(&format!(" {}=\"", a.name())))
            .map(|a| format!(" {}=\"{}\"", a.name(), esc(a.value())))
            .collect();
        let insert = match out[e_at..tag_end].find(" formItem=\"") {
            Some(f) => {
                let v = e_at + f + " formItem=\"".len();
                out[v..].find('"').map_or(tag_end, |q| v + q + 1)
            }
            None => e_at,
        };
        out.insert_str(insert, &attrs);
    }
    out
}

#[cfg_attr(not(test), allow(dead_code))]
fn layout(elements: &str, form: &Form, desc: Option<String>) -> Result<String, String> {
    layout_with_desc(
        elements,
        form,
        desc.as_deref(),
        &super::rights::FormRights::default(),
    )
}

fn standard_attributes_named(elements: &str, desc: &str) -> Option<String> {
    const OPEN: &str = "<lf:propName>";
    const CLOSE: &str = "</lf:propName>";
    const FIELD: &str = "<lf:field ";
    let mut out = String::new();
    let mut done = 0;
    let mut from = 0;
    let mut paths: Option<std::collections::HashMap<String, String>> = None;
    while let Some(at) = elements[from..].find(OPEN).map(|n| from + n + OPEN.len()) {
        let end = at + elements[at..].find(CLOSE)?;
        from = end;
        let Some((head, tail)) = elements[at..end].rsplit_once('.') else {
            continue;
        };
        if !tail
            .strip_prefix('-')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let paths = paths.get_or_insert_with(|| data_paths(desc));
        let name = elements[..at]
            .rfind(FIELD)
            .and_then(|f| elements[f..at].split_once(" name=\""))
            .and_then(|(_, r)| r.split('"').next());
        if let Some(own) = name
            .and_then(|n| paths.get(n))
            .and_then(|p| p.rsplit('.').next())
        {
            out.push_str(&elements[done..at]);
            out.push_str(&format!("{head}.{}", own.to_uppercase()));
            done = end;
        }
    }
    (done > 0).then(|| {
        out.push_str(&elements[done..]);
        out
    })
}

fn data_paths(desc: &str) -> std::collections::HashMap<String, String> {
    let Ok(doc) = xml_tree::parse(desc.trim_start_matches('\u{feff}')) else {
        return Default::default();
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "DataPath")
        .filter_map(|n| {
            let name = n.parent()?.attribute("name")?;
            Some((name.to_string(), n.text()?.trim().to_string()))
        })
        .collect()
}

fn layout_with_desc(
    elements: &str,
    form: &Form,
    desc: Option<&str>,
    rights: &super::rights::FormRights,
) -> Result<String, String> {
    let named = desc.and_then(|d| standard_attributes_named(elements, d));
    let elements = named.as_deref().unwrap_or(elements);
    let doc = xml_tree::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the items of the form: {e}"))?;
    let desc_doc = desc.and_then(|d| xml_tree::parse(d.trim_start_matches('\u{feff}')).ok());
    let desc_index = desc_doc.as_ref().map(DescIndex::new);
    let root = doc.root_element();
    let list_form = root
        .descendants()
        .any(|n| n.has_tag_name((NS_LF, "table")) && is_list_table(n));
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
        command_pictures: Vec::new(),
        desc: desc_index.as_ref(),
        common: form.pictures.clone(),
        tri: Vec::new(),
        platform: super::pform::is_platform_like(form.cfg, form.id),
        storage: storage_form(form.cfg, form.id),
        readonly: rights.readonly_items.clone(),
        user_shown: rights.user_shown_items.clone(),
        v85: super::session::window_interface(form.cfg) == "Версия8_5",
        promoted_create: false,
    };
    let no_conversations = no_conversations(o.desc, list_form)?;
    let bar_place = root.attribute("commandBarLocation").or_else(|| {
        o.platform
            .then_some(desc_doc.as_ref())
            .flatten()
            .and_then(|d| {
                d.root_element()
                    .children()
                    .find(|n| n.tag_name().name() == "CommandBarLocation")
            })
            .and_then(|n| n.text())
    });
    let barless = bar_place == Some("None");
    let own_title = (root.attribute("autoTitle") == Some("false") || o.platform)
        .then(|| lf(root, "title").and_then(|t| t.text()).map(str::to_string))
        .flatten();
    let own_scroll = form_scroll(o.desc, root, is_v85_iface(form.cfg)).filter(|_| !o.platform);
    let barless_scroll = barless
        && root.attribute("scrollMode").is_none()
        && (o.platform
            || o.storage
            || !root.descendants().any(|n| {
                n.has_tag_name((NS_LF, "table"))
                    || matches!(
                        n.attribute("kind"),
                        Some("ChartField" | "SpreadsheetDocumentField")
                    )
            }));
    let closed = if root.attribute("readOnly") == Some("true") {
        " readOnly=\"true\""
    } else {
        ""
    };
    let form_spacing = root
        .attribute("verticalSpacing")
        .map(|s| format!(" verticalSpacing=\"{}\"", esc(s)))
        .unwrap_or_default();
    o.item(
        "",
        None,
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Form\"{}{}{}>{}</hlfl:elem>",
            root.attribute("width")
                .map(|w| format!(" width=\"{}\"", esc(w)))
                .unwrap_or_default()
                + &root
                    .attribute("height")
                    .map(|h| format!(" height=\"{}\"", esc(h)))
                    .unwrap_or_default()
                + &root
                    .attribute("enterKeyBehavior")
                    .map(|e| format!(" enter=\"{}\"", esc(e)))
                    .unwrap_or_default(),
            match own_scroll {
                Some(v) if barless && !v.is_empty() => format!(" verScroll=\"{}\"", esc(v)),
                None if barless_scroll => " verScroll=\"use\"".to_string(),
                _ => String::new(),
            },
            if no_conversations {
                " convRepr=\"DontShow\""
            } else {
                ""
            },
            match (barless, own_title.as_deref()) {
                (true, t) => format!(
                    "<hlfl:e{closed}>{}<hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fg grouping=\"Vertical\"{form_spacing} \
vAlign=\"Auto\"/>",
                    t.map(|t| format!("<hlfl:title>{}</hlfl:title>", esc(t)))
                        .unwrap_or_default()
                ),
                (false, Some(t)) => format!(
                    "<hlfl:e{closed}><hlfl:title>{}</hlfl:title></hlfl:e><hlfl:fg grouping=\"Vertical\"{form_spacing}/>",
                    esc(t)
                ),
                (false, None) if !closed.is_empty() => {
                    format!("<hlfl:e{closed}/><hlfl:fg grouping=\"Vertical\"{form_spacing}/>")
                }
                (false, None) => format!("<hlfl:fg grouping=\"Vertical\"{form_spacing}/>"),
            }
        ),
    );
    navigator(&mut o, root, form)?;
    if barless {
        if !o.storage
            && !o.platform
            && root.children().any(|n| {
                n.has_tag_name((NS_LF, "table"))
                    && !(is_collection_table(n)
                        && n.attribute("commandBarLocation") == Some("None")
                        && n.attribute("searchStringLocation") == Some("None"))
                    && !is_dynamic_list_table(n)
            })
        {
            return Err("the layout of a form without its command bar with a table".to_string());
        }
        if o.platform {
            note_bar_pictures(&mut o, root);
        }
        items(&mut o, root, "", form)?;
        prune_old_compat_search_buttons(&mut o, root, form);
        return finish(o);
    }
    let tables: Vec<Node> = root
        .children()
        .filter(|n| n.has_tag_name((NS_LF, "table")))
        .collect();
    let bottom_bar = bar_place == Some("Bottom");
    let is_report_form = lf(root, "addProps").is_some_and(|p| {
        lf_all(p, "prop").any(|pr| lf(pr, "id").and_then(|i| i.text()) == Some("7"))
    });
    let v85_split_bar = o.v85 && !o.platform && !o.storage && !is_report_form;
    let form_bar = root
        .children()
        .find(|n| n.has_tag_name((NS_LF, "autoCommandBar")));
    let v85_bottom_items = if v85_split_bar {
        if let Some(bar) = form_bar {
            emit_v85_top_bar(&mut o, bar, &tables, form)?
        } else {
            Vec::new()
        }
    } else {
        if let Some(bar) = form_bar.filter(|_| !bottom_bar) {
            let name = bar.attribute("name").unwrap_or_default();
            o.item(
                name,
                Some(""),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormTop\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                    esc(name)
                ),
            );
            let (right, left): (Vec<Node>, Vec<Node>) = bar
                .children()
                .filter(|n| n.is_element())
                .partition(|b| is_right(*b));
            let mut bar_variants: Vec<&str> = form.bar_variants().to_vec();
            if is_report_form && super::generated::is_version_85(form.cfg) {
                bar_variants.insert(0, "v85");
            }
            if tables
                .iter()
                .chain(&grouped_main_table(&o, root, bar))
                .any(|t| {
                    let in_form_bar = if is_list_table(*t) {
                        !table_bar_accepts_additions(*t)
                    } else {
                        t.attribute("commandBarLocation") == Some("None")
                    };
                    in_form_bar && search_nowhere(*t)
                })
            {
                bar_variants.insert(0, "nowhere");
            }
            for b in left {
                if b.has_tag_name((NS_LF, "addition")) {
                    bar_addition(&mut o, b, name, form)?;
                } else {
                    button(&mut o, b, name, Place::Bar, form, false, &bar_variants)?;
                }
            }
            for t in &tables {
                search_in_bar(&mut o, name, *t, form)?;
            }
            if let Some(t) = grouped_main_table(&o, root, bar) {
                search_in_bar(&mut o, name, t, form)?;
            }
            for b in right {
                button(&mut o, b, name, Place::Bar, form, false, &bar_variants)?;
            }
        }
        Vec::new()
    };
    let has_stretch = tables
        .iter()
        .any(|t| is_list_table(*t) || t.attribute("rowsCount").is_some())
        || root
            .children()
            .any(|n| n.attribute("kind") == Some("SpreadsheetDocumentField"));
    let scroll = match own_scroll {
        Some("") => String::new(),
        Some(v) => format!(" verScroll=\"{}\"", esc(v)),
        None if has_stretch || root.attribute("scrollMode").is_some() => String::new(),
        None => " verScroll=\"use\"".to_string(),
    };
    let scroll = format!("<hlfl:elem xsi:type=\"hlfl:Panel\"{scroll}>");
    o.item(
        "$scrl",
        Some(""),
        &format!(
            "{scroll}<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Any\"/>\
<hlfl:fg grouping=\"Vertical\"{form_spacing} vAlign=\"Auto\"/></hlfl:elem>"
        ),
    );
    if o.platform && bottom_bar {
        note_bar_pictures(&mut o, root);
    }
    items(&mut o, root, "$scrl", form)?;
    if v85_split_bar {
        if let Some(bar) = form_bar
            && !v85_bottom_items.is_empty()
        {
            emit_v85_bottom_bar(&mut o, bar, &v85_bottom_items, form)?;
        }
    } else if bottom_bar && let Some(bar) = form_bar {
        let name = bar.attribute("name").unwrap_or_default();
        let align = lf(bar, "autoMenuData")
            .and_then(|d| d.attribute("hAlign"))
            .map(|a| format!(" hAlign=\"{}\"", esc(a)))
            .unwrap_or_default();
        o.item(
            name,
            Some(""),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{align} secCB=\"false\" loc=\"FormBottom\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                esc(name)
            ),
        );
        let (right, left): (Vec<Node>, Vec<Node>) = bar
            .children()
            .filter(|n| n.is_element() && !n.has_tag_name((NS_LF, "autoMenuData")))
            .partition(|b| is_right(*b));
        let variants = if form.report_sysform() {
            form.bar_variants()
        } else {
            &[]
        };
        for b in left.into_iter().chain(right) {
            button(&mut o, b, name, Place::Bar, form, false, variants)?;
        }
    }
    prune_old_compat_search_buttons(&mut o, root, form);
    finish(o)
}

const FIND_BY_CURRENT_VALUE: &str = "714d44cc-63da-4431-b33a-428e398d2a08";
const CANCEL_SEARCH: &str = "44ad3ec9-f3c2-4913-9224-5f9fb6418743";

fn is_value_list_or_tree_table(desc: Option<&DescIndex<'_>>, t: Node) -> bool {
    if is_dynamic_list_table(t) {
        return false;
    }
    let tdp_has = lf(t, "tdp").is_some_and(|d| {
        d.children().any(|c| {
            c.text().is_some_and(|x| {
                x == "v8:ValueListType" || x.ends_with(":FormDataTree") || x == "v8:ValueTree"
            })
        })
    });
    tdp_has
        || desc_attribute_type(desc, t)
            .is_some_and(|ty| ty == "v8:ValueTree" || ty == "v8:ValueListType")
}

fn prune_old_compat_search_buttons(o: &mut Out, root: Node, form: &Form) {
    if super::session::compat_code(form.cfg) >= 80316 {
        return;
    }
    let item_with = |xml: &str, name: &str| xml.contains(&format!(" formItem=\"{}\"", esc(name)));
    let bare: Vec<&str> = root
        .descendants()
        .filter(|t| t.has_tag_name((NS_LF, "table")) && is_value_list_or_tree_table(o.desc, *t))
        .filter_map(|t| {
            let id = t.attribute("id")?;
            let own = lf_all(t, "predefined").flat_map(|p| {
                p.children().filter(|c| {
                    matches!(
                        c.tag_name().name(),
                        "searchStringRepresentationRef"
                            | "viewStatusRepresentationRef"
                            | "viewStatusRepresentation"
                            | "searchControlRef"
                    )
                })
            });
            let free = root.descendants().filter(|a| {
                a.has_tag_name((NS_LF, "addition"))
                    && lf(*a, "source")
                        .and_then(|s| lf(s, "elementId"))
                        .and_then(|e| e.text())
                        == Some(id)
            });
            let placed = own
                .chain(free)
                .filter_map(|a| a.attribute("name"))
                .any(|n| item_with(&o.xml, n));
            (!placed).then_some(id)
        })
        .collect();
    if bare.is_empty() {
        return;
    }
    let pruned: BTreeSet<&str> = root
        .descendants()
        .filter(|b| b.has_tag_name((NS_LF, "button")))
        .filter(|b| {
            lf(*b, "command")
                .and_then(|c| c.text())
                .and_then(|c| c.split_once(':'))
                .is_some_and(|(src, uuid)| {
                    (uuid == FIND_BY_CURRENT_VALUE || uuid == CANCEL_SEARCH) && bare.contains(&src)
                })
        })
        .filter_map(|b| b.attribute("name"))
        .collect();
    if pruned.is_empty() {
        return;
    }
    const HEAD: &str = "<hlfl:item name=\"";
    let starts: Vec<usize> = o.xml.match_indices(HEAD).map(|(i, _)| i).collect();
    let mut kept = String::with_capacity(o.xml.len());
    kept.push_str(&o.xml[..starts.first().copied().unwrap_or(o.xml.len())]);
    let mut kept_items: Vec<(usize, usize)> = Vec::new();
    let mut dropped_items: Vec<(usize, usize)> = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let e = starts.get(k + 1).copied().unwrap_or(o.xml.len());
        let part = &o.xml[s..e];
        let drop = part.contains("xsi:type=\"hlfl:Command\"")
            && attr_of(part, "formItem").is_some_and(|f| pruned.contains(f));
        if drop {
            dropped_items.push((s, e));
        } else {
            kept_items.push((s, e));
        }
    }
    if dropped_items.is_empty() {
        return;
    }
    let xml = std::mem::take(&mut o.xml);
    for &(s, e) in &kept_items {
        kept.push_str(&xml[s..e]);
    }
    let before = std::mem::take(&mut o.pictures);
    for &(s, e) in &kept_items {
        o.note_pictures(&xml[s..e]);
    }
    let still = std::mem::take(&mut o.pictures);
    for &(s, e) in &dropped_items {
        o.note_pictures(&xml[s..e]);
    }
    let gone = std::mem::take(&mut o.pictures);
    o.pictures = before
        .into_iter()
        .filter(|p| still.contains(p) || !gone.contains(p))
        .collect();
    o.xml = kept;
}

fn note_bar_pictures(o: &mut Out, root: Node) {
    let Some(bar) = root
        .children()
        .find(|n| n.has_tag_name((NS_LF, "autoCommandBar")))
    else {
        return;
    };
    for b in bar.children().filter(|n| {
        n.has_tag_name((NS_LF, "button")) && n.attribute("org") != Some("AutoGenerated")
    }) {
        if let Some(elem) = command_of(b).and_then(|u| command_elem(u, Place::Bar, &[])) {
            o.note_pictures(elem);
        }
    }
}

fn finish(o: Out) -> Result<String, String> {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    if !o.pictures.is_empty() {
        out.push_str("<picmnf>");
        let platform_std = |u: &String| {
            u.strip_prefix("std-t:")
                .is_some_and(|n| !o.platform || !o.common.contains_key(n))
                || u.strip_prefix("std:").is_some_and(|_| !o.platform)
                || u.starts_with("std-tx:") && !o.platform
        };
        let others: Vec<String> = o
            .pictures
            .iter()
            .filter(|u| !platform_std(u))
            .cloned()
            .collect();
        let mut tail: Vec<(usize, String)> = o
            .pictures
            .iter()
            .filter(|u| platform_std(u))
            .map(|u| {
                let name = u
                    .strip_prefix("std-t:")
                    .or_else(|| u.strip_prefix("std:"))
                    .or_else(|| {
                        u.strip_prefix("std-tx:")
                            .and_then(|r| r.split_once(':'))
                            .map(|(_, n)| n)
                    })
                    .unwrap_or(u);
                let at = o.xml.find(&format!(":{name}\"/>")).unwrap_or(usize::MAX);
                (at, u.clone())
            })
            .collect();
        tail.sort();
        let head = if others.len() <= 8 { 0 } else { 9 };
        let (first, rest) = others.split_at(head);
        let mut first = first.to_vec();
        if o.platform && !o.command_pictures.is_empty() {
            let mut commands = o.command_pictures.clone();
            commands.sort_by(|a, b| a.0.cmp(&b.0));
            let of_command = |k: &String| commands.iter().any(|(_, c)| c == k);
            let moved: Vec<String> = commands
                .iter()
                .map(|(_, k)| k.clone())
                .filter(|k| first.contains(k))
                .collect();
            first.retain(|k| !of_command(k));
            first.extend(moved);
        }
        for url in rest
            .iter()
            .rev()
            .chain(first.iter())
            .chain(tail.iter().map(|(_, u)| u))
        {
            let pixel_ref = url.strip_prefix("std-tx:").and_then(|rest| {
                let (pixel, name) = rest.split_once(':')?;
                Some((pixel.split_once(',')?, name))
            });
            if let Some(((x, y), name)) = pixel_ref
                && let Some(variants) = o.common.get(&format!("tx:{name}"))
            {
                out.push_str(&format!(
                    "<manifest><pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\" tx=\"{x}\" ty=\"{y}\" ref=\"d4p1:{}\"/>\
<extended>false</extended>{variants}</manifest>",
                    esc(name)
                ));
                continue;
            }
            let plain = pixel_ref.map(|(_, name)| format!("std:{name}"));
            let url = plain.as_ref().unwrap_or(url);
            let named = url
                .strip_prefix("std:")
                .map(|n| (n, ""))
                .or_else(|| url.strip_prefix("std-t:").map(|n| (n, " t=\"false\"")));
            if let Some((name, opaque)) = named
                && let Some(variants) = o.common.get(name)
            {
                out.push_str(&format!(
                    "<manifest><pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\"{opaque} ref=\"d4p1:{}\"/><extended>false</extended>\
{variants}</manifest>",
                    esc(name)
                ));
                continue;
            }
            let own = url
                .strip_prefix("t:")
                .map_or((url.as_str(), ""), |u| (u, " t=\"false\""));
            if own.0.starts_with("e1cib/formpict?") {
                let variants = form_picture(own.0)
                    .ok_or_else(|| format!("the manifest of the picture {url}"))?;
                out.push_str(&format!(
                    "<manifest><pic{} url=\"{}\"/><extended>false</extended>{variants}</manifest>",
                    own.1, own.0
                ));
                continue;
            }
            if let Some(name) = own.0.strip_prefix("std-t:")
                && picture_manifest(own.0).is_none()
            {
                let m = picture_manifest(&format!("std:{name}"))
                    .ok_or_else(|| format!("the manifest of the picture {url}"))?;
                out.push_str(&m.replacen(
                    "<pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\" ref=",
                    "<pic xmlns:d4p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=",
                    1,
                ));
                continue;
            }
            let m = picture_manifest(own.0)
                .ok_or_else(|| format!("the manifest of the picture {url}"))?;
            if own.1.is_empty() {
                out.push_str(m);
            } else {
                out.push_str(&m.replacen("<pic url=", &format!("<pic{} url=", own.1), 1));
            }
        }
        out.push_str("</picmnf>");
    }
    out.push_str("<hippo full=\"true\">");
    out.push_str(&o.xml);
    out.push_str("</hippo>");
    if !o.tri.is_empty() {
        out.push_str("<tri>");
        for (base, relative) in &o.tri {
            out.push_str(&format!(
                "<property base=\"{}\"><relative>{}</relative></property>",
                esc(base),
                esc(relative)
            ));
        }
        out.push_str("</tri>");
    }
    out.push_str("</response>");
    Ok(out)
}

fn is_list_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| t.children().any(|c| c.text() == Some("dl:DynamicList")))
}

fn command_of<'a>(b: Node<'a, '_>) -> Option<&'a str> {
    lf(b, "command")?.text()?.split_once(':').map(|(_, u)| u)
}

fn is_bar_search(c: Node) -> bool {
    c.has_tag_name((NS_LF, "searchStringRepresentationRef"))
        || (c.has_tag_name((NS_LF, "addition"))
            && c.attribute("kind") == Some("SearchStringRepresentation"))
}

fn is_right(b: Node) -> bool {
    b.has_tag_name((NS_LF, "button"))
        && (matches!(b.attribute("plcm"), Some("mainCmdsRight" | "Right"))
            || command_of(b)
                .and_then(|u| command_elem(u, Place::Bar, &["help"]))
                .is_some_and(|e| e.contains(" right=\"true\"")))
}

fn button(
    o: &mut Out,
    b: Node,
    parent: &str,
    place: Place,
    form: &Form,
    in_submenu: bool,
    variants: &[&str],
) -> Result<(), String> {
    let laid = o.xml.len();
    match laid_button(o, b, parent, place, form, in_submenu, variants) {
        Err(what) if place == Place::Menu && !o.platform && b.has_tag_name((NS_LF, "button")) => {
            o.xml.truncate(laid);
            eprintln!(
                "yellowcode: warning: {}: a button of a context menu is left out: {what}",
                form.id
            );
            Ok(())
        }
        r => r,
    }
}

fn laid_button(
    o: &mut Out,
    b: Node,
    parent: &str,
    place: Place,
    form: &Form,
    in_submenu: bool,
    variants: &[&str],
) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) || b.attribute("userVisible") == Some("false") {
        return Ok(());
    }
    match b.tag_name().name() {
        "button" => {
            let based_on = lf(b, "command")
                .is_none()
                .then(|| {
                    based_on_command(form, name)
                        .or_else(|| named_command(form, name))
                        .or_else(|| form_command_by_name(o.desc, name))
                        .or_else(|| described_command(form, o.desc, b, name))
                })
                .flatten();
            let command = based_on
                .as_deref()
                .unwrap_or_else(|| lf(b, "command").and_then(|c| c.text()).unwrap_or_default());
            let is_v85 = is_v85_iface(form.cfg);
            let is_v82 = is_v82_iface(form.cfg);
            let (uuid, elem) = if let Some((src, uuid)) = command.split_once(':') {
                let in_bar = matches!(place, Place::Bar | Place::TableBar) && !in_submenu;
                let in_group = b.parent().and_then(|p| p.attribute("kind")) == Some("ButtonGroup");
                let with_variant: Vec<&str>;
                let variants = if form.report_variant() {
                    with_variant = std::iter::once("variant")
                        .chain(variants.iter().copied())
                        .collect();
                    &with_variant[..]
                } else {
                    variants
                };
                let described = place == Place::Menu && b.attribute("org").is_none();
                let explicit = described
                    .then(|| commands::element(uuid, "menu/explicit"))
                    .flatten();
                let elem = if let Some(elem) = explicit.filter(|_| !is_v82 && !is_v85) {
                    adjust_table_std_cmd_iface(
                        elem.replace("{item}", &esc(name)),
                        b,
                        uuid,
                        place,
                        is_v82,
                        is_v85,
                    )
                } else if let Some(elem) = moxel_command_elem(b, src, uuid, name, is_v82, is_v85) {
                    elem
                } else {
                    let found = command_elem(uuid, place, variants)
                        .or_else(|| {
                            form.report_settings()
                                .then(|| command_elem(uuid, place, &["variant"]))
                                .flatten()
                        })
                        .or(explicit)
                        .or_else(|| {
                            form.filled_user_settings()
                                .then(|| command_elem(uuid, place, &["variant"]))
                                .flatten()
                        });
                    let no_repres = place == Place::Menu
                        && uuid == super::composer_items::FIELD_AS_VALUE
                        && b.ancestors()
                            .find(|n| n.has_tag_name((NS_LF, "table")))
                            .and_then(|t| t.attribute("name"))
                            .is_some_and(|t| form.is_filled_user_settings(t));
                    match found {
                        Some(elem) => {
                            let elem = if in_group {
                                elem.replace("{item}", &esc(name)).replacen(
                                    " right=\"true\"",
                                    "",
                                    1,
                                )
                            } else if no_repres {
                                elem.replace("{item}", &esc(name)).replacen(
                                    " repres=\"Text\"",
                                    "",
                                    1,
                                )
                            } else {
                                elem.replace("{item}", &esc(name))
                            };
                            adjust_table_std_cmd_iface(elem, b, uuid, place, is_v82, is_v85)
                        }
                        None if uuid == FORM_COMMAND => {
                            let elem =
                                form_command(form, o.desc, b, command, name, in_bar, o.platform)?;
                            if o.platform {
                                o.note_command_picture(command, &elem);
                            }
                            elem
                        }
                        None if uuid == FORM_CREATE_BY_PARAM || uuid == TABLE_CREATE_BY_PARAM => {
                            create_by_param(form, b, name)?
                        }
                        None => config_command(form, b, command, name, in_bar)?,
                    }
                };
                (uuid, elem)
            } else if lf(b, "command").is_none() && desc_prop(o.desc, name, "CommandName").is_none()
            {
                let loc = if is_v85 {
                    "InCommandBar"
                } else {
                    "InCommandBarAndInAdditionalSubmenu"
                };
                let title = lf(b, "title").and_then(|t| t.text()).unwrap_or_default();
                let title_xml = if title.is_empty() {
                    String::new()
                } else {
                    format!("<hlfl:title>{}</hlfl:title>", esc(title))
                };
                let elem = format!(
                    "<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"{loc}\">\
<hlfl:e formItem=\"{}\">{title_xml}<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                    esc(name)
                );
                ("", elem)
            } else {
                return Err(format!("the layout of the button {name}"));
            };
            let elem = own_look(&elem, b, name, is_v85)?;
            let elem = match (b.attribute("tooltipRepres"), elem.find("<hlfl:tooltip>")) {
                (Some(r), Some(at)) if !matches!(r, "Auto" | "Balloon") => {
                    match elem[at..].find("</hlfl:tooltip>") {
                        Some(z) => format!(
                            "{}{}",
                            &elem[..at],
                            &elem[at + z + "</hlfl:tooltip>".len()..]
                        ),
                        None => elem,
                    }
                }
                _ => elem,
            };
            let siblings = b.parent().map_or(0, |p| {
                p.children()
                    .filter(|c| c.has_tag_name((NS_LF, "button")))
                    .count()
            });
            let elem = if in_submenu && siblings > 1 {
                shown_in_list(form, b, uuid, elem)
            } else {
                elem
            };
            let elem = if is_v85 {
                elem
            } else {
                match (
                    elem.contains("<hlfl:txtClr") || elem.contains("<hlfl:bkClr"),
                    colors(b),
                ) {
                    (false, c) if !c.is_empty() => match elem.find("<hlfl:e ") {
                        Some(at) => format!("{}{c}{}", &elem[..at], &elem[at..]),
                        None => elem,
                    },
                    _ => elem,
                }
            };
            let elem = hyperlink(form, b, elem);
            let elem = if !is_v85
                && b.attribute("defButton") == Some("true")
                && !elem.contains(" defBtn=")
            {
                elem.replacen(
                    "xsi:type=\"hlfl:Command\"",
                    "xsi:type=\"hlfl:Command\" defBtn=\"true\"",
                    1,
                )
            } else {
                elem
            };
            let e_flags = format!(
                "{}{}",
                if b.attribute("enabled") == Some("false") {
                    " enabled=\"false\""
                } else {
                    ""
                },
                if b.attribute("visible") == Some("false") {
                    " visible=\"false\""
                } else {
                    ""
                }
            );
            let elem = if !e_flags.is_empty() {
                let target = format!("<hlfl:e formItem=\"{}\"", esc(name));
                elem.replacen(&target, &format!("{target}{e_flags}"), 1)
            } else {
                elem
            };
            let elem = if o.v85 {
                let mut e = v85_normalize_cmd_elem(elem, place, in_submenu);
                if o.promoted_create
                    && place == Place::TableBar
                    && matches!(
                        uuid,
                        "0f8d6d98-2f8b-405a-b8b3-0538e9d95da5" | TABLE_CREATE_BY_PARAM
                    )
                {
                    if !e.contains(" visible=\"false\"") {
                        let target = format!("<hlfl:e formItem=\"{}\"", esc(name));
                        e = e.replacen(&target, &format!("{target} visible=\"false\""), 1);
                    }
                    if !e.contains("<hlfl:item>CreateButton</hlfl:item>") {
                        e = e.replacen(
                            "</hlfl:cats>",
                            "<hlfl:item>CreateButton</hlfl:item></hlfl:cats>",
                            1,
                        );
                    }
                }
                e
            } else {
                elem
            };
            o.item(name, Some(parent), &elem);
        }
        "group" => {
            let children: Vec<Node> = b
                .children()
                .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
                .collect();
            match b.attribute("kind") {
                Some("ButtonGroup") => {
                    if children.is_empty() || in_form_table_bar(b) && !shows(b, form) {
                        return Ok(());
                    }
                    let sep = format!(
                        "<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                        esc(name)
                    );
                    let before = o.xml.len();
                    o.item(&format!("{name}#beginSep"), Some(parent), &sep);
                    let opened = o.xml.len();
                    for c in children {
                        button(o, c, parent, place, form, in_submenu, variants)?;
                    }
                    if o.xml.len() == opened {
                        o.xml.truncate(before);
                        return Ok(());
                    }
                    o.item(&format!("{name}#endSep"), Some(parent), &sep);
                }
                Some("Popup") => {
                    let visible_children: Vec<Node> = children
                        .iter()
                        .copied()
                        .filter(|c| c.attribute("name").is_none_or(|n| !form.hidden.contains(n)))
                        .filter(|c| !in_form_table_bar(b) || shows(*c, form))
                        .collect();
                    if visible_children.is_empty() {
                        return Ok(());
                    }
                    if !o.v85
                        && b.attribute("degeneratable") == Some("true")
                        && visible_children.len() == 1
                    {
                        return button(
                            o,
                            visible_children[0],
                            parent,
                            place,
                            form,
                            in_submenu,
                            variants,
                        );
                    }
                    let title = lf(b, "title").and_then(|t| t.text()).unwrap_or_default();
                    let pic = lf(b, "subMenuData")
                        .and_then(|d| lf(d, "pic"))
                        .and_then(|p| p.attribute("url"));
                    let repres = match lf(b, "subMenuData").and_then(|d| d.attribute("repres")) {
                        Some("Text") => "",
                        _ => " repres=\"TextPicture\"",
                    };
                    let degen = if o.v85 && b.attribute("degeneratable") == Some("true") {
                        " degeneratable=\"true\""
                    } else {
                        ""
                    };
                    let elem = match pic {
                        Some(pic) => format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\"{repres}{degen}><hlfl:pic url=\"{}\"/>\
<hlfl:e formItem=\"{n}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(pic),
                            esc(title),
                            n = esc(name)
                        ),
                        None => format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\"{degen}>{}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            lf(b, "tooltip")
                                .and_then(|t| t.text())
                                .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
                                .unwrap_or_default(),
                            esc(name),
                            esc(title)
                        ),
                    };
                    o.item(name, Some(parent), &elem);
                    for c in children {
                        button(o, c, name, place, form, true, variants)?;
                    }
                }
                k => return Err(format!("the layout of the group {name} ({k:?})")),
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn created_field(
    created: &str,
    parent: &str,
    cfg: &Configuration,
    id: &str,
    titles: &[(String, String)],
    table: Option<TableData>,
) -> Option<(String, String)> {
    let text = format!(
        "<response xmlns:lf=\"{NS_LF}\" xmlns=\"{NS_LF}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">\
{created}</response>"
    );
    let doc = xml_tree::parse(&text).ok()?;
    let n = doc.root_element().children().find(|c| c.is_element())?;
    n.attribute("name")?;
    let hidden = BTreeSet::new();
    let pictures = std::collections::BTreeMap::new();
    let form = Form {
        titles,
        hidden: &hidden,
        cfg,
        id,
        pictures: &pictures,
    };
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
        command_pictures: Vec::new(),
        desc: None,
        common: std::collections::BTreeMap::new(),
        tri: Vec::new(),
        platform: super::pform::is_platform_like(form.cfg, form.id),
        storage: storage_form(form.cfg, form.id),
        readonly: Default::default(),
        user_shown: Default::default(),
        v85: super::session::window_interface(form.cfg) == "Версия8_5",
        promoted_create: false,
    };
    match n.attribute("kind") {
        _ if table.is_some() => column(&mut o, n, parent, &form),
        Some("PictureField") => created_image(&mut o, n, parent, &form),
        Some("RadioButtonField") => radio(&mut o, n, parent, &form),
        _ => field(&mut o, n, parent, &form),
    }
    .ok()?;
    let laid = match table {
        Some(t) => created_column_look(&o.xml, n, t),
        None => created_look(&o.xml, n),
    };
    let laid = laid.replace("d5p1", "d6p1");
    Some(split_later(&hidden_state(&laid, n)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableData {
    Values,
    List,
}

impl TableData {
    pub(crate) fn of(n: Node) -> Option<TableData> {
        if n.tag_name().name() != "table" && n.attribute("kind") != Some("ColumnGroup") {
            return None;
        }
        let list = n
            .ancestors()
            .find(|a| a.tag_name().name() == "table")
            .is_some_and(is_dynamic_list_table);
        Some(if list {
            TableData::List
        } else {
            TableData::Values
        })
    }
}

fn set_look(item: &mut String, attr: &str, v: &str, before: &[&str]) {
    let Some(at) = item.find("<hlfl:elem ") else {
        return;
    };
    let end = item[at..].find('>').map_or(item.len(), |e| at + e);
    let mut tag = item[at..end].to_string();
    let text = format!(" {attr}=\"{v}\"");
    match attr_of(&tag, attr).map(str::to_string) {
        Some(old) => tag = tag.replacen(&format!(" {attr}=\"{old}\""), &text, 1),
        None => {
            let place = before
                .iter()
                .filter_map(|b| tag.find(&format!(" {b}=\"")))
                .min()
                .unwrap_or(tag.len());
            tag.insert_str(place, &text);
        }
    }
    item.replace_range(at..end, &tag);
}

fn put_look(item: &mut String, part: &str) {
    if part.is_empty() {
        return;
    }
    let tag = part.split([' ', '>', '/']).next().unwrap_or("").to_string();
    if let Some(at) = [' ', '>', '/']
        .iter()
        .find_map(|c| item.find(&format!("{tag}{c}")))
    {
        let open_end = item[at..].find('>').map_or(item.len(), |e| at + e + 1);
        let end = if item[..open_end].ends_with("/>") {
            open_end
        } else {
            let close = tag.replacen('<', "</", 1) + ">";
            item[at..]
                .find(&close)
                .map_or(open_end, |e| at + e + close.len())
        };
        item.replace_range(at..end, "");
    }
    if let Some(at) = item.find("<hlfl:e formItem=") {
        item.insert_str(at, part);
    }
}

fn put_state(item: &mut String, state: &str) {
    if let Some(at) = item.find("<hlfl:e formItem=") {
        let end = item[at..].find('>').map_or(item.len(), |e| at + e);
        let mut tag = item[at..end].to_string();
        for a in ["readOnly", "skip", "def"] {
            tag = tag.replacen(&format!(" {a}=\"true\""), "", 1);
        }
        tag.push_str(state);
        item.replace_range(at..end, &tag);
    }
}

fn created_column_look(laid: &str, n: Node, table: TableData) -> String {
    const SIZE: [&str; 6] = [
        "stretch",
        "width",
        "buttonsCount",
        "height",
        "displayImportance",
        "autoWidthInTable",
    ];
    let kind = n.attribute("kind").unwrap_or_default();
    let data = ["textData", "inputData", "checkData", "imageData"]
        .iter()
        .find_map(|d| lf(n, d));
    let of = |a: &str| data.and_then(|d| d.attribute(a));
    let set_of = |v: Option<&str>, no: &str| v.filter(|v| *v != no).map(str::to_string);
    let (label, input) = (kind == "LabelField", kind == "InputField");
    let mut out = String::with_capacity(laid.len());
    for item in laid_out_items(laid) {
        let mut item = item.to_string();
        if !item.contains("xsi:type=\"hlfl:TableColumn\"") {
            out.push_str(&item);
            continue;
        }
        for a in ["showInFooter", "showInHeader"] {
            if n.attribute(a) == Some("false") {
                item = item.replacen(&format!(" {a}=\"false\""), "", 1);
                let first: String = item
                    .find("<hlfl:elem ")
                    .and_then(|at| {
                        let tag = &item[at..];
                        attr_names(&tag[..tag.find('>')?])
                            .into_iter()
                            .find(|x| *x != "xsi:type" && *x != "mode")
                            .map(str::to_string)
                    })
                    .unwrap_or_default();
                set_look(&mut item, a, "false", &[&first]);
            }
        }
        if item.contains(" listChoiceMode=\"true\"") {
            item = item.replacen(" listChoiceMode=\"true\"", "", 1);
            set_look(
                &mut item,
                "listChoiceMode",
                "true",
                &["quickChoice", "stretch", "width"],
            );
        }
        for (v, a) in [
            (set_of(n.attribute("hAlign"), "Auto"), "columnHAlign"),
            (set_of(n.attribute("headerHAlign"), "Left"), "headerHAlign"),
            (set_of(n.attribute("footerHAlign"), "Auto"), "footerHAlign"),
            (set_of(n.attribute("columnEditMode"), "Enter"), "editMode"),
            (
                set_of(n.attribute("autoCellHeight"), "false"),
                "autoCellHeight",
            ),
            (set_of(of("extEdit").filter(|_| input), "auto"), "extended"),
            (
                set_of(
                    of("threeState").filter(|_| kind == "CheckBoxField"),
                    "false",
                ),
                "threeState",
            ),
        ] {
            if let Some(v) = v {
                set_look(&mut item, a, &esc(&v), &SIZE);
            }
        }
        if input {
            if table == TableData::Values {
                set_look(&mut item, "choice", of("choice").unwrap_or("Items"), &SIZE);
            }
            if let Some(v) = set_of(of("choiceBtnRepresentation"), "Auto") {
                set_look(&mut item, "choiceBtnRepresentation", &v, &SIZE);
            }
        }
        if let Some(v) = set_of(n.attribute("displayImportance"), "Auto") {
            set_look(&mut item, "displayImportance", &v, &["autoWidthInTable"]);
        }
        let height = of("rowsCount")
            .filter(|_| label || input)
            .or_else(|| {
                (n.attribute("autoCellHeight") == Some("true") && (label || input)).then_some("3")
            })
            .or_else(|| (input && of("mlt") == Some("true")).then_some("2"));
        if let Some(v) = height {
            set_look(
                &mut item,
                "height",
                v,
                &["displayImportance", "autoWidthInTable"],
            );
        }
        if (label || input) && of("horStretch") == Some("false") {
            item = item.replacen(" stretch=\"Hor\"", "", 1);
        }
        if kind == "CheckBoxField" && of("checkBoxType") == Some("Switcher") {
            set_look(&mut item, "checkBoxKind", "Switcher", &["autoWidthInTable"]);
        }
        let balloon = matches!(
            n.attribute("tooltipRepres"),
            None | Some("Auto" | "Balloon")
        );
        if balloon {
            put_look(&mut item, &as_layout(Some(n), "tooltip", "tooltip"));
        }
        if let Some(t) = n.attribute("footerText") {
            put_look(
                &mut item,
                &format!("<hlfl:footerText>{}</hlfl:footerText>", esc(t)),
            );
        }
        put_look(&mut item, &as_layout(data, "picValues", "picVal"));
        if label || input {
            put_look(&mut item, &as_layout(data, "fnt", "fnt"));
            put_look(&mut item, &as_layout(data, "txtClr", "txtClr"));
        }
        if kind != "PictureField" {
            put_look(&mut item, &as_layout(data, "bkClr", "bkClr"));
        }
        for (from, to) in [
            ("titleFnt", "hdrFnt"),
            ("ftrFnt", "ftrFnt"),
            ("headerPic", "headerPic"),
            ("footerPic", "footerPic"),
            ("titleTxtClr", "hdrTxtClr"),
            ("titleBkClr", "hdrBkClr"),
            ("ftrTxtClr", "ftrTxtClr"),
            ("ftrBkClr", "ftrBkClr"),
            ("stcut", "stcut"),
        ] {
            put_look(&mut item, &as_layout(Some(n), from, to));
        }
        if input {
            put_look(&mut item, &as_layout(data, "minVal", "minValue"));
            put_look(&mut item, &as_layout(data, "maxVal", "maxValue"));
            if of("choiceBtn") == Some("true") {
                put_look(&mut item, &as_layout(data, "choiceBtnPic", "choiceBtnPic"));
            }
        }
        let mut state = String::new();
        if table == TableData::List || n.attribute("readOnly") == Some("true") {
            state.push_str(" readOnly=\"true\"");
        }
        if n.attribute("skipOnInput") == Some("true") {
            state.push_str(" skip=\"true\"");
        }
        if n.attribute("defItem") == Some("true") && kind != "PictureField" {
            state.push_str(" def=\"true\"");
        }
        put_state(&mut item, &state);
        out.push_str(&item);
    }
    out
}

fn attr_names(tag: &str) -> Vec<&str> {
    tag.split('"')
        .step_by(2)
        .filter_map(|p| p.trim_end_matches('=').rsplit(' ').next())
        .filter(|n| !n.is_empty() && !n.starts_with('<'))
        .collect()
}

fn as_layout(of: Option<Node>, from: &str, to: &str) -> String {
    let Some(c) = of.and_then(|n| lf(n, from)) else {
        return String::new();
    };
    c.document().input_text()[c.range()]
        .replacen(&format!("<lf:{from}"), &format!("<hlfl:{to}"), 1)
        .replacen(&format!("</lf:{from}>"), &format!("</hlfl:{to}>"), 1)
}

fn grid_place(n: Node) -> String {
    [("groupHAlign", "gridHAlign"), ("groupVAlign", "gridVAlign")]
        .iter()
        .filter_map(|(from, to)| {
            let v = n.attribute(*from).filter(|v| *v != "Auto")?;
            Some(format!(" {to}=\"{}\"", esc(v)))
        })
        .collect()
}

fn created_image(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "imageData");
    let of = |a: &str| data.and_then(|d| d.attribute(a));
    let stretch = match (
        of("horStretch") != Some("false"),
        of("verStretch") != Some("false"),
    ) {
        (true, true) => " stretch=\"Any\"",
        (true, false) => " stretch=\"Hor\"",
        (false, true) => " stretch=\"Ver\"",
        (false, false) => "",
    };
    let rich = if stretch.is_empty() {
        String::new()
    } else {
        format!("<hlfl:fe{stretch}/>")
    };
    let title = column_title(form, o.desc, n, name).unwrap_or_default();
    titled(o, n, parent, &title, &rich, ("", false));
    let mut attrs = String::new();
    for (from, to) in [
        ("hyper", "hyper"),
        ("pictureSize", "pictureSize"),
        ("zoomable", "zoom"),
        ("imageScale", "imageScale"),
        ("startDrag", "startDrag"),
        ("drag", "drag"),
        ("fileDragMode", "fileDragMode"),
    ] {
        if let Some(v) = of(from) {
            attrs.push_str(&format!(" {to}=\"{}\"", esc(v)));
        }
    }
    let text = of("picText")
        .map(|t| format!("<hlfl:picTxt>{}</hlfl:picTxt>", esc(t)))
        .unwrap_or_default();
    let border = match as_layout(data, "brd", "brd") {
        b if b.is_empty() => "<hlfl:brd width=\"1\"><v8ui:style xsi:type=\"v8ui:ControlBorderType\">Single</v8ui:style></hlfl:brd>".to_string(),
        b => b,
    };
    let size = |width: &str, min: &str, auto: &str, max: &str| {
        let own = of(width)
            .map(|v| format!(" {width}=\"{}\"", esc(v)))
            .unwrap_or_default();
        let greatest = of(max)
            .filter(|_| of(auto) == Some("false"))
            .map(|v| format!(" {max}=\"{}\"", esc(v)))
            .unwrap_or_default();
        format!("{own} {min}=\"1\"{greatest}")
    };
    let skip = if of("hyper") == Some("true") && n.attribute("skipOnInput") != Some("false") {
        " skip=\"true\""
    } else {
        ""
    };
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\"{attrs}>{}{}{}{}{text}{}{border}{}{}<hlfl:e formItem=\"{}\"{skip}>\
<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe{}{}{stretch}{}/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            as_layout(Some(n), "tooltip", "tooltip"),
            as_layout(Some(n), "stcut", "shortCut"),
            as_layout(data, "txtClr", "txtClr"),
            as_layout(data, "brdClr", "brdClr"),
            as_layout(data, "picValues", "picVal"),
            as_layout(data, "fnt", "fnt"),
            as_layout(data, "picClr", "picClr"),
            esc(name),
            size("width", "minWidth", "autoMaxWidth", "maxWidth"),
            size("height", "minHeight", "autoMaxHeight", "maxHeight"),
            grid_place(n),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn created_look(laid: &str, n: Node) -> String {
    let data = ["textData", "inputData", "checkData"]
        .iter()
        .find_map(|d| lf(n, d));
    let of = |a: &str| data.and_then(|d| d.attribute(a));
    let number = lf(n, "tdp").is_some_and(|t| {
        t.children()
            .any(|c| c.is_element() && c.text() == Some("xs:decimal"))
    });
    let mut out = String::with_capacity(laid.len());
    for item in laid_out_items(laid) {
        let mut item = item.to_string();
        let Some(ty) = item
            .find("<hlfl:elem ")
            .and_then(|at| attr_of(&item[at..], "xsi:type"))
            .map(str::to_string)
        else {
            out.push_str(&item);
            continue;
        };
        let add = |item: &mut String, part: &str| {
            let tag = part.split([' ', '>', '/']).next().unwrap_or("");
            if !part.is_empty()
                && !item.contains(&format!("{tag} "))
                && !item.contains(&format!("{tag}>"))
                && let Some(at) = item.find("<hlfl:e formItem=")
            {
                item.insert_str(at, part);
            }
        };
        let set = |item: &mut String, attr: &str, v: &str| {
            if let Some(at) = item.find("<hlfl:elem ") {
                let end = item[at..].find('>').map_or(item.len(), |e| at + e);
                let old = attr_of(&item[at..end], attr).map(str::to_string);
                match old {
                    Some(o) => {
                        let tag = item[at..end].replacen(
                            &format!(" {attr}=\"{o}\""),
                            &format!(" {attr}=\"{v}\""),
                            1,
                        );
                        item.replace_range(at..end, &tag);
                    }
                    None => item.insert_str(end, &format!(" {attr}=\"{v}\"")),
                }
            }
        };
        if ty == "hlfl:RichElement" {
            if number && lf(n, "inputData").is_some() && of("horStretch") != Some("true") {
                item = item.replace("<hlfl:fe stretch=\"Any\"/>", "");
            }
            out.push_str(&item);
            continue;
        }
        if item.contains("#title\" create=") {
            add(&mut item, &as_layout(Some(n), "titleFnt", "fnt"));
            add(&mut item, &as_layout(Some(n), "titleTxtClr", "txtClr"));
            if matches!(
                n.attribute("tooltipRepres"),
                None | Some("Auto" | "Balloon")
            ) {
                add(&mut item, &as_layout(Some(n), "tooltip", "tooltip"));
            }
            if let Some(v) = n.attribute("titleRowsCount") {
                set_look(&mut item, "minTitleRowsCount", v, &[]);
            }
            out.push_str(&item);
            continue;
        }
        if !matches!(ty.as_str(), "hlfl:Label" | "hlfl:TextBox" | "hlfl:CheckBox") {
            out.push_str(&item);
            continue;
        }
        let v_align = n.attribute("vAlign").filter(|v| *v != "Auto");
        match ty.as_str() {
            "hlfl:Label" => {
                match v_align {
                    Some("Center") => item = item.replacen(" vAlign=\"Auto\"", "", 1),
                    Some(v) => set(&mut item, "vAlign", v),
                    None => {}
                }
                add(&mut item, &as_layout(Some(n), "stcut", "shortCut"));
            }
            "hlfl:TextBox" => {
                add(&mut item, &as_layout(data, "fnt", "fnt"));
                add(&mut item, &as_layout(Some(n), "stcut", "stcut"));
                add(&mut item, &as_layout(data, "maxVal", "maxValue"));
                put_look(&mut item, &as_layout(data, "choiceBtnPic", "choiceBtnPic"));
                if of("mlt") != Some("true") {
                    item = item.replacen(" multiLine=\"true\"", "", 1);
                }
                if number && of("horStretch") != Some("true") {
                    item = item.replacen(" stretch=\"Any\"", "", 1);
                }
                if let Some(v) = of("choiceBtnRepresentation").filter(|v| *v != "Auto") {
                    set(&mut item, "choiceBtnRepresentation", v);
                }
            }
            _ => {
                if let Some(v) = v_align {
                    set(&mut item, "vAlign", v);
                }
                if of("threeState") == Some("true") {
                    set(&mut item, "threeState", "true");
                }
                add(&mut item, &as_layout(data, "brdClr", "brdClr"));
                add(&mut item, &as_layout(Some(n), "stcut", "stcut"));
                if of("checkBoxType") == Some("Switcher") {
                    item = item.replacen("hlfl:CheckBox", "hlfl:Switcher", 1);
                }
            }
        }
        let link = of("hyper") == Some("true");
        let mut state = String::new();
        if ty != "hlfl:Label" && n.attribute("readOnly") == Some("true") {
            state.push_str(" readOnly=\"true\"");
        }
        let skip = match n.attribute("skipOnInput") {
            Some("true") => ty != "hlfl:Label" || link,
            Some("false") => false,
            _ => ty == "hlfl:Label" && link,
        };
        if skip {
            state.push_str(" skip=\"true\"");
        }
        if n.attribute("defItem") == Some("true") && (ty != "hlfl:Label" || link) {
            state.push_str(" def=\"true\"");
        }
        if let Some(at) = item.find("<hlfl:e formItem=") {
            let end = item[at..].find('>').map_or(item.len(), |e| at + e);
            let mut tag = item[at..end].to_string();
            for a in ["readOnly", "skip", "def"] {
                tag = tag.replacen(&format!(" {a}=\"true\""), "", 1);
            }
            tag.push_str(&state);
            item.replace_range(at..end, &tag);
        }
        let place = grid_place(n);
        if !place.is_empty() && !item.contains(" gridHAlign=") && !item.contains(" gridVAlign=") {
            if let Some(at) = item.find("<hlfl:fe ") {
                if let Some(end) = item[at..].find("/>").map(|e| at + e) {
                    item.insert_str(end, &place);
                }
            } else if let Some(at) = item.find("</hlfl:e>") {
                item.insert_str(at + "</hlfl:e>".len(), &format!("<hlfl:fe{place}/>"));
            }
        }
        out.push_str(&item);
    }
    out
}

pub(crate) fn laid_out_items(laid: &str) -> impl Iterator<Item = &str> {
    let mut rest = laid;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = ["</hlfl:elem></hlfl:item>", "/></hlfl:item>"]
            .iter()
            .filter_map(|e| rest.find(e).map(|at| at + e.len()))
            .min()
            .unwrap_or(rest.len());
        let (item, tail) = rest.split_at(end);
        rest = tail;
        Some(item)
    })
}

fn hidden_state(laid: &str, n: Node) -> String {
    let mut out = String::with_capacity(laid.len());
    for item in laid_out_items(laid) {
        let mut item = item.to_string();
        let outer = item.contains("xsi:type=\"hlfl:RichElement\"")
            || item.contains("xsi:type=\"hlfl:TableColumn\"");
        if !item.contains("xsi:type=\"hlfl:ContextMenu\"")
            && let Some(at) = item.find("<hlfl:e formItem=\"")
            && let Some(end) = item[at..].find(['>', '/']).map(|e| at + e)
            && let Some(close) = item[at + 18..].find('"').map(|e| at + 18 + e + 1)
        {
            let tag = item[at..end].to_string();
            let mut state = String::new();
            for (own, group) in [("visible", "groupVisible"), ("enabled", "groupEnabled")] {
                if n.attribute(own) == Some("false") && !tag.contains(&format!(" {own}=")) {
                    state.push_str(&format!(" {own}=\"false\""));
                    if !outer && !tag.contains(&format!(" {group}=")) {
                        state.push_str(&format!(" {group}=\"false\""));
                    }
                }
            }
            item.insert_str(close, &state);
        }
        out.push_str(&item);
    }
    out
}

fn later_parts(ty: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match ty {
        "hlfl:Label" => (
            &["format", "markNegatives"],
            &["tooltip", "shortCut", "txtClr", "brdClr"],
        ),
        "hlfl:CheckBox" | "hlfl:Switcher" => (&["threeState"], &["tooltip", "brdClr", "stcut"]),
        "hlfl:Tumbler" => (&[], &["tooltip", "txtClr", "bkClr", "brdClr", "stcut"]),
        "hlfl:Image" => (
            &[
                "hyper",
                "zoom",
                "imageScale",
                "startDrag",
                "drag",
                "fileDragMode",
            ],
            &["tooltip", "shortCut", "txtClr", "brdClr"],
        ),
        "hlfl:TextBox" => (
            &[
                "wrap",
                "extended",
                "markNegatives",
                "timeChoiceMode",
                "choiceListHeight",
                "choiceListMinWidth",
                "autoChoice",
                "choiceMode",
                "autoMark",
                "inputByStringChoiceDataGetMode",
                "finalInputByStringChoiceDataGetMode",
                "choice",
                "textEdit",
                "searchOnInput",
                "inputHint",
                "choiceHistory",
                "dropListTooltip",
                "choiceButtonTitle",
            ],
            &[
                "tooltip",
                "choiceBtnPic",
                "minValue",
                "maxValue",
                "choiceForm",
                "txtClr",
                "bkClr",
                "brdClr",
                "stcut",
            ],
        ),
        "hlfl:TableColumn" => (
            &[
                "columnHAlign",
                "headerHAlign",
                "footerHAlign",
                "editMode",
                "autoCellHeight",
                "markNegatives",
                "wrap",
                "extended",
                "textEdit",
                "choiceListHeight",
                "choiceListMinWidth",
                "autoChoice",
                "autoChoiceMode",
                "autoMark",
                "inputByStringChoiceDataGetMode",
                "finalInputByStringChoiceDataGetMode",
                "choice",
                "threeState",
                "searchOnInput",
                "inputHint",
                "choiceHistory",
                "dropListTooltip",
            ],
            &[
                "tooltip",
                "minValue",
                "maxValue",
                "choiceBtnPic",
                "choiceForm",
                "headerPic",
                "footerPic",
                "txtClr",
                "bkClr",
                "hdrTxtClr",
                "hdrBkClr",
                "ftrTxtClr",
                "ftrBkClr",
                "stcut",
            ],
        ),
        _ => (&[], &[]),
    }
}

fn split_later(laid: &str) -> (String, String) {
    let (mut pre, mut post) = (String::with_capacity(laid.len()), String::new());
    for item in laid_out_items(laid) {
        let Some((name, elem)) = item
            .split_once("<hlfl:item name=\"")
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(name, _)| name)
            .zip(item.find("<hlfl:elem "))
        else {
            pre.push_str(item);
            continue;
        };
        let head_end = item[elem..].find('>').map_or(item.len(), |e| elem + e);
        let mut head = item[elem..head_end].to_string();
        let ty = attr_of(&head, "xsi:type").unwrap_or_default().to_string();
        let (attrs, elements) = later_parts(&ty);
        let mut later_attrs = String::new();
        for a in attrs {
            if let Some(v) = attr_of(&head, a).map(str::to_string) {
                let text = format!(" {a}=\"{v}\"");
                head = head.replacen(&text, "", 1);
                later_attrs.push_str(&text);
            }
        }
        let mut body = item[head_end..].to_string();
        let mut later = String::new();
        for tag in elements {
            let Some(at) = [' ', '>', '/']
                .iter()
                .find_map(|c| body.find(&format!("<hlfl:{tag}{c}")))
            else {
                continue;
            };
            let open_end = body[at..].find('>').map_or(body.len(), |e| at + e + 1);
            let end = if body[..open_end].ends_with("/>") {
                open_end
            } else {
                let close = format!("</hlfl:{tag}>");
                match body[at..].find(&close) {
                    Some(e) => at + e + close.len(),
                    None => continue,
                }
            };
            later.push_str(&body[at..end]);
            body.replace_range(at..end, "");
        }
        if (!attrs.is_empty() || !elements.is_empty())
            && let Some(at) = body.find("<hlfl:e formItem=\"")
        {
            let end = body[at..].find('>').map_or(body.len(), |e| at + e);
            let mut tag = body[at..end].to_string();
            let mut state = String::new();
            for a in ["readOnly", "skip", "def"] {
                let text = format!(" {a}=\"true\"");
                if tag.contains(&text) {
                    tag = tag.replacen(&text, "", 1);
                    state.push_str(&text);
                }
            }
            if !state.is_empty() {
                body.replace_range(at..end, &tag);
                later.push_str(&format!("<hlfl:e{state}/>"));
            }
        }
        pre.push_str(&item[..elem]);
        pre.push_str(&head);
        pre.push_str(&body);
        if later_attrs.is_empty() && later.is_empty() {
            continue;
        }
        post.push_str(&format!(
            "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"{ty}\"{later_attrs}"
        ));
        if later.is_empty() {
            post.push_str("/></hlfl:item>");
        } else {
            post.push_str(&format!(">{later}</hlfl:elem></hlfl:item>"));
        }
    }
    (pre, post)
}

pub(crate) fn created_items(
    created: &str,
    parent: &str,
    cfg: &Configuration,
    id: &str,
    titles: &[(String, String)],
    hidden: &BTreeSet<String>,
) -> Result<String, String> {
    let text = format!(
        "<response xmlns:lf=\"{NS_LF}\" xmlns=\"{NS_LF}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">\
<lf:form>{created}</lf:form></response>"
    );
    let doc = xml_tree::parse(&text).map_err(|e| format!("the items the code added: {e}"))?;
    let root = doc
        .root_element()
        .children()
        .find(|c| c.is_element())
        .ok_or("the items the code added: none")?;
    let pictures = std::collections::BTreeMap::new();
    let form = Form {
        titles,
        hidden,
        cfg,
        id,
        pictures: &pictures,
    };
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
        command_pictures: Vec::new(),
        desc: None,
        common: std::collections::BTreeMap::new(),
        tri: Vec::new(),
        platform: super::pform::is_platform_like(form.cfg, form.id),
        storage: storage_form(form.cfg, form.id),
        readonly: Default::default(),
        user_shown: Default::default(),
        v85: super::session::window_interface(form.cfg) == "Версия8_5",
        promoted_create: false,
    };
    items(&mut o, root, parent, &form)?;
    let mut out = String::with_capacity(o.xml.len());
    for item in laid_out_items(&o.xml) {
        let of = item
            .split_once("<hlfl:item name=\"")
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(name, _)| name.split('#').next().unwrap_or(name));
        let field = of.and_then(|name| {
            root.descendants().find(|f| {
                f.tag_name().name() == "field"
                    && f.attribute("name").map(esc).as_deref() == Some(name)
            })
        });
        match field {
            Some(f) => out.push_str(&hidden_state(item, f)),
            None => out.push_str(item),
        }
    }
    Ok(out)
}

pub(crate) type LaidItem = (String, Option<String>, String);

fn placeless(text: &str) -> String {
    let head = text.find('>').unwrap_or(text.len());
    match text[..head].find(" index=\"") {
        Some(at) => {
            let from = at + " index=\"".len();
            let end = text[from..].find('"').map_or(head, |e| from + e + 1);
            format!("{}{}", &text[..at], &text[end..])
        }
        None => text.to_string(),
    }
}

pub(crate) fn laid_items(part: &str) -> Result<Vec<(String, Option<String>, String)>, String> {
    let wrapped = format!(
        "<p xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{part}</p>"
    );
    let doc = xml_tree::parse(&wrapped).map_err(|e| format!("the layout: {e}"))?;
    let mut out = Vec::new();
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        let name = n
            .attribute("name")
            .ok_or("an item of the layout without a name")?
            .to_string();
        let parent = n
            .children()
            .find(|c| c.tag_name().name() == "parent")
            .and_then(|c| c.text())
            .map(str::to_string);
        out.push((name, parent, wrapped[n.range()].to_string()));
    }
    Ok(out)
}

pub(crate) fn added_items_layout_diff(
    old: &(String, String),
    new: &(String, String),
    made: &[String],
    gone: &[String],
) -> Result<(String, String), String> {
    let (old_pre, new_pre) = (laid_items(&old.0)?, laid_items(&new.0)?);
    for (items, names) in [(&new_pre, made), (&old_pre, gone)] {
        if let Some(name) = names
            .iter()
            .find(|name| !items.iter().any(|(n, _, _)| n == *name))
        {
            return Err(format!("the item {name} is not laid out"));
        }
    }
    let mut kept_pre = new.0.clone();
    for (name, _, text) in &new_pre {
        if let Some((_, _, was)) = old_pre.iter().find(|(n, _, _)| n == name)
            && was != text
            && placeless(was) == placeless(text)
        {
            kept_pre = kept_pre.replacen(text.as_str(), was, 1);
        }
    }
    let new = &(kept_pre, new.1.clone());
    let new_pre = laid_items(&new.0)?;
    let (old_post, new_post) = (laid_items(&old.1)?, laid_items(&new.1)?);
    for (before, after) in [(&old_pre, &new_pre), (&old_post, &new_post)] {
        for (name, _, text) in after.iter() {
            if let Some((_, _, was)) = before.iter().find(|(n, _, t)| n == name && t != text) {
                return Err(format!(
                    "the item {name} is laid out otherwise: {was} is now {text}"
                ));
            }
        }
    }
    user_settings_layout_diff(old, new)
}

pub(crate) fn layout_items(layout: &str) -> Result<Vec<LaidItem>, String> {
    let doc = xml_tree::parse(layout).map_err(|e| format!("the layout: {e}"))?;
    let named = |n: Node, tag: &str| n.is_element() && n.tag_name().name() == tag;
    Ok(doc
        .descendants()
        .filter(|n| named(*n, "item"))
        .filter_map(|n| {
            let parent = n.children().find(|c| named(*c, "parent"))?.text()?;
            Some((
                n.attribute("name")?.to_string(),
                Some(parent.to_string()),
                String::new(),
            ))
        })
        .collect())
}

fn told_places<'n>(now: &'n [String], then: &'n [String]) -> Vec<(&'n str, usize)> {
    let mut at: Vec<&str> = now
        .iter()
        .filter(|n| then.contains(n))
        .chain(then.iter().filter(|n| !now.contains(n)))
        .map(String::as_str)
        .collect();
    let mut out = Vec::new();
    for (i, node) in then.iter().enumerate() {
        if at[i] != node
            && let Some(k) = at.iter().position(|n| n == node)
        {
            let node = at.remove(k);
            at.insert(i, node);
            out.push((node, i));
        }
    }
    out
}

pub(crate) type LaidChildren = std::collections::BTreeMap<String, Vec<String>>;

pub(crate) fn reordered_nodes(
    before: &LaidChildren,
    after: &LaidChildren,
    known: &dyn Fn(&str) -> bool,
    new: &[LaidItem],
) -> String {
    let mut pre = String::new();
    let is_new = |n: &str| !known(n) && after.values().any(|c| c.iter().any(|x| x == n));
    let parents = new.iter().filter_map(|(_, p, _)| p.as_deref());
    let mut done: Vec<&str> = Vec::new();
    for parent in parents.chain(after.keys().map(String::as_str)) {
        if !done.contains(&parent) && !is_new(parent) {
            done.push(parent);
            write_children(parent, before, after, known, new, &mut pre);
        }
    }
    pre
}

fn write_children(
    parent: &str,
    before: &LaidChildren,
    after: &LaidChildren,
    known: &dyn Fn(&str) -> bool,
    new: &[LaidItem],
    pre: &mut String,
) {
    let none = Vec::new();
    let then = after.get(parent).unwrap_or(&none);
    let told = told_places(before.get(parent).unwrap_or(&none), then);
    for name in then {
        let index = told.iter().find(|(n, _)| n == name).map(|(_, i)| *i);
        let node = new
            .iter()
            .position(|(n, _, _)| n == name)
            .filter(|_| !known(name));
        match (node, index) {
            (Some(k), index) => {
                let text = placeless(&new[k].2);
                pre.push_str(&match index {
                    Some(i) => text.replacen(
                        " create=\"true\"",
                        &format!(" create=\"true\" index=\"{i}\""),
                        1,
                    ),
                    None => text,
                });
                for (_, _, text) in new[k + 1..].iter().take_while(|(_, p, _)| p.is_none()) {
                    pre.push_str(text);
                }
                write_children(name, before, after, known, new, pre);
            }
            (None, Some(i)) => pre.push_str(&format!(
                "<hlfl:item name=\"{}\" index=\"{i}\"/>",
                esc(name)
            )),
            (None, None) => {}
        }
    }
}

pub(crate) fn variant_user_settings_layout(
    old: &(String, String),
    new: &(String, String),
) -> Result<String, String> {
    let (pre, post) = user_settings_layout_diff(old, new)?;
    if pre.is_empty() && post.is_empty() {
        return Ok(String::new());
    }
    let post = if post.is_empty() {
        String::new()
    } else {
        format!("<post>{post}</post>")
    };
    Ok(format!("<hippo><key/><pre>{pre}</pre>{post}</hippo>"))
}

pub(crate) fn user_settings_layout_diff(
    old: &(String, String),
    new: &(String, String),
) -> Result<(String, String), String> {
    let (old_pre, new_pre) = (laid_items(&old.0)?, laid_items(&new.0)?);
    let (old_post, new_post) = (laid_items(&old.1)?, laid_items(&new.1)?);
    let find = |items: &[(String, Option<String>, String)], name: &str| {
        items.iter().position(|(n, _, _)| n == name)
    };
    let post_of = |items: &[(String, Option<String>, String)], name: &str| {
        items
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, _, t)| t.clone())
    };
    let mut changed: Vec<&str> = Vec::new();
    for (name, parent, text) in &new_pre {
        if let Some(k) = find(&old_pre, name) {
            let (_, old_parent, old_text) = &old_pre[k];
            if old_text == text && post_of(&old_post, name) == post_of(&new_post, name) {
                continue;
            }
            if old_parent != parent {
                return Err(format!("the item {name} laid out under another parent"));
            }
            changed.push(name);
        }
    }
    let under =
        |items: &[(String, Option<String>, String)], name: &str, roots: &dyn Fn(&str) -> bool| {
            let mut at = Some(name.to_string());
            let mut steps = 0;
            while let Some(n) = at {
                if roots(&n) {
                    return true;
                }
                steps += 1;
                if steps > items.len() {
                    break;
                }
                at = items
                    .iter()
                    .find(|(x, _, _)| *x == n)
                    .and_then(|(_, p, _)| p.clone());
            }
            false
        };
    let is_changed = |n: &str| changed.contains(&n);
    let stays = |name: &str| {
        let owner = name.strip_suffix("КонтекстноеМеню").unwrap_or(name);
        find(&old_pre, name).is_some()
            && !under(&new_pre, name, &is_changed)
            && (owner == name || !under(&new_pre, owner, &is_changed))
    };
    let mut pre = String::new();
    let mut created: Vec<&str> = Vec::new();
    for (k, (name, parent, text)) in new_pre.iter().enumerate() {
        if stays(name) {
            continue;
        }
        if is_changed(name) {
            pre.push_str(&format!(
                "<hlfl:item name=\"{}\" remove=\"true\"/>",
                esc(name)
            ));
        }
        let siblings: Vec<&str> = new_pre
            .iter()
            .filter(|(_, p, _)| parent.is_some() && p == parent)
            .map(|(n, _, _)| n.as_str())
            .collect();
        let at = siblings.iter().position(|n| n == name);
        let placed = parent.is_some()
            && !text.contains(" index=\"")
            && new_pre[k + 1..]
                .iter()
                .any(|(n, p, _)| p == parent && stays(n));
        match (placed, at) {
            (true, Some(i)) => pre.push_str(&text.replacen(
                " create=\"true\"",
                &format!(" create=\"true\" index=\"{i}\""),
                1,
            )),
            _ => pre.push_str(text),
        }
        created.push(name);
    }
    let gone = |n: &str| find(&new_pre, n).is_none();
    for (name, parent, _) in &old_pre {
        let Some(p) = parent else {
            continue;
        };
        if gone(name)
            && !under(&old_pre, p, &|x: &str| {
                find(&old_pre, x).is_some() && (gone(x) || under(&new_pre, x, &is_changed))
            })
        {
            pre.push_str(&format!(
                "<hlfl:item name=\"{}\" remove=\"true\"/>",
                esc(name)
            ));
        }
    }
    let mut post = String::new();
    for (name, _, text) in &new_post {
        if created.contains(&name.as_str())
            || (find(&new_pre, name).is_none()
                && post_of(&old_post, name).as_deref() != Some(text.as_str()))
        {
            post.push_str(text);
        }
    }
    Ok((pre, post))
}

pub(crate) fn created_user_settings_layout(
    elchs: &str,
    elements: &str,
    layout: &str,
) -> Option<(String, String)> {
    let wrapped = format!(
        "<elchs xmlns:lf=\"{NS_LF}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">{elchs}</elchs>"
    );
    let doc = xml_tree::parse(&wrapped).ok()?;
    let els = xml_tree::parse(elements.trim_start_matches('\u{feff}')).ok()?;
    let changes: Vec<Node> = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .collect();
    let of_platform: std::collections::HashSet<&str> = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("3"))
        .filter(|c| {
            c.children()
                .any(|i| i.attribute("org") == Some("AutoGenerated"))
        })
        .filter_map(|c| c.attribute("id"))
        .collect();
    let changes: Vec<Node> = changes
        .into_iter()
        .filter(|c| {
            c.attribute("type") != Some("0")
                || c.attribute("id").is_some_and(|id| of_platform.contains(id))
        })
        .collect();
    let first_root_pid = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("0"))
        .find_map(|c| {
            let pid = c.attribute("pid")?;
            let g = els.descendants().find(|n| {
                n.has_tag_name((NS_LF, "group"))
                    && n.attribute("kind") == Some("UsualGroup")
                    && n.attribute("id") == Some(pid)
            })?;
            let gname = g.attribute("name")?;
            (!layout.contains(&format!("name=\"{}\"", esc(gname)))).then_some((pid, g, gname))
        });
    let (root_pid, root_group, root_name) = first_root_pid?;
    let created: Vec<&str> = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("0"))
        .filter_map(|c| c.attribute("id"))
        .collect();
    if !changes.iter().any(|c| {
        c.attribute("type") == Some("3")
            && c.attribute("id").is_some_and(|id| created.contains(&id))
            && c.children().any(|f| f.has_tag_name((NS_LF, "field")))
    }) {
        return None;
    }
    if changes.iter().any(|c| {
        c.attribute("type") == Some("3")
            && c.attribute("id").is_some_and(|id| created.contains(&id))
            && c.children().any(|f| f.has_tag_name((NS_LF, "table")))
    }) {
        return None;
    }

    let mut id_to_name: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
    id_to_name.insert(root_pid, root_name);
    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        if let (Some(id), Some(name)) = (c.attribute("id"), c.attribute("name")) {
            id_to_name.insert(id, name);
        }
    }

    let mut pre = String::new();
    let mut post = String::new();

    let root_data = lf(root_group, "usualData");
    let root_grouping = changes
        .iter()
        .filter(|c| c.attribute("type") == Some("3") && c.attribute("id") == Some(root_pid))
        .filter_map(|c| lf(*c, "group").and_then(|g| lf(g, "usualData")))
        .filter_map(|d| d.attribute("grouping"))
        .next_back()
        .or_else(|| root_data.and_then(|d| d.attribute("grouping")))
        .unwrap_or("Vertical");
    let root_repr = match root_data.and_then(|d| d.attribute("repres")) {
        Some("WeakSeparation") => " repr=\"NoneBigTitle\"",
        Some("NormalSeparation") => " repr=\"Margin\"",
        _ => "",
    };
    let root_ver_stretch = if root_group.attribute("verStretch") == Some("false") {
        " verStretch=\"false\""
    } else {
        ""
    };
    let root_through = if !root_repr.is_empty() {
        " throughAlign=\"false\""
    } else {
        ""
    };
    let root_tooltip = lf(root_group, "tooltip")
        .and_then(|t| t.text())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let rn = esc(root_name);
    let laid = |name: &str| layout.contains(&format!("name=\"{}\"", esc(name)));
    let host = root_group
        .parent()
        .and_then(|p| p.attribute("name"))
        .and_then(|p| {
            [format!("{p}#content"), p.to_string()]
                .into_iter()
                .find(|n| laid(n))
        })
        .or_else(|| laid("$scrl").then(|| "$scrl".to_string()));
    let host = host.map_or("<hlfl:parent/>".to_string(), |h| {
        format!("<hlfl:parent>{}</hlfl:parent>", esc(&h))
    });
    let beside = |n: &Node| {
        n.attribute("name")
            .is_some_and(|n| laid(n) || laid(&format!("{n}#richGroup")))
            && !matches!(n.tag_name().name(), "autoCommandBar" | "navigator")
    };
    let before = root_group.prev_siblings().skip(1).filter(beside).count();
    let index = if root_group.next_siblings().skip(1).any(|n| beside(&n)) {
        format!(" index=\"{before}\"")
    } else {
        String::new()
    };
    pre.push_str(&format!(
        "<hlfl:item name=\"{rn}#richGroup\" create=\"true\"{index}>{host}\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{rn}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{rn}\" create=\"true\"><hlfl:parent>{rn}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:LogGroup\"{root_repr}{root_ver_stretch}{root_through}>\
<hlfl:fnt xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>\
{root_tooltip}<hlfl:e formItem=\"{rn}\"/><hlfl:fg grouping=\"{}\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>",
        esc(root_grouping)
    ));

    let push_title = |out: &mut String, n_esc: &str, title: &str, wraps: bool| {
        if wraps {
            out.push_str(&format!(
                "<hlfl:item name=\"{n_esc}#title\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
                esc(title)
            ));
        } else {
            out.push_str(&format!(
                "<hlfl:item name=\"{n_esc}#title\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>",
                esc(title)
            ));
        }
    };

    for c in changes.iter().filter(|c| c.attribute("type") == Some("0")) {
        let (Some(id), Some(name), Some(pid)) =
            (c.attribute("id"), c.attribute("name"), c.attribute("pid"))
        else {
            continue;
        };
        let Some(&parent) = id_to_name.get(pid) else {
            continue;
        };
        let n_esc = esc(name);
        let p_esc = esc(parent);
        let def = changes
            .iter()
            .filter(|x| x.attribute("type") == Some("3") && x.attribute("id") == Some(id))
            .filter_map(|x| x.children().find(|ch| ch.is_element()))
            .find(|ch| ch.attribute("kind").is_some());
        let Some(def) = def else {
            continue;
        };
        if def.attribute("userVisible") == Some("false") {
            continue;
        }
        match (def.tag_name().name(), def.attribute("kind")) {
            ("group", Some("UsualGroup")) => {
                let data = lf(def, "usualData");
                let grouping = data
                    .and_then(|d| d.attribute("grouping"))
                    .unwrap_or("Vertical");
                let ver_stretch = if def.attribute("verStretch") == Some("false") {
                    " verStretch=\"false\""
                } else {
                    ""
                };
                let united = if data.and_then(|d| d.attribute("united")) == Some("false") {
                    " throughAlign=\"false\" united=\"false\""
                } else {
                    ""
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:LogGroup\"{ver_stretch}{united}>\
<hlfl:fnt xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>\
<hlfl:e formItem=\"{n_esc}\"/><hlfl:fg grouping=\"{}\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>",
                    esc(grouping)
                ));
            }
            ("field", Some("CheckBoxField")) => {
                let title = lf(def, "title").and_then(|t| t.text()).unwrap_or_default();
                let wraps = title.contains(' ');
                let fe = if wraps {
                    "<hlfl:fe stretch=\"Hor\"/>"
                } else {
                    ""
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"Left\"><hlfl:e formItem=\"{n_esc}\"/>{fe}</hlfl:elem></hlfl:item>"
                ));
                push_title(&mut pre, &n_esc, title, wraps);
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:CheckBox\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{n_esc}КонтекстноеМеню</hlfl:cm></hlfl:ewcm>\
</hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\">\
<hlfl:e formItem=\"{n_esc}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
                ));
            }
            ("field", Some("InputField"))
                if lf(def, "tdp").is_some_and(|t| {
                    t.descendants().any(|x| {
                        x.text()
                            .is_some_and(|v| v.ends_with(":DataCompositionComparisonType"))
                    })
                }) =>
            {
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:TextBox\" dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
enableCreateButton=\"false\" buttonsCount=\"1\">\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"6\" maxWidth=\"40\" height=\"1\" minHeight=\"1\"/>\
<hlfl:ewcm><hlfl:cm>{n_esc}КонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\">\
<hlfl:e formItem=\"{n_esc}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
                ));
                post.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\"><hlfl:elem xsi:type=\"hlfl:TextBox\" choice=\"Items\" choiceHistory=\"false\"/></hlfl:item>"
                ));
            }
            ("field", Some("InputField")) => {
                let title_loc = def.attribute("titleLocation").unwrap_or("Auto");
                let titled = title_loc != "None";
                let plcm = if title_loc == "Left" {
                    " titlePlcm=\"Left\""
                } else {
                    ""
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}#richGroup\" create=\"true\"><hlfl:parent>{p_esc}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"{plcm}><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>"
                ));
                if titled {
                    let title = lf(def, "title").and_then(|t| t.text()).unwrap_or_default();
                    push_title(&mut pre, &n_esc, title, title.contains(' '));
                }
                let own_string = p_esc == "$scrl"
                    && lf(def, "tdp").is_some_and(|t| {
                        let mut types = t.children().filter(|c| c.is_element());
                        types.next().and_then(|c| c.text()) == Some("xs:string")
                            && !types.any(|c| c.tag_name().name().starts_with("Type"))
                    });
                let free_width =
                    lf(def, "inputData").and_then(|d| d.attribute("autoMaxWidth")) == Some("false");
                let (look, max_width) = match (own_string, free_width) {
                    (true, true) => (
                        "quickChoice=\"true\" enableCreateButton=\"false\" useStdFontForMaxWidthCalculate=\"true\"",
                        "",
                    ),
                    (true, false) => (
                        "quickChoice=\"true\" enableCreateButton=\"false\"",
                        " maxWidth=\"40\"",
                    ),
                    (false, _) => (
                        "quickChoice=\"auto\" finalQuickChoice=\"false\" enableCreateButton=\"false\" \
useStdFontForMaxWidthCalculate=\"true\" mobileTextEdit=\"false\"",
                        "",
                    ),
                };
                pre.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\" create=\"true\"><hlfl:parent>{n_esc}#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:TextBox\" choiceBtnRepresentation=\"ShowInInputField\" {look}>\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"6\"{max_width} height=\"1\" minHeight=\"1\" stretch=\"Hor\"/>\
<hlfl:ewcm><hlfl:cm>{n_esc}КонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{n_esc}КонтекстноеМеню\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:ContextMenu\">\
<hlfl:e formItem=\"{n_esc}КонтекстноеМеню\"/></hlfl:elem></hlfl:item>"
                ));
                let auto_mark =
                    lf(def, "inputData").and_then(|d| d.attribute("autoMark")) == Some("true");
                let choice = if lf(def, "inputData").and_then(|d| d.attribute("choice"))
                    == Some("FoldersAndItems")
                {
                    ""
                } else {
                    " choice=\"Items\""
                };
                let post_attrs = if own_string {
                    "choice=\"Items\" choiceHistory=\"false\"".to_string()
                } else if auto_mark {
                    format!(
                        "autoChoice=\"true\" autoMark=\"true\" finalInputByStringChoiceDataGetMode=\"false\"{choice} searchOnInput=\"Check\""
                    )
                } else {
                    format!(
                        "finalInputByStringChoiceDataGetMode=\"false\"{choice} searchOnInput=\"Check\""
                    )
                };
                post.push_str(&format!(
                    "<hlfl:item name=\"{n_esc}\"><hlfl:elem xsi:type=\"hlfl:TextBox\" {post_attrs}/></hlfl:item>"
                ));
            }
            _ => {}
        }
    }
    Some((pre, post))
}

pub(crate) fn opening_pre(layout: &str, off: &[(String, &'static str)]) -> String {
    opening_pre_states(layout, off, &[])
}

const READ_ONLY_KINDS: [&str; 10] = [
    "hlfl:HTML",
    "hlfl:TextDoc",
    "hlfl:FormattedDoc",
    "hlfl:Table",
    "hlfl:TableColumn",
    "hlfl:TextBox",
    "hlfl:CheckBox",
    "hlfl:Moxel",
    "hlfl:Tumbler",
    "hlfl:RadioGroup",
];

pub(crate) fn read_only_post(layout: &str, off: &[(String, &'static str)]) -> String {
    let mut out = String::new();
    for (name, _) in off.iter().filter(|(_, w)| *w == "readOnly") {
        let n = esc(name);
        let head = format!("<hlfl:item name=\"{n}\"");
        let Some(at) = layout.find(&head) else {
            continue;
        };
        let kind = READ_ONLY_KINDS.iter().find(|k| {
            let elem = format!("<hlfl:elem xsi:type=\"{k}\"");
            layout[at..]
                .split("</hlfl:item>")
                .next()
                .is_some_and(|i| i.contains(&elem))
        });
        if let Some(k) = kind {
            out.push_str(&format!(
                "<hlfl:item name=\"{n}\"><hlfl:elem xsi:type=\"{k}\"><hlfl:e readOnly=\"true\"/></hlfl:elem></hlfl:item>"
            ));
        }
    }
    out
}

pub(crate) fn opening_pre_states(
    layout: &str,
    off: &[(String, &'static str)],
    on: &[(String, &'static str)],
) -> String {
    let changes: Vec<Mark<'_>> = off
        .iter()
        .map(|(n, w)| {
            (
                n.as_str(),
                *w,
                if *w == "readOnly" { "true" } else { "false" },
            )
        })
        .chain(on.iter().map(|(n, w)| (n.as_str(), *w, "true")))
        .collect();
    let items = LaidNode::read(layout);
    let marks = state_marks(&items, &changes);
    items
        .iter()
        .zip(marks)
        .filter(|(_, attrs)| !attrs.is_empty())
        .map(|(it, attrs)| it.with_state(&attrs))
        .collect()
}

pub(crate) fn call_states(
    layout: &str,
    created: &str,
    absent: &std::collections::BTreeSet<String>,
    before: &[(String, &'static str)],
    after: &[(String, &'static str)],
) -> String {
    let mut items = LaidNode::read(layout);
    items.extend(LaidNode::read(&format!(
        "<r xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"><hippo>{created}</hippo></r>"
    )));
    fn marks<'a>(off: &'a [(String, &'static str)]) -> Vec<Mark<'a>> {
        off.iter().map(|(n, w)| (n.as_str(), *w, "false")).collect()
    }
    let was = state_marks(&items, &marks(before));
    let now = state_marks(&items, &marks(after));
    let gone: Vec<Mark<'_>> = absent.iter().map(|n| (n.as_str(), "visible", "")).collect();
    let gone = state_marks(&items, &gone);
    let mut out = String::new();
    for (it, (was, now)) in items
        .iter()
        .zip(was.into_iter().zip(now))
        .zip(gone)
        .filter(|(_, gone)| gone.is_empty())
        .map(|(node, _)| node)
    {
        let has = |of: &[(&'static str, &'static str)], k: &str| of.iter().any(|(n, _)| *n == k);
        let changed: Vec<(&'static str, &'static str)> = STATES
            .into_iter()
            .filter(|k| has(&was, k) != has(&now, k))
            .map(|k| (k, if has(&now, k) { "false" } else { "true" }))
            .collect();
        if !changed.is_empty() {
            out.push_str(&it.with_state(&changed));
        }
    }
    out
}

pub(crate) fn nodes_between(old: &str, new: &str) -> (String, String) {
    let (was, now) = (LaidNode::read(old), LaidNode::read(new));
    let had: std::collections::HashSet<&str> = was.iter().map(|n| n.name.as_str()).collect();
    let has: std::collections::HashSet<&str> = now.iter().map(|n| n.name.as_str()).collect();
    let new = new.trim_start_matches('\u{feff}');
    let Ok(doc) = xml_tree::parse(new) else {
        return Default::default();
    };
    fn child<'a, 'd>(node: Node<'a, 'd>, tag: &str) -> Option<Node<'a, 'd>> {
        node.children().find(|c| c.tag_name().name() == tag)
    }
    let texts: std::collections::HashMap<&str, Node> = doc
        .descendants()
        .filter(|n| {
            n.tag_name().name() == "item"
                && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
        })
        .filter_map(|n| Some((n.attribute("name")?, n)))
        .collect();
    let (mut pre, mut post) = (String::new(), String::new());
    for (at, node) in now.iter().enumerate() {
        let Some(item) = texts
            .get(node.name.as_str())
            .filter(|_| !had.contains(node.name.as_str()))
        else {
            continue;
        };
        let mut text = new[item.range()].to_string();
        let stays_after = !node.parent.is_empty()
            && had.contains(node.parent.as_str())
            && now[at + 1..]
                .iter()
                .any(|n| n.parent == node.parent && had.contains(n.name.as_str()));
        if stays_after {
            let place = now[..at].iter().filter(|n| n.parent == node.parent).count();
            text = text.replacen(
                " create=\"true\"",
                &format!(" create=\"true\" index=\"{place}\""),
                1,
            );
        }
        if node.name.ends_with("#title")
            && let Some(tip) = child(*item, "elem").and_then(|e| child(e, "tooltip"))
        {
            let tip = &new[tip.range()];
            text = text.replacen(tip, "", 1);
            post.push_str(&format!(
                "<hlfl:item name=\"{}\"><hlfl:elem xsi:type=\"{}\">{tip}</hlfl:elem></hlfl:item>",
                esc(&node.name),
                node.kind
            ));
        }
        pre.push_str(&text);
    }
    for node in &was {
        let root = !node.parent.is_empty() && has.contains(node.parent.as_str());
        if root && !has.contains(node.name.as_str()) {
            pre.push_str(&format!(
                "<hlfl:item name=\"{}\" remove=\"true\"/>",
                esc(&node.name)
            ));
        }
    }
    (pre, post)
}

pub(crate) fn nodes_of(pre: &str) -> Vec<&str> {
    const START: &str = "<hlfl:item name=\"";
    let mut out = Vec::new();
    let mut rest = pre;
    while !rest.is_empty() {
        let end = rest
            .get(START.len()..)
            .and_then(|r| r.find(START))
            .map_or(rest.len(), |e| e + START.len());
        let (node, tail) = rest.split_at(end);
        out.push(node);
        rest = tail;
    }
    out
}

pub(crate) fn in_layout_order(pre: &str, layout: &str) -> String {
    let mut nodes: Vec<(usize, &str)> = nodes_of(pre)
        .into_iter()
        .map(|n| {
            let head = n.find("name=\"").and_then(|a| {
                let end = n[a + 6..].find('"')?;
                Some(format!("<hlfl:item {}", &n[a..a + 6 + end + 1]))
            });
            let at = head.and_then(|h| layout.find(&h)).unwrap_or(usize::MAX);
            (at, n)
        })
        .collect();
    nodes.sort_by_key(|(at, _)| *at);
    nodes.into_iter().map(|(_, n)| n).collect()
}

type Mark<'a> = (&'a str, &'static str, &'static str);

const STATES: [&str; 4] = ["visible", "groupVisible", "enabled", "groupEnabled"];

struct LaidNode {
    name: String,
    parent: String,
    kind: String,
    of: String,
}

impl LaidNode {
    fn read(layout: &str) -> Vec<LaidNode> {
        const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
        const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
        let Ok(doc) = xml_tree::parse(layout.trim_start_matches('\u{feff}')) else {
            return Vec::new();
        };
        doc.descendants()
            .filter(|n| {
                n.has_tag_name((HL, "item"))
                    && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
            })
            .filter_map(|n| {
                let elem = n.children().find(|c| c.has_tag_name((HL, "elem")))?;
                let e = elem.children().find(|c| c.has_tag_name((HL, "e")));
                Some(LaidNode {
                    name: n.attribute("name")?.to_string(),
                    parent: n
                        .children()
                        .find(|c| c.has_tag_name((HL, "parent")))
                        .and_then(|p| p.text())
                        .unwrap_or("")
                        .to_string(),
                    kind: elem.attribute((XSI, "type")).unwrap_or("").to_string(),
                    of: e
                        .and_then(|e| e.attribute("formItem"))
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect()
    }

    fn with_state(&self, attrs: &[(&'static str, &'static str)]) -> String {
        let a: String = attrs.iter().map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
        format!(
            "<hlfl:item name=\"{}\"><hlfl:elem xsi:type=\"{}\"><hlfl:e{a}/></hlfl:elem></hlfl:item>",
            esc(&self.name),
            esc(&self.kind)
        )
    }
}

fn state_marks(items: &[LaidNode], changes: &[Mark<'_>]) -> Vec<Vec<(&'static str, &'static str)>> {
    use std::collections::{HashMap, HashSet};
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (k, it) in items.iter().enumerate() {
        by_name.entry(&it.name).or_insert(k);
    }
    let mut by_target: HashMap<&str, Vec<usize>> = HashMap::new();
    for (k, (target, _, _)) in changes.iter().enumerate() {
        by_target.entry(target).or_default().push(k);
    }
    let parent_of = |name: &str| by_name.get(name).map(|k| &items[*k]);
    let usual_groups: HashSet<&str> = items
        .iter()
        .filter(|i| {
            i.kind == "hlfl:LogGroup" && i.parent.strip_suffix("#richGroup") == Some(&i.name)
        })
        .map(|i| i.name.as_str())
        .collect();
    let of_kind = |kind: &str| -> HashSet<&str> {
        items
            .iter()
            .filter(|i| i.kind == kind)
            .map(|i| i.name.as_str())
            .collect()
    };
    let tables = of_kind("hlfl:Table");
    let pages = of_kind("hlfl:Pages");
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let mut wanted: Vec<usize> = Vec::new();
        wanted.extend(by_target.get(it.of.as_str()).into_iter().flatten());
        let mut p = parent_of(&it.parent).filter(|_| !it.name.is_empty());
        let mut steps = 0;
        while let Some(x) = p {
            if x.of != it.of {
                wanted.extend(by_target.get(x.of.as_str()).into_iter().flatten());
            }
            steps += 1;
            if x.name.is_empty() || steps > items.len() {
                break;
            }
            p = parent_of(&x.parent);
        }
        wanted.sort_unstable();
        wanted.dedup();
        let mut attrs: Vec<(&'static str, &'static str)> = Vec::new();
        for (target, word, value) in wanted.into_iter().map(|k| changes[k]) {
            let group = match word {
                "visible" => "groupVisible",
                "readOnly" => "groupReadOnly",
                _ => "groupEnabled",
            };
            if it.of == target
                && word == "enabled"
                && it.name.strip_suffix("#title") == Some(target)
                && usual_groups.contains(target)
            {
                continue;
            }
            if word == "readOnly"
                && !(if it.of == target {
                    it.kind == "hlfl:Table"
                } else {
                    READ_ONLY_KINDS.contains(&it.kind.as_str())
                })
            {
                continue;
            }
            if it.of != target || word == "readOnly" {
                attrs.push((group, value));
                continue;
            }
            if tables.contains(target) {
                if it.kind != "hlfl:LogGroup" || word == "visible" {
                    attrs.push((word, value));
                    attrs.push((group, value));
                }
                continue;
            }
            let outer = parent_of(&it.parent).is_none_or(|p| p.of != target);
            let own = it.name == target || it.name.strip_suffix("#richGroup") == Some(target);
            if own && (usual_groups.contains(target) || pages.contains(target)) {
                attrs.push((word, value));
                attrs.push((group, value));
            } else if outer {
                attrs.push((word, value));
            } else if it.kind == "hlfl:LogGroup" {
                attrs.push((group, value));
            } else {
                attrs.push((word, value));
                attrs.push((group, value));
            }
        }
        let mut seen = HashSet::new();
        attrs.retain(|(k, _)| seen.insert(*k));
        attrs.sort_by_key(|(k, _)| STATES.iter().position(|n| n == k).unwrap_or(STATES.len()));
        out.push(attrs);
    }
    out
}

pub(crate) fn with_titles(states: &str, titles: &str) -> String {
    const ITEM: &str = "</hlfl:item>";
    const EMPTY: &str = "<hlfl:e>";
    let mut out = states.to_string();
    let mut rest = String::new();
    for item in titles.split_inclusive(ITEM) {
        let joined = item.split_once(EMPTY).and_then(|(head, title)| {
            let at = out.find(&format!("{head}<hlfl:e "))? + head.len();
            let end = at + out[at..].find('>')?;
            out[..end].ends_with('/').then_some((end, title))
        });
        match joined {
            Some((end, title)) if title.ends_with("</hlfl:e></hlfl:elem></hlfl:item>") => {
                let title = &title[..title.len() - "</hlfl:elem></hlfl:item>".len()];
                out.replace_range(end - 1..=end, &format!(">{title}"));
            }
            _ => rest.push_str(item),
        }
    }
    out + &rest
}

fn hyperlink(form: &Form, b: Node, elem: String) -> String {
    if b.attribute("kind") != Some("CommandBarHyperlink") {
        return elem;
    }
    let is_v85 = is_v85_iface(form.cfg);
    let compat = super::session::compat_code(form.cfg);
    if is_v85 || is_v82_iface(form.cfg) || compat < 80310 {
        return elem;
    }
    let open = elem.find('>').unwrap_or(elem.len());
    let mut head = elem[..open].to_string();
    let mut rest = elem[open..].to_string();
    if !head.contains(" hyper=\"true\"")
        && let Some(at) = head.find(" locationInCommandBar=\"")
    {
        let from = at + " locationInCommandBar=\"".len();
        let end = from + head[from..].find('"').map_or(0, |e| e + 1);
        head.insert_str(end, " hyper=\"true\"");
    }
    if compat >= 80311
        && let Some(a) = rest.find("<hlfl:brdClr")
        && let Some(z) = rest[a..].find("</hlfl:brdClr>")
    {
        rest.replace_range(a..a + z + "</hlfl:brdClr>".len(), "");
    }
    head + &rest
}

fn form_command_by_name(desc: Option<&DescIndex<'_>>, name: &str) -> Option<String> {
    let command = name.strip_prefix("Форма")?;
    let id = desc?.cmd_by_name.get(command)?.attribute("id")?;
    Some(format!("{id}:{FORM_COMMAND}"))
}

fn described_command(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    b: Node,
    name: &str,
) -> Option<String> {
    let full = desc_prop(desc, name, "CommandName")?;
    let p: Vec<&str> = full.split('.').collect();
    let kind = |k: &str| match k {
        "Catalog" => Some(MdKind::Catalog),
        "Document" => Some(MdKind::Document),
        "DocumentJournal" => Some(MdKind::DocumentJournal),
        "Report" => Some(MdKind::Report),
        "DataProcessor" => Some(MdKind::DataProcessor),
        "CommonCommand" => Some(MdKind::CommonCommand),
        "CommonForm" => Some(MdKind::CommonForm),
        "Constant" => Some(MdKind::Constant),
        "InformationRegister" => Some(MdKind::InformationRegister),
        "AccumulationRegister" => Some(MdKind::AccumulationRegister),
        "AccountingRegister" => Some(MdKind::AccountingRegister),
        "CalculationRegister" => Some(MdKind::CalculationRegister),
        "ChartOfCharacteristicTypes" => Some(MdKind::ChartOfCharacteristicTypes),
        "ChartOfAccounts" => Some(MdKind::ChartOfAccounts),
        "ChartOfCalculationTypes" => Some(MdKind::ChartOfCalculationTypes),
        "ExchangePlan" => Some(MdKind::ExchangePlan),
        "BusinessProcess" => Some(MdKind::BusinessProcess),
        "Task" => Some(MdKind::Task),
        _ => None,
    };
    match p.as_slice() {
        ["CommonCommand", n] => form
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonCommand && o.name == *n)
            .map(|o| format!("0:{}", o.id)),
        [k, n, "Command", c] => {
            let k = kind(k)?;
            let o = form
                .cfg
                .objects
                .iter()
                .find(|o| o.kind == k && o.name == *n)?;
            let c = o
                .children
                .iter()
                .find(|x| x.tag == ChildTag::Command && x.name == *c)?;
            Some(format!("0:{}", c.id))
        }
        [k, n, "StandardCommand", "Open" | "OpenList"] => {
            let k = kind(k)?;
            let prefix = if matches!(k, MdKind::CommonForm | MdKind::Constant) {
                "100"
            } else {
                "0"
            };
            form.cfg
                .objects
                .iter()
                .find(|o| o.kind == k && o.name == *n)
                .map(|o| format!("{prefix}:{}", o.id))
        }
        ["Form", "Command", cmd] => {
            let id = desc?.cmd_by_name.get(*cmd)?.attribute("id")?;
            Some(format!("{id}:{FORM_COMMAND}"))
        }
        ["Form", "StandardCommand", cmd] => resolve_form_std_command(cmd).map(|u| format!("0:{u}")),
        ["Form", "Item", item_name, _, cmd] => {
            let el = b.document().descendants().find(|n| {
                n.is_element()
                    && matches!(n.tag_name().name(), "table" | "field")
                    && n.attribute("name") == Some(*item_name)
            })?;
            let id = el.attribute("id")?;
            let uuid = resolve_item_std_command(el, cmd)?;
            Some(format!("{id}:{uuid}"))
        }
        _ => None,
    }
}

fn resolve_form_std_command(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "CancelEdit" => "8149a06a-dbf3-4d4d-a275-5385a4196fc7",
        "Help" => "39bb0fe9-771d-4dd5-8a6e-2d16984523af",
        "CustomizeForm" => "198ea630-fda2-4cda-8a23-f999f4c67ee6",
        "Close" => "3772996b-41f4-4c47-a5a8-ea397db424ae",
        "Yes" => "5d41082e-9619-42ec-b96f-98b082b3a2f0",
        "No" => "06ee6a21-061e-47f8-81c5-92ae8b8f3b5d",
        "OK" => "f3613d5c-20c6-46e5-b4d5-7d712ece1296",
        "Cancel" => "679b62d9-ff72-4329-bf3a-c0c32b311dd2",
        "Abort" => "3f01ed62-97f8-465b-b4f7-6517ac2bc994",
        "Ignore" => "d7e9e72c-8fa7-430c-a3e9-aeadfd57dfc7",
        "Retry" => "5174ad3f-0569-42fd-8adf-011d8206db6c",
        "SaveValues" => "239f0103-8de9-4fdf-b485-eb5531da7e51",
        "RestoreValues" => "71e0226e-ebb2-4e33-8745-0a94a01bbf15",
        "OpenFromMainServer" => "573e81b7-57eb-45f0-ba4d-ada7c2537a2d",
        "OpenFromStandaloneServer" => "0ea1a92b-3477-44dd-b152-ea7d411f1c5d",
        "EndEdit" => "74c1abd6-b274-4654-baf0-7b8418b792ea",
        "StandardSettings" => "c8f1bd8c-b4d1-46d5-97b3-929b5606b6c3",
        _ => return None,
    })
}

fn resolve_item_std_command(el: Node, cmd: &str) -> Option<&'static str> {
    if cmd == "CancelEdit" {
        return Some("8149a06a-dbf3-4d4d-a275-5385a4196fc7");
    }
    if el.has_tag_name((NS_LF, "table")) {
        if is_list_table(el) {
            return Some(match cmd {
                "Choose" => "8969c93a-23e5-4bef-941d-aaef315858d2",
                "Create" => "0f8d6d98-2f8b-405a-b8b3-0538e9d95da5",
                "CreateByParameter" => TABLE_CREATE_BY_PARAM,
                "CreateFolder" => "d82ca05c-2966-4d77-9a39-a1eea087bfa7",
                "Copy" => "0ae4bea5-23be-42a7-b69e-97b11b29c453",
                "Change" => "b41f5bbc-ba5d-4888-8cd1-db246a371418",
                "Delete" => "ec576e13-1e76-4c33-98aa-a33204514227",
                "SetDeletionMark" => "a2f737a8-0114-4e86-a214-45e5c213fa65",
                "Post" => "e3dd8850-fc3c-41b1-bbb3-7c66af082608",
                "UndoPosting" => "04ac7211-e74f-4776-9749-35a9282b1d52",
                "List" => "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc",
                "HierarchicalList" => "01833a5a-6553-4c49-b445-095018107bb5",
                "Tree" => "05468165-f954-45a5-84f2-6641c51f9f23",
                "LevelUp" => "0e9b637d-cf6e-4330-8a8f-cd44842e34bb",
                "LevelDown" => "dc118d99-b351-4e30-9310-e864f2e53ec0",
                "MoveItem" => "27bd521a-51c6-4fe7-846d-a98f988774b5",
                "EditList" => "ef1f648a-27f6-46f1-bd7b-9f8c00775ba7",
                "Refresh" => "403bc6e6-b98e-4181-9f43-9c75cbbf82cf",
                "SetDateInterval" => "daa306cd-a78a-4e74-a14c-739daba624cb",
                "ListSettings" => "14559f7c-853c-42a4-9ea1-01546107747b",
                "LoadDynamicListSettings" => "182a793b-22a5-4625-b316-6a5be7f88078",
                "SaveDynamicListSettings" => "95b4bc12-2ece-4d7a-b3e2-6f9293620a06",
                "DynamicListStandardSettings" => "33b7b9cd-6979-4435-8c58-d9bc8250edec",
                "OutputList" => "825c1c15-ef8f-47ab-b002-e6b84b3e5b10",
                "CopyToClipboard" => "88078230-1f6b-415f-99e4-ad2ff73810cf",
                "SelectAll" => "51c99108-107c-43e1-8918-e48835bf2495",
                "ShowMultipleSelection" => "e7216412-03ac-4a81-99c2-1d7c28e88e31",
                "DeselectAll" => "03022d03-1986-4dc4-93c2-03d995332357",
                "SearchEverywhere" => "7b683784-b474-441a-ba63-3d757bd0ffd4",
                "Find" => "c0519548-2a9a-44de-a25e-faf01e089d4d",
                "CancelSearch" => "44ad3ec9-f3c2-4913-9224-5f9fb6418743",
                "FindByCurrentValue" => "714d44cc-63da-4431-b33a-428e398d2a08",
                "SearchHistory" => "d96b0c03-b209-4d01-a3fc-17a14f873b64",
                "ClearTableMarksAppearance" => "daf40cdf-c477-48c5-9627-57d5450e1f3d",
                "GetURL" => "0e36114c-5b59-4005-9426-374a6c067e4a",
                "ChangeHistory" => "11761e12-cf32-4826-a175-b23213e3b229",
                _ => return None,
            });
        }
        if is_composer_table(el) {
            match cmd {
                "Choose" => return Some("d77e5787-b130-4355-8f8f-01ecec82f843"),
                "StandardSettings" => return Some("3bd8cc97-31ca-4fad-acf4-cc8f4d648a95"),
                "Group" => return Some("33ff70c9-5df3-4907-9611-7649411f9180"),
                "Expand" => return Some("fc120c02-7f39-469b-b357-b2dd8d4b0765"),
                _ => {}
            }
        }
        return Some(match cmd {
            "Choose" => "8969c93a-23e5-4bef-941d-aaef315858d2",
            "Add" => "b0016a68-ec64-4e6d-b905-c71fd62efc4c",
            "Copy" => "0ae4bea5-23be-42a7-b69e-97b11b29c453",
            "Change" => "b41f5bbc-ba5d-4888-8cd1-db246a371418",
            "Delete" => "8d772f97-c0ef-47c0-9cb0-efea28c61341",
            "EndEdit" => "9ef79140-3de6-436a-8dda-610bb963f5db",
            "CheckAll" => "18248aa8-e621-4e19-a611-54fb8923644c",
            "UncheckAll" => "5048cc44-702b-44e3-8445-9af75c02724d",
            "Pickup" => "59b4387d-f5be-4658-901f-bd3068217469",
            "ShowRowRearrangement" => "8af6ebff-cd02-4bfe-a984-44a292623708",
            "MoveUp" => "37740564-9e86-44a0-bea9-3f485a5a3f91",
            "MoveDown" => "fa51b106-eae6-44c7-8054-76cbb3100603",
            "SortListAsc" => "2bbe4e12-06d2-409b-a972-eea585125d83",
            "SortListDesc" => "58b2a785-23f6-4b0e-a324-9a1323285595",
            "List" => "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc",
            "HierarchicalList" => "01833a5a-6553-4c49-b445-095018107bb5",
            "Tree" => "05468165-f954-45a5-84f2-6641c51f9f23",
            "OutputList" => "49602716-fea6-497f-8047-726404038857",
            "CopyToClipboard" => "88078230-1f6b-415f-99e4-ad2ff73810cf",
            "SelectAll" => "51c99108-107c-43e1-8918-e48835bf2495",
            "ShowMultipleSelection" => "e7216412-03ac-4a81-99c2-1d7c28e88e31",
            "DeselectAll" => "03022d03-1986-4dc4-93c2-03d995332357",
            "SearchEverywhere" => "7b683784-b474-441a-ba63-3d757bd0ffd4",
            "Find" => "c0519548-2a9a-44de-a25e-faf01e089d4d",
            "CancelSearch" => "44ad3ec9-f3c2-4913-9224-5f9fb6418743",
            "FindByCurrentValue" => "714d44cc-63da-4431-b33a-428e398d2a08",
            "SearchHistory" => "d96b0c03-b209-4d01-a3fc-17a14f873b64",
            "ClearTableMarksAppearance" => "daf40cdf-c477-48c5-9627-57d5450e1f3d",
            _ => return None,
        });
    }
    match el.attribute("kind") {
        Some("SpreadSheetDocumentField" | "SpreadsheetDocumentField") => Some(match cmd {
            "SplitCell" => "02bdf755-7bc7-4e41-a199-f65cef10e6bc",
            "BorderOutline" => "05183b65-aa1f-401c-ac34-d99a6ff4ff60",
            "Font" => "05e95a55-947e-4dde-a657-16ec11750a2f",
            "ThickBorderOutline" => "08872d94-c57a-470f-a050-0d4d81765df2",
            "ShowRowAndColumnNames" => "08fdfb5b-192a-41a9-b57a-9781cd3ef7b6",
            "InsertColumnsRight" => "0a2d962b-5178-4fce-983b-19068b919f41",
            "ShowCellNames" => "0c66c888-7512-402c-941d-96bec0e5749a",
            "Find" => "0cf34151-92d3-42fd-954f-5938433908a4",
            "PrintImmediately" => "0e355e57-d603-4ac6-998b-c522c43d3668",
            "RemoveRepeatOnEachPage" => "0e8c7cb4-f146-4208-af36-b3f8c7d71b66",
            "BorderNone" => "1177792e-7da2-4755-81a9-997f2d0e3dce",
            "ExpandAllGroups" => "12acffde-8389-4e5e-bd86-ff248262d84a",
            "SendDrawingToBack" => "14bd1c58-da9d-41db-a515-75f8b39fdc52",
            "BackColor" => "17724105-6e59-4d52-8a42-cf0fb4838037",
            "RowHeight" => "17b9f6bb-74b3-439d-b719-eb236b2fe001",
            "Show" => "1b680da5-a5ca-4ea7-8db9-df079de39b61",
            "CopyToClipboard" => "1ba33890-92e9-42a3-95bd-a5c783f46d55",
            "PageViewMode" => "1c7e6bb5-54ac-4ebf-8823-e92b3cf629da",
            "InsertRowsBottom" => "1d6dbce7-a813-437b-89b8-450319ed13bd",
            "DeleteColumns" => "202efa3a-32e6-482c-8bc9-1a596bdd57f4",
            "GoToCell" => "25d773e7-9961-49fc-a9c8-527079090143",
            "FindNext" => "29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb",
            "HeaderFooter" => "2da58c85-ae4d-403f-b0e2-c50027a5467f",
            "RemovePageBreak" => "3a7ef674-f589-4734-9b22-954ea64dc79f",
            "NextComment" => "3e15759b-551a-46c4-8d24-8d6df22a1a64",
            "PageSetup" => "41c1bb40-1027-4fd1-a19e-17976100e64b",
            "RemovePrintArea" => "41f3fbde-476a-4984-bd12-b32e990af811",
            "CombineToGroup" => "4402cb7a-f68e-44cd-9478-52a695b18a25",
            "InsertColumnsLeft" => "468dca2b-17be-4657-bae8-64b94fcf6187",
            "FindPrevious" => "474180f3-c5bd-49bf-bfd4-fddb03918295",
            "BringDrawingForward" => "49a22a23-d2cf-4f84-97ae-66f94f863145",
            "ShowHeaders" => "4a9ec98e-c814-47b6-911f-694effc10fc5",
            "InsertRowsTop" => "4ecc8cf1-2a26-446f-9fb6-93db4ffee068",
            "BorderAll" => "4efdcc95-9f24-4652-a5ed-febfaa51f135",
            "DeleteComment" => "531b9a9b-e4b3-4fe2-9562-1ff678c6d73d",
            "AlignJustify" => "56ae90b6-588f-406e-919c-cc5cc7f86297",
            "ClearAll" => "59e67a77-8141-42cf-b062-7cb92e210b6d",
            "Preview" => "5aa38159-2001-42ae-8451-f8cabe0762c3",
            "Edit" => "5c52ec51-6000-4190-b8c8-bd6201a271f5",
            "EqualDrawingWidth" => "5ccf1fce-3fab-4fb6-ac04-a9b2cf689cee",
            "SetName" => "5ce7de77-4796-41a0-beb3-7dc420053639",
            "BorderBottom" => "5ff37d88-ba18-428c-bf49-9ccde4c46268",
            "DistributeDrawingsHorizontally" => "60abcc40-dc62-4d03-833b-7b8ab8232d2c",
            "BorderLeft" => "635136cc-3a47-43d1-8893-d7d536bf37c4",
            "ThickBorderBottom" => "65ee8b9b-8a0a-4de8-9a71-3a7a8c43c4ba",
            "SetPrintArea" => "6728e5c7-8f67-4b0d-bd6f-90b728218fe3",
            "RemoveFromGroup" => "69333d9f-28d1-446b-bd9a-cf8f85cf1704",
            "Redo" => "6f1ea963-0807-4de8-b544-b5666f500b05",
            "TextColor" => "71007f7d-1995-44aa-9125-9926e70a35b5",
            "AlignDrawingMiddle" => "719daaab-c2d0-473d-b373-faf18ebe7d9d",
            "DeleteRows" => "7b63d2c2-5b6b-472e-8f6c-7438d952be73",
            "SendDrawingBackward" => "7e79f8d3-6cab-49d5-aac0-43f5056ed958",
            "ClearContent" => "7eae9c22-db31-4f27-a56a-b4dd62d21a2c",
            "DistributeDrawingsVertically" => "7f3f496d-506c-4239-98fb-58e1ea6ba54a",
            "Text" => "80455469-5f1c-4817-a992-756dfee9138f",
            "AlignDrawingRight" => "80a0b41c-24df-40e4-8269-683fb557214d",
            "BorderTop" => "81be7ad1-a93f-4936-92d0-d59c10213f28",
            "ShowGrid" => "83c3121e-60cc-4b47-a296-0c1976f0d766",
            "Rectangle" => "852f0fba-4338-4c43-a2da-851fcffd07bb",
            "Underline" => "85bd789b-0047-46f9-9b2e-845907fc1b1d",
            "AlignLeft" => "87ecfbdd-8e2b-4ba2-a315-0897020f382f",
            "Ungroup" => "88a56d46-abff-4925-91a2-6592a4664912",
            "Ellipse" => "93d90e38-02a4-42f8-828a-2798f51c4500",
            "InsertPageBreak" => "952af05e-0771-4c26-adb6-a3418a262e4a",
            "ShowComments" => "95dbc17e-d11e-4008-b9a9-24d5f5b1d061",
            "FormattedString" => "96a49a89-ccb4-4b16-8e6e-1b0e678f67a1",
            "ColumnWidth" => "97407339-2c9f-400b-bd5b-3d97b6d00c21",
            "SaveAs" => "999b786e-0534-4fca-8b62-f706d5336798",
            "BlackAndWhiteView" => "9e525e9b-99ed-4d89-9f02-2bf449ba65e6",
            "AlignDrawingBottom" => "9f71febd-8c22-4471-8410-31f455bb3c57",
            "ThickBorderTop" => "a01654df-d7f1-4ec5-8b03-258d953de2e7",
            "Italic" => "a8631f01-318a-4da2-80a9-9075c7524463",
            "Picture" => "a97ea34e-7af2-412c-aa9d-b3393b1914ac",
            "AlignCenter" => "ab0ebc39-68ee-4034-b2f4-43eee55bd651",
            "RemoveName" => "adc3d2d0-4d84-4038-a453-ab5d693a60bd",
            "FixTable" => "b34f83ab-1cd7-41b1-89bd-dd0804a47b26",
            "BringDrawingToFront" => "b383fa5a-2324-4e7e-a166-aabb5d64aea3",
            "ShowGroups" => "b55ad06a-ee91-4435-a747-6f51884772d9",
            "Hide" => "b573b54a-ce87-4078-bd21-4f06709157c6",
            "Properties" => "be8800c3-8ccf-444a-bbf0-8f3078ff0ded",
            "BorderColor" => "c1c95e8a-37b4-477c-9df1-7bc0fdbc1bd3",
            "BorderInside" => "c4713141-07d1-411f-8804-172d4b8c4f01",
            "RepeatOnEachPage" => "c50fd6b2-51a1-47e0-8cd3-84b16823287c",
            "Line" => "c9b9e671-7c9b-44b5-97e9-dd1ee51a1bfd",
            "SelectAll" => "cca9b248-5f35-477f-a49d-95da3b7becad",
            "Print" => "d673d512-f71a-48a6-ae5d-527a64ffd813",
            "Save" => "d8e20c4d-3519-49aa-80e5-d6d66fee741a",
            "BorderRight" => "e05dddd1-40ad-44a2-8ae7-0a551f0b1809",
            "PreviousComment" => "e1ae173a-22c3-4909-a72c-5454b64c6446",
            "Group" => "e406e2a0-f06b-4402-b8c3-9017c95df44c",
            "AlignRight" => "e428af27-c4f7-4577-b80e-95a79f94322d",
            "InsertRows" => "e5c3a5a6-695d-41bf-9c88-4367fd2a2a6e",
            "InsertComment" => "ed6630f2-c296-43dd-b408-d370513fcebc",
            "PasteFromClipboard" => "edf14e37-e755-4d1c-970c-48ed776e3a0e",
            "AlignDrawingLeft" => "ee0aab77-fd5f-4594-9c5e-e989a953642f",
            "Bold" => "f20eefc2-f819-4ab1-be67-87b3ca2e26e6",
            "AlignDrawingCenter" => "f2b6b156-d929-4be2-af5b-9c9b792524bb",
            "Merge" => "f4df676f-eefb-48bd-9117-83ee6c207cb5",
            "EqualDrawingHeight" => "f5773ab5-4036-49ca-8286-7a4ea2c354d7",
            "Undo" => "f5814962-2bef-43dd-b633-a193d4b0970e",
            "AlignDrawingTop" => "f9395bfa-9301-4cec-8c1e-e2b62fb3abd6",
            "EqualDrawingSize" => "fd523437-4160-4a52-a70b-9166c7eebcf0",
            "Names" => "feb51db7-bc1f-4b9f-a6e6-db24d5f812ab",
            "SearchEverywhere" => "ff533ae0-46a9-4e1d-aa3a-6dffa27e076b",
            "CollapseAllGroups" => "ff5c34f8-b172-4ef2-91d3-48283a66a725",
            _ => return None,
        }),
        Some("FormattedDocumentField") => Some(match cmd {
            "CopyToClipboard" => "7a294bdc-b86b-4b73-abc4-df9c811f61ef",
            "SelectAll" => "b67f202a-dcf8-41f3-bda8-1ff9bed5f2ef",
            "SearchEverywhere" => "6e2f7ea0-a346-4c78-96d9-a0f512000910",
            "SaveAs" => "5a331cec-bf93-4af5-8f51-80fd7118db47",
            "Print" => "a8483976-8b13-416a-9680-133b306dc6b0",
            "Preview" => "4ca32834-6f9f-4dfb-89ce-6db36931c89b",
            _ => return None,
        }),
        Some("PlannerField") => Some(match cmd {
            "Back" => "8e2632b7-adee-4525-9254-7c4d971944de",
            "Forward" => "1a2d66b8-f9e7-4aa8-bb03-dd83d3259299",
            "Today" => "8480b02c-2c1d-4f46-9b35-0d9144c066b6",
            _ => return None,
        }),
        _ => None,
    }
}

fn in_menu_or_form_container(b: Node) -> bool {
    let mut cur = b.parent();
    while let Some(p) = cur {
        if p.has_tag_name((NS_LF, "group")) && p.attribute("kind") == Some("ButtonGroup") {
            cur = p.parent();
            continue;
        }
        return p.has_tag_name((NS_LF, "contextMenu"))
            || p.tag_name().name() == "response"
            || (p.has_tag_name((NS_LF, "group"))
                && matches!(
                    p.attribute("kind"),
                    Some("Popup" | "SelectedItemsActionsPanel")
                ));
    }
    false
}

fn set_cmd_repres_loc_important(
    elem: &str,
    repres: Option<&str>,
    loc: &str,
    important: bool,
) -> String {
    let Some(body_at) = elem.find('>') else {
        return elem.to_string();
    };
    let head = &elem[..body_at];
    let body = &elem[body_at..];
    let mut out = String::from("<hlfl:elem xsi:type=\"hlfl:Command\"");
    if head.contains(" defBtn=\"true\"") {
        out.push_str(" defBtn=\"true\"");
    }
    if !important {
        out.push_str(" important=\"false\"");
    }
    if let Some(r) = repres {
        out.push_str(&format!(" repres=\"{r}\""));
    }
    out.push_str(&format!(" locationInCommandBar=\"{loc}\""));
    if head.contains(" right=\"true\"") {
        out.push_str(" right=\"true\"");
    }
    if head.contains(" sticky=\"true\"") {
        out.push_str(" sticky=\"true\"");
    }
    if head.contains(" subMenu=\"true\"") {
        out.push_str(" subMenu=\"true\"");
    }
    if head.contains(" tableSearchHistoryCommand=\"true\"") {
        out.push_str(" tableSearchHistoryCommand=\"true\"");
    }
    out.push_str(body);
    out
}

fn is_moxel_class_a(uuid: &str) -> bool {
    matches!(
        uuid,
        "1ba33890-92e9-42a3-95bd-a5c783f46d55"
            | "edf14e37-e755-4d1c-970c-48ed776e3a0e"
            | "ff533ae0-46a9-4e1d-aa3a-6dffa27e076b"
            | "f5814962-2bef-43dd-b633-a193d4b0970e"
            | "6f1ea963-0807-4de8-b544-b5666f500b05"
            | "05e95a55-947e-4dde-a657-16ec11750a2f"
            | "96a49a89-ccb4-4b16-8e6e-1b0e678f67a1"
            | "f20eefc2-f819-4ab1-be67-87b3ca2e26e6"
            | "a8631f01-318a-4da2-80a9-9075c7524463"
            | "85bd789b-0047-46f9-9b2e-845907fc1b1d"
            | "17724105-6e59-4d52-8a42-cf0fb4838037"
            | "71007f7d-1995-44aa-9125-9926e70a35b5"
            | "87ecfbdd-8e2b-4ba2-a315-0897020f382f"
            | "ab0ebc39-68ee-4034-b2f4-43eee55bd651"
            | "e428af27-c4f7-4577-b80e-95a79f94322d"
            | "56ae90b6-588f-406e-919c-cc5cc7f86297"
            | "635136cc-3a47-43d1-8893-d7d536bf37c4"
            | "81be7ad1-a93f-4936-92d0-d59c10213f28"
            | "e05dddd1-40ad-44a2-8ae7-0a551f0b1809"
            | "5ff37d88-ba18-428c-bf49-9ccde4c46268"
            | "4efdcc95-9f24-4652-a5ed-febfaa51f135"
            | "05183b65-aa1f-401c-ac34-d99a6ff4ff60"
            | "c4713141-07d1-411f-8804-172d4b8c4f01"
            | "08872d94-c57a-470f-a050-0d4d81765df2"
            | "a01654df-d7f1-4ec5-8b03-258d953de2e7"
            | "65ee8b9b-8a0a-4de8-9a71-3a7a8c43c4ba"
            | "1177792e-7da2-4755-81a9-997f2d0e3dce"
            | "c1c95e8a-37b4-477c-9df1-7bc0fdbc1bd3"
    )
}

fn is_shared_formatted_moxel_uuid(uuid: &str) -> bool {
    matches!(
        uuid,
        "f5814962-2bef-43dd-b633-a193d4b0970e"
            | "6f1ea963-0807-4de8-b544-b5666f500b05"
            | "f20eefc2-f819-4ab1-be67-87b3ca2e26e6"
            | "a8631f01-318a-4da2-80a9-9075c7524463"
            | "85bd789b-0047-46f9-9b2e-845907fc1b1d"
            | "17724105-6e59-4d52-8a42-cf0fb4838037"
            | "71007f7d-1995-44aa-9125-9926e70a35b5"
            | "87ecfbdd-8e2b-4ba2-a315-0897020f382f"
            | "ab0ebc39-68ee-4034-b2f4-43eee55bd651"
            | "e428af27-c4f7-4577-b80e-95a79f94322d"
            | "56ae90b6-588f-406e-919c-cc5cc7f86297"
    )
}

fn moxel_command_elem(
    b: Node,
    src: &str,
    uuid: &str,
    name: &str,
    is_v82: bool,
    is_v85: bool,
) -> Option<String> {
    if src == "0" {
        return None;
    }
    let targets_sheet = b.document().descendants().any(|n| {
        n.has_tag_name((NS_LF, "field"))
            && n.attribute("id") == Some(src)
            && matches!(
                n.attribute("kind"),
                Some("SpreadsheetDocumentField" | "SpreadSheetDocumentField")
            )
    });
    if !targets_sheet
        && (is_shared_formatted_moxel_uuid(uuid)
            || commands::element(uuid, "groupbar/moxel").is_none()
                && !matches!(
                    uuid,
                    "0e355e57-d603-4ac6-998b-c522c43d3668"
                        | "29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb"
                        | "474180f3-c5bd-49bf-bfd4-fddb03918295"
                ))
    {
        return None;
    }
    let template =
        commands::element(uuid, "bar").or_else(|| commands::element(uuid, "groupbar/moxel"))?;
    let is_class_a = is_moxel_class_a(uuid);
    let is_class_b1 = matches!(
        uuid,
        "d673d512-f71a-48a6-ae5d-527a64ffd813" | "d8e20c4d-3519-49aa-80e5-d6d66fee741a"
    );
    let (important, loc, cmd_repres_auto) = if is_class_a {
        (false, "InAdditionalSubmenu", true)
    } else if is_class_b1 {
        if is_v82 {
            (true, "InCommandBarAndInAdditionalSubmenu", true)
        } else {
            (false, "InAdditionalSubmenu", false)
        }
    } else {
        (false, "InAdditionalSubmenu", is_v82)
    };
    let has_pic = template.contains("<hlfl:pic ") || own_picture(b).is_some();
    let repres = if cmd_repres_auto {
        if in_menu_or_form_container(b) {
            None
        } else if has_pic {
            Some("Picture")
        } else {
            Some("Text")
        }
    } else {
        Some("Text")
    };
    let mut out = set_cmd_repres_loc_important(
        &template.replace("{item}", &esc(name)),
        repres,
        loc,
        important,
    );
    if is_v85
        && let Some(key) = match uuid {
            "4ecc8cf1-2a26-446f-9fb6-93db4ffee068" => {
                Some("mngbase:IDS_FIELDCMD_MOXELINSERTLINESTOP_85")
            }
            "1d6dbce7-a813-437b-89b8-450319ed13bd" => {
                Some("mngbase:IDS_FIELDCMD_MOXELINSERTLINESBOTTOM_85")
            }
            "e5c3a5a6-695d-41bf-9c88-4367fd2a2a6e" => Some("mngbase:IDS_FIELDCMD_MOXELINSERT_85"),
            _ => None,
        }
        && let Ok(t) = commands::text(key)
        && let (Some(a), Some(z)) = (out.find("<hlfl:title>"), out.find("</hlfl:title>"))
    {
        out.replace_range(a + "<hlfl:title>".len()..z, &esc(t));
    }
    Some(out)
}

fn adjust_table_std_cmd_iface(
    elem: String,
    b: Node,
    uuid: &str,
    place: Place,
    is_v82: bool,
    is_v85: bool,
) -> String {
    let is_add = uuid == "b0016a68-ec64-4e6d-b905-c71fd62efc4c";
    let is_refresh = matches!(
        uuid,
        "403bc6e6-b98e-4181-9f43-9c75cbbf82cf" | "fd8f031f-c168-4e1b-8b0c-15eb3057e688"
    );
    let is_list_settings_or_output = matches!(
        uuid,
        "14559f7c-853c-42a4-9ea1-01546107747b"
            | "1c00edb8-a826-4855-9bde-94dbc5f620e5"
            | "49602716-fea6-497f-8047-726404038857"
            | "825c1c15-ef8f-47ab-b002-e6b84b3e5b10"
            | "9758d344-4b1d-4dc9-80bd-81060bc18b2a"
    );
    if !is_add && !is_refresh && !is_list_settings_or_output {
        return elem;
    }
    let head_end = elem.find('>').unwrap_or(elem.len());
    let head = &elem[..head_end];
    let mut repres = attr_of(head, "repres");
    let mut loc = attr_of(head, "locationInCommandBar").unwrap_or("InAdditionalSubmenu");
    let mut important = !head.contains(" important=\"false\"");
    if is_add {
        if matches!(b.attribute("repres"), None | Some("Auto")) {
            if is_v85 {
                repres = None;
            } else if is_v82 {
                let src_id = lf(b, "command")
                    .and_then(|c| c.text())
                    .and_then(|c| c.split_once(':'))
                    .map(|(s, _)| s);
                let choice = src_id.is_some_and(|id| {
                    b.document().root_element().descendants().any(|n| {
                        n.has_tag_name((NS_LF, "table"))
                            && n.attribute("id") == Some(id)
                            && n.attribute("choiceMode") == Some("true")
                    })
                });
                repres = choice.then_some("Picture");
            }
        }
        return set_cmd_repres_loc_important(&elem, repres, loc, important);
    }
    if is_v82 && b.attribute("repres").is_none() {
        repres = if in_menu_or_form_container(b) {
            None
        } else {
            Some("Picture")
        };
    }
    if is_v85
        && is_refresh
        && b.attribute("locationInCommandBar").is_none()
        && !(place == Place::TableBar && b.attribute("org") == Some("AutoGenerated"))
    {
        loc = "InCommandBar";
        important = true;
    }
    set_cmd_repres_loc_important(&elem, repres, loc, important)
}

const SHOW_IN_LIST: &str = "3a17e914-ec6a-4280-b4df-78914f40522b";

fn shown_in_list(form: &Form, b: Node, uuid: &str, elem: String) -> String {
    if uuid != SHOW_IN_LIST {
        return elem;
    }
    let Some(obj) = lf(b, "commandParam")
        .and_then(|p| p.text())
        .and_then(|id| form.cfg.objects.iter().find(|x| x.id.to_string() == id))
    else {
        return elem;
    };
    let synonym = obj
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or(obj.name.as_str(), |(_, t)| t.as_str());
    let title = esc(ru(obj.prop("ListPresentation")).unwrap_or(synonym));
    elem.replacen(
        "<hlfl:tooltip>Показать в списке</hlfl:tooltip>",
        &format!("<hlfl:tooltip>{title}</hlfl:tooltip>"),
        1,
    )
    .replacen(
        "<hlfl:title>Показать в списке</hlfl:title>",
        &format!("<hlfl:title>{title}</hlfl:title>"),
        1,
    )
}

const FORM_CREATE_BY_PARAM: &str = "0ce53bd5-a3c5-43e0-b051-54c835a87be5";

const TABLE_CREATE_BY_PARAM: &str = "b59f3c87-e213-4947-abae-9dbaffaef147";

fn create_by_param(form: &Form, b: Node, name: &str) -> Result<String, String> {
    let refuse = || format!("the layout of the button {name} (command СоздатьПоПараметру)");
    let doc = lf(b, "commandParam")
        .and_then(|p| p.children().find(|c| c.tag_name().name() == "Type"))
        .and_then(|t| t.text())
        .and_then(|t| t.strip_prefix("cfg:DocumentRef."))
        .ok_or_else(refuse)?;
    let o = form
        .cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Document && o.name == doc)
        .ok_or_else(refuse)?;
    let title = o
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map_or(o.name.as_str(), |(_, t)| t.as_str());
    let loc = if super::session::window_interface(form.cfg) == "Версия8_5" {
        "InCommandBar"
    } else {
        "InCommandBarAndInAdditionalSubmenu"
    };
    Ok(format!(
        "<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"{loc}\">\
<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
        esc(name),
        esc(title)
    ))
}

fn header_and_lines(t: Node) -> String {
    let mut out = String::new();
    if t.attribute("showHeader") == Some("false") {
        out.push_str(" showHeader=\"false\"");
    }
    if t.attribute("showFooter") == Some("true") {
        out.push_str(" showFooter=\"true\"");
    }
    if let Some(v) = t.attribute("verScroll") {
        out.push_str(&format!(" verScroll=\"{}\"", esc(v)));
    }
    if t.attribute("showHorLinesBWA") == Some("false") {
        out.push_str(" horLines=\"false\" horLinesBWD=\"false\"");
    }
    if t.attribute("showVerLinesBWA") == Some("false") {
        out.push_str(" verLinesBWD=\"false\"");
    }
    out
}

fn search_nowhere(t: Node) -> bool {
    if t.attribute("searchStringLocation") != Some("None") {
        return false;
    }
    let id = t.attribute("id").unwrap_or_default();
    !t.document().descendants().any(|a| {
        a.has_tag_name((NS_LF, "addition"))
            && a.attribute("kind") == Some("SearchStringRepresentation")
            && lf(a, "source")
                .and_then(|s| lf(s, "elementId"))
                .and_then(|e| e.text())
                == Some(id)
    })
}

fn search_in_bar(o: &mut Out, bar: &str, t: Node, form: &Form) -> Result<(), String> {
    if o.desc.is_some() && main_list_table(o, t.document().root_element()) != Some(t) {
        return Ok(());
    }
    let accepted_by_own_bar = if is_list_table(t) {
        table_bar_accepts_additions(t)
    } else {
        t.attribute("commandBarLocation") != Some("None")
    };
    if accepted_by_own_bar {
        return Ok(());
    }
    if t.attribute("name").is_some_and(|n| form.hidden.contains(n)) {
        return Ok(());
    }
    search_parts(o, bar, t, form)
}

fn search_parts(o: &mut Out, bar: &str, t: Node, form: &Form) -> Result<(), String> {
    let id = t.attribute("id").unwrap_or_default();
    let free = |kind: &str| {
        t.document().descendants().any(|a| {
            a.has_tag_name((NS_LF, "addition"))
                && a.attribute("kind") == Some(kind)
                && lf(a, "source")
                    .and_then(|s| lf(s, "elementId"))
                    .and_then(|e| e.text())
                    == Some(id)
        })
    };
    let ss_in_bar = !matches!(
        t.attribute("searchStringLocation"),
        Some("None" | "Top" | "Bottom")
    ) && !free("SearchStringRepresentation");
    let sc_in_bar = t.attribute("searchControlLocation") != Some("None") && !free("SearchControl");
    for p in lf_all(t, "predefined") {
        let mut menu: Option<String> = None;
        for c in p.children().filter(|c| c.is_element()) {
            let name = c.attribute("name").unwrap_or_default();
            match c.tag_name().name() {
                "searchStringRepresentationRef" if !ss_in_bar => {}
                "searchControlRef" if !sc_in_bar => {}
                "searchStringRepresentationRef" => {
                    if super::generated::is_version_85(form.cfg) {
                        emit_v85_search_string(o, &format!("{bar}{name}"), bar, name);
                    } else {
                        o.item(
                            &format!("{bar}{name}"),
                            Some(bar),
                            &format!(
                                "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                                esc(name)
                            ),
                        );
                    }
                }
                "searchControlRef" => {
                    let m = format!("{bar}{name}");
                    let right = if super::generated::is_version_85(form.cfg) {
                        " right=\"true\""
                    } else {
                        ""
                    };
                    o.item(
                        &m,
                        Some(bar),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"Picture\"{right}><hlfl:pic url=\"v8res://core/_search3.zip\"/>\
<hlfl:e formItem=\"{}\"><hlfl:title>Управление поиском</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>SearchControl</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(name)
                        ),
                    );
                    menu = Some(m);
                }
                "button" | "group" => {
                    if let Some(m) = &menu {
                        button(o, c, m, Place::Search, form, true, &[])?;
                    }
                }
                _ => menu = None,
            }
        }
    }
    Ok(())
}

fn table_rich(o: &mut Out, form: &Form, t: Node, name: &str, parent: &str) {
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let title_top = t.attribute("titleLocation") == Some("Top");
    let table_title = title_top
        .then(|| {
            lf(t, "title").and_then(|x| x.text()).or_else(|| {
                (o.platform || o.storage)
                    .then(|| title_of(form, name).ok())
                    .flatten()
            })
        })
        .flatten();
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/>{}</hlfl:elem>",
            if table_title.is_some() {
                " titlePlcm=\"Top\""
            } else {
                ""
            },
            if table_title.is_some() {
                "<hlfl:fe stretch=\"Hor\"/>"
            } else {
                ""
            }
        ),
    );
    if let Some(title) = table_title {
        let wraps = title.contains(' ');
        let title_cats = if wraps {
            "<hlfl:item>Title</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
        } else {
            "<hlfl:item>Title</hlfl:item></hlfl:cats></hlfl:e>"
        };
        o.item(
            &format!("{name}#title"),
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>{title_cats}</hlfl:elem>",
                esc(title)
            ),
        );
    }
}

fn title_of<'f>(form: &'f Form, name: &str) -> Result<&'f str, String> {
    form.titles
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, t)| t.as_str())
        .ok_or_else(|| format!("the title of the field {name}"))
}

fn context_menu(o: &mut Out, n: Node) {
    for p in lf_all(n, "predefined") {
        for c in p.children().filter(|c| {
            c.has_tag_name((NS_LF, "contextMenuRef")) || c.has_tag_name((NS_LF, "contextMenu"))
        }) {
            let m = c.attribute("name").unwrap_or_default();
            o.item(
                m,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m)
                ),
            );
        }
    }
}

fn context_menu_name<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| {
            c.has_tag_name((NS_LF, "contextMenuRef")) || c.has_tag_name((NS_LF, "contextMenu"))
        })
        .and_then(|c| c.attribute("name"))
}

fn desc_attribute_is_untyped(desc: Option<&DescIndex<'_>>, n: Node) -> bool {
    let Some(desc) = desc else {
        return false;
    };
    let name = n.attribute("name").unwrap_or_default();
    let prop = lf(n, "propName")
        .and_then(|p| p.text())
        .map(str::to_string)
        .or_else(|| desc_prop(Some(desc), name, "DataPath"));
    let Some(prop) = prop.filter(|p| !p.trim().is_empty()) else {
        return false;
    };
    if prop.contains('.') {
        return false;
    }
    let Some(attr) = desc
        .attr_by_folded
        .get(&bsl_prim::fold_name(&prop))
        .copied()
    else {
        return false;
    };
    match attr.children().find(|c| c.tag_name().name() == "Type") {
        None => true,
        Some(ty) => !ty
            .children()
            .any(|c| matches!(c.tag_name().name(), "Type" | "TypeSet")),
    }
}

fn field(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let orig_kind = n.attribute("kind").unwrap_or_default();
    let prop = lf(n, "propName").and_then(|p| p.text()).unwrap_or_default();
    let has_tdp = field_has_tdp(n);
    if !has_tdp && field_is_current_data(o.desc, n) {
        return Ok(());
    }
    if field_is_non_edit_composite_uuid(n) && orig_kind != "Default" {
        return Ok(());
    }
    let total = total_number(form, o.desc, n);
    let formatted = formatted_string(n)
        || lf(n, "tdp").is_none()
            && desc_attribute_type(o.desc, n).is_some_and(|t| t.ends_with(":FormattedString"));
    let multi_val = orig_kind == "InputField"
        && lf(n, "inputData")
            .and_then(|d| lf(d, "multipleValueDataPath"))
            .is_some();
    let has_dp = field_has_data_path(o.desc, n);
    let (kind, converted, t) = match (field_type(n), total) {
        _ if formatted || multi_val => (orig_kind, false, FieldType::String(0)),
        (Ok(FieldType::Uuid), _) => ("LabelField", orig_kind != "LabelField", FieldType::Uuid),
        (Ok(FieldType::CompositeWithUuid), _)
            if orig_kind != "InputField" && orig_kind != "LabelField" =>
        {
            ("InputField", true, FieldType::CompositeWithUuid)
        }
        (Ok(FieldType::Any), _) if !has_dp => (
            "LabelField",
            orig_kind != "LabelField",
            FieldType::NoDataPath,
        ),
        (Ok(FieldType::Any), _) if orig_kind != "InputField" && orig_kind != "LabelField" => {
            ("InputField", true, FieldType::Any)
        }
        (Ok(t), _) => (orig_kind, false, t),
        (Err(_), Some(q)) => (orig_kind, false, FieldType::Number(q.digits, q.fraction)),
        (Err(_), None) if !has_tdp => {
            if !has_dp {
                (
                    "LabelField",
                    orig_kind != "LabelField",
                    FieldType::NoDataPath,
                )
            } else if orig_kind == "LabelField" {
                ("LabelField", false, FieldType::Any)
            } else {
                ("InputField", orig_kind != "InputField", FieldType::Any)
            }
        }
        (Err(e), None) => return Err(e),
    };
    let is_v85 = is_v85_iface(form.cfg);
    let compat = super::session::compat_code(form.cfg);
    let attribute = data_attribute(form, o.desc, n);
    let multi_line =
        attribute.is_some_and(|a| matches!(a.prop("MultiLine"), Some(Value::Bool(true))));
    let title = match column_title(form, o.desc, n, name) {
        Ok(t) => t,
        Err(_) if untitled(o, n) || matches!(t, FieldType::NoDataPath | FieldType::Any) => {
            String::new()
        }
        Err(e) => return Err(e),
    };
    let title = title.as_str();
    let wraps = title.contains(' ');
    let n_esc = esc(name);
    let orig_input = (!converted).then(|| lf(n, "inputData")).flatten();
    let orig_text_data = (!converted).then(|| lf(n, "textData")).flatten();
    let untyped_any_look: String;
    let element = match (kind, &t) {
        ("CheckBoxField", FieldType::Boolean) => {
            match lf(n, "checkData").and_then(|d| d.attribute("checkBoxType")) {
                Some("Switcher") => "<hlfl:elem xsi:type=\"hlfl:Switcher\">".to_string(),
                None | Some("Auto") | Some("CheckBox") => {
                    "<hlfl:elem xsi:type=\"hlfl:CheckBox\">".to_string()
                }
                Some(k) => {
                    return Err(format!(
                        "the layout of the check box {name} of the kind {k}"
                    ));
                }
            }
        }
        ("CheckBoxField", FieldType::Number(..)) if lf(n, "checkData").is_none() => {
            "<hlfl:elem xsi:type=\"hlfl:CheckBox\">".to_string()
        }
        ("CheckBoxField", FieldType::Number(..)) => {
            let data = lf(n, "checkData");
            if data.and_then(|d| d.attribute("threeState")) != Some("true")
                || data.is_some_and(|d| d.attributes().count() != 1)
            {
                return Err(format!(
                    "the layout of the check box {name} of a number not of three states"
                ));
            }
            "<hlfl:elem xsi:type=\"hlfl:CheckBox\" threeState=\"true\">".to_string()
        }
        ("InputField", _) => {
            let ref_look = if t == FieldType::Ref {
                ref_attrs(form, o.desc, n, prop.ends_with(".PARENT"))
            } else {
                String::new()
            };
            let number_look: String;
            let composite_look: String;
            let attrs = match &t {
                FieldType::ValueListOrPrimitive => {
                    return Err(format!(
                        "the layout of an input field of a list of values or a primitive value ({name})"
                    ));
                }
                FieldType::String(_) if multi_val => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" buttonsCount=\"1\""
                }
                FieldType::String(_) if prop.ends_with(".CODE") || prop.ends_with(".NUMBER") => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" warningOnEditMode=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) if prop.ends_with(".DESCRIPTION") => {
                    "choiceBtnRepresentation=\"ShowInInputField\" autoChoice=\"true\" autoMark=\"true\" quickChoice=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) if o.desc.is_some_and(|d| d.is_variant_appearance(prop)) => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::Number(..) => {
                    number_look = format!(
                        "{}choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\"{} quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\"",
                        if attribute.is_some_and(|a| matches!(
                            a.prop("MarkNegatives"),
                            Some(Value::Bool(true))
                        )) {
                            "markNegatives=\"true\" "
                        } else {
                            ""
                        },
                        if attribute.is_some_and(checks_filling) {
                            " autoChoice=\"true\" autoMark=\"true\""
                        } else {
                            ""
                        }
                    );
                    number_look.as_str()
                }
                FieldType::Date => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" format=\"DLF=D\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::DateTime if prop.ends_with(".DATE") => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" autoChoice=\"true\" format=\"DLF=DT\" \
autoMark=\"true\" quickChoice=\"true\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::DateTime | FieldType::PeriodBound => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" format=\"DLF=DT\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Ref => ref_look.as_str(),
                FieldType::Enum if composer_type(n) => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Enum => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInDropList\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"true\" buttonsCount=\"1\""
                }
                FieldType::ValueList if n.attribute("org") == Some("AddedFromContext") => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" choice=\"Items\" buttonsCount=\"1\" mobileTextEdit=\"false\""
                }
                FieldType::ValueList => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" clearBtn=\"true\" \
quickChoice=\"auto\" finalQuickChoice=\"false\" choice=\"Items\" enableCreateButton=\"false\" \
buttonsCount=\"2\" mobileTextEdit=\"false\""
                }
                FieldType::TypeDescription => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::StandardPeriod => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Characteristic => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" buttonsCount=\"1\" \
mobileTextEdit=\"false\""
                }
                FieldType::CompositeRef => {
                    let required = prop.ends_with(".OWNER")
                        || attribute.is_some_and(checks_filling)
                        || lf(n, "inputData").and_then(|d| d.attribute("autoMark")) == Some("true");
                    composite_look = format!(
                        "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\"{} quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\"{} \
choiceHistory=\"true\" buttonsCount=\"1\" mobileTextEdit=\"false\"",
                        if required {
                            " autoChoice=\"true\" autoMark=\"true\""
                        } else {
                            ""
                        },
                        composite_create_button(form.cfg, n)
                    );
                    composite_look.as_str()
                }
                FieldType::Mixed {
                    format, history, ..
                } => {
                    composite_look = format!(
                        "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\"{} quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\"{}{} buttonsCount=\"1\" \
mobileTextEdit=\"false\"",
                        format.map_or_else(String::new, |f| format!(" format=\"{f}\"")),
                        composite_create_button(form.cfg, n),
                        history.map_or_else(String::new, |h| format!(" choiceHistory=\"{h}\""))
                    );
                    composite_look.as_str()
                }
                FieldType::RefOrString => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" buttonsCount=\"1\" \
mobileTextEdit=\"false\""
                }
                FieldType::ExchangePlanRef => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"true\" buttonsCount=\"1\" mobileTextEdit=\"false\""
                }
                FieldType::AnyRef if reference_types(form.cfg) > 20 => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" searchOnInput=\"Check\" \
buttonsCount=\"1\" mobileTextEdit=\"false\""
                }
                FieldType::AnyRef => {
                    return Err(format!(
                        "the layout of the input field {name} of a reference of any kind of at most 20 types"
                    ));
                }
                FieldType::Boolean if !is_v85 => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Boolean => {
                    return Err(format!(
                        "the layout of an input field of a boolean ({name}) in the interface 8.5"
                    ));
                }
                FieldType::NoDataPath | FieldType::Uuid => "",
                FieldType::CompositeWithUuid => {
                    let tdp = lf(n, "tdp");
                    let has_ts =
                        tdp.is_some_and(|t| t.children().any(|c| c.tag_name().name() == "TypeSet"));
                    let t_list: Vec<String> = tdp
                        .into_iter()
                        .flat_map(|t| t.children())
                        .filter(|c| c.tag_name().name() == "Type")
                        .filter_map(|c| c.text().map(str::to_string))
                        .collect();
                    let choose_type =
                        orig_input.and_then(|d| d.attribute("choiceType")) != Some("false");
                    let choice_btn = if choose_type {
                        "choiceBtn=\"true\" "
                    } else {
                        ""
                    };
                    let choice_attr = if o.platform || compat >= 80314 {
                        " choice=\"Items\""
                    } else {
                        ""
                    };
                    let search_attr = if has_ts {
                        " searchOnInput=\"Check\""
                    } else {
                        ""
                    };
                    let enable_create = resolve_table_column_create_button(
                        form.cfg,
                        &t_list,
                        has_ts,
                        tri_attr(orig_input, "createBtn"),
                        attribute,
                    );
                    let create_attr = match enable_create {
                        Tri::False => " enableCreateButton=\"false\"",
                        Tri::True => " enableCreateButton=\"true\"",
                        Tri::Auto => "",
                    };
                    let has_hist_ref = has_ts
                        || t_list.iter().any(|ty| {
                            applied_ref_object(form.cfg, ty).is_some_and(|(_, obj)| {
                                md_text_prop(obj, "ChoiceHistoryOnInput") != Some("DontUse")
                            })
                        });
                    let hist_attr = if !has_hist_ref
                        || attribute.is_some_and(|a| {
                            matches!(a.prop("ChoiceHistoryOnInput"), Some(Value::Text(t)) if t == "DontUse")
                        }) {
                        " choiceHistory=\"false\""
                    } else {
                        ""
                    };
                    let std_font = if is_v85 {
                        " useStdFontForWidthCalculate=\"true\" useStdFontForMaxWidthCalculate=\"true\""
                    } else {
                        ""
                    };
                    let mut btns = usize::from(choose_type);
                    if compat < 80307 {
                        btns = btns.max(2);
                    }
                    let btns_attr = if btns > 0 {
                        format!(" buttonsCount=\"{btns}\"")
                    } else {
                        String::new()
                    };
                    untyped_any_look = format!(
                        "{choice_btn}choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\"{choice_attr}{search_attr}\
{create_attr}{hist_attr}{std_font}{btns_attr} mobileTextEdit=\"false\""
                    );
                    untyped_any_look.as_str()
                }
                FieldType::Any => {
                    let choice_attr = if o.platform || compat >= 80314 {
                        " choice=\"Items\""
                    } else {
                        ""
                    };
                    let std_font = if is_v85 {
                        " useStdFontForWidthCalculate=\"true\" useStdFontForMaxWidthCalculate=\"true\""
                    } else {
                        ""
                    };
                    untyped_any_look = format!(
                        "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" \
finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\"{choice_attr} searchOnInput=\"Check\" \
enableCreateButton=\"false\"{std_font} mobileTextEdit=\"false\""
                    );
                    untyped_any_look.as_str()
                }
                FieldType::ComposerField => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" clearBtn=\"true\" \
quickChoice=\"true\" choice=\"Items\" enableCreateButton=\"false\" buttonsCount=\"2\" mobileTextEdit=\"false\""
                }
                FieldType::Time if !is_v85 => {
                    "choiceBtnRepresentation=\"ShowInInputField\" format=\"DLF=T\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::Picture | FieldType::Time => {
                    return Err(format!(
                        "the layout of the input field {name} of the type {t:?}"
                    ));
                }
            };
            let mut attrs = if converted {
                attrs.to_string()
            } else {
                input_data_with(n, &t, attrs, is_v85, compat)?
            };
            if !o.platform && buttons_of_82(form.cfg) {
                attrs = reference_buttons_82(&attrs, n, &t, quick_choice_left(form, o.desc, n));
            }
            if multi_line
                && !attrs.contains(" multiLine=")
                && n.attribute("readOnly") != Some("true")
            {
                attrs = attrs.replacen(
                    " enableCreateButton=",
                    " multiLine=\"true\" enableCreateButton=",
                    1,
                );
            }
            let password = attribute
                .and_then(|a| a.prop("PasswordMode"))
                .or_else(|| constant_of(form, o.desc, n).and_then(|k| k.prop("PasswordMode")));
            if matches!(password, Some(Value::Bool(true))) && !attrs.contains("pwd=\"") {
                attrs = format!("pwd=\"true\" {attrs}");
            }
            if attribute.is_some_and(|a| matches!(a.prop("ExtendedEdit"), Some(Value::Bool(true))))
                && !attrs.contains("extended=\"")
            {
                attrs = format!("extended=\"true\" {attrs}");
            }
            if let Some(h) = n.attribute("hAlign") {
                attrs = format!("hAlign=\"{}\" {attrs}", esc(h));
            }
            if multi_val
                && !attrs.contains("useStdFontForMaxWidthCalculate=")
                && desc_prop(o.desc, name, "AutoMaxWidth").as_deref() == Some("false")
            {
                attrs = attrs.replacen(
                    " buttonsCount=",
                    " useStdFontForMaxWidthCalculate=\"true\" buttonsCount=",
                    1,
                );
            }
            let pict = lf(n, "inputData")
                .and_then(|d| lf(d, "pict"))
                .and_then(|p| p.attribute("ref"))
                .and_then(|r| r.split_once(':'))
                .map(|(_, r)| {
                    format!(
                        "<hlfl:pict xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d5p1:{}\"/>",
                        esc(r)
                    )
                })
                .unwrap_or_default();
            let own_width = lf(n, "inputData").and_then(|d| d.attribute("width"));
            if let Some(buttons) = own_width.and_then(packed_width).map(|(_, b)| b)
                && !attrs.contains(" buttonsCount=")
            {
                attrs = attrs.replacen(
                    " mobileTextEdit=",
                    &format!(" buttonsCount=\"{buttons}\" mobileTextEdit="),
                    1,
                );
            } else if o.platform
                && !attrs.contains(" useStdFontForWidthCalculate=")
                && own_width.is_some()
            {
                attrs = attrs.replacen(
                    " useStdFontForMaxWidthCalculate=",
                    " useStdFontForWidthCalculate=\"true\" useStdFontForMaxWidthCalculate=",
                    1,
                );
            }
            format!("<hlfl:elem xsi:type=\"hlfl:TextBox\" {attrs}>{pict}")
        }
        ("LabelField", FieldType::Number(..) | FieldType::Ref | FieldType::Boolean)
        | (
            "LabelField",
            FieldType::String(_)
            | FieldType::Any
            | FieldType::NoDataPath
            | FieldType::Uuid
            | FieldType::CompositeWithUuid
            | FieldType::CompositeRef
            | FieldType::AnyRef
            | FieldType::RefOrString
            | FieldType::Mixed { .. }
            | FieldType::Enum,
        ) => {
            let data = orig_text_data;
            let reference = matches!(
                t,
                FieldType::Ref
                    | FieldType::CompositeRef
                    | FieldType::AnyRef
                    | FieldType::RefOrString
                    | FieldType::Mixed { .. }
            );
            let has = |a: &str| data.and_then(|d| d.attribute(a));
            let mut e = String::from("<hlfl:elem xsi:type=\"hlfl:Label\"");
            if let Some(h) = n.attribute("hAlign") {
                e.push_str(&format!(" hAlign=\"{}\"", esc(h)));
            }
            e.push_str(" vAlign=\"Auto\"");
            let of_date = match t {
                FieldType::Mixed { format, .. } => format,
                _ => None,
            };
            e.push_str(&label_marks(data, has("format").or(of_date)));
            if formatted {
                e.push_str(" formatted=\"true\"");
            }
            let is_untyped_label = matches!(
                t,
                FieldType::Any
                    | FieldType::NoDataPath
                    | FieldType::Uuid
                    | FieldType::CompositeWithUuid
            );
            if (is_v85 && is_untyped_label)
                || (matches!(
                    t,
                    FieldType::String(_)
                        | FieldType::Any
                        | FieldType::NoDataPath
                        | FieldType::Uuid
                        | FieldType::CompositeWithUuid
                        | FieldType::Enum
                        | FieldType::Number(..)
                ) || reference)
                    && has("width").is_some()
            {
                e.push_str(" useStdFontForWidthCalculate=\"true\"");
            }
            if (is_v85 && is_untyped_label) || has("autoMaxWidth") == Some("false") {
                e.push_str(" useStdFontForMaxWidthCalculate=\"true\"");
            }
            e.push('>');
            e.push_str(&label_look(data, is_v85));
            for a in data.into_iter().flat_map(|d| d.attributes()) {
                let string = matches!(
                    t,
                    FieldType::String(_)
                        | FieldType::Any
                        | FieldType::NoDataPath
                        | FieldType::Uuid
                        | FieldType::CompositeWithUuid
                        | FieldType::Enum
                );
                let known = match a.name() {
                    "clearEvents" | "horStretch" | "verStretch" | "autoMaxWidth" | "maxWidth"
                    | "format" | "hyper" | "markNeg" => true,
                    "width" => string || reference || matches!(t, FieldType::Number(..)),
                    "rowsCount" => string || reference,
                    _ => false,
                };
                if !known {
                    return Err(format!("the layout of the label {name} with {}", a.name()));
                }
            }
            e
        }
        ("LabelField", FieldType::Date | FieldType::DateTime | FieldType::Time) => {
            let data = lf(n, "textData");
            let own = data.and_then(|d| d.attribute("format"));
            if desc_prop(o.desc, name, "Format").is_some() && own.is_none() {
                return Err(format!(
                    "the layout of the label {name} of a date with its own format not in its text data"
                ));
            }
            let mut e = String::from("<hlfl:elem xsi:type=\"hlfl:Label\"");
            if let Some(h) = n.attribute("hAlign") {
                e.push_str(&format!(" hAlign=\"{}\"", esc(h)));
            }
            e.push_str(" vAlign=\"Auto\"");
            let by_type = match t {
                FieldType::Date => "DLF=D",
                FieldType::Time => "DLF=T",
                _ => "DLF=DT",
            };
            e.push_str(&label_marks(data, own.or(Some(by_type))));
            if data.and_then(|d| d.attribute("width")).is_some() {
                e.push_str(" useStdFontForWidthCalculate=\"true\"");
            }
            if data.and_then(|d| d.attribute("autoMaxWidth")) == Some("false") {
                e.push_str(" useStdFontForMaxWidthCalculate=\"true\"");
            }
            e.push('>');
            e.push_str(&label_look(data, is_v85));
            for a in data.into_iter().flat_map(|d| d.attributes()) {
                if !matches!(
                    a.name(),
                    "clearEvents"
                        | "horStretch"
                        | "verStretch"
                        | "autoMaxWidth"
                        | "maxWidth"
                        | "width"
                        | "format"
                        | "hyper"
                        | "markNeg"
                ) {
                    return Err(format!("the layout of the label {name} with {}", a.name()));
                }
            }
            e
        }
        ("ProgressBarField", FieldType::Number(..)) => {
            let percent =
                lf(n, "progressBarData").and_then(|d| d.attribute("showPercent")) == Some("true");
            format!(
                "<hlfl:elem xsi:type=\"hlfl:ProgressBar\"{}>",
                if percent { " showPercent=\"true\"" } else { "" }
            )
        }
        ("TrackBarField", FieldType::Number(..)) if o.platform => {
            let mut e = String::from("<hlfl:elem xsi:type=\"hlfl:TrackBar\"");
            for a in lf(n, "trackBarData")
                .into_iter()
                .flat_map(|d| d.attributes())
            {
                let attr = match a.name() {
                    "width" | "height" => continue,
                    "minVal" => "minValue",
                    "maxVal" => "maxValue",
                    "step" => "step",
                    "pageSize" => "page",
                    "markingStep" => "markingStep",
                    "marking" => "marking",
                    other => {
                        return Err(format!("the layout of the track bar {name} with {other}"));
                    }
                };
                e.push_str(&format!(" {attr}=\"{}\"", esc(a.value())));
            }
            e.push('>');
            e
        }
        _ => return Err(format!("the layout of a field {kind} ({name})")),
    };
    let track = lf(n, "trackBarData").filter(|_| kind == "TrackBarField");
    let progress = kind == "ProgressBarField" || track.is_some();
    let min_val = lf(n, "inputData")
        .and_then(|d| lf(d, "minVal"))
        .and_then(|m| {
            let ty = m.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))?;
            let val = m.text()?;
            Some(format!(
                "<hlfl:minValue xsi:type=\"{}\">{}</hlfl:minValue>",
                esc(ty),
                esc(val)
            ))
        })
        .unwrap_or_default();
    let border = lf(n, "inputData").map(colors).unwrap_or_default();
    let by_button = n.attribute("tooltipRepres") == Some("Button")
        && !is_v85_iface(form.cfg)
        && !is_v82_iface(form.cfg)
        && !o.platform
        && lf(n, "tooltip")
            .and_then(|t| t.text())
            .is_none_or(str::is_empty)
        && lf_all(n, "predefined").flat_map(|p| p.children()).any(|c| {
            c.has_tag_name((NS_LF, "extTooltipRef")) || c.has_tag_name((NS_LF, "extTooltip"))
        });
    let tooltip = field_tooltip(form, o.desc, n)
        .filter(|_| !by_button)
        .or_else(|| {
            n.attribute("tooltipRepres")
                .is_none()
                .then(|| lf(n, "tooltip").and_then(|t| t.text()).map(str::to_string))
                .flatten()
        })
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
        .unwrap_or_default();
    let own_tooltip = if o.platform && kind == "CheckBoxField" {
        ""
    } else {
        tooltip.as_str()
    };
    let element = match element.split_once('>') {
        Some((tag, look)) if tag.contains("\"hlfl:Label\"") => {
            format!("{tag}>{own_tooltip}{look}{min_val}{border}")
        }
        _ => format!("{element}{min_val}{border}{own_tooltip}"),
    };
    let input = orig_input;
    let stretch = stretches(&t)
        || (kind == "InputField"
            && !is_v85
            && compat >= 80310
            && input.and_then(|d| d.attribute("listChoice")) == Some("true"));
    let text_data = orig_text_data;
    let v85_no_multiline = is_v85
        && kind == "InputField"
        && (input.and_then(|d| d.attribute("psw")) == Some("true")
            || input.and_then(|d| d.attribute("listChoice")) == Some("true")
            || !matches!(t, FieldType::String(_)));
    let rows_count = if v85_no_multiline {
        None
    } else {
        input
            .or(text_data)
            .and_then(|d| d.attribute("rowsCount"))
            .filter(|r| *r != "0")
            .or(
                (input.and_then(|d| d.attribute("mlt")) == Some("true")).then_some(if is_v85 {
                    "3"
                } else {
                    "2"
                }),
            )
            .or((multi_line && matches!(t, FieldType::String(_))).then_some("3"))
    };
    let ver_fixed = input.or(text_data).and_then(|d| d.attribute("verStretch")) == Some("false")
        || (o.platform && rows_count == Some("1"));
    let place = if untitled(o, n) || title.is_empty() {
        None
    } else {
        Some(match n.attribute("titleLocation") {
            Some("Top") => "Top",
            Some("Left") => "Left",
            Some("Right") => "Right",
            _ => "Auto",
        })
    };
    let is_v85_field = is_v85_iface(form.cfg);
    let has_tooltip_text = lf(n, "tooltip")
        .and_then(|t| t.text())
        .is_some_and(|t| !t.is_empty());
    let data_tooltip = field_tooltip(form, o.desc, n).filter(|t| !t.is_empty() && by_button);
    let tooltip_repres = n.attribute("tooltipRepres").filter(|r| {
        !matches!(*r, "None" | "Auto" | "Balloon") && (has_tooltip_text || data_tooltip.is_some())
    });
    if let Some(r) = tooltip_repres.filter(|r| {
        !matches!(
            *r,
            "Button" | "ShowAuto" | "ShowTop" | "ShowLeft" | "ShowBottom" | "ShowRight"
        )
    }) {
        return Err(format!(
            "the layout of the field {name} with its tooltip {r}"
        ));
    }
    let ext_plcm = match tooltip_repres {
        None => None,
        Some("Button") => Some("Right"),
        Some("ShowRight") => Some("Right"),
        Some("ShowBottom") => Some("Bottom"),
        Some("ShowTop") => Some(if is_v85_field { "Bottom" } else { "Top" }),
        Some("ShowLeft") => Some(if is_v85_field { "Bottom" } else { "Left" }),
        Some("ShowAuto") => Some(if is_v85_field { "Bottom" } else { "Auto" }),
        Some(_) => None,
    };
    let hor_attr = input.or(text_data).and_then(|d| d.attribute("horStretch"));
    let ctrl_hor = match hor_attr {
        Some("false") => false,
        Some("true") => true,
        _ => stretch,
    };
    let title_hor = place.is_some() && wraps && !composer_type(n);
    let ext_hor = matches!(
        tooltip_repres,
        Some("ShowAuto" | "ShowTop" | "ShowLeft" | "ShowBottom" | "ShowRight")
    );
    let group_fe = if rows_count.is_some() && !ver_fixed {
        "<hlfl:fe stretch=\"Any\"/>"
    } else if ctrl_hor || title_hor || ext_hor || progress || rows_count.is_some() {
        "<hlfl:fe stretch=\"Hor\"/>"
    } else {
        ""
    };
    let disabled = n.attribute("enabled") == Some("false");
    let rich_enabled = if disabled { " enabled=\"false\"" } else { "" };
    let child_enabled = if disabled {
        " enabled=\"false\" groupEnabled=\"false\""
    } else {
        ""
    };
    let mut read_only_attr = String::new();
    if (matches!(kind, "InputField" | "CheckBoxField")
        && (n.attribute("readOnly") == Some("true") || of_other_data(form, o.desc, n)))
        || o.readonly.contains(name)
    {
        read_only_attr.push_str(" readOnly=\"true\"");
    }
    if kind != "LabelField"
        && n.ancestors()
            .skip(1)
            .any(|a| a.has_tag_name((NS_LF, "group")) && a.attribute("readOnly") == Some("true"))
    {
        read_only_attr.push_str(" groupReadOnly=\"true\"");
    }
    o.item(
        &format!("{name}#richGroup"),
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}{}><hlfl:e formItem=\"{n_esc}\"{rich_enabled}/>{group_fe}</hlfl:elem>",
            place.map(|p| format!(" titlePlcm=\"{p}\"")).unwrap_or_default(),
            ext_plcm
                .map(|p| format!(" extTooltipPlcm=\"{p}\""))
                .unwrap_or_default()
        ),
    );
    match tooltip_repres {
        Some("Button") => ext_tooltip_button_of(o, n, data_tooltip.as_deref(), "", "")?,
        Some(_) => ext_tooltip_right(o, n)?,
        None => {}
    }
    let rows = n
        .attribute("titleRowsCount")
        .map(|r| format!(" minTitleRowsCount=\"{}\"", esc(r)))
        .unwrap_or_default();
    let title_cats = if wraps {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
    } else {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e>"
    };
    if place.is_some() {
        o.item(
            &format!("{name}#title"),
            Some(&format!("{name}#richGroup")),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{rows}>{tooltip}<hlfl:e formItem=\"{n_esc}\"{child_enabled}><hlfl:title>{}</hlfl:title><hlfl:cats>{title_cats}</hlfl:elem>",
                esc(title)
            ),
        );
    }
    let skip = if n.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else if prop.ends_with(".CODE")
        || prop.ends_with(".NUMBER")
        || n.attribute("skipOnInput") == Some("true")
        || (kind == "LabelField"
            && lf(n, "textData").and_then(|d| d.attribute("hyper")) == Some("true"))
    {
        " skip=\"true\""
    } else {
        ""
    };
    let mut cut_to_max = false;
    let fe = match &t {
        FieldType::Boolean if kind != "LabelField" && kind != "InputField" => n
            .attribute("groupHAlign")
            .filter(|_| o.platform)
            .map(|a| format!("<hlfl:fe gridHAlign=\"{}\"/>", esc(a)))
            .unwrap_or_default(),
        _ if track.is_some() => {
            let size =
                |a: &str, d: &str| track.and_then(|t| t.attribute(a)).unwrap_or(d).to_string();
            format!(
                "<hlfl:fe width=\"{}\" minWidth=\"4\" height=\"{}\" minHeight=\"1\" stretch=\"Hor\"/>",
                esc(&size("width", "32")),
                esc(&size("height", "1"))
            )
        }
        _ if progress => {
            "<hlfl:fe width=\"32\" minWidth=\"4\" height=\"1\" minHeight=\"1\" stretch=\"Hor\"/>"
                .to_string()
        }
        _ => {
            let width = match &t {
                FieldType::Ref if kind == "InputField" && !is_v85 => {
                    ref_input_width(form, n, compat)
                }
                FieldType::String(0)
                | FieldType::Ref
                | FieldType::Enum
                | FieldType::ValueList
                | FieldType::TypeDescription
                | FieldType::StandardPeriod
                | FieldType::CompositeRef
                | FieldType::Characteristic
                | FieldType::ExchangePlanRef
                | FieldType::AnyRef
                | FieldType::RefOrString
                | FieldType::ValueListOrPrimitive
                | FieldType::Mixed { .. }
                | FieldType::ComposerField => 15,
                FieldType::Any | FieldType::Uuid | FieldType::CompositeWithUuid => {
                    if is_v85 && ctrl_hor {
                        40
                    } else if compat < 80307 {
                        20
                    } else {
                        15
                    }
                }
                FieldType::NoDataPath => {
                    if is_v85 && ctrl_hor {
                        40
                    } else {
                        4
                    }
                }
                FieldType::Time if !is_v85 => 8,
                FieldType::Picture | FieldType::Time => {
                    return Err(format!("the width of an input field of the type {t:?}"));
                }
                FieldType::String(l) => (*l).min(40),
                FieldType::Number(0, _) => 15,
                FieldType::Number(d, f) if kind == "LabelField" => {
                    let nonneg = number_nonnegative(n)
                        || lf(n, "tdp").is_none() && total.is_some_and(|q| q.nonnegative);
                    table_column_number_width(*d, *f, nonneg, 15).min(40)
                }
                FieldType::Number(d, f) => {
                    table_column_number_width(*d, *f, number_nonnegative(n), 15).min(40)
                }
                FieldType::Date => 9,
                FieldType::DateTime | FieldType::PeriodBound => 15,
                FieldType::Boolean => 10,
            };
            let own_width = input
                .or(text_data)
                .and_then(|d| d.attribute("width"))
                .and_then(|w| packed_width(w).map(|(w, _)| w).or_else(|| w.parse().ok()));
            let auto_max = input
                .or(text_data)
                .and_then(|d| d.attribute("autoMaxWidth"))
                != Some("false")
                && !(multi_val
                    && desc_prop(o.desc, name, "AutoMaxWidth").as_deref() == Some("false"));
            let own_max = input
                .or(text_data)
                .and_then(|d| d.attribute("maxWidth"))
                .and_then(|m| m.parse::<u32>().ok())
                .filter(|m| !auto_max && *m > 0);
            let width = match (own_width, own_max) {
                (Some(w), _) => w,
                (None, Some(m)) if m < width => {
                    cut_to_max = true;
                    m
                }
                (None, _) => width,
            };
            if kind == "InputField"
                && auto_max
                && own_width.is_none()
                && matches!(&t, FieldType::String(l) if *l > 40)
            {
                cut_to_max = true;
            }
            let min_attr = match &t {
                FieldType::Any
                | FieldType::NoDataPath
                | FieldType::Uuid
                | FieldType::CompositeWithUuid
                    if is_v85 && ctrl_hor =>
                {
                    String::new()
                }
                FieldType::NoDataPath => format!(" minWidth=\"{}\"", width.min(4)),
                FieldType::Uuid | FieldType::CompositeWithUuid | FieldType::Number(..) => {
                    format!(" minWidth=\"{}\"", width.min(6))
                }
                _ if o.platform => format!(" minWidth=\"{}\"", width.min(6)),
                _ => " minWidth=\"6\"".to_string(),
            };
            let max = match own_max {
                Some(m) => format!(" maxWidth=\"{m}\""),
                None if !auto_max => String::new(),
                None => " maxWidth=\"40\"".to_string(),
            };
            let max_h = if input.and_then(|d| d.attribute("autoMaxHeight")) == Some("false") {
                input
                    .and_then(|d| d.attribute("maxHeight"))
                    .and_then(|m| m.parse::<u32>().ok())
                    .filter(|&m| m > 0)
                    .map(|m| format!(" maxHeight=\"{m}\""))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let min_h = if is_v85 && element.contains(" multiLine=\"true\"") {
                "3"
            } else {
                "1"
            };
            let hor_stretch_attr = input.and_then(|d| d.attribute("horStretch")).or(text_data
                .and_then(|d| d.attribute("horStretch"))
                .filter(|h| *h == "false"));
            let ver_stretch_attr = input.and_then(|d| d.attribute("verStretch"));
            let fe_stretch =
                if rows_count.is_some() && !ver_fixed && hor_stretch_attr != Some("false") {
                    " stretch=\"Any\""
                } else if ver_stretch_attr == Some("true") && hor_stretch_attr == Some("false") {
                    " stretch=\"Ver\""
                } else if (rows_count.is_some() && hor_stretch_attr != Some("false"))
                    || (stretch && hor_stretch_attr != Some("false"))
                    || hor_stretch_attr == Some("true")
                    || text_data.and_then(|d| d.attribute("horStretch")) == Some("true")
                {
                    " stretch=\"Hor\""
                } else {
                    ""
                };
            format!(
                "<hlfl:fe width=\"{width}\"{min_attr}{max} height=\"{}\" minHeight=\"{min_h}\"{max_h}{fe_stretch}/>",
                rows_count.unwrap_or("1"),
            )
        }
    };
    let element = match attr_of(&element, "buttonsCount").map(str::to_string) {
        Some(b) if cut_to_max => element.replacen(&format!(" buttonsCount=\"{b}\""), "", 1),
        _ => element,
    };
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&format!("{name}#richGroup")),
        &format!(
            "{element}<hlfl:e formItem=\"{n_esc}\"{child_enabled}{read_only_attr}{skip}><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
{}</hlfl:cats></hlfl:e>{fe}<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            if kind == "LabelField" {
                "<hlfl:item>AmpersandIsData</hlfl:item>"
            } else {
                ""
            },
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn ext_tooltip_right(o: &mut Out, n: Node) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let tip = shown_ext_tooltip(n, Some("ShowRight"))?.ok_or_else(|| {
        format!("the layout of the field {name} with its tooltip on the right without it")
    })?;
    tip.write(o, &format!("{name}#richGroup"), false);
    Ok(())
}

fn ext_tooltip_button_of(
    o: &mut Out,
    n: Node,
    of_data: Option<&str>,
    state: &str,
    tip_state: &str,
) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let tip_node = lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| {
            c.has_tag_name((NS_LF, "extTooltipRef")) || c.has_tag_name((NS_LF, "extTooltip"))
        });
    let tip = tip_node
        .and_then(|c| c.attribute("name"))
        .ok_or_else(|| format!("the layout of the field {name} without its extended tooltip"))?;
    let text = tip_node
        .and_then(|t| lf(t, "title"))
        .and_then(|t| lf(t, "str"))
        .and_then(|t| t.text())
        .filter(|t| !t.is_empty())
        .or_else(|| lf(n, "tooltip").and_then(|t| t.text()))
        .or(of_data)
        .ok_or_else(|| {
            format!("the layout of the field {name} with a tooltip button without a tooltip")
        })?;
    let (n_esc, t_esc, tip_esc) = (esc(name), esc(text), esc(tip));
    let rich = format!("{name}#richGroup");
    let panel = format!("{name}#extTooltipPnl");
    o.item(
        &format!("{name}#extTooltipBtn"),
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\"><hlfl:pic url=\"v8res://core/tooltip.zip\"/><hlfl:hoverPic \
url=\"v8res://core/tooltiph.zip\"/><hlfl:extTooltip>{t_esc}</hlfl:extTooltip><hlfl:e formItem=\"{n_esc}\"{state} skip=\"true\">\
<hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>Anchor</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe \
anchorName=\"{n_esc}#extTooltip\"/></hlfl:elem>"
        ),
    );
    o.item(
        &panel,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\" apr=\"ExtTooltip\"><hlfl:e formItem=\"{n_esc}\"{state}><hlfl:cats>\
<hlfl:item>ExtTooltip</hlfl:item><hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe anchorName=\"{n_esc}#extTooltip\" layerNumber=\"1\"/><hlfl:fg grouping=\"AlwaysHorizontal\" \
horizontalSpacing=\"None\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    let tip_rich = format!("{tip}#richGroup");
    o.item(
        &tip_rich,
        Some(&panel),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{tip_esc}\"{tip_state}><hlfl:cats><hlfl:item>ExtTooltip\
</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    o.item(
        tip,
        Some(&tip_rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{tip_esc}\"{tip_state}><hlfl:title>{t_esc}</hlfl:title><hlfl:cats>\
<hlfl:item>ExtTooltip</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe \
stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    o.item(
        &format!("{name}#extTooltipPnlCloseBtn"),
        Some(&panel),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\" pictureSize=\"AutoSizeIgnoreScale\"><hlfl:tooltip>Закрыть\
</hlfl:tooltip><hlfl:pic url=\"v8res://core/CloseMedium.zip\"/><hlfl:hoverPic url=\"v8res://core/CloseMedium_Hover.zip\"/>\
<hlfl:e formItem=\"{n_esc}\"{state} skip=\"true\"><hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>CloseBtnImage</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe gridHAlign=\"Right\" gridVAlign=\"Top\"/></hlfl:elem>"
        ),
    );
    Ok(())
}

fn ref_attrs(form: &Form, desc: Option<&DescIndex<'_>>, n: Node, parent: bool) -> String {
    let ty = lf(n, "tdp")
        .and_then(|t| t.children().find(|c| c.tag_name().name() == "Type"))
        .and_then(|t| t.text())
        .unwrap_or_default();
    let target = applied_ref_object(form.cfg, ty);
    let text = |p: &str| target.and_then(|(_, o)| md_text_prop(o, p));
    let quick = target.is_some_and(|(kind, o)| matches!(applied_ref_qc_mode(kind, ty, o), 1 | 3));
    let route_point = ty
        .split_once(':')
        .map_or(ty, |(_, r)| r)
        .starts_with("BusinessProcessRoutePointRef.");
    let background = !route_point && text("ChoiceDataGetModeOnInputByString") == Some("Background");
    let create = text("CreateOnInput") != Some("DontUse");
    let required = data_object(form, desc, n).is_some_and(|(o, field)| {
        let own = o.children.iter().find(|a| {
            matches!(
                a.tag,
                ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
            ) && bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&field)
        });
        matches!(own.and_then(|a| a.prop("FillChecking")), Some(Value::Text(t)) if t == "ShowError")
    });
    let mut out = String::from(
        "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInDropList\" openBtn=\"true\"",
    );
    if required {
        out.push_str(" autoChoice=\"true\" autoMark=\"true\"");
    }
    if quick {
        out.push_str(" quickChoice=\"true\"");
    }
    if background {
        out.push_str(" inputByStringChoiceDataGetMode=\"Background\"");
    }
    let choice_val: Option<&str> = if parent {
        Some("Folders")
    } else if let Some(attr) = data_attribute(form, desc, n) {
        match attr.prop("ChoiceFoldersAndItems") {
            Some(Value::Text(t)) if t == "Folders" => Some("Folders"),
            Some(Value::Text(t)) if t == "FoldersAndItems" => None,
            _ => Some("Items"),
        }
    } else if lf(n, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.contains('.'))
        && data_object(form, desc, n).is_some()
    {
        Some("Items")
    } else if super::session::compat_code(form.cfg) < 80314 {
        None
    } else {
        Some("Items")
    };
    if let Some(c) = choice_val {
        out.push_str(&format!(" choice=\"{c}\""));
    }
    out.push_str(&format!(
        " enableCreateButton=\"{create}\" choiceHistory=\"true\" buttonsCount=\"2\"{}",
        if quick {
            ""
        } else {
            " mobileTextEdit=\"false\""
        }
    ));
    out
}

fn strip_xml_attr(attrs: &str, name: &str) -> String {
    let padded = format!(" {attrs}");
    let needle = format!(" {name}=\"");
    let Some(start) = padded.find(&needle) else {
        return attrs.to_string();
    };
    let val_start = start + needle.len();
    let Some(rel_end) = padded[val_start..].find('"') else {
        return attrs.to_string();
    };
    let end = val_start + rel_end + 1;
    let mut res = String::with_capacity(padded.len());
    res.push_str(&padded[..start]);
    res.push_str(&padded[end..]);
    res.trim_start().to_string()
}

fn set_xml_attr(attrs: &str, name: &str, val: &str, anchors: &[&str]) -> String {
    let cleaned = strip_xml_attr(attrs, name);
    let pair = format!("{name}=\"{}\"", esc(val));
    let padded = format!(" {cleaned}");
    for anchor in anchors {
        let needle = format!(" {anchor}=\"");
        if let Some(pos) = padded.find(&needle) {
            let mut res = String::with_capacity(padded.len() + pair.len() + 1);
            res.push_str(&padded[..pos]);
            res.push(' ');
            res.push_str(&pair);
            res.push_str(&padded[pos..]);
            return res.trim_start().to_string();
        }
    }
    if cleaned.is_empty() {
        pair
    } else {
        format!("{cleaned} {pair}")
    }
}

fn recount_textbox_buttons(
    attrs: &str,
    is_v85: bool,
    compat: u32,
    own_width: bool,
    composite_or_non_num_str: bool,
) -> String {
    let padded = format!(" {attrs}");
    let has = |k: &str, v: &str| attr_of(&padded, k) == Some(v);
    let mut btns: u32 = 0;
    if has("choiceListBtn", "true") {
        btns += 1;
    }
    if has("dropListBtn", "true") {
        btns += 1;
    }
    if has("choiceBtn", "true")
        && attr_of(&padded, "choiceBtnRepresentation") != Some("ShowInDropList")
    {
        btns += 1;
    }
    if has("clearBtn", "true") {
        btns += 1;
    }
    if has("spinBtn", "true") {
        btns += if is_v85 { 2 } else { 1 };
    }
    if has("openBtn", "true") {
        btns += 1;
    }
    if is_v85 && has("warningOnEditMode", "true") {
        btns += 1;
    }
    if compat < 80307 {
        if own_width {
            btns = 0;
        } else {
            btns = btns.max(if composite_or_non_num_str { 2 } else { 1 });
        }
    }
    let cleaned = strip_xml_attr(attrs, "buttonsCount");
    if btns == 0 {
        cleaned
    } else {
        set_xml_attr(
            &cleaned,
            "buttonsCount",
            &btns.to_string(),
            &[
                "mobileTextEdit",
                "dropListTooltip",
                "choiceButtonTitle",
                "multipleValuePictureSize",
                "additionalCommands",
            ],
        )
    }
}

fn read_only_above(n: Node) -> bool {
    n.ancestors()
        .filter(|a| a.parent().is_some_and(|p| p.is_element()))
        .any(|a| a.attribute("readOnly") == Some("true"))
}

fn input_data_with(
    n: Node,
    t: &FieldType,
    attrs: &str,
    is_v85: bool,
    compat: u32,
) -> Result<String, String> {
    let name = n.attribute("name").unwrap_or_default();
    let Some(d) = lf(n, "inputData") else {
        return Ok(attrs.to_string());
    };
    let editable = !read_only_above(n);
    let mut out = attrs.to_string();
    let ge_833 = compat >= 80303;
    let is_final_qc_false = out.contains("finalQuickChoice=\"false\"");
    let is_primitive_qc3 = matches!(
        t,
        FieldType::String(_)
            | FieldType::Number(..)
            | FieldType::Date
            | FieldType::Time
            | FieldType::DateTime
            | FieldType::PeriodBound
            | FieldType::StandardPeriod
            | FieldType::TypeDescription
            | FieldType::ComposerField
            | FieldType::Boolean
    );
    let is_composite_type = matches!(
        t,
        FieldType::AnyRef
            | FieldType::Characteristic
            | FieldType::CompositeRef
            | FieldType::RefOrString
            | FieldType::ExchangePlanRef
            | FieldType::Mixed { .. }
            | FieldType::CompositeWithUuid
    );
    let has_packed_width = d.attribute("width").and_then(packed_width).is_some();

    const AFTER_CHOICE_REP: &[&str] = &[
        "timeChoiceMode",
        "clearBtn",
        "spinBtn",
        "openBtn",
        "mask",
        "listChoiceMode",
        "choiceListHeight",
        "choiceListMinWidth",
        "autoChoice",
        "choiceMode",
        "format",
        "autoMark",
        "quickChoice",
        "finalQuickChoice",
        "inputByStringChoiceDataGetMode",
        "finalInputByStringChoiceDataGetMode",
        "choice",
        "textEdit",
        "multiLine",
        "warningOnEditMode",
        "searchOnInput",
        "inputHint",
        "enableCreateButton",
        "choiceHistory",
        "useStdFontForWidthCalculate",
        "useStdFontForMaxWidthCalculate",
        "buttonsCount",
        "mobileTextEdit",
    ];
    let after_clear: &[&str] = &AFTER_CHOICE_REP[2..];
    let after_spin: &[&str] = &AFTER_CHOICE_REP[3..];
    let after_open: &[&str] = &AFTER_CHOICE_REP[4..];
    let after_mask: &[&str] = &AFTER_CHOICE_REP[5..];
    let after_list_choice: &[&str] = &AFTER_CHOICE_REP[6..];
    let after_auto_choice: &[&str] = &AFTER_CHOICE_REP[9..];
    let after_format: &[&str] = &AFTER_CHOICE_REP[11..];
    let after_auto_mark: &[&str] = &AFTER_CHOICE_REP[12..];
    let after_choice: &[&str] = &AFTER_CHOICE_REP[17..];
    let after_text_edit: &[&str] = &AFTER_CHOICE_REP[18..];
    let after_search_on_input: &[&str] = &AFTER_CHOICE_REP[21..];
    let after_enable_create: &[&str] = &AFTER_CHOICE_REP[23..];
    let after_use_std_w: &[&str] = &AFTER_CHOICE_REP[25..];
    let after_use_std_max: &[&str] = &AFTER_CHOICE_REP[26..];

    for a in d.attributes() {
        match (a.name(), a.value()) {
            (
                "horStretch"
                | "verStretch"
                | "width"
                | "rowsCount"
                | "autoMaxWidth"
                | "maxWidth"
                | "minWidth"
                | "autoMaxHeight"
                | "maxHeight"
                | "mlt"
                | "format"
                | "inputFormat"
                | "clearEvents"
                | "extendedEditMultipleValues"
                | "multipleValuesHyperlink"
                | "allowInputEmptyMultipleValues"
                | "allowMultipleValuesDuplicates"
                | "multipleValuesTextColor"
                | "multipleValuesBackColor"
                | "multipleValuePictureShape"
                | "showCheckBoxesInDropList"
                | "typeDomainEnabled"
                | "editTextUpdateMode"
                | "choiceHistory"
                | "autoShowClearButtonMode"
                | "autoShowOpenButtonMode"
                | "autoCorrectionOnTextInput"
                | "spellCheckingOnTextInput"
                | "autoCapitalizationOnTextInput"
                | "autofillHint"
                | "specialTextInputMode"
                | "onScreenKeyboardReturnKeyText"
                | "heightControlVariant"
                | "textSize"
                | "incompleteChoice",
                _,
            ) => {}
            ("wrap", "true") => {}
            ("wrap", "false") => {
                out = set_xml_attr(
                    &out,
                    "wrap",
                    "false",
                    &[
                        "pwd",
                        "extended",
                        "markNegatives",
                        "choiceListBtn",
                        "dropListBtn",
                        "choiceBtn",
                        "choiceBtnRepresentation",
                    ],
                );
            }
            ("psw", "true") => {
                out = set_xml_attr(
                    &out,
                    "pwd",
                    "true",
                    &[
                        "extended",
                        "markNegatives",
                        "choiceListBtn",
                        "dropListBtn",
                        "choiceBtn",
                        "choiceBtnRepresentation",
                    ],
                );
            }
            ("psw", "false" | "Auto") => {
                out = strip_xml_attr(&out, "pwd");
            }
            ("extEdit", "true") => {
                out = set_xml_attr(
                    &out,
                    "extended",
                    "true",
                    &[
                        "markNegatives",
                        "choiceListBtn",
                        "dropListBtn",
                        "choiceBtn",
                        "choiceBtnRepresentation",
                    ],
                );
            }
            ("extEdit", "false" | "Auto") => {
                out = strip_xml_attr(&out, "extended");
            }
            ("markNeg", "true") => {
                out = set_xml_attr(
                    &out,
                    "markNegatives",
                    "true",
                    &[
                        "choiceListBtn",
                        "dropListBtn",
                        "choiceBtn",
                        "choiceBtnRepresentation",
                    ],
                );
            }
            ("markNeg", "false" | "Auto") => {
                out = strip_xml_attr(&out, "markNegatives");
            }
            ("choiceListBtn", "false" | "Auto") => {
                out = strip_xml_attr(&out, "choiceListBtn");
            }
            ("choiceListBtn", "true") => {
                if !ge_833 {
                    out = set_xml_attr(
                        &out,
                        "choiceListBtn",
                        "true",
                        &["dropListBtn", "choiceBtn", "choiceBtnRepresentation"],
                    );
                } else {
                    out = set_xml_attr(
                        &out,
                        "dropListBtn",
                        "true",
                        &["choiceBtn", "choiceBtnRepresentation"],
                    );
                }
            }
            ("dropListBtn", "false") => {
                out = strip_xml_attr(&out, "dropListBtn");
            }
            ("dropListBtn", "true") => {
                if ge_833 {
                    out = set_xml_attr(
                        &out,
                        "dropListBtn",
                        "true",
                        &["choiceBtn", "choiceBtnRepresentation"],
                    );
                }
            }
            ("dropListBtn", "Auto") => {}
            ("choiceBtn", "true") if !matches!(t, FieldType::Number(..)) => {
                out = set_xml_attr(&out, "choiceBtn", "true", &["choiceBtnRepresentation"]);
            }
            ("choiceBtn", "false") if !matches!(t, FieldType::Number(..)) => {
                out = strip_xml_attr(&out, "choiceBtn");
            }
            ("choiceBtn", _) => {}
            ("choiceBtnRepresentation", v) if v != "Auto" => {
                if attr_of(&format!(" {out}"), "choiceBtnRepresentation").is_none() {
                    return Err(format!(
                        "the layout of the field {name} without its choice button"
                    ));
                }
                out = set_xml_attr(&out, "choiceBtnRepresentation", v, AFTER_CHOICE_REP);
            }
            ("choiceBtnRepresentation", _) => {}
            ("timeChoiceMode", v) if v != "Auto" => {
                out = set_xml_attr(&out, "timeChoiceMode", v, after_clear);
            }
            ("timeChoiceMode", _) => {}
            ("clearBtn", "true") => {
                out = set_xml_attr(&out, "clearBtn", "true", after_spin);
            }
            ("clearBtn", "false") => {
                out = strip_xml_attr(&out, "clearBtn");
            }
            ("clearBtn", "Auto") => {}
            ("spinBtn", "true") if !matches!(t, FieldType::Number(..)) => {
                out = set_xml_attr(&out, "spinBtn", "true", after_open);
            }
            ("spinBtn", "false" | "Auto") if !matches!(t, FieldType::Number(..)) => {
                out = strip_xml_attr(&out, "spinBtn");
            }
            ("spinBtn", _) => {}
            ("openBtn", "true") => {
                out = set_xml_attr(&out, "openBtn", "true", after_mask);
            }
            ("openBtn", "false") => {
                out = strip_xml_attr(&out, "openBtn");
            }
            ("openBtn", "Auto") => {}
            ("createBtn", "false") => {
                out = set_xml_attr(&out, "enableCreateButton", "false", after_enable_create);
            }
            ("createBtn", "true") => {
                if matches!(t, FieldType::Ref | FieldType::CompositeRef) {
                    out = set_xml_attr(&out, "enableCreateButton", "true", after_enable_create);
                }
            }
            ("createBtn", "Auto") => {}
            ("mask", v) if !v.is_empty() => {
                out = set_xml_attr(&out, "mask", v, after_list_choice);
            }
            ("mask", _) => {}
            ("listChoice", "false") => {
                out = strip_xml_attr(&out, "listChoiceMode");
            }
            ("listChoice", "true") => {
                if ge_833
                    && d.attribute("dropListBtn") != Some("false")
                    && !out.contains("dropListBtn=")
                    && matches!(
                        t,
                        FieldType::Number(..)
                            | FieldType::String(_)
                            | FieldType::Any
                            | FieldType::Date
                            | FieldType::DateTime
                            | FieldType::RefOrString
                    )
                {
                    if matches!(t, FieldType::Date | FieldType::DateTime) {
                        out = strip_xml_attr(&out, "choiceBtn");
                    }
                    out = set_xml_attr(
                        &out,
                        "dropListBtn",
                        "true",
                        &["choiceBtn", "choiceBtnRepresentation"],
                    );
                }
                if attr_of(&format!(" {out}"), "choiceBtnRepresentation").is_none() {
                    return Err(format!(
                        "the layout of the field {name} with its list choice"
                    ));
                }
                out = set_xml_attr(&out, "listChoiceMode", "true", after_list_choice);
            }
            ("choiceListHeight", v) if v != "0" => {
                out = set_xml_attr(&out, "choiceListHeight", v, &AFTER_CHOICE_REP[7..]);
            }
            ("choiceListHeight", _) => {}
            ("choiceListMinWidth", v) if v != "0" && !is_v85 => {
                out = set_xml_attr(&out, "choiceListMinWidth", v, &AFTER_CHOICE_REP[8..]);
            }
            ("choiceListMinWidth", _) => {}
            ("autoChoice", "true") => {
                out = set_xml_attr(&out, "autoChoice", "true", after_auto_choice);
            }
            ("autoChoice", "false") => {
                out = strip_xml_attr(&out, "autoChoice");
                out = strip_xml_attr(&out, "choiceMode");
            }
            ("autoChoice", "Auto") => {}
            ("autoMark", "true") => {
                if d.attribute("autoChoice") != Some("false") {
                    out = set_xml_attr(&out, "autoChoice", "true", after_auto_choice);
                }
                if !is_v85 {
                    out = set_xml_attr(&out, "autoMark", "true", after_auto_mark);
                }
            }
            ("autoMark", "false") => {
                out = strip_xml_attr(&out, "autoMark");
                if d.attribute("autoChoice") != Some("true") {
                    out = strip_xml_attr(&out, "autoChoice");
                    out = strip_xml_attr(&out, "choiceMode");
                }
            }
            ("autoMark", "Auto") => {}
            ("quickChoice", "true") => {
                out = set_xml_attr(&out, "quickChoice", "true", &AFTER_CHOICE_REP[13..]);
                out = strip_xml_attr(&out, "mobileTextEdit");
            }
            ("quickChoice", "false") => {
                if !is_primitive_qc3 {
                    out = strip_xml_attr(&out, "quickChoice");
                    out = set_xml_attr(
                        &out,
                        "mobileTextEdit",
                        "false",
                        &[
                            "dropListTooltip",
                            "choiceButtonTitle",
                            "multipleValuePictureSize",
                            "additionalCommands",
                        ],
                    );
                    if ge_833
                        && matches!(t, FieldType::Ref | FieldType::Enum)
                        && d.attribute("listChoice") != Some("true")
                        && !matches!(d.attribute("choiceBtn"), Some("true" | "false"))
                    {
                        out = set_xml_attr(&out, "choiceBtn", "true", &["choiceBtnRepresentation"]);
                    }
                } else if is_final_qc_false {
                    out = strip_xml_attr(&out, "quickChoice");
                }
            }
            ("quickChoice", "Auto") => {}
            ("choiceType", "false") => {
                if is_composite_type && d.attribute("choiceBtn") != Some("true") {
                    out = strip_xml_attr(&out, "choiceBtn");
                }
            }
            ("choiceType", "true") => {}
            ("choice", v)
                if v != "Items"
                    && matches!(t, FieldType::Any)
                    && d.attribute("allowInputEmptyMultipleValues") == Some("true") =>
            {
                out = strip_xml_attr(&out, "choice");
            }
            ("choice", "FoldersAndItems") => {
                out = strip_xml_attr(&out, "choice");
            }
            ("choice", v) if v != "Auto" => {
                out = set_xml_attr(&out, "choice", v, after_choice);
            }
            ("choice", _) => {}
            ("textEdit", "false") => {
                out = set_xml_attr(&out, "textEdit", "false", after_text_edit);
            }
            ("textEdit", "true") => {
                out = strip_xml_attr(&out, "textEdit");
            }
            ("inputHint", v) if !v.is_empty() => {
                out = set_xml_attr(&out, "inputHint", v, after_search_on_input);
            }
            ("inputHint", _) => {}
            ("dropListTooltip", v) if !v.is_empty() => {
                out = set_xml_attr(
                    &out,
                    "dropListTooltip",
                    v,
                    &[
                        "choiceButtonTitle",
                        "multipleValuePictureSize",
                        "additionalCommands",
                    ],
                );
            }
            ("dropListTooltip", _) => {}
            ("choiceButtonTitle", v) if !v.is_empty() => {
                out = set_xml_attr(
                    &out,
                    "choiceButtonTitle",
                    v,
                    &["multipleValuePictureSize", "additionalCommands"],
                );
            }
            ("choiceButtonTitle", _) => {}
            ("multipleValuePictureSize", v) if v != "Auto" && !is_v85 => {
                out = set_xml_attr(&out, "multipleValuePictureSize", v, &["additionalCommands"]);
            }
            ("multipleValuePictureSize", _) => {}
            (k, v) => return Err(format!("the layout of the field {name} with {k}={v}")),
        }
    }

    if let Some(ic) = d.attribute("incompleteChoice")
        && ic != "OnEnterPressed"
        && out.contains("autoChoice=\"true\"")
    {
        out = set_xml_attr(&out, "choiceMode", ic, after_auto_choice);
    }

    if let FieldType::Number(_, f) = t {
        let choice = match d.attribute("choiceBtn") {
            Some("true") => true,
            Some("false") => false,
            _ if ge_833 && d.attribute("listChoice") == Some("true") => false,
            _ => number_choice(*f, Some(d)),
        };
        if choice {
            out = set_xml_attr(&out, "choiceBtn", "true", &["choiceBtnRepresentation"]);
        } else {
            out = strip_xml_attr(&out, "choiceBtn");
        }
        if d.attribute("spinBtn") == Some("true") {
            out = set_xml_attr(&out, "spinBtn", "true", after_open);
        } else {
            out = strip_xml_attr(&out, "spinBtn");
        }
    }

    if !editable {
        for button in ["choiceListBtn", "dropListBtn", "choiceBtn", "clearBtn"] {
            let composite = button == "choiceBtn"
                && is_composite_type
                && d.attribute("choiceType") != Some("false");
            if d.attribute(button) != Some("true") && !composite {
                out = strip_xml_attr(&out, button);
            }
        }
    }

    if let Some(fmt) = d.attribute("inputFormat")
        && !fmt.is_empty()
    {
        out = set_xml_attr(&out, "format", fmt, after_format);
    }

    let v85_no_ml = is_v85
        && (d.attribute("psw") == Some("true")
            || d.attribute("listChoice") == Some("true")
            || !matches!(t, FieldType::String(_)));
    if !v85_no_ml
        && (d.attribute("rowsCount").is_some_and(|r| r != "0")
            || d.attribute("mlt") == Some("true"))
        && n.attribute("readOnly") != Some("true")
    {
        out = set_xml_attr(&out, "multiLine", "true", &AFTER_CHOICE_REP[19..]);
    }

    let own_width_nonzero = !has_packed_width
        && d.attribute("width")
            .and_then(|w| w.parse::<u32>().ok())
            .is_some_and(|w| w > 0);
    if own_width_nonzero {
        out = set_xml_attr(&out, "useStdFontForWidthCalculate", "true", after_use_std_w);
    }

    if d.attribute("autoMaxWidth") == Some("false") {
        out = set_xml_attr(
            &out,
            "useStdFontForMaxWidthCalculate",
            "true",
            after_use_std_max,
        );
    }

    if !has_packed_width {
        let composite_or_non_num_str =
            is_composite_type || !matches!(t, FieldType::Number(..) | FieldType::String(_));
        out = recount_textbox_buttons(
            &out,
            is_v85,
            compat,
            own_width_nonzero,
            composite_or_non_num_str,
        );
    }

    Ok(out)
}

fn raw_attribute<'t>(n: Node<'t, '_>, name: &str) -> Option<&'t str> {
    let text = &n.document().input_text()[n.range()];
    let tag = &text[..text.find('>').unwrap_or(text.len())];
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &tag[at..];
    Some(&rest[..rest.find('"')?])
}

fn field_tooltip(form: &Form, desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let (o, field) = data_object(form, desc, n)?;
    if let Some(a) = o.children.iter().find(|a| {
        matches!(
            a.tag,
            ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
        ) && bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&field)
    }) {
        return ru(a.prop("ToolTip")).map(str::to_string);
    }
    let en = match field.as_str() {
        "PARENT" => "Parent",
        "CODE" => "Code",
        "DESCRIPTION" => "Description",
        "OWNER" => "Owner",
        "DATE" => "Date",
        "NUMBER" => "Number",
        _ => return None,
    };
    match o.prop("StandardAttributes") {
        Some(Value::StandardAttributes(l)) => l
            .iter()
            .find(|a| a.name == en)
            .and_then(|a| {
                ru(a.props
                    .iter()
                    .find(|p| p.name == "ToolTip")
                    .map(|p| &p.value))
            })
            .map(str::to_string),
        _ => None,
    }
}

fn navigator(o: &mut Out, root: Node, form: &Form) -> Result<(), String> {
    let Some(nav) = lf(root, "navigator") else {
        return Ok(());
    };
    let visible = |b: &Node| {
        b.attribute("userVisible") != Some("false")
            && !form
                .hidden
                .contains(b.attribute("name").unwrap_or_default())
    };
    let groups: Vec<Node> = lf_all(nav, "group")
        .filter(|g| lf_all(*g, "button").any(|b| visible(&b)))
        .collect();
    if groups.is_empty() {
        return Ok(());
    }
    let nav_name = nav.attribute("name").unwrap_or("Navigator");
    o.item(
        nav_name,
        Some(""),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Navigator\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
            esc(nav_name)
        ),
    );
    for g in groups {
        let name = g.attribute("name").unwrap_or_default();
        let data = lf(g, "subMenuData")
            .ok_or_else(|| format!("the layout of the submenu {name} without its data"))?;
        let pic = lf(data, "pic")
            .ok_or_else(|| format!("the layout of the submenu {name} without a picture"))?;
        let group_id = lf(data, "cmdGroups")
            .and_then(|c| c.text())
            .unwrap_or_default();
        let text = |tag: &str| lf(g, tag).and_then(|t| t.text()).unwrap_or_default();
        o.item(
            name,
            Some(nav_name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"TextPicture\"><hlfl:tooltip>{}</hlfl:tooltip><hlfl:pic tx=\"{}\" \
ty=\"{}\" url=\"{}\"/><hlfl:groupId>{}</hlfl:groupId><hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                esc(text("tooltip")),
                esc(pic.attribute("tx").unwrap_or("0")),
                esc(pic.attribute("ty").unwrap_or("0")),
                esc(pic.attribute("url").unwrap_or_default()),
                esc(group_id),
                esc(name),
                esc(text("title"))
            ),
        );
        for b in lf_all(g, "button").filter(visible) {
            let b_name = b.attribute("name").unwrap_or_default();
            let command = lf(b, "command").and_then(|c| c.text()).unwrap_or_default();
            let refuse = || format!("the layout of the button {b_name} (command {command})");
            let uuid = command.split_once(':').map(|(_, u)| u).ok_or_else(refuse)?;
            let synonym_of = |s: &md_model::LocalString, name: &'_ str| -> String {
                s.0.iter()
                    .find(|(l, t)| l == "ru" && !t.is_empty())
                    .map_or(name.to_string(), |(_, t)| t.clone())
            };
            let (title, tooltip) = match form.cfg.objects.iter().find(|x| x.id.to_string() == uuid)
            {
                Some(obj) if obj.kind == MdKind::CommonCommand => (
                    synonym_of(&obj.synonym, &obj.name),
                    ru(obj.prop("ToolTip")).map(str::to_string),
                ),
                Some(obj) => {
                    let title = ru(obj.prop("ListPresentation"))
                        .map(str::to_string)
                        .unwrap_or_else(|| synonym_of(&obj.synonym, &obj.name));
                    let tooltip = ru(obj.prop("Explanation"))
                        .map(str::to_string)
                        .unwrap_or_else(|| title.clone());
                    (title, Some(tooltip))
                }
                None => {
                    let c = form
                        .cfg
                        .objects
                        .iter()
                        .flat_map(|x| x.children.iter())
                        .find(|c| c.tag == md_model::ChildTag::Command && c.id.to_string() == uuid)
                        .ok_or_else(refuse)?;
                    (
                        synonym_of(&c.synonym, &c.name),
                        ru(c.prop("ToolTip")).map(str::to_string),
                    )
                }
            };
            let tooltip = tooltip
                .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
                .unwrap_or_default();
            o.item(
                b_name,
                Some(name),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Command\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
{tooltip}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e></hlfl:elem>",
                    esc(b_name),
                    esc(&title)
                ),
            );
        }
    }
    Ok(())
}

fn titled(o: &mut Out, n: Node, parent: &str, title: &str, fe: &str, (tooltip, off): (&str, bool)) {
    let name = n.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let (rich_off, off) = if off {
        (
            " enabled=\"false\"",
            " enabled=\"false\" groupEnabled=\"false\"",
        )
    } else {
        ("", "")
    };
    if untitled(o, n) || title.is_empty() {
        o.item(
            &format!("{name}#richGroup"),
            Some(parent),
            &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"{rich_off}/>{fe}</hlfl:elem>"),
        );
        return;
    }
    let wraps = title.contains(' ');
    let (fe, wrap) = if wraps {
        let stretch_cats = if o.v85 {
            "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
        } else {
            "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
        };
        ("<hlfl:fe stretch=\"Hor\"/>", stretch_cats)
    } else {
        (fe, "</hlfl:cats></hlfl:e>")
    };
    let place = match n.attribute("titleLocation") {
        Some("Left") => "Left",
        Some("Top") => "Top",
        Some("Right") if !o.v85 => "Right",
        Some("Bottom") if !o.v85 => "Bottom",
        _ => "Auto",
    };
    o.item(
        &format!("{name}#richGroup"),
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"{place}\"><hlfl:e formItem=\"{n_esc}\"{rich_off}/>{fe}</hlfl:elem>"),
    );
    o.item(
        &format!("{name}#title"),
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\">{tooltip}<hlfl:e formItem=\"{n_esc}\"{off}><hlfl:title>{}</hlfl:title><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item>{wrap}</hlfl:elem>",
            esc(title)
        ),
    );
}

fn radio(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let radio_data = lf(n, "radioData");
    let Some(list) = radio_data.and_then(|d| lf(d, "valList")) else {
        return Ok(());
    };
    let mut shown_values: Vec<String> = Vec::new();
    for item in list.children().filter(|c| c.tag_name().name() == "item") {
        let value = item.children().find(|c| c.tag_name().name() == "value");
        let shown = item
            .children()
            .find(|c| c.tag_name().name() == "presentation")
            .and_then(|p| p.text())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let v = value?;
                let ty = v
                    .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or("");
                if let Some(enum_name) = ty
                    .split_once(':')
                    .map_or(ty, |(_, t)| t)
                    .strip_prefix("EnumRef.")
                {
                    let e = form
                        .cfg
                        .objects
                        .iter()
                        .find(|x| x.kind == MdKind::Enum && x.name == enum_name)?;
                    let ev = e.children.iter().find(|c| {
                        c.tag == ChildTag::EnumValue && Some(c.name.as_str()) == v.text()
                    })?;
                    return Some(
                        ev.synonym
                            .0
                            .iter()
                            .find(|(l, t)| l == "ru" && !t.is_empty())
                            .map_or_else(|| ev.name.clone(), |(_, t)| t.clone()),
                    );
                }
                if ty == "xs:boolean" {
                    return Some(if v.text() == Some("true") {
                        "Да".to_string()
                    } else {
                        "Нет".to_string()
                    });
                }
                Some(v.text().unwrap_or("").to_string())
            })
            .ok_or_else(|| format!("the title of a value of the radio buttons {name}"))?;
        shown_values.push(shown);
    }
    if shown_values.is_empty() {
        return Ok(());
    }
    let title = column_title(form, o.desc, n, name)?;
    let tooltip = Some(n)
        .filter(|n| plain_tooltip(n.attribute("tooltipRepres")))
        .and_then(|n| {
            lf(n, "tooltip")
                .and_then(|t| t.text())
                .map(str::to_string)
                .filter(|t| !t.is_empty())
                .or_else(|| data_tooltip(form, o.desc, n))
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
        .unwrap_or_default();
    let off = n.attribute("enabled") == Some("false");
    let marks = format!(
        "{}{}",
        if off {
            " enabled=\"false\" groupEnabled=\"false\""
        } else {
            ""
        },
        read_only_mark(n)
    );
    let kind = radio_data
        .and_then(|d| d.attribute("radioButtonType"))
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "RadioButtonType"));
    let raw_cols: usize = radio_data
        .and_then(|d| d.attribute("colsCount"))
        .and_then(|v| v.parse().ok())
        .or_else(|| desc_prop(o.desc, name, "ColumnsCount").and_then(|v| v.parse().ok()))
        .unwrap_or(0);
    let clmns_cnt = shown_values.len().min(raw_cols);
    let elem_title_height: u32 = radio_data
        .and_then(|d| d.attribute("elementTitleHeight"))
        .and_then(|v| v.parse().ok())
        .or_else(|| desc_prop(o.desc, name, "ItemTitleHeight").and_then(|v| v.parse().ok()))
        .unwrap_or(0);
    if kind.as_deref() == Some("Tumbler") {
        let n_esc = esc(name);
        let repres = radio_data
            .and_then(|d| d.attribute("tbRepres"))
            .map(str::to_string)
            .or_else(|| desc_prop(o.desc, name, "TumblerRepresentation"))
            .filter(|v| v != "Auto");
        let elem_height: u32 = radio_data
            .and_then(|d| d.attribute("elementHeight"))
            .and_then(|v| v.parse().ok())
            .or_else(|| desc_prop(o.desc, name, "ItemHeight").and_then(|v| v.parse().ok()))
            .unwrap_or(0);
        let elem_width: u32 = radio_data
            .and_then(|d| d.attribute("elementWidth"))
            .and_then(|v| v.parse().ok())
            .or_else(|| desc_prop(o.desc, name, "ItemWidth").and_then(|v| v.parse().ok()))
            .unwrap_or(0);
        let eq_clmns = radio_data
            .and_then(|d| d.attribute("eqWidth"))
            .map(|v| v.to_ascii_lowercase())
            .or_else(|| {
                desc_prop(o.desc, name, "EqualColumnsWidth").map(|v| v.to_ascii_lowercase())
            })
            .filter(|v| v == "true" || v == "false");
        titled(o, n, parent, &title, "", (&tooltip, off));
        let mut attrs = String::new();
        if let Some(r) = repres.as_deref() {
            attrs.push_str(&format!(" repres=\"{}\"", esc(r)));
        }
        if clmns_cnt != 2 {
            attrs.push_str(&format!(" clmnsCnt=\"{clmns_cnt}\""));
        }
        attrs.push_str(" cbMode=\"false\"");
        if elem_height != 0 {
            attrs.push_str(&format!(" elemHeight=\"{elem_height}\""));
        }
        if elem_title_height != 0 {
            attrs.push_str(&format!(" elemTitleHeight=\"{elem_title_height}\""));
        }
        if elem_width != 0 {
            attrs.push_str(&format!(" elemWidth=\"{elem_width}\""));
        }
        if let Some(eq) = eq_clmns.as_deref() {
            attrs.push_str(&format!(" eqClmns=\"{eq}\""));
        }
        let items: String = shown_values
            .iter()
            .map(|v| {
                if v.is_empty() {
                    "<hlfl:item/>".to_string()
                } else {
                    format!("<hlfl:item title=\"{}\"/>", esc(v))
                }
            })
            .collect();
        let cm =
            context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
        o.item(
            name,
            Some(&format!("{name}#richGroup")),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Tumbler\"{attrs}>{tooltip}<hlfl:items>{items}</hlfl:items>\
<hlfl:e formItem=\"{n_esc}\"{marks}><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
                esc(cm)
            ),
        );
        context_menu(o, n);
        return Ok(());
    }
    if kind
        .as_deref()
        .is_some_and(|k| k != "RadioButtons" && k != "Auto")
    {
        return Err(format!(
            "the layout of the radio buttons {name} of the kind {kind:?}"
        ));
    }
    let orientation = radio_data
        .and_then(|d| d.attribute("orientation"))
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Orientation"))
        .unwrap_or_else(|| "Vertical".to_string());
    let mut attrs = String::new();
    if clmns_cnt != 0 {
        attrs.push_str(&format!(" clmnsCnt=\"{clmns_cnt}\""));
    }
    if orientation != "Horizontal" {
        attrs.push_str(&format!(" orientation=\"{}\"", esc(&orientation)));
    }
    if elem_title_height != 0 {
        attrs.push_str(&format!(" elemTitleHeight=\"{elem_title_height}\""));
    }
    let titles: String = shown_values
        .iter()
        .map(|v| format!("<hlfl:item>{}</hlfl:item>", esc(v)))
        .collect();
    titled(o, n, parent, &title, "", (&tooltip, off));
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RadioGroup\"{attrs}>{tooltip}<hlfl:titles>{titles}</hlfl:titles><hlfl:e \
formItem=\"{}\"{marks}><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:ewcm>\
<hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn image(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "imageData");
    let desc = o.desc;
    let of = |attr: &str, tag: &str| {
        data.and_then(|d| d.attribute(attr))
            .map(str::to_string)
            .or_else(|| desc_prop(desc, name, tag))
    };
    let title = if untitled(o, n) {
        None
    } else {
        Some(title_of(form, name)?).filter(|t| !t.is_empty())
    };
    if title.is_some() && !plain_tooltip(n.attribute("tooltipRepres")) {
        return Err(format!(
            "the layout of the picture {name} with its title and its shown tooltip"
        ));
    }
    let off = |attr: &str, tag: &str| of(attr, tag).as_deref() == Some("false");
    let stretch = match (
        off("horStretch", "HorizontalStretch"),
        off("verStretch", "VerticalStretch"),
    ) {
        (false, false) => " stretch=\"Any\"",
        (false, true) => " stretch=\"Hor\"",
        (true, false) => " stretch=\"Ver\"",
        (true, true) => "",
    };
    let tooltip = field_tooltip(form, desc, n)
        .or_else(|| {
            n.attribute("tooltipRepres")
                .is_none()
                .then(|| lf(n, "tooltip").and_then(|t| t.text()).map(str::to_string))
                .flatten()
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
        .unwrap_or_default();
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let place = title.map(|_| {
        n.attribute("titleLocation")
            .filter(|p| matches!(*p, "Left" | "Top" | "Right" | "Bottom"))
            .unwrap_or("Auto")
    });
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/>{}</hlfl:elem>",
            place
                .map(|p| format!(" titlePlcm=\"{p}\""))
                .unwrap_or_default(),
            if stretch.is_empty() {
                String::new()
            } else {
                format!("<hlfl:fe{stretch}/>")
            }
        ),
    );
    if let Some(title) = title {
        let rows = n
            .attribute("titleRowsCount")
            .map(str::to_string)
            .or_else(|| desc_prop(desc, name, "TitleHeight"))
            .map(|r| format!(" minTitleRowsCount=\"{}\"", esc(&r)))
            .unwrap_or_default();
        let wraps = if title.contains(' ') {
            "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
        } else {
            "</hlfl:cats></hlfl:e>"
        };
        o.item(
            &format!("{name}#title"),
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{rows}>{tooltip}<hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats><hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item>{wraps}</hlfl:elem>",
                esc(title)
            ),
        );
    }
    let mut attrs = String::new();
    if let Some(v) = of("pictureSize", "PictureSize") {
        attrs.push_str(&format!(" pictureSize=\"{}\"", esc(&v)));
    }
    let on = |attr: &str, tag: &str| of(attr, tag).as_deref() == Some("true");
    let hyper = on("hyper", "Hyperlink");
    for (is, attr) in [
        (hyper, "hyper"),
        (on("startDrag", "EnableStartDrag"), "startDrag"),
        (on("drag", "EnableDrag"), "drag"),
    ] {
        if is {
            attrs.push_str(&format!(" {attr}=\"true\""));
        }
    }
    let text = data
        .and_then(|d| raw_attribute(d, "picText"))
        .map(str::to_string)
        .or_else(|| {
            desc?
                .by_name
                .get(name)?
                .iter()
                .find_map(|d| {
                    d.children()
                        .find(|c| c.tag_name().name() == "NonselectedPictureText")
                })
                .and_then(ru_of)
                .map(|t| esc(&t).to_string())
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("<hlfl:picTxt>{t}</hlfl:picTxt>"))
        .unwrap_or_default();
    let size = |a: [&str; 2], min: &str, auto: [&str; 2], max: [&str; 2]| {
        let given = |[attr, tag]: [&str; 2]| {
            of(attr, tag)
                .filter(|v| v != "0")
                .map(|v| format!(" {attr}=\"{}\"", esc(&v)))
                .unwrap_or_default()
        };
        let most = if off(auto[0], auto[1]) {
            given(max)
        } else {
            String::new()
        };
        format!("{} {min}=\"1\"{most}", given(a))
    };
    let width = size(
        ["width", "Width"],
        "minWidth",
        ["autoMaxWidth", "AutoMaxWidth"],
        ["maxWidth", "MaxWidth"],
    );
    let height = size(
        ["height", "Height"],
        "minHeight",
        ["autoMaxHeight", "AutoMaxHeight"],
        ["maxHeight", "MaxHeight"],
    );
    let skip = if hyper && n.attribute("skipOnInput") != Some("false") {
        " skip=\"true\""
    } else {
        ""
    };
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\"{attrs}>{tooltip}{text}<hlfl:brd width=\"1\"><style \
xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"ControlBorderType\">Single</style></hlfl:brd><hlfl:e formItem=\"{n_esc}\"{skip}>\
<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe{width}{height}{stretch}/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn untitled(o: &Out, n: Node) -> bool {
    if let Some(t) = n.attribute("titleLocation") {
        return t == "None";
    }
    let name = n.attribute("name").unwrap_or_default();
    o.desc
        .and_then(|d| d.by_name.get(name))
        .is_some_and(|nodes| {
            nodes
                .iter()
                .filter(|d| d.tag_name().name().ends_with("Field"))
                .filter_map(|d| {
                    d.children()
                        .find(|c| c.tag_name().name() == "TitleLocation")
                })
                .any(|c| c.text() == Some("None"))
        })
}

fn document(o: &mut Out, n: Node, parent: &str, kind: &str, form: &Form) -> Result<(), String> {
    let read_only = read_only_mark(n);
    let name = n.attribute("name").unwrap_or_default();
    let title = if untitled(o, n) {
        None
    } else {
        Some(title_of(form, name)?.to_string()).filter(|t| !t.is_empty())
    };
    if title.is_some() && n.attribute("titleLocation").is_some() {
        return Err(format!(
            "the layout of the document {name} with the place of its title"
        ));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>",
            if title.is_some() { " titlePlcm=\"Auto\"" } else { "" }),
    );
    if let Some(title) = &title {
        document_title(o, n, &rich, title, form);
    }
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:{kind}\"><hlfl:e formItem=\"{n_esc}\"{read_only}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"50\" height=\"10\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    for m in lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
    {
        let m_name = m.attribute("name").unwrap_or_default();
        for b in m
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
        {
            button(o, b, m_name, Place::Menu, form, false, &[])?;
        }
    }
    Ok(())
}

fn read_only_mark(n: Node) -> &'static str {
    let is = |a: &str| n.attribute(a) == Some("true");
    match (is("readOnly"), is("skipOnInput")) {
        (true, true) => " readOnly=\"true\" skip=\"true\"",
        (true, false) => " readOnly=\"true\"",
        (false, true) => " skip=\"true\"",
        (false, false) => "",
    }
}

fn document_title(o: &mut Out, n: Node, rich: &str, title: &str, form: &Form) {
    let name = n.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let tooltip = field_tooltip(form, o.desc, n)
        .filter(|t| !t.is_empty())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
        .unwrap_or_default();
    let cats = if title.contains(' ') {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
    } else {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e>"
    };
    o.item(
        &format!("{name}#title"),
        Some(rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\">{tooltip}<hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>{cats}</hlfl:elem>",
            esc(title)
        ),
    );
}

fn text_document(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let read_only = read_only_mark(n);
    let name = n.attribute("name").unwrap_or_default();
    let title = if untitled(o, n) {
        None
    } else {
        Some(title_of(form, name)?.to_string()).filter(|t| !t.is_empty())
    };
    if title.is_some() && n.attribute("titleLocation").is_some() {
        return Err(format!(
            "the layout of the text document {name} with the place of its title"
        ));
    }
    let data = lf(n, "textDocData");
    let prop = |attr: &str, desc_name: &str| -> Option<String> {
        data.and_then(|d| d.attribute(attr))
            .map(str::to_string)
            .or_else(|| desc_prop(o.desc, name, desc_name))
    };
    for (child, p) in [
        ("txtClr", "TextColor"),
        ("bkClr", "BackColor"),
        ("brdClr", "BorderColor"),
        ("fnt", "Font"),
    ] {
        if data.is_some_and(|d| lf(d, child).is_some()) || desc_prop(o.desc, name, p).is_some() {
            return Err(format!(
                "the layout of the text document {name} with its {p}"
            ));
        }
    }
    if desc_prop(o.desc, name, "Shortcut").is_some_and(|s| !s.trim().is_empty()) {
        return Err(format!(
            "the layout of the text document {name} with its shortcut"
        ));
    }
    let num = |attr: &str, desc_name: &str, default: u32| -> u32 {
        prop(attr, desc_name)
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    };
    let flag = |attr: &str, desc_name: &str, default: bool| -> bool {
        prop(attr, desc_name).map_or(default, |v| v.trim() == "true")
    };
    let width = num("width", "Width", 50);
    let height = num("height", "Height", 10);
    let min_width = num("minWidth", "MinWidth", 0);
    let max_width = if flag("autoMaxWidth", "AutoMaxWidth", true) {
        0
    } else {
        num("maxWidth", "MaxWidth", 0)
    };
    let max_height = if flag("autoMaxHeight", "AutoMaxHeight", true) {
        0
    } else {
        num("maxHeight", "MaxHeight", 0)
    };
    let stretch = match (
        flag("horStretch", "HorizontalStretch", true),
        flag("verStretch", "VerticalStretch", true),
    ) {
        (true, true) => " stretch=\"Any\"",
        (true, false) => " stretch=\"Hor\"",
        (false, true) => " stretch=\"Ver\"",
        (false, false) => "",
    };
    let output = match prop("useOutput", "Output").as_deref() {
        Some("DontUse") => " output=\"false\"",
        _ => "",
    };
    let mut fe = format!("<hlfl:fe width=\"{width}\"");
    if min_width != 0 {
        fe.push_str(&format!(" minWidth=\"{min_width}\""));
    }
    if max_width != 0 {
        fe.push_str(&format!(" maxWidth=\"{max_width}\""));
    }
    fe.push_str(&format!(" height=\"{height}\" minHeight=\"1\""));
    if max_height != 0 {
        fe.push_str(&format!(" maxHeight=\"{max_height}\""));
    }
    fe.push_str(stretch);
    fe.push_str("/>");
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let rich_fe = if stretch.is_empty() {
        String::new()
    } else {
        format!("<hlfl:fe{stretch}/>")
    };
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/>{rich_fe}</hlfl:elem>",
            if title.is_some() { " titlePlcm=\"Auto\"" } else { "" }
        ),
    );
    if let Some(title) = &title {
        document_title(o, n, &rich, title, form);
    }
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TextDoc\"{output}><hlfl:e formItem=\"{n_esc}\"{read_only}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>{fe}<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    for m in lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
    {
        let m_name = m.attribute("name").unwrap_or_default();
        for b in m
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
        {
            button(o, b, m_name, Place::Menu, form, false, &[])?;
        }
    }
    Ok(())
}

fn pages_representation(o: &Out, g: Node) -> Option<String> {
    lf(g, "pagesData")
        .and_then(|d| d.attribute("repres"))
        .map(str::to_string)
        .or_else(|| {
            desc_prop(
                o.desc,
                g.attribute("name").unwrap_or_default(),
                "PagesRepresentation",
            )
        })
}

fn pages(o: &mut Out, g: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let repres = pages_representation(o, g);
    let mut tabs = match repres.as_deref() {
        Some("TabsOnTop" | "Swipe" | "Auto") | None => String::new(),
        Some("None") => " tabs=\"None\"".to_string(),
        Some("TabsOnBottom") if o.v85 => String::new(),
        Some("TabsOnBottom") => " tabs=\"Bottom\"".to_string(),
        Some("TabsOnRightHorizontal") if !o.v85 => " tabs=\"RightHorizontal\"".to_string(),
        Some("TabsOnLeftHorizontal" | "TabsOnRightHorizontal") => {
            " tabs=\"LeftHorizontal\"".to_string()
        }
        Some(r) => {
            return Err(format!(
                "the layout of the pages {name} of the representation {r}"
            ));
        }
    };
    if o.v85 && repres.as_deref() != Some("None") {
        let level = g
            .ancestors()
            .skip(1)
            .filter(|a| a.attribute("kind") == Some("Pages"))
            .filter(|a| pages_representation(o, *a).as_deref() != Some("None"))
            .count();
        if level > 0 {
            tabs.push_str(&format!(" lvl=\"{level}\""));
        }
    }
    if !has_items(g, form) {
        return Ok(());
    }
    for stretch in ["horStretch", "verStretch"] {
        if let Some(v) = g.attribute(stretch) {
            tabs.push_str(&format!(" {stretch}=\"{}\"", esc(v)));
        }
    }
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Pages\"{tabs}><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e>{}</hlfl:elem>",
            g.attribute("width")
                .map(|w| format!("<hlfl:fe width=\"{}\"/>", esc(w)))
                .unwrap_or_default()
        ),
    );
    for p in lf_all(g, "group") {
        let p_name = p.attribute("name").unwrap_or_default();
        if p.attribute("kind") != Some("Page") {
            return Err(format!(
                "the layout of the item {p_name} of the pages {name}"
            ));
        }
        page(o, p, name, form)?;
    }
    Ok(())
}

fn page(o: &mut Out, p: Node, name: &str, form: &Form) -> Result<(), String> {
    let p_name = p.attribute("name").unwrap_or_default();
    if form.hidden.contains(p_name) || p.attribute("userVisible") == Some("false") {
        return Ok(());
    }
    if !has_items(p, form) {
        return Ok(());
    }
    let start = o.xml.len();
    let p_esc = esc(p_name);
    let grouping = lf(p, "pageData")
        .and_then(|d| d.attribute("grouping"))
        .unwrap_or("Vertical");
    let fg = format!("<hlfl:fg grouping=\"{}\" vAlign=\"Auto\"/>", esc(grouping));
    let title = match lf(p, "title").and_then(|t| t.text()) {
        None if o.platform => String::new(),
        t => format!("<hlfl:title>{}</hlfl:title>", esc(t.unwrap_or(p_name))),
    };
    let tooltip = lf(p, "tooltip")
        .and_then(|t| t.text())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let data_len = lf(p, "pageData")
        .filter(|d| lf(*d, "propName").is_some())
        .map(|d| match field_type(d) {
            Ok(FieldType::Number(digits, _)) if number_nonnegative(d) => Ok(digits),
            Ok(FieldType::Number(digits, _)) => Ok(digits.saturating_sub(1)),
            _ => Err(format!("the layout of the page {p_name} with its data")),
        })
        .transpose()?;
    o.item(
        p_name,
        Some(name),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Page\"{}{}{}>{}<hlfl:e formItem=\"{p_esc}\">{title}<hlfl:cats>\
{}<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>{fg}</hlfl:elem>",
            if lf(p, "pageData").and_then(|d| d.attribute("scrollOnCompress")) == Some("true") {
                " scrollOnCompress=\"true\""
            } else {
                ""
            },
            if lf(p, "pageData").and_then(|d| d.attribute("showTitle")) == Some("false") {
                " showTitle=\"false\""
            } else {
                ""
            },
            data_len.map(|l| format!(" dataLen=\"{l}\"")).unwrap_or_default(),
            lf(p, "pageData")
                .and_then(|d| lf(d, "pic"))
                .and_then(|i| {
                    i.attribute("url")
                        .map(|u| format!("<hlfl:pic url=\"{}\"/>", esc(u)))
                        .or_else(|| {
                            let r = i.attribute("ref")?;
                            let local = r.split_once(':').map_or(r, |(_, n)| n);
                            Some(format!(
                                "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d5p1:{}\"/>",
                                esc(local)
                            ))
                        })
                })
                .unwrap_or_default(),
            if data_len.is_some() { "<hlfl:item>ShowData</hlfl:item>" } else { "" }
        ),
    );
    let p_rich = format!("{p_name}#richGroup");
    let content = format!("{p_name}#content");
    o.item(
        &p_rich,
        Some(p_name),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{p_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        &content,
        Some(&p_rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\"{} throughAlign=\"false\" role=\"PageContentRole\">{tooltip}<hlfl:e \
formItem=\"{p_esc}\"/>{fg}</hlfl:elem>",
            p.attribute("horStretch")
                .map(|v| format!(" horStretch=\"{}\"", esc(v)))
                .unwrap_or_default()
                + &p.attribute("verStretch")
                    .filter(|_| o.platform)
                    .map(|v| format!(" verStretch=\"{}\"", esc(v)))
                    .unwrap_or_default()
        ),
    );
    items(o, p, &content, form)?;
    if p.attribute("visible") == Some("false") {
        mark_not_shown(o, start, p_name, true);
    }
    Ok(())
}

fn bar_filled(g: Node) -> bool {
    lf(g, "menuData").and_then(|d| lf(d, "cmdGroups")).is_some()
        || g.children().any(|c| match c.tag_name().name() {
            "button" | "addition" | "codeButton" => true,
            "group" => bar_filled(c),
            _ => false,
        })
}

fn command_bar_group(
    o: &mut Out,
    g: Node,
    scope: Node,
    parent: &str,
    form: &Form,
) -> Result<(), String> {
    command_bar_with(o, g, scope, parent, form, false)
}

fn command_bar_with(
    o: &mut Out,
    g: Node,
    scope: Node,
    parent: &str,
    form: &Form,
    main: bool,
) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if !bar_filled(g) {
        return Ok(());
    }
    let source = lf(g, "menuData")
        .and_then(|d| lf(d, "cmdGroups"))
        .and_then(|c| c.text())
        .and_then(|t| t.split_once(':').map(|(id, _)| id.to_string()));
    let root = scope.ancestors().last();
    let item_source = desc_prop(o.desc, name, "CommandSource")
        .and_then(|s| {
            s.strip_prefix("Item.")
                .or_else(|| s.strip_prefix("Form.Item."))
                .map(str::to_string)
        })
        .or_else(|| {
            let r = root.filter(|_| o.platform)?;
            g.children()
                .filter(|c| c.has_tag_name((NS_LF, "button")))
                .find_map(|b| {
                    let (id, uuid) = lf(b, "command")?.text()?.split_once(':')?;
                    if id == "0" || uuid == FORM_COMMAND {
                        return None;
                    }
                    r.descendants()
                        .find(|n| n.has_tag_name((NS_LF, "table")) && n.attribute("id") == Some(id))
                        .and_then(|t| t.attribute("name"))
                        .map(str::to_string)
                })
        });
    let (attrs, place) = match (&source, &item_source) {
        _ if main => (" secCB=\"false\"".to_string(), Place::Bar),
        (Some(id), _) if id == "0" => (" secCB=\"false\"".to_string(), Place::Bar),
        (Some(id), _) => {
            let item = root
                .and_then(|r| {
                    r.descendants().find(|n| {
                        n.attribute("id") == Some(id.as_str()) && n.attribute("name").is_some()
                    })
                })
                .and_then(|n| n.attribute("name"))
                .ok_or_else(|| format!("the source {id} of the command bar {name}"))?;
            (format!(" source=\"{}\"", esc(item)), Place::GroupBar)
        }
        (None, Some(item)) => (format!(" source=\"{}\"", esc(item)), Place::TableBar),
        (None, None) => (" secCB=\"false\"".to_string(), Place::Bar),
    };
    let is_v85 = super::generated::is_version_85(form.cfg);
    let mut attrs = if is_v85 {
        attrs
    } else {
        match lf(g, "menuData").and_then(|d| d.attribute("hAlign")) {
            Some(h) if attrs.starts_with(" secCB") => format!(" hAlign=\"{}\"{attrs}", esc(h)),
            Some(h) if !attrs.contains(" hAlign=") => format!("{attrs} hAlign=\"{}\"", esc(h)),
            _ => attrs,
        }
    };
    if is_v85 {
        let usual = match lf(g, "menuData").and_then(|d| d.attribute("appearanceMode")) {
            Some("UsualGroup") => true,
            Some("CommandBar") => false,
            _ => !main && !attrs.contains(" source="),
        };
        if usual {
            attrs.push_str(" commandPanelAppearanceMode=\"UsualGroup\"");
        }
    }
    o.item(
        name,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{attrs}><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e>{}</hlfl:elem>",
            esc(name),
            if g.attribute("horStretch") == Some("false") {
                ""
            } else {
                "<hlfl:fe stretch=\"Hor\"/>"
            }
        ),
    );
    let sheet_source = place == Place::GroupBar
        && source.as_ref().zip(root).is_some_and(|(id, r)| {
            r.descendants().any(|n| {
                n.attribute("id") == Some(id.as_str())
                    && n.attribute("kind") == Some("SpreadsheetDocumentField")
            })
        });
    let mut bar_variants: Vec<&str> = Vec::new();
    if place == Place::Bar {
        bar_variants = form.bar_variants().to_vec();
        if main {
            bar_variants.insert(0, "listbar");
        }
        if root.is_some_and(|r| {
            r.descendants().any(|t| {
                t.has_tag_name((NS_LF, "table"))
                    && t.attribute("commandBarLocation") == Some("None")
                    && search_nowhere(t)
            })
        }) {
            bar_variants.insert(0, "nowhere");
        }
    }
    let variants: &[&str] = if place == Place::Bar {
        &bar_variants
    } else if sheet_source {
        &["moxel"]
    } else {
        &[]
    };
    let accepted = if main {
        table_bar_autofill(g).then_some(scope)
    } else {
        root.map(|r| bar_search_table(o, r, name, item_source.as_deref()))
            .transpose()?
            .flatten()
    };
    let (right, left): (Vec<Node>, Vec<Node>) = g
        .children()
        .filter(|c| c.is_element())
        .partition(|b| accepted.is_some() && is_right(*b));
    let mut table_variants: Vec<&str> = Vec::new();
    let variants = if main && accepted.is_some() {
        table_variants.push("listbar");
        table_variants.push(if search_nowhere(scope) {
            "nowhere"
        } else {
            "searched"
        });
        if scope.attribute("choiceMode") == Some("true") {
            table_variants.push("choice");
        }
        table_variants.extend(form.bar_variants());
        &table_variants[..]
    } else {
        variants
    };
    let bar_item = |o: &mut Out, b: Node| -> Result<(), String> {
        if main && matches!(b.tag_name().name(), "button" | "group") && !shows(b, form) {
            return Ok(());
        }
        match b.tag_name().name() {
            "button" | "group" => button(o, b, name, place, form, false, variants)?,
            "addition" => bar_addition(o, b, name, form)?,
            _ => {}
        }
        Ok(())
    };
    for b in left {
        bar_item(o, b)?;
    }
    if let Some(t) = accepted {
        search_parts(o, name, t, form)?;
    }
    for b in right {
        bar_item(o, b)?;
    }
    Ok(())
}

fn shows(b: Node, form: &Form) -> bool {
    let name = b.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) || b.attribute("userVisible") == Some("false") {
        return false;
    }
    b.tag_name().name() == "button"
        || b.children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
            .any(|c| shows(c, form))
}

fn main_list_table<'a, 'i>(o: &Out, root: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    let main = o.desc.and_then(|d| d.main_attr)?;
    main.descendants()
        .find(|n| n.tag_name().name() == "Type" && n.text() == Some("cfg:DynamicList"))?;
    let main_name = main.attribute("name")?;
    root.descendants().find(|t| {
        t.has_tag_name((NS_LF, "table"))
            && t.attribute("name")
                .and_then(|n| desc_prop(o.desc, n, "DataPath"))
                .as_deref()
                == Some(main_name)
    })
}

fn grouped_main_table<'a, 'i>(o: &Out, root: Node<'a, 'i>, bar: Node) -> Option<Node<'a, 'i>> {
    if !table_bar_autofill(bar) {
        return None;
    }
    let of_form = root.descendants().any(|g| {
        g.has_tag_name((NS_LF, "group"))
            && g.attribute("name")
                .and_then(|n| desc_prop(o.desc, n, "CommandSource"))
                .as_deref()
                == Some("Form")
    });
    main_list_table(o, root).filter(|t| !of_form && t.parent() != Some(root))
}

fn bar_search_table<'a, 'i>(
    o: &Out,
    root: Node<'a, 'i>,
    bar: &str,
    item_source: Option<&str>,
) -> Result<Option<Node<'a, 'i>>, String> {
    let table_named = |n: &str| {
        root.descendants()
            .find(|t| t.has_tag_name((NS_LF, "table")) && t.attribute("name") == Some(n))
    };
    let described = desc_prop(o.desc, bar, "CommandSource");
    let t = match item_source.filter(|_| described.as_deref().is_some_and(|s| s.contains("Item.")))
    {
        Some(item) => table_named(item),
        None if described.as_deref() == Some("Form") => main_list_table(o, root),
        None => None,
    };
    let Some(t) = t else {
        return Ok(None);
    };
    let own_bar = if is_list_table(t) {
        table_bar_accepts_additions(t)
    } else {
        t.attribute("commandBarLocation") != Some("None")
    };
    if own_bar {
        return Ok(None);
    }
    if t.parent() == Some(root)
        && root
            .children()
            .any(|n| n.has_tag_name((NS_LF, "autoCommandBar")))
    {
        return Err(format!(
            "the search of the table {} taken by the command bar {bar} and by that of the form",
            t.attribute("name").unwrap_or_default()
        ));
    }
    Ok(Some(t))
}

fn bar_addition(o: &mut Out, b: Node, name: &str, form: &Form) -> Result<(), String> {
    let a_name = b.attribute("name").unwrap_or_default();
    if form.hidden.contains(a_name) {
        return Ok(());
    }
    match b.attribute("kind") {
        Some("SearchStringRepresentation") => {
            if super::generated::is_version_85(form.cfg) {
                emit_v85_search_string(o, &format!("{name}{a_name}"), name, a_name);
            } else {
                o.item(
                        &format!("{name}{a_name}"),
                        Some(name),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                            esc(a_name)
                        ),
                    );
            }
        }
        Some("SearchControl") => {
            let m = format!("{name}{a_name}");
            let title = lf(b, "title")
                .and_then(|t| t.text())
                .unwrap_or("Управление поиском");
            let right = if super::generated::is_version_85(form.cfg) {
                " right=\"true\""
            } else {
                ""
            };
            o.item(
                    &m,
                    Some(name),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"Picture\"{right}><hlfl:pic url=\"v8res://core/_search3.zip\"/>\
<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>SearchControl</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                        esc(a_name),
                        esc(title)
                    ),
                );
            for c in b
                .children()
                .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
            {
                button(o, c, &m, Place::Search, form, true, &[])?;
            }
        }
        k => {
            return Err(format!(
                "the layout of the addition {a_name} ({k:?}) in the command bar {name}"
            ));
        }
    }
    Ok(())
}

fn standard_shortcut(key: Option<&str>) -> String {
    match key {
        None => String::new(),
        Some(k) => {
            let mut parts: Vec<&str> = k.split('+').collect();
            let key = parts.pop().unwrap_or_default();
            let mut mods = String::new();
            for m in ["Alt", "Ctrl", "Shift"] {
                if parts.contains(&m) {
                    mods.push_str(&format!(" {m}=\"true\""));
                }
            }
            format!(
                "<hlfl:shortCut{mods}><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></hlfl:shortCut>",
                esc(&key_name(key))
            )
        }
    }
}

const USUAL_STANDARD: [&str; 2] = [
    "39bb0fe9-771d-4dd5-8a6e-2d16984523af",
    "b08b7a35-583a-4756-b814-0436ff9139c0",
];

fn usual_standard_button(
    o: &mut Out,
    b: Node,
    parent: &str,
    name: &str,
    uuid: &str,
) -> Result<(), String> {
    let refuse = |why: &str| format!("the layout of the button {name} (command 0:{uuid}: {why})");
    let (title, tooltip, key) = commands::texts(uuid).ok_or_else(|| refuse("no texts"))?;
    if lf(b, "title").is_some()
        || b.attribute("repres").is_some()
        || desc_prop(o.desc, name, "Representation").is_some()
        || own_picture(b).is_some()
        || !colors(b).is_empty()
        || b.attribute("buttonImportance").is_some()
    {
        return Err(refuse("its own look"));
    }
    let tooltip = match tooltip {
        Some(t) if b.attribute("tooltipRepres") != Some("None") => {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t))
        }
        _ => String::new(),
    };
    let shortcut = standard_shortcut(key);
    let skip = if b.attribute("skipOnInput") == Some("false") {
        ""
    } else {
        " skip=\"true\""
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Button\" representation=\"Text\">{tooltip}{shortcut}<hlfl:e formItem=\"{n_esc}\"{skip}>\
<hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(title)
        ),
    );
    Ok(())
}

fn standard_cmd_meta(o: &Out, b: Node, name: &str, uuid: &str) -> Option<FormCmdMeta> {
    let repres = b
        .attribute("repres")
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Representation"))?;
    if !matches!(
        repres.as_str(),
        "Text" | "Picture" | "PictureAndText" | "TextPicture"
    ) {
        return None;
    }
    let picture = own_picture(b)?;
    let (title, tooltip, key) = commands::texts(uuid)?;
    Some(FormCmdMeta {
        title: lf(b, "title")
            .and_then(|t| t.text())
            .unwrap_or(title)
            .to_string(),
        tooltip: tooltip.map(str::to_string),
        shortcut: standard_shortcut(key),
        picture: Some(picture),
        cmd_repres: repres,
    })
}

fn own_tooltip_of(desc: Option<&DescIndex<'_>>, name: &str) -> Option<String> {
    desc?.by_name.get(name)?.iter().find_map(|i| {
        i.children()
            .find(|c| c.tag_name().name() == "ExtendedTooltip")?
            .children()
            .find(|c| c.tag_name().name() == "Title")
            .and_then(ru_of)
    })
}

fn config_cmd_meta(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    b: Node,
    command: &str,
    name: &str,
) -> Result<FormCmdMeta, String> {
    let refuse = |why: &str| format!("the layout of the button {name} (command {command}: {why})");
    if let Some((source @ ("2" | "3"), id)) = command.split_once(':')
        && let Some(o) = (form.cfg.objects.iter())
            .find(|o| o.id.to_string() == id)
            .filter(|o| super::autoitems::based_on_cmd_index(o.kind) == source)
        && let Some((title, tooltip)) = md_std_command_texts(o, source)
    {
        return Ok(FormCmdMeta {
            title: lf(b, "title")
                .and_then(|n| n.text())
                .filter(|t| !t.is_empty())
                .map_or(title, str::to_string),
            tooltip: own_tooltip_of(desc, name).or(Some(tooltip)),
            shortcut: String::new(),
            picture: own_picture(b),
            cmd_repres: "Auto".to_string(),
        });
    }
    let uuid = command
        .strip_prefix("0:")
        .ok_or_else(|| refuse("not a command of the configuration"))?;
    let (cmd_name, synonym, picture, representation, tooltip, shortcut) = if let Some(cc) = form
        .cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::CommonCommand && o.id.to_string() == uuid)
    {
        (
            cc.name.as_str(),
            &cc.synonym,
            cc.prop("Picture"),
            cc.prop("Representation"),
            cc.prop("ToolTip"),
            cc.prop("Shortcut"),
        )
    } else {
        let c = form
            .cfg
            .objects
            .iter()
            .flat_map(|o| o.children.iter())
            .find(|c| c.tag == ChildTag::Command && c.id.to_string() == uuid)
            .ok_or_else(|| refuse("not a common command or a command of an object"))?;
        (
            c.name.as_str(),
            &c.synonym,
            c.prop("Picture"),
            c.prop("Representation"),
            c.prop("ToolTip"),
            c.prop("Shortcut"),
        )
    };
    if !unset(shortcut) {
        return Err(refuse("its shortcut"));
    }
    let title = lf(b, "title")
        .and_then(|n| n.text())
        .filter(|t| !t.is_empty())
        .or_else(|| {
            synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.trim().is_empty())
                .map(|(_, t)| t.as_str())
        })
        .unwrap_or(cmd_name)
        .to_string();
    let own_tooltip = own_tooltip_of(desc, name);
    let cmd_tooltip = match tooltip {
        Some(Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, t)| lang == "ru" && !t.is_empty())
                .map(|(_, t)| t.clone())
        }
        v if unset(v) => None,
        _ => return Err(refuse("its tooltip")),
    };
    let cmd_pic = if unset(picture) {
        None
    } else {
        Some(command_picture(picture).ok_or_else(|| refuse("its picture"))?)
    };
    let cmd_repres = match representation {
        Some(Value::Text(r)) if !r.is_empty() => r.clone(),
        v if unset(v) => "Auto".to_string(),
        _ => return Err(refuse("its representation")),
    };
    Ok(FormCmdMeta {
        title,
        tooltip: own_tooltip.or(cmd_tooltip).filter(|t| !t.is_empty()),
        shortcut: String::new(),
        picture: own_picture(b).or(cmd_pic),
        cmd_repres,
    })
}

fn usual_button(o: &mut Out, b: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    let command = lf(b, "command").and_then(|c| c.text()).unwrap_or_default();
    let standard = command
        .strip_prefix("0:")
        .and_then(|uuid| standard_cmd_meta(o, b, name, uuid));
    if standard.is_none()
        && let Some(uuid) = command.strip_prefix("0:")
        && USUAL_STANDARD.contains(&uuid)
    {
        return usual_standard_button(o, b, parent, name, uuid);
    }
    let meta = if let Some(meta) = standard {
        meta
    } else if command.split_once(':').map(|(_, u)| u) == Some(FORM_COMMAND) {
        resolve_form_cmd_meta(o.desc, b, command, name)?
    } else {
        config_cmd_meta(form, o.desc, b, command, name)?
    };
    let tooltip = match meta.tooltip {
        Some(t)
            if matches!(
                b.attribute("tooltipRepres"),
                None | Some("Auto") | Some("Balloon")
            ) =>
        {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t))
        }
        _ => String::new(),
    };
    let title = esc(&meta.title);
    let own_repres = b
        .attribute("repres")
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Representation"));
    let eff_repres = match own_repres.as_deref() {
        Some("Text") => "Text",
        Some("Picture") => "Picture",
        Some("PictureAndText" | "TextPicture") => "PictureAndText",
        None | Some("" | "Auto") => match meta.cmd_repres.as_str() {
            "" | "Auto" | "Text" => "Text",
            "TextPicture" | "PictureAndText" => "PictureAndText",
            "Picture" => {
                if meta.picture.is_some() {
                    "Picture"
                } else {
                    "Text"
                }
            }
            r => {
                return Err(format!(
                    "the layout of the button {name} of the representation {r:?}"
                ));
            }
        },
        Some(r) => {
            return Err(format!(
                "the layout of the button {name} of the representation {r:?}"
            ));
        }
    };
    let (representation, middle, e_title) = match eff_repres {
        "Picture" => {
            let pict_title = if title.is_empty() {
                String::new()
            } else {
                format!("<hlfl:pictTitle>{title}</hlfl:pictTitle>")
            };
            (
                "Picture",
                format!("{}{pict_title}", meta.picture.unwrap_or_default()),
                String::new(),
            )
        }
        "PictureAndText" => (
            "PictureAndText",
            meta.picture.unwrap_or_default(),
            format!("<hlfl:title>{title}</hlfl:title>"),
        ),
        _ => (
            "Text",
            String::new(),
            format!("<hlfl:title>{title}</hlfl:title>"),
        ),
    };
    let is_v85 = is_v85_iface(form.cfg);
    let skip = match b.attribute("skipOnInput") {
        Some("false") => "",
        Some("true") => " skip=\"true\"",
        _ => {
            let no_skip = if is_v85 {
                b.attribute("buttonImportance") == Some("Main")
            } else {
                b.attribute("defButton") == Some("true")
            };
            if no_skip { "" } else { " skip=\"true\"" }
        }
    };
    let colors = if is_v85 { String::new() } else { colors(b) };
    let importance = match b.attribute("buttonImportance") {
        Some(v) if b.attribute("visible") != Some("false") => {
            format!(" picLocation=\"Left\" buttonImportance=\"{}\"", esc(v))
        }
        _ => String::new(),
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Button\"{importance} representation=\"{representation}\">{tooltip}{}{middle}{colors}\
<hlfl:e formItem=\"{n_esc}\"{skip}>{e_title}<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            meta.shortcut
        ),
    );
    Ok(())
}

fn own_picture(b: Node) -> Option<String> {
    let p = lf(b, "pic")?;
    let name = p.attribute("ref")?.split_once(':')?.1;
    let opaque = if p.attribute("t") == Some("false") {
        " t=\"false\""
    } else {
        ""
    };
    Some(format!(
        "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{opaque} ref=\"d5p1:{}\"/>",
        esc(name)
    ))
}

fn label_marks(data: Option<Node>, format: Option<&str>) -> String {
    let yes = |a: &str| data.and_then(|d| d.attribute(a)) == Some("true");
    let mut out = String::new();
    if yes("hyper") {
        out.push_str(" hyper=\"true\"");
    }
    if let Some(f) = format {
        out.push_str(&format!(" format=\"{}\"", esc(f)));
    }
    if yes("markNeg") {
        out.push_str(" markNegatives=\"true\"");
    }
    out
}

fn label_look(data: Option<Node>, is_v85: bool) -> String {
    let Some(d) = data else {
        return String::new();
    };
    let copy = |tag: &str| {
        lf(d, tag).map(|n| {
            let text = &n.document().input_text()[n.range()];
            text.replacen(&format!("<lf:{tag}"), &format!("<hlfl:{tag}"), 1)
                .replace(&format!("</lf:{tag}>"), &format!("</hlfl:{tag}>"))
        })
    };
    let mut out = String::new();
    for tag in ["txtClr", "bkClr", "brdClr"] {
        if tag != "brdClr" || !is_v85 {
            out.push_str(&single_color(d, tag).unwrap_or_default());
        }
    }
    if !is_v85 {
        out.push_str(&copy("brd").unwrap_or_default());
    }
    out.push_str(&copy("fnt").unwrap_or_default());
    out
}

fn single_color(node: Node, tag: &str) -> Option<String> {
    Some(color_as(lf(node, tag)?, tag, 5))
}

pub(super) fn color_as(c: Node, tag: &str, depth: u8) -> String {
    let text = c.text().unwrap_or_default();
    let Some((prefix, local)) = text.split_once(':') else {
        return format!("<hlfl:{tag}>{}</hlfl:{tag}>", esc(text));
    };
    let ns = c
        .lookup_namespace_uri(Some(prefix))
        .unwrap_or("http://v8.1c.ru/8.1/data/ui/style");
    format!(
        "<hlfl:{tag} xmlns:d{depth}p1=\"{}\">d{depth}p1:{}</hlfl:{tag}>",
        esc(ns),
        esc(local)
    )
}

fn stretch_mode_attr(hor: bool, ver: bool) -> &'static str {
    match (hor, ver) {
        (false, false) => "",
        (true, false) => " stretch=\"Hor\"",
        (false, true) => " stretch=\"Ver\"",
        (true, true) => " stretch=\"Any\"",
    }
}

struct HyperCmdInfo {
    title: String,
    tooltip: Option<String>,
    picture: Option<String>,
    shortcut: String,
    repres: String,
}

fn resolve_hyperlink_command(
    o: &Out,
    b: Node,
    form: &Form,
    name: &str,
    command: &str,
) -> Result<HyperCmdInfo, String> {
    let refuse = || format!("the layout of the hyperlink button {name} (command {command})");
    let (source, uuid) = command.split_once(':').ok_or_else(refuse)?;
    if uuid == FORM_COMMAND {
        let meta = resolve_form_cmd_meta(o.desc, b, command, name)?;
        return Ok(HyperCmdInfo {
            title: meta.title,
            tooltip: meta.tooltip,
            picture: meta.picture,
            shortcut: meta.shortcut,
            repres: meta.cmd_repres,
        });
    }
    if source == "100" {
        let obj = form
            .cfg
            .objects
            .iter()
            .find(|x| x.id.to_string() == uuid)
            .ok_or_else(refuse)?;
        let (title, tip) = md_std_command_texts(obj, "100").ok_or_else(refuse)?;
        return Ok(HyperCmdInfo {
            title,
            tooltip: Some(tip),
            picture: None,
            shortcut: String::new(),
            repres: "Auto".to_string(),
        });
    }
    if source == "0" {
        let cmd_props = if let Some(cc) = form
            .cfg
            .objects
            .iter()
            .find(|x| x.kind == MdKind::CommonCommand && x.id.to_string() == uuid)
        {
            Some((
                cc.name.as_str(),
                &cc.synonym,
                cc.prop("ToolTip"),
                cc.prop("Picture"),
                cc.prop("Representation"),
                cc.prop("Shortcut"),
            ))
        } else {
            form.cfg
                .objects
                .iter()
                .flat_map(|obj| obj.children.iter())
                .find(|c| c.tag == ChildTag::Command && c.id.to_string() == uuid)
                .map(|c| {
                    (
                        c.name.as_str(),
                        &c.synonym,
                        c.prop("ToolTip"),
                        c.prop("Picture"),
                        c.prop("Representation"),
                        c.prop("Shortcut"),
                    )
                })
        };
        if let Some((cmd_name, syn, tip_prop, pic_prop, rep_prop, sc_prop)) = cmd_props {
            let title = syn
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or(cmd_name, |(_, t)| t.as_str())
                .to_string();
            let tooltip = match tip_prop {
                Some(Value::LStr(l)) => {
                    l.0.iter()
                        .find(|(lang, t)| lang == "ru" && !t.is_empty())
                        .map(|(_, t)| t.clone())
                }
                v if unset(v) => None,
                _ => return Err(refuse()),
            };
            let picture = if unset(pic_prop) {
                None
            } else {
                command_picture(pic_prop)
            };
            let repres = match rep_prop {
                Some(Value::Text(r)) if !r.is_empty() => r.clone(),
                _ => "Auto".to_string(),
            };
            let shortcut = match sc_prop {
                Some(Value::Text(k)) if !k.is_empty() => format_shortcut(k, &|_| refuse())?,
                _ => String::new(),
            };
            return Ok(HyperCmdInfo {
                title,
                tooltip,
                picture,
                shortcut,
                repres,
            });
        }
        let obj = form
            .cfg
            .objects
            .iter()
            .find(|x| x.id.to_string() == uuid)
            .ok_or_else(refuse)?;
        let (title, tip) = md_std_command_texts(obj, "0").ok_or_else(refuse)?;
        return Ok(HyperCmdInfo {
            title,
            tooltip: Some(tip),
            picture: None,
            shortcut: String::new(),
            repres: "Auto".to_string(),
        });
    }
    if matches!(source, "1" | "2" | "3") {
        let obj = form
            .cfg
            .objects
            .iter()
            .find(|x| x.id.to_string() == uuid)
            .ok_or_else(refuse)?;
        let (title, tip) = md_std_command_texts(obj, source).ok_or_else(refuse)?;
        return Ok(HyperCmdInfo {
            title,
            tooltip: Some(tip),
            picture: None,
            shortcut: String::new(),
            repres: "Auto".to_string(),
        });
    }
    Err(refuse())
}

fn emit_hyperlink_ext_tooltip(
    o: &mut Out,
    name: &str,
    ext_node: Option<Node>,
    eff_tt_repres: &str,
    text: &str,
    formatted: bool,
    child_flags: &str,
) {
    let Some(ext) = ext_node else {
        return;
    };
    let ext_name = ext.attribute("name").unwrap_or_default();
    if ext_name.is_empty() {
        return;
    }
    let rich = format!("{name}#richGroup");
    let (n_esc, t_esc, ext_esc) = (esc(name), esc(text), esc(ext_name));
    if eff_tt_repres == "Button" {
        let panel = format!("{name}#extTooltipPnl");
        o.item(
            &format!("{name}#extTooltipBtn"),
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\"><hlfl:pic url=\"v8res://core/tooltip.zip\"/>\
<hlfl:hoverPic url=\"v8res://core/tooltiph.zip\"/><hlfl:extTooltip>{t_esc}</hlfl:extTooltip>\
<hlfl:e formItem=\"{n_esc}\"{child_flags} skip=\"true\"><hlfl:cats><hlfl:item>ExtTooltip</hlfl:item>\
<hlfl:item>Anchor</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe anchorName=\"{n_esc}#extTooltip\"/></hlfl:elem>"
            ),
        );
        o.item(
            &panel,
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\" apr=\"ExtTooltip\"><hlfl:e formItem=\"{n_esc}\"{child_flags}>\
<hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe anchorName=\"{n_esc}#extTooltip\" layerNumber=\"1\"/><hlfl:fg \
grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
            ),
        );
        let tip_rich = format!("{ext_name}#richGroup");
        o.item(
            &tip_rich,
            Some(&panel),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{ext_esc}\"{child_flags}>\
<hlfl:cats><hlfl:item>ExtTooltip</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
            ),
        );
        o.item(
            ext_name,
            Some(&tip_rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{}><hlfl:e formItem=\"{ext_esc}\"{child_flags}>\
<hlfl:title>{t_esc}</hlfl:title><hlfl:cats><hlfl:item>ExtTooltip</hlfl:item>\
<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                if formatted { " formatted=\"true\"" } else { "" }
            ),
        );
        o.item(
            &format!("{name}#extTooltipPnlCloseBtn"),
            Some(&panel),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\" pictureSize=\"AutoSizeIgnoreScale\">\
<hlfl:tooltip>Закрыть</hlfl:tooltip><hlfl:pic url=\"v8res://core/CloseMedium.zip\"/>\
<hlfl:hoverPic url=\"v8res://core/CloseMedium_Hover.zip\"/><hlfl:e formItem=\"{n_esc}\"{child_flags} skip=\"true\">\
<hlfl:cats><hlfl:item>ExtTooltip</hlfl:item><hlfl:item>CloseBtnImage</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe gridHAlign=\"Right\" gridVAlign=\"Top\"/></hlfl:elem>"
            ),
        );
        return;
    }
    let ext_ver = ext.attribute("verStretch") == Some("true");
    let ext_hor_own = ext.attribute("horStretch") == Some("true");
    let ext_height = ext
        .attribute("height")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let ext_can_wrap = !(!ext_ver && ext_height != 0) && text.contains(' ');
    let ext_hor = ext_hor_own || ext_can_wrap;
    let ext_stretch = stretch_mode_attr(ext_hor, ext_ver);
    let ext_fe_rich = if ext_stretch.is_empty() {
        String::new()
    } else {
        format!("<hlfl:fe{ext_stretch}/>")
    };
    let tip_rich = format!("{ext_name}#richGroup");
    o.item(
        &tip_rich,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{ext_esc}\"{child_flags}>\
<hlfl:cats><hlfl:item>ExtTooltip</hlfl:item></hlfl:cats></hlfl:e>{ext_fe_rich}</hlfl:elem>"
        ),
    );
    let ext_colors = colors(ext);
    let ext_fnt = lf(ext, "fnt")
        .map(|f| {
            f.document().input_text()[f.range()]
                .replacen("<lf:fnt", "<hlfl:fnt", 1)
                .replace("</lf:fnt>", "</hlfl:fnt>")
        })
        .unwrap_or_default();
    let ext_cats = if ext_can_wrap {
        "<hlfl:item>ExtTooltip</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item>\
<hlfl:item>AmpersandIsData</hlfl:item>"
    } else {
        "<hlfl:item>ExtTooltip</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item>"
    };
    let ext_max = if ext.attribute("autoMaxWidth") == Some("false") {
        ext.attribute("maxWidth")
            .filter(|m| *m != "0")
            .map(|m| format!(" maxWidth=\"{}\"", esc(m)))
            .unwrap_or_default()
    } else {
        " maxWidth=\"40\"".to_string()
    };
    let ext_fmt = if formatted { " formatted=\"true\"" } else { "" };
    o.item(
        ext_name,
        Some(&tip_rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"Left\" vAlign=\"Auto\"{ext_fmt}>{ext_fnt}{ext_colors}\
<hlfl:e formItem=\"{ext_esc}\"{child_flags}><hlfl:title>{t_esc}</hlfl:title>\
<hlfl:cats>{ext_cats}</hlfl:cats></hlfl:e><hlfl:fe minWidth=\"1\"{ext_max}{ext_stretch}/></hlfl:elem>"
        ),
    );
}

fn hyperlink_button(o: &mut Out, b: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    let command = lf(b, "command")
        .and_then(|c| c.text())
        .map(str::to_string)
        .or_else(|| described_command(form, o.desc, b, name))
        .unwrap_or_default();
    let cmd = resolve_hyperlink_command(o, b, form, name, &command)?;

    let title = lf(b, "title")
        .and_then(|t| t.text())
        .filter(|t| !t.is_empty())
        .unwrap_or(&cmd.title)
        .to_string();
    let picture = own_picture(b).or(cmd.picture);
    let shortcut = cmd.shortcut;

    let ext_node = lf_all(b, "predefined")
        .flat_map(|p| p.children())
        .find(|c| {
            c.has_tag_name((NS_LF, "extTooltip")) || c.has_tag_name((NS_LF, "extTooltipRef"))
        });
    let (ext_own_text, ext_formatted) = ext_node
        .filter(|e| e.has_tag_name((NS_LF, "extTooltip")))
        .and_then(|e| lf(e, "title"))
        .map(|t| {
            let txt = lf(t, "str")
                .and_then(|s| s.text())
                .or_else(|| t.text())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let fmt = lf(t, "formatted").and_then(|f| f.text()) == Some("true");
            (txt, fmt)
        })
        .unwrap_or((None, false));
    let tooltip_text = ext_own_text
        .or_else(|| {
            lf(b, "tooltip")
                .and_then(|t| t.text())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        })
        .or(cmd.tooltip);
    let eff_tt_repres = match tooltip_text.as_deref() {
        None | Some("") => "None",
        Some(_) => match b.attribute("tooltipRepres") {
            None | Some("Auto") => "Balloon",
            Some(r) => r,
        },
    };
    let is_v85 = is_v85_iface(form.cfg);
    let ext_plcm = match eff_tt_repres {
        "Button" => Some("Right"),
        "ShowRight" => Some("Right"),
        "ShowBottom" => Some("Bottom"),
        "ShowAuto" => Some(if is_v85 { "Bottom" } else { "Auto" }),
        "ShowTop" => Some(if is_v85 { "Bottom" } else { "Top" }),
        "ShowLeft" => Some(if is_v85 { "Bottom" } else { "Left" }),
        _ => None,
    };

    let btn_repres = b
        .attribute("repres")
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "Representation"));
    let eff_repres = match btn_repres.as_deref() {
        Some("Text") => "Text",
        Some("Picture") => "Picture",
        Some("PictureAndText" | "TextPicture") => "PictureAndText",
        _ => match cmd.repres.as_str() {
            "Text" => "Text",
            "Picture" => {
                if picture.is_some() {
                    "Picture"
                } else {
                    "Text"
                }
            }
            _ => "PictureAndText",
        },
    };
    let has_image = eff_repres != "Text" && picture.is_some();
    let has_label = eff_repres != "Picture" && (!title.is_empty() || !has_image);

    let height = b
        .attribute("height")
        .and_then(|h| h.parse::<u32>().ok())
        .unwrap_or(0);
    let ver_stretch = b.attribute("verStretch") == Some("true");
    let hor_stretch = b.attribute("horStretch") == Some("true");
    let can_wrap = !(!ver_stretch && height != 0) && eff_repres != "Picture" && title.contains(' ');
    let eff_hor = hor_stretch || can_wrap;
    let eff_ver = ver_stretch;
    let content_stretch = stretch_mode_attr(eff_hor, eff_ver);

    let ext_hor = if matches!(
        eff_tt_repres,
        "ShowAuto" | "ShowTop" | "ShowLeft" | "ShowBottom" | "ShowRight"
    ) && let Some(tt) = tooltip_text.as_deref()
    {
        let ev = ext_node.is_some_and(|e| e.attribute("verStretch") == Some("true"));
        let eh = ext_node.is_some_and(|e| e.attribute("horStretch") == Some("true"));
        let eheight = ext_node
            .and_then(|e| e.attribute("height"))
            .and_then(|h| h.parse::<u32>().ok())
            .unwrap_or(0);
        eh || (!(!ev && eheight != 0) && tt.contains(' '))
    } else {
        false
    };
    let ext_ver = matches!(
        eff_tt_repres,
        "ShowAuto" | "ShowTop" | "ShowLeft" | "ShowBottom" | "ShowRight"
    ) && ext_node.is_some_and(|e| e.attribute("verStretch") == Some("true"));
    let rich_stretch = stretch_mode_attr(eff_hor || ext_hor, eff_ver || ext_ver);
    let rich_fe = if rich_stretch.is_empty() {
        String::new()
    } else {
        format!("<hlfl:fe{rich_stretch}/>")
    };

    let disabled = b.attribute("enabled") == Some("false");
    let hidden = b.attribute("visible") == Some("false");
    let rich_flags = format!(
        "{}{}",
        if hidden { " visible=\"false\"" } else { "" },
        if disabled { " enabled=\"false\"" } else { "" }
    );
    let child_flags = format!(
        "{}{}",
        if hidden {
            " visible=\"false\" groupVisible=\"false\""
        } else {
            ""
        },
        if disabled {
            " enabled=\"false\" groupEnabled=\"false\""
        } else {
            ""
        }
    );
    let def_attr = if b.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let skip = match b.attribute("skipOnInput") {
        Some("false") => "",
        Some("true") => " skip=\"true\"",
        _ => {
            let no_skip = if is_v85 {
                b.attribute("buttonImportance") == Some("Main")
            } else {
                b.attribute("defButton") == Some("true")
            };
            if no_skip { "" } else { " skip=\"true\"" }
        }
    };

    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let plcm_attr = ext_plcm
        .map(|p| format!(" extTooltipPlcm=\"{p}\""))
        .unwrap_or_default();
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{plcm_attr}><hlfl:e formItem=\"{n_esc}\"{rich_flags}/>{rich_fe}</hlfl:elem>"
        ),
    );
    if ext_plcm.is_some()
        && let Some(tt) = tooltip_text.as_deref()
    {
        emit_hyperlink_ext_tooltip(
            o,
            name,
            ext_node,
            eff_tt_repres,
            tt,
            ext_formatted,
            &child_flags,
        );
    }

    let balloon_tooltip = match tooltip_text.as_deref() {
        Some(t) if eff_tt_repres == "Balloon" => format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)),
        _ => String::new(),
    };
    let width_attr = b
        .attribute("width")
        .filter(|w| *w != "0")
        .map(|w| format!(" width=\"{}\"", esc(w)))
        .unwrap_or_default();
    let height_attr = b
        .attribute("height")
        .filter(|h| *h != "0")
        .map(|h| format!(" height=\"{}\"", esc(h)))
        .unwrap_or_default();
    let auto_max_w = b.attribute("autoMaxWidth") != Some("false");
    let text_max_w = if auto_max_w {
        " maxWidth=\"40\"".to_string()
    } else {
        b.attribute("maxWidth")
            .filter(|m| *m != "0")
            .map(|m| format!(" maxWidth=\"{}\"", esc(m)))
            .unwrap_or_default()
    };
    let img_max_w = if auto_max_w {
        String::new()
    } else {
        b.attribute("maxWidth")
            .filter(|m| *m != "0")
            .map(|m| format!(" maxWidth=\"{}\"", esc(m)))
            .unwrap_or_default()
    };
    let max_h_attr = if b.attribute("autoMaxHeight") == Some("false") {
        b.attribute("maxHeight")
            .filter(|m| *m != "0")
            .map(|m| format!(" maxHeight=\"{}\"", esc(m)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let grid_align_own = format!(
        "{}{}",
        b.attribute("groupHAlign")
            .map(|a| format!(" gridHAlign=\"{}\"", esc(a)))
            .unwrap_or_default(),
        b.attribute("groupVAlign")
            .map(|a| format!(" gridVAlign=\"{}\"", esc(a)))
            .unwrap_or_default()
    );
    let text_fnt = if is_v85 {
        String::new()
    } else {
        lf(b, "fnt")
            .map(|f| {
                f.document().input_text()[f.range()]
                    .replacen("<lf:fnt", "<hlfl:fnt", 1)
                    .replace("</lf:fnt>", "</hlfl:fnt>")
            })
            .unwrap_or_default()
    };
    let text_colors = format!(
        "{}{}",
        if is_v85 {
            String::new()
        } else {
            single_color(b, "txtClr").unwrap_or_default()
        },
        single_color(b, "bkClr").unwrap_or_default()
    );
    let img_txt_clr = single_color(b, "txtClr")
        .unwrap_or_else(|| "<hlfl:txtClr>#1C55AE</hlfl:txtClr>".to_string());
    let rows_attr = b
        .attribute("titleRowsCount")
        .map(|r| format!(" minTitleRowsCount=\"{}\"", esc(r)))
        .unwrap_or_default();
    let text_cats = if can_wrap {
        "<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item>"
    } else {
        "<hlfl:item>Primary</hlfl:item>"
    };
    let title_elem = if title.is_empty() {
        String::new()
    } else {
        format!("<hlfl:title>{}</hlfl:title>", esc(&title))
    };

    match (has_image, has_label) {
        (false, _) => {
            o.item(
                &format!("{name}#text"),
                Some(&rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"true\"{rows_attr}>{text_fnt}{balloon_tooltip}{shortcut}{text_colors}\
<hlfl:e formItem=\"{n_esc}\"{child_flags}{def_attr}{skip}>{title_elem}<hlfl:cats>{text_cats}</hlfl:cats></hlfl:e>\
<hlfl:fe{width_attr} minWidth=\"1\"{text_max_w}{height_attr} minHeight=\"1\"{max_h_attr}{content_stretch}{grid_align_own}/></hlfl:elem>"
                ),
            );
        }
        (true, false) => {
            let pic = picture.unwrap_or_default();
            o.item(
                &format!("{name}#image"),
                Some(&rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\">{balloon_tooltip}{shortcut}{pic}{img_txt_clr}\
<hlfl:e formItem=\"{n_esc}\"{child_flags}{def_attr}{skip}><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe{width_attr} minWidth=\"1\"{img_max_w}{height_attr} minHeight=\"1\"{max_h_attr}{content_stretch}{grid_align_own}/></hlfl:elem>"
                ),
            );
        }
        (true, true) => {
            let pic = picture.unwrap_or_default();
            let grp = format!("{name}#group");
            let grp_fe_inner =
                format!("{width_attr}{height_attr}{content_stretch}{grid_align_own}");
            let grp_fe = if grp_fe_inner.is_empty() {
                String::new()
            } else {
                format!("<hlfl:fe{grp_fe_inner}/>")
            };
            o.item(
                &grp,
                Some(&rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:LogGroup\" role=\"HyperlinkButtonGroupRole\">\
<hlfl:e formItem=\"{n_esc}\"{child_flags}/>{grp_fe}\
<hlfl:fg grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\" vAlign=\"Center\" align=\"None\"/></hlfl:elem>"
                ),
            );
            o.item(
                &format!("{name}#image"),
                Some(&grp),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\">{balloon_tooltip}{shortcut}{pic}{img_txt_clr}\
<hlfl:e formItem=\"{n_esc}\"{child_flags} skip=\"true\"/>\
<hlfl:fe minWidth=\"1\"{img_max_w}{height_attr} minHeight=\"1\"{max_h_attr} gridWidth=\"1\" gridHeight=\"1\" gridHAlign=\"Center\" gridVAlign=\"Center\"/></hlfl:elem>"
                ),
            );
            o.item(
                &format!("{name}#text"),
                Some(&grp),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"true\"{rows_attr}>{text_fnt}{balloon_tooltip}{shortcut}{text_colors}\
<hlfl:e formItem=\"{n_esc}\"{child_flags}{def_attr}{skip}>{title_elem}<hlfl:cats>{text_cats}</hlfl:cats></hlfl:e>\
<hlfl:fe minWidth=\"1\"{text_max_w}{height_attr} minHeight=\"1\"{max_h_attr}{content_stretch} gridLeft=\"1\" gridWidth=\"1\" gridHeight=\"1\" gridHAlign=\"Center\" gridVAlign=\"Center\"/></hlfl:elem>"
                ),
            );
        }
    }
    Ok(())
}

struct LabelShape {
    fe: String,
    stretch: Option<&'static str>,
    wraps: bool,
    hor_auto: bool,
}

impl LabelShape {
    fn cats(&self, own: &str) -> String {
        let mut c = String::new();
        if own == "ExtTooltip" {
            c.push_str("<hlfl:item>ExtTooltip</hlfl:item>");
        }
        if self.wraps {
            c.push_str("<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>");
        }
        if own != "ExtTooltip" {
            c.push_str(&format!("<hlfl:item>{own}</hlfl:item>"));
        }
        if self.wraps && self.hor_auto {
            c.push_str("<hlfl:item>ContentStretchableMode</hlfl:item>");
        }
        c.push_str("<hlfl:item>AmpersandIsData</hlfl:item>");
        c
    }
}

fn label_shape(n: Node, title: &str, _hyper: bool) -> LabelShape {
    let attr = |a: &str| n.attribute(a).filter(|v| !v.is_empty());
    let num = |a: &str| attr(a).filter(|v| *v != "0");
    let hor = attr("horStretch");
    let ver = attr("verStretch");
    let height = num("height");
    let own_max_height = attr("autoMaxHeight") == Some("false") && num("maxHeight").is_some();
    let wraps = hor != Some("false")
        && ver != Some("false")
        && height.is_none()
        && !own_max_height
        && title.contains(' ');
    let h = hor.map_or(wraps, |v| v == "true");
    let v = ver == Some("true");
    let stretch = match (h, v) {
        (true, true) => Some("Any"),
        (true, false) => Some("Hor"),
        (false, true) => Some("Ver"),
        (false, false) => None,
    };
    let mut fe = String::new();
    if let Some(w) = num("width") {
        fe.push_str(&format!(" width=\"{}\"", esc(w)));
    }
    fe.push_str(" minWidth=\"1\"");
    if attr("autoMaxWidth") == Some("false") {
        if let Some(m) = num("maxWidth") {
            fe.push_str(&format!(" maxWidth=\"{}\"", esc(m)));
        }
    } else {
        fe.push_str(" maxWidth=\"40\"");
    }
    if let Some(hh) = height {
        fe.push_str(&format!(" height=\"{}\"", esc(hh)));
    }
    if own_max_height && let Some(m) = num("maxHeight") {
        fe.push_str(&format!(" maxHeight=\"{}\"", esc(m)));
    }
    if let Some(st) = stretch {
        fe.push_str(&format!(" stretch=\"{st}\""));
    }
    for (a, f) in [("groupHAlign", "gridHAlign"), ("groupVAlign", "gridVAlign")] {
        if let Some(v) = attr(a).filter(|v| *v != "Auto") {
            fe.push_str(&format!(" {f}=\"{}\"", esc(v)));
        }
    }
    LabelShape {
        fe,
        stretch,
        wraps,
        hor_auto: hor.is_none(),
    }
}

struct ShownTooltip {
    name: String,
    text: String,
    formatted: bool,
    h_align: String,
    v_align: String,
    font: String,
    shape: LabelShape,
    plcm: &'static str,
}

impl ShownTooltip {
    fn write(&self, o: &mut Out, rich: &str, hidden: bool) {
        let t_esc = esc(&self.name);
        let tip_rich = format!("{}#richGroup", self.name);
        let group_vis = if hidden {
            " groupVisible=\"false\""
        } else {
            ""
        };
        o.item(
            &tip_rich,
            Some(rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{t_esc}\"{group_vis}><hlfl:cats><hlfl:item>\
ExtTooltip</hlfl:item></hlfl:cats></hlfl:e>{}</hlfl:elem>",
                self.shape
                    .stretch
                    .map(|st| format!("<hlfl:fe stretch=\"{st}\"/>"))
                    .unwrap_or_default()
            ),
        );
        o.item(
            &self.name,
            Some(&tip_rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"{}\"{}{}>{}<hlfl:e formItem=\"{t_esc}\"{group_vis}><hlfl:title>{}\
</hlfl:title><hlfl:cats>{}</hlfl:cats></hlfl:e><hlfl:fe{}/></hlfl:elem>",
                esc(&self.h_align),
                self.v_align,
                if self.formatted {
                    " formatted=\"true\""
                } else {
                    ""
                },
                self.font,
                esc(&self.text),
                self.shape.cats("ExtTooltip"),
                self.shape.fe
            ),
        );
    }
}

fn shown_ext_tooltip(n: Node, repres: Option<&str>) -> Result<Option<ShownTooltip>, String> {
    let plcm = match repres {
        Some("ShowAuto") => "Auto",
        Some("ShowTop") => "Top",
        Some("ShowLeft") => "Left",
        Some("ShowBottom") => "Bottom",
        Some("ShowRight") => "Right",
        _ => return Ok(None),
    };
    let item = n.attribute("name").unwrap_or_default();
    let Some(tip) = lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| {
            c.has_tag_name((NS_LF, "extTooltip")) || c.has_tag_name((NS_LF, "extTooltipRef"))
        })
    else {
        return Err(format!("the layout of {item}: its extended tooltip"));
    };
    let name = tip.attribute("name").unwrap_or_default().to_string();
    let title = lf(tip, "title");
    let own = title
        .and_then(|t| lf(t, "str"))
        .and_then(|t| t.text())
        .filter(|t| !t.is_empty());
    let formatted = own.is_some()
        && title
            .and_then(|t| lf(t, "formatted"))
            .and_then(|f| f.text())
            == Some("true");
    let Some(text) = own.or_else(|| {
        lf(n, "tooltip")
            .and_then(|t| t.text())
            .filter(|t| !t.is_empty())
    }) else {
        return Ok(None);
    };
    let mut h_align = "Left".to_string();
    let mut v_align = " vAlign=\"Auto\"".to_string();
    if let Some(d) = lf(tip, "textData") {
        if let Some(h) = d.attribute("hAlign") {
            h_align = h.to_string();
        }
        if let Some(v) = d.attribute("vAlign") {
            v_align = if v == "Center" {
                String::new()
            } else {
                format!(" vAlign=\"{}\"", esc(v))
            };
        }
    }
    Ok(Some(ShownTooltip {
        name,
        text: text.to_string(),
        formatted,
        h_align,
        v_align,
        font: lf(tip, "fnt")
            .map(|f| retagged(f, "hlfl:fnt"))
            .unwrap_or_default(),
        shape: label_shape(tip, text, false),
        plcm,
    }))
}

fn retagged(n: Node, tag: &str) -> String {
    let raw = &n.document().input_text()[n.range()];
    let own = raw[1..].split([' ', '>', '/']).next().unwrap_or_default();
    raw.replacen(&format!("<{own}"), &format!("<{tag}"), 1)
        .replacen(&format!("</{own}>"), &format!("</{tag}>"), 1)
}

fn has_ext_tooltip(n: Node) -> bool {
    lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .any(|c| c.has_tag_name((NS_LF, "extTooltip")) || c.has_tag_name((NS_LF, "extTooltipRef")))
}

fn has_tooltip_text(n: Node) -> bool {
    let own = lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "extTooltip")))
        .and_then(|t| lf(t, "title"))
        .and_then(|t| lf(t, "str"));
    [own, lf(n, "tooltip")]
        .into_iter()
        .flatten()
        .any(|t| t.text().is_some_and(|t| !t.is_empty()))
}

pub(crate) fn plain_tooltip(repres: Option<&str>) -> bool {
    matches!(repres, None | Some("Auto" | "Balloon"))
}

fn label_decoration(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let is_v85 = is_v85_iface(form.cfg);
    let name = n.attribute("name").unwrap_or_default();
    let title_node = lf(n, "title");
    let title = title_node
        .and_then(|t| lf(t, "str"))
        .and_then(|t| t.text())
        .unwrap_or_default();
    let formatted = title_node
        .and_then(|t| lf(t, "formatted"))
        .and_then(|t| t.text())
        == Some("true");
    let mut h_align = "Left";
    let mut hyper = false;
    let mut v_align = " vAlign=\"Auto\"".to_string();
    let mut title_rows = String::new();
    if let Some(d) = lf(n, "textData") {
        for a in d.attributes() {
            match a.name() {
                "clearEvents" => {}
                "titleHeight" => title_rows = format!(" minTitleRowsCount=\"{}\"", esc(a.value())),
                "hAlign" => h_align = a.value(),
                "vAlign" => {
                    v_align = if a.value() == "Center" {
                        String::new()
                    } else {
                        format!(" vAlign=\"{}\"", esc(a.value()))
                    }
                }
                "hyper" if a.value() == "true" => hyper = true,
                other => return Err(format!("the layout of the label {name} with {other}")),
            }
        }
    }
    let shape = label_shape(n, title, hyper);
    let hidden = n.attribute("visible") == Some("false");
    let disabled = n.attribute("enabled") == Some("false");
    let rich_vis = format!(
        "{}{}",
        if hidden { " visible=\"false\"" } else { "" },
        if disabled { " enabled=\"false\"" } else { "" }
    );
    let child_vis = format!(
        "{}{}",
        if hidden {
            " visible=\"false\" groupVisible=\"false\""
        } else {
            ""
        },
        if disabled {
            " enabled=\"false\" groupEnabled=\"false\""
        } else {
            ""
        }
    );
    let repres = n
        .attribute("tooltipRepres")
        .filter(|_| !is_v85 && has_ext_tooltip(n));
    let tip = shown_ext_tooltip(n, repres)?;
    let button = repres == Some("Button") && has_tooltip_text(n);
    let bits = |st: Option<&str>| match st {
        Some("Hor") => 1,
        Some("Ver") => 2,
        Some("Any") => 3,
        _ => 0,
    };
    let rich_stretch = match bits(shape.stretch) | bits(tip.as_ref().and_then(|t| t.shape.stretch))
    {
        1 => "<hlfl:fe stretch=\"Hor\"/>",
        2 => "<hlfl:fe stretch=\"Ver\"/>",
        3 => "<hlfl:fe stretch=\"Any\"/>",
        _ => "",
    };
    let plcm = match &tip {
        Some(t) => format!(" extTooltipPlcm=\"{}\"", t.plcm),
        None if button => " extTooltipPlcm=\"Right\"".to_string(),
        None => String::new(),
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{plcm}><hlfl:e formItem=\"{n_esc}\"{rich_vis}/>{rich_stretch}</hlfl:elem>"
        ),
    );
    if let Some(t) = &tip {
        t.write(o, &rich, hidden);
    }
    if button {
        let tip_state = if hidden {
            " groupVisible=\"false\""
        } else {
            ""
        };
        ext_tooltip_button_of(o, n, None, &child_vis, tip_state)?;
    }
    let font = lf(n, "fnt")
        .map(|f| f.document().input_text()[f.range()].replacen("<lf:fnt", "<hlfl:fnt", 1))
        .unwrap_or_default();
    let text_color = single_color(n, "txtClr").unwrap_or_default();
    let data = lf(n, "textData");
    let of_data = |tag: &str| {
        data.and_then(|d| lf(d, tag))
            .map(|c| retagged(c, &format!("hlfl:{tag}")))
            .unwrap_or_default()
    };
    let border = if is_v85 {
        String::new()
    } else {
        of_data("brdClr") + &of_data("brd")
    };
    let short_cut = lf(n, "stcut")
        .map(|c| retagged(c, "hlfl:shortCut"))
        .unwrap_or_default();
    let font = format!("{short_cut}{text_color}{}{border}{font}", of_data("bkClr"));
    let tooltip = lf(n, "tooltip")
        .and_then(|t| t.text())
        .filter(|_| {
            (o.platform || !hyper) && (is_v85 || plain_tooltip(n.attribute("tooltipRepres")))
        })
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let skip = if n.attribute("skipOnInput") == Some("false") || (hyper && !o.platform) {
        ""
    } else {
        " skip=\"true\""
    };
    let cats = shape.cats("Primary");
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the label {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"{h_align}\"{v_align}{}{}{title_rows}>{tooltip}{font}<hlfl:e formItem=\"{n_esc}\"{child_vis}\
{skip}>{}<hlfl:cats>{cats}</hlfl:cats></hlfl:e><hlfl:fe{}/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            if formatted { " formatted=\"true\"" } else { "" },
            if hyper { " hyper=\"true\"" } else { "" },
            if title.is_empty() || title_node.is_none() && o.platform {
                String::new()
            } else {
                format!("<hlfl:title>{}</hlfl:title>", esc(title))
            },
            shape.fe,
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn picture_decoration(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let compat = super::session::compat_code(form.cfg);
    let is_v85 = is_v85_iface(form.cfg);
    let mode_old = !o.platform && compat <= 80306;
    if mode_old && n.attribute("visible") == Some("false") {
        return Ok(());
    }
    let data = lf(n, "pictureData");
    let own = data.and_then(|d| lf(d, "pic")).and_then(|p| {
        let url = p
            .attribute("url")
            .filter(|u| u.starts_with("e1cib/formpict?") || u.starts_with("v8res://"))?;
        let t = p.attribute("t");
        (p.attributes().count() == 1 + usize::from(t.is_some())).then_some((t, url))
    });
    let mut attrs = String::new();
    let mut pic_text: Option<&str> = None;
    if let Some(d) = data {
        if d.attribute("hyper") == Some("true") {
            attrs.push_str(" hyper=\"true\"");
        }
        if let Some(ps) = d.attribute("pictureSize").filter(|v| *v != "RealSize") {
            attrs.push_str(&format!(" pictureSize=\"{}\"", esc(ps)));
        }
        if d.attribute("zoomable") == Some("true") {
            attrs.push_str(" zoom=\"true\"");
        }
        if let Some(sc) = d.attribute("imageScale").filter(|v| *v != "100") {
            attrs.push_str(&format!(" imageScale=\"{}\"", esc(sc)));
        }
        if d.attribute("startDrag") == Some("true") {
            attrs.push_str(" startDrag=\"true\"");
        }
        if d.attribute("drag") == Some("true") {
            attrs.push_str(" drag=\"true\"");
        }
        if let Some(fdm) = d.attribute("fileDragMode").filter(|v| *v != "AsFileRef") {
            attrs.push_str(&format!(" fileDragMode=\"{}\"", esc(fdm)));
        }
        pic_text = d
            .attribute("picText")
            .or_else(|| lf(d, "picText").and_then(|t| t.text()))
            .filter(|s| !s.is_empty());
    }
    let pic = match (own, data.and_then(|d| lf(d, "pic"))) {
        (Some((t, url)), _) => format!(
            "<hlfl:pic{} url=\"{}\"/>",
            t.map(|t| format!(" t=\"{}\"", esc(t))).unwrap_or_default(),
            esc(url)
        ),
        (None, Some(p)) => p
            .attribute("ref")
            .and_then(|r| {
                let (prefix, pic) = r.split_once(':')?;
                let t = p.attribute("t");
                (p.lookup_namespace_uri(Some(prefix)) == Some("http://v8.1c.ru/8.1/data/ui")
                    && p.attributes().count() == 1 + usize::from(t.is_some())
                    && t.is_none_or(|t| t == "false"))
                .then(|| {
                    format!(
                        "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d5p1:{}\"/>",
                        if t.is_some() { " t=\"false\"" } else { "" },
                        esc(pic)
                    )
                })
            })
            .ok_or_else(|| format!("the layout of the picture decoration {name}: its picture"))?,
        (None, None) => String::new(),
    };
    let tooltip_repres = n.attribute("tooltipRepres");
    let tooltip = if matches!(tooltip_repres, None | Some("Auto" | "Balloon")) {
        lf(n, "tooltip")
            .and_then(|t| t.text())
            .filter(|t| !t.is_empty())
            .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let pic_txt = pic_text
        .map(|t| format!("<hlfl:picTxt>{}</hlfl:picTxt>", esc(t)))
        .unwrap_or_default();
    let short_cut = lf(n, "stcut")
        .map(|s| {
            let text = &s.document().input_text()[s.range()];
            text.replacen("<lf:stcut", "<hlfl:shortCut", 1).replacen(
                "</lf:stcut>",
                "</hlfl:shortCut>",
                1,
            )
        })
        .unwrap_or_default();
    let color_node = lf(n, "txtClr").or_else(|| data.and_then(|d| lf(d, "picClr")));
    let (txt_clr, pic_clr) = match color_node {
        Some(c) => {
            let raw = &c.document().input_text()[c.range()];
            let tag = c.tag_name().name();
            let tc = raw
                .replacen(&format!("<lf:{tag}"), "<hlfl:txtClr", 1)
                .replacen(&format!("</lf:{tag}>"), "</hlfl:txtClr>", 1);
            let pc = raw
                .replacen(&format!("<lf:{tag}"), "<hlfl:picClr", 1)
                .replacen(&format!("</lf:{tag}>"), "</hlfl:picClr>", 1);
            (tc, pc)
        }
        None => (String::new(), String::new()),
    };
    let retag = |c: Node, tag: &str| -> String {
        let raw = &c.document().input_text()[c.range()];
        let open_lf = format!("<lf:{tag}");
        let close_lf = format!("</lf:{tag}>");
        let open_hl = format!("<hlfl:{tag}");
        let close_hl = format!("</hlfl:{tag}>");
        if raw.starts_with(&open_lf) {
            raw.replacen(&open_lf, &open_hl, 1)
                .replacen(&close_lf, &close_hl, 1)
        } else {
            raw.replacen(&format!("<{tag}"), &open_hl, 1).replacen(
                &format!("</{tag}>"),
                &close_hl,
                1,
            )
        }
    };
    let (brd_clr, brd) = if !is_v85 {
        let bc = data
            .and_then(|d| lf(d, "brdClr"))
            .map(|c| retag(c, "brdClr"))
            .unwrap_or_default();
        let b = data
            .and_then(|d| lf(d, "brd"))
            .map(|c| retag(c, "brd"))
            .unwrap_or_default();
        (bc, b)
    } else {
        (String::new(), String::new())
    };
    let fnt = lf(n, "fnt").map(|f| retag(f, "fnt")).unwrap_or_default();
    let background = data
        .and_then(|d| lf(d, "backgroundShowMode"))
        .and_then(|b| b.text())
        .filter(|b| !b.is_empty() && *b != "Auto")
        .map(|b| {
            format!(
                "<hlfl:backgroundShowMode>{}</hlfl:backgroundShowMode>",
                esc(b)
            )
        })
        .unwrap_or_default();

    let width = n
        .attribute("width")
        .filter(|v| !v.is_empty() && *v != "0")
        .or_else(|| mode_old.then_some("12"))
        .map(|v| format!(" width=\"{}\"", esc(v)))
        .unwrap_or_default();
    let max_width = if n.attribute("autoMaxWidth") == Some("false") {
        n.attribute("maxWidth")
            .filter(|v| !v.is_empty() && *v != "0")
            .map(|v| format!(" maxWidth=\"{}\"", esc(v)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let height = n
        .attribute("height")
        .filter(|v| !v.is_empty() && *v != "0")
        .or_else(|| mode_old.then_some("5"))
        .map(|v| format!(" height=\"{}\"", esc(v)))
        .unwrap_or_default();
    let max_height = if n.attribute("autoMaxHeight") == Some("false") {
        n.attribute("maxHeight")
            .filter(|v| !v.is_empty() && *v != "0")
            .map(|v| format!(" maxHeight=\"{}\"", esc(v)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let stretch_val = match (
        n.attribute("horStretch") == Some("true"),
        n.attribute("verStretch") == Some("true"),
    ) {
        (true, true) => Some("Any"),
        (true, false) => Some("Hor"),
        (false, true) => Some("Ver"),
        (false, false) => None,
    };
    let stretch = stretch_val
        .map(|s| format!(" stretch=\"{s}\""))
        .unwrap_or_default();
    let grid_h = n
        .attribute("groupHAlign")
        .filter(|v| !v.is_empty() && *v != "Auto")
        .map(|a| format!(" gridHAlign=\"{}\"", esc(a)))
        .unwrap_or_default();
    let grid_v = n
        .attribute("groupVAlign")
        .filter(|v| !v.is_empty() && *v != "Auto")
        .map(|a| format!(" gridVAlign=\"{}\"", esc(a)))
        .unwrap_or_default();

    let hidden = n.attribute("visible") == Some("false");
    let disabled = n.attribute("enabled") == Some("false");
    let rich_state = format!(
        "{}{}",
        if hidden { " visible=\"false\"" } else { "" },
        if disabled { " enabled=\"false\"" } else { "" }
    );
    let img_state = format!(
        "{}{}",
        if hidden {
            " visible=\"false\" groupVisible=\"false\""
        } else {
            ""
        },
        if disabled {
            " enabled=\"false\" groupEnabled=\"false\""
        } else {
            ""
        }
    );
    let skip = if n.attribute("skipOnInput") == Some("false") {
        ""
    } else {
        " skip=\"true\""
    };
    let tip = shown_ext_tooltip(n, tooltip_repres)?;
    if tip.is_some() && is_v85 {
        return Err(format!(
            "the layout of the picture decoration {name}: its extended tooltip shown in the interface 8.5"
        ));
    }
    let tip_stretch = tip.as_ref().and_then(|t| t.shape.stretch);
    let bits = |st: Option<&str>| match st {
        Some("Hor") => 1,
        Some("Ver") => 2,
        Some("Any") => 3,
        _ => 0,
    };
    let rich_fe = match bits(stretch_val) | bits(tip_stretch) {
        1 => "<hlfl:fe stretch=\"Hor\"/>",
        2 => "<hlfl:fe stretch=\"Ver\"/>",
        3 => "<hlfl:fe stretch=\"Any\"/>",
        _ => "",
    };
    let plcm = tip
        .as_ref()
        .map(|t| format!(" extTooltipPlcm=\"{}\"", t.plcm))
        .unwrap_or_default();

    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{plcm}><hlfl:e formItem=\"{n_esc}\"{rich_state}/>{rich_fe}</hlfl:elem>"
        ),
    );
    if let Some(t) = &tip {
        t.write(o, &rich, hidden);
    }
    let cm = context_menu_name(n)
        .ok_or_else(|| format!("the context menu of the picture decoration {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Image\"{attrs}>{tooltip}{pic_txt}{short_cut}{pic}{txt_clr}{brd_clr}{brd}{fnt}\
{background}{pic_clr}<hlfl:e formItem=\"{n_esc}\"{img_state}{skip}><hlfl:cats>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe{width} minWidth=\"1\"{max_width}{height} minHeight=\"1\"\
{max_height}{stretch}{grid_h}{grid_v}/><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn free_addition(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let elem = match n.attribute("kind") {
        Some("SearchStringRepresentation") => {
            if super::generated::is_version_85(form.cfg) {
                "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\" \
useStdFontForWidthCalculate=\"true\"><hlfl:pict url=\"v8res://core/_search.zip\"/>"
                    .to_string()
            } else {
                "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">"
                    .to_string()
            }
        }
        Some("ViewStatusRepresentation") => "<hlfl:elem xsi:type=\"hlfl:ViewStatus\">".to_string(),
        k => return Err(format!("the layout of the addition {name} ({k:?})")),
    };
    let width = if n.attribute("kind") == Some("ViewStatusRepresentation") {
        30
    } else {
        10
    };
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    let cm =
        context_menu_name(n).ok_or_else(|| format!("the context menu of the addition {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "{elem}<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe \
width=\"{width}\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn mark_not_shown(o: &mut Out, start: usize, name: &str, page: bool) {
    let own = format!("<hlfl:e formItem=\"{}\"", esc(name));
    let mut out = String::with_capacity(o.xml.len() - start + 256);
    let mut rest = &o.xml[start..];
    let mut nth = 0;
    let mut menus: Vec<&str> = Vec::new();
    while let Some(at) = rest.find("<hlfl:e formItem=\"") {
        let head = &rest[..at];
        let tail = &rest[at..];
        let prefix = "<hlfl:e formItem=\"".len();
        let close = tail[prefix..]
            .find('"')
            .map_or(tail.len(), |e| prefix + e + 1);
        out.push_str(head);
        out.push_str(&tail[..close]);
        let mut menu = head.ends_with("<hlfl:elem xsi:type=\"hlfl:ContextMenu\">");
        if let Some((_, item)) = head.rsplit_once("<hlfl:item name=\"") {
            let parent = (item.split_once("<hlfl:parent>"))
                .and_then(|(_, p)| p.split_once('<'))
                .map(|(p, _)| p);
            menu |= parent.is_some_and(|p| menus.contains(&p));
            if menu && let Some((of_menu, _)) = item.split_once('"') {
                menus.push(of_menu);
            }
        }
        let marked = tail[close..]
            .split_once('>')
            .is_some_and(|(a, _)| a.contains("groupVisible="));
        if tail.starts_with(&own) && tail[own.len()..].starts_with(['/', '>', ' ']) {
            nth += 1;
            out.push_str(match (page, nth) {
                (true, 1) => " visible=\"false\"",
                (true, 3) => " groupVisible=\"false\"",
                _ => " visible=\"false\" groupVisible=\"false\"",
            });
        } else if !menu && !marked {
            out.push_str(" groupVisible=\"false\"");
        }
        rest = &tail[close..];
    }
    out.push_str(rest);
    o.xml.truncate(start);
    o.xml.push_str(&out);
}

fn mark_bar_not_shown(o: &mut Out, start: usize, name: &str) {
    mark_not_shown(o, start, name, false);
    let own = format!("<hlfl:e formItem=\"{}\" visible=\"false\"", esc(name));
    if let Some(at) = o.xml[start..].find(&own) {
        let at = start + at + own.len();
        let group = " groupVisible=\"false\"";
        if o.xml[at..].starts_with(group) {
            o.xml.replace_range(at..at + group.len(), "");
        }
    }
}

fn items(o: &mut Out, node: Node, parent: &str, form: &Form) -> Result<(), String> {
    for n in node.children().filter(|n| n.is_element()) {
        let name = n.attribute("name").unwrap_or_default();
        if form.hidden.contains(name) {
            continue;
        }
        match n.tag_name().name() {
            "event" | "addProps" | "navigator" | "autoCommandBar" | "title" | "tooltip"
            | "commands" | "predefined" | "usualData" | "pageData" | "pagesData" | "menuData"
            | "titleTxtClr" | "titleFnt" | "mdcbc" | "codeButton" => {}
            "field" => {
                if !field_has_tdp(n) && field_is_current_data(o.desc, n) {
                    continue;
                }
                let untyped_fallback = !field_has_tdp(n) && desc_attribute_is_untyped(o.desc, n);
                match n.attribute("kind") {
                    Some("RadioButtonField") if untyped_fallback => {
                        if !has_values(n) {
                            continue;
                        }
                        field(o, n, parent, form)?;
                    }
                    Some(
                        "CalendarField"
                        | "PlannerField"
                        | "ChartField"
                        | "PeriodField"
                        | "SpreadsheetDocumentField"
                        | "PictureField"
                        | "HTMLDocumentField"
                        | "TextDocumentField"
                        | "FormattedDocumentField",
                    ) if untyped_fallback => field(o, n, parent, form)?,
                    Some("CalendarField") => calendar(o, n, parent)?,
                    Some("PlannerField") => planner(o, n, parent)?,
                    Some("ChartField") => chart(o, n, parent)?,
                    Some("PeriodField") => period(o, n, parent)?,
                    Some("SpreadsheetDocumentField") => spreadsheet(o, n, parent, form)?,
                    Some("RadioButtonField") => radio(o, n, parent, form)?,
                    Some("PictureField") => image(o, n, parent, form)?,
                    Some("HTMLDocumentField") => document(o, n, parent, "HTML", form)?,
                    Some("FormattedDocumentField") => document(o, n, parent, "FormattedDoc", form)?,
                    Some("TextDocumentField") => text_document(o, n, parent, form)?,
                    _ => field(o, n, parent, form)?,
                }
            }
            "table" => table(o, n, parent, form)?,
            "group" if n.attribute("kind") == Some("UsualGroup") => {
                let start = o.xml.len();
                usual_group(o, n, parent, form)?;
                if n.attribute("visible") == Some("false") {
                    mark_not_shown(o, start, name, false);
                }
            }
            "group" if n.attribute("kind") == Some("Pages") => {
                let start = o.xml.len();
                pages(o, n, parent, form)?;
                if n.attribute("visible") == Some("false") {
                    mark_not_shown(o, start, name, false);
                }
            }
            "group" if n.attribute("kind") == Some("Page") => page(o, n, parent, form)?,
            "group" if n.attribute("kind") == Some("ColumnGroup") => {
                created_column_group(o, n, parent, form)?
            }
            "group" if n.attribute("kind") == Some("CommandBar") => {
                let start = o.xml.len();
                command_bar_group(o, n, node, parent, form)?;
                if n.attribute("visible") == Some("false") {
                    mark_bar_not_shown(o, start, name);
                }
            }
            "button" if n.attribute("kind") == Some("UsualButton") => {
                usual_button(o, n, parent, form)?
            }
            "button" if n.attribute("kind") == Some("Hyperlink") => {
                hyperlink_button(o, n, parent, form)?
            }
            "decoration" if n.attribute("kind") == Some("Label") => {
                label_decoration(o, n, parent, form)?
            }
            "decoration" if n.attribute("kind") == Some("Picture") => {
                picture_decoration(o, n, parent, form)?
            }
            "addition" => free_addition(o, n, parent, form)?,
            "group" if matches!(n.attribute("kind"), Some("ButtonGroup" | "Popup")) => {}
            other => return Err(format!("the layout of the item {name} ({other})")),
        }
    }
    Ok(())
}

fn has_values(n: Node) -> bool {
    lf(n, "radioData")
        .and_then(|d| lf(d, "valList"))
        .is_some_and(|v| v.children().any(|c| c.tag_name().name() == "item"))
}

fn has_items(g: Node, form: &Form) -> bool {
    g.children().any(|c| {
        c.is_element()
            && matches!(
                c.tag_name().name(),
                "field" | "table" | "group" | "button" | "decoration" | "codeButton"
            )
            && c.attribute("userVisible") != Some("false")
            && !form
                .hidden
                .contains(c.attribute("name").unwrap_or_default())
            && !(c.tag_name().name() == "group"
                && matches!(c.attribute("kind"), Some("UsualGroup" | "Pages" | "Page"))
                && !has_items(c, form))
            && !(c.attribute("kind") == Some("RadioButtonField") && !has_values(c))
            && !(c.tag_name().name() == "group"
                && c.attribute("kind") == Some("CommandBar")
                && !bar_filled(c))
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UsualMngRepres {
    TitleHyperlink,
    Button,
    ButtonInParentElement,
}

fn usual_can_have_behavior(
    g: Node,
    bhv: &str,
    is_v85: bool,
    mng: UsualMngRepres,
    show_title_flag: bool,
    empty_title: bool,
) -> bool {
    if bhv == "Usual" {
        return true;
    }
    if is_v85 && bhv == "Collapsible" && mng == UsualMngRepres::ButtonInParentElement {
        return true;
    }
    if !show_title_flag {
        return false;
    }
    if empty_title && !is_v85 {
        return false;
    }
    if bhv == "PopUp" {
        for anc in g.ancestors().skip(1) {
            if anc.has_tag_name((NS_LF, "group"))
                && anc.attribute("kind") == Some("UsualGroup")
                && let Some(ad) = lf(anc, "usualData")
                && ad.attribute("bhv") == Some("PopUp")
            {
                let a_mng = match ad.attribute("mngRepres") {
                    Some("Button" | "Picture") => UsualMngRepres::Button,
                    Some("ButtonInParentElement") if is_v85 => {
                        UsualMngRepres::ButtonInParentElement
                    }
                    Some("ButtonInParentElement") => UsualMngRepres::Button,
                    _ => UsualMngRepres::TitleHyperlink,
                };
                let a_show = ad.attribute("showTitle") != Some("false");
                let a_empty = lf(anc, "title")
                    .and_then(|t| t.text())
                    .unwrap_or_default()
                    .is_empty()
                    && lf(ad, "titleDataPath")
                        .and_then(|t| t.text())
                        .unwrap_or_default()
                        .is_empty();
                if usual_can_have_behavior(anc, "PopUp", is_v85, a_mng, a_show, a_empty) {
                    return false;
                }
            }
        }
    }
    true
}

fn usual_group(o: &mut Out, g: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if !has_items(g, form) {
        return Ok(());
    }
    let refuse = |what: &str| Err(format!("the layout of the usual group {name} ({what})"));
    let data = lf(g, "usualData")
        .ok_or_else(|| format!("the layout of the usual group {name} without its data"))?;
    let is_v85 = o.v85;
    let is_v82 = is_v82_iface(form.cfg);
    let compat = super::session::compat_code(form.cfg);
    let repres = match data.attribute("repres") {
        None => {
            if o.platform {
                "WeakSeparation"
            } else {
                "None"
            }
        }
        Some("Auto") => {
            if is_v85 {
                "NormalSeparation"
            } else {
                "WeakSeparation"
            }
        }
        Some(r) => r,
    };
    let raw_bhv = match data.attribute("bhv") {
        None | Some("Auto") | Some("Usual") => "Usual",
        Some("Collapsible") => "Collapsible",
        Some("PopUp") => "PopUp",
        Some(b) => return refuse(&format!("the behaviour {b}")),
    };
    let show_title_flag = data.attribute("showTitle") != Some("false");
    let united = data.attribute("united") != Some("false");
    let show_as_card = is_v85 && data.attribute("showAsCard") == Some("true");
    let mng = match data.attribute("mngRepres") {
        None | Some("TitleHyperlink") => UsualMngRepres::TitleHyperlink,
        Some("Button" | "Picture") => UsualMngRepres::Button,
        Some("ButtonInParentElement") if is_v85 => UsualMngRepres::ButtonInParentElement,
        Some("ButtonInParentElement") => UsualMngRepres::Button,
        Some(m) => return refuse(&format!("the managed representation {m}")),
    };
    let title_data_path = lf(data, "titleDataPath")
        .and_then(|t| t.text())
        .filter(|s| !s.is_empty());
    let raw_title = lf(g, "title").and_then(|t| t.text()).unwrap_or_default();
    let empty_title = raw_title.is_empty() && title_data_path.is_none();

    let prepared_bhv = if raw_bhv == "Usual" {
        "Usual"
    } else if !usual_can_have_behavior(g, raw_bhv, is_v85, mng, show_title_flag, empty_title) {
        if raw_bhv == "Collapsible" {
            "Usual"
        } else if usual_can_have_behavior(
            g,
            "Collapsible",
            is_v85,
            mng,
            show_title_flag,
            empty_title,
        ) {
            "Collapsible"
        } else {
            "Usual"
        }
    } else if raw_bhv == "PopUp" && compat < 80312 {
        if usual_can_have_behavior(g, "Collapsible", is_v85, mng, show_title_flag, empty_title) {
            "Collapsible"
        } else {
            "Usual"
        }
    } else {
        raw_bhv
    };

    let eff_bhv =
        if show_as_card || (!united && !(is_v85 && mng == UsualMngRepres::ButtonInParentElement)) {
            "Usual"
        } else {
            prepared_bhv
        };

    let has_title = show_title_flag || (united && title_data_path.is_some());
    let title_text = if is_v85 && eff_bhv == "Collapsible" && empty_title {
        "Свернуть"
    } else {
        raw_title
    };

    let grouping = data.attribute("grouping").unwrap_or(if o.platform {
        "HorizontalIfPossible"
    } else {
        "Vertical"
    });
    let tooltip = lf(g, "tooltip")
        .and_then(|t| t.text())
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let tip = shown_ext_tooltip(g, g.attribute("tooltipRepres"))?;
    let tip_plcm = tip.as_ref().map(|t| match t.plcm {
        "Auto" | "Top" | "Left" if is_v85 => "Bottom",
        p => p,
    });
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/>{}</hlfl:elem>",
            tip_plcm
                .map(|p| format!(" extTooltipPlcm=\"{p}\""))
                .unwrap_or_default(),
            tip.as_ref()
                .map(|t| {
                    let bits = |st: Option<&str>| match st {
                        Some("Hor") => 1,
                        Some("Ver") => 2,
                        Some("Any") => 3,
                        _ => 0,
                    };
                    let own = u8::from(g.attribute("horStretch") == Some("true"))
                        | (u8::from(g.attribute("verStretch") == Some("true")) << 1);
                    match own | bits(t.shape.stretch) {
                        1 => "<hlfl:fe stretch=\"Hor\"/>",
                        2 => "<hlfl:fe stretch=\"Ver\"/>",
                        3 => "<hlfl:fe stretch=\"Any\"/>",
                        _ => "",
                    }
                })
                .unwrap_or_default()
        ),
    );
    if let Some(t) = &tip {
        t.write(o, &rich, g.attribute("visible") == Some("false"));
    }
    let stretch = g
        .attribute("horStretch")
        .map(|v| format!(" horStretch=\"{}\"", esc(v)))
        .unwrap_or_default()
        + &g.attribute("verStretch")
            .map(|v| format!(" verStretch=\"{}\"", esc(v)))
            .unwrap_or_default();
    let grouping = match grouping {
        "AutoScreenTypeSensitive" => {
            if is_v82 {
                "HorizontalIfPossible"
            } else {
                "AlwaysHorizontal"
            }
        }
        "Auto" => "HorizontalIfPossible",
        g => g,
    };
    let h_align = data
        .attribute("hAlign")
        .filter(|_| o.platform)
        .map(|a| format!(" hAlign=\"{}\"", esc(a)))
        .unwrap_or_default();
    let spacing = g
        .ancestors()
        .filter(|a| a.has_tag_name((NS_LF, "group")))
        .find_map(|a| lf(a, "usualData").and_then(|d| d.attribute("verticalSpacing")))
        .or_else(|| g.document().root_element().attribute("verticalSpacing"))
        .filter(|_| o.platform)
        .map(|a| format!(" verticalSpacing=\"{}\"", esc(a)))
        .unwrap_or_default();
    let h_spacing = data
        .attribute("horizontalSpacing")
        .filter(|_| o.platform)
        .map(|a| format!(" horizontalSpacing=\"{}\"", esc(a)))
        .unwrap_or_default();
    let v_align = data
        .attribute("vAlign")
        .filter(|_| o.platform)
        .unwrap_or("Auto");
    let fg = format!(
        "<hlfl:fg grouping=\"{}\"{h_spacing}{spacing}{h_align} vAlign=\"{}\"/>",
        esc(grouping),
        esc(v_align)
    );
    let (grid, grid_align_only, panel_wh) = {
        let mut fe_all = String::new();
        let mut fe_align = String::new();
        let mut fe_wh = String::new();
        for (from, to, skip_val, is_wh) in [
            ("width", "width", "0", true),
            ("height", "height", "0", true),
            ("groupHAlign", "gridHAlign", "Auto", false),
            ("groupVAlign", "gridVAlign", "Auto", false),
        ] {
            if let Some(a) = g
                .attribute(from)
                .filter(|v| !v.is_empty() && *v != skip_val)
            {
                let piece = format!(" {to}=\"{}\"", esc(a));
                fe_all.push_str(&piece);
                if is_wh {
                    fe_wh.push_str(&piece);
                } else {
                    fe_align.push_str(&piece);
                }
            }
        }
        let wrap = |s: String| {
            if s.is_empty() {
                s
            } else {
                format!("<hlfl:fe{s}/>")
            }
        };
        (wrap(fe_all), wrap(fe_align), fe_wh)
    };
    let format = data
        .attribute("format")
        .map(|f| format!(" formatString=\"{}\"", esc(f)))
        .unwrap_or_default();
    let repr_kind = if !united {
        if repres == "None" {
            "None"
        } else {
            "NoneBigTitle"
        }
    } else if is_v85 {
        "None"
    } else if is_v82 {
        match repres {
            "None" => "None",
            "StrongSeparation" => "GroupBox",
            "WeakSeparation" => "Line",
            "NormalSeparation" => "Margin",
            r => return refuse(&format!("the representation {r}")),
        }
    } else {
        match repres {
            "None" => "None",
            "WeakSeparation" => "NoneBigTitle",
            "NormalSeparation" => "Margin",
            "StrongSeparation" => "LeftLine",
            r => return refuse(&format!("the representation {r}")),
        }
    };
    let repr = if repr_kind == "None" {
        String::new()
    } else {
        format!(" repr=\"{repr_kind}\"")
    };
    let through_align = if !united || eff_bhv != "Usual" {
        false
    } else {
        match data.attribute("throughAlign") {
            Some("Use") => true,
            Some("DontUse") => false,
            _ => repres == "None",
        }
    };
    let through = if through_align {
        ""
    } else {
        " throughAlign=\"false\""
    };
    let united_attr = if !united { " united=\"false\"" } else { "" };
    let scroll_on_compress = !o.platform
        && !is_v82
        && eff_bhv != "PopUp"
        && data.attribute("scrollOnCompress") == Some("true");
    let stretch = if scroll_on_compress && g.attribute("horStretch").is_none() {
        format!(" horStretch=\"true\"{stretch}")
    } else {
        stretch
    };
    let scroll_attr = if scroll_on_compress {
        " scrollOnCompress=\"true\""
    } else {
        ""
    };
    let emit_scrl_children = |o: &mut Out, parent_lg: &str| -> Result<(), String> {
        if scroll_on_compress {
            let scrl = format!("{name}#scrl");
            let page = format!("{name}#scrl#page");
            let content = format!("{name}#scrl#page#content");
            o.item(
                &scrl,
                Some(parent_lg),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Pages\" tabs=\"None\"{stretch}><hlfl:e formItem=\"{n_esc}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>{grid}</hlfl:elem>"
                ),
            );
            o.item(
                &page,
                Some(&scrl),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:Page\" scrollOnCompress=\"true\"><hlfl:e formItem=\"{n_esc}\"/>{grid_align_only}{fg}</hlfl:elem>"
                ),
            );
            o.item(
                &content,
                Some(&page),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:LogGroup\"{stretch} throughAlign=\"false\" role=\"PageContentRole\">{tooltip}\
<hlfl:e formItem=\"{n_esc}\"/>{grid_align_only}{fg}</hlfl:elem>"
                ),
            );
            items(o, g, &content, form)
        } else {
            items(o, g, parent_lg, form)
        }
    };

    if !has_title {
        let (bhv, icon, margin, btn_in_parent) =
            if is_v85 && eff_bhv == "Collapsible" && mng == UsualMngRepres::ButtonInParentElement {
                (
                    " behavior=\"Collapsible\"",
                    " behaviorIcon=\"true\"",
                    " collapsibleLeftMargin=\"false\"",
                    " collapsibleButtonInParentElement=\"true\"",
                )
            } else {
                ("", "", "", "")
            };
        let bk = if is_v85 && eff_bhv != "Usual" {
            String::new()
        } else {
            colors(data)
        };
        o.item(
            name,
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:LogGroup\"{format}{repr}{stretch}{through}{united_attr}{bhv}{icon}{margin}{btn_in_parent}{scroll_attr}>{bk}<hlfl:fnt \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>{tooltip}<hlfl:e \
formItem=\"{n_esc}\"/>{grid}{fg}</hlfl:elem>"
            ),
        );
        return emit_scrl_children(o, name);
    }

    let is_v82_inline_title = eff_bhv == "Usual" && matches!(repr_kind, "GroupBox" | "Line");
    let wraps = !is_v82_inline_title && (title_text.contains(' ') || title_data_path.is_some());
    let (bhv, icon, margin, btn_in_parent) = match eff_bhv {
        "Usual" => ("", "", "", ""),
        "Collapsible" => {
            if is_v85 && mng == UsualMngRepres::ButtonInParentElement {
                (
                    " behavior=\"Collapsible\"",
                    " behaviorIcon=\"true\"",
                    " collapsibleLeftMargin=\"false\"",
                    " collapsibleButtonInParentElement=\"true\"",
                )
            } else {
                let icon = if mng == UsualMngRepres::Button {
                    " behaviorIcon=\"true\""
                } else {
                    ""
                };
                let margin = if !is_v85 && data.attribute("leftMargin") == Some("false") {
                    " collapsibleLeftMargin=\"false\""
                } else {
                    ""
                };
                (" behavior=\"Collapsible\"", icon, margin, "")
            }
        }
        "PopUp" => {
            let icon = if mng == UsualMngRepres::Button {
                " behaviorIcon=\"true\""
            } else {
                ""
            };
            (" behavior=\"PopUp\"", icon, "", "")
        }
        _ => ("", "", "", ""),
    };
    let untitled = (o.platform || raw_title.is_empty()) && title_text.is_empty();
    let title_look = if is_v82_inline_title {
        "<hlfl:fnt xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>"
            .to_string()
    } else {
        let mut look = String::new();
        if let Some(c) = lf(g, "titleTxtClr") {
            look.push_str(&color_as(c, "txtClr", 6));
        }
        if let Some(f) = lf(g, "titleFnt") {
            look.push_str(&f.document().input_text()[f.range()].replacen(
                "<lf:titleFnt",
                "<hlfl:fnt",
                1,
            ));
        }
        look
    };
    let inline_e = if is_v82_inline_title && !title_text.is_empty() {
        format!(
            "<hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title></hlfl:e>",
            esc(&title_text.replace(['\r', '\n'], " "))
        )
    } else {
        format!("<hlfl:e formItem=\"{n_esc}\"/>")
    };
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" showTitle=\"true\"{format}{repr}{stretch}{through}{united_attr}{bhv}{icon}{margin}{btn_in_parent}{scroll_attr}>\
{title_look}{tooltip}{inline_e}{grid}{fg}</hlfl:elem>"
        ),
    );
    if is_v82_inline_title {
        return emit_scrl_children(o, name);
    }
    let title_font = lf(g, "titleFnt")
        .map(|f| f.document().input_text()[f.range()].replacen("<lf:titleFnt", "<hlfl:fnt", 1))
        .unwrap_or_default();
    let popup = eff_bhv == "PopUp";
    let panel = format!("{name}#panel");
    let label_format = data
        .attribute("format")
        .map(|f| format!(" format=\"{}\"", esc(f)))
        .unwrap_or_default();
    let cats = |anchor: bool| {
        let mut s = String::from("<hlfl:item>Title</hlfl:item>");
        if wraps {
            s.push_str("<hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>");
        }
        s.push_str("<hlfl:item>Primary</hlfl:item>");
        if wraps {
            s.push_str("<hlfl:item>ContentStretchableMode</hlfl:item>");
        }
        if anchor {
            s.push_str("<hlfl:item>Anchor</hlfl:item>");
        }
        s.push_str("<hlfl:item>SlaveVisibility</hlfl:item>");
        if is_v85 && eff_bhv == "Collapsible" {
            s.push_str("<hlfl:item>CollapsibleGroupTitle</hlfl:item>");
        }
        s.push_str("<hlfl:item>GroupTitle</hlfl:item>");
        s
    };
    let title_fe = |anchor: bool| {
        let max_w = if is_v85 { "" } else { " maxWidth=\"40\"" };
        format!(
            "<hlfl:fe{max_w}{} gridHAlign=\"Left\" gridVAlign=\"Center\"{}/>",
            if wraps { " stretch=\"Hor\"" } else { "" },
            if anchor {
                format!(" anchorName=\"{}\"", esc(&panel))
            } else {
                String::new()
            }
        )
    };
    let with_title_group = eff_bhv != "Usual" && (mng == UsualMngRepres::Button || is_v85);
    let title_tag = if untitled {
        String::new()
    } else {
        format!("<hlfl:title>{}</hlfl:title>", esc(title_text))
    };
    if with_title_group {
        let title_group = format!("{name}#titleGroup");
        o.item(
            &title_group,
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:LogGroup\" role=\"HyperlinkButtonGroupRole\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats>\
<hlfl:item>Title</hlfl:item><hlfl:item>SlaveVisibility</hlfl:item><hlfl:item>GroupTitle</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe{} gridHAlign=\"Left\" gridVAlign=\"Center\"/><hlfl:fg grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\"/></hlfl:elem>",
                if wraps { " stretch=\"Hor\"" } else { "" }
            ),
        );
        let (btn_keep, btn_pic) = if is_v85 {
            ("", "v8res://core/_groupClosed.zip")
        } else {
            (" keepOriginalSize=\"true\"", "v8res://core/hideshow.zip")
        };
        o.item(
            &format!("{name}#titleBtn"),
            Some(&title_group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\"{btn_keep}><hlfl:pic url=\"{btn_pic}\"/>\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>BehaviorIcon</hlfl:item><hlfl:item>SlaveVisibility</hlfl:item></hlfl:cats>\
</hlfl:e><hlfl:fe gridVAlign=\"Center\"/></hlfl:elem>"
            ),
        );
        o.item(
            &format!("{name}#title"),
            Some(&title_group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{label_format} pseudoHyperlink=\"true\">{tooltip}<hlfl:e formItem=\"{n_esc}\">\
{title_tag}<hlfl:cats>{}</hlfl:cats></hlfl:e>{}</hlfl:elem>",
                cats(popup),
                title_fe(popup)
            ),
        );
    } else if popup {
        o.item(
            &format!("{name}#title"),
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"true\">{tooltip}<hlfl:e formItem=\"{n_esc}\">{title_tag}\
<hlfl:cats>{}</hlfl:cats></hlfl:e>{}</hlfl:elem>",
                cats(true),
                title_fe(true)
            ),
        );
    } else {
        let hyper = if eff_bhv == "Collapsible" {
            " hyper=\"true\""
        } else {
            ""
        };
        o.item(
            &format!("{name}#title"),
            Some(name),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"{label_format}{hyper}>{tooltip}{title_font}<hlfl:e formItem=\"{n_esc}\">{title_tag}\
<hlfl:cats>{}</hlfl:cats></hlfl:e>{}</hlfl:elem>",
                cats(false),
                title_fe(false)
            ),
        );
    }
    if !popup {
        return emit_scrl_children(o, name);
    }
    o.item(
        &panel,
        Some(name),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\"{stretch} apr=\"PopUp\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats>\
<hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe{panel_wh} anchorName=\"{p}\"/>{fg}</hlfl:elem>",
            p = esc(&panel)
        ),
    );
    items(o, g, &panel, form)?;
    if !is_v85 {
        let hover_pic = if is_v82 {
            ""
        } else {
            "<hlfl:hoverPic gx=\"0\" url=\"v8res://core/CloseMedium_Hover.zip\"/>"
        };
        o.item(
            &format!("{name}#CloseBtn"),
            Some(&panel),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Image\" hyper=\"true\" pictureSize=\"AutoSizeIgnoreScale\"><hlfl:tooltip>Закрыть</hlfl:tooltip>\
<hlfl:pic gx=\"0\" url=\"v8res://core/CloseMedium.zip\"/>{hover_pic}\
<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>CloseBtnImage</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>"
            ),
        );
    }
    Ok(())
}

fn calendar(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "calendarData")
        .ok_or_else(|| format!("the layout of the calendar {name} without its data"))?;
    if !untitled(o, n) {
        return Err(format!("the layout of the calendar {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"),
    );
    let sel = data
        .attribute("dateSel")
        .map(|v| format!(" dateSel=\"{}\"", esc(v)))
        .unwrap_or_default();
    let size = |a: &str| data.attribute(a).unwrap_or("10").to_string();
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Calendar\"{sel}><hlfl:brd width=\"1\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">Single</style></hlfl:brd>{}<hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" stretch=\"Hor\"/><hlfl:ewcm><hlfl:cm>{}\
</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            colors(data),
            size("width"),
            size("height"),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn chart(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "chartData")
        .ok_or_else(|| format!("the layout of the chart {name} without its data"))?;
    if !untitled(o, n) {
        return Err(format!("the layout of the chart {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Chart\"><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            data.attribute("width").unwrap_or("50"),
            data.attribute("height").unwrap_or("10"),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn period(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    if !untitled(o, n) {
        return Err(format!("the layout of the period {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Period\"><hlfl:brd width=\"1\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">Single</style></hlfl:brd><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn spreadsheet(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let read_only = read_only_mark(n);
    let name = n.attribute("name").unwrap_or_default();
    let title = if untitled(o, n) {
        None
    } else {
        Some(title_of(form, name)?.to_string()).filter(|t| !t.is_empty())
    };
    let data = lf(n, "spereadsheetData");
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let place = title
        .as_ref()
        .map(|_| match (n.attribute("titleLocation"), o.v85) {
            (Some("Left"), _) => "Left",
            (Some("Top"), _) => "Top",
            (Some(p @ ("Right" | "Bottom")), false) => p,
            _ => "Auto",
        });
    o.item(
        &rich,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"{}><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>",
            place.map(|p| format!(" titlePlcm=\"{p}\"")).unwrap_or_default()
        ),
    );
    if let Some(title) = &title {
        let look = |p: &str| desc_prop(o.desc, name, p).is_some();
        if look("TitleTextColor")
            || look("TitleFont")
            || data.is_some_and(|d| lf(d, "ttlClr").is_some() || lf(d, "ttlFnt").is_some())
        {
            return Err(format!(
                "the layout of the spreadsheet document {name} with the colour or the font of its title"
            ));
        }
        if field_tooltip(form, o.desc, n).is_some_and(|t| !t.is_empty()) {
            return Err(format!(
                "the layout of the spreadsheet document {name} with its title and its tooltip"
            ));
        }
        let cats = match (title.contains(' '), o.v85) {
            (true, false) => {
                "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight\
</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/>"
            }
            (true, true) => {
                "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight\
</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
            }
            (false, _) => {
                "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e>"
            }
        };
        o.item(
            &format!("{name}#title"),
            Some(&rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>{cats}\
</hlfl:elem>",
                esc(title)
            ),
        );
    }
    let mut attrs = String::new();
    if data.and_then(|d| d.attribute("showHorScroll")) == Some("true") {
        attrs.push_str(" horScroll=\"UseAlways\"");
    }
    if data.and_then(|d| d.attribute("showVerScroll")) == Some("true") {
        attrs.push_str(" verScroll=\"UseAlways\"");
    }
    if let Some(sel) = data.and_then(|d| d.attribute("selectionMode")) {
        attrs.push_str(&format!(" selShow=\"{}\"", esc(sel)));
    }
    if data.and_then(|d| d.attribute("startDrag")) != Some("false") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if data.and_then(|d| d.attribute("drag")) != Some("false") {
        attrs.push_str(" drag=\"true\"");
    }
    let def = if n.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let width = data.and_then(|d| d.attribute("width")).unwrap_or("50");
    let height = data.and_then(|d| d.attribute("height")).unwrap_or("10");
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Moxel\"{attrs}><hlfl:e formItem=\"{n_esc}\"{read_only}{def}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(width),
            esc(height),
            esc(cm)
        ),
    );
    context_menu(o, n);
    for m in lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
    {
        let m_name = m.attribute("name").unwrap_or_default();
        for b in m
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
        {
            button(o, b, m_name, Place::Menu, form, false, &[])?;
        }
    }
    Ok(())
}

fn planner(o: &mut Out, n: Node, parent: &str) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let data = lf(n, "plannerData")
        .ok_or_else(|| format!("the layout of the planner {name} without its data"))?;
    if !untitled(o, n) {
        return Err(format!("the layout of the planner {name} with its title"));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    o.item(
        &rich,
        Some(parent),
        &format!("<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/><hlfl:fe stretch=\"Any\"/></hlfl:elem>"),
    );
    let link = if data.attribute("dimensionItemHyperlink") == Some("true") {
        " dimensionItemHyperlink=\"true\""
    } else {
        ""
    };
    let size = |a: &str, d: &'static str| data.attribute(a).unwrap_or(d).to_string();
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Planner\"{link}><hlfl:e formItem=\"{n_esc}\"><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" height=\"{}\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            size("width", "10"),
            size("height", "1"),
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

pub(crate) fn list_width(t: Node, hidden: &BTreeSet<String>, extra: usize) -> String {
    let columns = t
        .children()
        .filter(|c| {
            (c.has_tag_name((NS_LF, "field"))
                || (c.has_tag_name((NS_LF, "group")) && c.attribute("kind") == Some("ColumnGroup")))
                && c.attribute("userVisible") != Some("false")
                && !hidden.contains(c.attribute("name").unwrap_or_default())
        })
        .count()
        + extra;
    match t.attribute("width") {
        Some(w) => w.to_string(),
        None => (12 * columns + 4).clamp(40, 88).to_string(),
    }
}

fn emit_list_standalone_search(o: &mut Out, t: Node, group: &str) {
    let width = t
        .attribute("width")
        .map(|w| format!(" width=\"{}\"", esc(w)))
        .unwrap_or_default();
    for p in lf_all(t, "predefined") {
        for c in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "searchStringRepresentationRef")))
        {
            let s = c.attribute("name").unwrap_or_default();
            let s_rich = format!("{s}#richGroup");
            o.item(
                &s_rich,
                Some(group),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe{width} stretch=\"Hor\"/>\
</hlfl:elem>",
                    esc(s)
                ),
            );
            o.item(
                s,
                Some(&s_rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                    esc(s)
                ),
            );
        }
    }
}

fn emit_v85_standalone_search(o: &mut Out, t: Node, group: &str) {
    for p in lf_all(t, "predefined") {
        for c in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "searchStringRepresentationRef")))
        {
            let s = c.attribute("name").unwrap_or_default();
            let s_esc = esc(s);
            o.item(
                s,
                Some(group),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\" \
useStdFontForWidthCalculate=\"true\"><hlfl:pict url=\"v8res://core/_search.zip\"/>\
<hlfl:e formItem=\"{s_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"10\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>"
                ),
            );
        }
    }
}

fn emit_list_view_status(o: &mut Out, t: Node, group: &str) {
    let width = t
        .attribute("width")
        .map(|w| format!(" width=\"{}\"", esc(w)))
        .unwrap_or_default();
    for p in lf_all(t, "predefined") {
        for c in p.children().filter(|c| is_view_status(*c)) {
            let v = c.attribute("name").unwrap_or_default();
            let v_rich = format!("{v}#richGroup");
            o.item(
                &v_rich,
                Some(group),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe{width} stretch=\"Hor\"/>\
</hlfl:elem>",
                    esc(v)
                ),
            );
            o.item(
                v,
                Some(&v_rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ViewStatus\"{}><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe width=\"30\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                    view_status_align(c),
                    esc(v)
                ),
            );
        }
    }
}

fn emit_list_own_bar(
    o: &mut Out,
    bar: Node,
    t: Node,
    group: &str,
    form: &Form,
) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    if table_bar_is_form_source(bar, name, t.ancestors().last()) {
        return command_bar_with(o, bar, t, group, form, true);
    }
    let bar_name = bar.attribute("name").unwrap_or_default();
    let h_align = lf(bar, "autoMenuData")
        .and_then(|d| d.attribute("hAlign"))
        .filter(|h| *h != "Left")
        .map(|h| format!(" hAlign=\"{}\"", esc(h)))
        .unwrap_or_default();
    let mut fe = String::new();
    if let Some(w) = t.attribute("width").or_else(|| bar.attribute("width"))
        && w != "0"
    {
        fe.push_str(&format!(" width=\"{}\"", esc(w)));
    }
    if let Some(mw) = t.attribute("minWidth")
        && mw != "0"
    {
        fe.push_str(&format!(" minWidth=\"{}\"", esc(mw)));
    }
    if let Some(mw) = t.attribute("maxWidth")
        && mw != "0"
    {
        fe.push_str(&format!(" maxWidth=\"{}\"", esc(mw)));
    }
    if bar.attribute("horStretch") != Some("false") {
        fe.push_str(" stretch=\"Hor\"");
    }
    let fe_xml = if fe.is_empty() {
        String::new()
    } else {
        format!("<hlfl:fe{fe}/>")
    };
    o.item(
        bar_name,
        Some(group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"{}\"{h_align}><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>{fe_xml}</hlfl:elem>",
            esc(name),
            esc(bar_name)
        ),
    );
    let mut variants: Vec<&str> = Vec::new();
    if search_nowhere(t) {
        variants.push("nowhere");
    }
    if t.attribute("choiceMode") == Some("true") {
        variants.push("choice");
    }
    let (right, left): (Vec<Node>, Vec<Node>) = bar
        .children()
        .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
        .partition(|c| is_right(*c));
    for b in left {
        button(o, b, bar_name, Place::TableBar, form, false, &variants)?;
    }
    if table_bar_autofill(bar) {
        search_parts(o, bar_name, t, form)?;
    }
    for b in right {
        button(o, b, bar_name, Place::TableBar, form, false, &variants)?;
    }
    Ok(())
}

fn table(o: &mut Out, t: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    if is_collection_table(t)
        || lf(t, "tdp").is_none()
            && (lf(t, "propName").is_none()
                || collection_attr(form, o.desc, t).is_some_and(|(_, a)| a.is_none()))
    {
        return collection_table(o, t, parent, form);
    }
    if !is_list_table(t) {
        return Err(format!(
            "the layout of the table {name} (not of a dynamic list)"
        ));
    }
    if o.v85 {
        return table_v85(o, t, parent, form);
    }
    let (bar_top, bar_bottom) = match t.attribute("commandBarLocation") {
        Some("None") => (false, false),
        None | Some("Auto") | Some("Top") => (true, false),
        Some("Bottom") => (false, true),
        Some(l) => {
            return Err(format!(
                "the layout of the table {name} with its command bar {l}"
            ));
        }
    };
    let own_bar = if bar_top || bar_bottom {
        table_auto_bar(t)
    } else {
        None
    };
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let group = format!("{name}#group");
    table_rich(o, form, t, name, parent);
    o.item(
        &group,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"true\" role=\"TableGroupRole\"><hlfl:e formItem=\"{n_esc}\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    if bar_top && let Some(bar) = own_bar {
        emit_list_own_bar(o, bar, t, &group, form)?;
    }
    if t.attribute("searchStringLocation") == Some("Top") {
        emit_list_standalone_search(o, t, &group);
    }
    let view_status_loc = t.attribute("viewStatusLocation");
    if !matches!(view_status_loc, Some("None" | "Bottom")) {
        emit_list_view_status(o, t, &group);
    }
    let menu =
        context_menu_name(t).ok_or_else(|| format!("the context menu of the table {name}"))?;
    let mut attrs = String::new();
    if t.attribute("rowsSelection") == Some("SingleRow") {
        attrs.push_str(" sel=\"SingleRow\"");
    }
    if let Some(v) = t.attribute("rowSelection") {
        attrs.push_str(&format!(" rowSel=\"{}\"", esc(v)));
    }
    attrs.push_str(&header_and_lines(t));
    attrs.push_str(" fixedLeft=\"4294967295\" fixedRight=\"4294967295\"");
    if t.attribute("useAltRowColorBWA") == Some("false") {
        attrs.push_str(" altRowColorBWD=\"false\"");
    }
    if t.attribute("autoInsert") == Some("true") {
        attrs.push_str(" autoInsert=\"true\"");
    }
    if let Some(v) = t.attribute("initTreeView") {
        attrs.push_str(&format!(" initTreeView=\"{}\"", esc(v)));
    }
    if t.attribute("startDrag") == Some("true") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if t.attribute("drag") == Some("true") {
        attrs.push_str(" drag=\"true\"");
    }
    let rows = t.attribute("rowsCount");
    if let Some(v) = rows {
        attrs.push_str(&format!(" rowsCount=\"{}\"", esc(v)));
    }
    if lf(t, "rowsPicProp").is_some() {
        attrs.push_str(" filledRowsPictureProperty=\"true\"");
    }
    match t.attribute("repres") {
        None => attrs.push_str(" repres=\"HierarchicalList\""),
        Some("Tree") => attrs.push_str(" repres=\"Tree\""),
        Some(_) => {}
    }
    let choice = t.attribute("choiceMode") == Some("true");
    if choice {
        attrs.push_str(" choiceMode=\"true\"");
    }
    let width = list_width(t, form.hidden, 0);
    let height = if rows.is_some() {
        "maxHeight=\"50\""
    } else {
        "height=\"16\""
    };
    let border = if rows.is_some() || t.attribute("useAltRowColorBWA") == Some("false") {
        "<hlfl:brdClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:BorderColor</hlfl:brdClr>"
    } else {
        ""
    };
    let def = if t.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    o.item(
        name,
        Some(&group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Table\"{attrs}>{}{border}<hlfl:e formItem=\"{n_esc}\"{def}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{width}\" {height} stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            rows_picture(t),
            esc(menu)
        ),
    );
    let fixed = |c: &Node| c.attribute("fixedInTable") == Some("Left");
    if let Some(c) =
        lf_all(t, "field").find(|c| c.attribute("fixedInTable").is_some_and(|f| f != "Left"))
    {
        return Err(format!(
            "the layout of the column {} fixed on the right",
            c.attribute("name").unwrap_or_default()
        ));
    }
    for c in lf_all(t, "field").filter(fixed) {
        column(o, c, name, form)?;
    }
    for c in t.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" if !fixed(&c) => column(o, c, name, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") => {
                column_group(o, c, name, form)?
            }
            _ => {}
        }
    }
    for p in lf_all(t, "predefined") {
        for m in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
        {
            let m_name = m.attribute("name").unwrap_or_default();
            o.item(
                m_name,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m_name)
                ),
            );
            let mut variants: Vec<&str> = Vec::new();
            if search_nowhere(t) {
                variants.push("nowhere");
            }
            if choice {
                variants.push("choice");
            }
            for b in m.children().filter(|n| n.is_element()) {
                button(o, b, m_name, Place::Menu, form, false, &variants)?;
            }
        }
    }
    if view_status_loc == Some("Bottom") {
        emit_list_view_status(o, t, &group);
    }
    if t.attribute("searchStringLocation") == Some("Bottom") {
        emit_list_standalone_search(o, t, &group);
    }
    if bar_bottom && let Some(bar) = own_bar {
        emit_list_own_bar(o, bar, t, &group, form)?;
    }
    Ok(())
}

fn v85_strip_tag(mut s: String, tag: &str) -> String {
    let open = format!("<hlfl:{tag}");
    let close = format!("</hlfl:{tag}>");
    while let Some(at) = s.find(&open) {
        let after_open = at + open.len();
        if !matches!(s.as_bytes().get(after_open), Some(b' ' | b'>' | b'/')) {
            break;
        }
        let Some(gt) = s[after_open..].find('>') else {
            break;
        };
        let tag_end = after_open + gt + 1;
        if s.as_bytes().get(after_open + gt - 1) == Some(&b'/') {
            s.replace_range(at..tag_end, "");
        } else if let Some(end_off) = s[tag_end..].find(&close) {
            s.replace_range(at..tag_end + end_off + close.len(), "");
        } else {
            break;
        }
    }
    s
}

fn v85_normalize_cmd_elem(mut elem: String, _place: Place, _in_submenu: bool) -> String {
    elem = elem.replacen(
        "locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"",
        "locationInCommandBar=\"InCommandBar\"",
        1,
    );
    elem = elem
        .replacen(" defBtn=\"true\"", "", 1)
        .replacen(" sticky=\"true\"", "", 1)
        .replacen(" hyper=\"true\"", "", 1);
    for tag in ["fnt", "txtClr", "bkClr", "brdClr"] {
        elem = v85_strip_tag(elem, tag);
    }
    elem
}

fn button_uuid<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    lf(n, "command")
        .and_then(|c| c.text())
        .and_then(|c| c.split_once(':'))
        .map(|(_, u)| u)
}

fn v85_is_create_uuid(u: &str) -> bool {
    matches!(
        u,
        "4f834c38-add1-45e4-a9f3-cefe3efac5c9" | FORM_CREATE_BY_PARAM
    )
}

fn v85_is_terminate_uuid(u: &str) -> bool {
    matches!(
        u,
        "87317f86-057f-477e-9045-2da4e4980199"
            | "088a1e69-9f36-46d4-942c-5120265f44cf"
            | "01a49e05-03f2-4a47-848f-796e25a0d8c7"
            | "1b7a12dc-1c7c-414b-bd85-8cf509986cc5"
            | "57d4d2c7-2065-4e97-9499-9072d8306808"
            | "8e2b82cf-d1ea-46b2-afdf-a8d64e66ea2b"
            | "f3613d5c-5f8d-494a-88cc-474b76670284"
            | "679b62d9-8937-46c5-851c-74270a607119"
            | "3772996b-2534-4a38-824f-65851110e866"
            | "5d41082e-5057-4292-928b-e80344c772e2"
            | "06ee6a21-d5b9-400b-9195-c40485c37717"
    )
}

fn v85_has_visible_buttons(n: Node, form: &Form) -> bool {
    let name = n.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return false;
    }
    match n.tag_name().name() {
        "button" => true,
        "group" => n
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
            .any(|c| v85_has_visible_buttons(c, form)),
        _ => false,
    }
}

fn v85_extract_create<'a, 'i>(n: Node<'a, 'i>, form: &Form, out: &mut Vec<Node<'a, 'i>>) -> bool {
    let name = n.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return false;
    }
    match n.tag_name().name() {
        "button" => {
            if button_uuid(n).is_some_and(v85_is_create_uuid) {
                out.push(n);
                true
            } else {
                false
            }
        }
        "group" => {
            let btns: Vec<Node> = n
                .children()
                .filter(|c| {
                    c.has_tag_name((NS_LF, "button"))
                        && c.attribute("name").is_none_or(|x| !form.hidden.contains(x))
                })
                .collect();
            if !btns.is_empty()
                && btns
                    .iter()
                    .all(|b| button_uuid(*b).is_some_and(v85_is_create_uuid))
            {
                out.extend(btns);
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

fn v85_is_terminate_node(n: Node, form: &Form) -> bool {
    let name = n.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return false;
    }
    match n.tag_name().name() {
        "button" => {
            button_uuid(n).is_some_and(v85_is_terminate_uuid)
                || n.attribute("defButton") == Some("true")
        }
        "group" if n.attribute("kind") == Some("ButtonGroup") => {
            let btns: Vec<Node> = n
                .children()
                .filter(|c| {
                    c.has_tag_name((NS_LF, "button"))
                        && c.attribute("name").is_none_or(|x| !form.hidden.contains(x))
                })
                .collect();
            !btns.is_empty() && btns.iter().all(|b| v85_is_terminate_node(*b, form))
        }
        _ => false,
    }
}

fn hlfl_add_elem_attr(elem: &str, attr: &str, val: &str) -> String {
    let needle = format!(" {attr}=\"");
    if elem.contains(&needle) {
        return elem.to_string();
    }
    let Some(at) = elem.find("<hlfl:elem ") else {
        return elem.to_string();
    };
    let Some(gt) = elem[at..].find('>') else {
        return elem.to_string();
    };
    let mut out = elem.to_string();
    out.insert_str(at + gt, &format!(" {attr}=\"{val}\""));
    out
}

fn emit_v85_create_button(
    o: &mut Out,
    b: Node,
    parent: &str,
    form: &Form,
    in_group: bool,
) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    let uuid = button_uuid(b).unwrap_or_default();
    let raw = if uuid == FORM_CREATE_BY_PARAM {
        create_by_param(form, b, name)?
    } else if let Some(tpl) = command_elem(uuid, Place::Bar, form.bar_variants()) {
        tpl.replace("{item}", &esc(name))
    } else {
        return button(
            o,
            b,
            parent,
            Place::Bar,
            form,
            in_group,
            form.bar_variants(),
        );
    };
    let mut elem = v85_normalize_cmd_elem(raw, Place::Bar, in_group);
    if !in_group {
        elem = elem.replacen(" repres=\"Text\"", "", 1);
        if !elem.contains("<hlfl:pic ")
            && let Some(at) = elem.find("<hlfl:e ")
        {
            elem.insert_str(at, "<hlfl:pic url=\"v8res://core/_plus.zip\"/>");
        }
    }
    elem = hlfl_add_elem_attr(&elem, "importance", "Supplementary");
    if !elem.contains("<hlfl:item>CreateButton</hlfl:item>") {
        elem = elem.replacen(
            "</hlfl:cats>",
            "<hlfl:item>CreateButton</hlfl:item></hlfl:cats>",
            1,
        );
    }
    o.item(name, Some(parent), &elem);
    Ok(())
}

fn emit_v85_top_bar<'a, 'i>(
    o: &mut Out,
    bar: Node<'a, 'i>,
    tables: &[Node<'a, 'i>],
    form: &Form,
) -> Result<Vec<Node<'a, 'i>>, String> {
    let bar_form_item = bar.attribute("name").unwrap_or("ФормаКоманднаяПанель");
    let main_list = tables.iter().copied().find(|t| is_list_table(*t));
    let main_choice = main_list.is_some_and(|t| t.attribute("choiceMode") == Some("true"));

    let mut create_btns: Vec<Node<'a, 'i>> = Vec::new();
    let mut bottom_items: Vec<Node<'a, 'i>> = Vec::new();
    let mut top_items: Vec<Node<'a, 'i>> = Vec::new();

    for c in bar
        .children()
        .filter(|n| n.is_element() && !n.has_tag_name((NS_LF, "autoMenuData")))
    {
        if !v85_has_visible_buttons(c, form) {
            continue;
        }
        let mut extracted = Vec::new();
        if v85_extract_create(c, form, &mut extracted) {
            let skip_auto =
                c.attribute("org") == Some("AutoGenerated") && (main_list.is_none() || main_choice);
            if !skip_auto {
                create_btns.extend(extracted);
            }
            continue;
        }
        if v85_is_terminate_node(c, form) {
            bottom_items.push(c);
            continue;
        }
        top_items.push(c);
    }

    if create_btns.is_empty() && top_items.is_empty() {
        return Ok(bottom_items);
    }

    let top_name = "ФормаВерхняяКоманднаяПанель";
    o.item(
        top_name,
        Some(""),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormTop\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>NoCalcHorContent</hlfl:item><hlfl:item>NoCalcVerContent</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>TopCommandBar</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
            esc(bar_form_item)
        ),
    );

    if create_btns.len() >= 2 {
        o.promoted_create = true;
        let grp = "TopCommandBarCreateButtonsGroup";
        o.item(
            grp,
            Some(top_name),
            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"TextPicture\" importance=\"Supplementary\" degeneratable=\"true\">\
<hlfl:pic url=\"v8res://core/_plus.zip\"/><hlfl:e formItem=\"TopCommandBarCreateButtonsGroup\"><hlfl:title>Создать</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
        );
        for b in &create_btns {
            emit_v85_create_button(o, *b, grp, form, true)?;
        }
    } else if let Some(&b) = create_btns.first() {
        o.promoted_create = true;
        emit_v85_create_button(o, b, top_name, form, false)?;
    }

    let (right, left): (Vec<Node>, Vec<Node>) = top_items.into_iter().partition(|b| is_right(*b));
    let mut bar_variants: Vec<&str> = Vec::with_capacity(form.bar_variants().len() + 1);
    bar_variants.push("v85");
    bar_variants.extend_from_slice(form.bar_variants());
    for b in left.into_iter().chain(right) {
        let before = o.xml.len();
        button(o, b, top_name, Place::Bar, form, false, &bar_variants)?;
        let added = &o.xml[before..];
        if !added.is_empty() {
            let patched = v85_add_right_to_commands(added);
            o.xml.replace_range(before.., &patched);
        }
    }
    Ok(bottom_items)
}

fn emit_v85_bottom_bar(
    o: &mut Out,
    bar: Node,
    bottom_items: &[Node],
    form: &Form,
) -> Result<(), String> {
    let bar_form_item = bar.attribute("name").unwrap_or("ФормаКоманднаяПанель");
    let bot_name = "ФормаНижняяКоманднаяПанель";
    o.item(
        bot_name,
        Some(""),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormBottom\" commandPanelAppearanceMode=\"UsualGroup\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>BottomCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
            esc(bar_form_item)
        ),
    );
    let bar_variants: Vec<&str> = form.bar_variants().to_vec();
    for &b in bottom_items {
        let is_main = b.attribute("defButton") == Some("true")
            || b.attribute("buttonImportance") == Some("Main");
        let before = o.xml.len();
        button(o, b, bot_name, Place::Bar, form, false, &bar_variants)?;
        let mut patched = v85_add_right_to_direct_children(&o.xml[before..], bot_name);
        if is_main {
            patched = hlfl_add_elem_attr(&patched, "importance", "Main");
        }
        o.xml.replace_range(before.., &patched);
    }
    Ok(())
}

fn v85_add_right_to_commands(chunk: &str) -> String {
    let marker = "<hlfl:elem ";
    let mut out = String::with_capacity(chunk.len() + 64);
    let mut rest = chunk;
    while let Some(at) = rest.find(marker) {
        out.push_str(&rest[..at]);
        let after = &rest[at + marker.len()..];
        if let Some(gt) = after.find('>') {
            let attrs = &after[..gt];
            out.push_str(marker);
            out.push_str(attrs);
            if (attrs.contains("xsi:type=\"hlfl:Command\"")
                || attrs.contains("xsi:type=\"hlfl:Submenu\""))
                && !attrs.contains(" right=\"")
            {
                out.push_str(" right=\"true\"");
            }
            out.push('>');
            rest = &after[gt + 1..];
        } else {
            out.push_str(&rest[at..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn v85_add_right_to_direct_children(chunk: &str, parent: &str) -> String {
    let marker = format!("<hlfl:parent>{parent}</hlfl:parent><hlfl:elem ");
    let mut out = String::with_capacity(chunk.len() + 64);
    let mut rest = chunk;
    while let Some(at) = rest.find(&marker) {
        out.push_str(&rest[..at]);
        let after = &rest[at + marker.len()..];
        if let Some(gt) = after.find('>') {
            let attrs = &after[..gt];
            out.push_str(&marker);
            out.push_str(attrs);
            if (attrs.contains("xsi:type=\"hlfl:Command\"")
                || attrs.contains("xsi:type=\"hlfl:Submenu\""))
                && !attrs.contains(" right=\"")
            {
                out.push_str(" right=\"true\"");
            }
            out.push('>');
            rest = &after[gt + 1..];
        } else {
            out.push_str(&rest[at..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn emit_v85_search_string(o: &mut Out, name: &str, parent: &str, form_item: &str) {
    o.item(
        name,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\" \
useStdFontForWidthCalculate=\"true\"><hlfl:pict url=\"v8res://core/_search.zip\"/>\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\"/></hlfl:elem>",
            esc(form_item)
        ),
    );
}

fn search_parts_v85(
    o: &mut Out,
    bar_name: &str,
    t: Node,
    form: &Form,
    siap_prefix: Option<&str>,
) -> Result<(), String> {
    let ss_in_bar = !matches!(
        t.attribute("searchStringLocation"),
        Some("None" | "Top" | "Bottom")
    );
    let sc_in_bar = is_list_table(t) && t.attribute("searchControlLocation") != Some("None");
    for p in lf_all(t, "predefined") {
        let mut menu: Option<String> = None;
        for c in p.children().filter(|c| c.is_element()) {
            let name = c.attribute("name").unwrap_or_default();
            match c.tag_name().name() {
                "searchStringRepresentationRef" if !ss_in_bar => {}
                "searchControlRef" if !sc_in_bar => {}
                "searchStringRepresentationRef" => {
                    let item_name = match siap_prefix {
                        Some(sp) => format!("{sp}{sp}СтрокаПоиска"),
                        None => format!("{bar_name}{name}"),
                    };
                    emit_v85_search_string(o, &item_name, bar_name, name);
                }
                "searchControlRef" => {
                    let m = match siap_prefix {
                        Some(sp) => format!("{sp}{sp}УправлениеПоиском"),
                        None => format!("{bar_name}{name}"),
                    };
                    o.item(
                        &m,
                        Some(bar_name),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"Picture\" right=\"true\">\
<hlfl:pic url=\"v8res://core/_search3.zip\"/><hlfl:e formItem=\"{}\"><hlfl:title>Управление поиском</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>SearchControl</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(name)
                        ),
                    );
                    menu = Some(m);
                }
                "button" | "group" => {
                    if let Some(m) = &menu {
                        if let Some(sp) = siap_prefix {
                            emit_v85_cloned_item(
                                o,
                                c,
                                m,
                                &format!("{sp}СтрокаПоиска"),
                                Place::Search,
                                form,
                                true,
                                &[],
                                Some("SelectedItemsActionsPanelButton"),
                            )?;
                        } else {
                            button(o, c, m, Place::Search, form, true, &[])?;
                        }
                    }
                }
                _ => menu = None,
            }
        }
    }
    Ok(())
}

fn emit_v85_hierarchy_panel(o: &mut Out, table_name: &str, group: &str, style_xml: &str) {
    let n_esc = esc(table_name);
    o.item(
        &format!("{table_name}#hierarchyPanel"),
        Some(group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:HippoLayHierarchyPanel\">{style_xml}<hlfl:e formItem=\"{n_esc}\" visible=\"false\">\
<hlfl:cats><hlfl:item>Title</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe height=\"1\" stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
}

fn emit_v85_vertical_scroll_panel(o: &mut Out, table_name: &str, group: &str, style_xml: &str) {
    let n_esc = esc(table_name);
    o.item(
        &format!("{table_name}#verticalScrollPanel"),
        Some(group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:HippoLayVerticalScrollPanel\">{style_xml}<hlfl:e formItem=\"{n_esc}\" visible=\"false\">\
<hlfl:cats><hlfl:item>Title</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe height=\"1\" stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_v85_cloned_item(
    o: &mut Out,
    node: Node,
    parent: &str,
    name_prefix: &str,
    place: Place,
    form: &Form,
    in_submenu: bool,
    variants: &[&str],
    extra_cat: Option<&str>,
) -> Result<(), String> {
    let orig_name = node.attribute("name").unwrap_or_default();
    if form.hidden.contains(orig_name) {
        return Ok(());
    }
    match node.tag_name().name() {
        "button" => {
            let before = o.xml.len();
            button(o, node, parent, place, form, in_submenu, variants)?;
            if o.xml.len() == before {
                return Ok(());
            }
            let cloned_name = format!("{name_prefix}{orig_name}");
            let mut chunk = o.xml[before..].to_string();
            let old_item = format!("<hlfl:item name=\"{}\" create=\"true\">", esc(orig_name));
            let new_item = format!("<hlfl:item name=\"{}\" create=\"true\">", esc(&cloned_name));
            chunk = chunk.replacen(&old_item, &new_item, 1);
            chunk = hlfl_add_elem_attr(&chunk, "extName", &esc(orig_name));
            if let Some(cat) = extra_cat {
                let tag = format!("<hlfl:item>{cat}</hlfl:item>");
                if !chunk.contains(&tag) {
                    chunk = chunk.replacen("</hlfl:cats>", &format!("{tag}</hlfl:cats>"), 1);
                }
            }
            o.xml.replace_range(before.., &chunk);
        }
        "group" => {
            let children: Vec<Node> = node
                .children()
                .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
                .collect();
            match node.attribute("kind") {
                Some("ButtonGroup") => {
                    if children.is_empty() {
                        return Ok(());
                    }
                    let sep_name = format!("{name_prefix}{orig_name}");
                    let sep = format!(
                        "<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                        esc(&sep_name)
                    );
                    let before = o.xml.len();
                    o.item(&format!("{sep_name}#beginSep"), Some(parent), &sep);
                    let opened = o.xml.len();
                    for c in children {
                        emit_v85_cloned_item(
                            o,
                            c,
                            parent,
                            name_prefix,
                            place,
                            form,
                            in_submenu,
                            variants,
                            extra_cat,
                        )?;
                    }
                    if o.xml.len() == opened {
                        o.xml.truncate(before);
                        return Ok(());
                    }
                    o.item(&format!("{sep_name}#endSep"), Some(parent), &sep);
                }
                Some("Popup") => {
                    let visible_children: Vec<Node> = children
                        .iter()
                        .copied()
                        .filter(|c| c.attribute("name").is_none_or(|n| !form.hidden.contains(n)))
                        .collect();
                    if visible_children.is_empty() {
                        return Ok(());
                    }
                    let sub_name = format!("{name_prefix}{orig_name}");
                    let title = lf(node, "title").and_then(|t| t.text()).unwrap_or_default();
                    let pic = lf(node, "subMenuData")
                        .and_then(|d| lf(d, "pic"))
                        .and_then(|p| p.attribute("url"));
                    let elem = match pic {
                        Some(pic) => format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"TextPicture\"><hlfl:pic url=\"{}\"/>\
<hlfl:e formItem=\"{n}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(pic),
                            esc(title),
                            n = esc(&sub_name)
                        ),
                        None => format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\">{}<hlfl:e formItem=\"{}\"><hlfl:title>{}</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            lf(node, "tooltip")
                                .and_then(|t| t.text())
                                .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
                                .unwrap_or_default(),
                            esc(&sub_name),
                            esc(title)
                        ),
                    };
                    o.item(&sub_name, Some(parent), &elem);
                    for c in children {
                        emit_v85_cloned_item(
                            o,
                            c,
                            &sub_name,
                            name_prefix,
                            place,
                            form,
                            true,
                            variants,
                            extra_cat,
                        )?;
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_v85_siap(
    o: &mut Out,
    t: Node,
    bar_name: &str,
    group: &str,
    form: &Form,
    source_attr: &str,
    width_attr: &str,
    include_search: bool,
) -> Result<(), String> {
    let table_name = t.attribute("name").unwrap_or_default();
    let siap = format!("{table_name}ПанельДействийВыделенныхСтрок");
    let siap_esc = esc(&siap);
    let fg_name = format!("{siap}#floatinggroup");
    o.item(
        &fg_name,
        Some(group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\" apr=\"SelectedItemsActionsPanel\">\
<hlfl:e formItem=\"{siap_esc}\"><hlfl:cats><hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item>\
<hlfl:item>SelectedItemsActionsPanelGroup</hlfl:item><hlfl:item>SelectedItemsActionsPanelInGridGroup</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe{width_attr} anchorName=\"{}\" layerNumber=\"2\"/>\
<hlfl:fg grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>",
            esc(bar_name)
        ),
    );
    o.item(
        &siap,
        Some(&fg_name),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{source_attr}>\
<hlfl:e formItem=\"{siap_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>SelectedItemsActionsPanelCommandBar</hlfl:item><hlfl:item>SelectedItemsActionsPanelInGridCommandBar</hlfl:item>\
<hlfl:item>CommandBarInGrid</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>"
        ),
    );
    let lbl = format!("{siap}КнопкаЯрлыка");
    let lbl_esc = esc(&lbl);
    o.item(
        &lbl,
        Some(&siap),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Command\" locationInCommandBar=\"InCommandBar\" picLocation=\"Right\">\
<hlfl:tooltip>Количество выделенных элементов</hlfl:tooltip>\
<hlfl:pic url=\"v8res://mngcore/siap_label_button_close.zip\"/>\
<hlfl:e formItem=\"{lbl_esc}\"><hlfl:title>Количество выделенных элементов</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>SelectedItemsActionsPanelLabelButton</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>"
        ),
    );
    if include_search {
        search_parts_v85(o, &siap, t, form, Some(&siap))?;
    }
    Ok(())
}

fn collect_v85_table_buttons<'a, 'i>(
    t: Node<'a, 'i>,
    bar: Node<'a, 'i>,
    form: &Form,
) -> std::collections::HashMap<&'a str, Node<'a, 'i>> {
    let mut map = std::collections::HashMap::new();
    let mut record = |root: Node<'a, 'i>| {
        for d in root.descendants() {
            if !d.has_tag_name((NS_LF, "button")) {
                continue;
            }
            if d.attribute("name").is_some_and(|n| form.hidden.contains(n)) {
                continue;
            }
            if let Some(cmd) = lf(d, "command").and_then(|c| c.text())
                && !cmd.is_empty()
            {
                map.insert(cmd, d);
            }
        }
    };
    record(bar);
    for p in lf_all(t, "predefined") {
        let mut in_sc = false;
        for c in p.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "searchControlRef" => in_sc = true,
                "searchControl" => {
                    record(c);
                    in_sc = false;
                }
                "button" | "group" if in_sc => record(c),
                _ => in_sc = false,
            }
        }
    }
    map
}

fn emit_v85_row_actions(
    o: &mut Out,
    t: Node,
    group: &str,
    form: &Form,
    source_name: Option<&str>,
    width_attr: &str,
    coll: bool,
) -> Result<(), String> {
    let table_name = t.attribute("name").unwrap_or_default();
    let ra = format!("{table_name}ДействияСтроки");
    let ra_esc = esc(&ra);
    let fg_name = format!("{ra}#floatinggroup");
    o.item(
        &fg_name,
        Some(group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:SeparatePanel\" apr=\"RowActionsPanel\">\
<hlfl:e formItem=\"{ra_esc}\"><hlfl:cats><hlfl:item>NoCalcHorContent</hlfl:item><hlfl:item>NoCalcVerContent</hlfl:item>\
<hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item><hlfl:item>RowActionsPanelGroup</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe{width_attr} stretch=\"Any\" gridVAlign=\"Center\" anchorName=\"{}\" layerNumber=\"2\"/>\
<hlfl:fg grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\" verticalSpacing=\"None\" vAlign=\"Center\" align=\"None\"/></hlfl:elem>",
            esc(table_name)
        ),
    );
    let src_attr = source_name
        .map(|s| format!(" source=\"{}\"", esc(s)))
        .unwrap_or_default();
    o.item(
        &ra,
        Some(&fg_name),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{src_attr} loc=\"InGrid\">\
<hlfl:e formItem=\"{ra_esc}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>RowActionsPanelCommandBar</hlfl:item><hlfl:item>CommandBarInGrid</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Any\"/></hlfl:elem>"
        ),
    );
    let Some(bar) = table_auto_bar(t).filter(|b| table_bar_autofill(*b)) else {
        return Ok(());
    };
    let buttons = collect_v85_table_buttons(t, bar, form);
    let tid = t.attribute("id").unwrap_or_default();
    let variants: &[&str] = if !coll {
        &["v85"]
    } else if is_composer_table(t) {
        &["composer"]
    } else {
        &[]
    };
    let emit_cloned = |o: &mut Out, node: Node| -> Result<(), String> {
        let before = o.xml.len();
        emit_v85_cloned_item(
            o,
            node,
            &ra,
            &ra,
            Place::TableBar,
            form,
            false,
            variants,
            None,
        )?;
        if o.xml.len() > before {
            let patched = o.xml[before..].replace(
                "locationInCommandBar=\"InCommandBar\"",
                "locationInCommandBar=\"InAdditionalSubmenu\"",
            );
            o.xml.replace_range(before.., &patched);
        }
        Ok(())
    };
    let emit_cmd = |o: &mut Out, uuid: &str| -> Result<(), String> {
        let key = format!("{tid}:{uuid}");
        if let Some(&btn) = buttons.get(key.as_str()) {
            emit_cloned(o, btn)?;
        }
        Ok(())
    };

    const COPY: &str = "0ae4bea5-23be-42a7-b69e-97b11b29c453";
    const CHANGE: &str = "b41f5bbc-ba5d-4888-8cd1-db246a371418";
    const SET_DEL_MARK: &str = "a2f737a8-0114-4e86-a214-45e5c213fa65";
    const DELETE_LIST: &str = "ec576e13-1e76-4c33-98aa-a33204514227";
    const DELETE_LINE: &str = "8d772f97-c0ef-47c0-9cb0-efea28c61341";
    const COPY_CLIP: &str = "88078230-1f6b-415f-99e4-ad2ff73810cf";
    const POST: &str = "e3dd8850-fc3c-41b1-bbb3-7c66af082608";
    const UNPOST: &str = "04ac7211-e74f-4776-9749-35a9282b1d52";
    const MOVE_ITEM: &str = "27bd521a-51c6-4fe7-846d-a98f988774b5";
    const END_EDIT: &str = "9ef79140-3de6-436a-8dda-610bb963f5db";
    const MOVE_UP: &str = "37740564-9e86-44a0-bea9-3f485a5a3f91";
    const MOVE_DOWN: &str = "fa51b106-eae6-44c7-8054-76cbb3100603";
    const CHECK_ALL: &str = "18248aa8-e621-4e19-a611-54fb8923644c";
    const UNCHECK_ALL: &str = "5048cc44-702b-44e3-8445-9af75c02724d";
    const FIND_CURR: &str = "714d44cc-63da-4431-b33a-428e398d2a08";
    const SEARCH_EVERYWHERE: &str = "7b683784-b474-441a-ba63-3d757bd0ffd4";
    const FIND: &str = "c0519548-2a9a-44de-a25e-faf01e089d4d";
    const OUTPUT_COLL: &str = "49602716-fea6-497f-8047-726404038857";

    let value_list =
        lf(t, "tdp").is_some_and(|d| d.children().any(|c| c.text() == Some("v8:ValueListType")));
    if !coll {
        for u in [
            COPY,
            CHANGE,
            SET_DEL_MARK,
            DELETE_LIST,
            DELETE_LINE,
            COPY_CLIP,
            POST,
            UNPOST,
            MOVE_ITEM,
            FIND_CURR,
            SEARCH_EVERYWHERE,
        ] {
            emit_cmd(o, u)?;
        }
        if search_nowhere(t) {
            emit_cmd(o, FIND)?;
        }
        for c in bar.children().filter(|n| {
            n.has_tag_name((NS_LF, "group"))
                && n.attribute("kind") == Some("Popup")
                && lf(*n, "subMenuData")
                    .and_then(|d| lf(d, "cmdGroups"))
                    .is_some()
        }) {
            emit_cloned(o, c)?;
        }
    } else if is_record_set_table(t) {
        for u in [
            COPY,
            CHANGE,
            DELETE_LINE,
            END_EDIT,
            MOVE_UP,
            MOVE_DOWN,
            OUTPUT_COLL,
        ] {
            emit_cmd(o, u)?;
        }
    } else if value_list {
        for u in [
            CHANGE,
            DELETE_LINE,
            END_EDIT,
            MOVE_UP,
            MOVE_DOWN,
            CHECK_ALL,
            UNCHECK_ALL,
            FIND_CURR,
            SEARCH_EVERYWHERE,
        ] {
            emit_cmd(o, u)?;
        }
    } else {
        for u in [
            COPY,
            CHANGE,
            COPY_CLIP,
            DELETE_LINE,
            END_EDIT,
            MOVE_ITEM,
            MOVE_UP,
            MOVE_DOWN,
            FIND_CURR,
            SEARCH_EVERYWHERE,
        ] {
            emit_cmd(o, u)?;
        }
    }
    Ok(())
}

fn v85_table_bar_is_own_source(bar: Node, t: Node, form: &Form) -> bool {
    let tid = t.attribute("id").unwrap_or_default();
    let prefix = format!("{tid}:");
    for d in bar.descendants() {
        if d.has_tag_name((NS_LF, "button")) {
            if d.attribute("name").is_some_and(|n| form.hidden.contains(n)) {
                continue;
            }
            let cmd = lf(d, "command").and_then(|c| c.text()).unwrap_or_default();
            if !cmd.is_empty() && !cmd.starts_with(&prefix) {
                return false;
            }
        }
    }
    true
}

fn table_v85(o: &mut Out, t: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let group = format!("{name}#group");
    table_rich(o, form, t, name, parent);
    o.item(
        &group,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"true\" role=\"TableGroupRole\"><hlfl:e formItem=\"{n_esc}\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );

    let bar = if t.attribute("commandBarLocation") == Some("None") {
        None
    } else {
        lf_all(t, "predefined")
            .flat_map(|p| p.children())
            .find(|c| c.has_tag_name((NS_LF, "autoCommandBar")))
    };
    let bar_name = bar.and_then(|b| b.attribute("name"));
    let bar_autofill = bar.is_some_and(table_bar_autofill);
    let search_in_cmdbar = bar_autofill
        && !matches!(
            t.attribute("searchStringLocation"),
            Some("None" | "Top" | "Bottom")
        );
    let has_search_ref = lf_all(t, "predefined")
        .flat_map(|p| p.children())
        .any(|c| c.has_tag_name((NS_LF, "searchStringRepresentationRef")));
    let emit_siap = bar.is_some_and(|b| {
        b.descendants().any(|c| c.has_tag_name((NS_LF, "button")))
            || (search_in_cmdbar && has_search_ref)
    });
    let emit_row_actions = t.attribute("rowActionsShowType") != Some("DontShow");
    let width_attr = t
        .attribute("width")
        .map(|w| format!(" width=\"{}\"", esc(w)))
        .unwrap_or_default();

    let bar_source_attr = match bar {
        Some(b) if v85_table_bar_is_own_source(b, t, form) => format!(" source=\"{n_esc}\""),
        _ => " secCB=\"false\"".to_string(),
    };

    if matches!(t.attribute("searchStringLocation"), Some("Top" | "Bottom")) {
        emit_v85_standalone_search(o, t, &group);
    }

    if let (Some(b), Some(b_name)) = (bar, bar_name) {
        let cats = if emit_siap {
            "<hlfl:item>Primary</hlfl:item><hlfl:item>Anchor</hlfl:item><hlfl:item>CommandBarInGrid</hlfl:item>"
        } else {
            "<hlfl:item>Primary</hlfl:item><hlfl:item>CommandBarInGrid</hlfl:item>"
        };
        let anchor = if emit_siap {
            format!(" anchorName=\"{}\"", esc(b_name))
        } else {
            String::new()
        };
        o.item(
            b_name,
            Some(&group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\"{bar_source_attr}><hlfl:e formItem=\"{}\">\
<hlfl:cats>{cats}</hlfl:cats></hlfl:e><hlfl:fe{width_attr} stretch=\"Hor\"{anchor}/></hlfl:elem>",
                esc(b_name)
            ),
        );
        for child in b
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
        {
            button(o, child, b_name, Place::TableBar, form, false, &["v85"])?;
        }
        if search_in_cmdbar {
            search_parts_v85(o, b_name, t, form, None)?;
        }
    }

    let view_status_loc = t.attribute("viewStatusLocation");
    let emit_view_status = |o: &mut Out| {
        for p in lf_all(t, "predefined") {
            for c in p.children().filter(|c| is_view_status(*c)) {
                let v = c.attribute("name").unwrap_or_default();
                let v_rich = format!("{v}#richGroup");
                o.item(
                    &v_rich,
                    Some(&group),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe{width_attr} stretch=\"Hor\"/>\
</hlfl:elem>",
                        esc(v)
                    ),
                );
                o.item(
                    v,
                    Some(&v_rich),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:ViewStatus\"{}><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe width=\"30\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                        view_status_align(c),
                        esc(v)
                    ),
                );
            }
        }
    };
    if !matches!(view_status_loc, Some("None" | "Bottom")) {
        emit_view_status(o);
    }

    emit_v85_hierarchy_panel(o, name, &group, "");

    let menu =
        context_menu_name(t).ok_or_else(|| format!("the context menu of the table {name}"))?;
    let mut attrs = String::from(" inplEdit=\"true\"");
    if t.attribute("rowsSelection") == Some("SingleRow") {
        attrs.push_str(" sel=\"SingleRow\"");
    }
    if let Some(v) = t.attribute("rowSelection") {
        attrs.push_str(&format!(" rowSel=\"{}\"", esc(v)));
    }
    attrs.push_str(&header_and_lines(t));
    attrs.push_str(" fixedLeft=\"4294967295\" fixedRight=\"4294967295\"");
    if t.attribute("useAltRowColorBWA") == Some("false") {
        attrs.push_str(" altRowColorBWD=\"false\"");
    }
    if t.attribute("autoInsert") == Some("true") {
        attrs.push_str(" autoInsert=\"true\"");
    }
    if let Some(v) = t.attribute("initTreeView") {
        attrs.push_str(&format!(" initTreeView=\"{}\"", esc(v)));
    }
    if t.attribute("startDrag") == Some("true") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if t.attribute("drag") == Some("true") {
        attrs.push_str(" drag=\"true\"");
    }
    let rows = t.attribute("rowsCount");
    if let Some(v) = rows {
        attrs.push_str(&format!(" rowsCount=\"{}\"", esc(v)));
    }
    if lf(t, "rowsPicProp").is_some() {
        attrs.push_str(" filledRowsPictureProperty=\"true\"");
    }
    match t.attribute("repres") {
        None => attrs.push_str(" repres=\"HierarchicalList\""),
        Some("Tree") => attrs.push_str(" repres=\"Tree\""),
        Some(_) => {}
    }
    let choice = t.attribute("choiceMode") == Some("true");
    if choice {
        attrs.push_str(" choiceMode=\"true\"");
    }
    attrs.push_str(&format!(
        " hierarchyPanelName=\"{n_esc}#hierarchyPanel\" verticalScrollPanelName=\"{n_esc}#verticalScrollPanel\""
    ));
    if emit_row_actions {
        attrs.push_str(&format!(" rowActionsPanelName=\"{n_esc}ДействияСтроки\""));
    }
    let width = match t.attribute("width") {
        Some(w) => w.to_string(),
        None => {
            let cols = t
                .children()
                .filter(|c| {
                    (c.has_tag_name((NS_LF, "field"))
                        || (c.has_tag_name((NS_LF, "group"))
                            && c.attribute("kind") == Some("ColumnGroup")))
                        && c.attribute("userVisible") != Some("false")
                        && !form
                            .hidden
                            .contains(c.attribute("name").unwrap_or_default())
                })
                .count();
            (13 * cols + 1).clamp(40, 88).to_string()
        }
    };
    let height = if rows.is_some() {
        "maxHeight=\"50\""
    } else {
        "height=\"16\""
    };
    let def = if t.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let anchor_cat = if emit_row_actions {
        "<hlfl:item>Anchor</hlfl:item>"
    } else {
        ""
    };
    let anchor_fe = if emit_row_actions {
        format!(" anchorName=\"{n_esc}\"")
    } else {
        String::new()
    };
    let ewsiap = if emit_siap {
        format!(
            "<hlfl:ewsiap><hlfl:name>{n_esc}ПанельДействийВыделенныхСтрок</hlfl:name></hlfl:ewsiap>"
        )
    } else {
        String::new()
    };
    o.item(
        name,
        Some(&group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Table\"{attrs}>{}<hlfl:e formItem=\"{n_esc}\"{def}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item>{anchor_cat}</hlfl:cats></hlfl:e><hlfl:fe width=\"{width}\" {height} stretch=\"Any\"{anchor_fe}/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm>{ewsiap}</hlfl:elem>",
            rows_picture(t),
            esc(menu)
        ),
    );

    let fixed = |c: &Node| c.attribute("fixedInTable") == Some("Left");
    if let Some(c) =
        lf_all(t, "field").find(|c| c.attribute("fixedInTable").is_some_and(|f| f != "Left"))
    {
        return Err(format!(
            "the layout of the column {} fixed on the right",
            c.attribute("name").unwrap_or_default()
        ));
    }
    for c in lf_all(t, "field").filter(fixed) {
        column(o, c, name, form)?;
    }
    for c in t.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" if !fixed(&c) => column(o, c, name, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") => {
                column_group(o, c, name, form)?
            }
            _ => {}
        }
    }

    for p in lf_all(t, "predefined") {
        for m in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
        {
            let m_name = m.attribute("name").unwrap_or_default();
            o.item(
                m_name,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>CommandBarInGrid</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                    esc(m_name)
                ),
            );
            let mut variants: Vec<&str> = Vec::new();
            if search_nowhere(t) {
                variants.push("nowhere");
            }
            if choice {
                variants.push("choice");
            }
            for b in m.children().filter(|n| n.is_element()) {
                button(o, b, m_name, Place::Menu, form, false, &variants)?;
            }
        }
    }

    emit_v85_vertical_scroll_panel(o, name, &group, "");

    if view_status_loc == Some("Bottom") {
        emit_view_status(o);
    }

    if emit_siap && let Some(b_name) = bar_name {
        emit_v85_siap(
            o,
            t,
            b_name,
            &group,
            form,
            &bar_source_attr,
            &width_attr,
            search_in_cmdbar && has_search_ref,
        )?;
    }

    if emit_row_actions {
        let ra_src = bar_source_attr
            .trim()
            .starts_with("source=")
            .then_some(name);
        emit_v85_row_actions(o, t, &group, form, ra_src, &width_attr, false)?;
    }

    Ok(())
}

const FORM_COMMAND_GROUPS: &str = "0:02023637-7868-4a5f-8576-835a76e0c9ba";
const GLOBAL_COMMAND_GROUPS: &str = "0:2ef6d6fa-847a-485e-8684-d37a3ab5efb8";

fn cmd_groups_of<'a, 'i>(g: Node<'a, 'i>) -> Option<&'a str> {
    lf(g, "buttonsData")
        .and_then(|d| lf(d, "cmdGroups"))
        .and_then(|c| c.text())
}

fn table_auto_bar<'a, 'i>(t: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    lf_all(t, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "autoCommandBar")))
}

fn table_bar_autofill(bar: Node) -> bool {
    lf(bar, "autoMenuData").and_then(|d| d.attribute("fillStd")) != Some("false")
}

fn table_bar_accepts_additions(t: Node) -> bool {
    t.attribute("commandBarLocation") != Some("None")
        && table_auto_bar(t).is_some_and(table_bar_autofill)
}

fn holds_form_commands(bar: Node) -> bool {
    bar.descendants().any(|c| {
        c.has_tag_name((NS_LF, "group"))
            && matches!(
                cmd_groups_of(c),
                Some(FORM_COMMAND_GROUPS | GLOBAL_COMMAND_GROUPS)
            )
    })
}

fn in_form_table_bar(b: Node) -> bool {
    b.ancestors()
        .find(|a| a.has_tag_name((NS_LF, "autoCommandBar")))
        .is_some_and(|bar| {
            bar.ancestors().any(|a| a.has_tag_name((NS_LF, "table"))) && holds_form_commands(bar)
        })
}

fn table_bar_is_form_source(bar: Node, table_name: &str, root: Option<Node>) -> bool {
    if holds_form_commands(bar) {
        return true;
    }
    let Some(r) = root else {
        return false;
    };
    bar.descendants()
        .filter(|c| c.has_tag_name((NS_LF, "button")))
        .any(|b| {
            let Some((id, uuid)) = lf(b, "command")
                .and_then(|c| c.text())
                .and_then(|t| t.split_once(':'))
            else {
                return false;
            };
            if id == "0" || uuid == FORM_COMMAND {
                return false;
            }
            r.descendants().any(|n| {
                n.has_tag_name((NS_LF, "table"))
                    && n.attribute("id") == Some(id)
                    && n.attribute("name") != Some(table_name)
            })
        })
}

fn is_dynamic_list_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children()
            .any(|c| c.text().is_some_and(|x| x.ends_with(":DynamicList")))
    })
}

fn is_collection_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children().any(|c| {
            c.text().is_some_and(|x| {
                x.ends_with(":FormDataCollection")
                    || x.ends_with(":FormDataStructureAndCollection")
                    || x == "v8:ValueListType"
                    || x.starts_with("dcsset:")
                    || x == "dcscor:Appearance"
            })
        })
    })
}

fn composer_type(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children().any(|c| {
            c.text()
                .is_some_and(|x| x.starts_with("dcsset:") || x.starts_with("dcscor:"))
        })
    })
}

pub(super) fn composer_table_without_columns(elements: &str) -> Option<String> {
    let doc = xml_tree::parse(elements.trim_start_matches('\u{feff}')).ok()?;
    doc.descendants()
        .filter(|n| n.has_tag_name((NS_LF, "table")) && composer_type(*n))
        .find(|n| {
            !n.children()
                .any(|c| c.has_tag_name((NS_LF, "field")) || c.has_tag_name((NS_LF, "group")))
        })
        .map(|n| n.attribute("name").unwrap_or_default().to_string())
}

fn is_composer_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children().any(|c| {
            c.text()
                .is_some_and(|x| x.starts_with("dcsset:") || x == "dcscor:Appearance")
        })
    })
}

fn is_record_set_table(t: Node) -> bool {
    lf(t, "tdp").is_some_and(|d| {
        d.children().any(|c| {
            c.text()
                .is_some_and(|x| x.ends_with(":FormDataStructureAndCollection"))
        })
    }) || lf(t, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.contains(".REGISTERRECORDS."))
}

fn collection_attr<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    n: Node,
) -> Option<(&'c md_model::Child, Option<&'c md_model::Child>)> {
    let (o, field) = data_object(form, desc, n)?;
    let (section, attr) = match field.split_once('.') {
        Some((s, a)) => (s.to_string(), Some(a.to_string())),
        None => (field, None),
    };
    let ts = o.children.iter().find(|c| {
        c.tag == ChildTag::TabularSection
            && bsl_prim::fold_name(&c.name) == bsl_prim::fold_name(&section)
    })?;
    let a = attr.and_then(|a| {
        ts.children.iter().find(|c| {
            c.tag == ChildTag::Attribute && bsl_prim::fold_name(&c.name) == bsl_prim::fold_name(&a)
        })
    });
    Some((ts, a))
}

fn checks_filling(c: &md_model::Child) -> bool {
    matches!(c.prop("FillChecking"), Some(Value::Text(t)) if t == "ShowError")
}

fn collection_table(o: &mut Out, t: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    let of_user = lf(t, "tdp").is_some_and(|d| {
        d.children()
            .any(|c| c.text() == Some("dcsset:UserSettings"))
    });
    if of_user && !o.platform {
        let column =
            |c: &Node| c.has_tag_name((NS_LF, "field")) || c.has_tag_name((NS_LF, "group"));
        let added = t
            .children()
            .filter(column)
            .any(|c| c.attribute("org") == Some("AutoGenerated"));
        let filled = desc_prop(o.desc, name, "Autofill").as_deref() == Some("true");
        if !t.children().any(|c| column(&c)) || filled && !added {
            return Err(format!(
                "the columns of the table {name}, which the platform adds to a table of the settings of a user"
            ));
        }
    }
    let barless = t.attribute("commandBarLocation") == Some("None");
    let v85_tbl = o.v85 && !o.platform;
    let bottom = if v85_tbl {
        false
    } else {
        match t.attribute("commandBarLocation") {
            None | Some("None") | Some("Top") => false,
            Some("Bottom") => true,
            Some(l) => {
                return Err(format!(
                    "the layout of the table {name} with its command bar {l}"
                ));
            }
        }
    };
    let old_auto_none = super::session::compat_code(form.cfg) <= 80315;
    let shown = |attr: &str| match t.attribute(attr) {
        None => Ok(!old_auto_none),
        Some("None") => Ok(false),
        Some("CommandBar") if attr == "searchStringLocation" => Ok(true),
        Some("Top" | "Bottom") if attr == "searchStringLocation" => Ok(false),
        Some("Top") if attr == "viewStatusLocation" => Ok(true),
        Some(l) => Err(format!(
            "the layout of the table {name} with its {attr} {l}"
        )),
    };
    let (search, status) = (shown("searchStringLocation")?, shown("viewStatusLocation")?);
    let desc = o.desc;
    let prop = |attr: &str, tag: &str| {
        t.attribute(attr)
            .map(str::to_string)
            .or_else(|| desc_prop(desc, name, tag))
    };
    let own_width = prop("width", "Width");
    let layout_width = desc_attr(desc, name, "layoutWidth").filter(|_| o.platform);
    let status_width = own_width.is_some()
        || (layout_width.is_none()
            && !is_composer_table(t)
            && t.attribute("org") != Some("AddedFromContext"));
    let width = own_width.or(layout_width).unwrap_or_else(|| {
        if is_composer_table(t) && form.report_variant() {
            "76".to_string()
        } else if is_composer_table(t) && (o.platform || form.filled_user_settings()) {
            list_width(t, form.hidden, 0)
        } else if is_composer_table(t) {
            let sum: u32 = t
                .descendants()
                .filter(|c| c.has_tag_name((NS_LF, "field")))
                .map(|c| match c.attribute("kind") {
                    Some("CheckBoxField") => 1,
                    _ => lf(c, "inputData")
                        .and_then(|d| d.attribute("width"))
                        .and_then(|w| w.parse().ok())
                        .unwrap_or(15),
                })
                .sum();
            sum.max(40).to_string()
        } else {
            "40".to_string()
        }
    });
    let width = width.as_str();
    let rows = prop("rowsCount", "HeightInTableRows");
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let group = format!("{name}#group");
    table_rich(o, form, t, name, parent);
    let created = t.attribute("org") == Some("AddedFromContext");
    let hor = t.attribute("horStretch") != Some("false");
    let ver = t.attribute("verStretch") != Some("false");
    let group_hor = if created && !hor { "false" } else { "true" };
    o.item(
        &group,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"{group_hor}\" role=\"TableGroupRole\"><hlfl:e formItem=\"{n_esc}\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    let bar = lf_all(t, "predefined")
        .flat_map(|p| p.children())
        .find(|c| c.has_tag_name((NS_LF, "autoCommandBar")));
    let refs: Vec<Node> = lf_all(t, "predefined").flat_map(|p| p.children()).collect();
    let bar_name_opt = bar.and_then(|b| b.attribute("name"));
    let v85_siap = v85_tbl && !barless && bar.is_some();
    let v85_row_actions = v85_tbl && t.attribute("rowActionsShowType") != Some("DontShow");
    let v85_hier_panel = v85_tbl;
    let v85_width_attr = if prop("width", "Width").is_some() {
        format!(" width=\"{}\"", esc(width))
    } else {
        String::new()
    };
    let write_bar = |o: &mut Out| -> Result<(), String> {
        let bar =
            bar.ok_or_else(|| format!("the layout of the table {name} without its command bar"))?;
        let bar_name = bar.attribute("name").unwrap_or_default();
        let bar_cats = if v85_siap {
            "<hlfl:item>Primary</hlfl:item><hlfl:item>Anchor</hlfl:item><hlfl:item>CommandBarInGrid</hlfl:item>"
        } else if v85_tbl {
            "<hlfl:item>Primary</hlfl:item><hlfl:item>CommandBarInGrid</hlfl:item>"
        } else {
            "<hlfl:item>Primary</hlfl:item>"
        };
        let bar_anchor = if v85_siap {
            format!(" anchorName=\"{}\"", esc(bar_name))
        } else {
            String::new()
        };
        o.item(
            bar_name,
            Some(&group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"{n_esc}\"><hlfl:e formItem=\"{}\"><hlfl:cats>{bar_cats}\
</hlfl:cats></hlfl:e><hlfl:fe{} stretch=\"Hor\"{bar_anchor}/></hlfl:elem>",
                esc(bar_name),
                if bottom || prop("width", "Width").is_none() {
                    String::new()
                } else {
                    format!(" width=\"{}\"", esc(width))
                }
            ),
        );
        let plain_find = super::session::compat_code(form.cfg) < 80316
            || lf(t, "tdp").is_some_and(|d| {
                d.children()
                    .any(|c| matches!(c.text(), Some("v8:ValueListType" | "v8:ValueTree")))
            });
        let variants: &[&str] = if is_composer_table(t) {
            &["composer"]
        } else if plain_find {
            &["nowhere"]
        } else {
            &[]
        };
        let own_nowhere: &[&str] = if variants.is_empty() && search_nowhere(t) {
            &["nowhere"]
        } else {
            variants
        };
        let variants_of = |b: &Node| -> &[&str] {
            if b.attribute("org") == Some("AutoGenerated") {
                variants
            } else {
                own_nowhere
            }
        };
        let (right, left): (Vec<Node>, Vec<Node>) = bar
            .children()
            .filter(|c| c.is_element() && !is_bar_search(*c))
            .partition(|b| o.platform && is_right(*b));
        for b in left {
            button(
                o,
                b,
                bar_name,
                Place::TableBar,
                form,
                false,
                variants_of(&b),
            )?;
        }
        if o.platform && search {
            for c in bar.children().filter(|c| is_bar_search(*c)) {
                let s = c.attribute("name").unwrap_or_default();
                if v85_tbl {
                    emit_v85_search_string(o, &format!("{bar_name}{s}"), bar_name, s);
                } else {
                    o.item(
                        &format!("{bar_name}{s}"),
                        Some(bar_name),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                            esc(s)
                        ),
                    );
                }
            }
        }
        for b in right {
            button(
                o,
                b,
                bar_name,
                Place::TableBar,
                form,
                false,
                variants_of(&b),
            )?;
        }
        let bar_autofill =
            lf(bar, "autoMenuData").and_then(|d| d.attribute("fillStd")) != Some("false");
        for c in refs.iter().filter(|c| {
            search
                && bar_autofill
                && !is_record_set_table(t)
                && !is_composer_table(t)
                && c.has_tag_name((NS_LF, "searchStringRepresentationRef"))
        }) {
            let s = c.attribute("name").unwrap_or_default();
            if v85_tbl {
                emit_v85_search_string(o, &format!("{bar_name}{s}"), bar_name, s);
            } else {
                o.item(
                    &format!("{bar_name}{s}"),
                    Some(bar_name),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                        esc(s)
                    ),
                );
            }
        }
        Ok(())
    };
    let search_place = t.attribute("searchStringLocation");
    if v85_tbl && matches!(search_place, Some("Top" | "Bottom")) {
        emit_v85_standalone_search(o, t, &group);
    }
    if !bottom && !barless {
        write_bar(o)?;
    }
    if !v85_tbl && search_place == Some("Top") {
        emit_list_standalone_search(o, t, &group);
    }
    let own: Vec<Node> = t
        .children()
        .filter(|c| o.platform && c.has_tag_name((NS_LF, "viewStatusRepresentation")))
        .collect();
    for c in refs
        .iter()
        .chain(own.iter())
        .filter(|c| status && is_view_status(**c))
    {
        let v = c.attribute("name").unwrap_or_default();
        let v_rich = format!("{v}#richGroup");
        o.item(
            &v_rich,
            Some(&group),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe{} stretch=\"Hor\"/>\
</hlfl:elem>",
                esc(v),
                if status_width {
                    format!(" width=\"{}\"", esc(width))
                } else {
                    String::new()
                }
            ),
        );
        o.item(
            v,
            Some(&v_rich),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:ViewStatus\"{}><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe width=\"30\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                view_status_align(*c),
                esc(v)
            ),
        );
    }
    let mut attrs = String::from(" inplEdit=\"true\"");
    let tree = t
        .attribute("initTreeView")
        .filter(|_| is_composer_table(t))
        .map(|v| format!(" initTreeView=\"{}\"", esc(v)));
    let tree_late = form.report_variant();
    if !tree_late && let Some(v) = &tree {
        attrs.push_str(v);
    }
    for (attr, v) in [
        ("changeRowSet", t.attribute("changeRowSet")),
        ("changeRowOrder", t.attribute("changeRowOrder")),
    ] {
        if v == Some("false") {
            attrs.push_str(&format!(" {attr}=\"false\""));
        }
    }
    if t.attribute("rowsSelection") == Some("SingleRow") {
        attrs.push_str(" sel=\"SingleRow\"");
    }
    if let Some(v) = prop("rowSelection", "RowSelectionMode") {
        attrs.push_str(&format!(" rowSel=\"{}\"", esc(&v)));
    }
    if created && let Some(v) = t.attribute("horScroll") {
        attrs.push_str(&format!(" horScroll=\"{}\"", esc(v)));
    }
    attrs.push_str(&header_and_lines(t));
    attrs.push_str(" fixedLeft=\"4294967295\" fixedRight=\"4294967295\"");
    if t.attribute("useAltRowColorBWA") == Some("false") {
        attrs.push_str(" altRowColorBWD=\"false\"");
    }
    if tree_late {
        if t.attribute("useAltRowColorBWA") == Some("true") {
            attrs.push_str(" altRowColor=\"true\" altRowColorBWD=\"true\"");
        }
        if let Some(v) = &tree {
            attrs.push_str(v);
        }
    }
    if prop("autoInsert", "AutoInsertNewRow").as_deref() == Some("true") {
        attrs.push_str(" autoInsert=\"true\"");
    }
    let filling = collection_attr(form, o.desc, t).is_some_and(|(ts, _)| checks_filling(ts));
    let incomplete = |attr: &str, tag: &str| match prop(attr, tag).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => filling,
    };
    if incomplete("autoMarkIncomplete", "AutoMarkIncomplete") {
        attrs.push_str(" autoMarkNotcompleted=\"true\"");
    }
    if incomplete("autoAddIncomplete", "AutoAddIncomplete") {
        attrs.push_str(" autoInsertNotcompleted=\"true\"");
    }
    if let Some(v) = t.attribute("initRowActivation") {
        attrs.push_str(&format!(" initRowActivation=\"{}\"", esc(v)));
    }
    if let Some(v) = t.attribute("rowActionsShowType") {
        attrs.push_str(&format!(" rowActionsShowType=\"{}\"", esc(v)));
    }
    if prop("startDrag", "EnableStartDrag").as_deref() == Some("true") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if prop("drag", "EnableDrag").as_deref() == Some("true") {
        attrs.push_str(" drag=\"true\"");
    }
    let tree_table = t.attribute("repres") == Some("Tree");
    let row_use = t
        .attribute("currentRowUse")
        .map(|v| format!(" currentRowUse=\"{}\"", esc(v)));
    if !tree_table && let Some(v) = &row_use {
        attrs.push_str(v);
    }
    if let Some(v) = t.attribute("initListView") {
        attrs.push_str(&format!(" initListView=\"{}\"", esc(v)));
    }
    if t.attribute("useOutput") == Some("Disable") {
        attrs.push_str(" output=\"false\"");
    }
    if let Some(r) = &rows {
        attrs.push_str(&format!(" rowsCount=\"{}\"", esc(r)));
    }
    if t.attribute("repres").is_none() && (is_record_set_table(t) || is_composer_table(t)) {
        attrs.push_str(" repres=\"HierarchicalList\"");
    }
    if tree_table {
        attrs.push_str(" repres=\"Tree\"");
        if let Some(v) = &row_use {
            attrs.push_str(v);
        }
    }
    if t.attribute("choiceMode") == Some("true") {
        attrs.push_str(" choiceMode=\"true\"");
    }
    if lf(t, "rowsPicProp").is_some() {
        attrs.push_str(" filledRowsPictureProperty=\"true\"");
    }
    let rows_pic = rows_picture(t);
    let web_border = lf(t, "brdClr")
        .and_then(|b| b.text())
        .and_then(|v| v.split_once(':'))
        .filter(|_| o.platform)
        .filter(|(p, _)| {
            lf(t, "brdClr").and_then(|b| b.lookup_namespace_uri(Some(p)))
                == Some("http://v8.1c.ru/8.1/data/ui/colors/web")
        })
        .map(|(_, c)| {
            format!(
                "<hlfl:brdClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/colors/web\">d5p1:{}</hlfl:brdClr>",
                esc(c)
            )
        });
    let created_border = lf(t, "brdClr")
        .filter(|_| created)
        .filter(|b| b.text().is_some_and(|v| v.contains(':')))
        .map(|b| color_as(b, "brdClr", 6));
    let border = if let Some(b) = &web_border {
        b.as_str()
    } else if let Some(b) = &created_border {
        b.as_str()
    } else if lf(t, "brdClr").is_some() || desc_prop(desc, name, "BorderColor").is_some() {
        "<hlfl:brdClr xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui/style\">d5p1:BorderColor</hlfl:brdClr>"
    } else {
        ""
    };
    let table_ro = t.attribute("readOnly") == Some("true")
        || (is_composer_table(t)
            && t.attribute("choiceMode") == Some("true")
            && lf(t, "propName")
                .and_then(|p| p.text())
                .is_some_and(|p| p.contains('.'))
            && !lf(t, "tdp").is_some_and(|d| {
                d.children()
                    .any(|c| c.text().is_some_and(|x| x.ends_with(":Settings")))
            }));
    let read_only = if table_ro && is_composer_table(t) && t.attribute("readOnly") != Some("true") {
        " readOnly=\"true\""
    } else if table_ro {
        " readOnly=\"true\" groupReadOnly=\"true\""
    } else if !o.platform && !is_composer_table(t) && group_read_only(t) {
        " groupReadOnly=\"true\""
    } else {
        ""
    };
    let def = if t.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let own_height = t
        .attribute("height")
        .filter(|_| o.platform)
        .map(|h| format!("height=\"{}\"", esc(h)));
    let own_height = own_height.or_else(|| {
        t.attribute("height")
            .filter(|_| created)
            .map(|h| format!("height=\"{}\"", esc(h)))
    });
    let height = if rows.is_some() {
        "maxHeight=\"50\"".to_string()
    } else {
        own_height.unwrap_or_else(|| "height=\"8\"".to_string())
    };
    let menu =
        context_menu_name(t).ok_or_else(|| format!("the context menu of the table {name}"))?;
    let stretch = if created {
        match (hor, ver) {
            (true, true) => "Any",
            (true, false) => "Hor",
            (false, true) => "Ver",
            (false, false) => "None",
        }
    } else if t.attribute("verStretch") == Some("false") {
        "Hor"
    } else {
        "Any"
    };
    if v85_hier_panel {
        emit_v85_hierarchy_panel(o, name, &group, border);
    }
    let v85_tbl_attrs = if v85_tbl {
        let mut s = String::new();
        if v85_hier_panel {
            s.push_str(&format!(" hierarchyPanelName=\"{n_esc}#hierarchyPanel\""));
        }
        s.push_str(&format!(
            " verticalScrollPanelName=\"{n_esc}#verticalScrollPanel\""
        ));
        if v85_row_actions {
            s.push_str(&format!(" rowActionsPanelName=\"{n_esc}ДействияСтроки\""));
        }
        s
    } else {
        String::new()
    };
    let v85_tbl_anchor_cat = if v85_row_actions {
        "<hlfl:item>Anchor</hlfl:item>"
    } else {
        ""
    };
    let v85_tbl_anchor_fe = if v85_row_actions {
        format!(" anchorName=\"{n_esc}\"")
    } else {
        String::new()
    };
    let v85_ewsiap = if v85_siap {
        format!(
            "<hlfl:ewsiap><hlfl:name>{n_esc}ПанельДействийВыделенныхСтрок</hlfl:name></hlfl:ewsiap>"
        )
    } else {
        String::new()
    };
    let eff_border = if v85_tbl { "" } else { border };
    o.item(
        name,
        Some(&group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Table\"{attrs}{v85_tbl_attrs}>{rows_pic}{eff_border}<hlfl:e formItem=\"{n_esc}\"{read_only}{def}><hlfl:cats><hlfl:item>\
ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>{v85_tbl_anchor_cat}</hlfl:cats></hlfl:e><hlfl:fe width=\"{}\" {height} stretch=\"{stretch}\"{v85_tbl_anchor_fe}/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm>{v85_ewsiap}</hlfl:elem>",
            esc(width),
            esc(menu)
        ),
    );
    let value_list =
        lf(t, "tdp").is_some_and(|d| d.children().any(|c| c.text() == Some("v8:ValueListType")));
    for c in t.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" if value_list => value_column(o, c, t, name)?,
            "field" => edit_column(o, c, name, table_ro, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") && !value_list => {
                edit_column_group(o, c, name, table_ro, form)?
            }
            "group" if c.attribute("kind") == Some("ColumnGroup") && o.platform => {
                value_column_group(o, c, t, name)?
            }
            _ => {}
        }
    }
    for p in lf_all(t, "predefined") {
        for m in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
        {
            let m_name = m.attribute("name").unwrap_or_default();
            let cm_xml = if v85_tbl {
                format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>CommandBarInGrid</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                    esc(m_name)
                )
            } else {
                format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m_name)
                )
            };
            o.item(m_name, None, &cm_xml);
            let mut variants: Vec<&str> = Vec::new();
            if is_composer_table(t) {
                variants.push("composer");
            } else if search_nowhere(t) {
                variants.push("nowhere");
            }
            if t.attribute("choiceMode") == Some("true") {
                variants.push("choice");
            }
            variants.push("coll");
            for b in m.children().filter(|n| n.is_element()) {
                button(o, b, m_name, Place::Menu, form, false, &variants)?;
            }
        }
    }
    if !v85_tbl && search_place == Some("Bottom") {
        emit_list_standalone_search(o, t, &group);
    }
    if bottom && !barless {
        write_bar(o)?;
    }
    if v85_tbl {
        emit_v85_vertical_scroll_panel(o, name, &group, border);
        if v85_siap && let Some(bar_name) = bar_name_opt {
            let siap_search = search
                && bar.is_some_and(table_bar_autofill)
                && !is_record_set_table(t)
                && !is_composer_table(t);
            emit_v85_siap(
                o,
                t,
                bar_name,
                &group,
                form,
                &format!(" source=\"{n_esc}\""),
                &v85_width_attr,
                siap_search,
            )?;
        }
        if v85_row_actions {
            emit_v85_row_actions(o, t, &group, form, Some(name), &v85_width_attr, true)?;
        }
    }
    Ok(())
}

fn value_column(o: &mut Out, c: Node, t: Node, table: &str) -> Result<(), String> {
    let name = c.attribute("name").unwrap_or_default();
    let prop = lf(c, "propName").and_then(|p| p.text()).unwrap_or_default();
    let presentation = prop.ends_with(".PRESENTATION");
    let check = prop.ends_with(".CHECK");
    let picture = prop.ends_with(".PICTURE");
    let value = prop.ends_with(".VALUE");
    let tdp = lf(c, "tdp").filter(|d| d.children().any(|n| n.is_element()));
    let no_quick_choice = c.attribute("org") == Some("AddedFromContext")
        && lf(c, "inputData").and_then(|d| d.attribute("quickChoice")) == Some("false");
    let single_type = tdp.and_then(lf_v8_type);
    let platform_values = o.platform && single_type.is_some_and(|t| t.starts_with("v8:"));
    let typed_string = value && single_type == Some("xs:string");
    if (!value && !presentation && !check && !picture)
        || (value && tdp.is_some() && !platform_values && !typed_string)
    {
        return Err(format!("the layout of the column {name} of a value list"));
    }
    let wrap = if lf(c, "inputData").and_then(|d| d.attribute("wrap")) == Some("false") {
        " wrap=\"false\""
    } else {
        ""
    };
    let title = lf(c, "title")
        .and_then(|t| t.text())
        .unwrap_or(if presentation {
            "Представление"
        } else if check {
            "Пометка"
        } else if picture {
            "Картинка"
        } else {
            "Значение"
        });
    let title = if t.attribute("showHeader") == Some("false") {
        format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(title))
    } else {
        return Err(format!(
            "the layout of the column {name} of a value list with its header"
        ));
    };
    let mut ro = String::new();
    if c.attribute("readOnly") == Some("true") {
        ro.push_str(" readOnly=\"true\"");
    }
    if t.attribute("readOnly") == Some("true") {
        ro.push_str(" groupReadOnly=\"true\"");
    }
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    let label = c.attribute("kind") == Some("LabelField");
    let pic_field = c.attribute("kind") == Some("PictureField") || picture;
    let look = if check {
        "mode=\"Check\""
    } else if pic_field {
        "mode=\"Image\""
    } else if label {
        if c.attribute("columnEditMode").is_some() {
            "mode=\"Text\" editMode=\"Auto\""
        } else {
            "mode=\"Text\""
        }
    } else if platform_values {
        "editMode=\"Auto\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\""
    } else if presentation || typed_string {
        "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\""
    } else if no_quick_choice {
        "choiceBtnRepresentation=\"ShowInInputField\" finalQuickChoice=\"false\" \
finalInputByStringChoiceDataGetMode=\"false\" searchOnInput=\"Check\""
    } else {
        "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" finalQuickChoice=\"false\" \
finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" searchOnInput=\"Check\""
    };
    let footer = match c.attribute("footerHAlign") {
        Some(h) if o.platform || o.storage || typed_string || check => {
            format!(" footerHAlign=\"{}\"", esc(h))
        }
        _ => String::new(),
    };
    let (first, footer) = if check || label || pic_field {
        (String::new(), footer)
    } else {
        (footer, String::new())
    };
    let size = if check {
        String::new()
    } else if pic_field {
        " width=\"2\"".to_string()
    } else if typed_string {
        let len = tdp
            .and_then(|d| {
                d.descendants()
                    .find(|n| n.tag_name().name() == "Length")
                    .and_then(|n| n.text())
                    .and_then(|s| s.parse::<u32>().ok())
            })
            .unwrap_or(0);
        if len == 0 {
            " stretch=\"Hor\" width=\"15\"".to_string()
        } else if len <= 10 {
            format!(" width=\"{len}\"")
        } else {
            format!(" stretch=\"Hor\" width=\"{}\"", len.min(15))
        }
    } else {
        " stretch=\"Hor\" width=\"15\"".to_string()
    };
    let aw = if o.v85 { "ByDataAndTitle" } else { "None" };
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{first}{wrap} {look}{footer}{size} height=\"1\" \
displayImportance=\"Auto\" autoWidthInTable=\"{aw}\">{title}<hlfl:e formItem=\"{}\"{ro}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn lf_v8_type<'a>(tdp: Node<'a, 'a>) -> Option<&'a str> {
    let mut types = tdp
        .children()
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| n.text());
    let one = types.next()?;
    types.next().is_none().then_some(one)
}

fn value_column_group(o: &mut Out, g: Node, t: Node, table: &str) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let grouping = lf(g, "columnsData")
        .and_then(|d| d.attribute("grouping"))
        .map(|v| format!(" grouping=\"{}\"", esc(v)))
        .unwrap_or_default();
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumnsGroup\"{grouping}><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(name)
        ),
    );
    for c in g.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" => value_column(o, c, t, name)?,
            "predefined" | "columnsData" => {}
            other => {
                return Err(format!(
                    "the layout of the item of the kind {other} in the columns {name} of a value list"
                ));
            }
        }
    }
    Ok(())
}

fn edit_column_group(
    o: &mut Out,
    g: Node,
    parent: &str,
    table_ro: bool,
    form: &Form,
) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if form.hidden.contains(name)
        || g.attribute("userVisible") == Some("false")
        || (!o.user_shown.contains(name) && user_hidden_in(o.desc, name))
    {
        return Ok(());
    }
    column_group_head(o, g, parent)?;
    for c in g.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" => edit_column(o, c, name, table_ro, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") => {
                edit_column_group(o, c, name, table_ro, form)?
            }
            _ => {}
        }
    }
    Ok(())
}

fn edit_column(
    o: &mut Out,
    c: Node,
    table: &str,
    table_ro: bool,
    form: &Form,
) -> Result<(), String> {
    let ft = footer_text(c);
    let name = c.attribute("name").unwrap_or_default();
    if form.hidden.contains(name)
        || c.attribute("userVisible") == Some("false")
        || (!o.user_shown.contains(name) && user_hidden_in(o.desc, name))
    {
        return Ok(());
    }
    let orig_kind = c.attribute("kind").unwrap_or_default();
    let has_tdp = field_has_tdp(c);
    if !has_tdp && field_is_current_data(o.desc, c) {
        return Ok(());
    }
    let table_has_dp = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| field_has_data_path(o.desc, t));
    let col_has_dp = field_has_data_path(o.desc, c);
    if !has_tdp && table_has_dp && !col_has_dp && orig_kind != "PictureField" {
        return Ok(());
    }
    if (field_is_non_edit_composite_uuid(c) || field_is_non_edit_picture_composite(c))
        && orig_kind != "Default"
    {
        return Ok(());
    }
    let composer = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(is_composer_table);
    let single_uuid = field_is_single_uuid(c);
    let converted_uuid = single_uuid && orig_kind != "LabelField";
    let forced_picture = has_tdp && field_is_single_picture_or_storage(c);
    let picture_ok_tdp = has_tdp && field_is_picture_allowed_tdp(c);
    let kind = if single_uuid
        || (!has_tdp && !col_has_dp && (orig_kind != "PictureField" || !o.platform))
    {
        "LabelField"
    } else if forced_picture && !composer {
        "PictureField"
    } else if (orig_kind == "PictureField" && !composer && !o.platform && !picture_ok_tdp)
        || (!has_tdp && !matches!(orig_kind, "InputField" | "LabelField" | "PictureField"))
    {
        "InputField"
    } else {
        orig_kind
    };
    if kind == "PictureField" && !composer {
        let ids: Vec<&str> = lf(c, "prop")
            .map(|p| lf_all(p, "id").filter_map(|i| i.text()).collect())
            .unwrap_or_default();
        let record_set = lf(c, "propName")
            .and_then(|p| p.text())
            .is_some_and(|p| p.contains(".REGISTERRECORDS."));
        let through = ids.len() > 3 && !record_set;
        if through && let Some((last, base)) = ids.split_last() {
            o.tri.push((base.join(" "), last.to_string()));
        }
        let closed = table_ro || !o.platform && group_read_only(c);
        return picture_table_column(o, c, table, form, through || of_reference(&ids), closed);
    }
    if !matches!(
        kind,
        "InputField" | "LabelField" | "CheckBoxField" | "PictureField"
    ) {
        return Err(format!("the layout of the column {name} ({kind})"));
    }
    let any_ref = kind == "InputField"
        && (!has_tdp
            || lf(c, "tdp").is_some_and(|d| {
                d.children()
                    .any(|x| x.tag_name().name() == "TypeSet" && x.text() == Some("cfg:AnyRef"))
            }));
    let t = if any_ref || kind == "PictureField" {
        None
    } else if !has_tdp {
        Some(if col_has_dp {
            FieldType::Any
        } else {
            FieldType::NoDataPath
        })
    } else {
        Some(field_type(c)?)
    };
    let input = (!converted_uuid).then(|| lf(c, "inputData")).flatten();
    let attr = collection_attr(form, o.desc, c).and_then(|(_, a)| a);
    let record_set = lf(c, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.contains(".REGISTERRECORDS."));
    let ids: Vec<&str> = lf(c, "prop")
        .map(|p| lf_all(p, "id").filter_map(|i| i.text()).collect())
        .unwrap_or_default();
    let through = ids.len() > 3 && !record_set && !composer;
    if through && let Some((last, base)) = ids.split_last() {
        o.tri.push((base.join(" "), last.to_string()));
    }
    let own = !record_set && (attr.is_some() || collection_attr(form, o.desc, c).is_some());
    let in_created_table = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("org") == Some("AddedFromContext"));
    let read_only = (kind == "LabelField" && !in_created_table)
        || c.attribute("readOnly") == Some("true")
        || o.readonly.contains(name);
    let parameter_name = composer
        && lf(c, "propName")
            .and_then(|p| p.text())
            .is_some_and(|p| p.ends_with(".PARAMETER"));
    let e_read_only = read_only || through || parameter_name;
    let required = !read_only && !table_ro && attr.is_some_and(checks_filling);
    let date_or_check = kind == "LabelField"
        && !composer
        && !o.platform
        && matches!(
            t,
            Some(FieldType::DateTime | FieldType::Date | FieldType::Time | FieldType::Boolean)
        );
    let mut out = String::new();
    let picture = kind == "PictureField" || matches!(t, Some(FieldType::Picture));
    let available_field = composer
        && c.ancestors()
            .find(|a| a.has_tag_name((NS_LF, "table")))
            .is_some_and(|t| {
                lf(t, "propName")
                    .and_then(|p| p.text())
                    .is_some_and(|p| !p.contains('.'))
                    && lf(t, "tdp").is_some_and(|d| {
                        d.children()
                            .any(|x| x.text() == Some("dcsset:AvailableFields"))
                    })
            });
    let own_ro_table = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("readOnly") == Some("true"));
    if kind == "LabelField" {
        out.push_str(" mode=\"Text\"");
    } else if kind == "CheckBoxField" {
        out.push_str(" mode=\"Check\"");
    } else if picture {
        out.push_str(" mode=\"Image\"");
    }
    let no_header = c.attribute("showInHeader") == Some("false");
    if !composer && c.attribute("showInFooter") == Some("false") && !no_header {
        out.push_str(" showInFooter=\"false\"");
    }
    if (o.platform && !composer) || date_or_check {
        if let Some(v) = c.attribute("hAlign") {
            out.push_str(&format!(" columnHAlign=\"{}\"", esc(v)));
        }
        if let Some(v) = c.attribute("headerHAlign") {
            out.push_str(&format!(" headerHAlign=\"{}\"", esc(v)));
        }
    }
    if no_header && date_or_check {
        out.push_str(" showInHeader=\"false\"");
        if c.attribute("showInFooter") == Some("false") {
            out.push_str(" showInFooter=\"false\"");
        }
    } else if no_header {
        out.push_str(" showInHeader=\"false\" showInFooter=\"false\"");
    }
    let desc = o.desc;
    if let Some(v) = c
        .attribute("footerHAlign")
        .map(str::to_string)
        .or_else(|| desc_prop(desc, name, "FooterHorizontalAlign"))
    {
        out.push_str(&format!(" footerHAlign=\"{}\"", esc(&v)));
    }
    if let Some(m) = c.attribute("columnEditMode") {
        let auto = c.attribute("autoEditMode") == Some("true") || o.platform && !composer;
        let mode = if auto { "Auto" } else { m };
        if composer || mode != "Enter" {
            out.push_str(&format!(" editMode=\"{}\"", esc(mode)));
        }
    }
    if input.is_some_and(|d| d.attribute("textEdit") == Some("false")) {
        out.push_str(" textEdit=\"false\"");
    }
    if ((o.platform && !composer) || date_or_check) && c.attribute("autoCellHeight") == Some("true")
    {
        out.push_str(" autoCellHeight=\"true\"");
    }
    let platform_hyper =
        ((o.platform && !composer) || date_or_check) && c.attribute("cellHyper") == Some("true");
    let hyper_late = platform_hyper && kind == "InputField";
    if platform_hyper && !hyper_late {
        out.push_str(" hyper=\"true\"");
        if let Some(w) = lf(c, "imageData").and_then(|d| d.attribute("width")) {
            out.push_str(&format!(" width=\"{}\"", esc(w)));
        }
    }
    if attr.is_some_and(|a| matches!(a.prop("MarkNegatives"), Some(Value::Bool(true))))
        && !read_only
        && !table_ro
    {
        out.push_str(" markNegatives=\"true\"");
    }
    let mut wrap_false = false;
    let mut clear_btn = false;
    let mut list_choice = false;
    let mut rows: Option<&str> = lf(c, "textData")
        .and_then(|d| d.attribute("rowsCount"))
        .filter(|r| o.platform && *r != "1");
    if let Some(d) = input {
        for a in d.attributes() {
            match (a.name(), a.value()) {
                ("rowsCount", v) => rows = Some(v).filter(|v| o.platform || *v != "0"),
                (
                    "format" | "inputFormat" | "markNeg" | "psw" | "mlt" | "choiceListHeight"
                    | "choiceListMinWidth" | "inputHint",
                    _,
                ) => {}
                ("wrap", "false") => wrap_false = true,
                ("clearBtn", "true") => clear_btn = true,
                ("clearBtn", "false") => {}
                ("listChoice" | "listChoiceMode", "true") => list_choice = true,
                ("listChoice" | "listChoiceMode", "false") => {}
                ("spinBtn" | "quickChoice" | "extendedEditMultipleValues" | "clearEvents", _) => {}
                (
                    "choiceListBtn" | "choiceBtn" | "dropListBtn" | "openBtn" | "createBtn"
                    | "choiceBtnRep" | "chooseType" | "multiLine" | "maxWidth" | "autoMaxWidth"
                    | "mask" | "editFormat" | "autoMark" | "autoChoice" | "markNegatives"
                    | "multipleValues",
                    _,
                ) => {}
                ("horStretch", _) => {}
                (
                    "choice"
                    | "editTextUpdateMode"
                    | "textEdit"
                    | "multipleValuesTextColor"
                    | "multipleValuesBackColor"
                    | "multipleValuesHyperlink"
                    | "allowInputEmptyMultipleValues"
                    | "allowMultipleValuesDuplicates"
                    | "showCheckBoxesInDropList"
                    | "typeDomainEnabled"
                    | "timeChoiceMode"
                    | "textSize"
                    | "choiceHistory"
                    | "autoShowClearButtonMode"
                    | "autoShowOpenButtonMode"
                    | "autoCorrectionOnTextInput"
                    | "spellCheckingOnTextInput"
                    | "autoCapitalizationOnTextInput"
                    | "autofillHint"
                    | "specialTextInputMode"
                    | "onScreenKeyboardReturnKeyText"
                    | "heightControlVariant"
                    | "multipleValuePictureSize"
                    | "multipleValuePictureShape"
                    | "verStretch"
                    | "minWidth"
                    | "autoMaxHeight"
                    | "maxHeight"
                    | "choiceType"
                    | "choiceBtnRepresentation"
                    | "incompleteChoice",
                    _,
                ) => {}
                ("width", _) => {}
                (k, v) => return Err(format!("the layout of the column {name} with {k}={v}")),
            }
        }
    }
    if wrap_false && !matches!(t, Some(FieldType::DateTime)) {
        out.push_str(" wrap=\"false\"");
    }
    let spin = input.and_then(|d| d.attribute("spinBtn")) == Some("true");
    let quick = input.and_then(|d| d.attribute("quickChoice")) != Some("false");
    let auto = if required {
        " autoChoice=\"true\" autoMark=\"true\""
    } else {
        ""
    };
    let stretch = if t.as_ref().is_none_or(stretches) {
        " stretch=\"Hor\""
    } else {
        ""
    };
    let stretch = match input
        .and_then(|d| d.attribute("horStretch"))
        .filter(|_| composer)
    {
        Some("true") => " stretch=\"Hor\"",
        Some(_) => "",
        None => stretch,
    };
    let own_width = input
        .and_then(|d| d.attribute("width"))
        .filter(|_| composer);
    let composer_width = own_width.map_or_else(
        || " width=\"15\"".to_string(),
        |w| format!(" width=\"{}\" useStdFontForWidthCalculate=\"true\"", esc(w)),
    );
    let importance = match c
        .attribute("displayImportance")
        .map(str::to_string)
        .or_else(|| desc_attr(desc, name, "DisplayImportance"))
    {
        Some(v) if v != "Usual" => format!(" displayImportance=\"{}\"", esc(&v)),
        _ if table_ro || !own || date_or_check => " displayImportance=\"Auto\"".to_string(),
        _ => String::new(),
    };
    match (t.as_ref(), kind) {
        (Some(FieldType::Number(digits, _)), "CheckBoxField") if !composer && !o.platform => {
            if lf(c, "checkData").and_then(|d| d.attribute("threeState")) == Some("true") {
                out.push_str(" threeState=\"true\"");
            }
            out.push_str(&format!(" height=\"1\"{importance}"));
            if *digits > 0 {
                out.push_str(&format!(" defaultHeaderFooterWidth=\"{}\"", digits.min(&10)));
            }
        }
        (None, "InputField") if composer => out.push_str(&format!(
            " choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"auto\" finalQuickChoice=\"false\" \
finalInputByStringChoiceDataGetMode=\"false\" searchOnInput=\"Check\"{stretch} width=\"{}\" \
useStdFontForWidthCalculate=\"true\" height=\"1\"{importance}",
            esc(input.and_then(|d| d.attribute("width")).unwrap_or("15"))
        )),
        (None, "InputField") => {
            let has_tdp = field_has_tdp(c);
            let compat = super::session::compat_code(form.cfg);
            let has_dt = lf(c, "tdp").is_some_and(|tdp| {
                tdp.children()
                    .any(|n| n.tag_name().name() == "Type" && n.text() == Some("xs:dateTime"))
            });
            let list_choice = !has_tdp && input.and_then(|d| d.attribute("listChoice")) == Some("true");
            if has_dt {
                out.push_str(" format=\"DLF=DT\" inputFormat=\"DLF=DT\"");
            }
            if list_choice {
                out.push_str(" dropListBtn=\"true\"");
            }
            if has_tdp {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if clear_btn {
                out.push_str(" clearBtn=\"true\"");
            }
            if list_choice {
                out.push_str(" listChoiceMode=\"true\"");
            }
            if has_tdp {
                out.push_str(" enableCreateButton=\"auto\"");
            }
            let buttons = usize::from(has_tdp) + usize::from(clear_btn) + usize::from(list_choice);
            let btns = if buttons > 0 {
                format!(" buttonsCount=\"{buttons}\"")
            } else {
                String::new()
            };
            let choice_attr = if has_tdp || compat >= 80314 {
                " choice=\"Items\""
            } else {
                ""
            };
            let own_w = input.and_then(|d| d.attribute("width"));
            let w_val = own_w.unwrap_or(if !has_tdp && compat < 80307 { "20" } else { "15" });
            let std_font = if own_w.is_some() {
                " useStdFontForWidthCalculate=\"true\""
            } else {
                ""
            };
            out.push_str(&format!(
                " quickChoice=\"auto\" finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\"\
{choice_attr} searchOnInput=\"Check\" stretch=\"Hor\" width=\"{}\"{std_font}{btns} height=\"1\"{importance}",
                esc(w_val)
            ));
        }
        (Some(FieldType::Mixed { format, .. }), "LabelField") => {
            let data = lf(c, "textData");
            let own = data.and_then(|d| d.attribute("width"));
            let col_stretch = match data.and_then(|d| d.attribute("horStretch")) {
                Some("true") => true,
                Some("false") => false,
                _ => t.as_ref().is_some_and(stretches),
            };
            let shown = data.and_then(|d| d.attribute("format")).or(*format);
            out.push_str(&format!(
                "{}{} width=\"{}\"{} height=\"1\"{importance}",
                shown.map_or_else(String::new, |f| format!(" format=\"{}\"", esc(f))),
                if col_stretch { " stretch=\"Hor\"" } else { "" },
                esc(own.unwrap_or("15")),
                if own.is_some() {
                    " useStdFontForWidthCalculate=\"true\""
                } else {
                    ""
                }
            ));
        }
        (
            Some(
                FieldType::Any
                | FieldType::NoDataPath
                | FieldType::Uuid
                | FieldType::CompositeWithUuid
                | FieldType::Ref
                | FieldType::Enum
                | FieldType::CompositeRef
                | FieldType::AnyRef
                | FieldType::ExchangePlanRef
                | FieldType::RefOrString,
            ),
            "LabelField",
        ) => {
            let compat = super::session::compat_code(form.cfg);
            let data = (!converted_uuid).then(|| lf(c, "textData")).flatten();
            let own = data.and_then(|d| d.attribute("width"));
            let def_w = if matches!(t, Some(FieldType::NoDataPath)) {
                "4"
            } else if compat < 80307 {
                "20"
            } else {
                "15"
            };
            let w = own.unwrap_or(def_w);
            let col_stretch = if matches!(t, Some(FieldType::NoDataPath)) {
                if data.and_then(|d| d.attribute("horStretch")) == Some("true") {
                    " stretch=\"Hor\""
                } else {
                    ""
                }
            } else if data.and_then(|d| d.attribute("horStretch")) == Some("false") {
                ""
            } else {
                " stretch=\"Hor\""
            };
            let std_font = if own.is_some() {
                " useStdFontForWidthCalculate=\"true\""
            } else {
                ""
            };
            out.push_str(&format!(
                "{col_stretch} width=\"{}\"{std_font} height=\"1\"{importance}",
                esc(w)
            ));
        }
        (Some(FieldType::CompositeWithUuid), "InputField") => {
            let compat = super::session::compat_code(form.cfg);
            let tdp = lf(c, "tdp");
            let has_ts = tdp
                .is_some_and(|d| d.children().any(|n| n.tag_name().name() == "TypeSet"));
            let t_list: Vec<String> = tdp
                .into_iter()
                .flat_map(|d| d.children())
                .filter(|n| n.tag_name().name() == "Type")
                .filter_map(|n| n.text().map(str::to_string))
                .collect();
            let has_dt = t_list.iter().any(|ty| ty == "xs:dateTime");
            let choose_type = input.and_then(|d| d.attribute("choiceType")) != Some("false");
            if has_dt {
                out.push_str(" format=\"DLF=DT\" inputFormat=\"DLF=DT\"");
            }
            if list_choice {
                out.push_str(" dropListBtn=\"true\"");
            }
            if choose_type {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if clear_btn {
                out.push_str(" clearBtn=\"true\"");
            }
            if list_choice {
                out.push_str(" listChoiceMode=\"true\"");
            }
            let enable_create = resolve_table_column_create_button(
                form.cfg,
                &t_list,
                has_ts,
                tri_attr(input, "createBtn"),
                attr,
            );
            match enable_create {
                Tri::True => out.push_str(" enableCreateButton=\"true\""),
                Tri::Auto => out.push_str(" enableCreateButton=\"auto\""),
                Tri::False => {}
            }
            let mut buttons =
                usize::from(choose_type) + usize::from(clear_btn) + usize::from(list_choice);
            if compat < 80307 {
                buttons = buttons.max(2);
            }
            let own_w = input.and_then(|d| d.attribute("width"));
            let btns = if buttons > 0 && (own_w.is_none() || compat >= 80307) {
                format!(" buttonsCount=\"{buttons}\"")
            } else {
                String::new()
            };
            let choice_attr = if compat >= 80314 {
                " choice=\"Items\""
            } else {
                ""
            };
            let search_attr = if has_ts { " searchOnInput=\"Check\"" } else { "" };
            let w_val = own_w.unwrap_or(if compat < 80307 { "20" } else { "15" });
            let std_font = if own_w.is_some() {
                " useStdFontForWidthCalculate=\"true\""
            } else {
                ""
            };
            out.push_str(&format!(
                " quickChoice=\"auto\" finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\"\
{choice_attr}{search_attr} stretch=\"Hor\" width=\"{}\"{std_font}{btns} height=\"1\"{importance}",
                esc(w_val)
            ));
        }
        (Some(FieldType::DateTime | FieldType::Date), "LabelField") if o.platform => {
            let data = lf(c, "textData");
            let format = data.and_then(|d| d.attribute("format")).unwrap_or(
                if matches!(t, Some(FieldType::Date)) {
                    "DLF=D"
                } else {
                    "DLF=DT"
                },
            );
            let own = data.and_then(|d| d.attribute("width"));
            let width = own.unwrap_or(if matches!(t, Some(FieldType::Date)) {
                "9"
            } else {
                "15"
            });
            let stretch = match data.and_then(|d| d.attribute("horStretch")) {
                Some("false") => String::new(),
                Some("true") => " stretch=\"Hor\"".to_string(),
                _ => stretch.to_string(),
            };
            out.push_str(&format!(
                " format=\"{}\"{stretch} width=\"{}\"{} height=\"1\"{importance}",
                esc(format),
                esc(width),
                if own.is_some() {
                    " useStdFontForWidthCalculate=\"true\""
                } else {
                    ""
                }
            ));
        }
        (Some(t), "LabelField") if date_or_check => {
            let (size, height) = label_size(t, lf(c, "textData"));
            rows = height;
            out.push_str(&format!("{size} height=\"1\"{importance}"));
        }
        (Some(FieldType::Number(d, _)), "LabelField") => out.push_str(&format!(
            " width=\"{}\" height=\"1\"{importance} defaultHeaderFooterWidth=\"{}\"",
            (*d).min(40),
            (*d).min(10)
        )),
        (Some(FieldType::String(l)), "LabelField") => {
            let w = if *l == 0 { 15 } else { (*l).min(40) };
            let footer = if *l == 0 {
                String::new()
            } else {
                format!(" defaultHeaderFooterWidth=\"{}\"", (*l).min(20))
            };
            out.push_str(&format!(
                "{stretch} width=\"{w}\" height=\"1\"{importance}{footer}"
            ));
        }
        (Some(FieldType::PeriodBound), "InputField") => out.push_str(&format!(
            " format=\"DLF=DT\" inputFormat=\"DLF=DT\" choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" \
quickChoice=\"auto\" finalQuickChoice=\"false\" finalInputByStringChoiceDataGetMode=\"false\" choice=\"Items\" \
stretch=\"Hor\"{composer_width} buttonsCount=\"1\" height=\"1\"{importance}"
        )),
        (Some(FieldType::DateTime), "InputField") if composer => out.push_str(&format!(
            " format=\"DLF=DT\" inputFormat=\"DLF=DT\" choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" \
quickChoice=\"true\" choice=\"Items\"{stretch}{composer_width} buttonsCount=\"1\" height=\"1\"{importance}"
        )),
        (Some(FieldType::DateTime), "InputField") => {
            let wrap = if wrap_false { " wrap=\"false\"" } else { "" };
            out.push_str(&format!(
                " format=\"DLF=DT\" inputFormat=\"DLF=DT\"{wrap} choiceBtnRepresentation=\"ShowInInputField\" \
quickChoice=\"true\" choice=\"Items\" width=\"15\" height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::Number(d, f)), _) => {
            let choice = !read_only && !table_ro && number_choice(*f, input);
            let nonneg = number_nonnegative(c);
            if choice {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if spin {
                out.push_str(" spinBtn=\"true\"");
            }
            out.push_str(auto);
            out.push_str(" quickChoice=\"true\" choice=\"Items\"");
            let width = table_column_number_width(*d, *f, nonneg, 15).min(40);
            let buttons = usize::from(choice) + usize::from(spin);
            out.push_str(&format!(" width=\"{width}\""));
            if buttons > 0 {
                out.push_str(&format!(" buttonsCount=\"{buttons}\""));
            }
            out.push_str(&format!(
                " height=\"1\"{importance} defaultHeaderFooterWidth=\"{}\"",
                (*d).min(10)
            ));
        }
        (Some(FieldType::Ref), "InputField") => {
            out.push_str(" dropListBtn=\"true\"");
            if required {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInDropList\" openBtn=\"true\" enableCreateButton=\"true\"");
            out.push_str(auto);
            let refs = ref_attrs(form, o.desc, c, false);
            if refs.contains(" quickChoice=\"true\"") && quick {
                out.push_str(" quickChoice=\"true\"");
            }
            if refs.contains("inputByStringChoiceDataGetMode=\"Background\"") {
                out.push_str(" inputByStringChoiceDataGetMode=\"Background\"");
            }
            if let Some(id) = c
                .descendants()
                .find(|d| d.has_tag_name((NS_LF, "choiceFormId")))
                .and_then(|f| f.text())
            {
                out.push_str(&format!(" choiceForm=\"{}\"", esc(id)));
            }
            out.push_str(&format!(
                " choice=\"Items\"{stretch} width=\"15\" buttonsCount=\"2\" height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::String(0)), "InputField") if composer && c.attribute("cellHyper") == Some("true") => {
            let chosen = c.attribute("columnEditMode").is_none();
            if chosen {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if chosen {
                out.push_str(" clearBtn=\"true\"");
            }
            out.push_str(&format!(
                " quickChoice=\"true\" choice=\"Items\" hyper=\"true\"{stretch} width=\"15\"{} height=\"1\"{importance}",
                if chosen { " buttonsCount=\"2\"" } else { "" }
            ));
        }
        (Some(FieldType::String(0)), "InputField") if composer && own_width.is_some() => {
            out.push_str(&format!(
                " choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\"{stretch}{composer_width} \
height=\"1\"{importance}"
            ));
        }
        (Some(FieldType::String(l)), "InputField") => {
            if list_choice {
                out.push_str(" dropListBtn=\"true\"");
            }
            let choice = input.and_then(|d| d.attribute("choiceBtn")) == Some("true");
            if choice {
                out.push_str(" choiceBtn=\"true\"");
            }
            out.push_str(" choiceBtnRepresentation=\"ShowInInputField\"");
            if clear_btn {
                out.push_str(" clearBtn=\"true\"");
            }
            out.push_str(auto);
            out.push_str(" quickChoice=\"true\" choice=\"Items\"");
            if hyper_late {
                out.push_str(" hyper=\"true\"");
            }
            if list_choice {
                out.push_str(" listChoiceMode=\"true\"");
            }
            let w = if *l == 0 { 15 } else { (*l).min(40) };
            let footer = if *l == 0 && (table_ro || !own) {
                String::new()
            } else {
                format!(
                    " defaultHeaderFooterWidth=\"{}\"",
                    if *l == 0 { 15 } else { (*l).min(20) }
                )
            };
            let buttons = usize::from(list_choice) + usize::from(clear_btn) + usize::from(choice);
            let its_width = input.and_then(|d| d.attribute("width")).is_some();
            let cut = choice && *l > 40 && !its_width;
            let btns = if buttons > 0 && !cut {
                format!(" buttonsCount=\"{buttons}\"")
            } else {
                String::new()
            };
            out.push_str(&format!(
                "{stretch} width=\"{w}\"{btns} height=\"1\"{importance}{footer}"
            ));
        }
        (None, "PictureField")
            if o.platform
                && !composer
                && let Ok(FieldType::Number(d, _)) = field_type(c) =>
        {
            out.push_str(&format!(
                "{importance} defaultHeaderFooterWidth=\"{}\"",
                d.min(10)
            ));
        }
        (None, "PictureField") | (Some(FieldType::Picture), "InputField") => out.push_str(&importance),
        (Some(FieldType::ComposerField), "InputField") => out.push_str(&format!(
            " choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" clearBtn=\"true\" quickChoice=\"true\" choice=\"Items\"\
{stretch}{composer_width} buttonsCount=\"2\" height=\"1\"{importance}"
        )),
        (Some(FieldType::Boolean), "CheckBoxField") => {
            out.push_str(&format!(" height=\"1\"{importance}"));
        }
        (Some(FieldType::Enum), "InputField") => {
            let drop_list = !(composer && table_ro);
            let of_setting = !o.platform
                && lf(c, "propName")
                    .and_then(|p| p.text())
                    .is_some_and(|p| p.ends_with(".SETTINGSCOMPOSER.USERSETTINGS.COMPARISONTYPE"));
            if drop_list && of_setting {
                out.push_str(" choiceBtn=\"true\"");
            } else if drop_list {
                out.push_str(" dropListBtn=\"true\"");
            }
            let own = lf(c, "tdp")
                .and_then(lf_v8_type)
                .is_some_and(|t| t.starts_with("cfg:EnumRef."));
            out.push_str(if composer || o.platform || !own {
                " choiceBtnRepresentation=\"ShowInInputField\""
            } else {
                " choiceBtnRepresentation=\"ShowInDropList\""
            });
            out.push_str(auto);
            if composer || o.platform || enum_quick_choice(form.cfg, c) {
                out.push_str(" quickChoice=\"true\"");
            }
            if !o.platform || composer {
                out.push_str(" choice=\"Items\"");
            }
            let own = input.and_then(|d| d.attribute("width"));
            out.push_str(&format!(
                "{stretch} width=\"{}\"{}{} height=\"1\"{importance}",
                esc(own.unwrap_or("15")),
                if own.is_some() {
                    " useStdFontForWidthCalculate=\"true\""
                } else {
                    ""
                },
                if drop_list { " buttonsCount=\"1\"" } else { "" }
            ));
        }
        (
            Some(
                FieldType::CompositeRef
                | FieldType::AnyRef
                | FieldType::ExchangePlanRef
                | FieldType::Characteristic
                | FieldType::ValueList
                | FieldType::ValueListOrPrimitive
                | FieldType::Mixed { .. }
                | FieldType::RefOrString
                | FieldType::TypeDescription
                | FieldType::StandardPeriod
                | FieldType::Date
                | FieldType::Time
                | FieldType::Boolean,
            ),
            "InputField",
        ) if !composer => {
            let editable = !read_only && !table_ro;
            out.push_str(&input_table_column_attrs(
                o,
                c,
                form,
                InputTableColumnOpts {
                    editable,
                    emit_wrap_and_mark: false,
                    emit_footer_and_header: false,
                    emit_auto_width_in_table: false,
                    importance: &importance,
                },
            ));
        }
        _ => return Err(format!("the layout of the column {name} of the type {t:?}")),
    }
    if !composer && !o.platform {
        out = own_column_width(&own_column_attrs(&out, c), c);
        if kind == "InputField" && super::session::compat_code(form.cfg) >= 80307 {
            out = format!(" {}", column_buttons(&out, c, t.as_ref()).trim_start());
            if let Some(t) = t.as_ref().filter(|_| buttons_of_82(form.cfg)) {
                let quick = quick_choice_left(form, o.desc, c);
                out = format!(" {}", reference_buttons_82(&out, c, t, quick).trim_start());
            }
        }
        if kind == "InputField" && input.and_then(|d| d.attribute("choice")).is_none() {
            let old = super::session::compat_code(form.cfg) < 80314;
            out = column_choice(&out, t.as_ref(), &ids, old);
        }
        if input.is_some_and(|d| d.attribute("mlt") == Some("true")) {
            rows = rows.or(Some(if o.v85 { "3" } else { "2" }));
        }
    }
    if let Some(r) = rows {
        out = out.replacen(" height=\"1\"", &format!(" height=\"{}\"", esc(r)), 1);
    }
    let title = column_title(form, o.desc, c, name)?;
    let tooltip = attr
        .and_then(|a| ru(a.prop("ToolTip")))
        .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t)))
        .unwrap_or_default();
    let def = if c.attribute("defItem") == Some("true")
        || desc_prop(desc, name, "DefaultItem").as_deref() == Some("true")
    {
        " def=\"true\""
    } else {
        ""
    };
    let setting = lf(c, "propName")
        .and_then(|p| p.text())
        .is_some_and(|p| p.ends_with(".SETTINGSCOMPOSER.USERSETTINGS.SETTING"));
    let ro = if composer && (table_ro || picture || available_field || setting) {
        if table_ro && form.report_variant() {
            " readOnly=\"true\" groupReadOnly=\"true\""
        } else if table_ro && own_ro_table {
            if picture || c.attribute("columnEditMode").is_none() {
                " readOnly=\"true\" groupReadOnly=\"true\""
            } else {
                " groupReadOnly=\"true\""
            }
        } else if table_ro {
            " groupReadOnly=\"true\" readOnly=\"true\""
        } else {
            " readOnly=\"true\""
        }
    } else if table_ro && o.platform && c.attribute("enabled") == Some("false") {
        " enabled=\"false\" groupReadOnly=\"true\""
    } else if table_ro && o.platform && c.attribute("readOnly") == Some("true") {
        " readOnly=\"true\" groupReadOnly=\"true\""
    } else if !composer && !o.platform {
        let line = !record_set
            && ids.last() == Some(&"-2")
            && lf(c, "propName")
                .and_then(|p| p.text())
                .is_some_and(|p| p.ends_with(".LINENUMBER") || p.ends_with(".НОМЕРСТРОКИ"));
        let own = c.attribute("readOnly") == Some("true")
            || o.readonly.contains(name)
            || line
            || through
            || of_reference(&ids);
        match (own, table_ro || group_read_only(c)) {
            (true, true) => " readOnly=\"true\" groupReadOnly=\"true\"",
            (true, false) => " readOnly=\"true\"",
            (false, true) => " groupReadOnly=\"true\"",
            (false, false) => "",
        }
    } else if table_ro {
        " groupReadOnly=\"true\""
    } else if o.platform && !composer && c.attribute("enabled") == Some("false") {
        if c.attribute("skipOnInput") == Some("true") {
            " enabled=\"false\" readOnly=\"true\" skip=\"true\""
        } else {
            " enabled=\"false\" readOnly=\"true\""
        }
    } else if e_read_only {
        " readOnly=\"true\""
    } else {
        ""
    };
    let headless = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("showHeader") == Some("false"));
    let (inv_title, e_title) =
        if c.attribute("titleLocation") == Some("None") || headless || no_header {
            (
                format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
                String::new(),
            )
        } else {
            (
                String::new(),
                format!("<hlfl:title>{}</hlfl:title>", esc(&title)),
            )
        };
    let hyper = match c
        .attribute("cellHyperlinkDisplayVariant")
        .filter(|_| composer || platform_hyper)
    {
        Some(v) => format!(
            " cellHyperlinkRepresentation=\"Show\" cellHyperlinkDisplayVariant=\"{}\"",
            esc(v)
        ),
        None => String::new(),
    };
    let std_pic = |n: Option<Node>| {
        let r = n?.attribute("ref")?;
        Some(r.split_once(':').map_or(r, |(_, l)| l).to_string())
    };
    let header_pic = std_pic(lf(c, "headerPic"));
    let tooltip = match (&header_pic, lf(c, "tooltip").and_then(|t| t.text())) {
        (Some(_), Some(t)) if tooltip.is_empty() => {
            format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(t))
        }
        _ => tooltip,
    };
    let pictures = match header_pic {
        Some(h) => {
            let value = std_pic(lf(c, "imageData").and_then(|d| lf(d, "picValues")))
                .unwrap_or_else(|| h.clone());
            format!(
                "<hlfl:headerPic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d5p1:{}\"/>\
<hlfl:picVal xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d5p1:{}\"/>",
                esc(&h),
                esc(&value)
            )
        }
        None => match lf(c, "imageData")
            .and_then(|d| lf(d, "picValues"))
            .and_then(|p| Some((p.attribute("url")?, p.attribute("t"))))
            .filter(|_| o.platform && !composer)
        {
            Some((url, t)) => format!(
                "<hlfl:picVal{} url=\"{}\"/>",
                if t == Some("false") {
                    " t=\"false\""
                } else {
                    ""
                },
                esc(url)
            ),
            None => String::new(),
        },
    };
    let pictures = match lf(c, "textData")
        .and_then(|d| lf(d, "txtClr"))
        .filter(|_| o.platform && !composer)
    {
        Some(clr) => {
            let colour = color_as(clr, "txtClr", 5);
            format!(
                "{pictures}{colour}<hlfl:fnt xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" ref=\"style:NormalTextFont\" \
kind=\"StyleItem\"/>"
            )
        }
        None => match lf(c, "inputData")
            .and_then(|d| lf(d, "fnt"))
            .filter(|_| o.platform && !composer)
        {
            Some(f) => format!(
                "{pictures}{}",
                f.document().input_text()[f.range()].replacen("<lf:fnt", "<hlfl:fnt", 1)
            ),
            None => pictures,
        },
    };
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    let out = if composer
        && super::session::compat_code(form.cfg) < 80314
        && lf(c, "inputData")
            .and_then(|d| d.attribute("choice"))
            .is_none()
    {
        out.replacen(" choice=\"Items\"", "", 1)
    } else {
        out
    };
    let aw = if o.v85 { "ByDataAndTitle" } else { "None" };
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{out} autoWidthInTable=\"{aw}\"{hyper}>{tooltip}{ft}{inv_title}{pictures}<hlfl:e \
formItem=\"{}\"{ro}{def}>{e_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn enum_quick_choice(cfg: &Configuration, c: Node) -> bool {
    lf(c, "tdp")
        .and_then(lf_v8_type)
        .and_then(|t| t.strip_prefix("cfg:EnumRef."))
        .and_then(|name| {
            (cfg.objects.iter()).find(|o| o.kind == md_model::MdKind::Enum && o.name == name)
        })
        .is_none_or(|o| md_text_prop(o, "QuickChoice") != Some("false"))
}

fn column_choice(attrs: &str, t: Option<&FieldType>, ids: &[&str], old: bool) -> String {
    if old && !ids.last().is_some_and(|i| i.starts_with("0:")) {
        return attrs.replacen(" choice=\"Items\"", "", 1);
    }
    let date = matches!(
        t,
        Some(FieldType::DateTime | FieldType::Date | FieldType::Time)
    );
    if !date || attrs.contains(" choice=\"") {
        return attrs.to_string();
    }
    let before = ["searchOnInput", "stretch", "width"];
    format!(" {}", set_xml_attr(attrs, "choice", "Items", &before))
}

fn of_other_data(form: &Form, desc: Option<&DescIndex<'_>>, n: Node) -> bool {
    let ids: Vec<&str> = lf(n, "prop")
        .map(|p| lf_all(p, "id").filter_map(|i| i.text()).collect())
        .unwrap_or_default();
    let [_, attribute, last] = ids[..] else {
        return false;
    };
    let path = lf(n, "propName").and_then(|p| p.text()).unwrap_or_default();
    let total = last.starts_with("101000000:");
    let of_metadata = |id: &str| id.starts_with("0:");
    total
        || of_metadata(attribute)
            && of_metadata(last)
            && !path.contains(".REGISTERRECORDS.")
            && collection_attr(form, desc, n).is_none()
}

fn of_reference(ids: &[&str]) -> bool {
    matches!(ids, [_, column, _] if column.parse::<u32>().is_ok())
}

fn buttons_of_82(cfg: &Configuration) -> bool {
    is_v82_iface(cfg) && super::session::compat_code(cfg) >= 80303
}

fn quick_choice_left(form: &Form, desc: Option<&DescIndex<'_>>, n: Node) -> bool {
    match lf(n, "inputData").and_then(|d| d.attribute("quickChoice")) {
        Some("true") => true,
        Some("false") => false,
        _ => !data_attribute(form, desc, n).is_some_and(
            |a| matches!(a.prop("QuickChoice"), Some(Value::Text(t)) if t == "DontUse"),
        ),
    }
}

fn reference_buttons_82(attrs: &str, n: Node, t: &FieldType, quick: bool) -> String {
    const AFTER: [&str; 9] = [
        "choiceBtnRepresentation",
        "timeChoiceMode",
        "clearBtn",
        "spinBtn",
        "openBtn",
        "listChoiceMode",
        "quickChoice",
        "choice",
        "enableCreateButton",
    ];
    if !matches!(t, FieldType::Ref | FieldType::Enum) {
        return attrs.to_string();
    }
    let data = lf(n, "inputData");
    let asked = |name: &str| {
        data.and_then(|d| d.attribute(name))
            .filter(|v| *v != "Auto")
    };
    let mut out = attrs.to_string();
    if asked("dropListBtn") != Some("true") {
        out = strip_xml_attr(&out, "dropListBtn");
    }
    let choice = match asked("choiceBtn") {
        Some(asked) => asked == "true",
        None => !read_only_above(n),
    };
    out = if choice {
        set_xml_attr(&out, "choiceBtn", "true", &AFTER)
    } else {
        strip_xml_attr(&out, "choiceBtn")
    };
    let shown = if quick || asked("listChoice") == Some("true") {
        "ShowInInputField"
    } else {
        asked("choiceBtnRepresentation").unwrap_or("ShowInDropListAndInInputField")
    };
    out = set_xml_attr(&out, "choiceBtnRepresentation", shown, &AFTER[1..]);
    let has = |button: &str| usize::from(out.contains(&format!("{button}=\"true\"")));
    let count = has("dropListBtn")
        + has("choiceBtn") * usize::from(shown != "ShowInDropList")
        + has("clearBtn")
        + has("spinBtn")
        + has("openBtn");
    out = strip_xml_attr(&out, "buttonsCount");
    if count > 0 {
        out = set_xml_attr(
            &out,
            "buttonsCount",
            &count.to_string(),
            &["height", "mobileTextEdit"],
        );
    }
    out
}

fn group_read_only(n: Node) -> bool {
    n.parent().is_some_and(read_only_above)
}

fn column_buttons(attrs: &str, c: Node, t: Option<&FieldType>) -> String {
    const AFTER: [&str; 7] = [
        "choiceBtnRepresentation",
        "clearBtn",
        "spinBtn",
        "openBtn",
        "enableCreateButton",
        "listChoiceMode",
        "quickChoice",
    ];
    let data = lf(c, "inputData");
    let asked = |button: &str| data.and_then(|d| d.attribute(button));
    let reference = matches!(t, Some(FieldType::Ref));
    let listed = reference || matches!(t, Some(FieldType::Enum));
    let composite = (t.is_none()
        || matches!(
            t,
            Some(
                FieldType::AnyRef
                    | FieldType::Characteristic
                    | FieldType::CompositeRef
                    | FieldType::RefOrString
                    | FieldType::ExchangePlanRef
                    | FieldType::Mixed { .. }
                    | FieldType::CompositeWithUuid
                    | FieldType::ValueListOrPrimitive
            )
        ))
        && asked("choiceType") != Some("false");
    let edited = !read_only_above(c);
    let mut out = attrs.to_string();
    if matches!(t, Some(FieldType::Number(..))) && asked("listChoice") == Some("true") {
        if asked("choiceBtn") != Some("true") {
            out = strip_xml_attr(&out, "choiceBtn");
        }
        if edited || asked("dropListBtn") == Some("true") {
            out = set_xml_attr(&out, "dropListBtn", "true", &AFTER);
        }
    }
    if edited
        && asked("choiceBtn").is_none()
        && matches!(t, Some(FieldType::DateTime | FieldType::Date))
    {
        out = set_xml_attr(&out, "choiceBtn", "true", &AFTER);
    }
    for (button, from) in [
        ("choiceListBtn", 0),
        ("dropListBtn", 0),
        ("choiceBtn", 0),
        ("clearBtn", 2),
        ("openBtn", 4),
    ] {
        let there = out.contains(&format!("{button}=\"true\""));
        let kept = button == "openBtn" || button == "choiceBtn" && composite;
        match asked(button) {
            Some("true") if button == "choiceListBtn" => {
                out = strip_xml_attr(&out, button);
            }
            Some("true") if !there => {
                let before: Vec<&str> = (button == "dropListBtn")
                    .then_some("choiceBtn")
                    .into_iter()
                    .chain(AFTER[from..].iter().copied())
                    .collect();
                out = set_xml_attr(&out, button, "true", &before);
            }
            Some("true") => {}
            Some("false") => out = strip_xml_attr(&out, button),
            _ if !edited && !kept => out = strip_xml_attr(&out, button),
            _ => {}
        }
    }
    if let Some(shown) = asked("choiceBtnRepresentation").filter(|v| *v != "Auto") {
        out = set_xml_attr(&out, "choiceBtnRepresentation", shown, &AFTER[1..]);
    }
    let has = |button: &str| usize::from(out.contains(&format!("{button}=\"true\"")));
    let choice = has("choiceBtn")
        * usize::from(
            asked("choiceBtnRepresentation") != Some("ShowInDropList")
                && (!listed || asked("dropListBtn") == Some("false")),
        );
    let count = has("choiceListBtn")
        + has("dropListBtn")
        + choice
        + has("clearBtn")
        + has("spinBtn")
        + has("openBtn");
    let cut = matches!(t, Some(FieldType::String(l)) if *l > 40) && asked("width").is_none();
    out = strip_xml_attr(&out, "buttonsCount");
    if count > 0 && !cut {
        out = set_xml_attr(&out, "buttonsCount", &count.to_string(), &["height"]);
    }
    out
}

fn label_size<'a>(t: &FieldType, data: Option<Node<'a, '_>>) -> (String, Option<&'a str>) {
    let (format, width) = match t {
        FieldType::Date => (" format=\"DLF=D\"", 9),
        FieldType::Time => (" format=\"DLF=T\"", 8),
        FieldType::DateTime => (" format=\"DLF=DT\"", 15),
        _ => ("", 10),
    };
    let of = |a: &str| data.and_then(|d| d.attribute(a));
    let stretch = match of("horStretch") {
        Some("true") => " stretch=\"Hor\"",
        _ => "",
    };
    let width = match of("width") {
        Some(own) => format!(
            " width=\"{}\" useStdFontForWidthCalculate=\"true\"",
            esc(own)
        ),
        None => {
            let max = of("maxWidth")
                .and_then(|m| m.parse().ok())
                .filter(|m| *m > 0);
            format!(" width=\"{}\"", max.map_or(width, |m: u32| m.min(width)))
        }
    };
    (
        format!("{format}{stretch}{width}"),
        of("rowsCount").filter(|r| !matches!(*r, "0" | "1")),
    )
}

fn own_column_attrs(attrs: &str, c: Node) -> String {
    const ORDER: [&str; 47] = [
        "format",
        "inputFormat",
        "markNegatives",
        "wrap",
        "pwd",
        "extended",
        "textEdit",
        "multiLine",
        "choiceListBtn",
        "dropListBtn",
        "choiceBtn",
        "choiceBtnRepresentation",
        "clearBtn",
        "spinBtn",
        "openBtn",
        "enableCreateButton",
        "mask",
        "listChoiceMode",
        "choiceListHeight",
        "choiceListMinWidth",
        "autoChoice",
        "autoChoiceMode",
        "autoMark",
        "quickChoice",
        "finalQuickChoice",
        "inputByStringChoiceDataGetMode",
        "finalInputByStringChoiceDataGetMode",
        "choiceForm",
        "choice",
        "hyper",
        "threeState",
        "searchOnInput",
        "inputHint",
        "dropListTooltip",
        "choiceButtonTitle",
        "timeChoiceMode",
        "choiceHistory",
        "stretch",
        "width",
        "useStdFontForWidthCalculate",
        "buttonsCount",
        "height",
        "fixedInTable",
        "displayImportance",
        "defaultHeaderFooterWidth",
        "autoWidthInTable",
        "cellHyperlinkRepresentation",
    ];
    let Some(data) = lf(c, "inputData").or_else(|| lf(c, "textData")) else {
        return attrs.to_string();
    };
    let mut out = attrs.to_string();
    for (own, laid) in [
        ("format", "format"),
        ("inputFormat", "inputFormat"),
        ("markNeg", "markNegatives"),
        ("psw", "pwd"),
        ("mlt", "multiLine"),
        ("choiceListHeight", "choiceListHeight"),
        ("choiceListMinWidth", "choiceListMinWidth"),
        ("inputHint", "inputHint"),
    ] {
        let Some(v) = data.attribute(own) else {
            continue;
        };
        if matches!(v, "" | "0" | "false" | "Auto") {
            continue;
        }
        let at = ORDER.iter().position(|a| *a == laid).unwrap_or(0);
        out = format!(" {}", set_xml_attr(&out, laid, v, &ORDER[at + 1..]));
    }
    out
}

fn own_column_width(attrs: &str, c: Node) -> String {
    const WIDTH: &str = " width=\"";
    let data = lf(c, "inputData").or_else(|| lf(c, "textData"));
    let asked = |name: &str| data.and_then(|d| d.attribute(name));
    let Some(own) = asked("width").filter(|w| w.parse::<u16>().is_ok_and(|w| w > 0)) else {
        return attrs.to_string();
    };
    let Some((head, rest)) = attrs.split_once(WIDTH) else {
        return attrs.to_string();
    };
    let Some((_, tail)) = rest.split_once('"') else {
        return attrs.to_string();
    };
    let head = match asked("horStretch") {
        Some("false") => head.replacen(" stretch=\"Hor\"", "", 1),
        Some("true") if !head.contains(" stretch=\"") => format!("{head} stretch=\"Hor\""),
        _ => head.to_string(),
    };
    let tail = tail.replacen(" useStdFontForWidthCalculate=\"true\"", "", 1);
    format!("{head}{WIDTH}{own}\" useStdFontForWidthCalculate=\"true\"{tail}")
}

fn total_number(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    n: Node,
) -> Option<md_model::NumberQualifiers> {
    let (o, field) = data_object(form, desc, n)?;
    let (section, total) = field.split_once(".TOTAL")?;
    o.children
        .iter()
        .filter(|t| {
            t.tag == ChildTag::TabularSection
                && bsl_prim::fold_name(&t.name) == bsl_prim::fold_name(section)
        })
        .flat_map(|t| t.children.iter())
        .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(total))?
        .type_desc()?
        .number
}

fn rows_picture(t: Node) -> String {
    let Some(p) = lf(t, "rowsPic") else {
        return String::new();
    };
    if let Some(url) = p.attribute("url") {
        let opaque = if p.attribute("t") == Some("false") {
            " t=\"false\""
        } else {
            ""
        };
        return format!("<hlfl:rowsPic{opaque} url=\"{}\"/>", esc(url));
    }
    let r = p.attribute("ref").unwrap_or_default();
    let r = r.split_once(':').map_or(r, |(_, n)| n);
    let at = |k: &str| {
        p.attribute(k)
            .map(|v| format!(" {k}=\"{}\"", esc(v)))
            .unwrap_or_default()
    };
    format!(
        "<hlfl:rowsPic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"{}{}{} ref=\"d5p1:{}\"/>",
        at("t"),
        at("tx"),
        at("ty"),
        esc(r)
    )
}

fn number_nonnegative(c: Node) -> bool {
    lf(c, "tdp").is_some_and(|t| {
        t.descendants()
            .any(|n| n.tag_name().name() == "AllowedSign" && n.text() == Some("Nonnegative"))
    })
}

fn column_catalog<'c>(form: &Form<'c>, c: Node) -> Option<&'c md_model::MdObject> {
    let types: Vec<&str> = lf(c, "tdp")?
        .children()
        .filter(|t| t.tag_name().name() == "Type")
        .filter_map(|t| t.text())
        .collect();
    let [t] = types.as_slice() else {
        return None;
    };
    let name = t
        .split_once(':')
        .map_or(*t, |(_, r)| r)
        .strip_prefix("CatalogRef.")?;
    form.cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Catalog && o.name == name)
}

struct InputTableColumnOpts<'a> {
    editable: bool,
    emit_wrap_and_mark: bool,
    emit_footer_and_header: bool,
    emit_auto_width_in_table: bool,
    importance: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tri {
    False,
    True,
    Auto,
}

fn tri_attr(node: Option<Node>, name: &str) -> Tri {
    match node.and_then(|d| d.attribute(name)) {
        Some("true") => Tri::True,
        Some("false") => Tri::False,
        _ => Tri::Auto,
    }
}

fn md_text_prop<'a>(o: &'a md_model::MdObject, prop: &str) -> Option<&'a str> {
    match o.prop(prop) {
        Some(Value::Text(t)) => Some(t.as_str()),
        Some(Value::Bool(true)) => Some("true"),
        Some(Value::Bool(false)) => Some("false"),
        _ => None,
    }
}

fn md_u32_prop(o: &md_model::MdObject, prop: &str) -> Option<u32> {
    match o.prop(prop) {
        Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn applied_ref_object<'c>(
    cfg: &'c Configuration,
    ty: &str,
) -> Option<(MdKind, &'c md_model::MdObject)> {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    let (prefix, name) = local.split_once('.')?;
    let kind = match prefix {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
        "ExchangePlanRef" => MdKind::ExchangePlan,
        "BusinessProcessRef" => MdKind::BusinessProcess,
        "TaskRef" => MdKind::Task,
        "BusinessProcessRoutePointRef" => MdKind::BusinessProcess,
        _ => return None,
    };
    let obj = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name))?;
    Some((kind, obj))
}

fn enum_ref_object<'c>(cfg: &'c Configuration, ty: &str) -> Option<&'c md_model::MdObject> {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    let name = local.strip_prefix("EnumRef.")?;
    cfg.objects.iter().find(|o| {
        o.kind == MdKind::Enum && bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name)
    })
}

fn ref_input_width(form: &Form, n: Node, compat: u32) -> u32 {
    let fallback = if compat < 80307 { 20 } else { 15 };
    let ty = lf(n, "tdp")
        .and_then(|t| t.children().find(|c| c.tag_name().name() == "Type"))
        .and_then(|t| t.text())
        .unwrap_or_default();
    let len = applied_ref_object(form.cfg, ty)
        .filter(|(kind, _)| {
            matches!(
                kind,
                MdKind::Catalog | MdKind::ChartOfAccounts | MdKind::ChartOfCalculationTypes
            )
        })
        .filter(|_| {
            !ty.split_once(':')
                .map_or(ty, |(_, r)| r)
                .starts_with("BusinessProcessRoutePointRef.")
        })
        .and_then(|(_, obj)| {
            if md_text_prop(obj, "DefaultPresentation") == Some("AsCode") {
                md_u32_prop(obj, "CodeLength")
            } else {
                md_u32_prop(obj, "DescriptionLength")
            }
        })
        .unwrap_or(0);
    if len == 0 {
        fallback
    } else {
        len.min(fallback)
    }
}

fn is_set_like_type(ty: &str) -> bool {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    matches!(
        local,
        "AnyRef"
            | "CatalogRef"
            | "DocumentRef"
            | "EnumRef"
            | "ChartOfAccountsRef"
            | "ChartOfCharacteristicTypesRef"
            | "ExchangePlanRef"
            | "BusinessProcessRef"
            | "TaskRef"
            | "BusinessProcessRoutePointRef"
    )
}

fn is_system_enum_type(ty: &str) -> bool {
    ty.ends_with(":AccumulationRecordType")
        || ty.ends_with(":AccountType")
        || ty.ends_with(":AccountingRecordType")
        || ((ty.starts_with("dcscor:") || ty.starts_with("dcsset:"))
            && ty.contains(":DataComposition"))
        || ty.ends_with(":ComparisonType")
}

fn is_clearable_type(ty: &str) -> bool {
    matches!(
        ty,
        "v8:ValueListType"
            | "dcsset:DataCompositionSettings"
            | "dcsset:DataCompositionUserSettings"
            | "dcsset:DataCompositionFilter"
            | "dcsset:DataCompositionOrder"
            | "dcsset:DataCompositionSelection"
            | "dcsset:DataCompositionConditionalAppearance"
            | "dcsset:DataCompositionDataParameters"
    )
}

fn composite_create_button(cfg: &Configuration, field: Node) -> &'static str {
    let mut can = lf(field, "tdp")
        .into_iter()
        .flat_map(|t| t.children())
        .filter(|t| matches!(t.tag_name().name(), "Type" | "TypeSet"))
        .filter_map(|t| t.text())
        .filter(|t| *t != "v8:Null")
        .map(|ty| {
            if ty.starts_with("xs:") || ty == "cfg:EnumRef" || ty.starts_with("cfg:EnumRef.") {
                return false;
            }
            let said =
                applied_ref_object(cfg, ty).and_then(|(_, obj)| md_text_prop(obj, "CreateOnInput"));
            match said {
                Some(v) => v == "Use",
                None => !ty.starts_with("cfg:ChartOfCharacteristicTypesRef."),
            }
        });
    let Some(first) = can.next() else {
        return " enableCreateButton=\"true\"";
    };
    match (first, can.all(|c| c == first)) {
        (true, true) => " enableCreateButton=\"true\"",
        (false, true) => " enableCreateButton=\"false\"",
        (_, false) => "",
    }
}

fn supports_create_on_input(cfg: &Configuration, ty: &str) -> Option<bool> {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    if local.starts_with("BusinessProcessRoutePointRef.") {
        return None;
    }
    let (_, obj) = applied_ref_object(cfg, ty)?;
    Some(md_text_prop(obj, "CreateOnInput") == Some("Use"))
}

fn table_column_number_width(d: u32, f: u32, nonneg: bool, fallback_w: u32) -> u32 {
    if d == 0 {
        return fallback_w;
    }
    let int_digits = d.saturating_sub(f);
    let sep =
        (int_digits / 3).saturating_sub(u32::from(int_digits > 0 && int_digits.is_multiple_of(3)));
    let chars = d + u32::from(f != 0) + u32::from(f != 0 && f == d) + u32::from(!nonneg) + sep;
    let factor = if chars < 6 { 5.5_f64 } else { 5.4_f64 };
    let w = (f64::from(chars) * factor * 0.125).ceil() as u32;
    if w == 0 { fallback_w } else { w }
}

fn applied_ref_qc_mode(kind: MdKind, ty: &str, obj: &md_model::MdObject) -> u8 {
    let local = ty.split_once(':').map_or(ty, |(_, r)| r);
    if local.starts_with("BusinessProcessRoutePointRef.") {
        return 3;
    }
    match kind {
        MdKind::Document => 2,
        MdKind::BusinessProcess | MdKind::Task => 0,
        MdKind::ExchangePlan => 1,
        MdKind::Catalog
        | MdKind::ChartOfAccounts
        | MdKind::ChartOfCharacteristicTypes
        | MdKind::ChartOfCalculationTypes => match md_text_prop(obj, "ChoiceMode") {
            Some("FromForm") => 2,
            Some("QuickChoice") => 3,
            _ => u8::from(md_text_prop(obj, "QuickChoice") == Some("true")),
        },
        _ => 0,
    }
}

fn resolve_table_column_create_button(
    cfg: &Configuration,
    types: &[String],
    set_like: bool,
    create_btn_prop: Tri,
    attr: Option<&md_model::Child>,
) -> Tri {
    if create_btn_prop == Tri::False {
        return Tri::False;
    }
    let total = types.len();
    let can_create: Option<Vec<bool>> = if !set_like && total <= 20 {
        let v: Vec<bool> = types
            .iter()
            .filter_map(|t| supports_create_on_input(cfg, t))
            .collect();
        if v.is_empty() {
            return Tri::False;
        }
        if create_btn_prop == Tri::True && v.len() == total {
            return Tri::True;
        }
        Some(v)
    } else {
        if create_btn_prop == Tri::True {
            return Tri::Auto;
        }
        None
    };

    let edit_coi = attr.and_then(|a| match a.prop("CreateOnInput") {
        Some(Value::Text(t)) => Some(t.as_str()),
        _ => None,
    });
    match edit_coi {
        Some("DontUse") => return Tri::False,
        Some("Use") => {
            return if can_create.as_ref().is_some_and(|v| v.len() == total) {
                Tri::True
            } else {
                Tri::Auto
            };
        }
        _ => {}
    }

    let Some(v) = can_create else {
        return Tri::Auto;
    };
    if v.len() != total {
        return Tri::Auto;
    }
    let n_use = v.iter().filter(|&&u| u).count();
    if n_use == 0 {
        Tri::False
    } else if n_use == total {
        Tri::True
    } else {
        Tri::Auto
    }
}

fn input_table_column_attrs(
    o: &Out,
    c: Node,
    form: &Form,
    opts: InputTableColumnOpts<'_>,
) -> String {
    let name = c.attribute("name").unwrap_or_default();
    let input = lf(c, "inputData");
    let attr = data_attribute(form, o.desc, c);

    let compat = super::session::compat_code(form.cfg);
    let iface = form
        .cfg
        .props
        .iter()
        .find(|p| p.name == "InterfaceCompatibilityMode")
        .and_then(|p| match &p.value {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .unwrap_or("");
    let is_85 = matches!(iface, "Version8_5EnableTaxi" | "Version8_5");
    let is_82 = matches!(iface, "Version8_2" | "Version8_2EnableTaxi");
    let taxi_or_85 = !is_82;
    let gt_833 = compat > 80303;
    let fallback_w: u32 = if compat < 80307 { 20 } else { 15 };

    let tdp = lf(c, "tdp");
    let tdp_child = |tag: &str| -> Option<&str> {
        tdp.and_then(|t| {
            t.descendants()
                .find(|n| n.tag_name().name() == tag)
                .and_then(|n| n.text())
        })
    };
    let types: Vec<String> = tdp
        .into_iter()
        .flat_map(|t| t.children())
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| {
            let t = n.text()?;
            Some(match t.split_once(':') {
                Some((p, local))
                    if p != "v8ui"
                        && n.lookup_namespace_uri(Some(p))
                            == Some("http://v8.1c.ru/8.1/data/ui") =>
                {
                    format!("v8ui:{local}")
                }
                _ => t.to_string(),
            })
        })
        .collect();
    let has_typeset = tdp.is_some_and(|t| t.children().any(|n| n.tag_name().name() == "TypeSet"));
    let set_like = has_typeset || types.iter().any(|t| is_set_like_type(t));
    let is_single = types.len() == 1 && !set_like;
    let composite = set_like || types.len() >= 2;

    let str_len: u32 = tdp_child("Length")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let num_digits: u32 = tdp_child("Digits")
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let num_frac: u32 = tdp_child("FractionDigits")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let num_nonneg = number_nonnegative(c);
    let date_dq: u8 = match tdp_child("DateFractions") {
        Some("Date") => 1,
        Some("Time") => 2,
        _ => 3,
    };
    let default_date_fmt = match date_dq {
        1 => "DLF=D",
        2 => "DLF=T",
        _ => "DLF=DT",
    };

    let mut mode: u8 = 0;
    let mut info_clear = false;
    let mut info_open = false;
    let mut qc_mode: u8 = 0;
    let mut ibs_background = false;
    let mut dhfw: u32 = 0;
    let mut w0: u32 = fallback_w;

    if is_single {
        let t = types[0].as_str();
        if t == "xs:string" {
            w0 = if str_len == 0 {
                fallback_w
            } else {
                str_len.min(50)
            };
            qc_mode = 3;
            dhfw = if str_len == 0 { 0 } else { str_len.min(20) };
        } else if t == "xs:decimal" {
            w0 = table_column_number_width(num_digits, num_frac, num_nonneg, fallback_w);
            mode = if num_frac == 0 { 0 } else { 2 };
            qc_mode = 3;
            if num_digits > 0 {
                dhfw = (num_digits + if num_frac != 0 { 1 + num_frac } else { 0 }).min(10);
            }
        } else if t == "xs:dateTime" {
            let mut w: u32 = match date_dq {
                3 => 13,
                2 => 6,
                _ => 7,
            };
            if compat >= 80307 {
                w += 2;
            }
            if is_85 {
                w += 3;
            }
            w0 = w;
            mode = if date_dq == 2 && !is_85 { 0 } else { 2 };
            qc_mode = 3;
        } else if t == "xs:boolean" {
            w0 = 10;
            mode = 1;
            qc_mode = 3;
        } else if t == "v8ui:Picture" {
            w0 = 2;
            qc_mode = 3;
        } else if t == "v8:StandardBeginningDate" {
            w0 = 20;
            mode = 3;
            qc_mode = 3;
        } else if matches!(
            t,
            "v8:TypeDescription" | "v8ui:Color" | "v8ui:Font" | "v8ui:Line" | "v8:StandardPeriod"
        ) {
            mode = 2;
            qc_mode = 3;
        } else if is_clearable_type(t) {
            mode = 2;
            info_clear = true;
            qc_mode = 2;
        } else if let Some(obj) = enum_ref_object(form.cfg, t) {
            mode = 4;
            info_open = false;
            qc_mode = match md_text_prop(obj, "ChoiceMode") {
                Some("FromForm") => 2,
                Some("QuickChoice") => 3,
                _ => u8::from(md_text_prop(obj, "QuickChoice") != Some("false")),
            };
        } else if let Some((kind, obj)) = applied_ref_object(form.cfg, t) {
            mode = 4;
            info_open = true;
            if matches!(
                kind,
                MdKind::Catalog | MdKind::ChartOfAccounts | MdKind::ChartOfCalculationTypes
            ) {
                let len = if md_text_prop(obj, "DefaultPresentation") == Some("AsCode") {
                    md_u32_prop(obj, "CodeLength")
                } else {
                    md_u32_prop(obj, "DescriptionLength")
                }
                .unwrap_or(0);
                w0 = if len == 0 {
                    fallback_w
                } else {
                    len.min(fallback_w)
                };
            }
            qc_mode = applied_ref_qc_mode(kind, t, obj);
            ibs_background =
                md_text_prop(obj, "ChoiceDataGetModeOnInputByString") == Some("Background");
        } else if is_system_enum_type(t) {
            if compat >= 80303 {
                mode = 1;
            }
            qc_mode = 3;
        }
    }

    let auto_hor_stretch = if types.is_empty() || set_like {
        true
    } else {
        types.iter().any(|t| match t.as_str() {
            "xs:dateTime" | "xs:boolean" => false,
            "xs:decimal" => num_digits == 0,
            "xs:string" => str_len == 0 || str_len > 10,
            _ => true,
        })
    };

    let list_choice_mode = input.is_some_and(|d| {
        matches!(
            d.attribute("listChoice")
                .or_else(|| d.attribute("listChoiceMode")),
            Some("true")
        )
    });
    let choose_type = input.and_then(|d| d.attribute("chooseType")) != Some("false");
    let multiple_values = input.is_some_and(|d| d.attribute("multipleValues") == Some("true"));
    let list_only = !composite && multiple_values && types.iter().any(|t| t == "v8:ValueListType");

    let quick_choice_prop = match tri_attr(input, "quickChoice") {
        Tri::Auto => match attr.and_then(|a| match a.prop("QuickChoice") {
            Some(Value::Text(t)) => Some(t.as_str()),
            Some(Value::Bool(true)) => Some("Use"),
            Some(Value::Bool(false)) => Some("DontUse"),
            _ => None,
        }) {
            Some("Use") => Tri::True,
            Some("DontUse") => Tri::False,
            _ => Tri::Auto,
        },
        other => other,
    };

    let auto_mark = match tri_attr(input, "autoMark") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => attr.is_some_and(checks_filling),
    };
    let auto_choice = match tri_attr(input, "autoChoice") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => auto_mark,
    };
    let mark_negatives = match tri_attr(input, "markNegatives") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => {
            attr.is_some_and(|a| matches!(a.prop("MarkNegatives"), Some(Value::Bool(true))))
        }
    };

    let is_value_list = is_single && types[0] == "v8:ValueListType";
    let final_qc_for_buttons = is_single;
    let final_quick_choice = is_single && !is_value_list;
    let final_ibs_mode = is_single;

    let quick_for_buttons = match quick_choice_prop {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => final_qc_for_buttons,
    };
    let editable = opts.editable;

    let choice_btn = match tri_attr(input, "choiceBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => {
            if composite && choose_type {
                true
            } else if !editable {
                false
            } else if taxi_or_85 && gt_833 {
                if list_choice_mode {
                    false
                } else if matches!(mode, 2 | 3) {
                    true
                } else if mode == 4 {
                    !quick_for_buttons
                } else {
                    false
                }
            } else {
                list_choice_mode || mode != 0
            }
        }
    };

    let explicit_rep: u8 = match input.and_then(|d| d.attribute("choiceBtnRep")) {
        Some("ShowInDropList") => 1,
        Some("ShowInDropListAndInInputField") => 2,
        Some("ShowInInputField") => 3,
        _ => 0,
    };
    let mut choice_btn_rep: u8 = if !gt_833 {
        3
    } else if !taxi_or_85 {
        if list_choice_mode || quick_for_buttons {
            3
        } else if explicit_rep != 0 {
            explicit_rep
        } else if mode == 4 {
            2
        } else {
            3
        }
    } else if explicit_rep != 0 {
        explicit_rep
    } else if mode == 4 {
        1
    } else {
        3
    };
    if composite && choose_type {
        choice_btn_rep = if choice_btn_rep == 1 { 2 } else { 3 };
    }
    let choice_btn_rep_str = match choice_btn_rep {
        1 => "ShowInDropList",
        2 => "ShowInDropListAndInInputField",
        _ => "ShowInInputField",
    };

    let choice_list_btn = if gt_833 {
        false
    } else {
        match tri_attr(input, "choiceListBtn") {
            Tri::True => true,
            Tri::False => false,
            Tri::Auto => editable && mode == 3,
        }
    };

    let drop_list_btn = if !gt_833 {
        false
    } else {
        match tri_attr(input, "dropListBtn") {
            Tri::True => true,
            Tri::False => false,
            Tri::Auto => {
                if !editable {
                    false
                } else if mode == 3 {
                    true
                } else if taxi_or_85 {
                    list_choice_mode || matches!(mode, 1 | 3 | 4)
                } else {
                    false
                }
            }
        }
    };

    let clear_btn = match tri_attr(input, "clearBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => editable && info_clear && !list_only,
    };

    let spin_btn = match tri_attr(input, "spinBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => false,
    };

    let open_btn = match tri_attr(input, "openBtn") {
        Tri::True => true,
        Tri::False => false,
        Tri::Auto => info_open && !list_only,
    };

    let mut btns: u32 = 0;
    if choice_list_btn {
        btns += 1;
    }
    if drop_list_btn {
        btns += 1;
    }
    if choice_btn && choice_btn_rep != 1 {
        btns += 1;
    }
    if clear_btn {
        btns += 1;
    }
    if spin_btn {
        btns += if is_85 { 2 } else { 1 };
    }
    if open_btn {
        btns += 1;
    }
    if is_85 {
        if c.attribute("warningOnEditRepres") == Some("Show")
            || desc_prop(o.desc, name, "WarningOnEditRepresentation").as_deref() == Some("Show")
        {
            btns += 1;
        }
        if lf(c, "predefined")
            .and_then(|p| lf(p, "contextMenuRef"))
            .and_then(|r| r.attribute("name"))
            .is_some_and(|cm| {
                o.desc.and_then(|d| d.by_name.get(cm)).is_some_and(|nodes| {
                    nodes.iter().any(|n| {
                        n.children().any(|ch| {
                            ch.tag_name().name() == "ChildItems"
                                && ch.children().any(|item| item.is_element())
                        })
                    })
                })
            })
        {
            btns += 1;
        }
    }
    if compat < 80307 {
        let min_btns = if composite
            || (!types.iter().any(|t| t == "xs:decimal") && !types.iter().any(|t| t == "xs:string"))
        {
            2
        } else {
            1
        };
        btns = btns.max(min_btns);
    }

    let own_width = input
        .and_then(|d| d.attribute("width"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&w| w > 0);
    let auto_max_width = input.and_then(|d| d.attribute("autoMaxWidth")) != Some("false")
        && desc_prop(o.desc, name, "AutoMaxWidth").as_deref() != Some("false");
    let max_width = input
        .and_then(|d| d.attribute("maxWidth"))
        .and_then(|s| s.parse::<u32>().ok())
        .or_else(|| desc_prop(o.desc, name, "MaxWidth").and_then(|s| s.parse::<u32>().ok()))
        .unwrap_or(0);

    let (width, use_std_font, final_btns) = match own_width {
        Some(ow) => (ow, true, if compat >= 80307 { btns } else { 0 }),
        None => {
            if !auto_max_width && max_width > 0 && max_width < w0 {
                (max_width, false, 0)
            } else if auto_max_width && w0 > 40 {
                (40, false, 0)
            } else {
                (w0, false, btns)
            }
        }
    };

    let height: u32 = input
        .and_then(|d| d.attribute("rowsCount"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&h| h > 0)
        .unwrap_or_else(|| {
            if c.attribute("autoCellHeight") == Some("true")
                || attr.is_some_and(|a| matches!(a.prop("MultiLine"), Some(Value::Bool(true))))
            {
                3
            } else if input.is_some_and(|d| d.attribute("multiLine") == Some("true")) {
                if is_85 { 3 } else { 2 }
            } else {
                1
            }
        });

    let stretch = match desc_prop(o.desc, name, "HorizontalStretch")
        .or_else(|| {
            input
                .and_then(|d| d.attribute("horStretch"))
                .map(str::to_string)
        })
        .as_deref()
    {
        Some("true") => true,
        Some("false") => false,
        _ => is_85 || auto_hor_stretch || (compat >= 80310 && list_choice_mode),
    };

    let has_date = types.iter().any(|t| t == "xs:dateTime");
    let format = c
        .attribute("format")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            attr.and_then(|a| ru(a.prop("Format")))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or_else(|| has_date.then(|| default_date_fmt.to_string()));
    let input_format = input
        .and_then(|d| d.attribute("editFormat"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            attr.and_then(|a| ru(a.prop("EditFormat")))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or_else(|| has_date.then(|| default_date_fmt.to_string()));

    let mask = input
        .and_then(|d| d.attribute("mask"))
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .or_else(|| {
            attr.and_then(|a| match a.prop("Mask") {
                Some(Value::Text(t)) if !t.is_empty() => Some(t.clone()),
                _ => None,
            })
        });

    let enable_create = resolve_table_column_create_button(
        form.cfg,
        &types,
        set_like,
        tri_attr(input, "createBtn"),
        attr,
    );

    let mut resolved_qc = quick_choice_prop;
    if final_quick_choice {
        match qc_mode {
            0 if resolved_qc == Tri::Auto => resolved_qc = Tri::False,
            1 if resolved_qc == Tri::Auto => resolved_qc = Tri::True,
            2 => resolved_qc = Tri::False,
            3 => resolved_qc = Tri::True,
            _ => {}
        }
    }

    let search_on_input = if types.is_empty() || set_like {
        Some("Check")
    } else {
        None
    };

    let choice_val: Option<&str> = if mode == 4 || composite {
        if let Some(a) = attr {
            match a.prop("ChoiceFoldersAndItems") {
                Some(Value::Text(t)) if t == "Folders" => Some("Folders"),
                Some(Value::Text(t)) if t == "FoldersAndItems" => None,
                _ => Some("Items"),
            }
        } else if lf(c, "propName")
            .and_then(|p| p.text())
            .is_some_and(|p| p.contains('.'))
            && data_object(form, o.desc, c).is_some()
        {
            Some("Items")
        } else if compat < 80314 {
            None
        } else {
            Some("Items")
        }
    } else if compat >= 80314 && types == ["xs:boolean"] {
        Some("Items")
    } else {
        None
    };

    let mut out = String::new();
    if opts.emit_footer_and_header
        && let Some(fh) = c.attribute("footerHAlign")
    {
        out.push_str(&format!(" footerHAlign=\"{}\"", esc(fh)));
    }
    if let Some(f) = &format {
        out.push_str(&format!(" format=\"{}\"", esc(f)));
    }
    if let Some(f) = &input_format {
        out.push_str(&format!(" inputFormat=\"{}\"", esc(f)));
    }
    if opts.emit_wrap_and_mark {
        if input.is_some_and(|d| d.attribute("wrap") == Some("false")) {
            out.push_str(" wrap=\"false\"");
        }
        if mark_negatives {
            out.push_str(" markNegatives=\"true\"");
        }
    }
    if opts.emit_wrap_and_mark && input.is_some_and(|d| d.attribute("textEdit") == Some("false")) {
        out.push_str(" textEdit=\"false\"");
    }
    if drop_list_btn {
        out.push_str(" dropListBtn=\"true\"");
    }
    if choice_btn {
        out.push_str(" choiceBtn=\"true\"");
    }
    if choice_list_btn {
        out.push_str(" choiceListBtn=\"true\"");
    }
    out.push_str(&format!(
        " choiceBtnRepresentation=\"{choice_btn_rep_str}\""
    ));
    if clear_btn {
        out.push_str(" clearBtn=\"true\"");
    }
    if spin_btn {
        out.push_str(" spinBtn=\"true\"");
    }
    if open_btn {
        out.push_str(" openBtn=\"true\"");
    }
    if auto_choice {
        out.push_str(" autoChoice=\"true\"");
    }
    if auto_mark {
        out.push_str(" autoMark=\"true\"");
    }
    if let Some(m) = &mask {
        out.push_str(&format!(" mask=\"{}\"", esc(m)));
    }
    match enable_create {
        Tri::True => out.push_str(" enableCreateButton=\"true\""),
        Tri::Auto => out.push_str(" enableCreateButton=\"auto\""),
        Tri::False => {}
    }
    match resolved_qc {
        Tri::True => out.push_str(" quickChoice=\"true\""),
        Tri::Auto => out.push_str(" quickChoice=\"auto\""),
        Tri::False => {}
    }
    if !final_quick_choice {
        out.push_str(" finalQuickChoice=\"false\"");
    }
    if ibs_background {
        out.push_str(" inputByStringChoiceDataGetMode=\"Background\"");
    }
    if !final_ibs_mode {
        out.push_str(" finalInputByStringChoiceDataGetMode=\"false\"");
    }
    if let Some(s) = search_on_input {
        out.push_str(&format!(" searchOnInput=\"{s}\""));
    }
    if let Some(ch) = choice_val {
        out.push_str(&format!(" choice=\"{ch}\""));
    }
    if list_choice_mode {
        out.push_str(" listChoiceMode=\"true\"");
    }
    if opts.emit_footer_and_header && c.attribute("showInHeader") == Some("false") {
        out.push_str(" showInHeader=\"false\"");
    }
    if stretch {
        out.push_str(" stretch=\"Hor\"");
    }
    out.push_str(&format!(" width=\"{width}\""));
    if use_std_font {
        out.push_str(" useStdFontForWidthCalculate=\"true\"");
    }
    if final_btns > 0 {
        out.push_str(&format!(" buttonsCount=\"{final_btns}\""));
    }
    out.push_str(&format!(" height=\"{height}\""));
    if let Some(fix) = c.attribute("fixedInTable") {
        out.push_str(&format!(" fixedInTable=\"{}\"", esc(fix)));
    }
    out.push_str(opts.importance);
    if dhfw > 0 {
        out.push_str(&format!(" defaultHeaderFooterWidth=\"{dhfw}\""));
    }
    if opts.emit_auto_width_in_table {
        let aw = match c.attribute("autoWidthInTable") {
            Some(v) if v != "Auto" => v,
            _ if is_85 => "ByDataAndTitle",
            _ => "None",
        };
        out.push_str(&format!(" autoWidthInTable=\"{}\"", esc(aw)));
    }
    out
}

fn field_is_single_picture_or_storage(c: Node) -> bool {
    let Some(tdp) = lf(c, "tdp") else {
        return false;
    };
    let mut types = tdp.children().filter(|n| n.is_element());
    let Some(first) = types.next() else {
        return false;
    };
    if types.any(|n| matches!(n.tag_name().name(), "Type" | "TypeSet")) {
        return false;
    }
    first.tag_name().name() == "Type"
        && matches!(first.text(), Some("v8ui:Picture" | "v8:ValueStorage"))
}

fn field_is_picture_allowed_tdp(c: Node) -> bool {
    let Some(tdp) = lf(c, "tdp") else {
        return false;
    };
    let mut ty: Option<&str> = None;
    for ch in tdp.children().filter(|n| n.is_element()) {
        match ch.tag_name().name() {
            "Type" => {
                if ty.is_some() {
                    return false;
                }
                ty = ch.text();
            }
            "TypeSet" => return false,
            _ => {}
        }
    }
    matches!(
        ty,
        Some("v8ui:Picture" | "v8:ValueStorage" | "xs:string" | "xs:decimal" | "xs:boolean")
    )
}

fn field_is_non_edit_picture_composite(c: Node) -> bool {
    let Some(tdp) = lf(c, "tdp") else {
        return false;
    };
    let mut count = 0usize;
    for ch in tdp.children().filter(|n| n.is_element()) {
        match ch.tag_name().name() {
            "Type" => {
                count += 1;
                if !matches!(
                    ch.text(),
                    Some("v8ui:Picture" | "v8:ValueStorage" | "v8:UUID")
                ) {
                    return false;
                }
            }
            "TypeSet" => return false,
            _ => {}
        }
    }
    count >= 2
}

fn emit_hlfl_picture(tag: &str, pic: Node) -> Option<String> {
    let mut attrs = String::new();
    let ref_attr = pic.attribute("ref");
    let url_attr = pic.attribute("url");
    let text = pic.text().map(str::trim).filter(|s| !s.is_empty());

    let mut qname_ref: Option<(bool, String)> = None;
    if let Some(r) = ref_attr
        && !r.is_empty()
    {
        if let Some((_, local)) = r.split_once(':') {
            qname_ref = Some((true, local.to_string()));
        } else {
            qname_ref = Some((false, r.to_string()));
        }
    }
    if qname_ref.is_none() && url_attr.is_none_or(str::is_empty) && text.is_none() {
        return None;
    }
    if let Some((true, _)) = &qname_ref {
        attrs.push_str(" xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\"");
    }
    if pic.attribute("t") == Some("false") {
        attrs.push_str(" t=\"false\"");
    } else {
        if let Some(tx) = pic.attribute("tx") {
            attrs.push_str(&format!(" tx=\"{}\"", esc(tx)));
        }
        if let Some(ty) = pic.attribute("ty") {
            attrs.push_str(&format!(" ty=\"{}\"", esc(ty)));
        }
    }
    if let Some(gx) = pic.attribute("gx") {
        attrs.push_str(&format!(" gx=\"{}\"", esc(gx)));
        if let Some(gy) = pic.attribute("gy")
            && gy != "0"
        {
            attrs.push_str(&format!(" gy=\"{}\"", esc(gy)));
        }
    }
    if let Some((is_qname, r)) = qname_ref {
        if is_qname {
            attrs.push_str(&format!(" ref=\"d5p1:{}\"", esc(&r)));
        } else {
            attrs.push_str(&format!(" ref=\"{}\"", esc(&r)));
        }
        return Some(format!("<{tag}{attrs}/>"));
    }
    if let Some(u) = url_attr
        && !u.is_empty()
    {
        attrs.push_str(&format!(" url=\"{}\"", esc(u)));
        return Some(format!("<{tag}{attrs}/>"));
    }
    text.map(|b64| format!("<{tag}{attrs}>{}</{tag}>", esc(b64)))
}

fn table_column_dhfw(c: Node) -> u32 {
    let Some(tdp) = lf(c, "tdp") else {
        return 0;
    };
    let mut single_ty: Option<&str> = None;
    for ch in tdp.children().filter(|n| n.is_element()) {
        match ch.tag_name().name() {
            "Type" => {
                if single_ty.is_some() {
                    return 0;
                }
                single_ty = ch.text();
            }
            "TypeSet" => return 0,
            _ => {}
        }
    }
    match single_ty {
        Some("xs:decimal") => {
            let nq = tdp
                .children()
                .find(|n| n.tag_name().name() == "NumberQualifiers");
            let d = nq
                .and_then(|q| q.children().find(|n| n.tag_name().name() == "Digits"))
                .and_then(|n| n.text()?.parse::<u32>().ok())
                .unwrap_or(0);
            let f = nq
                .and_then(|q| {
                    q.children()
                        .find(|n| n.tag_name().name() == "FractionDigits")
                })
                .and_then(|n| n.text()?.parse::<u32>().ok())
                .unwrap_or(0);
            let w = d + if f != 0 { f + 1 } else { 0 };
            w.min(10)
        }
        Some("xs:string") => {
            let l = tdp
                .children()
                .find(|n| n.tag_name().name() == "StringQualifiers")
                .and_then(|q| q.children().find(|n| n.tag_name().name() == "Length"))
                .and_then(|n| n.text()?.parse::<u32>().ok())
                .unwrap_or(0);
            if l == 0 { 0 } else { l.min(20) }
        }
        _ => 0,
    }
}

fn footer_text(c: Node) -> String {
    let footer = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("showFooter") == Some("true"));
    match c.attribute("footerText") {
        Some(text)
            if footer && !text.is_empty() && c.attribute("showInFooter") != Some("false") =>
        {
            format!("<hlfl:footerText>{}</hlfl:footerText>", esc(text))
        }
        _ => String::new(),
    }
}

fn picture_table_column(
    o: &mut Out,
    c: Node,
    table: &str,
    form: &Form,
    dp_read_only: bool,
    parent_read_only: bool,
) -> Result<(), String> {
    let name = c.attribute("name").unwrap_or_default();
    let compat = super::session::compat_code(form.cfg);
    let iface_taxi_or_85 = !is_v82_iface(form.cfg);

    let mut out = String::from(" mode=\"Image\"");
    let show_in_header = c.attribute("showInHeader") != Some("false");
    let show_in_footer = c.attribute("showInFooter") != Some("false");
    if !show_in_header {
        out.push_str(" showInHeader=\"false\"");
    }
    if !show_in_footer {
        out.push_str(" showInFooter=\"false\"");
    }
    if let Some(v) = c.attribute("hAlign")
        && v != "Auto"
    {
        out.push_str(&format!(" columnHAlign=\"{}\"", esc(v)));
    }
    if let Some(v) = c.attribute("headerHAlign")
        && v != "Left"
    {
        out.push_str(&format!(" headerHAlign=\"{}\"", esc(v)));
    }
    if let Some(v) = c
        .attribute("footerHAlign")
        .map(str::to_string)
        .or_else(|| desc_prop(o.desc, name, "FooterHorizontalAlign"))
        && v != "Auto"
    {
        out.push_str(&format!(" footerHAlign=\"{}\"", esc(&v)));
    }
    if c.attribute("autoEditMode") == Some("true") {
        out.push_str(" editMode=\"Auto\"");
    } else if let Some(m) = c.attribute("columnEditMode")
        && m != "Enter"
    {
        out.push_str(&format!(" editMode=\"{}\"", esc(m)));
    }
    if c.attribute("autoCellHeight") == Some("true") {
        out.push_str(" autoCellHeight=\"true\"");
    }
    let cell_hyper = c.attribute("cellHyper") == Some("true");
    if cell_hyper {
        out.push_str(" hyper=\"true\"");
    }
    let img = lf(c, "imageData");
    let mut width = img
        .and_then(|d| d.attribute("width"))
        .and_then(|w| w.parse::<u32>().ok())
        .unwrap_or(0);
    let mut height = img
        .and_then(|d| d.attribute("height"))
        .and_then(|h| h.parse::<u32>().ok())
        .unwrap_or(0);
    if compat < 80307 {
        if width == 0 {
            width = if iface_taxi_or_85 { 5 } else { 2 };
        }
        if height == 0 {
            height = 1;
        }
    }
    if width > 0 {
        out.push_str(&format!(" width=\"{width}\""));
    }
    if height > 0 {
        out.push_str(&format!(" height=\"{height}\""));
    }
    if let Some(fix) = c.attribute("fixedInTable")
        && fix != "None"
    {
        out.push_str(&format!(" fixedInTable=\"{}\"", esc(fix)));
    }
    let importance = match c
        .attribute("displayImportance")
        .map(str::to_string)
        .or_else(|| desc_attr(o.desc, name, "DisplayImportance"))
    {
        Some(v) if v != "Usual" => format!(" displayImportance=\"{}\"", esc(&v)),
        Some(_) => String::new(),
        None => " displayImportance=\"Auto\"".to_string(),
    };
    out.push_str(&importance);
    let dhfw = table_column_dhfw(c);
    if dhfw > 0 {
        out.push_str(&format!(" defaultHeaderFooterWidth=\"{dhfw}\""));
    }
    let aw = match c.attribute("autoWidthInTable") {
        Some(v) if v != "Auto" => v,
        _ if o.v85 => "ByDataAndTitle",
        _ => "None",
    };
    out.push_str(&format!(" autoWidthInTable=\"{}\"", esc(aw)));
    if let Some(v) = c.attribute("cellHyperlinkDisplayVariant")
        && v != "Auto"
    {
        out.push_str(&format!(
            " cellHyperlinkRepresentation=\"Show\" cellHyperlinkDisplayVariant=\"{}\"",
            esc(v)
        ));
    } else if cell_hyper {
        out.push_str(
            " cellHyperlinkRepresentation=\"Show\" cellHyperlinkDisplayVariant=\"Always\"",
        );
    }

    let mut children = String::new();
    if matches!(
        c.attribute("tooltipRepres"),
        None | Some("Auto" | "Balloon")
    ) && let Some(tip) = lf(c, "tooltip")
        .and_then(|t| t.text())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .or_else(|| data_tooltip(form, o.desc, c))
    {
        children.push_str(&format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&tip)));
    }
    let tbl_node = c.ancestors().find(|a| a.has_tag_name((NS_LF, "table")));
    children.push_str(&footer_text(c));
    let title = column_title(form, o.desc, c, name)?;
    let headless = tbl_node.is_some_and(|t| t.attribute("showHeader") == Some("false"));
    let hide_title = !show_in_header || c.attribute("titleLocation") == Some("None") || headless;
    let e_title = if title.is_empty() {
        String::new()
    } else if hide_title {
        children.push_str(&format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)));
        String::new()
    } else {
        format!("<hlfl:title>{}</hlfl:title>", esc(&title))
    };
    if let Some(hp) = lf(c, "headerPic").and_then(|p| emit_hlfl_picture("hlfl:headerPic", p)) {
        children.push_str(&hp);
    }
    if let Some(fp) = lf(c, "footerPic").and_then(|p| emit_hlfl_picture("hlfl:footerPic", p)) {
        children.push_str(&fp);
    }
    if let Some(pv) = img
        .and_then(|d| lf(d, "picValues"))
        .and_then(|p| emit_hlfl_picture("hlfl:picVal", p))
    {
        children.push_str(&pv);
    }

    let mut e_attrs = String::new();
    if c.attribute("enabled") == Some("false") {
        e_attrs.push_str(" enabled=\"false\"");
    }
    let col_ro =
        c.attribute("readOnly") == Some("true") || o.readonly.contains(name) || dp_read_only;
    if col_ro {
        e_attrs.push_str(" readOnly=\"true\"");
    }
    if parent_read_only {
        e_attrs.push_str(" groupReadOnly=\"true\"");
    }
    if c.attribute("skipOnInput") == Some("true") {
        e_attrs.push_str(" skip=\"true\"");
    }
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{out}>{children}<hlfl:e \
formItem=\"{}\"{e_attrs}>{e_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn column(o: &mut Out, c: Node, table: &str, form: &Form) -> Result<(), String> {
    let ft = footer_text(c);
    let name = c.attribute("name").unwrap_or_default();
    if form.hidden.contains(name)
        || c.attribute("userVisible") == Some("false")
        || (!o.user_shown.contains(name) && user_hidden_in(o.desc, name))
    {
        return Ok(());
    }
    if (field_is_non_edit_composite_uuid(c) || field_is_non_edit_picture_composite(c))
        && c.attribute("kind") != Some("Default")
    {
        return Ok(());
    }
    let orig_kind = c.attribute("kind").unwrap_or_default();
    let has_tdp = field_has_tdp(c);
    let col_has_dp = field_has_data_path(o.desc, c);
    let single_uuid = field_is_single_uuid(c);
    let forced_picture = has_tdp && field_is_single_picture_or_storage(c);
    let picture_ok_tdp = has_tdp && field_is_picture_allowed_tdp(c);
    let is_picture_col =
        !single_uuid && (forced_picture || (orig_kind == "PictureField" && picture_ok_tdp));
    if is_picture_col {
        let parent_ro = c.ancestors().any(|a| {
            matches!(a.tag_name().name(), "table" | "group")
                && a.attribute("readOnly") == Some("true")
        });
        return picture_table_column(o, c, table, form, true, parent_ro);
    }
    let effective_kind = if single_uuid || (orig_kind == "PictureField" && !has_tdp && !col_has_dp)
    {
        "LabelField"
    } else if orig_kind == "PictureField" {
        "InputField"
    } else {
        orig_kind
    };
    let input = effective_kind == "InputField";
    if input && !o.storage {
        let editable = c.attribute("readOnly") != Some("true")
            && !c.ancestors().any(|a| {
                matches!(a.tag_name().name(), "table" | "group")
                    && a.attribute("readOnly") == Some("true")
            });
        let title = column_title(form, o.desc, c, name)?;
        let importance = match c
            .attribute("displayImportance")
            .map(str::to_string)
            .or_else(|| desc_attr(o.desc, name, "DisplayImportance"))
        {
            Some(v) if v != "Usual" => format!(" displayImportance=\"{}\"", esc(&v)),
            _ => " displayImportance=\"Auto\"".to_string(),
        };
        let attrs = input_table_column_attrs(
            o,
            c,
            form,
            InputTableColumnOpts {
                editable,
                emit_wrap_and_mark: true,
                emit_footer_and_header: true,
                emit_auto_width_in_table: true,
                importance: &importance,
            },
        );
        let attrs = if o.platform {
            attrs
        } else {
            own_column_attrs(&attrs, c)
        };
        let def = if c.attribute("defItem") == Some("true") {
            " def=\"true\""
        } else {
            ""
        };
        let cm =
            context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
        let tooltip = if matches!(c.attribute("tooltipRepres"), None | Some("Balloon")) {
            lf(c, "tooltip")
                .and_then(|t| t.text())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .or_else(|| data_tooltip(form, o.desc, c))
                .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let headless = c
            .ancestors()
            .find(|a| a.has_tag_name((NS_LF, "table")))
            .is_some_and(|t| t.attribute("showHeader") == Some("false"));
        let (inv, shown_title) = if headless || c.attribute("showInHeader") == Some("false") {
            (
                format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
                String::new(),
            )
        } else {
            (
                String::new(),
                format!("<hlfl:title>{}</hlfl:title>", esc(&title)),
            )
        };
        o.item(
            name,
            Some(table),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{attrs}>{tooltip}{ft}{inv}<hlfl:e \
formItem=\"{}\" readOnly=\"true\"{def}>{shown_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
                esc(name),
                esc(cm)
            ),
        );
        context_menu(o, c);
        return Ok(());
    }
    let input_ref = input && column_catalog(form, c).is_some();
    if input && !input_ref && !matches!(field_type(c), Ok(FieldType::String(_))) {
        return Err(format!("the layout of the column {name} (InputField)"));
    }
    if !single_uuid && !input && effective_kind != "LabelField" && effective_kind != "CheckBoxField"
    {
        return Err(format!(
            "the layout of the column {name} ({effective_kind})"
        ));
    }
    let own_width = if single_uuid && c.attribute("kind") != Some("LabelField") {
        None
    } else {
        lf(c, "textData")
            .or_else(|| lf(c, "inputData"))
            .and_then(|d| d.attribute("width"))
    };
    let primitive_types: Vec<&str> = lf(c, "tdp")
        .into_iter()
        .flat_map(|t| t.children())
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| n.text())
        .collect();
    let primitive = primitive_types.len() > 1
        && primitive_types.iter().all(|t| {
            matches!(
                *t,
                "xs:string" | "xs:decimal" | "xs:dateTime" | "xs:boolean"
            )
        });
    if primitive && own_width.is_none() {
        return Err(format!(
            "the layout of the column {name} of several primitive types without its own width"
        ));
    }
    let t = if primitive {
        FieldType::Any
    } else {
        list_column_type(c)?
    };
    let title = column_title(form, o.desc, c, name)?;
    let stretch = if stretches(&t) && !primitive {
        " stretch=\"Hor\""
    } else {
        ""
    };
    let size = match &t {
        _ if primitive => " width=\"0\" height=\"1\" displayImportance=\"Auto\"".to_string(),
        FieldType::Ref if input_ref => {
            let width = match column_catalog(form, c) {
                Some(o) => match o.prop("DescriptionLength") {
                    Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
                    _ => None,
                },
                None => lf(c, "tdp")
                    .and_then(|t| t.children().find(|x| x.tag_name().name() == "Type"))
                    .and_then(|t| t.text())
                    .filter(|t| is_single_applied_ref(t))
                    .map(|_| ref_input_width(form, c, super::session::compat_code(form.cfg))),
            }
            .ok_or_else(|| format!("the width of the column {name} of a reference"))?;
            format!(
                "{stretch} width=\"{}\" buttonsCount=\"2\" height=\"1\" displayImportance=\"Auto\"",
                width.min(40)
            )
        }
        FieldType::Ref => {
            let width = column_catalog(form, c)
                .and_then(|o| match o.prop("DescriptionLength") {
                    Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
                    _ => None,
                })
                .map_or(15, |l| l.clamp(1, 15));
            format!("{stretch} width=\"{width}\" height=\"1\" displayImportance=\"Auto\"")
        }
        FieldType::String(0) | FieldType::Enum => {
            format!("{stretch} width=\"15\" height=\"1\" displayImportance=\"Auto\"")
        }
        FieldType::Any | FieldType::Uuid | FieldType::CompositeWithUuid => {
            let w = if super::session::compat_code(form.cfg) < 80307 {
                20
            } else {
                15
            };
            format!("{stretch} width=\"{w}\" height=\"1\" displayImportance=\"Auto\"")
        }
        FieldType::NoDataPath => " width=\"4\" height=\"1\" displayImportance=\"Auto\"".to_string(),
        FieldType::String(l) => format!(
            "{stretch} width=\"{}\" height=\"1\" displayImportance=\"Auto\" defaultHeaderFooterWidth=\"{}\"",
            (*l).min(40),
            (*l).min(20)
        ),
        FieldType::Number(d, _) => format!(
            " width=\"{}\" height=\"1\" displayImportance=\"Auto\" defaultHeaderFooterWidth=\"{}\"",
            (*d).min(40) - u32::from(number_nonnegative(c)),
            (*d).min(10)
        ),
        FieldType::Date => {
            " format=\"DLF=D\" width=\"9\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::DateTime | FieldType::PeriodBound => {
            " format=\"DLF=DT\" width=\"15\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::Time => {
            " format=\"DLF=T\" width=\"8\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::Boolean => " height=\"1\" displayImportance=\"Auto\"".to_string(),
        FieldType::ValueList
        | FieldType::TypeDescription
        | FieldType::StandardPeriod
        | FieldType::CompositeRef
        | FieldType::Characteristic
        | FieldType::ExchangePlanRef
        | FieldType::AnyRef
        | FieldType::RefOrString
        | FieldType::ValueListOrPrimitive
        | FieldType::Mixed { .. }
        | FieldType::Picture
        | FieldType::ComposerField => {
            return Err(format!("the layout of the column {name} of the type {t:?}"));
        }
    };
    let size = match own_width {
        Some(w) => replace_width(&size, w),
        None => size,
    };
    let size = match desc_prop(o.desc, name, "HorizontalStretch").as_deref() {
        Some("true") if !size.contains(" stretch=\"Hor\"") => format!(" stretch=\"Hor\"{size}"),
        Some("false") => size.replacen(" stretch=\"Hor\"", "", 1),
        _ => size,
    };
    let size = match c.attribute("fixedInTable") {
        Some(f) => size.replacen(
            " height=\"1\"",
            &format!(" height=\"1\" fixedInTable=\"{}\"", esc(f)),
            1,
        ),
        None => size,
    };
    let mode = if input_ref {
        let wrap = if !o.storage
            && lf(c, "inputData").is_some_and(|d| d.attribute("wrap") == Some("false"))
        {
            " wrap=\"false\""
        } else {
            ""
        };
        let attrs = ref_attrs(form, o.desc, c, false);
        let attrs = attrs
            .split_once(" enableCreateButton=")
            .map_or(attrs.as_str(), |(head, _)| head)
            .to_string();
        format!("{wrap} {attrs}")
    } else if input {
        let wrap = if !o.storage
            && lf(c, "inputData").is_some_and(|d| d.attribute("wrap") == Some("false"))
        {
            " wrap=\"false\""
        } else {
            ""
        };
        let auto = if data_attribute(form, o.desc, c).is_some_and(checks_filling) {
            " autoChoice=\"true\" autoMark=\"true\""
        } else {
            ""
        };
        let mask = lf(c, "inputData")
            .and_then(|d| d.attribute("mask"))
            .filter(|m| !m.is_empty())
            .map(str::to_string)
            .or_else(|| {
                data_attribute(form, o.desc, c).and_then(|a| match a.prop("Mask") {
                    Some(Value::Text(t)) if !t.is_empty() => Some(t.clone()),
                    _ => None,
                })
            })
            .map(|m| format!(" mask=\"{}\"", esc(&m)))
            .unwrap_or_default();
        format!(
            "{wrap} choiceBtnRepresentation=\"ShowInInputField\"{auto}{mask} quickChoice=\"true\""
        )
    } else if t == FieldType::Boolean {
        " mode=\"Check\"".to_string()
    } else if data_attribute(form, o.desc, c)
        .is_some_and(|a| matches!(a.prop("MarkNegatives"), Some(Value::Bool(true))))
    {
        " mode=\"Text\" markNegatives=\"true\"".to_string()
    } else {
        " mode=\"Text\"".to_string()
    };
    let footer = c
        .attribute("footerHAlign")
        .map(|v| format!(" footerHAlign=\"{}\"", esc(v)))
        .unwrap_or_default();
    let mode = if input && o.storage {
        let wrap = if lf(c, "inputData").is_some_and(|d| d.attribute("wrap") == Some("false")) {
            " wrap=\"false\""
        } else {
            ""
        };
        format!("{footer}{wrap}{mode}")
    } else {
        format!("{mode}{footer}")
    };
    let def = if c.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    let tooltip = if matches!(c.attribute("tooltipRepres"), None | Some("Balloon")) {
        lf(c, "tooltip")
            .and_then(|t| t.text())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or_else(|| data_tooltip(form, o.desc, c))
            .map(|t| format!("<hlfl:tooltip>{}</hlfl:tooltip>", esc(&t)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let headless = c
        .ancestors()
        .find(|a| a.has_tag_name((NS_LF, "table")))
        .is_some_and(|t| t.attribute("showHeader") == Some("false"));
    let off_header = c.attribute("showInHeader") == Some("false");
    let (header, inv, shown_title) = if headless {
        (
            "",
            format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
            String::new(),
        )
    } else if off_header || c.attribute("titleLocation") == Some("None") {
        (
            if off_header {
                " showInHeader=\"false\""
            } else {
                ""
            },
            format!("<hlfl:invTitle>{}</hlfl:invTitle>", esc(&title)),
            String::new(),
        )
    } else {
        (
            "",
            String::new(),
            format!("<hlfl:title>{}</hlfl:title>", esc(&title)),
        )
    };
    let size = if o.platform {
        size
    } else {
        own_column_attrs(&size, c)
    };
    let align: String = [("hAlign", "columnHAlign"), ("headerHAlign", "headerHAlign")]
        .iter()
        .filter_map(|(own, laid)| Some((c.attribute(*own)?, laid)))
        .filter(|(v, _)| *v != "Auto")
        .map(|(v, laid)| format!(" {laid}=\"{}\"", esc(v)))
        .collect();
    let aw = if o.v85 { "ByDataAndTitle" } else { "None" };
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\"{mode}{header}{align}{size} autoWidthInTable=\"{aw}\">{tooltip}{ft}{inv}<hlfl:e \
formItem=\"{}\" readOnly=\"true\"{def}>{shown_title}<hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}

fn replace_width(size: &str, w: &str) -> String {
    match size.find(" width=\"") {
        Some(i) => {
            let start = i + " width=\"".len();
            let end = size[start..]
                .find('"')
                .map_or(size.len(), |e| start + e + 1);
            format!(
                "{}{}\" useStdFontForWidthCalculate=\"true\"{}",
                &size[..start],
                w,
                &size[end..]
            )
        }
        None => size.to_string(),
    }
}

fn column_group(o: &mut Out, g: Node, table: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return Ok(());
    }
    column_group_head(o, g, table)?;
    for c in g.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "field" => column(o, c, name, form)?,
            "group" if c.attribute("kind") == Some("ColumnGroup") => {
                column_group(o, c, name, form)?
            }
            _ => {}
        }
    }
    Ok(())
}

fn column_group_head(o: &mut Out, g: Node, parent: &str) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let data = |a: &str| {
        lf(g, "columnsData")
            .and_then(|d| d.attribute(a))
            .map(str::to_string)
    };
    let grouping = data("grouping").or_else(|| desc_prop(o.desc, name, "Group"));
    let mut attrs = match grouping.as_deref() {
        Some("Horizontal") => " grouping=\"Horizontal\"",
        Some("InCell") => " grouping=\"InCell\"",
        None | Some("Vertical") => "",
        Some(other) => {
            return Err(format!(
                "the layout of the column group {name} of the grouping {other}"
            ));
        }
    }
    .to_string();
    let shown = data("showInHeader").as_deref() == Some("true");
    if shown {
        attrs.push_str(" showInHeader=\"true\"");
    }
    if let Some(v) = data("headerHAlign") {
        attrs.push_str(&format!(" headerHAlign=\"{}\"", esc(&v)));
    }
    let text = |tag: &str| {
        lf(g, tag)
            .and_then(|n| n.text())
            .filter(|_| shown)
            .map(|t| format!("<hlfl:{tag}>{}</hlfl:{tag}>", esc(t)))
            .unwrap_or_default()
    };
    o.item(
        name,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumnsGroup\"{attrs}>{}<hlfl:e formItem=\"{}\">{}<hlfl:cats>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            text("tooltip"),
            esc(name),
            text("title")
        ),
    );
    Ok(())
}

fn created_column_group(o: &mut Out, g: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = g.attribute("name").unwrap_or_default();
    let data = lf(g, "columnsData");
    let of = |a: &str| data.and_then(|d| d.attribute(a));
    for a in data.into_iter().flat_map(|d| d.attributes()) {
        if !matches!(
            a.name(),
            "grouping" | "showInHeader" | "showTitle" | "headerHAlign" | "fixedInTable"
        ) {
            return Err(format!(
                "the layout of the group of columns {name} the code added with {}",
                a.name()
            ));
        }
    }
    if let Some(e) = data.and_then(|d| d.children().find(|c| c.is_element())) {
        return Err(format!(
            "the layout of the group of columns {name} the code added with {}",
            e.tag_name().name()
        ));
    }
    let shown = of("showInHeader") == Some("true");
    let mut attrs = String::new();
    if let Some(v) = of("grouping").filter(|v| *v != "Vertical") {
        attrs.push_str(&format!(" grouping=\"{}\"", esc(v)));
    }
    if shown {
        attrs.push_str(" showInHeader=\"true\"");
        if let Some(v) = of("headerHAlign") {
            attrs.push_str(&format!(" headerHAlign=\"{}\"", esc(v)));
        }
    }
    if let Some(v) = of("fixedInTable") {
        attrs.push_str(&format!(" fixedInTable=\"{}\"", esc(v)));
    }
    let text = |tag: &str| {
        lf(g, tag)
            .and_then(|t| t.text())
            .filter(|t| shown && !t.is_empty())
            .map(|t| format!("<hlfl:{tag}>{}</hlfl:{tag}>", esc(t)))
            .unwrap_or_default()
    };
    let tooltip = match g.attribute("tooltipRepres") {
        None | Some("Balloon") => text("tooltip"),
        Some(_) => String::new(),
    };
    let title = if of("showTitle") == Some("false") {
        String::new()
    } else {
        text("title")
    };
    let mut state = String::new();
    if g.attribute("visible") == Some("false") {
        state.push_str(" visible=\"false\"");
    }
    if g.attribute("enabled") == Some("false") {
        state.push_str(" enabled=\"false\"");
    }
    o.item(
        name,
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumnsGroup\"{attrs}>{tooltip}<hlfl:e formItem=\"{}\"{state}>{title}\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
            esc(name)
        ),
    );
    for c in g.children().filter(|c| c.is_element()) {
        match (c.tag_name().name(), c.attribute("kind")) {
            ("columnsData" | "title" | "tooltip" | "titleTxtClr" | "titleFnt", _) => {}
            ("group", Some("ColumnGroup")) => created_column_group(o, c, name, form)?,
            ("field", _) => column(o, c, name, form)?,
            (other, _) => {
                return Err(format!(
                    "the layout of the item {} ({other}) of the group of columns {name} the code added",
                    c.attribute("name").unwrap_or_default()
                ));
            }
        }
    }
    Ok(())
}

fn data_attribute<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Option<&'c md_model::Child> {
    let (o, field) = data_object(form, desc, c)?;
    o.children.iter().find(|a| {
        matches!(
            a.tag,
            ChildTag::Attribute
                | ChildTag::Dimension
                | ChildTag::Resource
                | ChildTag::AccountingFlag
                | ChildTag::AddressingAttribute
        ) && crate::names::same(&a.name, &field)
    })
}

fn resolve_table_field<'c>(
    cfg: &'c Configuration,
    table: &str,
    field: String,
) -> Option<(&'c md_model::MdObject, String)> {
    let (kind, name) = table.split_once('.')?;
    let name = name.split('.').next().unwrap_or(name);
    let o = cfg.objects.iter().find(|o| {
        o.name == name
            && matches!(
                (kind, o.kind),
                ("Catalog" | "Справочник", MdKind::Catalog)
                    | ("Document" | "Документ", MdKind::Document)
                    | ("Report" | "Отчет", MdKind::Report)
                    | ("DataProcessor" | "Обработка", MdKind::DataProcessor)
                    | (
                        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик",
                        MdKind::ChartOfCharacteristicTypes
                    )
                    | ("ChartOfAccounts" | "ПланСчетов", MdKind::ChartOfAccounts)
                    | (
                        "ChartOfCalculationTypes" | "ПланВидовРасчета",
                        MdKind::ChartOfCalculationTypes
                    )
                    | (
                        "InformationRegister" | "РегистрСведений",
                        MdKind::InformationRegister
                    )
                    | (
                        "AccumulationRegister" | "РегистрНакопления",
                        MdKind::AccumulationRegister
                    )
                    | (
                        "AccountingRegister" | "РегистрБухгалтерии",
                        MdKind::AccountingRegister
                    )
                    | (
                        "CalculationRegister" | "РегистрРасчета",
                        MdKind::CalculationRegister
                    )
                    | (
                        "DocumentJournal" | "ЖурналДокументов",
                        MdKind::DocumentJournal
                    )
                    | ("ExchangePlan" | "ПланОбмена", MdKind::ExchangePlan)
                    | ("BusinessProcess" | "БизнесПроцесс", MdKind::BusinessProcess)
                    | ("Task" | "Задача", MdKind::Task)
                    | (
                        "FilterCriterion" | "КритерийОтбора",
                        MdKind::FilterCriterion
                    )
                    | ("Constant" | "Константа", MdKind::Constant)
                    | ("Enum" | "Перечисление", MdKind::Enum)
            )
    })?;
    Some((o, field))
}

fn data_objects<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Vec<(&'c md_model::MdObject, String)> {
    let Some(path) = lf(c, "propName").and_then(|p| p.text()) else {
        return Vec::new();
    };
    let Some((list, field)) = path.split_once('.') else {
        return Vec::new();
    };
    let fallback_xml: Option<std::sync::Arc<str>>;
    let fallback_doc: Option<Document<'_>>;
    let fallback_idx: Option<DescIndex<'_>>;
    let idx = match desc {
        Some(d) => d,
        None => {
            fallback_xml = form_description(form);
            fallback_doc = fallback_xml
                .as_deref()
                .and_then(|d| xml_tree::parse(d.trim_start_matches('\u{feff}')).ok());
            fallback_idx = fallback_doc.as_ref().map(DescIndex::new);
            let Some(i) = fallback_idx.as_ref() else {
                return Vec::new();
            };
            i
        }
    };
    let Some(a) = idx.attr_by_folded.get(&bsl_prim::fold_name(list)).copied() else {
        return Vec::new();
    };
    let Some(attr) = a.attribute("name") else {
        return Vec::new();
    };
    let object_type = a
        .descendants()
        .find(|n| n.tag_name().name() == "Type" && n.children().all(|c| !c.is_element()))
        .and_then(|t| t.text())
        .and_then(|t| t.strip_prefix("cfg:"))
        .and_then(|t| {
            let (k, n) = t.split_once('.')?;
            let base = k
                .strip_suffix("Object")
                .or_else(|| k.strip_suffix("RecordManager"))
                .or_else(|| k.strip_suffix("RecordSet"))
                .or_else(|| k.strip_suffix("Ref"))?;
            Some(format!("{base}.{n}"))
        });
    if let Some(m) = object_type {
        return resolve_table_field(form.cfg, &m, field.to_string())
            .into_iter()
            .collect();
    }
    let la = super::dlist::list_attr(idx.doc.input_text(), attr);
    if la.manual_query {
        let Some(q) = la.query_text.as_deref() else {
            return Vec::new();
        };
        return super::dlist::column_sources(q, field)
            .into_iter()
            .filter_map(|(t, f)| resolve_table_field(form.cfg, &t, f))
            .collect();
    }
    let Some(m) = idx.list_main_table(attr) else {
        return Vec::new();
    };
    resolve_table_field(form.cfg, &m, field.to_string())
        .into_iter()
        .collect()
}

fn data_object<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Option<(&'c md_model::MdObject, String)> {
    data_objects(form, desc, c).into_iter().next()
}

fn formatted_string(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| {
        t.children()
            .any(|c| c.text().is_some_and(|x| x.ends_with(":FormattedString")))
    })
}

fn desc_attribute_title(desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let path = lf(n, "propName")?.text()?;
    if path.contains('.') {
        return None;
    }
    let attr = desc?
        .attr_by_folded
        .get(&bsl_prim::fold_name(path))
        .copied()?;
    Some(
        attr.children()
            .find(|t| t.tag_name().name() == "Title")
            .and_then(ru_of)
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| attr.attribute("name").unwrap_or_default().to_string()),
    )
}

fn desc_column_title(desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let path = lf(n, "propName")?.text()?;
    let (attr, column) = path.split_once('.')?;
    if column.contains('.') {
        return None;
    }
    let col = desc?
        .attr_by_folded
        .get(&bsl_prim::fold_name(attr))
        .copied()?
        .descendants()
        .filter(|c| c.tag_name().name() == "Column")
        .find(|c| {
            c.attribute("name")
                .is_some_and(|x| crate::names::same(x, column))
        })?;
    Some(
        col.children()
            .find(|t| t.tag_name().name() == "Title")
            .and_then(ru_of)
            .unwrap_or_else(|| col.attribute("name").unwrap_or_default().to_string()),
    )
}

fn desc_attribute_type(desc: Option<&DescIndex<'_>>, n: Node) -> Option<String> {
    let path = lf(n, "propName")?.text()?;
    if path.contains('.') {
        return None;
    }
    desc?
        .attr_by_folded
        .get(&bsl_prim::fold_name(path))
        .copied()?
        .descendants()
        .find(|t| t.tag_name().name() == "Type" && t.children().all(|c| !c.is_element()))
        .and_then(|t| t.text())
        .map(str::to_string)
}

fn constant_of<'c>(
    form: &Form<'c>,
    desc: Option<&DescIndex<'_>>,
    c: Node,
) -> Option<&'c md_model::MdObject> {
    let path = lf(c, "propName")?.text()?;
    let (attr, constant) = path.split_once('.')?;
    let fallback_xml: Option<std::sync::Arc<str>>;
    let fallback_doc: Option<Document<'_>>;
    let fallback_idx: Option<DescIndex<'_>>;
    let idx = match desc {
        Some(d) => d,
        None => {
            fallback_xml = form_description(form);
            fallback_doc = fallback_xml
                .as_deref()
                .and_then(|d| xml_tree::parse(d.trim_start_matches('\u{feff}')).ok());
            fallback_idx = fallback_doc.as_ref().map(DescIndex::new);
            fallback_idx.as_ref()?
        }
    };
    let set = idx
        .attr_by_folded
        .get(&bsl_prim::fold_name(attr))
        .copied()?
        .descendants()
        .any(|n| n.tag_name().name() == "Type" && n.text() == Some("cfg:ConstantsSet"));
    if !set {
        return None;
    }
    form.cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Constant && crate::names::same(&o.name, constant))
}

fn standard_attr_en(field: &str) -> Option<&'static str> {
    const MAP: &[(&str, &str)] = &[
        ("Code", "Код"),
        ("Description", "Наименование"),
        ("Owner", "Владелец"),
        ("Parent", "Родитель"),
        ("Ref", "Ссылка"),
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
        ("Account", "Счет"),
        ("AccountDr", "СчетДт"),
        ("AccountCr", "СчетКт"),
        ("PeriodAdjustment", "УточнениеПериода"),
        ("ValueType", "ТипЗначения"),
        ("Order", "Порядок"),
        ("Type", "Вид"),
        ("OffBalance", "Забалансовый"),
        ("Started", "Стартован"),
        ("Completed", "Завершен"),
        ("HeadTask", "ВедущаяЗадача"),
        ("BusinessProcess", "БизнесПроцесс"),
        ("RoutePoint", "ТочкаМаршрута"),
        ("Executed", "Выполнена"),
        ("ThisNode", "ЭтотУзел"),
        ("SentNo", "НомерОтправленного"),
        ("ReceivedNo", "НомерПринятого"),
    ];
    MAP.iter()
        .find(|(en, ru)| crate::names::same(field, en) || crate::names::same(field, ru))
        .map(|(en, _)| *en)
}

fn data_tooltip(form: &Form, desc: Option<&DescIndex<'_>>, c: Node) -> Option<String> {
    for (o, field) in data_objects(form, desc, c) {
        if let Some(a) = o.children.iter().find(|a| {
            matches!(
                a.tag,
                ChildTag::Attribute
                    | ChildTag::Dimension
                    | ChildTag::Resource
                    | ChildTag::AccountingFlag
                    | ChildTag::AddressingAttribute
            ) && crate::names::same(&a.name, &field)
        }) && let Some(tip) = ru(a.prop("ToolTip"))
        {
            return Some(tip.to_string());
        }
        if let Some(en) = standard_attr_en(&field)
            && let Some(Value::StandardAttributes(l)) = o.prop("StandardAttributes")
            && let Some(tip) = l.iter().find(|a| a.name == en).and_then(|a| {
                ru(a.props
                    .iter()
                    .find(|p| p.name == "ToolTip")
                    .map(|p| &p.value))
            })
        {
            return Some(tip.to_string());
        }
        if o.kind == MdKind::DocumentJournal
            && let Some(col) = o
                .children
                .iter()
                .find(|ch| ch.tag == ChildTag::Column && crate::names::same(&ch.name, &field))
            && let Some(Value::RefList(refs)) = col.prop("References")
            && let Some(first) = refs.first()
        {
            let parts: Vec<&str> = first.name.split('.').collect();
            if let ["Document" | "Документ", doc, "Attribute" | "Реквизит", attr] = parts.as_slice()
                && let Some(d) = form
                    .cfg
                    .objects
                    .iter()
                    .find(|d| d.kind == MdKind::Document && d.name == *doc)
                && let Some(a) = d
                    .children
                    .iter()
                    .find(|ch| ch.tag == ChildTag::Attribute && ch.name == *attr)
                && let Some(tip) = ru(a.prop("ToolTip"))
            {
                return Some(tip.to_string());
            }
        }
    }
    None
}

fn current_row_column(desc: Option<&DescIndex<'_>>, c: Node) -> Option<String> {
    let path = lf(c, "propName")?.text()?;
    let (table, column) = path.strip_prefix("ITEMS.")?.split_once(".CURRENTDATA.")?;
    let data = desc?.by_name.iter().find_map(|(n, nodes)| {
        let table_of = |x: &&Node| x.tag_name().name() == "Table";
        (crate::names::same(n, table)).then_some(())?;
        nodes
            .iter()
            .find(table_of)?
            .children()
            .find(|x| x.tag_name().name() == "DataPath")?
            .text()
    })?;
    let ids: String = (lf(c, "prop").into_iter())
        .flat_map(|p| lf_all(p, "id"))
        .filter_map(|i| i.text())
        .map(|i| format!("<lf:id>{}</lf:id>", esc(i)))
        .collect();
    Some(format!(
        "<lf:field xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" kind=\"{}\"><lf:prop>{ids}</lf:prop>\
<lf:propName>{}</lf:propName></lf:field>",
        esc(c.attribute("kind").unwrap_or_default()),
        esc(&format!("{data}.{column}").to_uppercase()),
    ))
}

fn column_title(
    form: &Form,
    desc: Option<&DescIndex<'_>>,
    c: Node,
    name: &str,
) -> Result<String, String> {
    if let Some(t) = lf(c, "title").and_then(|t| t.text()) {
        return Ok(t.to_string());
    }
    if let Some(column) = current_row_column(desc, c) {
        let doc = xml_tree::parse(&column).map_err(|e| format!("the column of {name}: {e}"))?;
        return column_title(form, desc, doc.root_element(), name);
    }
    if let Ok(t) = title_of(form, name) {
        if super::pform::is_platform(form.id)
            && !t.contains(' ')
            && t.chars().any(char::is_uppercase)
        {
            return Ok(super::dlist::title_of(t));
        }
        return Ok(t.to_string());
    }
    if c.attribute("kind") == Some("PictureField")
        && let Some(t) = desc
            .and_then(|d| d.by_name.get(name))
            .and_then(|nodes| {
                nodes
                    .iter()
                    .filter(|n| n.tag_name().name() == "PictureField")
                    .find_map(|n| n.children().find(|ch| ch.tag_name().name() == "Title"))
            })
            .and_then(ru_of)
            .filter(|t| !t.is_empty())
    {
        return Ok(t);
    }
    if let Some(key) = lf(c, "propName")
        .and_then(|p| p.text())
        .and_then(super::elements::filter_column_title_key)
    {
        return platform_text(key)
            .map(str::to_string)
            .ok_or_else(|| format!("the title of the field {name} ({key})"));
    }
    if let Some(p) = lf(c, "propName")
        .and_then(|p| p.text())
        .filter(|p| p.starts_with("КОМПОНОВЩИКНАСТРОЕК.USERSETTINGS["))
    {
        return Ok(if p.ends_with("].USE") {
            "Использование".to_string()
        } else {
            String::new()
        });
    }
    let std_attr_synonym = |o: &md_model::MdObject, en: &str| -> Option<String> {
        match o.prop("StandardAttributes") {
            Some(Value::StandardAttributes(l)) => l
                .iter()
                .find(|a| a.name == en)
                .and_then(|a| {
                    ru(a.props
                        .iter()
                        .find(|p| p.name == "Synonym")
                        .map(|p| &p.value))
                })
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string),
            _ => None,
        }
    };
    if let Some((o, field)) = data_object(form, desc, c)
        && !field.contains('.')
    {
        let standard = match (o.kind, field.as_str()) {
            (MdKind::Task, "EXECUTED" | "ВЫПОЛНЕНА") => Some(("Executed", "Выполнена")),
            (MdKind::Task, "BUSINESSPROCESS" | "БИЗНЕСПРОЦЕСС") => {
                Some(("BusinessProcess", "Бизнес-процесс"))
            }
            (MdKind::Task, "ROUTEPOINT" | "ТОЧКАМАРШРУТА") => {
                Some(("RoutePoint", "Точка маршрута"))
            }
            (MdKind::BusinessProcess, "STARTED" | "СТАРТОВАН") => {
                Some(("Started", "Стартован"))
            }
            (MdKind::BusinessProcess, "COMPLETED" | "ЗАВЕРШЕН") => {
                Some(("Completed", "Завершен"))
            }
            (MdKind::BusinessProcess, "HEADTASK" | "ВЕДУЩАЯЗАДАЧА") => {
                Some(("HeadTask", "Ведущая задача"))
            }
            (MdKind::ChartOfAccounts, "TYPE" | "ТИП" | "ВИД") => Some(("Type", "Вид")),
            (MdKind::ChartOfAccounts, "OFFBALANCE" | "ЗАБАЛАНСОВЫЙ") => {
                Some(("OffBalance", "Забалансовый"))
            }
            (MdKind::ChartOfAccounts, "ORDER" | "ПОРЯДОК") => Some(("Order", "Порядок")),
            (MdKind::Report, "SETTINGSCOMPOSER" | "КОМПОНОВЩИКНАСТРОЕК") => {
                Some(("SettingsComposer", "Компоновщик настроек"))
            }
            (_, "DATE" | "ДАТА") => Some(("Date", "Дата")),
            (_, "NUMBER" | "НОМЕР") => Some(("Number", "Номер")),
            (_, "CODE" | "КОД") => Some(("Code", "Код")),
            (_, "DESCRIPTION" | "НАИМЕНОВАНИЕ") => {
                Some(("Description", "Наименование"))
            }
            (_, "PARENT" | "РОДИТЕЛЬ") => Some(("Parent", "Родитель")),
            (_, "OWNER" | "ВЛАДЕЛЕЦ") => Some(("Owner", "Владелец")),
            (_, "REF" | "ССЫЛКА") => Some(("Ref", "Ссылка")),
            (_, "DELETIONMARK" | "ПОМЕТКАУДАЛЕНИЯ") => {
                Some(("DeletionMark", "Пометка удаления"))
            }
            (_, "POSTED" | "ПРОВЕДЕН") => Some(("Posted", "Проведен")),
            (_, "PREDEFINED" | "ПРЕДОПРЕДЕЛЕННЫЙ") => {
                Some(("Predefined", "Предопределенный"))
            }
            (_, "PREDEFINEDDATANAME" | "ИМЯПРЕДОПРЕДЕЛЕННЫХДАННЫХ") => {
                Some(("PredefinedDataName", "Имя предопределенных данных"))
            }
            (_, "PERIOD" | "ПЕРИОД") => Some(("Period", "Период")),
            (_, "RECORDER" | "РЕГИСТРАТОР") => Some(("Recorder", "Регистратор")),
            (_, "LINENUMBER" | "НОМЕРСТРОКИ") => Some(("LineNumber", "Номер строки")),
            (_, "ACTIVE" | "АКТИВНОСТЬ") => Some(("Active", "Активность")),
            (_, "RECORDTYPE" | "ВИДДВИЖЕНИЯ") => Some(("RecordType", "Вид движения")),
            (_, "TYPE" | "ТИП") => Some(("Type", "Тип документа")),
            (_, "VALUETYPE" | "ТИПЗНАЧЕНИЯ") => Some(("ValueType", "Тип значения")),
            _ => None,
        };
        if let Some((en, ru_name)) = standard {
            let title = if o.kind == MdKind::DocumentJournal && en == "Type" {
                ru_name.to_string()
            } else {
                std_attr_synonym(o, en).unwrap_or_else(|| ru_name.to_string())
            };
            return Ok(title);
        }
        if o.kind == MdKind::AccountingRegister {
            let synonym = |a: &md_model::Child| {
                a.synonym
                    .0
                    .iter()
                    .find(|(l, t)| l == "ru" && !t.trim().is_empty())
                    .map_or_else(|| a.name.clone(), |(_, t)| t.clone())
            };
            match field.as_str() {
                "ACCOUNT" | "СЧЕТ" => {
                    return Ok(std_attr_synonym(o, "Account").unwrap_or_else(|| "Счет".to_string()));
                }
                "ACCOUNTDR" | "СЧЕТДТ" => {
                    if let Some(s) = std_attr_synonym(o, "AccountDr") {
                        return Ok(s);
                    }
                    let base = std_attr_synonym(o, "Account").unwrap_or_else(|| "Счет".to_string());
                    return Ok(format!("{base} Дт"));
                }
                "ACCOUNTCR" | "СЧЕТКТ" => {
                    if let Some(s) = std_attr_synonym(o, "AccountCr") {
                        return Ok(s);
                    }
                    let base = std_attr_synonym(o, "Account").unwrap_or_else(|| "Счет".to_string());
                    return Ok(format!("{base} Кт"));
                }
                "PERIODADJUSTMENT" | "УТОЧНЕНИЕПЕРИОДА" => {
                    return Ok(std_attr_synonym(o, "PeriodAdjustment")
                        .unwrap_or_else(|| "Уточнение периода".to_string()));
                }
                _ => {}
            }
            let ext_dim = |en_pfx: &str, ru_pfx: &str| -> Option<&str> {
                field
                    .strip_prefix(en_pfx)
                    .or_else(|| field.strip_prefix(ru_pfx))
                    .filter(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
            };
            if let Some(k) = ext_dim("EXTDIMENSIONTYPEDR", "ВИДСУБКОНТОДТ") {
                let title = std_attr_synonym(o, &format!("ExtDimensionTypeDr{k}"))
                    .unwrap_or_else(|| format!("Вид субконто{k} Дт"));
                return Ok(title);
            }
            if let Some(k) = ext_dim("EXTDIMENSIONTYPECR", "ВИДСУБКОНТОКТ") {
                let title = std_attr_synonym(o, &format!("ExtDimensionTypeCr{k}"))
                    .unwrap_or_else(|| format!("Вид субконто{k} Кт"));
                return Ok(title);
            }
            if let Some(k) = ext_dim("EXTDIMENSIONTYPE", "ВИДСУБКОНТО") {
                let title = std_attr_synonym(o, &format!("ExtDimensionType{k}"))
                    .unwrap_or_else(|| format!("Вид субконто{k}"));
                return Ok(title);
            }
            if let Some(k) = ext_dim("EXTDIMENSIONDR", "СУБКОНТОДТ") {
                let title =
                    std_attr_synonym(o, &format!("ExtDimensionDr{k}")).unwrap_or_else(|| {
                        let base = std_attr_synonym(o, &format!("ExtDimension{k}"))
                            .unwrap_or_else(|| format!("Субконто{k}"));
                        format!("{base} Дт")
                    });
                return Ok(title);
            }
            if let Some(k) = ext_dim("EXTDIMENSIONCR", "СУБКОНТОКТ") {
                let title =
                    std_attr_synonym(o, &format!("ExtDimensionCr{k}")).unwrap_or_else(|| {
                        let base = std_attr_synonym(o, &format!("ExtDimension{k}"))
                            .unwrap_or_else(|| format!("Субконто{k}"));
                        format!("{base} Кт")
                    });
                return Ok(title);
            }
            if let Some(k) = ext_dim("EXTDIMENSION", "СУБКОНТО") {
                let title = std_attr_synonym(o, &format!("ExtDimension{k}"))
                    .unwrap_or_else(|| format!("Субконто{k}"));
                return Ok(title);
            }
            if let Some((base, suffix)) = field
                .strip_suffix("ДТ")
                .or_else(|| field.strip_suffix("DR"))
                .map(|b| (b, "Дт"))
                .or_else(|| {
                    field
                        .strip_suffix("КТ")
                        .or_else(|| field.strip_suffix("CR"))
                        .map(|b| (b, "Кт"))
                })
                && let Some(a) = o.children.iter().find(|a| {
                    matches!(a.tag, ChildTag::Dimension | ChildTag::Resource)
                        && crate::names::same(&a.name, base)
                })
            {
                return Ok(format!("{} {suffix}", synonym(a)));
            }
        }
    }
    let through_reference = lf(c, "prop").is_some_and(|p| {
        let ids: Vec<&str> = lf_all(p, "id").filter_map(|i| i.text()).collect();
        ids.len() > 2 && ids.last().is_some_and(|i| i.starts_with('-'))
    });
    if let Some((_, field)) = lf(c, "propName").and_then(|p| p.text()).and_then(|p| {
        if through_reference {
            p.rsplit_once('.')
        } else {
            p.split_once('.')
        }
    }) && !field.contains('.')
        && !(through_reference && field == "LINENUMBER")
    {
        let standard = match field {
            "PERIOD" | "ПЕРИОД" => Some("Период"),
            "RECORDER" | "РЕГИСТРАТОР" => Some("Регистратор"),
            "LINENUMBER" | "НОМЕРСТРОКИ" => Some("Номер строки"),
            "DATE" | "ДАТА" => Some("Дата"),
            "NUMBER" | "НОМЕР" => Some("Номер"),
            "TYPE" | "ТИП" => Some("Тип документа"),
            "VALUETYPE" | "ТИПЗНАЧЕНИЯ" => Some("Тип значения"),
            "REF" | "ССЫЛКА" => Some("Ссылка"),
            "DELETIONMARK" | "ПОМЕТКАУДАЛЕНИЯ" => Some("Пометка удаления"),
            "POSTED" | "ПРОВЕДЕН" => Some("Проведен"),
            "PREDEFINED" | "ПРЕДОПРЕДЕЛЕННЫЙ" => Some("Предопределенный"),
            "PREDEFINEDDATANAME" | "ИМЯПРЕДОПРЕДЕЛЕННЫХДАННЫХ" => {
                Some("Имя предопределенных данных")
            }
            "PARENT" | "РОДИТЕЛЬ" => Some("Родитель"),
            "OWNER" | "ВЛАДЕЛЕЦ" => Some("Владелец"),
            "CODE" | "КОД" => Some("Код"),
            "DESCRIPTION" | "НАИМЕНОВАНИЕ" => Some("Наименование"),
            "ROWSCOUNT" | "КОЛИЧЕСТВОСТРОК" => Some("Количество строк"),
            "VALUE" | "ЗНАЧЕНИЕ" => Some("Значение"),
            "PRESENTATION" | "ПРЕДСТАВЛЕНИЕ" => Some("Представление"),
            "CHECK" | "ПОМЕТКА" => Some("Пометка"),
            "PICTURE" | "КАРТИНКА" => Some("Картинка"),
            "SETTINGSCOMPOSER" | "КОМПОНОВЩИКНАСТРОЕК" => {
                Some("Компоновщик настроек")
            }
            _ => None,
        };
        if let Some(t) = standard {
            return Ok(t.to_string());
        }
    }
    if let Some((_, field)) = lf(c, "propName")
        .and_then(|p| p.text())
        .and_then(|p| p.split_once(".EXTDIMENSIONTYPES."))
        && !field.contains('.')
    {
        let standard = match field {
            "LINENUMBER" => Some("Номер строки"),
            "EXTDIMENSIONTYPE" => Some("Вид субконто"),
            "PREDEFINED" => Some("Предопределенное"),
            "TURNOVERSONLY" => Some("Только обороты"),
            _ => None,
        };
        if let Some(t) = standard {
            return Ok(t.to_string());
        }
        let fold = |s: &str| bsl_prim::fold_name(s);
        let owner = desc.and_then(|d| d.main_attr).and_then(|a| {
            a.descendants()
                .filter_map(|n| n.text())
                .find_map(|t| t.trim().strip_prefix("cfg:ChartOfAccountsObject."))
        });
        if let Some(flag) = form
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::ChartOfAccounts && Some(o.name.as_str()) == owner)
            .and_then(|o| {
                o.children.iter().find(|a| {
                    a.tag == md_model::ChildTag::ExtDimensionAccountingFlag
                        && fold(&a.name) == fold(field)
                })
            })
        {
            return Ok(flag
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.trim().is_empty())
                .map_or_else(|| flag.name.clone(), |(_, t)| t.clone()));
        }
    }
    let prop_name = lf(c, "propName").and_then(|p| p.text()).unwrap_or_default();
    if let Some(rest) = prop_name.split_once(".REGISTERRECORDS.").map(|(_, r)| r)
        && let Some((register, field)) = rest.split_once('.')
    {
        let standard = match field {
            "LINENUMBER" => Some("N"),
            "RECORDTYPE" => Some("Вид движения"),
            "ACTIVE" => Some("Активность"),
            "PERIOD" => Some("Период"),
            "RECORDER" => Some("Регистратор"),
            _ => None,
        };
        if let Some(t) = standard {
            return Ok(t.to_string());
        }
        let fold = |s: &str| bsl_prim::fold_name(s);
        if let Some(a) = form
            .cfg
            .objects
            .iter()
            .filter(|r| {
                matches!(
                    r.kind,
                    MdKind::AccumulationRegister | MdKind::InformationRegister
                )
            })
            .find(|r| fold(&r.name) == fold(register))
            .and_then(|r| r.children.iter().find(|a| fold(&a.name) == fold(field)))
        {
            return Ok(a
                .synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or_else(|| a.name.clone(), |(_, t)| t.clone()));
        }
    }
    let prop = lf(c, "propName").and_then(|p| p.text()).unwrap_or_default();
    if prop.matches('.').count() == 2 && prop.ends_with(".LINENUMBER") {
        return Ok("N".to_string());
    }
    let synonym = |a: &md_model::Child| {
        a.synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.trim().is_empty())
            .map_or_else(|| a.name.clone(), |(_, t)| t.clone())
    };
    if let Some((o, field)) = data_object(form, desc, c)
        && let Some((section, total)) = field.split_once(".TOTAL")
        && let Some(a) = o
            .children
            .iter()
            .filter(|t| {
                t.tag == ChildTag::TabularSection
                    && bsl_prim::fold_name(&t.name) == bsl_prim::fold_name(section)
            })
            .flat_map(|t| t.children.iter())
            .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(total))
    {
        return Ok(format!("{} (итог)", synonym(a)));
    }
    if let Some((_, uuid)) = prop.rsplit_once('.').and_then(|(_, l)| l.split_once(':'))
        && let Some(g) = brace::Guid::parse(&uuid.to_ascii_lowercase())
        && let Some(a) = form
            .cfg
            .objects
            .iter()
            .flat_map(|o| o.children.iter())
            .find(|a| a.id == g)
    {
        return Ok(synonym(a));
    }
    if let Some(k) = constant_of(form, desc, c) {
        return Ok(k
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or_else(|| k.name.clone(), |(_, t)| t.clone()));
    }
    if let Some(t) = desc_attribute_title(desc, c) {
        return Ok(t);
    }
    if let Some(t) = desc_column_title(desc, c) {
        return Ok(t);
    }
    if let Some((o, field)) = data_object(form, desc, c)
        && let Some(ca) = super::generated::catalog_common_attr(form.cfg, o, &field)
    {
        return Ok(ca
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or_else(|| ca.name.clone(), |(_, t)| t.clone()));
    }
    if let Some(a) = data_attribute(form, desc, c)
        .or_else(|| collection_attr(form, desc, c).and_then(|(_, a)| a))
    {
        return Ok(synonym(a));
    }
    if let Some((ts, None)) = collection_attr(form, desc, c) {
        return Ok(synonym(ts));
    }
    if lf(c, "propName")
        .and_then(|p| p.text())
        .is_none_or(|p| p.is_empty())
    {
        return Ok(String::new());
    }
    if c.attribute("kind") == Some("PictureField")
        && let Some(d) = desc
        && let Some(dp) = d
            .by_name
            .get(name)
            .and_then(|nodes| {
                nodes
                    .iter()
                    .filter(|n| n.tag_name().name() == "PictureField")
                    .find_map(|n| n.children().find(|ch| ch.tag_name().name() == "DataPath"))
            })
            .and_then(|ch| ch.text())
        && let Some((attr, field)) = dp.split_once('.')
        && !field.contains('.')
    {
        let la = super::dlist::list_attr(d.doc.input_text(), attr);
        if la.manual_query || la.table_own {
            return Ok(super::dlist::title_of(field));
        }
    }
    Err(format!("the title of the field {name}"))
}

fn packed_width(w: &str) -> Option<(u32, u32)> {
    let w: u32 = w.parse().ok()?;
    (w >= 1_000_000).then_some((w % 100_000, (w / 100_000) % 10))
}

const TABLE_POST: &[&str] = &[
    "inplEdit",
    "changeRowSet",
    "changeRowOrder",
    "rowInput",
    "rowSel",
    "horScroll",
    "verScroll",
    "horLines",
    "verLines",
    "horLinesBWD",
    "verLinesBWD",
    "altRowColor",
    "altRowColorBWD",
    "autoInsert",
    "autoMarkNotcompleted",
    "autoInsertNotcompleted",
    "initListView",
    "initTreeView",
    "initRowActivation",
    "rowActionsShowType",
    "output",
    "startDrag",
    "drag",
];
const COLUMN_POST: &[&str] = &[
    "columnHAlign",
    "headerHAlign",
    "footerHAlign",
    "editMode",
    "autoCellHeight",
    "markNegatives",
    "wrap",
    "extended",
    "textEdit",
    "finalInputByStringChoiceDataGetMode",
    "searchOnInput",
];
const E_POST: &[&str] = &["readOnly", "skip", "def"];
const TABLE_POST_CHILDREN: &[&str] = &["hlfl:tooltip", "hlfl:brdClr", "hlfl:stcut"];

pub(crate) fn split_table_post(laid: &str) -> (String, String) {
    let mut pre = String::new();
    let mut post = String::new();
    for item in laid.split_inclusive("</hlfl:item>") {
        let ty = item
            .split("<hlfl:elem xsi:type=\"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .unwrap_or_default();
        let (attrs, children): (&[&str], &[&str]) = match ty {
            "hlfl:Table" => (TABLE_POST, TABLE_POST_CHILDREN),
            "hlfl:TableColumn" => (COLUMN_POST, &[]),
            "hlfl:CommandBar" => (&["hAlign", "secCB"], &[]),
            _ => {
                pre.push_str(item);
                continue;
            }
        };
        let Some(name) = item
            .strip_prefix("<hlfl:item name=\"")
            .and_then(|r| r.split('"').next())
        else {
            pre.push_str(item);
            continue;
        };
        let mut kept = item.to_string();
        let mut moved = String::new();
        let elem_at = kept.find("<hlfl:elem ").unwrap_or(0);
        let elem_end = kept[elem_at..]
            .find('>')
            .map_or(kept.len(), |e| elem_at + e);
        let mut head = kept[elem_at..elem_end].to_string();
        for a in attrs {
            let key = format!(" {a}=\"");
            if let Some(i) = head.find(&key) {
                let j = head[i + key.len()..]
                    .find('"')
                    .map_or(head.len(), |j| i + key.len() + j + 1);
                moved.push_str(&head[i..j]);
                head.replace_range(i..j, "");
            }
        }
        kept.replace_range(elem_at..elem_end, &head);
        let mut moved_children = String::new();
        for c in children {
            let open = format!("<{c} ");
            let open2 = format!("<{c}>");
            let close = format!("</{c}>");
            let at = kept.find(&open).or_else(|| kept.find(&open2));
            if let Some(i) = at
                && let Some(j) = kept[i..].find(&close).map(|j| i + j + close.len())
            {
                moved_children.push_str(&kept[i..j]);
                kept.replace_range(i..j, "");
            }
        }
        let mut e_moved = String::new();
        if let Some(e_at) = kept.find("<hlfl:e ") {
            let e_end = kept[e_at..].find('>').map_or(kept.len(), |e| e_at + e);
            let mut e_head = kept[e_at..e_end].to_string();
            for a in E_POST {
                let key = format!(" {a}=\"");
                if let Some(i) = e_head.find(&key) {
                    let j = e_head[i + key.len()..]
                        .find('"')
                        .map_or(e_head.len(), |j| i + key.len() + j + 1);
                    e_moved.push_str(&e_head[i..j]);
                    e_head.replace_range(i..j, "");
                }
            }
            kept.replace_range(e_at..e_end, &e_head);
        }
        pre.push_str(&kept);
        if !moved.is_empty() || !moved_children.is_empty() || !e_moved.is_empty() {
            let e = if e_moved.is_empty() {
                String::new()
            } else {
                format!("<hlfl:e{e_moved}/>")
            };
            let body = format!("{moved_children}{e}");
            if body.is_empty() {
                post.push_str(&format!(
                    "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"{ty}\"{moved}/></hlfl:item>"
                ));
            } else {
                post.push_str(&format!(
                    "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"{ty}\"{moved}>{body}</hlfl:elem></hlfl:item>"
                ));
            }
        }
    }
    (pre, post)
}
