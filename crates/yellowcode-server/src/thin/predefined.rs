use super::values::applied_name;
use super::wire;
use crate::process::ProcessError;
use crate::service::ResponseData;
use appobj::errors::{keys, render};
use bsl_vm::{Arg, Exception, Execution, Lang, Value};
use md_model::{Configuration, MdKind};
use yellowcode_core::service::thin::{roxmltree, xml_tree};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Found {
    Value {
        decl: String,
        ty: String,
        text: String,
        kept: bool,
    },
    Nothing,
    Missing(u32, String),
    Refused(String),
}

const NOT_GIVEN: &[&str] = &[
    "AutoCapitalizationOnTextInput",
    "AutoCorrectionOnTextInput",
    "AutoSaveFormDataInSettings",
    "AutoShowClearButtonMode",
    "AutoShowOpenButtonMode",
    "ButtonLocationInCommandBar",
    "CallLogCallType",
    "CheckBoxType",
    "CollapseFormItemsByImportance",
    "ColumnsGroup",
    "DisplayImportance",
    "EditTextUpdate",
    "FormItemSpacing",
    "FormPagesRepresentation",
    "FormPagesState",
    "GanttChartIntervalsSelectionMode",
    "GanttChartTableLocation",
    "GanttChartValuesSelectionMode",
    "HierarchyPanelLocation",
    "ModalityUseMode",
    "OnScreenKeyboardReturnKeyText",
    "RadioButtonType",
    "RefreshRequestMethod",
    "SaveFormDataInSettings",
    "SaveTableAppearance",
    "SearchControlLocation",
    "SearchStringLocation",
    "SelectedRowsUse",
    "SelectionShowMode",
    "SpecialTextInputMode",
    "SpellCheckingOnTextInput",
    "TableHeightControlVariant",
    "TableRowInputMode",
    "TableRowSelectionMode",
    "TableSelectionMode",
    "ToolTipRepresentation",
    "UsedServer",
    "UsualGroupBehavior",
    "UsualGroupControlRepresentation",
    "UsualGroupRepresentation",
    "ViewStatusLocation",
    "WarningOnEditRepresentation",
];

const NOT_HAD: &[&str] = &[
    "AdBannerRepresentation",
    "AdStatus",
    "AdditionalUserVerificationMethod",
    "AudioRecordingChannelUse",
    "AudioRecordingFormat",
    "BarcodeType",
    "BiometricVerificationMethod",
    "CameraLightingType",
    "ClipboardDataStandardFormat",
    "DeviceCameraType",
    "ErrorCategory",
    "InAppPurchaseType",
    "IncomingShareRequestStandardCommand",
    "InternetConnectionType",
    "MacOSCertificateSelectMode",
    "MobileDeviceLibraryDirType",
    "MultimediaRecordingStopButtonPlacement",
    "OSCertificateSelectMode",
    "RoamingUsage",
    "RowGotoDirection",
    "SecureStorageAccessProtectionMethod",
    "VideoQuality",
    "WindowsCertificateSelectMode",
];

const POINT_WORDS: [&str; 3] = ["ТочкаМаршрута", "Точка", "Точки"];

const EMPTY: &str = "00000000-0000-0000-0000-000000000000";

