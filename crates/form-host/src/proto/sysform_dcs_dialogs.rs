use std::collections::BTreeMap;

use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::Descr;
use super::host::Tokens;
use super::pform::PlatformForm;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of, window_interface};
use super::xml::{NS_UO, PROLOG, escape, leaf};

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const MODULE_PROPERTY: &str = "cc423ad5-7989-4cd4-9c57-40c6bc40a53b";
const COMMANDS_CLASS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";
const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";
const NS_LFL: &str = "http://v8.1c.ru/8.2/managed-application/logform/layouter";
const NS_HLFL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";

const EMPTY_SETTINGS_NS: &str = "xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

pub(crate) const AVAILABLE_FIELDS_UUID: &str = "4fd8ef03-19d9-458b-be95-9ffde28baa67";
pub(crate) const AVAILABLE_FIELDS_85_UUID: &str = "bd9ce1b7-873f-4016-a4a5-00437e61e349";
pub(crate) const GROUP_FIELDS_ITEM_UUID: &str = "b6c3e5b3-ca64-448b-a099-4146c7be8240";
pub(crate) const CHANGE_STRUCTURE_UUID: &str = "99fb435e-f642-4f32-b39e-ec29db65bdd5";
pub(crate) const COND_APPEARANCE_UUID: &str = "cbb1cf5a-fedd-4f61-9f77-d57b1cdda44c";
pub(crate) const COND_APPEARANCE_85_UUID: &str = "3666c0fa-1cc8-45e5-bf1c-3a3844c5742c";

pub(crate) const AVAILABLE_FIELDS: PlatformForm = PlatformForm {
    key: "sysForm:DCSAvailableFieldsForm",
    uuid: AVAILABLE_FIELDS_UUID,
    name: "DCSAvailableFieldsForm",
    form_xml: AVAILABLE_FIELDS_XML,
    last_id: 31,
    collections_first: false,
    row_actions: false,
};

pub(crate) const AVAILABLE_FIELDS_85: PlatformForm = PlatformForm {
    key: "sysForm:DCSAvailableFields85Form",
    uuid: AVAILABLE_FIELDS_85_UUID,
    name: "DCSAvailableFields85Form",
    form_xml: AVAILABLE_FIELDS_85_XML,
    last_id: 31,
    collections_first: false,
    row_actions: true,
};

pub(crate) const GROUP_FIELDS_ITEM: PlatformForm = PlatformForm {
    key: "sysForm:DCSSGroupFieldsItemForm",
    uuid: GROUP_FIELDS_ITEM_UUID,
    name: "DCSSGroupFieldsItemForm",
    form_xml: GROUP_FIELDS_ITEM_XML,
    last_id: 18,
    collections_first: false,
    row_actions: false,
};

pub(crate) const CHANGE_SETTINGS_STRUCTURE: PlatformForm = PlatformForm {
    key: "sysForm:DCSChangeSettingsStructureSysForm",
    uuid: CHANGE_STRUCTURE_UUID,
    name: "DCSChangeSettingsStructureSysForm",
    form_xml: CHANGE_STRUCTURE_XML,
    last_id: 160,
    collections_first: false,
    row_actions: false,
};

pub(crate) const COND_APPEARANCE_ITEM: PlatformForm = PlatformForm {
    key: "sysForm:kDCSSConditionalAppearanceItemSysFormName",
    uuid: COND_APPEARANCE_UUID,
    name: "kDCSSConditionalAppearanceItemSysFormName",
    form_xml: COND_APPEARANCE_XML,
    last_id: 182,
    collections_first: false,
    row_actions: false,
};

pub(crate) const COND_APPEARANCE_ITEM_85: PlatformForm = PlatformForm {
    key: "sysForm:kDCSSConditionalAppearanceItem85SysFormName",
    uuid: COND_APPEARANCE_85_UUID,
    name: "kDCSSConditionalAppearanceItem85SysFormName",
    form_xml: COND_APPEARANCE_85_XML,
    last_id: 202,
    collections_first: false,
    row_actions: false,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogKind {
    AvailableFields,
    AvailableFields85,
    GroupFieldsItem,
    ChangeStructure,
    CondAppearance,
    CondAppearance85,
}

impl DialogKind {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "sysForm:DCSAvailableFieldsForm" => Some(Self::AvailableFields),
            "sysForm:DCSAvailableFields85Form" => Some(Self::AvailableFields85),
            "sysForm:DCSSGroupFieldsItemForm" => Some(Self::GroupFieldsItem),
            "sysForm:DCSChangeSettingsStructureSysForm" => Some(Self::ChangeStructure),
            "sysForm:kDCSSConditionalAppearanceItemSysFormName" => Some(Self::CondAppearance),
            "sysForm:kDCSSConditionalAppearanceItem85SysFormName" => Some(Self::CondAppearance85),
            _ => None,
        }
    }

    fn form(self) -> &'static PlatformForm {
        match self {
            Self::AvailableFields => &AVAILABLE_FIELDS,
            Self::AvailableFields85 => &AVAILABLE_FIELDS_85,
            Self::GroupFieldsItem => &GROUP_FIELDS_ITEM,
            Self::ChangeStructure => &CHANGE_SETTINGS_STRUCTURE,
            Self::CondAppearance => &COND_APPEARANCE_ITEM,
            Self::CondAppearance85 => &COND_APPEARANCE_ITEM_85,
        }
    }

    fn module_name(self) -> &'static str {
        match self {
            Self::AvailableFields => "mngbase/availablefields.lf",
            Self::AvailableFields85 => "mngbase/availablefields85.lf",
            Self::GroupFieldsItem => "mngbase/dcssgroupfieldsitem.lf",
            Self::ChangeStructure => "mngbase/dcschangesettingsstructure.lf",
            Self::CondAppearance => "mngbase/dcssconditionalappearanceitem.lf",
            Self::CondAppearance85 => "mngbase/dcssconditionalappearanceitem85.lf",
        }
    }

    fn client_module(self) -> &'static str {
        match self {
            Self::AvailableFields => AVAILABLE_FIELDS_MOD,
            Self::AvailableFields85 => AVAILABLE_FIELDS_85_MOD,
            Self::GroupFieldsItem => GROUP_FIELDS_ITEM_MOD,
            Self::ChangeStructure => CHANGE_STRUCTURE_MOD,
            Self::CondAppearance | Self::CondAppearance85 => COND_APPEARANCE_MOD,
        }
    }
}

pub(crate) fn is_dcs_dialog_key(key: &str) -> bool {
    DialogKind::from_key(key).is_some()
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    for kind in [
        DialogKind::AvailableFields,
        DialogKind::AvailableFields85,
        DialogKind::GroupFieldsItem,
        DialogKind::ChangeStructure,
        DialogKind::CondAppearance,
        DialogKind::CondAppearance85,
    ] {
        let uuid = kind.form().uuid;
        let ctx = format!("urn:module:sysform:{uuid}@property='{MODULE_PROPERTY}';ext='3'");
        if base.eq_ignore_ascii_case(&ctx) {
            return Some(kind.client_module().as_bytes().to_vec());
        }
        let woc = format!("urn:module:sysform:{uuid}@property='{MODULE_PROPERTY}';ext='4'");
        if base.eq_ignore_ascii_case(&woc) {
            return Some(b"\r\n\r\n".to_vec());
        }
    }
    None
}

fn parse_bool_params(body: &[u8]) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    let Ok(text) = std::str::from_utf8(body) else {
        return out;
    };
    let Ok(doc) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
        return out;
    };
    let Some(prms) = doc
        .root_element()
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "prms")
    else {
        return out;
    };
    for p in prms.children().filter(|c| c.is_element()) {
        let name = p
            .children()
            .find(|c| c.tag_name().name() == "name")
            .and_then(|c| c.text())
            .unwrap_or("")
            .trim();
        let val = p
            .children()
            .find(|c| c.tag_name().name() == "val")
            .and_then(|c| c.text())
            .unwrap_or("")
            .trim();
        if !name.is_empty() && matches!(val, "true" | "false") {
            out.insert(name.to_string(), val == "true");
        }
    }
    out
}

fn bool_param(params: &BTreeMap<String, bool>, name: &str) -> Option<bool> {
    params
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| *v)
}

fn write_prms_section(out: &mut String, params: &BTreeMap<String, bool>) {
    if params.is_empty() {
        out.push_str(
            "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" \
sinUo=\"0\" seqUo=\"0\"><uo:structure name=\"parameters\"/></descriptions>\
<type>parameters</type><data/></prms>",
        );
        return;
    }
    let mut sorted: Vec<(&String, &bool)> = params.iter().collect();
    sorted.sort_by_key(|(k, _)| k.to_ascii_lowercase());
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" \
sinUo=\"0\" seqUo=\"0\"><uo:structure name=\"parameters\">",
    );
    for (idx, (name, _)) in sorted.iter().enumerate() {
        out.push_str(&format!("<uo:field id=\"{}\" name=\"", idx + 1));
        escape(name, out);
        out.push_str("\"><uo:type>5d4125ad-f6e7-4313-be32-f71d0ab60915</uo:type></uo:field>");
    }
    out.push_str("</uo:structure></descriptions><type>parameters</type><data>");
    for (_, val) in &sorted {
        out.push_str(if **val {
            "<uo:v>true</uo:v>"
        } else {
            "<uo:v>false</uo:v>"
        });
    }
    out.push_str("</data></prms>");
}

fn hidden_hippo_patch(
    cfg: &md_model::Configuration,
    form_id: &str,
    hidden_items: &[(&str, &str)],
) -> Option<String> {
    if hidden_items.is_empty() {
        return None;
    }
    let mut pre = String::new();
    for (name, hlfl_type) in hidden_items {
        if *hlfl_type == "Page"
            && let Some((_, layout)) =
                super::query::opening_layout(cfg, form_id, &std::collections::BTreeMap::new())
        {
            let page = super::hippo::opening_pre(&layout, &[(name.to_string(), "visible")]);
            if !page.is_empty() {
                pre.push_str(&page);
                continue;
            }
        }
        pre.push_str(&format!(
            "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:{hlfl_type}\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>"
        ));
    }
    Some(format!("<hippo><key/><pre>{pre}</pre></hippo>"))
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    key: &str,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let kind = DialogKind::from_key(key)
        .ok_or_else(|| QueryError::Unobserved(format!("unknown DCS dialog {key}")))?;
    let pform = kind.form();
    let cfg = &app.model().config;
    let form_id = pform.id();
    let fid = uuid_of(format!("dcs-dialog:{}:{seq}", pform.name).as_bytes());
    let remotekey = fid.to_ascii_uppercase();
    let descr = super::descr::descr_of(cfg, &form_id)
        .map_err(|e| QueryError::Unobserved(format!("descr of {}: {e:?}", pform.name)))?;
    let params = parse_bool_params(body);
    let v85 = window_interface(cfg) == "Версия8_5";
    let mobile = bool_param(&params, "MobileVariant").unwrap_or(false);

    let mut elchs = String::new();
    let mut props = String::new();
    let mut cd = String::new();
    let mut dd_ce = "1";
    let mut hidden_for_hippo: Vec<(&str, &str)> = Vec::new();
    let mut commands_xml = String::new();

    match kind {
        DialogKind::AvailableFields => {
            if mobile {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"0\"><lf:main commandBarLocation=\"Auto\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"4\"><lf:button visible=\"false\"/></lf:elemcs>",
                );
                hidden_for_hippo.push(("Select", "Command"));
            }
            props.push_str("<uo:v/><uo:v/>");
            cd.push_str("<t id=\"1\"><ccn>dataCompositionAvailableFields</ccn></t>");
            commands_xml.push_str(&cmd_tag(1, "Select", "Select"));
        }
        DialogKind::AvailableFields85 => {
            let multi = bool_param(&params, "MultipleChoice").unwrap_or(false);
            if mobile {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"0\"><lf:main commandBarLocation=\"Auto\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"4\"><lf:button visible=\"false\"/></lf:elemcs>",
                );
                hidden_for_hippo.push(("Select", "Command"));
            }
            if multi {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"1\"><lf:table multipleChoice=\"true\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"4\"><lf:button enabled=\"false\"/></lf:elemcs>",
                );
            }
            props.push_str(&format!(
                "<uo:v/><uo:v/><uo:v>{}</uo:v><uo:v/><uo:v>Выбрать</uo:v>",
                if multi { "true" } else { "false" }
            ));
            cd.push_str("<t id=\"1\"><ccn>dataCompositionAvailableFields</ccn></t>");
            commands_xml.push_str(&cmd_tag(1, "Select", "Select"));
        }
        DialogKind::GroupFieldsItem => {
            if v85 {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"5\"><lf:button visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"4\"><lf:button><lf:title>Применить</lf:title></lf:button></lf:elemcs>",
                );
                hidden_for_hippo.push(("Cancel", "Command"));
            }
            if mobile {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"0\"><lf:main commandBarLocation=\"Auto\"/></lf:elemcs>",
                );
            }
            props.push_str("<uo:v/>");
            commands_xml.push_str(&cmd_tag(1, "OK", "OK"));
        }
        DialogKind::ChangeStructure => {
            if v85 {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"14\"><lf:button visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"13\"><lf:button><lf:title>Применить</lf:title></lf:button></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"129\"><lf:group visible=\"true\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"8\"><lf:group visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"4\"><lf:table visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"1\"><lf:table readOnly=\"false\" titleLocation=\"None\" rowsSelection=\"SingleRow\" rowSelection=\"Row\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"69\"><lf:field visible=\"true\" clearEvents=\"true\"><lf:title> </lf:title><lf:event id=\"f6831490-0e66-46d2-b89f-7357b3090a19\"><lf:handlers><lf:handler handlerName=\"AllSettingsEditInReportFormOnChange\" callType=\"Before\"/></lf:handlers></lf:event></lf:field></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"47\"><lf:field visible=\"false\"/></lf:elemcs>",
                );
                hidden_for_hippo.extend([
                    ("FormCancel", "Command"),
                    ("Group2", "Group"),
                    ("QuickSettings", "Table"),
                    ("AllSettingsUse", "TableCheckBox"),
                ]);
                if mobile {
                    elchs.push_str(
                        "<lf:elemcs type=\"3\" id=\"0\"><lf:main commandBarLocation=\"Auto\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"58\"><lf:field visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"61\"><lf:group visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"1\"><lf:table header=\"false\"/></lf:elemcs>",
                    );
                }
            } else if mobile {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"0\"><lf:main commandBarLocation=\"Auto\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"8\"><lf:group visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"4\"><lf:table visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"72\"><lf:decoration visible=\"true\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"69\"><lf:field visible=\"true\"><lf:title> </lf:title></lf:field></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"47\"><lf:field visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"58\"><lf:field visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"61\"><lf:group visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"1\"><lf:table titleLocation=\"None\" header=\"false\" choiceMode=\"true\" clearEvents=\"true\">\
<lf:event id=\"0d644ff6-443b-4390-86fa-7f9105e42711\"><lf:handlers><lf:handler handlerName=\"AllSettingsDragCheck\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"1282f000-23b6-4887-87f4-9e8e79db3d32\"><lf:handlers><lf:handler handlerName=\"AllSettingsSelectionSwitch\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"6d4d6747-a823-4f61-ab31-a426572f2c6c\"><lf:handlers><lf:handler handlerName=\"AllSettingsDragStart\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"8ad48496-8d0b-4f6c-ae48-99d95227884b\"><lf:handlers><lf:handler handlerName=\"AllSettingsDrag\" callType=\"Before\"/></lf:handlers></lf:event>\
</lf:table></lf:elemcs>",
                );
                hidden_for_hippo.extend([
                    ("Group2", "Group"),
                    ("QuickSettings", "Table"),
                    ("AllSettingsUse", "TableCheckBox"),
                ]);
            } else {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"1\"><lf:table clearEvents=\"true\">\
<lf:event id=\"0d644ff6-443b-4390-86fa-7f9105e42711\"><lf:handlers><lf:handler handlerName=\"AllSettingsDragCheck\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"1282f000-23b6-4887-87f4-9e8e79db3d32\"><lf:handlers><lf:handler handlerName=\"AllSettingsSelection\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"6d4d6747-a823-4f61-ab31-a426572f2c6c\"><lf:handlers><lf:handler handlerName=\"AllSettingsDragStart\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"8ad48496-8d0b-4f6c-ae48-99d95227884b\"><lf:handlers><lf:handler handlerName=\"AllSettingsDrag\" callType=\"Before\"/></lf:handlers></lf:event>\
</lf:table></lf:elemcs>",
                );
            }
            props.push_str(&format!(
                "<uo:v><settings {EMPTY_SETTINGS_NS}/></uo:v><uo:v/>"
            ));
            cd.push_str(
                "<t id=\"1\"><ccn>dataCompositionSelectedSettings</ccn></t>\
<t id=\"4\"><ccn>dataCompositionSelectedSettings</ccn></t>",
            );
            commands_xml.push_str(&cmd_tag(1, "Add", "Add"));
            commands_xml.push_str(&cmd_tag(2, "Remove", "Remove"));
            commands_xml.push_str(&cmd_tag(3, "AddAll", "AddAll"));
            commands_xml.push_str(&cmd_tag(4, "RemoveAll", "RemoveAll"));
            commands_xml.push_str(&cmd_tag(5, "Default", "Default"));
        }
        DialogKind::CondAppearance | DialogKind::CondAppearance85 => {
            dd_ce = "10";
            let compat_8315 = bool_param(&params, "Compatibility8_3_15").unwrap_or(false);
            let show_add = bool_param(&params, "ShowAdditionallyPage").unwrap_or(true);
            let use_in_group = bool_param(&params, "UseInGroup").unwrap_or(false);
            let use_in_hier = bool_param(&params, "UseInHierarchicalGroup").unwrap_or(false);
            let use_in_overall = bool_param(&params, "UseInOverall").unwrap_or(false);
            let use_in_header = bool_param(&params, "UseInHeader").unwrap_or(false);
            let use_in_params = bool_param(&params, "UseInParameters").unwrap_or(false);
            let use_in_fields_hdr = bool_param(&params, "UseInFieldsHeader").unwrap_or(false);
            let use_in_filter = bool_param(&params, "UseInFilter").unwrap_or(false);
            let (use_in_res_hdr, use_in_overall_hdr, use_in_overall_res_hdr) = if compat_8315 {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"124\"><lf:field visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"127\"><lf:field visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"130\"><lf:field visible=\"false\"/></lf:elemcs>",
                );
                hidden_for_hippo.extend([
                    ("UseInResourceFieldsHeader", "CheckBox"),
                    ("UseInOverallHeader", "CheckBox"),
                    ("UseInOverallResourceFieldsHeader", "CheckBox"),
                ]);
                (true, true, true)
            } else {
                (
                    bool_param(&params, "UseInResourceFieldsHeader").unwrap_or(false),
                    bool_param(&params, "UseInOverallHeader").unwrap_or(false),
                    bool_param(&params, "UseInOverallResourceFieldsHeader").unwrap_or(false),
                )
            };
            if !show_add {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"46\"><lf:group visible=\"false\"/></lf:elemcs>",
                );
                hidden_for_hippo.push(("AdditionallyPage", "Page"));
            }
            if mobile {
                elchs.push_str(
                    "<lf:elemcs type=\"3\" id=\"0\"><lf:main commandBarLocation=\"Auto\"/></lf:elemcs>",
                );
                if kind == DialogKind::CondAppearance {
                    elchs.push_str(
                        "<lf:elemcs type=\"3\" id=\"17\"><lf:table visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"24\"><lf:table visible=\"false\"/></lf:elemcs>",
                    );
                    hidden_for_hippo.extend([
                        ("FilterAvailableFields", "Table"),
                        ("AppearanceFieldsAvailableFields", "Table"),
                    ]);
                }
            }
            props.push_str(&format!(
                "<uo:v><selection xmlns=\"{NS_DCS_SETTINGS}\"/><filter xmlns=\"{NS_DCS_SETTINGS}\"/>\
<appearance xmlns=\"{NS_DCS_SETTINGS}\"/></uo:v>"
            ));
            for flag in [
                use_in_group,
                use_in_hier,
                use_in_overall,
                use_in_header,
                use_in_params,
                use_in_fields_hdr,
                use_in_filter,
                use_in_res_hdr,
                use_in_overall_hdr,
                use_in_overall_res_hdr,
            ] {
                props.push_str(if flag {
                    "<uo:v>true</uo:v>"
                } else {
                    "<uo:v>false</uo:v>"
                });
            }
            cd.push_str(
                "<t id=\"8\"><ccn>dataCompositionAppearanceFields</ccn></t>\
<t id=\"9\"><ccn>dataCompositionFilter</ccn></t>\
<t id=\"10\"><ccn>dataCompositionParameterValues</ccn></t>",
            );
            if kind == DialogKind::CondAppearance {
                cd.push_str(
                    "<t id=\"17\"><ccn>dataCompositionAvailableFields</ccn></t>\
<t id=\"24\"><ccn>dataCompositionAvailableFields</ccn></t>",
                );
            }
            commands_xml.push_str(&cmd_tag(1, "OK", "OK"));
            commands_xml.push_str(&cmd_tag(2, "Cancel", "Cancel"));
            commands_xml.push_str(&cmd_tag(3, "CheckAll", "CheckAll"));
            commands_xml.push_str(&cmd_tag(4, "UncheckAll", "UncheckAll"));
        }
    }

    let iface_key = if v85 { "Версия8_5" } else { "Такси" };
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:hlfl=\"{NS_HLFL}\" \
xmlns:lf=\"{NS_LF}\" xmlns:lfl=\"{NS_LFL}\" xmlns:uo=\"{NS_UO}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\">"
    ));
    leaf(&mut out, "id", &[], &form_id);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], pform.name);
    leaf(&mut out, "name", &[], pform.name);
    out.push_str("<objname/><objname/>");
    let uuid = pform.uuid;
    out.push_str(&format!(
        "<moduleIds><moduleName>{}</moduleName>\
<contextModuleId>urn:module:sysform:{uuid}@property='{MODULE_PROPERTY}';ext='3'</contextModuleId>\
<woContextModuleId>urn:module:sysform:{uuid}@property='{MODULE_PROPERTY}';ext='4'</woContextModuleId>\
<securityInfo>{SECURITY_INFO}</securityInfo>\
<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"OnCreateAtServer\" params=\"2\"/></srvMtd></methods>\
</moduleIds>",
        kind.module_name()
    ));
    if !elchs.is_empty() {
        out.push_str("<elchs>");
        out.push_str(&elchs);
        out.push_str("</elchs>");
    }
    if let Some(root) = descr.structures.iter().find(|s| s.name == "root") {
        for f in &root.fields {
            out.push_str(&format!("<property id=\"{}\"/>", f.id));
        }
    }
    out.push_str(&commands_xml);
    leaf(&mut out, "remotekey", &[], &remotekey);
    out.push_str("<props>");
    out.push_str(&props);
    out.push_str("</props>");
    write_prms_section(&mut out, &params);
    if !cd.is_empty() {
        out.push_str("<cd>");
        out.push_str(&cd);
        out.push_str("</cd>");
    }
    out.push_str(&format!("<dd><m ce=\"{dd_ce}\"/></dd>"));
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    leaf(
        &mut out,
        "wokey",
        &[],
        &format!("{}/{iface_key}/НастройкиОкнаТонкогоКлиента", pform.name),
    );
    out.push_str("<ucDsc/>");
    if let Some(hippo) = hidden_hippo_patch(cfg, &form_id, &hidden_for_hippo) {
        out.push_str(&hippo);
    }
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");

    let opening_ce = dd_ce.parse::<i32>().ok();
    let opened = make_opened(app, ex, &form_id, &fid, descr, pform, opening_ce)?;
    Ok((out, opened))
}

