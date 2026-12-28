use appobj::Application;
use bsl_vm::Execution;
use md_model::{Configuration, MdKind, Value};

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError, write_empty_sheet};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, end, escape, leaf, open};

pub(crate) const SPREADSHEET_KEY: &str = "sysForm:SpreadsheetDocumentForm";
pub(crate) const SPREADSHEET_FORM_ID: &str = "urn:form:sys:8fb0046c-4938-4b7b-a095-66fd51a8c602";
const SPREADSHEET_MOD_CTX: &str = "urn:module:sysform:8fb0046c-4938-4b7b-a095-66fd51a8c602@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const SPREADSHEET_MOD_WOC: &str = "urn:module:sysform:8fb0046c-4938-4b7b-a095-66fd51a8c602@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SPREADSHEET_TYPE_GUID: &str = "e603103e-a318-4edc-a014-b1c6cf94d49f";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:mxl="http://v8.1c.ru/8.2/data/spreadsheet" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<ChildItems>
<SpreadSheetDocumentField name="SpreadsheetDocument" id="1"><DataPath>SpreadsheetDocument</DataPath></SpreadSheetDocumentField>
</ChildItems>
<Attributes>
<Attribute name="SpreadsheetDocument" id="1"><Type><v8:Type>mxl:SpreadsheetDocument</v8:Type></Type><MainAttribute>true</MainAttribute><SavedData>true</SavedData></Attribute>
<Attribute name="ForceClose" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

pub(super) const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tForceClose = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure BeforeClose(Cancel, Exit, MessageText, StandardProcessing)\r\n\
\tIf Modified Then\r\n\
\t\tIf SaveDocument(True) = False Then\r\n\
\t\t\tCancel = True;\r\n\
\t\tEndIf;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n";

pub(super) const CLIENT_MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn is_spreadsheet_key(key: &str) -> bool {
    key == SPREADSHEET_KEY || key.eq_ignore_ascii_case(SPREADSHEET_FORM_ID)
}

pub(crate) fn is_spreadsheet_id(form_id: &str) -> bool {
    form_id.eq_ignore_ascii_case(SPREADSHEET_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(SPREADSHEET_MOD_CTX) {
        Some(CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(SPREADSHEET_MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else {
        super::sysform_find::module_src(id)
            .or_else(|| super::sysform_output::module_src(id))
            .or_else(|| super::sysform_storage::module_src(id))
            .or_else(|| super::sysform_period::module_src(id))
            .or_else(|| super::sysform_lock::module_src(id))
            .or_else(|| super::sysform_url::module_src(id))
            .or_else(|| super::sysform_scale::module_src(id))
            .or_else(|| super::sysform_header::module_src(id))
            .or_else(|| super::sysform_favorites::module_src(id))
            .or_else(|| super::sysform_allfunc::module_src(id))
            .or_else(|| super::sysform_history::module_src(id))
            .or_else(|| super::sysform_history_filter::module_src(id))
            .or_else(|| super::sysform_help::module_src(id))
            .or_else(|| super::sysform_home::module_src(id))
            .or_else(|| super::sysform_report::module_src(id))
            .or_else(|| super::sysform_dcs_dialogs::module_src(id))
            .or_else(|| super::sysform_spreadsheet85::module_src(id))
    }
}

fn spreadsheet_descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![
                Field {
                    id: "1".into(),
                    name: Some("SpreadsheetDocument".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![SPREADSHEET_TYPE_GUID.into()],
                        ..FieldType::default()
                    }),
                },
                Field {
                    id: "2".into(),
                    name: Some("ForceClose".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![BOOLEAN.into()],
                        ..FieldType::default()
                    }),
                },
            ],
        }],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