const PREFIXES: &[(&str, &str)] = &[
    (
        "http://v8.1c.ru/8.1/data-composition-system/common",
        "dcscom",
    ),
    (
        "http://v8.1c.ru/8.1/data-composition-system/composition-template",
        "dcsct",
    ),
    ("http://v8.1c.ru/8.1/data-composition-system/core", "dcscor"),
    (
        "http://v8.1c.ru/8.1/data-composition-system/details",
        "dcsdet",
    ),
    (
        "http://v8.1c.ru/8.1/data-composition-system/result",
        "dcsres",
    ),
    (
        "http://v8.1c.ru/8.1/data-composition-system/settings",
        "dcsset",
    ),
    ("http://v8.1c.ru/8.1/data/core", "v8"),
    ("http://v8.1c.ru/8.1/data/enterprise", "d3p1"),
    ("http://v8.1c.ru/8.1/data/ui", "d3p1"),
    ("http://v8.1c.ru/8.1/xdto", "d3p1"),
    ("http://v8.1c.ru/8.2/data/chart", "d3p1"),
    ("http://v8.1c.ru/8.2/data/data-analysis", "d3p1"),
    ("http://v8.1c.ru/8.2/data/geo", "d3p1"),
    ("http://v8.1c.ru/8.2/data/graphscheme", "d3p1"),
    ("http://v8.1c.ru/8.2/data/spreadsheet", "mxl"),
    ("http://v8.1c.ru/8.2/managed-application/cmi", "cmi"),
    ("http://v8.1c.ru/8.2/managed-application/core", "app"),
    (
        "http://v8.1c.ru/8.2/managed-application/dynamic-list-data",
        "dld",
    ),
    ("http://v8.1c.ru/8.2/managed-application/logform", "lf"),
    ("http://v8.1c.ru/8.3/data/entext", "d3p1"),
    ("http://v8.1c.ru/8.3/data/ext", "d3p1"),
    ("http://v8.1c.ru/8.3/data/mob", "d3p1"),
    ("http://v8.1c.ru/8.3/data/pdf", "pdfdoc"),
    ("http://v8.1c.ru/8.3/data/planner", "pl"),
    ("http://v8.1c.ru/8.3/ecs/core", "ecs"),
    ("http://v8.1c.ru/8.3/stt/core", "sttmdl"),
];

fn same(a: &str, b: &str) -> bool {
    super::fold(a) == super::fold(b)
}

fn is_empty_ref(name: &str) -> bool {
    same(name, "ПустаяСсылка") || same(name, "EmptyRef")
}

fn point(xml: &[u8], name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(xml);
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let child = |n: roxmltree::Node<'_, '_>, tag: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .map(|c| c.id())
    };
    let items = doc.get_node(child(doc.root_element(), "Items")?)?;
    items
        .children()
        .filter(roxmltree::Node::is_element)
        .filter(|n| {
            !matches!(
                n.tag_name().name(),
                "ConnectionLine" | "Decoration" | "DecorativeLine"
            )
        })
        .find(|n| {
            child(*n, "Properties")
                .and_then(|p| child(doc.get_node(p)?, "Name"))
                .and_then(|id| doc.get_node(id)?.text())
                .is_some_and(|t| same(t, name))
        })?
        .attribute("uuid")
        .map(str::to_owned)
}

fn has_items(kind: &str) -> bool {
    [
        "Справочник",
        "Catalog",
        "ПланВидовХарактеристик",
        "ChartOfCharacteristicTypes",
        "ПланСчетов",
        "ChartOfAccounts",
        "ПланВидовРасчета",
        "ChartOfCalculationTypes",
        "Перечисление",
        "Enum",
    ]
    .iter()
    .any(|k| same(k, kind))
}

enum Failure {
    NotFound,
    NoItem,
    NoData,
    Several,
}

impl Failure {
    fn of(text: &str, name: &str) -> Option<Failure> {
        let is = |f: &dyn Fn(&str) -> bool, key: &str, args: &[&str]| {
            [Lang::Ru, Lang::En]
                .into_iter()
                .any(|l| f(&render(key, args, l)))
        };
        if is(&|t| t == text, keys::PREDEFINED_VALUE_NOT_FOUND, &[name]) {
            Some(Failure::NotFound)
        } else if is(&|t| t == text, keys::PREDEFINED_ITEM_NOT_EXISTS, &[]) {
            Some(Failure::NoItem)
        } else if is(&|t| t == text, keys::PREDEFINED_ITEM_NOT_UNIQUE, &[]) {
            Some(Failure::Several)
        } else if is(&|t| text.ends_with(t), keys::PREDEFINED_NOT_IN_DATA, &[""]) {
            Some(Failure::NoData)
        } else {
            None
        }
    }
}

fn not_had(parts: &[&str]) -> bool {
    let catalog = platform_catalog::catalog();
    parts.len() == 2
        && (parts.first())
            .and_then(|e| catalog.find_type(e))
            .is_some_and(|t| NOT_HAD.contains(&catalog.type_info(t).name_en.as_str()))
}