fn cmd_tag(id: u32, name: &str, handler: &str) -> String {
    format!(
        "<command id=\"{id}:{COMMANDS_CLASS}\" name=\"{name}\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"{handler}\" callType=\"Before\"/></lf:handlers></command>"
    )
}

fn make_opened(
    app: &Application,
    ex: &mut Execution,
    form_id: &str,
    fid: &str,
    descr: Descr,
    pform: &PlatformForm,
    opening_ce: Option<i32>,
) -> Result<Opened, QueryError> {
    let spec = FormSpec::from_text(app, pform.name, pform.form_xml)
        .map_err(|e| QueryError::Unobserved(format!("dcs dialog spec {}: {e}", pform.name)))?;
    let params = OpenParams {
        uuid: Some(fid.to_string()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(form)) => form,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    Ok(Opened {
        form_id: form_id.to_string(),
        rights: Default::default(),
        fid: fid.to_string(),
        form,
        descr: descr.into(),
        spec_items: spec.desc.items,
        created_base: None,
        main: None,
        constants: false,
        owner: None,
        lists: Vec::new(),
        counters: Default::default(),
        writes: Default::default(),
        added_lines: Default::default(),
        source: Vec::new(),
        dd: Default::default(),
        opening_ce,
        methods: (vec!["OnCreateAtServer".to_string()], Vec::new()),
        properties: Vec::new(),
        settings_key: None,
    })
}

pub(crate) fn dcs_dialog_path_info(
    form_id: &str,
    path: &str,
) -> Option<(&'static [&'static str], Option<&'static str>)> {
    let ns_set = "xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\"";
    let _ = ns_set;
    if form_id.ends_with(GROUP_FIELDS_ITEM_UUID) {
        return match path {
            "Data.Field" => Some((
                &["1", "0"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:Field</v8:Type></lf:tdp>",
                ),
            )),
            "Data.GroupType" => Some((
                &["1", "1"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:DataCompositionGroupType</v8:Type></lf:tdp>",
                ),
            )),
            _ => None,
        };
    }
    if form_id.ends_with(CHANGE_STRUCTURE_UUID) {
        return match path {
            "Settings.UserSettings" => Some((
                &["1", "1"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:UserSettings</v8:Type></lf:tdp>",
                ),
            )),
            "Settings.UserSettings.Use" => Some((
                &["1", "1", "10000"],
                Some("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>"),
            )),
            "Settings.UserSettings.SettingPicture" => Some((
                &["1", "1", "10001"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Settings.UserSettings.Setting" => Some((
                &["1", "1", "10002"],
                Some(
                    "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>",
                ),
            )),
            "Settings.UserSettings.ComparisonType" => Some((
                &["1", "1", "10003"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionComparisonType</v8:Type></lf:tdp>",
                ),
            )),
            "Settings.UserSettings.ValuePicture" => Some((
                &["1", "1", "10004"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Settings.UserSettings.Value" => Some((&["1", "1", "10005"], None)),
            "Settings.UserSettings.EditInReportForm" => Some((
                &["1", "1", "10006"],
                Some("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>"),
            )),
            _ => None,
        };
    }
    if form_id.ends_with(COND_APPEARANCE_UUID) || form_id.ends_with(COND_APPEARANCE_85_UUID) {
        return match path {
            "Data.Fields" => Some((
                &["1", "0"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:AppearanceFields</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Fields.Use" => Some((
                &["1", "0", "10000"],
                Some("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>"),
            )),
            "Data.Fields.FieldPicture" => Some((
                &["1", "0", "10001"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Fields.Field" => Some((
                &["1", "0", "10002"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:Field</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Fields.AppearanceFieldsAvailableFields" => Some((
                &["1", "0", "0"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:AvailableFields</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Fields.AppearanceFieldsAvailableFields.FieldPicture" => Some((
                &["1", "0", "0", "10000"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Fields.AppearanceFieldsAvailableFields.Title" => Some((
                &["1", "0", "0", "10001"],
                Some(
                    "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>",
                ),
            )),
            "Data.Filter" => Some((
                &["1", "1"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:Filter</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.Use" => Some((
                &["1", "1", "10000"],
                Some("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>"),
            )),
            "Data.Filter.LeftValuePicture" => Some((
                &["1", "1", "10001"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.LeftValue" => Some((
                &["1", "1", "10002"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:Field</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.ComparisonType" => Some((
                &["1", "1", "10003"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionComparisonType</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.RightValuePicture" => Some((
                &["1", "1", "10004"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.RightValue" => Some((&["1", "1", "10005"], None)),
            "Data.Filter.FilterAvailableFields" => Some((
                &["1", "1", "0"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:AvailableFields</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.FilterAvailableFields.FieldPicture" => Some((
                &["1", "1", "0", "10000"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Filter.FilterAvailableFields.Title" => Some((
                &["1", "1", "0", "10001"],
                Some(
                    "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>",
                ),
            )),
            "Data.Appearance" => Some((
                &["1", "2"],
                Some(
                    "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:Appearance</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Appearance.Use" => Some((
                &["1", "2", "10000"],
                Some("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>"),
            )),
            "Data.Appearance.Parameter" => Some((
                &["1", "2", "10001"],
                Some(
                    "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>",
                ),
            )),
            "Data.Appearance.ValuePicture" => Some((
                &["1", "2", "10002"],
                Some(
                    "<lf:tdp><v8:Type xmlns:d7p1=\"http://v8.1c.ru/8.1/data/ui\">d7p1:Picture</v8:Type></lf:tdp>",
                ),
            )),
            "Data.Appearance.Value" => Some((&["1", "2", "10003"], None)),
            _ => None,
        };
    }
    None
}

pub(crate) fn dcs_dialog_titles(form_id: &str) -> Vec<(String, String)> {
    let pairs: &[(&str, &str)] = if form_id.ends_with(AVAILABLE_FIELDS_UUID)
        || form_id.ends_with(AVAILABLE_FIELDS_85_UUID)
    {
        &[
            ("SourceКартинкаПоля", "Картинка поля"),
            ("SourceЗаголовок", "Доступные поля"),
        ]
    } else if form_id.ends_with(CHANGE_STRUCTURE_UUID) {
        &[
            (
                "AllSettingsEditInReportForm",
                "Редактирование в форме отчета",
            ),
            ("AllSettingsUse", "Использование"),
            ("AllSettingsSettingPicture", "Картинка настройки"),
            ("AllSettingsSetting", "Настройка"),
            ("AllSettingsComparisonType", "Вид сравнения"),
            ("AllSettingsValuePicture", "Картинка значения"),
            ("AllSettingsValue", "Значение"),
            ("QuickSettingsИспользование", "Использование"),
            ("QuickSettingsКартинкаНастройки", "Картинка настройки"),
            ("QuickSettingsНастройка", "Настройка"),
            ("QuickSettingsВидСравнения", "Вид сравнения"),
            ("QuickSettingsКартинкаЗначения", "Картинка значения"),
            ("QuickSettingsЗначение", "Значение"),
            ("QuickSettingsUse", "Использование"),
            ("QuickSettingsSettingPicture", "Картинка настройки"),
            ("QuickSettingsSetting", "Настройка"),
            ("QuickSettingsComparisonType", "Вид сравнения"),
            ("QuickSettingsValuePicture", "Картинка значения"),
            ("QuickSettingsValue", "Значение"),
        ]
    } else if form_id.ends_with(COND_APPEARANCE_UUID) || form_id.ends_with(COND_APPEARANCE_85_UUID)
    {
        &[
            ("AppearanceИспользование", "Использование"),
            ("AppearanceПараметр", "Параметр"),
            ("AppearanceКартинкаЗначения", "Картинка значения"),
            ("AppearanceЗначение", "Значение"),
            ("AppearanceДата", "Дата"),
            ("AppearanceДатаНачала", "Дата начала"),
            ("AppearanceДатаОкончания", "Дата окончания"),
            ("FilterAvailableFieldsКартинкаПоля", "Картинка поля"),
            ("FilterAvailableFieldsЗаголовок", "Доступные поля"),
            ("FilterИспользование", "Использование"),
            ("FilterКартинкаЛевогоЗначения", "Картинка левого значения"),
            ("FilterЛевоеЗначение", "Поле"),
            ("FilterВидСравнения", "Вид сравнения"),
            ("FilterКартинкаПравогоЗначения", "Картинка правого значения"),
            ("FilterПравоеЗначение", "Значение"),
            ("FilterДата", "Дата"),
            ("FilterТипГруппы", "Тип группы"),
            ("FilterПрименение", "Применение"),
            ("FilterРежимОтображения", "Режим отображения"),
            ("FilterПредставление", "Представление"),
            (
                "AppearanceFieldsAvailableFieldsКартинкаПоля",
                "Картинка поля",
            ),
            ("AppearanceFieldsAvailableFieldsЗаголовок", "Доступные поля"),
            ("FieldsИспользование", "Использование"),
            ("FieldsКартинкаПоля", "Картинка поля"),
            ("FieldsПоле", "Оформляемые поля"),
        ]
    } else {
        &[]
    };
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

pub(crate) fn dcs_dialog_table_add_props(form_id: &str, table_name: &str) -> Option<&'static str> {
    if form_id.ends_with(AVAILABLE_FIELDS_UUID) || form_id.ends_with(AVAILABLE_FIELDS_85_UUID) {
        if table_name == "Source" {
            return Some(
                "<lf:addProps><lf:prop><lf:id>0</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:AvailableFieldUseRestrictions\"/></lf:prop></lf:addProps>",
            );
        }
    } else if form_id.ends_with(CHANGE_STRUCTURE_UUID) {
        return match table_name {
            "AllSettings" => Some(
                "<lf:addProps><lf:prop><lf:id>3</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:DataCompositionSettingsViewMode\">All</lf:val></lf:prop><lf:prop><lf:id>21</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:DataCompositionComplexSettingsViewMode\">Show</lf:val></lf:prop></lf:addProps>",
            ),
            "QuickSettings" => Some(
                "<lf:addProps><lf:prop><lf:id>3</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:DataCompositionSettingsViewMode\">QuickAccess</lf:val></lf:prop><lf:prop><lf:id>21</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:DataCompositionComplexSettingsViewMode\">Show</lf:val></lf:prop></lf:addProps>",
            ),
            _ => None,
        };
    } else if form_id.ends_with(COND_APPEARANCE_UUID) || form_id.ends_with(COND_APPEARANCE_85_UUID)
    {
        return match table_name {
            "Appearance" => Some(
                "<lf:addProps><lf:prop><lf:id>1</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:AvailableParameterUseRestrictions\"/></lf:prop></lf:addProps>",
            ),
            "FilterAvailableFields" | "AppearanceFieldsAvailableFields" => Some(
                "<lf:addProps><lf:prop><lf:id>0</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:AvailableFieldUseRestrictions\"/></lf:prop></lf:addProps>",
            ),
            "Filter" => Some(
                "<lf:addProps><lf:prop><lf:id>3</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xsi:type=\"dcsset:DataCompositionSettingsViewMode\">All</lf:val></lf:prop><lf:prop><lf:id>4</lf:id><lf:val xsi:type=\"xs:boolean\">false</lf:val></lf:prop></lf:addProps>",
            ),
            "Fields" => Some(
                "<lf:addProps><lf:prop><lf:id>19</lf:id><lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>",
            ),
            _ => None,
        };
    }
    None
}

struct AutofillTable<'a> {
    name: &'a str,
    id: i32,
    ids: &'a [&'a str],
    path: &'a str,
    kind: TableKind,
    change_row_set: bool,
    change_row_order: bool,
    excluded: &'static [&'static str],
    auto_fill: bool,
    commands: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TableKind {
    Appearance,
    AvailableFields,
    Filter,
    AppearanceFields,
    SelectedSettings,
}

const EXCLUDED_LIST_VIEWS: &[&str] = &[
    "01833a5a-6553-4c49-b445-095018107bb5",
    "05468165-f954-45a5-84f2-6641c51f9f23",
];
const EXCLUDED_WITH_PROPERTIES: &[&str] = &[
    "01833a5a-6553-4c49-b445-095018107bb5",
    "05468165-f954-45a5-84f2-6641c51f9f23",
    "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc",
    CMD_USER_SETTING_PROPERTIES,
];

const T_APPEARANCE: AutofillTable<'static> = AutofillTable {
    name: "Appearance",
    id: 10,
    ids: &["1", "2"],
    path: "DATA.APPEARANCE",
    kind: TableKind::Appearance,
    change_row_set: false,
    change_row_order: false,
    excluded: EXCLUDED_WITH_PROPERTIES,
    auto_fill: true,
    commands: true,
};
const T_FILTER_AVAILABLE: AutofillTable<'static> = AutofillTable {
    name: "FilterAvailableFields",
    id: 17,
    ids: &["1", "1", "0"],
    path: "DATA.FILTER.FILTERAVAILABLEFIELDS",
    kind: TableKind::AvailableFields,
    change_row_set: true,
    change_row_order: true,
    excluded: EXCLUDED_LIST_VIEWS,
    auto_fill: true,
    commands: true,
};
const T_FILTER: AutofillTable<'static> = AutofillTable {
    name: "Filter",
    id: 9,
    ids: &["1", "1"],
    path: "DATA.FILTER",
    kind: TableKind::Filter,
    change_row_set: true,
    change_row_order: true,
    excluded: EXCLUDED_WITH_PROPERTIES,
    auto_fill: true,
    commands: true,
};
const T_FIELDS_AVAILABLE: AutofillTable<'static> = AutofillTable {
    name: "AppearanceFieldsAvailableFields",
    id: 24,
    ids: &["1", "0", "0"],
    path: "DATA.FIELDS.APPEARANCEFIELDSAVAILABLEFIELDS",
    kind: TableKind::AvailableFields,
    change_row_set: true,
    change_row_order: true,
    excluded: EXCLUDED_LIST_VIEWS,
    auto_fill: true,
    commands: true,
};
const T_FIELDS: AutofillTable<'static> = AutofillTable {
    name: "Fields",
    id: 8,
    ids: &["1", "0"],
    path: "DATA.FIELDS",
    kind: TableKind::AppearanceFields,
    change_row_set: true,
    change_row_order: true,
    excluded: &[],
    auto_fill: true,
    commands: true,
};
const EXCLUDED_VIEWS: &[&str] = &[
    "01833a5a-6553-4c49-b445-095018107bb5",
    "05468165-f954-45a5-84f2-6641c51f9f23",
    "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc",
];
const T_ALL_SETTINGS: AutofillTable<'static> = AutofillTable {
    name: "AllSettings",
    id: 1,
    ids: &["1", "1"],
    path: "SETTINGS.USERSETTINGS",
    kind: TableKind::SelectedSettings,
    change_row_set: false,
    change_row_order: false,
    excluded: EXCLUDED_VIEWS,
    auto_fill: false,
    commands: true,
};
const T_QUICK_SETTINGS: AutofillTable<'static> = AutofillTable {
    name: "QuickSettings",
    id: 4,
    ids: &["1", "1"],
    path: "SETTINGS.USERSETTINGS",
    kind: TableKind::SelectedSettings,
    change_row_set: false,
    change_row_order: false,
    excluded: EXCLUDED_VIEWS,
    auto_fill: true,
    commands: true,
};

const T_SOURCE: AutofillTable<'static> = AutofillTable {
    name: "Source",
    id: 1,
    ids: &["1"],
    path: "SOURCE",
    kind: TableKind::AvailableFields,
    change_row_set: true,
    change_row_order: true,
    excluded: EXCLUDED_LIST_VIEWS,
    auto_fill: true,
    commands: false,
};

fn autofill_of(form: brace::Guid) -> &'static [AutofillTable<'static>] {
    let id = form.to_string();
    if id.eq_ignore_ascii_case(COND_APPEARANCE_UUID) {
        &[
            T_APPEARANCE,
            T_FILTER_AVAILABLE,
            T_FILTER,
            T_FIELDS_AVAILABLE,
            T_FIELDS,
        ]
    } else if id.eq_ignore_ascii_case(COND_APPEARANCE_85_UUID) {
        &[T_APPEARANCE, T_FILTER, T_FIELDS]
    } else if id.eq_ignore_ascii_case(CHANGE_STRUCTURE_UUID) {
        &[T_ALL_SETTINGS, T_QUICK_SETTINGS]
    } else if id.eq_ignore_ascii_case(AVAILABLE_FIELDS_UUID)
        || id.eq_ignore_ascii_case(AVAILABLE_FIELDS_85_UUID)
    {
        &[T_SOURCE]
    } else {
        &[]
    }
}

pub(crate) fn is_autofill_form(form: brace::Guid) -> bool {
    !autofill_of(form).is_empty()
}

pub(crate) fn is_autofill_table(form: brace::Guid, table: &str) -> bool {
    autofill_of(form)
        .iter()
        .any(|t| t.name == table && t.auto_fill)
}

const CMD_ADD: &str = "b0016a68-ec64-4e6d-b905-c71fd62efc4c";
const CMD_COPY: &str = "0ae4bea5-23be-42a7-b69e-97b11b29c453";
const CMD_CHANGE: &str = "b41f5bbc-ba5d-4888-8cd1-db246a371418";
const CMD_DELETE: &str = "8d772f97-c0ef-47c0-9cb0-efea28c61341";
const CMD_MOVE_UP: &str = "37740564-9e86-44a0-bea9-3f485a5a3f91";
const CMD_MOVE_DOWN: &str = "fa51b106-eae6-44c7-8054-76cbb3100603";
const CMD_CHECK_ALL: &str = "18248aa8-e621-4e19-a611-54fb8923644c";
const CMD_UNCHECK_ALL: &str = "5048cc44-702b-44e3-8445-9af75c02724d";
const CMD_TURN_USE_ON: &str = "eeec121e-c48c-42fa-8590-4c02d875ddb6";
const CMD_TURN_USE_OFF: &str = "d45eb10a-73c2-4cb4-9502-1892842aa22a";
const CMD_FIELD_AS_VALUE: &str = "d7e55d2e-bfea-4d80-b4ad-a1bb31ec2147";
const CMD_USER_SETTING_PROPERTIES: &str = "1f1e900a-8488-4159-81be-9704eb96906d";
const CMD_CHOOSE: &str = "d77e5787-b130-4355-8f8f-01ecec82f843";
const CMD_CHOOSE_ALL: &str = "15664824-eedc-4a92-9f6b-c89a2dead157";
const CMD_ADD_FILTER: &str = "fca750bc-4fb6-40e2-ae0f-e818939a32e7";
const CMD_ADD_FILTER_GROUP: &str = "a5fdef31-bbf0-4a9d-98aa-fd5fd8f1344a";
const CMD_ADD_MULTIPLE: &str = "6db04d66-8367-4b9d-a368-16742c09f654";
const CMD_GROUP_FILTER: &str = "4a817da0-5797-4e16-906f-02fb869e1873";
const CMD_UNGROUP: &str = "82b88a24-2856-484a-afd9-55a15bdf9785";
const CMD_SET_PRESENTATION: &str = "7d4db5ed-0981-4020-b3b8-886b7165ba05";
const CMD_DETAILS: &str = "e6900951-1a42-4397-bf00-cabb2cd7ad6d";

const IN_SUBMENU: Option<&str> = Some("InAdditionalSubmenu");
const IN_BAR: Option<&str> = Some("InCommandBar");
const IN_BAR_AND_SUBMENU: Option<&str> = Some("InCommandBarAndInAdditionalSubmenu");
const TEXT: Option<&str> = Some("Text");
const PICTURE: Option<&str> = Some("Picture");

enum Cmd {
    B(
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
    ),
    Dropped(&'static str, &'static str),
    G(&'static str, Option<&'static str>, bool, Vec<Cmd>),
}

fn b(name: &'static str, cmd: &'static str) -> Cmd {
    Cmd::B(name, cmd, None, None)
}

fn bl(name: &'static str, cmd: &'static str, location: Option<&'static str>) -> Cmd {
    Cmd::B(name, cmd, location, None)
}

fn b85(
    name: &'static str,
    cmd: &'static str,
    location: Option<&'static str>,
    repres: Option<&'static str>,
) -> Cmd {
    Cmd::B(name, cmd, location, repres)
}

fn g(name: &'static str, title: &'static str, items: Vec<Cmd>) -> Cmd {
    Cmd::G(name, Some(title), false, items)
}

fn other(items: Vec<Cmd>) -> Cmd {
    let mut items = items;
    items.push(Cmd::Dropped(
        "СвойстваЭлементаПользовательскойНастройки",
        CMD_USER_SETTING_PROPERTIES,
    ));
    g("Прочее", "Прочее", items)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Bar,
    Menu,
    Search,
}

fn taxi_commands(t: &AutofillTable, part: Part) -> Vec<Cmd> {
    let crs = t.change_row_set;
    let cro = t.change_row_order;
    let mut v = Vec::new();
    match (t.kind, part) {
        (TableKind::Appearance, Part::Menu | Part::Search) => {
            v.push(other(vec![b(
                "ИспользоватьВКачествеЗначенияПоле",
                CMD_FIELD_AS_VALUE,
            )]));
        }
        (TableKind::Appearance, Part::Bar) => {
            v.push(bl("Изменить", CMD_CHANGE, IN_SUBMENU));
            v.push(other(vec![b(
                "ИспользоватьВКачествеЗначенияПоле",
                CMD_FIELD_AS_VALUE,
            )]));
            v.push(bl("УстановитьФлажки", CMD_CHECK_ALL, IN_SUBMENU));
            v.push(bl("СнятьФлажки", CMD_UNCHECK_ALL, IN_SUBMENU));
        }
        (TableKind::AvailableFields, Part::Menu | Part::Search) => {
            v.push(b("Выбрать", CMD_CHOOSE));
        }
        (TableKind::AvailableFields, Part::Bar) => {
            v.push(b("Выбрать", CMD_CHOOSE));
            v.push(b("ВыбратьВсе", CMD_CHOOSE_ALL));
        }
        (TableKind::Filter, Part::Menu | Part::Search) => {
            if crs {
                v.push(b("ДобавитьЭлементОтбора", CMD_ADD_FILTER));
                v.push(g(
                    "Группировка",
                    "Группировка",
                    vec![
                        b("СгруппироватьЭлементыОтбора", CMD_GROUP_FILTER),
                        b("Разгруппировать", CMD_UNGROUP),
                    ],
                ));
                v.push(b("Удалить", CMD_DELETE));
            }
            v.push(other(vec![
                b("ИспользоватьВКачествеЗначенияПоле", CMD_FIELD_AS_VALUE),
                b("УстановитьПредставление", CMD_SET_PRESENTATION),
            ]));
        }
        (TableKind::Filter, Part::Bar) => {
            if crs {
                v.push(g(
                    "Добавить",
                    "Добавить",
                    vec![
                        b("ДобавитьЭлементОтбора", CMD_ADD_FILTER),
                        b("ДобавитьГруппуЭлементовОтбора", CMD_ADD_FILTER_GROUP),
                    ],
                ));
                v.push(g(
                    "Группировка",
                    "Группировка",
                    vec![
                        b("СгруппироватьЭлементыОтбора", CMD_GROUP_FILTER),
                        b("Разгруппировать", CMD_UNGROUP),
                    ],
                ));
                v.push(bl("Скопировать", CMD_COPY, IN_SUBMENU));
            }
            v.push(bl("Изменить", CMD_CHANGE, IN_SUBMENU));
            if crs {
                v.push(bl("Удалить", CMD_DELETE, IN_BAR_AND_SUBMENU));
            }
            if cro {
                v.push(move_group());
            }
            v.push(other(vec![
                b("ИспользоватьВКачествеЗначенияПоле", CMD_FIELD_AS_VALUE),
                b("Подробно", CMD_DETAILS),
                b("УстановитьПредставление", CMD_SET_PRESENTATION),
            ]));
            v.push(bl("УстановитьФлажки", CMD_CHECK_ALL, IN_SUBMENU));
            v.push(bl("СнятьФлажки", CMD_UNCHECK_ALL, IN_SUBMENU));
        }
        (TableKind::SelectedSettings, Part::Menu | Part::Search) => {
            v.push(b("ИспользоватьВКачествеЗначенияПоле", CMD_FIELD_AS_VALUE));
        }
        (TableKind::SelectedSettings, Part::Bar) => {
            v.push(bl("Изменить", CMD_CHANGE, IN_SUBMENU));
            v.push(b("ИспользоватьВКачествеЗначенияПоле", CMD_FIELD_AS_VALUE));
            v.push(bl("УстановитьФлажки", CMD_CHECK_ALL, IN_SUBMENU));
            v.push(bl("СнятьФлажки", CMD_UNCHECK_ALL, IN_SUBMENU));
        }
        (TableKind::AppearanceFields, Part::Menu | Part::Search) => {
            if crs {
                v.push(b("Добавить", CMD_ADD));
                v.push(b("Удалить", CMD_DELETE));
            }
        }
        (TableKind::AppearanceFields, Part::Bar) => {
            if crs {
                v.push(b("Добавить", CMD_ADD));
                v.push(bl("Скопировать", CMD_COPY, IN_SUBMENU));
            }
            v.push(bl("Изменить", CMD_CHANGE, IN_SUBMENU));
            if crs {
                v.push(bl("Удалить", CMD_DELETE, IN_BAR_AND_SUBMENU));
            }
            if cro {
                v.push(move_group());
            }
            v.push(bl("УстановитьФлажки", CMD_CHECK_ALL, IN_SUBMENU));
            v.push(bl("СнятьФлажки", CMD_UNCHECK_ALL, IN_SUBMENU));
        }
    }
    v
}

fn move_group() -> Cmd {
    Cmd::G(
        "Переместить",
        Some("Переместить"),
        true,
        vec![
            b("ПереместитьВверх", CMD_MOVE_UP),
            b("ПереместитьВниз", CMD_MOVE_DOWN),
        ],
    )
}

fn row_group(title: Option<&'static str>, items: Vec<Cmd>) -> Cmd {
    Cmd::G("ГруппаКомандСтрока", title, false, items)
}

const EDITING: Option<&str> = Some("Редактирование");

fn row_commands_85(t: &AutofillTable, selected: bool) -> Vec<Cmd> {
    let dropped = || {
        Cmd::Dropped(
            "СвойстваЭлементаПользовательскойНастройки",
            CMD_USER_SETTING_PROPERTIES,
        )
    };
    match (t.kind, selected) {
        (TableKind::Appearance, true) => vec![b85("Удалить", CMD_DELETE, IN_BAR, TEXT)],
        (TableKind::Appearance, false) => vec![
            b85("Удалить", CMD_DELETE, IN_SUBMENU, TEXT),
            b85(
                "ИспользоватьВКачествеЗначенияПоле",
                CMD_FIELD_AS_VALUE,
                IN_SUBMENU,
                TEXT,
            ),
            dropped(),
        ],
        (TableKind::Filter, true) => vec![
            b85(
                "СгруппироватьЭлементыОтбора",
                CMD_GROUP_FILTER,
                IN_BAR,
                TEXT,
            ),
            b85("Удалить", CMD_DELETE, IN_BAR, TEXT),
            b85("Скопировать", CMD_COPY, IN_SUBMENU, TEXT),
        ],
        (TableKind::Filter, false) => vec![
            b85("ПереместитьВверх", CMD_MOVE_UP, IN_BAR, PICTURE),
            b85("ПереместитьВниз", CMD_MOVE_DOWN, IN_BAR, PICTURE),
            b85("Скопировать", CMD_COPY, IN_SUBMENU, TEXT),
            b85("Удалить", CMD_DELETE, IN_SUBMENU, TEXT),
            b85(
                "УстановитьПредставление",
                CMD_SET_PRESENTATION,
                IN_SUBMENU,
                TEXT,
            ),
            b85("Разгруппировать", CMD_UNGROUP, IN_SUBMENU, TEXT),
            dropped(),
            b85(
                "ИспользоватьВКачествеЗначенияПоле",
                CMD_FIELD_AS_VALUE,
                IN_SUBMENU,
                TEXT,
            ),
        ],
        (TableKind::AppearanceFields, true) => vec![b85("Удалить", CMD_DELETE, IN_BAR, TEXT)],
        (TableKind::AppearanceFields, false) => vec![
            b85("ПереместитьВверх", CMD_MOVE_UP, IN_BAR, PICTURE),
            b85("ПереместитьВниз", CMD_MOVE_DOWN, IN_BAR, PICTURE),
            b85("Скопировать", CMD_COPY, IN_SUBMENU, TEXT),
            b85("Удалить", CMD_DELETE, IN_SUBMENU, TEXT),
        ],
        (TableKind::AvailableFields, _) => vec![b85("Выбрать", CMD_CHOOSE, IN_BAR, TEXT)],
        (TableKind::SelectedSettings, _) => Vec::new(),
    }
}

fn commands_85(t: &AutofillTable, part: Part) -> Vec<Cmd> {
    if t.kind == TableKind::AvailableFields {
        return taxi_commands(t, part);
    }
    match part {
        Part::Search => Vec::new(),
        Part::Menu => {
            let items = match t.kind {
                TableKind::Appearance => {
                    let mut v = Vec::new();
                    if t.change_row_set {
                        v.push(b85("Удалить", CMD_DELETE, IN_SUBMENU, TEXT));
                    }
                    v.push(b85(
                        "ИспользоватьВКачествеЗначенияПоле",
                        CMD_FIELD_AS_VALUE,
                        IN_SUBMENU,
                        TEXT,
                    ));
                    v.push(Cmd::Dropped(
                        "СвойстваЭлементаПользовательскойНастройки",
                        CMD_USER_SETTING_PROPERTIES,
                    ));
                    v
                }
                TableKind::Filter => vec![
                    b85("ПереместитьВверх", CMD_MOVE_UP, IN_BAR, PICTURE),
                    b85("ПереместитьВниз", CMD_MOVE_DOWN, IN_BAR, PICTURE),
                    b85("Скопировать", CMD_COPY, IN_SUBMENU, TEXT),
                    b85("Удалить", CMD_DELETE, IN_SUBMENU, TEXT),
                    b85(
                        "УстановитьПредставление",
                        CMD_SET_PRESENTATION,
                        IN_SUBMENU,
                        TEXT,
                    ),
                    b85("Разгруппировать", CMD_UNGROUP, IN_SUBMENU, TEXT),
                    Cmd::Dropped(
                        "СвойстваЭлементаПользовательскойНастройки",
                        CMD_USER_SETTING_PROPERTIES,
                    ),
                    b85(
                        "ИспользоватьВКачествеЗначенияПоле",
                        CMD_FIELD_AS_VALUE,
                        IN_SUBMENU,
                        TEXT,
                    ),
                ],
                _ => vec![
                    b85("ПереместитьВверх", CMD_MOVE_UP, IN_BAR, PICTURE),
                    b85("ПереместитьВниз", CMD_MOVE_DOWN, IN_BAR, PICTURE),
                    b85("Скопировать", CMD_COPY, IN_SUBMENU, TEXT),
                    b85("Удалить", CMD_DELETE, IN_SUBMENU, TEXT),
                ],
            };
            vec![row_group(None, items)]
        }
        Part::Bar => {
            let table = match t.kind {
                TableKind::Appearance => vec![
                    b85("ВключитьИспользование", CMD_TURN_USE_ON, IN_BAR, TEXT),
                    b85("ВыключитьИспользование", CMD_TURN_USE_OFF, IN_BAR, TEXT),
                ],
                TableKind::Filter => vec![
                    g(
                        "Добавить",
                        "Добавить",
                        vec![
                            b85("ДобавитьЭлементОтбора", CMD_ADD_FILTER, IN_BAR, TEXT),
                            b85(
                                "ДобавитьГруппуЭлементовОтбора",
                                CMD_ADD_FILTER_GROUP,
                                IN_BAR,
                                TEXT,
                            ),
                            b85("ДобавитьНесколько", CMD_ADD_MULTIPLE, IN_BAR, TEXT),
                        ],
                    ),
                    b85("ВключитьИспользование", CMD_TURN_USE_ON, IN_SUBMENU, TEXT),
                    b85("ВыключитьИспользование", CMD_TURN_USE_OFF, IN_SUBMENU, TEXT),
                    b85("Подробно", CMD_DETAILS, IN_SUBMENU, TEXT),
                ],
                _ => vec![
                    b85("Добавить", CMD_ADD, IN_BAR, TEXT),
                    b85("ВключитьИспользование", CMD_TURN_USE_ON, IN_SUBMENU, TEXT),
                    b85("ВыключитьИспользование", CMD_TURN_USE_OFF, IN_SUBMENU, TEXT),
                ],
            };
            vec![
                Cmd::G("ГруппаКомандТаблица", None, false, table),
                row_group(EDITING, row_commands_85(t, true)),
                row_group(EDITING, row_commands_85(t, false)),
            ]
        }
    }
}

fn unique(taken: &mut std::collections::BTreeSet<String>, name: String) -> String {
    let mut out = name.clone();
    let mut n = 0;
    while taken.contains(&out) {
        n += 1;
        out = format!("{name}{n}");
    }
    taken.insert(out.clone());
    out
}

fn auto_items(
    t: &AutofillTable,
    prefix: &str,
    cmds: Vec<Cmd>,
    taken: &mut std::collections::BTreeSet<String>,
) -> Vec<super::autoitems::AutoItem> {
    use super::autoitems::AutoItem;
    cmds.into_iter()
        .map(|c| match c {
            Cmd::B(name, cmd, location, repres) => {
                let mut a = AutoItem::button(unique(taken, format!("{prefix}{name}")), "");
                a.command = Some(format!("{}:{cmd}", t.id));
                a.location = location;
                a.repres = repres;
                a
            }
            Cmd::Dropped(name, cmd) => {
                let mut a = AutoItem::button(unique(taken, format!("{prefix}{name}")), "");
                a.command = Some(format!("{}:{cmd}", t.id));
                a.hidden = true;
                a
            }
            Cmd::G(name, title, compact, items) => {
                let name = unique(taken, format!("{prefix}{name}"));
                let children = auto_items(t, prefix, items, taken);
                let mut a = AutoItem::group(name, "ButtonGroup", title.unwrap_or(""), children);
                a.untitled = title.is_none();
                a.compact = compact;
                a
            }
        })
        .collect()
}

pub(crate) fn autofill_tables(
    form: brace::Guid,
    v85: bool,
) -> Vec<(String, super::autoitems::TableItems)> {
    let mut taken = std::collections::BTreeSet::new();
    autofill_of(form)
        .iter()
        .map(|t| {
            if v85 && t.kind == TableKind::SelectedSettings {
                return (t.name.to_string(), super::autoitems::TableItems::default());
            }
            let of = |part| {
                if !t.commands {
                    Vec::new()
                } else if v85 {
                    commands_85(t, part)
                } else {
                    taxi_commands(t, part)
                }
            };
            let menu_prefix = format!("{}КонтекстноеМеню", t.name);
            let context_menu = auto_items(t, &menu_prefix, of(Part::Menu), &mut taken);
            let bar = auto_items(t, t.name, of(Part::Bar), &mut taken);
            let search_control = auto_items(t, t.name, of(Part::Search), &mut taken);
            let mut excluded = t.excluded.to_vec();
            excluded.sort_unstable();
            (
                t.name.to_string(),
                super::autoitems::TableItems {
                    context_menu,
                    bar,
                    search_control,
                    excluded,
                    ..Default::default()
                },
            )
        })
        .collect()
}

pub(crate) fn user_settings_titles(table: &str) -> impl Iterator<Item = (String, String)> {
    [
        ("Использование", "Use", "Использование"),
        ("КартинкаНастройки", "SettingPicture", "Картинка настройки"),
        ("Настройка", "Setting", "Настройка"),
        ("ВидСравнения", "ComparisonType", "Вид сравнения"),
        ("КартинкаЗначения", "ValuePicture", "Картинка значения"),
        ("Значение", "Value", "Значение"),
        (
            "РедактированиеВФормеОтчета",
            "EditInReportForm",
            "Редактирование в форме отчета",
        ),
    ]
    .into_iter()
    .flat_map(move |(ru, en, title)| {
        [
            (format!("{table}{ru}"), title.to_string()),
            (format!("{table}{en}"), title.to_string()),
        ]
    })
}

pub(crate) struct UserSettingsTable {
    pub(crate) name: String,
    pub(crate) id: i32,
    pub(crate) ids: Vec<String>,
    pub(crate) path: String,
}

impl UserSettingsTable {
    fn with<R>(&self, f: impl FnOnce(&AutofillTable) -> R) -> R {
        let ids: Vec<&str> = self.ids.iter().map(String::as_str).collect();
        f(&AutofillTable {
            name: &self.name,
            id: self.id,
            ids: &ids,
            path: &self.path,
            excluded: &[],
            ..T_QUICK_SETTINGS
        })
    }

    pub(crate) fn items(
        &self,
        taken: &mut std::collections::BTreeSet<String>,
    ) -> super::autoitems::TableItems {
        self.with(|t| {
            let menu = format!("{}КонтекстноеМеню", t.name);
            super::autoitems::TableItems {
                context_menu: auto_items(t, &menu, taxi_commands(t, Part::Menu), taken),
                bar: auto_items(t, t.name, taxi_commands(t, Part::Bar), taken),
                search_control: auto_items(t, t.name, taxi_commands(t, Part::Search), taken),
                ..Default::default()
            }
        })
    }

    pub(crate) fn write_columns(
        &self,
        out: &mut String,
        next_id: &std::cell::Cell<i32>,
        depth: usize,
        names: ColNames,
    ) {
        self.with(|t| write_columns(out, t, next_id, depth, false, names));
    }
}

#[derive(Clone, Copy)]
enum ColType {
    Boolean,
    Text,
    Picture,
    DateTime,
    Any,
    Set(&'static str),
    Core(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    Default,
    Directly,
    OnInput,
}

struct Col {
    name: &'static str,
    parent: Option<usize>,
    kind: ColKind,
}

enum ColKind {
    Group(&'static str, Option<&'static str>),
    Field(FieldCol),
}

#[derive(Clone, Copy)]
struct FieldCol {
    kind: &'static str,
    data: (&'static str, &'static str),
    ty: ColType,
    edit: Edit,
    use_check: Option<bool>,
    no_header: bool,
    width: Option<(u32, Option<bool>, Option<u32>)>,
    folders_and_items: bool,
    empty_multiple: bool,
    def_item: bool,
    user_hidden: bool,
}

const fn field(kind: &'static str, data: (&'static str, &'static str), ty: ColType) -> FieldCol {
    FieldCol {
        kind,
        data,
        ty,
        edit: Edit::Default,
        use_check: None,
        no_header: false,
        width: None,
        folders_and_items: false,
        empty_multiple: false,
        def_item: false,
        user_hidden: false,
    }
}

const fn directly(f: FieldCol) -> FieldCol {
    FieldCol {
        edit: Edit::Directly,
        ..f
    }
}

const fn on_input(f: FieldCol) -> FieldCol {
    FieldCol {
        edit: Edit::OnInput,
        ..f
    }
}

const fn sized(f: FieldCol, w: u32, stretch: bool) -> FieldCol {
    FieldCol {
        width: Some((w, Some(stretch), None)),
        ..f
    }
}

const fn picture_col(data: (&'static str, &'static str)) -> FieldCol {
    FieldCol {
        no_header: true,
        ..field("PictureField", data, ColType::Picture)
    }
}

const fn use_col(titled_85: bool) -> FieldCol {
    FieldCol {
        edit: Edit::Directly,
        use_check: Some(titled_85),
        ..field("CheckBoxField", ("10000", "USE"), ColType::Boolean)
    }
}

fn col(name: &'static str, parent: Option<usize>, f: FieldCol) -> Col {
    Col {
        name,
        parent,
        kind: ColKind::Field(f),
    }
}

fn group_col(
    name: &'static str,
    parent: Option<usize>,
    title: &'static str,
    grouping: Option<&'static str>,
) -> Col {
    Col {
        name,
        parent,
        kind: ColKind::Group(title, grouping),
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ColNames {
    english: bool,
    before_8_2_15: bool,
}

impl ColNames {
    pub(crate) fn of(cfg: &md_model::Configuration) -> Self {
        let text = |name: &str| {
            cfg.props
                .iter()
                .find(|p| p.name == name)
                .and_then(|p| match &p.value {
                    md_model::Value::Text(t) => Some(t.as_str()),
                    _ => None,
                })
        };
        let digits: Vec<u32> = text("CompatibilityMode")
            .unwrap_or_default()
            .trim_start_matches("Version")
            .split('_')
            .filter_map(|p| p.parse().ok())
            .collect();
        Self {
            english: text("ScriptVariant") == Some("English"),
            before_8_2_15: !digits.is_empty() && digits.as_slice() < [8, 2, 15].as_slice(),
        }
    }

    fn pick(self, ru: &'static str, en: &'static str) -> &'static str {
        if self.english { en } else { ru }
    }
}

fn columns_of(kind: TableKind, names: ColNames) -> Vec<Col> {
    const DATE: ColType = ColType::DateTime;
    let n = |ru, en| names.pick(ru, en);
    match kind {
        TableKind::SelectedSettings => {
            let old = names.before_8_2_15;
            vec![
                col(n("Использование", "Use"), None, use_col(true)),
                group_col(
                    if old {
                        n("ГруппаКолонок", "ColumnGroup")
                    } else {
                        n("ГруппаКолонокНастройки", "ColumnGroupSettings")
                    },
                    None,
                    if old { "" } else { "Настройки" },
                    Some("InCell"),
                ),
                col(
                    n("КартинкаНастройки", "SettingPicture"),
                    Some(1),
                    picture_col(("10001", "SETTINGPICTURE")),
                ),
                col(
                    n("Настройка", "Setting"),
                    Some(1),
                    sized(
                        field("InputField", ("10002", "SETTING"), ColType::Text),
                        15,
                        true,
                    ),
                ),
                col(
                    n("ВидСравнения", "ComparisonType"),
                    None,
                    directly(field(
                        "InputField",
                        ("10003", "COMPARISONTYPE"),
                        ColType::Set("DataCompositionComparisonType"),
                    )),
                ),
                group_col(
                    if old {
                        n("ГруппаКолонок1", "ColumnGroup1")
                    } else {
                        n("ГруппаКолонокЗначения", "ColumnGroupValues")
                    },
                    None,
                    if old { "" } else { "Значения" },
                    Some("InCell"),
                ),
                col(
                    n("КартинкаЗначения", "ValuePicture"),
                    Some(5),
                    picture_col(("10004", "VALUEPICTURE")),
                ),
                col(
                    n("Значение", "Value"),
                    Some(5),
                    FieldCol {
                        def_item: true,
                        folders_and_items: true,
                        ..directly(sized(
                            field("InputField", ("10005", "VALUE"), ColType::Any),
                            15,
                            true,
                        ))
                    },
                ),
                col(
                    n("РедактированиеВФормеОтчета", "EditInReportForm"),
                    None,
                    FieldCol {
                        user_hidden: true,
                        ..directly(field(
                            "CheckBoxField",
                            ("10006", "EDITINREPORTFORM"),
                            ColType::Boolean,
                        ))
                    },
                ),
            ]
        }
        TableKind::Appearance => vec![
            col("Использование", None, use_col(false)),
            group_col(
                "ГруппаКолонокПараметрИЗначениеПериода",
                None,
                "Параметр и период",
                None,
            ),
            group_col(
                "ГруппаКолонокПараметр",
                Some(1),
                "Параметр",
                Some("Horizontal"),
            ),
            group_col(
                "ГруппаКолонокЗначениеПериода",
                Some(1),
                "Период",
                Some("Horizontal"),
            ),
            col(
                "Параметр",
                Some(2),
                FieldCol {
                    width: Some((30, Some(false), Some(25))),
                    ..field("InputField", ("10001", "PARAMETER"), ColType::Text)
                },
            ),
            group_col(
                "ГруппаКолонокЗначениеПараметра",
                Some(2),
                "Значение",
                Some("InCell"),
            ),
            col(
                "КартинкаЗначения",
                Some(5),
                picture_col(("10002", "VALUEPICTURE")),
            ),
            col(
                "Значение",
                Some(5),
                FieldCol {
                    folders_and_items: true,
                    ..on_input(sized(
                        field("InputField", ("10003", "VALUE"), ColType::Any),
                        15,
                        true,
                    ))
                },
            ),
            col(
                "Дата",
                Some(2),
                on_input(field("InputField", ("10004", "DATE"), DATE)),
            ),
            col(
                "ДатаНачала",
                Some(3),
                on_input(field("InputField", ("10005", "STARTDATE"), DATE)),
            ),
            col(
                "ДатаОкончания",
                Some(3),
                on_input(field("InputField", ("10006", "ENDDATE"), DATE)),
            ),
        ],
        TableKind::AvailableFields => vec![
            group_col(
                "ГруппаКолонокДоступноеПоле",
                None,
                "Доступное поле",
                Some("InCell"),
            ),
            col(
                "КартинкаПоля",
                Some(0),
                FieldCol {
                    no_header: true,
                    ..sized(
                        field("InputField", ("10000", "FIELDPICTURE"), ColType::Picture),
                        58,
                        true,
                    )
                },
            ),
            col(
                "Заголовок",
                Some(0),
                field("InputField", ("10001", "TITLE"), ColType::Text),
            ),
        ],
        TableKind::Filter => vec![
            col("Использование", None, use_col(true)),
            group_col("ГруппаКолонокОтбор", None, "Отбор", None),
            group_col("ГруппаКолонокПрименение", None, "Применение", None),
            col(
                "Представление",
                None,
                on_input(field(
                    "InputField",
                    ("10010", "PRESENTATION"),
                    ColType::Text,
                )),
            ),
            group_col(
                "ГруппаКолонокОсновныеЭлементыОтбора",
                Some(1),
                "Основные элементы отбора",
                Some("Horizontal"),
            ),
            col(
                "ТипГруппы",
                Some(1),
                on_input(field(
                    "InputField",
                    ("10007", "GROUPTYPE"),
                    ColType::Set("DataCompositionFilterItemsGroupType"),
                )),
            ),
            group_col(
                "ГруппаКолонокЛевоеЗначение",
                Some(4),
                "Левое значение",
                Some("InCell"),
            ),
            col(
                "КартинкаЛевогоЗначения",
                Some(6),
                picture_col(("10001", "LEFTVALUEPICTURE")),
            ),
            col(
                "ЛевоеЗначение",
                Some(6),
                on_input(sized(
                    field("InputField", ("10002", "LEFTVALUE"), ColType::Core("Field")),
                    10,
                    true,
                )),
            ),
            col(
                "ВидСравнения",
                Some(4),
                on_input(sized(
                    field(
                        "InputField",
                        ("10003", "COMPARISONTYPE"),
                        ColType::Set("DataCompositionComparisonType"),
                    ),
                    5,
                    true,
                )),
            ),
            group_col(
                "ГруппаКолонокПравоеЗначение",
                Some(4),
                "Правое значение",
                Some("InCell"),
            ),
            col(
                "КартинкаПравогоЗначения",
                Some(10),
                picture_col(("10004", "RIGHTVALUEPICTURE")),
            ),
            col(
                "ПравоеЗначение",
                Some(10),
                FieldCol {
                    folders_and_items: true,
                    empty_multiple: true,
                    ..on_input(sized(
                        field("InputField", ("10005", "RIGHTVALUE"), ColType::Any),
                        10,
                        true,
                    ))
                },
            ),
            col(
                "Дата",
                Some(4),
                on_input(sized(
                    field("InputField", ("10006", "DATE"), DATE),
                    10,
                    true,
                )),
            ),
            col(
                "Применение",
                Some(2),
                on_input(sized(
                    field(
                        "InputField",
                        ("10008", "APPLICATION"),
                        ColType::Set("DataCompositionFilterApplicationType"),
                    ),
                    5,
                    true,
                )),
            ),
            col(
                "РежимОтображения",
                Some(2),
                on_input(sized(
                    field(
                        "InputField",
                        ("10009", "VIEWMODE"),
                        ColType::Set("DataCompositionSettingsItemViewMode"),
                    ),
                    5,
                    true,
                )),
            ),
        ],
        TableKind::AppearanceFields => vec![
            col("Использование", None, use_col(true)),
            group_col("ГруппаКолонокПоле", None, "Поле", Some("InCell")),
            col(
                "КартинкаПоля",
                Some(1),
                picture_col(("10001", "FIELDPICTURE")),
            ),
            col(
                "Поле",
                Some(1),
                on_input(field(
                    "InputField",
                    ("10002", "FIELD"),
                    ColType::Core("Field"),
                )),
            ),
        ],
    }
}

fn write_col_type(out: &mut String, ty: ColType, depth: usize) {
    let n = depth + 2;
    match ty {
        ColType::Any => {}
        ColType::Boolean => out.push_str("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>"),
        ColType::Text => out.push_str(
            "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>",
        ),
        ColType::Picture => out.push_str(&format!(
            "<lf:tdp><v8:Type xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\">d{n}p1:Picture</v8:Type></lf:tdp>"
        )),
        ColType::DateTime => out.push_str(
            "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime\
</v8:DateFractions></v8:DateQualifiers></lf:tdp>",
        ),
        ColType::Set(t) => out.push_str(&format!(
            "<lf:tdp><v8:Type xmlns:dcsset=\"{NS_DCS_SETTINGS}\">dcsset:{t}</v8:Type></lf:tdp>"
        )),
        ColType::Core(t) => out.push_str(&format!(
            "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:{t}</v8:Type></lf:tdp>"
        )),
    }
}

fn write_col(
    out: &mut String,
    t: &AutofillTable,
    cols: &[Col],
    ids: &[i32],
    i: usize,
    depth: usize,
    v85: bool,
) {
    let c = &cols[i];
    let id = ids[i];
    let mut name = String::from(t.name);
    name.push_str(c.name);
    match &c.kind {
        ColKind::Group(title, grouping) => {
            out.push_str(&format!("<lf:group id=\"{id}\" name=\""));
            escape(&name, out);
            out.push_str("\" org=\"AutoGenerated\" kind=\"ColumnGroup\">");
            if !title.is_empty() {
                out.push_str("<lf:title>");
                escape(title, out);
                out.push_str("</lf:title>");
            }
            ext_tooltip(out, id + 1, &name);
            if let Some(gr) = grouping {
                out.push_str(&format!("<lf:columnsData grouping=\"{gr}\"/>"));
            }
            for j in (0..cols.len()).filter(|j| cols[*j].parent == Some(i)) {
                write_col(out, t, cols, ids, j, depth + 1, v85);
            }
            out.push_str("</lf:group>");
        }
        ColKind::Field(f) => {
            out.push_str(&format!("<lf:field id=\"{id}\" name=\""));
            escape(&name, out);
            out.push_str(&format!("\" org=\"AutoGenerated\" kind=\"{}\"", f.kind));
            let titled = v85 && f.use_check == Some(true);
            if f.use_check.is_some() && !titled {
                out.push_str(" titleLocation=\"None\"");
            }
            if f.no_header {
                out.push_str(" showInHeader=\"false\" showInFooter=\"false\"");
            }
            if f.def_item {
                out.push_str(" defItem=\"true\"");
            }
            if f.user_hidden {
                out.push_str(" userVisible=\"false\"");
            }
            match f.edit {
                Edit::Default => {}
                Edit::Directly => out.push_str(" columnEditMode=\"Directly\""),
                Edit::OnInput if v85 => out.push_str(" columnEditMode=\"Auto\""),
                Edit::OnInput => out.push_str(" columnEditMode=\"EnterOnInput\""),
            }
            out.push_str(" clearEvents=\"true\"><lf:prop>");
            for p in t.ids.iter().copied().chain(std::iter::once(f.data.0)) {
                out.push_str(&format!("<lf:id>{p}</lf:id>"));
            }
            out.push_str(&format!(
                "</lf:prop><lf:propName>{}.{}</lf:propName>",
                t.path, f.data.1
            ));
            write_col_type(out, f.ty, depth);
            if titled {
                out.push_str("<lf:title>Вкл</lf:title>");
            }
            out.push_str(&format!(
                "<lf:predefined><lf:contextMenuRef id=\"{}\" name=\"",
                id + 1
            ));
            escape(&name, out);
            out.push_str("КонтекстноеМеню\"/></lf:predefined>");
            ext_tooltip(out, id + 2, &name);
            let mut input = String::new();
            if let Some((w, stretch, w85)) = f.width {
                let w = if v85 { w85.unwrap_or(w) } else { w };
                input.push_str(&format!(" width=\"{w}\""));
                if let Some(s) = stretch.filter(|_| !(v85 && w85.is_some())) {
                    input.push_str(&format!(" horStretch=\"{s}\""));
                }
            }
            if f.folders_and_items {
                input.push_str(" choice=\"FoldersAndItems\"");
            }
            if f.empty_multiple {
                input.push_str(" allowInputEmptyMultipleValues=\"true\"");
            }
            if !input.is_empty() {
                out.push_str(&format!("<lf:inputData{input} clearEvents=\"true\"/>"));
            }
            out.push_str("</lf:field>");
        }
    }
}

fn ext_tooltip(out: &mut String, id: i32, name: &str) {
    out.push_str(&format!(
        "<lf:predefined><lf:extTooltipRef id=\"{id}\" name=\""
    ));
    escape(name, out);
    out.push_str("РасширеннаяПодсказка\"/></lf:predefined>");
}

pub(crate) fn write_autofill_columns(
    out: &mut String,
    form: brace::Guid,
    table: &str,
    next_id: &std::cell::Cell<i32>,
    depth: usize,
    v85: bool,
    names: ColNames,
) {
    let Some(t) = autofill_of(form)
        .iter()
        .find(|t| t.name == table && t.auto_fill)
    else {
        return;
    };
    write_columns(out, t, next_id, depth, v85, names);
}

fn write_columns(
    out: &mut String,
    t: &AutofillTable,
    next_id: &std::cell::Cell<i32>,
    depth: usize,
    v85: bool,
    names: ColNames,
) {
    let cols = columns_of(t.kind, names);
    let mut ids = Vec::with_capacity(cols.len());
    let mut next = next_id.get();
    for c in &cols {
        ids.push(next);
        next += match c.kind {
            ColKind::Group(..) => 2,
            ColKind::Field(_) => 4,
        };
    }
    next_id.set(next);
    for i in (0..cols.len()).filter(|i| cols[*i].parent.is_none()) {
        write_col(out, t, &cols, &ids, i, depth + 1, v85);
    }
}

const AVAILABLE_FIELDS_MOD: &str = "\
&AtClient
Procedure Select(Command)
\tIf CheckValue() Then
\t\tClose(1);
\tEndIf;
EndProcedure

&AtClient
Procedure OnOpen(Cancel)
\tIf Target <> Undefined And String(Target) <> \"\" Then
\t\tFound = Source.FindField(Target);
\t\tIf Found <> Undefined Then
\t\t\tItems.Source.CurrentRow = Source.GetIDByObject(Found);
\t\tEndIf;
\tEndIf;
EndProcedure

&AtClient
Function CheckValue()
\tRow = Items.Source.CurrentRow;
\tIf Row = Undefined Then
\t\tReturn False;
\tEndIf;
\tObj = Source.GetObjectByID(Row);
\tIf Obj = Undefined Or Obj.Folder Then
\t\tReturn False;
\tEndIf;
\tTarget = New DataCompositionField(Obj.Field);
\tReturn True;
EndFunction

&AtClient
Procedure SourceValueChoice(Item, SelectedRow, Field, StandardProcessing)
\tIf CheckValue() Then
\t\tClose(1);
\tEndIf;
EndProcedure
";

const AVAILABLE_FIELDS_85_MOD: &str = "\
&AtClient
Procedure Select(Command)
\tIf MultipleChoice Then
\t\tTargetsArray = New Array;
\t\tFor Each Row In Items.Source.SelectedRows Do
\t\t\tObj = Source.GetObjectByID(Row);
\t\t\tIf Obj <> Undefined And Not Obj.Folder Then
\t\t\t\tTargetsArray.Add(New DataCompositionField(Obj.Field));
\t\t\tEndIf;
\t\tEndDo;
\t\tIf TargetsArray.Count() > 0 Then
\t\t\tClose(1);
\t\tEndIf;
\tElse
\t\tIf CheckValue() Then
\t\t\tClose(1);
\t\tEndIf;
\tEndIf;
EndProcedure

&AtClient
Procedure OnOpen(Cancel)
\tIf Not MultipleChoice And Target <> Undefined And String(Target) <> \"\" Then
\t\tFound = Source.FindField(Target);
\t\tIf Found <> Undefined Then
\t\t\tItems.Source.CurrentRow = Source.GetIDByObject(Found);
\t\tEndIf;
\tEndIf;
EndProcedure

&AtClient
Function CheckValue()
\tRow = Items.Source.CurrentRow;
\tIf Row = Undefined Then
\t\tReturn False;
\tEndIf;
\tObj = Source.GetObjectByID(Row);
\tIf Obj = Undefined Or Obj.Folder Then
\t\tReturn False;
\tEndIf;
\tTarget = New DataCompositionField(Obj.Field);
\tReturn True;
EndFunction

&AtClient
Procedure SourceValueChoice(Item, SelectedRow, Field, StandardProcessing)
\tIf Not MultipleChoice And CheckValue() Then
\t\tClose(1);
\tEndIf;
EndProcedure

&AtClient
Procedure SourceOnChangeSelectedRowsSetEvent(Item)
\tIf MultipleChoice Then
\t\tCount = Items.Source.SelectedRows.Count();
\t\tItems.Select.Enabled = (Count > 0);
\t\tIf Count > 0 Then
\t\t\tItems.Select.Title = OkButtonTitle + \" (\" + String(Count) + \")\";
\t\tElse
\t\t\tItems.Select.Title = OkButtonTitle;
\t\tEndIf;
\tEndIf;
EndProcedure
";

const GROUP_FIELDS_ITEM_MOD: &str = "\
&AtClient
Procedure OK(Command)
\tClose(1);
EndProcedure
";

const CHANGE_STRUCTURE_MOD: &str = "\
&AtClient
Function FindSettingObject(SettingID)
\tObj = Settings.UserSettings.GetObjectByID(SettingID);
\tIf Obj = Undefined Then
\t\tObj = Settings.UserSettings.AdditionalSettings.GetObjectByID(SettingID);
\tEndIf;
\tReturn Obj;
EndFunction

&AtClient
Procedure SetViewModeForRows(Rows, Mode)
\tFor Each SettingID In Rows Do
\t\tObj = FindSettingObject(SettingID);
\t\tIf Obj <> Undefined Then
\t\t\tObj.ViewMode = Mode;
\t\tEndIf;
\tEndDo;
EndProcedure

&AtClient
Procedure SwitchSetting(SettingID)
\tObj = FindSettingObject(SettingID);
\tIf Obj = Undefined Then
\t\tReturn;
\tEndIf;
\tMode = Obj.ViewMode;
\tIf Mode = DataCompositionSettingsItemViewMode.Auto Then
\t\tMainItems = Settings.UserSettings.GetMainSettingsByUserSettingID(SettingID);
\t\tIf MainItems.Count() > 0 Then
\t\t\tMode = MainItems[0].ViewMode;
\t\tEndIf;
\tEndIf;
\tIf Mode = DataCompositionSettingsItemViewMode.QuickAccess Then
\t\tObj.ViewMode = DataCompositionSettingsItemViewMode.Normal;
\tElse
\t\tObj.ViewMode = DataCompositionSettingsItemViewMode.QuickAccess;
\tEndIf;
EndProcedure

&AtClient
Procedure Add(Command)
\tSetViewModeForRows(Items.AllSettings.SelectedRows, DataCompositionSettingsItemViewMode.QuickAccess);
EndProcedure

&AtClient
Procedure Remove(Command)
\tSetViewModeForRows(Items.QuickSettings.SelectedRows, DataCompositionSettingsItemViewMode.Normal);
EndProcedure

&AtClient
Procedure AddAll(Command)
\tFor Each Item In Settings.UserSettings.Items Do
\t\tItem.ViewMode = DataCompositionSettingsItemViewMode.QuickAccess;
\tEndDo;
\tFor Each Item In Settings.UserSettings.AdditionalSettings.Items Do
\t\tItem.ViewMode = DataCompositionSettingsItemViewMode.QuickAccess;
\tEndDo;
EndProcedure

&AtClient
Procedure RemoveAll(Command)
\tFor Each Item In Settings.UserSettings.Items Do
\t\tItem.ViewMode = DataCompositionSettingsItemViewMode.Normal;
\tEndDo;
\tFor Each Item In Settings.UserSettings.AdditionalSettings.Items Do
\t\tItem.ViewMode = DataCompositionSettingsItemViewMode.Normal;
\tEndDo;
EndProcedure

&AtClient
Procedure Default(Command)
\tFor Each Item In Settings.UserSettings.Items Do
\t\tItem.ViewMode = DataCompositionSettingsItemViewMode.Auto;
\tEndDo;
\tFor Each Item In Settings.UserSettings.AdditionalSettings.Items Do
\t\tItem.ViewMode = DataCompositionSettingsItemViewMode.Auto;
\tEndDo;
EndProcedure

&AtClient
Procedure AllSettingsSelection(Item, SelectedRow, Field, StandardProcessing)
\tSetViewModeForRows(Items.AllSettings.SelectedRows, DataCompositionSettingsItemViewMode.QuickAccess);
EndProcedure

&AtClient
Procedure AllSettingsSelectionSwitch(Item, SelectedRow, Field, StandardProcessing)
\tSwitchSetting(SelectedRow);
EndProcedure

&AtClient
Procedure QuickSettingsSelection(Item, SelectedRow, Field, StandardProcessing)
\tSetViewModeForRows(Items.QuickSettings.SelectedRows, DataCompositionSettingsItemViewMode.Normal);
EndProcedure

&AtClient
Procedure AllSettingsEditInReportFormOnChange(Item)
\tSwitchSetting(Items.AllSettings.CurrentRow);
EndProcedure

&AtClient
Procedure AllSettingsDragStart(Item, DragParameters, Perform)
EndProcedure

&AtClient
Procedure AllSettingsDragCheck(Item, DragParameters, StandardProcessing, Row, Field)
EndProcedure

&AtClient
Procedure AllSettingsDrag(Item, DragParameters, StandardProcessing, Row, Field)
\tSetViewModeForRows(Items.QuickSettings.SelectedRows, DataCompositionSettingsItemViewMode.Normal);
EndProcedure

&AtClient
Procedure QuickSettingsDragStart(Item, DragParameters, Perform)
EndProcedure

&AtClient
Procedure QuickSettingsDragCheck(Item, DragParameters, StandardProcessing, Row, Field)
EndProcedure

&AtClient
Procedure QuickSettingsDrag(Item, DragParameters, StandardProcessing, Row, Field)
\tSetViewModeForRows(Items.AllSettings.SelectedRows, DataCompositionSettingsItemViewMode.QuickAccess);
EndProcedure
";

const COND_APPEARANCE_MOD: &str = "\
&AtClient
Procedure OK(Command)
\tData.UseInGroup = ?(UseInGroup, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tData.UseInHierarchicalGroup = ?(UseInHierarchicalGroup, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tData.UseInOverall = ?(UseInOverall, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tData.UseInFieldsHeader = ?(UseInFieldsHeader, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tData.UseInHeader = ?(UseInHeader, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tData.UseInParameters = ?(UseInParameters, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tData.UseInFilter = ?(UseInFilter, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tTry
\t\tData.UseInResourceFieldsHeader = ?(UseInResourceFieldsHeader, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\t\tData.UseInOverallHeader = ?(UseInOverallHeader, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\t\tData.UseInOverallResourceFieldsHeader = ?(UseInOverallResourceFieldsHeader, DataCompositionConditionalAppearanceUse.Use, DataCompositionConditionalAppearanceUse.DontUse);
\tExcept
\tEndTry;
\tClose(1);
EndProcedure

&AtClient
Procedure Cancel(Command)
\tClose(0);
EndProcedure

&AtClient
Procedure CheckAll(Command)
\tUseInGroup = True;
\tUseInHierarchicalGroup = True;
\tUseInOverall = True;
\tUseInFieldsHeader = True;
\tUseInHeader = True;
\tUseInParameters = True;
\tUseInFilter = True;
\tUseInResourceFieldsHeader = True;
\tUseInOverallHeader = True;
\tUseInOverallResourceFieldsHeader = True;
EndProcedure

&AtClient
Procedure UncheckAll(Command)
\tUseInGroup = False;
\tUseInHierarchicalGroup = False;
\tUseInOverall = False;
\tUseInFieldsHeader = False;
\tUseInHeader = False;
\tUseInParameters = False;
\tUseInFilter = False;
\tUseInResourceFieldsHeader = False;
\tUseInOverallHeader = False;
\tUseInOverallResourceFieldsHeader = False;
EndProcedure
";

const AVAILABLE_FIELDS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбор поля</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="Select" id="4"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.Select</CommandName><ExtendedTooltip name="SelectExtendedTooltip" id="12"/></Button>
<Button name="Cancel" id="8"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Cancel</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><ExtendedTooltip name="CancelExtendedTooltip" id="13"/></Button>
<Button name="Справка" id="9"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="14"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Table name="Source" id="1">
<Representation>Tree</Representation>
<CommandBarLocation>None</CommandBarLocation>
<SkipOnInput>false</SkipOnInput>
<Width>60</Width>
<HeightInTableRows>15</HeightInTableRows>
<ChoiceMode>true</ChoiceMode>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Cell</RowSelectionMode>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Source</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Source_КонтекстноеМеню" id="6"><Autofill>false</Autofill></ContextMenu>
<AutoCommandBar name="Source_КоманднаяПанель" id="7"/>
<ExtendedTooltip name="SourceExtendedTooltip" id="10"/>
<SearchStringAddition name="SourceSearchString" id="15">
<AdditionSource><Item>Source</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="SourceSearchStringContextMenu" id="16"/>
<ExtendedTooltip name="SourceSearchStringExtendedTooltip" id="17"/>
</SearchStringAddition>
<ViewStatusAddition name="SourceViewStatus" id="18">
<AdditionSource><Item>Source</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="SourceViewStatusContextMenu" id="19"/>
<ExtendedTooltip name="SourceViewStatusExtendedTooltip" id="20"/>
</ViewStatusAddition>
<SearchControlAddition name="SourceSearchControl" id="21">
<AdditionSource><Item>Source</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="SourceSearchControlContextMenu" id="22"/>
<ExtendedTooltip name="SourceSearchControlExtendedTooltip" id="23"/>
</SearchControlAddition>
<Events><Event name="Selection">SourceValueChoice</Event></Events>
</Table>
<CommandBar name="Commands" id="3"><HorizontalLocation>Right</HorizontalLocation><ExtendedTooltip name="CommandsExtendedTooltip" id="11"/></CommandBar>
</ChildItems>
<Attributes>
<Attribute name="Source" id="1"><Type><v8:Type>dcsset:AvailableFields</v8:Type></Type></Attribute>
<Attribute name="Target" id="2"><Type><v8:Type>dcscor:Field</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="Select" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></ToolTip><Action>Select</Action></Command>
</Commands>
</Form>"#;

const AVAILABLE_FIELDS_85_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбор поля</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="Cancel" id="8"><Type>CommandBarButton</Type><Visible>false</Visible><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Cancel</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><ExtendedTooltip name="CancelExtendedTooltip" id="13"/></Button>
<Button name="Справка" id="9"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="14"/></Button>
<Button name="Select" id="4"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.Select</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></Title><ExtendedTooltip name="SelectExtendedTooltip" id="12"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Table name="Source" id="1">
<Representation>Tree</Representation>
<CommandBarLocation>None</CommandBarLocation>
<SkipOnInput>false</SkipOnInput>
<Width>60</Width>
<HeightInTableRows>15</HeightInTableRows>
<ChoiceMode>true</ChoiceMode>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Cell</RowSelectionMode>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Source</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Source_КонтекстноеМеню" id="6"><Autofill>false</Autofill></ContextMenu>
<AutoCommandBar name="Source_КоманднаяПанель" id="7"/>
<ExtendedTooltip name="SourceExtendedTooltip" id="10"/>
<SearchStringAddition name="SourceSearchString" id="15">
<AdditionSource><Item>Source</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="SourceSearchStringContextMenu" id="16"/>
<ExtendedTooltip name="SourceSearchStringExtendedTooltip" id="17"/>
</SearchStringAddition>
<ViewStatusAddition name="SourceViewStatus" id="18">
<AdditionSource><Item>Source</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="SourceViewStatusContextMenu" id="19"/>
<ExtendedTooltip name="SourceViewStatusExtendedTooltip" id="20"/>
</ViewStatusAddition>
<SearchControlAddition name="SourceSearchControl" id="21">
<AdditionSource><Item>Source</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="SourceSearchControlContextMenu" id="22"/>
<ExtendedTooltip name="SourceSearchControlExtendedTooltip" id="23"/>
</SearchControlAddition>
<Events><Event name="Selection">SourceValueChoice</Event><Event name="OnSelectedRowsSetChange">SourceOnChangeSelectedRowsSetEvent</Event></Events>
</Table>
</ChildItems>
<Attributes>
<Attribute name="Source" id="1"><Type><v8:Type>dcsset:AvailableFields</v8:Type></Type></Attribute>
<Attribute name="Target" id="2"><Type><v8:Type>dcscor:Field</v8:Type></Type></Attribute>
<Attribute name="MultipleChoice" id="3"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="TargetsArray" id="4"><Type><v8:Type>v8:Array</v8:Type></Type></Attribute>
<Attribute name="OkButtonTitle" id="5"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
</Attributes>
<Commands>
<Command name="Select" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></ToolTip><Action>Select</Action></Command>
</Commands>
</Form>"#;

const GROUP_FIELDS_ITEM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Группировка</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="OK" id="4"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.OK</CommandName><ExtendedTooltip name="OKExtendedTooltip" id="12"/></Button>
<Button name="Cancel" id="5"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Cancel</CommandName><ExtendedTooltip name="CancelExtendedTooltip" id="13"/></Button>
<Button name="Справка" id="8"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="14"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<UsualGroup name="Group1" id="17">
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="Group1ExtendedTooltip" id="18"/>
<ChildItems>
<InputField name="Field" id="1">
<DataPath>Data.Field</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Поле</v8:content></v8:item></Title>
<ChoiceButton>true</ChoiceButton>
<Wrap>false</Wrap>
<ContextMenu name="Field_КонтекстноеМеню" id="6"/>
<ExtendedTooltip name="FieldExtendedTooltip" id="9"/>
</InputField>
<InputField name="GroupType" id="2">
<DataPath>Data.GroupType</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Тип</v8:content></v8:item></Title>
<Wrap>false</Wrap>
<ContextMenu name="GroupType_КонтекстноеМеню" id="7"/>
<ExtendedTooltip name="GroupTypeExtendedTooltip" id="10"/>
</InputField>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="Data" id="1"><Type><v8:Type>dcsset:GroupItemField</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="OK" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>OK</v8:content></v8:item></Title><Action>OK</Action></Command>
</Commands>
</Form>"#;

const CHANGE_STRUCTURE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:app="http://v8.1c.ru/8.2/managed-application/core" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcssch="http://v8.1c.ru/8.1/data-composition-system/schema" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:ent="http://v8.1c.ru/8.1/data/enterprise" xmlns:lf="http://v8.1c.ru/8.2/managed-application/logform" xmlns:pal="http://v8.1c.ru/8.1/data/ui/colors/palette" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:sys="http://v8.1c.ru/8.1/data/ui/fonts/system" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:web="http://v8.1c.ru/8.1/data/ui/colors/web" xmlns:win="http://v8.1c.ru/8.1/data/ui/colors/windows" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Состав настроек</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<CommandBarLocation>Bottom</CommandBarLocation>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandSet>
<ExcludedCommand>Close</ExcludedCommand>
<ExcludedCommand>CustomizeForm</ExcludedCommand>
</CommandSet>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<ChildItems>
<Button name="FormOK" id="13"><Type>CommandBarButton</Type>
<DefaultButton>true</DefaultButton>
<CommandName>Form.StandardCommand.OK</CommandName>
<ButtonImportance>Main</ButtonImportance>
<ExtendedTooltip name="FormOKExtendedTooltip" id="16"/>
</Button>
<Button name="FormCancel" id="14"><Type>CommandBarButton</Type>
<CommandName>Form.StandardCommand.Cancel</CommandName>
<ExtendedTooltip name="FormCancelExtendedTooltip" id="17"/>
</Button>
<Button name="FormDefault" id="15"><Type>CommandBarButton</Type>
<CommandName>Form.Command.Default</CommandName>
<LocationInCommandBar>InAdditionalSubmenu</LocationInCommandBar>
<ExtendedTooltip name="FormDefaultExtendedTooltip" id="18"/>
</Button>
<Button name="FormHelp" id="27"><Type>CommandBarButton</Type>
<CommandName>Form.StandardCommand.Help</CommandName>
<LocationInCommandBar>InCommandBarAndInAdditionalSubmenu</LocationInCommandBar>
<ExtendedTooltip name="FormHelpExtendedTooltip" id="28"/>
</Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<LabelDecoration name="Decoration1" id="72">
<Visible>false</Visible>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Отметьте настройки, которые нужно отображать в форме отчета.</v8:content></v8:item></Title>
<ContextMenu name="Decoration1ContextMenu" id="73"/>
<ExtendedTooltip name="Decoration1ExtendedTooltip" id="74"/>
</LabelDecoration>
<UsualGroup name="Decoration85" id="129">
<Visible>false</Visible>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Decoration85</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Decoration85</v8:content></v8:item></ToolTip>
<Behavior>Auto</Behavior>
<HorizontalSpacing>Half</HorizontalSpacing>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Decoration85ExtendedTooltip" id="130"/>
<ChildItems>
<PictureDecoration name="Decoration85Ico" id="131">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Decoration85 ico</v8:content></v8:item></Title>
<Picture><xr:Ref>StdPicture.Information</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent>
</Picture>
<BackgroundShowMode>ShowAndDontIncreaseSize</BackgroundShowMode>
<ContextMenu name="Decoration85IcoContextMenu" id="132"/>
<ExtendedTooltip name="Decoration85IcoExtendedTooltip" id="133"/>
</PictureDecoration>
<LabelDecoration name="Decoration85Text" id="94" DisplayImportance="Usual">
<AutoMaxWidth>false</AutoMaxWidth>
<TextColor>style:FormTextColor</TextColor>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Включенные настройки будут отображаться в основной форме</v8:content></v8:item></Title>
<ContextMenu name="Decoration85TextContextMenu" id="95"/>
<ExtendedTooltip name="Decoration85TextExtendedTooltip" id="96"/>
</LabelDecoration>
</ChildItems>
</UsualGroup>
<UsualGroup name="Group1" id="7">
<Group>Horizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="19"/>
<ChildItems>
<Table name="AllSettings" id="1">
<TitleLocation>Top</TitleLocation>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<RowActionsShowType>DontShow</RowActionsShowType>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Settings.UserSettings</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Все настройки</v8:content></v8:item></Title>
<CommandSet>
<ExcludedCommand>HierarchicalList</ExcludedCommand>
<ExcludedCommand>List</ExcludedCommand>
<ExcludedCommand>Tree</ExcludedCommand>
</CommandSet>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ViewMode>All</ViewMode>
<ComplexSettingsViewMode>Show</ComplexSettingsViewMode>
<ContextMenu name="AllSettingsContextMenu" id="2"/>
<AutoCommandBar name="AllSettingsCommandBar" id="3"/>
<ExtendedTooltip name="AllSettingsExtendedTooltip" id="20"/>
<SearchStringAddition name="AllSettingsSearchString" id="29">
<AdditionSource><Item>AllSettings</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="AllSettingsSearchStringContextMenu" id="30"/>
<ExtendedTooltip name="AllSettingsSearchStringExtendedTooltip" id="31"/>
</SearchStringAddition>
<ViewStatusAddition name="AllSettingsViewStatus" id="32">
<AdditionSource><Item>AllSettings</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="AllSettingsViewStatusContextMenu" id="33"/>
<ExtendedTooltip name="AllSettingsViewStatusExtendedTooltip" id="34"/>
</ViewStatusAddition>
<SearchControlAddition name="AllSettingsSearchControl" id="35">
<AdditionSource><Item>AllSettings</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="AllSettingsSearchControlContextMenu" id="36"/>
<ExtendedTooltip name="AllSettingsSearchControlExtendedTooltip" id="37"/>
</SearchControlAddition>
<Events>
<Event name="DragCheck">AllSettingsDragCheck</Event>
<Event name="DragStart">AllSettingsDragStart</Event>
<Event name="Drag">AllSettingsDrag</Event>
</Events>
<ChildItems>
<CheckBoxField name="AllSettingsEditInReportForm" id="69">
<DataPath>Settings.UserSettings.EditInReportForm</DataPath>
<Visible>false</Visible>
<EditMode>Directly</EditMode>
<ContextMenu name="AllSettingsEditInReportFormContextMenu" id="70"/>
<ExtendedTooltip name="AllSettingsEditInReportFormExtendedTooltip" id="71"/>
</CheckBoxField>
<CheckBoxField name="AllSettingsUse" id="47">
<DataPath>Settings.UserSettings.Use</DataPath>
<TitleLocation>None</TitleLocation>
<EditMode>Directly</EditMode>
<ContextMenu name="AllSettingsUseContextMenu" id="48"/>
<ExtendedTooltip name="AllSettingsUseExtendedTooltip" id="49"/>
</CheckBoxField>
<ColumnGroup name="AllSettingsColumnGroupSettings" id="50">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Настройки 222</v8:content></v8:item></Title>
<Group>InCell</Group>
<ExtendedTooltip name="AllSettingsColumnGroupSettingsExtendedTooltip" id="51"/>
<ChildItems>
<PictureField name="AllSettingsSettingPicture" id="52">
<DataPath>Settings.UserSettings.SettingPicture</DataPath>
<ShowInHeader>false</ShowInHeader>
<ShowInFooter>false</ShowInFooter>
<ContextMenu name="AllSettingsSettingPictureContextMenu" id="53"/>
<ExtendedTooltip name="AllSettingsSettingPictureExtendedTooltip" id="54"/>
</PictureField>
<InputField name="AllSettingsSetting" id="55">
<DataPath>Settings.UserSettings.Setting</DataPath>
<Width>15</Width>
<HorizontalStretch>true</HorizontalStretch>
<ContextMenu name="AllSettingsSettingContextMenu" id="56"/>
<ExtendedTooltip name="AllSettingsSettingExtendedTooltip" id="57"/>
</InputField>
</ChildItems>
</ColumnGroup>
<InputField name="AllSettingsComparisonType" id="58">
<DataPath>Settings.UserSettings.ComparisonType</DataPath>
<EditMode>Directly</EditMode>
<ContextMenu name="AllSettingsComparisonTypeContextMenu" id="59"/>
<ExtendedTooltip name="AllSettingsComparisonTypeExtendedTooltip" id="60"/>
</InputField>
<ColumnGroup name="AllSettingsColumnGroupValues" id="61">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значения</v8:content></v8:item></Title>
<Group>InCell</Group>
<ExtendedTooltip name="AllSettingsColumnGroupValuesExtendedTooltip" id="62"/>
<ChildItems>
<PictureField name="AllSettingsValuePicture" id="63">
<DataPath>Settings.UserSettings.ValuePicture</DataPath>
<ShowInHeader>false</ShowInHeader>
<ShowInFooter>false</ShowInFooter>
<ContextMenu name="AllSettingsValuePictureContextMenu" id="64"/>
<ExtendedTooltip name="AllSettingsValuePictureExtendedTooltip" id="65"/>
</PictureField>
<InputField name="AllSettingsValue" id="66">
<DataPath>Settings.UserSettings.Value</DataPath>
<DefaultItem>true</DefaultItem>
<EditMode>Directly</EditMode>
<Width>15</Width>
<HorizontalStretch>true</HorizontalStretch>
<ChoiceFoldersAndItems>FoldersAndItems</ChoiceFoldersAndItems>
<ContextMenu name="AllSettingsValueContextMenu" id="67"/>
<ExtendedTooltip name="AllSettingsValueExtendedTooltip" id="68"/>
</InputField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
<UsualGroup name="Group2" id="8">
<Group>Vertical</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group2ExtendedTooltip" id="21"/>
<ChildItems>
<Button name="Add" id="9"><Type>UsualButton</Type>
<CommandName>Form.Command.Add</CommandName>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Добавить &gt;</v8:content></v8:item></Title>
<ExtendedTooltip name="AddExtendedTooltip" id="22"/>
</Button>
<Button name="AddAll" id="11"><Type>UsualButton</Type>
<CommandName>Form.Command.AddAll</CommandName>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Добавить все &gt;&gt;</v8:content></v8:item></Title>
<ExtendedTooltip name="AddAllExtendedTooltip" id="23"/>
</Button>
<Button name="Remove" id="10"><Type>UsualButton</Type>
<CommandName>Form.Command.Remove</CommandName>
<ExtendedTooltip name="RemoveExtendedTooltip" id="24"/>
</Button>
<Button name="RemoveAll" id="12"><Type>UsualButton</Type>
<CommandName>Form.Command.RemoveAll</CommandName>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>&lt;&lt; Удалить все</v8:content></v8:item></Title>
<ExtendedTooltip name="RemoveAllExtendedTooltip" id="25"/>
</Button>
</ChildItems>
</UsualGroup>
<Table name="QuickSettings" id="4">
<TitleLocation>Top</TitleLocation>
<CommandBarLocation>None</CommandBarLocation>
<Autofill>true</Autofill>
<ReadOnly>true</ReadOnly>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Settings.UserSettings</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Настройки, редактируемые в основной форме</v8:content></v8:item></Title>
<CommandSet>
<ExcludedCommand>HierarchicalList</ExcludedCommand>
<ExcludedCommand>List</ExcludedCommand>
<ExcludedCommand>Tree</ExcludedCommand>
</CommandSet>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ViewMode>QuickAccess</ViewMode>
<ComplexSettingsViewMode>Show</ComplexSettingsViewMode>
<ContextMenu name="QuickSettingsContextMenu" id="5"/>
<AutoCommandBar name="QuickSettingsCommandBar" id="6"/>
<ExtendedTooltip name="QuickSettingsExtendedTooltip" id="26"/>
<SearchStringAddition name="QuickSettingsSearchString" id="38">
<AdditionSource><Item>QuickSettings</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="QuickSettingsSearchStringContextMenu" id="39"/>
<ExtendedTooltip name="QuickSettingsSearchStringExtendedTooltip" id="40"/>
</SearchStringAddition>
<ViewStatusAddition name="QuickSettingsViewStatus" id="41">
<AdditionSource><Item>QuickSettings</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="QuickSettingsViewStatusContextMenu" id="42"/>
<ExtendedTooltip name="QuickSettingsViewStatusExtendedTooltip" id="43"/>
</ViewStatusAddition>
<SearchControlAddition name="QuickSettingsSearchControl" id="44">
<AdditionSource><Item>QuickSettings</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="QuickSettingsSearchControlContextMenu" id="45"/>
<ExtendedTooltip name="QuickSettingsSearchControlExtendedTooltip" id="46"/>
</SearchControlAddition>
<Events>
<Event name="DragCheck">QuickSettingsDragCheck</Event>
<Event name="Selection">QuickSettingsSelection</Event>
<Event name="DragStart">QuickSettingsDragStart</Event>
<Event name="Drag">QuickSettingsDrag</Event>
</Events>
</Table>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="Settings" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Settings</v8:content></v8:item></Title><Type><v8:Type>dcsset:SettingsComposer</v8:Type></Type>
</Attribute>
<Attribute name="Attribute1" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type>
</Attribute>
</Attributes>
<Commands>
<Command name="Add" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Add</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Add</v8:content></v8:item></ToolTip>
<Action>Add</Action>
</Command>
<Command name="Remove" id="2">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>&lt; Удалить</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Remove</v8:content></v8:item></ToolTip>
<Action>Remove</Action>
</Command>
<Command name="AddAll" id="3">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Add all</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Add all</v8:content></v8:item></ToolTip>
<Action>AddAll</Action>
</Command>
<Command name="RemoveAll" id="4">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Remove all</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Remove all</v8:content></v8:item></ToolTip>
<Action>RemoveAll</Action>
</Command>
<Command name="Default" id="5">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Установить стандартные настройки</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Default</v8:content></v8:item></ToolTip>
<Action>Default</Action>
</Command>
</Commands>
</Form>"#;

const COND_APPEARANCE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Редактирование элемента условного оформления</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="OK" id="4"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.OK</CommandName><ExtendedTooltip name="OKExtendedTooltip" id="43"/></Button>
<Button name="FormCancel" id="122"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Cancel</CommandName><ExtendedTooltip name="FormCancelExtendedTooltip" id="123"/></Button>
<Button name="Справка" id="32"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="45"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Pages name="MainPages" id="2">
<ExtendedTooltip name="MainPagesExtendedTooltip" id="33"/>
<ChildItems>
<Page name="AppearancePage" id="7">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Оформление</v8:content></v8:item></Title>
<ExtendedTooltip name="AppearancePageExtendedTooltip" id="34"/>
<ChildItems>
<Table name="Appearance" id="10">
<Representation>List</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>50</Width>
<HeightInTableRows>4</HeightInTableRows>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Appearance</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Appearance_КонтекстноеМеню" id="16"/>
<AutoCommandBar name="Appearance_КоманднаяПанель" id="27"/>
<ExtendedTooltip name="AppearanceExtendedTooltip" id="35"/>
<SearchStringAddition name="AppearanceSearchString" id="77">
<AdditionSource><Item>Appearance</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="AppearanceSearchStringContextMenu" id="78"/>
<ExtendedTooltip name="AppearanceSearchStringExtendedTooltip" id="79"/>
</SearchStringAddition>
<ViewStatusAddition name="AppearanceViewStatus" id="80">
<AdditionSource><Item>Appearance</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="AppearanceViewStatusContextMenu" id="81"/>
<ExtendedTooltip name="AppearanceViewStatusExtendedTooltip" id="82"/>
</ViewStatusAddition>
<SearchControlAddition name="AppearanceSearchControl" id="83">
<AdditionSource><Item>Appearance</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="AppearanceSearchControlContextMenu" id="84"/>
<ExtendedTooltip name="AppearanceSearchControlExtendedTooltip" id="85"/>
</SearchControlAddition>
</Table>
</ChildItems>
</Page>
<Page name="FilterPage" id="6">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Условие</v8:content></v8:item></Title>
<Group>Horizontal</Group>
<ExtendedTooltip name="FilterPageExtendedTooltip" id="36"/>
<ChildItems>
<Table name="FilterAvailableFields" id="17">
<Representation>Tree</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>30</Width>
<HeightInTableRows>15</HeightInTableRows>
<ChoiceMode>true</ChoiceMode>
<RowSelectionMode>Cell</RowSelectionMode>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Filter.FilterAvailableFields</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="FilterAvailableFields_КонтекстноеМеню" id="18"/>
<AutoCommandBar name="FilterAvailableFields_КоманднаяПанель" id="28"/>
<ExtendedTooltip name="FilterAvailableFieldsExtendedTooltip" id="37"/>
<SearchStringAddition name="FilterAvailableFieldsSearchString" id="86">
<AdditionSource><Item>FilterAvailableFields</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="FilterAvailableFieldsSearchStringContextMenu" id="87"/>
<ExtendedTooltip name="FilterAvailableFieldsSearchStringExtendedTooltip" id="88"/>
</SearchStringAddition>
<ViewStatusAddition name="FilterAvailableFieldsViewStatus" id="89">
<AdditionSource><Item>FilterAvailableFields</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="FilterAvailableFieldsViewStatusContextMenu" id="90"/>
<ExtendedTooltip name="FilterAvailableFieldsViewStatusExtendedTooltip" id="91"/>
</ViewStatusAddition>
<SearchControlAddition name="FilterAvailableFieldsSearchControl" id="92">
<AdditionSource><Item>FilterAvailableFields</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="FilterAvailableFieldsSearchControlContextMenu" id="93"/>
<ExtendedTooltip name="FilterAvailableFieldsSearchControlExtendedTooltip" id="94"/>
</SearchControlAddition>
</Table>
<Table name="Filter" id="9">
<Representation>Tree</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>60</Width>
<HeightInTableRows>4</HeightInTableRows>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<InitialTreeView>ExpandAllLevels</InitialTreeView>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Filter</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Filter_КонтекстноеМеню" id="15"/>
<AutoCommandBar name="Filter_КоманднаяПанель" id="29"/>
<ExtendedTooltip name="FilterExtendedTooltip" id="38"/>
<SearchStringAddition name="FilterSearchString" id="95">
<AdditionSource><Item>Filter</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="FilterSearchStringContextMenu" id="96"/>
<ExtendedTooltip name="FilterSearchStringExtendedTooltip" id="97"/>
</SearchStringAddition>
<ViewStatusAddition name="FilterViewStatus" id="98">
<AdditionSource><Item>Filter</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="FilterViewStatusContextMenu" id="99"/>
<ExtendedTooltip name="FilterViewStatusExtendedTooltip" id="100"/>
</ViewStatusAddition>
<SearchControlAddition name="FilterSearchControl" id="101">
<AdditionSource><Item>Filter</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="FilterSearchControlContextMenu" id="102"/>
<ExtendedTooltip name="FilterSearchControlExtendedTooltip" id="103"/>
</SearchControlAddition>
</Table>
</ChildItems>
</Page>
<Page name="FieldsPage" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Оформляемые поля</v8:content></v8:item></Title>
<Group>Horizontal</Group>
<ExtendedTooltip name="FieldsPageExtendedTooltip" id="39"/>
<ChildItems>
<Table name="AppearanceFieldsAvailableFields" id="24">
<Representation>Tree</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>30</Width>
<HeightInTableRows>15</HeightInTableRows>
<ChoiceMode>true</ChoiceMode>
<RowSelectionMode>Cell</RowSelectionMode>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Fields.AppearanceFieldsAvailableFields</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="AppearanceFieldsAvailableFields_КонтекстноеМеню" id="25"/>
<AutoCommandBar name="AppearanceFieldsAvailableFields_КоманднаяПанель" id="30"/>
<ExtendedTooltip name="AppearanceFieldsAvailableFieldsExtendedTooltip" id="40"/>
<SearchStringAddition name="AppearanceFieldsAvailableFieldsSearchString" id="104">
<AdditionSource><Item>AppearanceFieldsAvailableFields</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="AppearanceFieldsAvailableFieldsSearchStringContextMenu" id="105"/>
<ExtendedTooltip name="AppearanceFieldsAvailableFieldsSearchStringExtendedTooltip" id="106"/>
</SearchStringAddition>
<ViewStatusAddition name="AppearanceFieldsAvailableFieldsViewStatus" id="107">
<AdditionSource><Item>AppearanceFieldsAvailableFields</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="AppearanceFieldsAvailableFieldsViewStatusContextMenu" id="108"/>
<ExtendedTooltip name="AppearanceFieldsAvailableFieldsViewStatusExtendedTooltip" id="109"/>
</ViewStatusAddition>
<SearchControlAddition name="AppearanceFieldsAvailableFieldsSearchControl" id="110">
<AdditionSource><Item>AppearanceFieldsAvailableFields</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="AppearanceFieldsAvailableFieldsSearchControlContextMenu" id="111"/>
<ExtendedTooltip name="AppearanceFieldsAvailableFieldsSearchControlExtendedTooltip" id="112"/>
</SearchControlAddition>
</Table>
<Table name="Fields" id="8">
<Representation>List</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>60</Width>
<HeightInTableRows>10</HeightInTableRows>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Fields</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Fields_КонтекстноеМеню" id="14"/>
<AutoCommandBar name="Fields_КоманднаяПанель" id="31"/>
<ExtendedTooltip name="FieldsExtendedTooltip" id="41"/>
<SearchStringAddition name="FieldsSearchString" id="113">
<AdditionSource><Item>Fields</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="FieldsSearchStringContextMenu" id="114"/>
<ExtendedTooltip name="FieldsSearchStringExtendedTooltip" id="115"/>
</SearchStringAddition>
<ViewStatusAddition name="FieldsViewStatus" id="116">
<AdditionSource><Item>Fields</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="FieldsViewStatusContextMenu" id="117"/>
<ExtendedTooltip name="FieldsViewStatusExtendedTooltip" id="118"/>
</ViewStatusAddition>
<SearchControlAddition name="FieldsSearchControl" id="119">
<AdditionSource><Item>Fields</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="FieldsSearchControlContextMenu" id="120"/>
<ExtendedTooltip name="FieldsSearchControlExtendedTooltip" id="121"/>
</SearchControlAddition>
</Table>
</ChildItems>
</Page>
<Page name="AdditionallyPage" id="46">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Дополнительно</v8:content></v8:item></Title>
<ExtendedTooltip name="AdditionallyPageExtendedTooltip" id="47"/>
<ChildItems>
<UsualGroup name="Group1" id="60">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Использовать:</v8:content></v8:item></Title>
<Group>Vertical</Group>
<Representation>None</Representation>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="61"/>
<ChildItems>
<CheckBoxField name="UseInGroup" id="48"><TitleLocation>Right</TitleLocation><DataPath>UseInGroup</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В группировке</v8:content></v8:item></Title><ContextMenu name="UseInGroupContextMenu" id="49"/><ExtendedTooltip name="UseInGroupExtendedTooltip" id="50"/></CheckBoxField>
<CheckBoxField name="UseInHierarchicalGroup" id="54"><TitleLocation>Right</TitleLocation><DataPath>UseInHierarchicalGroup</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В иерархической группировке</v8:content></v8:item></Title><ContextMenu name="UseInHierarchicalGroupContextMenu" id="55"/><ExtendedTooltip name="UseInHierarchicalGroupExtendedTooltip" id="56"/></CheckBoxField>
<CheckBoxField name="UseInOverall" id="57"><TitleLocation>Right</TitleLocation><DataPath>UseInOverall</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В общем итоге</v8:content></v8:item></Title><ContextMenu name="UseInOverallContextMenu" id="58"/><ExtendedTooltip name="UseInOverallExtendedTooltip" id="59"/></CheckBoxField>
<CheckBoxField name="UseInFieldsHeader" id="65"><TitleLocation>Right</TitleLocation><DataPath>UseInFieldsHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке полей</v8:content></v8:item></Title><ContextMenu name="UseInFieldsHeaderContextMenu" id="66"/><ExtendedTooltip name="UseInFieldsHeaderExtendedTooltip" id="67"/></CheckBoxField>
<CheckBoxField name="UseInResourceFieldsHeader" id="124"><TitleLocation>Right</TitleLocation><DataPath>UseInResourceFieldsHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке полей ресурсов</v8:content></v8:item></Title><ContextMenu name="UseInResourceFieldsHeaderContextMenu" id="125"/><ExtendedTooltip name="UseInResourceFieldsHeaderExtendedTooltip" id="126"/></CheckBoxField>
<CheckBoxField name="UseInOverallHeader" id="127"><TitleLocation>Right</TitleLocation><DataPath>UseInOverallHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке общего итога</v8:content></v8:item></Title><ContextMenu name="UseInOverallHeaderContextMenu" id="128"/><ExtendedTooltip name="UseInOverallHeaderExtendedTooltip" id="129"/></CheckBoxField>
<CheckBoxField name="UseInOverallResourceFieldsHeader" id="130"><TitleLocation>Right</TitleLocation><DataPath>UseInOverallResourceFieldsHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке полей ресурсов общего итога</v8:content></v8:item></Title><ContextMenu name="UseInOverallResourceFieldsHeaderContextMenu" id="131"/><ExtendedTooltip name="UseInOverallResourceFieldsHeaderExtendedTooltip" id="132"/></CheckBoxField>
<CheckBoxField name="UseInHeader" id="51"><TitleLocation>Right</TitleLocation><DataPath>UseInHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке</v8:content></v8:item></Title><ContextMenu name="UseInHeaderContextMenu" id="52"/><ExtendedTooltip name="UseInHeaderExtendedTooltip" id="53"/></CheckBoxField>
<CheckBoxField name="UseInParameters" id="62"><TitleLocation>Right</TitleLocation><DataPath>UseInParameters</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В параметрах</v8:content></v8:item></Title><ContextMenu name="UseInParametersContextMenu" id="63"/><ExtendedTooltip name="UseInParametersExtendedTooltip" id="64"/></CheckBoxField>
<CheckBoxField name="UseInFilter" id="68"><TitleLocation>Right</TitleLocation><DataPath>UseInFilter</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В отборе</v8:content></v8:item></Title><ContextMenu name="UseInFilterContextMenu" id="69"/><ExtendedTooltip name="UseInFilterExtendedTooltip" id="70"/></CheckBoxField>
</ChildItems>
</UsualGroup>
<CommandBar name="Group2" id="71">
<ExtendedTooltip name="Group2ExtendedTooltip" id="72"/>
<ChildItems>
<Button name="CheckAll" id="73"><Type>CommandBarButton</Type><CommandName>Form.Command.CheckAll</CommandName><ExtendedTooltip name="CheckAllExtendedTooltip" id="74"/></Button>
<Button name="UncheckAll" id="75"><Type>CommandBarButton</Type><CommandName>Form.Command.UncheckAll</CommandName><ExtendedTooltip name="UncheckAllExtendedTooltip" id="76"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</Page>
</ChildItems>
</Pages>
</ChildItems>
<Attributes>
<Attribute name="Data" id="1"><Type><v8:Type>dcsset:ConditionalAppearanceItem</v8:Type></Type></Attribute>
<Attribute name="UseInGroup" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInHierarchicalGroup" id="3"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInOverall" id="4"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInHeader" id="5"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInParameters" id="6"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInFieldsHeader" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInFilter" id="8"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInResourceFieldsHeader" id="9"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInOverallHeader" id="10"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInOverallResourceFieldsHeader" id="11"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="OK" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>OK</v8:content></v8:item></Title><Action>OK</Action></Command>
<Command name="Cancel" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><Action>Cancel</Action></Command>
<Command name="CheckAll" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Check all</v8:content></v8:item></Title><Action>CheckAll</Action></Command>
<Command name="UncheckAll" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Uncheck all</v8:content></v8:item></Title><Action>UncheckAll</Action></Command>
</Commands>
</Form>"#;

const COND_APPEARANCE_85_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Редактирование элемента условного оформления</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="OK" id="4"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.OK</CommandName><ExtendedTooltip name="OKExtendedTooltip" id="43"/></Button>
<Button name="FormCancel" id="122"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Cancel</CommandName><ExtendedTooltip name="FormCancelExtendedTooltip" id="123"/></Button>
<Button name="Справка" id="32"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="45"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Pages name="MainPages" id="2">
<ExtendedTooltip name="MainPagesExtendedTooltip" id="33"/>
<ChildItems>
<Page name="AppearancePage" id="7">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Оформление</v8:content></v8:item></Title>
<ExtendedTooltip name="AppearancePageExtendedTooltip" id="34"/>
<ChildItems>
<Table name="Appearance" id="10">
<Representation>List</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>50</Width>
<HeightInTableRows>4</HeightInTableRows>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Appearance</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Appearance_КонтекстноеМеню" id="16"/>
<AutoCommandBar name="Appearance_КоманднаяПанель" id="27"/>
<ExtendedTooltip name="AppearanceExtendedTooltip" id="35"/>
<SearchStringAddition name="AppearanceSearchString" id="77">
<AdditionSource><Item>Appearance</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="AppearanceSearchStringContextMenu" id="78"/>
<ExtendedTooltip name="AppearanceSearchStringExtendedTooltip" id="79"/>
</SearchStringAddition>
<ViewStatusAddition name="AppearanceViewStatus" id="80">
<AdditionSource><Item>Appearance</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="AppearanceViewStatusContextMenu" id="81"/>
<ExtendedTooltip name="AppearanceViewStatusExtendedTooltip" id="82"/>
</ViewStatusAddition>
<SearchControlAddition name="AppearanceSearchControl" id="83">
<AdditionSource><Item>Appearance</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="AppearanceSearchControlContextMenu" id="84"/>
<ExtendedTooltip name="AppearanceSearchControlExtendedTooltip" id="85"/>
</SearchControlAddition>
</Table>
</ChildItems>
</Page>
<Page name="FilterPage" id="6">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Условие</v8:content></v8:item></Title>
<ExtendedTooltip name="FilterPageExtendedTooltip" id="36"/>
<ChildItems>
<Table name="Filter" id="9">
<Representation>Tree</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>60</Width>
<HeightInTableRows>4</HeightInTableRows>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<InitialTreeView>ExpandAllLevels</InitialTreeView>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Filter</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Filter_КонтекстноеМеню" id="15"/>
<AutoCommandBar name="Filter_КоманднаяПанель" id="29"/>
<ExtendedTooltip name="FilterExtendedTooltip" id="38"/>
<SearchStringAddition name="FilterSearchString" id="95">
<AdditionSource><Item>Filter</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="FilterSearchStringContextMenu" id="96"/>
<ExtendedTooltip name="FilterSearchStringExtendedTooltip" id="97"/>
</SearchStringAddition>
<ViewStatusAddition name="FilterViewStatus" id="98">
<AdditionSource><Item>Filter</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="FilterViewStatusContextMenu" id="99"/>
<ExtendedTooltip name="FilterViewStatusExtendedTooltip" id="100"/>
</ViewStatusAddition>
<SearchControlAddition name="FilterSearchControl" id="101">
<AdditionSource><Item>Filter</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="FilterSearchControlContextMenu" id="102"/>
<ExtendedTooltip name="FilterSearchControlExtendedTooltip" id="103"/>
</SearchControlAddition>
</Table>
</ChildItems>
</Page>
<Page name="FieldsPage" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Поля</v8:content></v8:item></Title>
<ExtendedTooltip name="FieldsPageExtendedTooltip" id="39"/>
<ChildItems>
<Table name="Fields" id="8">
<Representation>List</Representation>
<SkipOnInput>false</SkipOnInput>
<Width>60</Width>
<HeightInTableRows>10</HeightInTableRows>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Data.Fields</DataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="Fields_КонтекстноеМеню" id="14"/>
<AutoCommandBar name="Fields_КоманднаяПанель" id="31"/>
<ExtendedTooltip name="FieldsExtendedTooltip" id="41"/>
<SearchStringAddition name="FieldsSearchString" id="113">
<AdditionSource><Item>Fields</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="FieldsSearchStringContextMenu" id="114"/>
<ExtendedTooltip name="FieldsSearchStringExtendedTooltip" id="115"/>
</SearchStringAddition>
<ViewStatusAddition name="FieldsViewStatus" id="116">
<AdditionSource><Item>Fields</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="FieldsViewStatusContextMenu" id="117"/>
<ExtendedTooltip name="FieldsViewStatusExtendedTooltip" id="118"/>
</ViewStatusAddition>
<SearchControlAddition name="FieldsSearchControl" id="119">
<AdditionSource><Item>Fields</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="FieldsSearchControlContextMenu" id="120"/>
<ExtendedTooltip name="FieldsSearchControlExtendedTooltip" id="121"/>
</SearchControlAddition>
</Table>
</ChildItems>
</Page>
<Page name="AdditionallyPage" id="46">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Область использования</v8:content></v8:item></Title>
<ExtendedTooltip name="AdditionallyPageExtendedTooltip" id="47"/>
<ChildItems>
<UsualGroup name="Group1" id="60">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Использовать:</v8:content></v8:item></Title>
<Group>Vertical</Group>
<ExtendedTooltip name="Group1ExtendedTooltip" id="61"/>
<ChildItems>
<CheckBoxField name="UseInGroup" id="48"><DataPath>UseInGroup</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В группировке</v8:content></v8:item></Title><ContextMenu name="UseInGroupContextMenu" id="49"/><ExtendedTooltip name="UseInGroupExtendedTooltip" id="50"/></CheckBoxField>
<CheckBoxField name="UseInHierarchicalGroup" id="54"><DataPath>UseInHierarchicalGroup</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В иерархической группировке</v8:content></v8:item></Title><ContextMenu name="UseInHierarchicalGroupContextMenu" id="55"/><ExtendedTooltip name="UseInHierarchicalGroupExtendedTooltip" id="56"/></CheckBoxField>
<CheckBoxField name="UseInOverall" id="57"><DataPath>UseInOverall</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В общем итоге</v8:content></v8:item></Title><ContextMenu name="UseInOverallContextMenu" id="58"/><ExtendedTooltip name="UseInOverallExtendedTooltip" id="59"/></CheckBoxField>
<CheckBoxField name="UseInFieldsHeader" id="65"><DataPath>UseInFieldsHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке полей</v8:content></v8:item></Title><ContextMenu name="UseInFieldsHeaderContextMenu" id="66"/><ExtendedTooltip name="UseInFieldsHeaderExtendedTooltip" id="67"/></CheckBoxField>
<CheckBoxField name="UseInResourceFieldsHeader" id="124"><DataPath>UseInResourceFieldsHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке полей ресурсов</v8:content></v8:item></Title><ContextMenu name="UseInResourceFieldsHeaderContextMenu" id="125"/><ExtendedTooltip name="UseInResourceFieldsHeaderExtendedTooltip" id="126"/></CheckBoxField>
<CheckBoxField name="UseInOverallHeader" id="127"><DataPath>UseInOverallHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке общего итога</v8:content></v8:item></Title><ContextMenu name="UseInOverallHeaderContextMenu" id="128"/><ExtendedTooltip name="UseInOverallHeaderExtendedTooltip" id="129"/></CheckBoxField>
<CheckBoxField name="UseInOverallResourceFieldsHeader" id="130"><DataPath>UseInOverallResourceFieldsHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке полей ресурсов общего итога</v8:content></v8:item></Title><ContextMenu name="UseInOverallResourceFieldsHeaderContextMenu" id="131"/><ExtendedTooltip name="UseInOverallResourceFieldsHeaderExtendedTooltip" id="132"/></CheckBoxField>
<CheckBoxField name="UseInHeader" id="51"><DataPath>UseInHeader</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В заголовке</v8:content></v8:item></Title><ContextMenu name="UseInHeaderContextMenu" id="52"/><ExtendedTooltip name="UseInHeaderExtendedTooltip" id="53"/></CheckBoxField>
<CheckBoxField name="UseInParameters" id="62"><DataPath>UseInParameters</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В параметрах</v8:content></v8:item></Title><ContextMenu name="UseInParametersContextMenu" id="63"/><ExtendedTooltip name="UseInParametersExtendedTooltip" id="64"/></CheckBoxField>
<CheckBoxField name="UseInFilter" id="68"><DataPath>UseInFilter</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>В отборе</v8:content></v8:item></Title><ContextMenu name="UseInFilterContextMenu" id="69"/><ExtendedTooltip name="UseInFilterExtendedTooltip" id="70"/></CheckBoxField>
</ChildItems>
</UsualGroup>
<CommandBar name="Group2" id="71">
<ExtendedTooltip name="Group2ExtendedTooltip" id="72"/>
<ChildItems>
<Button name="CheckAll" id="73"><Type>CommandBarButton</Type><CommandName>Form.Command.CheckAll</CommandName><ExtendedTooltip name="CheckAllExtendedTooltip" id="74"/></Button>
<Button name="UncheckAll" id="75"><Type>CommandBarButton</Type><CommandName>Form.Command.UncheckAll</CommandName><ExtendedTooltip name="UncheckAllExtendedTooltip" id="76"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</Page>
</ChildItems>
</Pages>
</ChildItems>
<Attributes>
<Attribute name="Data" id="1"><Type><v8:Type>dcsset:ConditionalAppearanceItem</v8:Type></Type></Attribute>
<Attribute name="UseInGroup" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInHierarchicalGroup" id="3"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInOverall" id="4"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInHeader" id="5"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInParameters" id="6"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInFieldsHeader" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInFilter" id="8"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInResourceFieldsHeader" id="9"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInOverallHeader" id="10"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="UseInOverallResourceFieldsHeader" id="11"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="OK" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>OK</v8:content></v8:item></Title><Action>OK</Action></Command>
<Command name="Cancel" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><Action>Cancel</Action></Command>
<Command name="CheckAll" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Check all</v8:content></v8:item></Title><Action>CheckAll</Action></Command>
<Command name="UncheckAll" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Uncheck all</v8:content></v8:item></Title><Action>UncheckAll</Action></Command>
</Commands>
</Form>"#;