pub(crate) fn open_spreadsheet(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    open_spreadsheet_variant(
        app,
        ex,
        seq,
        tokens,
        SPREADSHEET_FORM_ID,
        "SpreadsheetDocumentForm",
        "mngbase/spreadsheetdocument.lf",
        SPREADSHEET_MOD_CTX,
        SPREADSHEET_MOD_WOC,
        "Такси",
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn open_spreadsheet_variant(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
    form_id: &str,
    form_name: &str,
    module_name: &str,
    mod_ctx: &str,
    mod_woc: &str,
    iface: &str,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{form_id}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, form_name, FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("sysForm:{form_name}: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:uo=\"{NS_UO}\" xmlns:v8=\"{NS_V8}\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\">"
    ));
    leaf(&mut out, "id", &[], form_id);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], form_name);
    leaf(&mut out, "name", &[], form_name);
    out.push_str("<objname/><objname/>");
    out.push_str(&format!(
        "<moduleIds><moduleName>{module_name}</moduleName>"
    ));
    leaf(&mut out, "contextModuleId", &[], mod_ctx);
    leaf(&mut out, "woContextModuleId", &[], mod_woc);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreateAtServer\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str("<property id=\"1\" main=\"true\" storedData=\"true\"/><property id=\"2\"/>");
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props>");
    write_empty_sheet(&mut out, ex, Some(&fid))?;
    out.push_str("<uo:v>false</uo:v></props>");
    out.push_str(&format!(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\">\
<uo:field id=\"0\" name=\"PurposeUseKey\" nameRu=\"КлючНазначенияИспользования\">\
<uo:type length=\"0\">{STRING}</uo:type></uo:field></uo:structure></descriptions>\
<type>parameters</type><data><uo:v/></data></prms>"
    ));
    out.push_str("<cd><m><ccn>documentFormComposer</ccn></m></cd>");
    out.push_str("<dd><m ce=\"1\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>{form_name}/{iface}/НастройкиОкнаТонкогоКлиента</wokey>"
    ));
    out.push_str("<ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let descr = spreadsheet_descr();
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: None,
        fid,
        form_id: form_id.into(),
        form,
        descr: descr.into(),
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        added_lines: Default::default(),
        spec_items: spec.desc.items,
        created_base: None,
        main: Some("SpreadsheetDocument".into()),
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (vec!["OnCreateAtServer".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

pub(crate) fn describe_spreadsheet() -> String {
    format!(
        "{PROLOG}<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><descr xmlns:uo=\"{NS_UO}\">\
<uo:structure name=\"root\">\
<uo:field id=\"1\" name=\"SpreadsheetDocument\"><uo:type>{SPREADSHEET_TYPE_GUID}</uo:type></uo:field>\
<uo:field id=\"2\" name=\"ForceClose\"><uo:type>{BOOLEAN}</uo:type></uo:field>\
</uo:structure></descr></response>"
    )
}

const FIELD_COMMANDS: &[&str] = &[
    "08fdfb5b-192a-41a9-b57a-9781cd3ef7b6",
    "0c66c888-7512-402c-941d-96bec0e5749a",
    "0e8c7cb4-f146-4208-af36-b3f8c7d71b66",
    "14bd1c58-da9d-41db-a515-75f8b39fdc52",
    "1ba33890-92e9-42a3-95bd-a5c783f46d55",
    "1c7e6bb5-54ac-4ebf-8823-e92b3cf629da",
    "2da58c85-ae4d-403f-b0e2-c50027a5467f",
    "3a7ef674-f589-4734-9b22-954ea64dc79f",
    "3e15759b-551a-46c4-8d24-8d6df22a1a64",
    "41f3fbde-476a-4984-bd12-b32e990af811",
    "4402cb7a-f68e-44cd-9478-52a695b18a25",
    "49a22a23-d2cf-4f84-97ae-66f94f863145",
    "4a9ec98e-c814-47b6-911f-694effc10fc5",
    "531b9a9b-e4b3-4fe2-9562-1ff678c6d73d",
    "5c52ec51-6000-4190-b8c8-bd6201a271f5",
    "5ccf1fce-3fab-4fb6-ac04-a9b2cf689cee",
    "5ce7de77-4796-41a0-beb3-7dc420053639",
    "60abcc40-dc62-4d03-833b-7b8ab8232d2c",
    "6728e5c7-8f67-4b0d-bd6f-90b728218fe3",
    "69333d9f-28d1-446b-bd9a-cf8f85cf1704",
    "6f1ea963-0807-4de8-b544-b5666f500b05",
    "719daaab-c2d0-473d-b373-faf18ebe7d9d",
    "7e79f8d3-6cab-49d5-aac0-43f5056ed958",
    "7f3f496d-506c-4239-98fb-58e1ea6ba54a",
    "80455469-5f1c-4817-a992-756dfee9138f",
    "80a0b41c-24df-40e4-8269-683fb557214d",
    "83c3121e-60cc-4b47-a296-0c1976f0d766",
    "852f0fba-4338-4c43-a2da-851fcffd07bb",
    "88a56d46-abff-4925-91a2-6592a4664912",
    "93d90e38-02a4-42f8-828a-2798f51c4500",
    "952af05e-0771-4c26-adb6-a3418a262e4a",
    "95dbc17e-d11e-4008-b9a9-24d5f5b1d061",
    "9e525e9b-99ed-4d89-9f02-2bf449ba65e6",
    "9f71febd-8c22-4471-8410-31f455bb3c57",
    "a97ea34e-7af2-412c-aa9d-b3393b1914ac",
    "adc3d2d0-4d84-4038-a453-ab5d693a60bd",
    "b34f83ab-1cd7-41b1-89bd-dd0804a47b26",
    "b383fa5a-2324-4e7e-a166-aabb5d64aea3",
    "b55ad06a-ee91-4435-a747-6f51884772d9",
    "c50fd6b2-51a1-47e0-8cd3-84b16823287c",
    "c9b9e671-7c9b-44b5-97e9-dd1ee51a1bfd",
    "e1ae173a-22c3-4909-a72c-5454b64c6446",
    "e406e2a0-f06b-4402-b8c3-9017c95df44c",
    "ed6630f2-c296-43dd-b408-d370513fcebc",
    "edf14e37-e755-4d1c-970c-48ed776e3a0e",
    "ee0aab77-fd5f-4594-9c5e-e989a953642f",
    "f2b6b156-d929-4be2-af5b-9c9b792524bb",
    "f5773ab5-4036-49ca-8286-7a4ea2c354d7",
    "f5814962-2bef-43dd-b633-a193d4b0970e",
    "f9395bfa-9301-4cec-8c1e-e2b62fb3abd6",
    "fd523437-4160-4a52-a70b-9166c7eebcf0",
    "feb51db7-bc1f-4b9f-a6e6-db24d5f812ab",
    "ff533ae0-46a9-4e1d-aa3a-6dffa27e076b",
];

#[derive(Clone, Copy)]
struct Shortcut {
    alt: bool,
    ctrl: bool,
    shift: bool,
    key: &'static str,
}

const fn sc(ctrl: bool, shift: bool, alt: bool, key: &'static str) -> Shortcut {
    Shortcut {
        alt,
        ctrl,
        shift,
        key,
    }
}

#[derive(Clone, Copy)]
struct Pic {
    url: &'static str,
    gx: Option<u32>,
}

const fn pic(url: &'static str) -> Pic {
    Pic { url, gx: None }
}

#[derive(Clone, Copy)]
struct Btn {
    id: u32,
    name: &'static str,
    auto: bool,
    cmd: &'static str,
    elem_loc: Option<&'static str>,
    not_important: bool,
    repres: Option<&'static str>,
    hippo_loc: &'static str,
    sticky: bool,
    title: &'static str,
    tooltip: &'static str,
    pic: Option<Pic>,
    shortcut: Option<Shortcut>,
}

enum BarNode {
    Button(Btn),
    Group {
        id: u32,
        name: &'static str,
        auto: bool,
        kind: &'static str,
        title: Option<&'static str>,
        tooltip: Option<&'static str>,
        compact: bool,
        layout: GroupLayout,
        children: &'static [BarNode],
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupLayout {
    None,
    Separators,
    Submenu,
}

const COMMAND_PANEL: &[BarNode] = &[
    BarNode::Button(Btn {
        id: 145,
        name: "SpreadsheetDocumentСохранить",
        auto: true,
        cmd: "1:d8e20c4d-3519-49aa-80e5-d6d66fee741a",
        elem_loc: None,
        not_important: true,
        repres: Some("Text"),
        hippo_loc: "InAdditionalSubmenu",
        sticky: false,
        title: "Сохранить",
        tooltip: "Сохранить документ",
        pic: Some(pic("v8res://core/_floppy.zip")),
        shortcut: Some(sc(true, false, false, "S")),
    }),
    BarNode::Group {
        id: 147,
        name: "SpreadsheetDocumentКомандыПечать",
        auto: true,
        kind: "ButtonGroup",
        title: Some("Печать"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::Separators,
        children: &[
            BarNode::Button(Btn {
                id: 149,
                name: "SpreadsheetDocumentПечать",
                auto: true,
                cmd: "1:d673d512-f71a-48a6-ae5d-527a64ffd813",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Печать...",
                tooltip: "Печать документа",
                pic: Some(pic("v8res://core/_print1.zip")),
                shortcut: Some(sc(true, false, false, "P")),
            }),
            BarNode::Button(Btn {
                id: 151,
                name: "SpreadsheetDocumentПредварительныйПросмотр",
                auto: true,
                cmd: "1:5aa38159-2001-42ae-8451-f8cabe0762c3",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Предварительный просмотр...",
                tooltip: "Предварительный просмотр документа перед печатью",
                pic: Some(pic("v8res://core/_documentSearch.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 153,
                name: "SpreadsheetDocumentПараметрыСтраницы",
                auto: true,
                cmd: "1:41c1bb40-1027-4fd1-a19e-17976100e64b",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Параметры страницы...",
                tooltip: "Установка параметров страницы документов",
                pic: Some(pic("v8res://core/_arrowsFromCenter.zip")),
                shortcut: None,
            }),
        ],
    },
    BarNode::Group {
        id: 155,
        name: "SpreadsheetDocumentКомандыПрочее",
        auto: true,
        kind: "ButtonGroup",
        title: Some("Прочее"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::Separators,
        children: &[
            BarNode::Button(Btn {
                id: 157,
                name: "SpreadsheetDocumentСвернутьВсеГруппы",
                auto: true,
                cmd: "1:ff5c34f8-b172-4ef2-91d3-48283a66a725",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Свернуть все группы",
                tooltip: "Свернуть все группы",
                pic: Some(pic("v8res://core/_arrowFold.zip")),
                shortcut: Some(sc(true, true, false, "NumSubtract")),
            }),
            BarNode::Button(Btn {
                id: 159,
                name: "SpreadsheetDocumentРазвернутьВсеГруппы",
                auto: true,
                cmd: "1:12acffde-8389-4e5e-bd86-ff248262d84a",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Развернуть все группы",
                tooltip: "Развернуть все группы",
                pic: Some(pic("v8res://core/_arrowUnfold.zip")),
                shortcut: Some(sc(true, true, false, "NumAdd")),
            }),
        ],
    },
    BarNode::Group {
        id: 161,
        name: "SpreadsheetDocumentКомандыВид",
        auto: true,
        kind: "Popup",
        title: Some("Вид"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 179,
        name: "SpreadsheetDocumentКомандыФорматирование",
        auto: true,
        kind: "Popup",
        title: Some("Форматирование"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[
            BarNode::Group {
                id: 181,
                name: "SpreadsheetDocumentКомандыШрифт",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Шрифт"),
                tooltip: None,
                compact: true,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 183,
                name: "SpreadsheetDocumentКомандыГраницы",
                auto: true,
                kind: "Popup",
                title: Some("Границы"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 185,
                name: "SpreadsheetDocumentКомандыВыравнивание",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Выравнивание"),
                tooltip: None,
                compact: true,
                layout: GroupLayout::None,
                children: &[],
            },
        ],
    },
    BarNode::Group {
        id: 187,
        name: "SpreadsheetDocumentКомандыГруппы",
        auto: true,
        kind: "Popup",
        title: Some("Группы"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 193,
        name: "SpreadsheetDocumentКомандыИмена",
        auto: true,
        kind: "Popup",
        title: Some("Имена"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 205,
        name: "SpreadsheetDocumentКомандыНастройкиПечати",
        auto: true,
        kind: "Popup",
        title: Some("Настройки печати"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 221,
        name: "SpreadsheetDocumentКомандыРисунки",
        auto: true,
        kind: "Popup",
        title: Some("Рисунки"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 237,
        name: "SpreadsheetDocumentКомандыВыравниваниеРисунков",
        auto: true,
        kind: "Popup",
        title: Some("Выравнивание"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 251,
        name: "SpreadsheetDocumentКомандыРазмер",
        auto: true,
        kind: "Popup",
        title: Some("Размер"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 259,
        name: "SpreadsheetDocumentКомандыРаспределить",
        auto: true,
        kind: "Popup",
        title: Some("Распределить"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 265,
        name: "SpreadsheetDocumentКомандыПорядок",
        auto: true,
        kind: "Popup",
        title: Some("Порядок"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 275,
        name: "SpreadsheetDocumentКомандыПримечания",
        auto: true,
        kind: "Popup",
        title: Some("Примечания"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 285,
        name: "SpreadsheetDocumentКомандыЯчейки",
        auto: true,
        kind: "Popup",
        title: Some("Ячейки"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[
            BarNode::Group {
                id: 287,
                name: "SpreadsheetDocumentКомандыОбъединение",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Объединение"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 289,
                name: "SpreadsheetDocumentКомандыВставить",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Вставить"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 291,
                name: "SpreadsheetDocumentКомандыВставкаСтрок",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Вставка строк"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 293,
                name: "SpreadsheetDocumentКомандыВставкаКолонок",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Вставка колонок"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 295,
                name: "SpreadsheetDocumentКомандыОчистка",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Очистка"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 297,
                name: "SpreadsheetDocumentКомандыОтобразитьСкрытьЯчейки",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Скрытие/отображение ячеек"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
            BarNode::Group {
                id: 299,
                name: "SpreadsheetDocumentКомандыРазмеры",
                auto: true,
                kind: "ButtonGroup",
                title: Some("Размеры"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::None,
                children: &[],
            },
        ],
    },
    BarNode::Group {
        id: 301,
        name: "SpreadsheetDocumentКомандыПрочееОткат",
        auto: true,
        kind: "ButtonGroup",
        title: Some("Прочее: откат"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 303,
        name: "SpreadsheetDocumentКомандыПрочееБуферОбмена",
        auto: true,
        kind: "ButtonGroup",
        title: Some("Прочее: буфер обмена"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 305,
        name: "SpreadsheetDocumentКомандыПрочееСвойства",
        auto: true,
        kind: "ButtonGroup",
        title: Some("Прочее: свойства"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Button(Btn {
        id: 114,
        name: "SpreadsheetDocumentFont",
        auto: false,
        cmd: "1:05e95a55-947e-4dde-a657-16ec11750a2f",
        elem_loc: Some("InCommandBar"),
        not_important: false,
        repres: Some("Picture"),
        hippo_loc: "InCommandBar",
        sticky: false,
        title: "Шрифт",
        tooltip: "Шрифт",
        pic: Some(Pic {
            url: "v8res://core/font.zip",
            gx: Some(0),
        }),
        shortcut: None,
    }),
    BarNode::Group {
        id: 94,
        name: "GroupFormat",
        auto: false,
        kind: "ButtonGroup",
        title: Some("Group format"),
        tooltip: None,
        compact: true,
        layout: GroupLayout::Separators,
        children: &[
            BarNode::Button(Btn {
                id: 108,
                name: "SpreadsheetDocumentBold",
                auto: false,
                cmd: "1:f20eefc2-f819-4ab1-be67-87b3ca2e26e6",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Полужирный",
                tooltip: "Полужирный",
                pic: Some(pic("v8res://mngcore/_formatBold.zip")),
                shortcut: Some(sc(true, false, false, "B")),
            }),
            BarNode::Button(Btn {
                id: 110,
                name: "SpreadsheetDocumentItalic",
                auto: false,
                cmd: "1:a8631f01-318a-4da2-80a9-9075c7524463",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Курсив",
                tooltip: "Курсив",
                pic: Some(pic("v8res://mngcore/_formatItalic.zip")),
                shortcut: Some(sc(true, false, false, "I")),
            }),
            BarNode::Button(Btn {
                id: 112,
                name: "SpreadsheetDocumentUnderline",
                auto: false,
                cmd: "1:85bd789b-0047-46f9-9b2e-845907fc1b1d",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Подчеркивание",
                tooltip: "Подчеркивание",
                pic: Some(pic("v8res://mngcore/_formatUnderline.zip")),
                shortcut: Some(sc(true, false, false, "U")),
            }),
        ],
    },
    BarNode::Group {
        id: 142,
        name: "SpreadsheetDocumentGroup1",
        auto: false,
        kind: "ButtonGroup",
        title: None,
        tooltip: None,
        compact: false,
        layout: GroupLayout::Separators,
        children: &[BarNode::Button(Btn {
            id: 140,
            name: "SpreadsheetDocumentSwitchFmtSimpleStr",
            auto: false,
            cmd: "1:96a49a89-ccb4-4b16-8e6e-1b0e678f67a1",
            elem_loc: Some("InCommandBar"),
            not_important: false,
            repres: Some("Picture"),
            hippo_loc: "InCommandBar",
            sticky: false,
            title: "Форматированная строка",
            tooltip: "Форматированная строка",
            pic: Some(pic("v8res://moxel/_lettersABC.zip")),
            shortcut: Some(sc(true, false, true, "F")),
        })],
    },
    BarNode::Group {
        id: 84,
        name: "GroupAlign",
        auto: false,
        kind: "ButtonGroup",
        title: Some("Group align"),
        tooltip: None,
        compact: true,
        layout: GroupLayout::Separators,
        children: &[
            BarNode::Button(Btn {
                id: 86,
                name: "SpreadsheetDocumentAlignLeft",
                auto: false,
                cmd: "1:87ecfbdd-8e2b-4ba2-a315-0897020f382f",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Влево",
                tooltip: "Выравнивание текста по левому краю",
                pic: Some(pic("v8res://core/_formatAlignLeft.zip")),
                shortcut: Some(sc(true, false, false, "L")),
            }),
            BarNode::Button(Btn {
                id: 92,
                name: "SpreadsheetDocumentAlignCenter",
                auto: false,
                cmd: "1:ab0ebc39-68ee-4034-b2f4-43eee55bd651",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "По центру",
                tooltip: "Выравнивание текста по центру",
                pic: Some(pic("v8res://core/_formatAlignCenter.zip")),
                shortcut: Some(sc(true, false, false, "E")),
            }),
            BarNode::Button(Btn {
                id: 90,
                name: "SpreadsheetDocumentAlignRight",
                auto: false,
                cmd: "1:e428af27-c4f7-4577-b80e-95a79f94322d",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Вправо",
                tooltip: "Выравнивание текста по правому краю",
                pic: Some(pic("v8res://core/_formatAlignRight.zip")),
                shortcut: Some(sc(true, false, false, "R")),
            }),
            BarNode::Button(Btn {
                id: 88,
                name: "SpreadsheetDocumentAlignJustify",
                auto: false,
                cmd: "1:56ae90b6-588f-406e-919c-cc5cc7f86297",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "По ширине",
                tooltip: "Выравнивание по ширине",
                pic: Some(pic("v8res://core/_formatAlignJustify.zip")),
                shortcut: Some(sc(true, false, false, "J")),
            }),
        ],
    },
    BarNode::Group {
        id: 76,
        name: "GroupColors",
        auto: false,
        kind: "ButtonGroup",
        title: Some("Group colors"),
        tooltip: None,
        compact: true,
        layout: GroupLayout::Separators,
        children: &[
            BarNode::Button(Btn {
                id: 82,
                name: "SpreadsheetDocumentTextColor",
                auto: false,
                cmd: "1:71007f7d-1995-44aa-9125-9926e70a35b5",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Цвет текста",
                tooltip: "Изменение цвета текста",
                pic: Some(pic("v8res://core/_formatTextColor.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 80,
                name: "SpreadsheetDocumentBackColor",
                auto: false,
                cmd: "1:17724105-6e59-4d52-8a42-cf0fb4838037",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Цвет фона",
                tooltip: "Изменение цвета фона",
                pic: Some(pic("v8res://core/_formatColorFill.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 78,
                name: "SpreadsheetDocumentBorderColor",
                auto: false,
                cmd: "1:c1c95e8a-37b4-477c-9df1-7bc0fdbc1bd3",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky: true,
                title: "Цвет границы",
                tooltip: "Цвет границы",
                pic: Some(pic("v8res://core/_pencilLine.zip")),
                shortcut: None,
            }),
        ],
    },
    BarNode::Group {
        id: 28,
        name: "SubGroupBorder",
        auto: false,
        kind: "Popup",
        title: Some("Границы"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::Submenu,
        children: &[
            BarNode::Button(Btn {
                id: 6,
                name: "SpreadsheetDocumentBorderLeft",
                auto: false,
                cmd: "1:635136cc-3a47-43d1-8893-d7d536bf37c4",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница слева",
                tooltip: "Граница слева",
                pic: Some(pic("v8res://moxel/_borderLeft.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 26,
                name: "SpreadsheetDocumentBorderTop",
                auto: false,
                cmd: "1:81be7ad1-a93f-4936-92d0-d59c10213f28",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница сверху",
                tooltip: "Граница сверху",
                pic: Some(pic("v8res://moxel/_borderTop.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 22,
                name: "SpreadsheetDocumentBorderRight",
                auto: false,
                cmd: "1:e05dddd1-40ad-44a2-8ae7-0a551f0b1809",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница справа",
                tooltip: "Граница справа",
                pic: Some(pic("v8res://moxel/_borderRight.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 20,
                name: "SpreadsheetDocumentBorderBottom",
                auto: false,
                cmd: "1:5ff37d88-ba18-428c-bf49-9ccde4c46268",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница снизу",
                tooltip: "Граница снизу",
                pic: Some(pic("v8res://moxel/_borderBottom.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 24,
                name: "SpreadsheetDocumentBorderAll",
                auto: false,
                cmd: "1:4efdcc95-9f24-4652-a5ed-febfaa51f135",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница везде",
                tooltip: "Граница везде",
                pic: Some(pic("v8res://moxel/_borderAll.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 18,
                name: "SpreadsheetDocumentBorderOutline",
                auto: false,
                cmd: "1:05183b65-aa1f-401c-ac34-d99a6ff4ff60",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница вокруг",
                tooltip: "Граница вокруг",
                pic: Some(pic("v8res://moxel/_borderOuter.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 16,
                name: "SpreadsheetDocumentBorderInside",
                auto: false,
                cmd: "1:c4713141-07d1-411f-8804-172d4b8c4f01",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Граница внутри",
                tooltip: "Граница внутри",
                pic: Some(pic("v8res://moxel/_borderInner.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 14,
                name: "SpreadsheetDocumentThickBorderOutline",
                auto: false,
                cmd: "1:08872d94-c57a-470f-a050-0d4d81765df2",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Толстая граница вокруг",
                tooltip: "Толстая граница вокруг",
                pic: Some(pic("v8res://moxel/_borderOuterBold.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 10,
                name: "SpreadsheetDocumentThickBorderTop",
                auto: false,
                cmd: "1:a01654df-d7f1-4ec5-8b03-258d953de2e7",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Толстая граница сверху",
                tooltip: "Толстая граница сверху",
                pic: Some(pic("v8res://moxel/_borderTopBold.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 12,
                name: "SpreadsheetDocumentThickBorderBottom",
                auto: false,
                cmd: "1:65ee8b9b-8a0a-4de8-9a71-3a7a8c43c4ba",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Толстая граница снизу",
                tooltip: "Толстая граница снизу",
                pic: Some(pic("v8res://moxel/_borderBottomBold.zip")),
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 8,
                name: "SpreadsheetDocumentBorderNone",
                auto: false,
                cmd: "1:1177792e-7da2-4755-81a9-997f2d0e3dce",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: None,
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Нет границы",
                tooltip: "Нет границы",
                pic: Some(pic("v8res://moxel/_borderClear.zip")),
                shortcut: None,
            }),
        ],
    },
    BarNode::Group {
        id: 30,
        name: "SubGroupCells",
        auto: false,
        kind: "Popup",
        title: Some("Ячейки"),
        tooltip: None,
        compact: false,
        layout: GroupLayout::Submenu,
        children: &[
            BarNode::Button(Btn {
                id: 32,
                name: "SpreadsheetDocumentGoToCell",
                auto: false,
                cmd: "1:25d773e7-9961-49fc-a9c8-527079090143",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Text"),
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Перейти к ячейке...",
                tooltip: "Перейти к заданной ячейке",
                pic: None,
                shortcut: Some(sc(true, false, false, "G")),
            }),
            BarNode::Group {
                id: 40,
                name: "GroupMerge",
                auto: false,
                kind: "ButtonGroup",
                title: Some("Group merge"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::Separators,
                children: &[BarNode::Button(Btn {
                    id: 34,
                    name: "SpreadsheetDocumentMerge",
                    auto: false,
                    cmd: "1:f4df676f-eefb-48bd-9117-83ee6c207cb5",
                    elem_loc: Some("InCommandBar"),
                    not_important: false,
                    repres: Some("Text"),
                    hippo_loc: "InCommandBar",
                    sticky: false,
                    title: "Объединить",
                    tooltip: "Объединить выделенные ячейки, либо разъединить, если они уже были объединены",
                    pic: Some(pic("v8res://moxel/_joinCells.zip")),
                    shortcut: None,
                })],
            },
            BarNode::Button(Btn {
                id: 36,
                name: "SpreadsheetDocumentInsertRows",
                auto: false,
                cmd: "1:e5c3a5a6-695d-41bf-9c88-4367fd2a2a6e",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Text"),
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Раздвинуть",
                tooltip: "Раздвинуть таблицу для вставки ячеек",
                pic: None,
                shortcut: None,
            }),
            BarNode::Button(Btn {
                id: 38,
                name: "SpreadsheetDocumentSplitCell",
                auto: false,
                cmd: "1:02bdf755-7bc7-4e41-a199-f65cef10e6bc",
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Text"),
                hippo_loc: "InCommandBar",
                sticky: false,
                title: "Разбить ячейку",
                tooltip: "Разбить ячейку",
                pic: None,
                shortcut: None,
            }),
            BarNode::Group {
                id: 46,
                name: "GroupInsertRows",
                auto: false,
                kind: "ButtonGroup",
                title: Some("Group insert rows"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::Separators,
                children: &[
                    BarNode::Button(Btn {
                        id: 56,
                        name: "SpreadsheetDocumentInsertRowsTop",
                        auto: false,
                        cmd: "1:4ecc8cf1-2a26-446f-9fb6-93db4ffee068",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Вставить строки сверху",
                        tooltip: "Вставить строки над строками выделения",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 58,
                        name: "SpreadsheetDocumentInsertRowsBottom",
                        auto: false,
                        cmd: "1:1d6dbce7-a813-437b-89b8-450319ed13bd",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Вставить строки снизу",
                        tooltip: "Вставить строки под строками выделения",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 44,
                        name: "SpreadsheetDocumentDeleteRows",
                        auto: false,
                        cmd: "1:7b63d2c2-5b6b-472e-8f6c-7438d952be73",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Удалить строки",
                        tooltip: "Удалить строки",
                        pic: None,
                        shortcut: None,
                    }),
                ],
            },
            BarNode::Group {
                id: 48,
                name: "GroupInsertColumns",
                auto: false,
                kind: "ButtonGroup",
                title: Some("Group insert columns"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::Separators,
                children: &[
                    BarNode::Button(Btn {
                        id: 50,
                        name: "SpreadsheetDocumentInsertColumnsLeft",
                        auto: false,
                        cmd: "1:468dca2b-17be-4657-bae8-64b94fcf6187",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Вставить колонки слева",
                        tooltip: "Вставить колонки слева от колонок выделения",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 54,
                        name: "SpreadsheetDocumentInsertColumnsRight",
                        auto: false,
                        cmd: "1:0a2d962b-5178-4fce-983b-19068b919f41",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Вставить колонки справа",
                        tooltip: "Вставить колонки справа от колонок выделения",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 52,
                        name: "SpreadsheetDocumentDeleteColumns",
                        auto: false,
                        cmd: "1:202efa3a-32e6-482c-8bc9-1a596bdd57f4",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Удалить колонки",
                        tooltip: "Удалить колонки",
                        pic: None,
                        shortcut: None,
                    }),
                ],
            },
            BarNode::Group {
                id: 42,
                name: "GroupClear",
                auto: false,
                kind: "ButtonGroup",
                title: Some("Group clear"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::Separators,
                children: &[
                    BarNode::Button(Btn {
                        id: 60,
                        name: "SpreadsheetDocumentClearAll",
                        auto: false,
                        cmd: "1:59e67a77-8141-42cf-b062-7cb92e210b6d",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Очистить все",
                        tooltip: "Очистить выделенные ячейки",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 62,
                        name: "SpreadsheetDocumentClearContent",
                        auto: false,
                        cmd: "1:7eae9c22-db31-4f27-a56a-b4dd62d21a2c",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Очистить содержимое",
                        tooltip: "Очистить содержимое выделеных ячеек",
                        pic: None,
                        shortcut: None,
                    }),
                ],
            },
            BarNode::Group {
                id: 64,
                name: "GroupShowHide",
                auto: false,
                kind: "ButtonGroup",
                title: Some("Group show hide"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::Separators,
                children: &[
                    BarNode::Button(Btn {
                        id: 66,
                        name: "SpreadsheetDocumentHide",
                        auto: false,
                        cmd: "1:b573b54a-ce87-4078-bd21-4f06709157c6",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Скрыть",
                        tooltip: "Скрыть выделенные строки или колонки",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 68,
                        name: "SpreadsheetDocumentShow",
                        auto: false,
                        cmd: "1:1b680da5-a5ca-4ea7-8db9-df079de39b61",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Отобразить",
                        tooltip: "Отобразить скрытые строки или колонки",
                        pic: None,
                        shortcut: None,
                    }),
                ],
            },
            BarNode::Group {
                id: 70,
                name: "GroupSize",
                auto: false,
                kind: "ButtonGroup",
                title: Some("Group size"),
                tooltip: None,
                compact: false,
                layout: GroupLayout::Separators,
                children: &[
                    BarNode::Button(Btn {
                        id: 72,
                        name: "SpreadsheetDocumentRowHeight",
                        auto: false,
                        cmd: "1:17b9f6bb-74b3-439d-b719-eb236b2fe001",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Высота строк...",
                        tooltip: "Изменение высоты строк",
                        pic: None,
                        shortcut: None,
                    }),
                    BarNode::Button(Btn {
                        id: 74,
                        name: "SpreadsheetDocumentColumnWidth",
                        auto: false,
                        cmd: "1:97407339-2c9f-400b-bd5b-3d97b6d00c21",
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: Some("Text"),
                        hippo_loc: "InCommandBar",
                        sticky: false,
                        title: "Ширина колонок...",
                        tooltip: "Ширина колонок...",
                        pic: None,
                        shortcut: None,
                    }),
                ],
            },
        ],
    },
    BarNode::Group {
        id: 134,
        name: "UndoGroup",
        auto: false,
        kind: "ButtonGroup",
        title: Some("Undo group"),
        tooltip: Some("Undo group"),
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Group {
        id: 118,
        name: "Search",
        auto: false,
        kind: "ButtonGroup",
        title: Some("Search"),
        tooltip: Some("Search"),
        compact: false,
        layout: GroupLayout::Separators,
        children: &[
            BarNode::Button(Btn {
                id: 116,
                name: "Find",
                auto: false,
                cmd: "1:0cf34151-92d3-42fd-954f-5938433908a4",
                elem_loc: Some("InAdditionalSubmenu"),
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Найти...",
                tooltip: "Поиск определенного текста",
                pic: Some(pic("v8res://core/_search.zip")),
                shortcut: Some(sc(true, false, false, "F")),
            }),
            BarNode::Button(Btn {
                id: 120,
                name: "SpreadsheetDocumentFindNext",
                auto: false,
                cmd: "1:29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Найти следующий",
                tooltip: "Повторить предыдущий поиск вперед",
                pic: Some(pic("v8res://core/_searchArrowNext.zip")),
                shortcut: Some(sc(false, false, false, "F3")),
            }),
            BarNode::Button(Btn {
                id: 122,
                name: "SpreadsheetDocumentFindPrevious",
                auto: false,
                cmd: "1:474180f3-c5bd-49bf-bfd4-fddb03918295",
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky: false,
                title: "Найти предыдущий",
                tooltip: "Повторить предыдущий поиск назад",
                pic: Some(pic("v8res://core/_searchArrowPrev.zip")),
                shortcut: Some(sc(false, true, false, "F3")),
            }),
        ],
    },
    BarNode::Group {
        id: 126,
        name: "CopyGroup",
        auto: false,
        kind: "ButtonGroup",
        title: Some("Copy group"),
        tooltip: Some("Copy group"),
        compact: false,
        layout: GroupLayout::None,
        children: &[],
    },
    BarNode::Button(Btn {
        id: 124,
        name: "SpreadsheetDocumentProperties",
        auto: false,
        cmd: "1:be8800c3-8ccf-444a-bbf0-8f3078ff0ded",
        elem_loc: None,
        not_important: true,
        repres: Some("Text"),
        hippo_loc: "InAdditionalSubmenu",
        sticky: false,
        title: "Свойства",
        tooltip: "Свойства",
        pic: Some(pic("v8res://core/_documentHand.zip")),
        shortcut: None,
    }),
];

pub(super) fn write_ext_tooltip(out: &mut String, id: u32, name: &str, ru_suffix: bool) {
    let suffix = if ru_suffix {
        "РасширеннаяПодсказка"
    } else {
        "ExtendedTooltip"
    };
    out.push_str("<lf:predefined><lf:extTooltipRef id=\"");
    out.push_str(&id.to_string());
    out.push_str("\" name=\"");
    escape(name, out);
    out.push_str(suffix);
    out.push_str("\"/></lf:predefined>");
}

fn write_bar_node(out: &mut String, node: &BarNode) {
    match node {
        BarNode::Button(b) => {
            let id_s = b.id.to_string();
            let mut attrs: Vec<(&str, &str)> = vec![("id", &id_s), ("name", b.name)];
            if b.auto {
                attrs.push(("org", "AutoGenerated"));
            }
            attrs.push(("kind", "CommandBarButton"));
            if b.auto {
                attrs.push(("plcm", "mainCmdsLeft"));
            }
            if let Some(loc) = b.elem_loc {
                attrs.push(("locationInCommandBar", loc));
            }
            open(out, "lf:button", &attrs, false);
            leaf(out, "lf:command", &[], b.cmd);
            out.push_str("<lf:commandParam xsi:nil=\"true\"/>");
            write_ext_tooltip(out, b.id + 1, b.name, b.auto);
            end(out, "lf:button");
        }
        BarNode::Group {
            id,
            name,
            auto,
            kind,
            title,
            tooltip,
            compact,
            children,
            ..
        } => {
            let id_s = id.to_string();
            let mut attrs: Vec<(&str, &str)> = vec![("id", &id_s), ("name", name)];
            if *auto {
                attrs.push(("org", "AutoGenerated"));
            }
            attrs.push(("kind", kind));
            open(out, "lf:group", &attrs, false);
            if let Some(t) = title {
                leaf(out, "lf:title", &[], t);
            }
            if let Some(tt) = tooltip {
                leaf(out, "lf:tooltip", &[], tt);
            }
            write_ext_tooltip(out, id + 1, name, *auto);
            if *compact {
                out.push_str("<lf:buttonsData><lf:repres>Compact</lf:repres></lf:buttonsData>");
            }
            for child in *children {
                write_bar_node(out, child);
            }
            end(out, "lf:group");
        }
    }
}

pub(crate) fn elements_spreadsheet(cfg: &Configuration) -> String {
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" lockMode=\"DontBlock\" grouping=\"Vertical\" \
scrollMode=\"useIfNecessary\" commandBarLocation=\"None\" showCommandBar=\"false\" clearEvents=\"true\">"
    ));
    for (uuid, handler) in [
        ("3ccc650e-f631-4cae-8e33-3eaac610b5f9", "OnOpen"),
        ("52dbb775-1631-4fd5-8c55-1615b5881dac", "BeforeClose"),
        ("9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b", "OnCreateAtServer"),
    ] {
        out.push_str(&format!(
            "<lf:event id=\"{uuid}\"><lf:handlers><lf:handler handlerName=\"{handler}\" callType=\"Before\"/></lf:handlers></lf:event>"
        ));
    }
    out.push_str("<lf:navigator id=\"0\" name=\"Navigator\" kind=\"Navigator\"><lf:predefined><lf:extTooltipRef id=\"0\" name=\"NavigatorExtendedTooltip\"/></lf:predefined>");
    for (id, name, title, tooltip, pic_url, cmd_group) in [
        (
            307u32,
            "ВажноеNavigator",
            "Важное",
            "Важное",
            "v8res://mngcore/GroupImpFormNav.zip",
            "0:dc11a6be-de1f-4b64-a7a5-9b17bf4ec9f2",
        ),
        (
            309,
            "ПерейтиNavigator",
            "Перейти",
            "Перейти",
            "v8res://mngcore/GroupGoto.zip",
            "0:eacad741-96b9-4b3a-bf79-dde9ecead1a1",
        ),
        (
            311,
            "СмТакжеNavigator",
            "См. также",
            "Смотри также",
            "v8res://mngcore/GroupSeeAlsoFormNav.zip",
            "0:8ab1540c-0bfa-4fa6-a1e1-5d5069efc7d8",
        ),
    ] {
        out.push_str(&format!(
            "<lf:group id=\"{id}\" name=\"{name}\" org=\"AutoGenerated\" kind=\"Popup\">\
<lf:title>{title}</lf:title><lf:tooltip>{tooltip}</lf:tooltip>"
        ));
        write_ext_tooltip(&mut out, id + 1, name, true);
        out.push_str(&format!(
            "<lf:subMenuData><lf:pic tx=\"0\" ty=\"0\" url=\"{pic_url}\"/>\
<lf:cmdGroups>{cmd_group}</lf:cmdGroups></lf:subMenuData></lf:group>"
        ));
    }
    out.push_str("</lf:navigator>");
    out.push_str(
        "<lf:autoCommandBar id=\"-1\" name=\"ФормаКоманднаяПанель\" kind=\"AutoCommandBar\">",
    );
    for (id, name, cmd) in [
        (
            313u32,
            "ФормаИзменитьФорму",
            "0:198ea630-fda2-4cda-8a23-f999f4c67ee6",
        ),
        (
            315,
            "ФормаСправка",
            "0:39bb0fe9-771d-4dd5-8a6e-2d16984523af",
        ),
    ] {
        out.push_str(&format!(
            "<lf:button id=\"{id}\" name=\"{name}\" org=\"AutoGenerated\" kind=\"CommandBarButton\" plcm=\"mainCmdsLeft\">\
<lf:command>{cmd}</lf:command><lf:commandParam xsi:nil=\"true\"/>"
        ));
        write_ext_tooltip(&mut out, id + 1, name, true);
        out.push_str("</lf:button>");
    }
    out.push_str(
        "<lf:group id=\"317\" name=\"ФормаСоздатьНаОсновании\" org=\"AutoGenerated\" kind=\"Popup\">\
<lf:title>Создать на основании</lf:title><lf:tooltip>Создать на основании</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"318\" name=\"ФормаСоздатьНаОснованииРасширеннаяПодсказка\"/></lf:predefined>\
<lf:subMenuData><lf:cmdGroups>0:dc2ade0f-383e-4c78-85f2-c0dabc0e2dc0</lf:cmdGroups></lf:subMenuData></lf:group>",
    );
    let mut next_id = 319u32;
    for g in cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommandGroup)
        .filter(|o| matches!(o.prop("Category"), Some(Value::Text(c)) if c == "FormCommandBar"))
    {
        let name = format!("Форма{}", g.name);
        let title = g
            .synonym
            .0
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| g.synonym.0.first())
            .map(|(_, t)| t.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or(&g.name);
        let id_s = next_id.to_string();
        open(
            &mut out,
            "lf:group",
            &[
                ("id", &id_s),
                ("name", &name),
                ("org", "AutoGenerated"),
                ("kind", "Popup"),
            ],
            false,
        );
        leaf(&mut out, "lf:title", &[], title);
        write_ext_tooltip(&mut out, next_id + 1, &name, true);
        out.push_str(&format!(
            "<lf:subMenuData><lf:cmdGroups>0:{}</lf:cmdGroups></lf:subMenuData>",
            g.id
        ));
        end(&mut out, "lf:group");
        next_id += 2;
    }
    out.push_str("</lf:autoCommandBar>");
    out.push_str(
        "<lf:group id=\"4\" name=\"CommandPanel\" kind=\"CommandBar\">\
<lf:title>Command panel</lf:title><lf:tooltip>Command panel</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"5\" name=\"CommandPanelExtendedTooltip\"/></lf:predefined>\
<lf:menuData><lf:cmdGroups>1:02023637-7868-4a5f-8576-835a76e0c9ba</lf:cmdGroups></lf:menuData>",
    );
    for node in COMMAND_PANEL {
        write_bar_node(&mut out, node);
    }
    out.push_str("</lf:group>");
    out.push_str(
        "<lf:field id=\"1\" name=\"SpreadsheetDocument\" kind=\"SpreadsheetDocumentField\" \
titleLocation=\"None\" footerHAlign=\"Left\" clearEvents=\"true\">\
<lf:prop><lf:id>1</lf:id></lf:prop><lf:propName>SPREADSHEETDOCUMENT</lf:propName>\
<lf:tdp><v8:Type xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\">mxl:SpreadsheetDocument</v8:Type></lf:tdp><lf:commands>",
    );
    for uuid in FIELD_COMMANDS {
        leaf(&mut out, "lf:uuid", &[], uuid);
    }
    out.push_str(
        "</lf:commands><lf:predefined><lf:contextMenuRef id=\"2\" name=\"SpreadsheetDocumentКонтекстноеМеню\"/></lf:predefined>\
<lf:predefined><lf:extTooltipRef id=\"3\" name=\"SpreadsheetDocumentExtendedTooltip\"/></lf:predefined>\
<lf:spereadsheetData width=\"120\" height=\"40\" showGrid=\"true\" showHdrs=\"true\" showVerScroll=\"true\" \
showHorScroll=\"true\" selectionMode=\"WhenActive\" edit=\"true\" clearEvents=\"true\"/></lf:field></response>",
    );
    out
}

pub(crate) fn picture_manifest(url: &str) -> Option<&'static str> {
    super::hippo::picture_manifest(url)
}

fn write_hippo_node(out: &mut String, parent: &str, node: &BarNode, pics: &mut Vec<&'static str>) {
    match node {
        BarNode::Button(b) => {
            out.push_str(&format!(
                "<hlfl:item name=\"{}\" create=\"true\"><hlfl:parent>{parent}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\"",
                b.name
            ));
            if b.not_important {
                out.push_str(" important=\"false\"");
            }
            if let Some(r) = b.repres {
                out.push_str(&format!(" repres=\"{r}\""));
            }
            out.push_str(&format!(" locationInCommandBar=\"{}\"", b.hippo_loc));
            if b.sticky {
                out.push_str(" sticky=\"true\"");
            }
            out.push('>');
            leaf(out, "hlfl:tooltip", &[], b.tooltip);
            if let Some(s) = b.shortcut {
                out.push_str("<hlfl:shortCut");
                if s.alt {
                    out.push_str(" Alt=\"true\"");
                }
                if s.ctrl {
                    out.push_str(" Ctrl=\"true\"");
                }
                if s.shift {
                    out.push_str(" Shift=\"true\"");
                }
                out.push_str(&format!(
                    "><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></hlfl:shortCut>",
                    s.key
                ));
            }
            if let Some(p) = b.pic {
                if !pics.contains(&p.url) {
                    pics.push(p.url);
                }
                out.push_str("<hlfl:pic");
                if let Some(gx) = p.gx {
                    out.push_str(&format!(" gx=\"{gx}\""));
                }
                out.push_str(&format!(" url=\"{}\"/>", p.url));
            }
            out.push_str(&format!("<hlfl:e formItem=\"{}\">", b.name));
            leaf(out, "hlfl:title", &[], b.title);
            out.push_str("<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
        }
        BarNode::Group {
            name,
            title,
            layout,
            children,
            ..
        } => match layout {
            GroupLayout::None => {}
            GroupLayout::Separators => {
                out.push_str(&format!(
                    "<hlfl:item name=\"{name}#beginSep\" create=\"true\"><hlfl:parent>{parent}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{name}\"/></hlfl:elem></hlfl:item>"
                ));
                for child in *children {
                    write_hippo_node(out, parent, child, pics);
                }
                out.push_str(&format!(
                    "<hlfl:item name=\"{name}#endSep\" create=\"true\"><hlfl:parent>{parent}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{name}\"/></hlfl:elem></hlfl:item>"
                ));
            }
            GroupLayout::Submenu => {
                out.push_str(&format!(
                    "<hlfl:item name=\"{name}\" create=\"true\"><hlfl:parent>{parent}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Submenu\"><hlfl:e formItem=\"{name}\">"
                ));
                if let Some(t) = title {
                    leaf(out, "hlfl:title", &[], t);
                }
                out.push_str("<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
                for child in *children {
                    write_hippo_node(out, name, child, pics);
                }
            }
        },
    }
}

pub(crate) fn layouter_spreadsheet() -> String {
    let mut hippo = String::new();
    let mut pics: Vec<&'static str> = Vec::new();
    hippo.push_str(
        "<hlfl:item name=\"\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:Form\" convRepr=\"DontShow\">\
<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fg grouping=\"Vertical\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandPanel\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"SpreadsheetDocument\">\
<hlfl:e formItem=\"CommandPanel\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
    );
    for node in COMMAND_PANEL {
        write_hippo_node(&mut hippo, "CommandPanel", node, &mut pics);
    }
    hippo.push_str(
        "<hlfl:item name=\"SpreadsheetDocument#richGroup\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"SpreadsheetDocument\"/>\
<hlfl:fe stretch=\"Any\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocument\" create=\"true\"><hlfl:parent>SpreadsheetDocument#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Moxel\" grid=\"true\" headers=\"true\" horScroll=\"UseAlways\" verScroll=\"UseAlways\" \
selShow=\"WhenActive\" edit=\"true\" startDrag=\"true\" drag=\"true\">\
<hlfl:e formItem=\"SpreadsheetDocument\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"120\" height=\"40\" minHeight=\"1\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>SpreadsheetDocumentКонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocumentКонтекстноеМеню\" create=\"true\">\
<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"SpreadsheetDocumentКонтекстноеМеню\"/></hlfl:elem></hlfl:item>",
    );
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><picmnf>"
    ));
    let split = pics.len().min(9);
    let ordered = pics[split..].iter().rev().chain(pics[..split].iter());
    for url in ordered {
        if let Some(m) = picture_manifest(url) {
            out.push_str(m);
        }
    }
    out.push_str("</picmnf><hippo full=\"true\">");
    out.push_str(&hippo);
    out.push_str("</hippo></response>");
    out
}