pub(super) fn find(
    ex: &mut Execution,
    config: &Configuration,
    name: &str,
) -> Result<Found, ProcessError> {
    let parts: Vec<&str> = name.split('.').collect();
    let kind = parts.first().copied().unwrap_or_default();
    if let [k, object, word, item] = parts[..]
        && (same(k, "БизнесПроцесс") || same(k, "BusinessProcess"))
    {
        let Some(o) = config
            .of_kind(MdKind::BusinessProcess)
            .find(|o| same(&o.name, object))
            .filter(|_| POINT_WORDS.iter().any(|w| same(w, word)))
        else {
            return Ok(Found::Nothing);
        };
        let id = if is_empty_ref(item) {
            Some(EMPTY.to_owned())
        } else {
            let Some(map) = &o.flowchart else {
                return Ok(Found::Refused(format!(
                    "значение {name}: схема бизнес-процесса не прочитана (misc/values)"
                )));
            };
            point(&map.xml, item)
        };
        return Ok(id.map_or(Found::Nothing, |id| Found::Value {
            decl: String::new(),
            ty: format!("cfg:BusinessProcessRoutePointRef.{}", o.name),
            text: id,
            kept: true,
        }));
    }
    let v = match ex.call_global(
        "ПредопределенноеЗначение",
        &mut [Arg::Val(Value::from(name))],
    ) {
        Ok(v) => v,
        Err(Exception::Catchable(info)) => {
            let mut inner = &info;
            while let Some(cause) = &inner.cause {
                inner = cause;
            }
            let text = inner.description.to_string_lossy();
            return match Failure::of(&text, name) {
                Some(Failure::NotFound) if not_had(&parts) => {
                    Ok(Found::Refused(format!("значение {name} (misc/values)")))
                }
                Some(Failure::NotFound) => Ok(Found::Nothing),
                Some(Failure::NoItem) if !has_items(kind) => Ok(Found::Nothing),
                Some(Failure::NoData) => Ok(Found::Missing(2, text)),
                Some(Failure::NoItem) => Ok(Found::Missing(3, text)),
                Some(Failure::Several) => Ok(Found::Refused(format!(
                    "значение {name}: в данных несколько элементов с этим именем (misc/values)"
                ))),
                None => Err(Exception::Catchable(info).into()),
            };
        }
        Err(e) => return Err(e.into()),
    };
    if let Value::Type(t) = v {
        return Ok(match applied_name(ex, t) {
            Some(n) => Found::Value {
                decl: String::new(),
                ty: "v8:Type".to_owned(),
                text: format!("cfg:{n}"),
                kept: true,
            },
            None => Found::Refused(format!("значение {name} (misc/values)")),
        });
    }
    if let Some(n) = applied_name(ex, v.type_id()) {
        let text = bsl_stdlib::to_xml_string(ex, &v)?;
        let kept = n.starts_with("EnumRef.") || parts.last().is_some_and(|p| is_empty_ref(p));
        return Ok(Found::Value {
            decl: String::new(),
            ty: format!("cfg:{n}"),
            text,
            kept,
        });
    }
    let refused = || Ok(Found::Refused(format!("значение {name} (misc/values)")));
    let of = bsl_stdlib::api::system_enum_names(&v).map(|(e, _)| e);
    let Some((ns, local, text)) = bsl_stdlib::api::system_enum_xdto(&v)
        .filter(|_| of.is_some_and(|e| !NOT_GIVEN.contains(&e)))
    else {
        return refused();
    };
    let Some((_, prefix)) = PREFIXES.iter().find(|(n, _)| *n == ns) else {
        return refused();
    };
    Ok(Found::Value {
        decl: match *prefix {
            "v8" => String::new(),
            p => format!(" xmlns:{p}=\"{ns}\""),
        },
        ty: format!("{prefix}:{local}"),
        text: text.to_owned(),
        kept: true,
    })
}

pub(super) fn answer(name: &str, found: Found) -> ResponseData {
    match found {
        Found::Value {
            decl,
            ty,
            text,
            kept,
        } => {
            let end = if text.is_empty() {
                "/>".to_owned()
            } else {
                format!(">{}</value>", wire::esc(&text))
            };
            let r = wire::xml(format!(
                "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
<value name=\"{}\"><value{decl} xsi:type=\"{}\"{end}</value></response>",
                wire::esc(name),
                wire::esc(&ty),
            ));
            if kept {
                wire::cached(r, "private")
            } else {
                wire::no_cache(r)
            }
        }
        Found::Nothing => wire::cached(wire::empty(204), "private"),
        Found::Missing(code, text) => {
            wire::platform_exception("d5aed2e0-186d-44fd-8006-b8359fdd7cf9", code, &text)
        }
        Found::Refused(what) => wire::refused(&what),
    }
}
