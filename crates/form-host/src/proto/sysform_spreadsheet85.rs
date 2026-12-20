use std::collections::HashSet;

use appobj::Application;
use bsl_vm::Execution;
use md_model::{Configuration, MdKind, Value};

use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, window_interface};
use super::sysform::{
    CLIENT_MODULE_CTX, CLIENT_MODULE_WOC, open_spreadsheet_variant, picture_manifest,
    write_ext_tooltip,
};
use super::xml::{PROLOG, end, leaf, open};

pub(crate) const SPREADSHEET85_KEY: &str = "sysForm:SpreadsheetDocumentForm85";
pub(crate) const SPREADSHEET85_FORM_ID: &str = "urn:form:sys:f83b1343-0c77-4ba0-b212-561ce028cf77";
const SPREADSHEET85_MOD_CTX: &str = "urn:module:sysform:f83b1343-0c77-4ba0-b212-561ce028cf77@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const SPREADSHEET85_MOD_WOC: &str = "urn:module:sysform:f83b1343-0c77-4ba0-b212-561ce028cf77@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

pub(crate) fn is_spreadsheet85_key(key: &str) -> bool {
    key == SPREADSHEET85_KEY || key.eq_ignore_ascii_case(SPREADSHEET85_FORM_ID)
}

pub(crate) fn is_spreadsheet85_id(form_id: &str) -> bool {
    form_id.eq_ignore_ascii_case(SPREADSHEET85_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(SPREADSHEET85_MOD_CTX) {
        Some(CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(SPREADSHEET85_MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else {
        None
    }
}

pub(crate) fn open_spreadsheet85(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let iface = window_interface(&app.model().config);
    open_spreadsheet_variant(
        app,
        ex,
        seq,
        tokens,
        SPREADSHEET85_FORM_ID,
        "SpreadsheetDocumentForm85",
        "mngbase/spreadsheetdocument85.lf",
        SPREADSHEET85_MOD_CTX,
        SPREADSHEET85_MOD_WOC,
        iface,
    )
}

const FIELD_COMMANDS_85: &[&str] = &[
    "08fdfb5b-192a-41a9-b57a-9781cd3ef7b6",
    "0c66c888-7512-402c-941d-96bec0e5749a",
    "0e355e57-d603-4ac6-998b-c522c43d3668",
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
enum PicRef {
    Url { url: &'static str, gx: Option<u32> },
    StdRef(&'static str),
}

const fn pic(url: &'static str) -> PicRef {
    PicRef::Url { url, gx: None }
}

#[derive(Clone, Copy)]
struct Btn85 {
    id: u32,
    name: &'static str,
    ru_ext: bool,
    visible: bool,
    cmd: &'static str,
    elem_repres: Option<&'static str>,
    elem_loc: Option<&'static str>,
    not_important: bool,
    repres: Option<&'static str>,
    hippo_loc: &'static str,
    sticky_taxi: bool,
    title_85: &'static str,
    title_taxi: Option<&'static str>,
    tooltip: &'static str,
    pic_85: Option<PicRef>,
    pic_in_taxi: bool,
    shortcut: Option<Shortcut>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupLayout {
    None,
    Separators,
    Submenu,
}

enum Node85 {
    Button(Btn85),
    Group {
        id: u32,
        name: &'static str,
        auto: bool,
        ru_ext: bool,
        kind: &'static str,
        title: Option<&'static str>,
        tooltip: Option<&'static str>,
        compact: bool,
        submenu_repres: Option<&'static str>,
        submenu_pic: Option<PicRef>,
        sticky_taxi: bool,
        hippo_tooltip: bool,
        layout: GroupLayout,
        children: &'static [Node85],
    },
}

const fn empty_auto(
    id: u32,
    name: &'static str,
    kind: &'static str,
    title: &'static str,
    compact: bool,
    children: &'static [Node85],
) -> Node85 {
    Node85::Group {
        id,
        name,
        auto: true,
        ru_ext: true,
        kind,
        title: Some(title),
        tooltip: None,
        compact,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::None,
        children,
    }
}

const COMMAND_PANEL_85: &[Node85] = &[
    empty_auto(
        172,
        "SpreadsheetDocumentКомандыПечать",
        "ButtonGroup",
        "Печать",
        false,
        &[],
    ),
    empty_auto(
        174,
        "SpreadsheetDocumentКомандыПрочее",
        "ButtonGroup",
        "Прочее",
        false,
        &[],
    ),
    empty_auto(
        176,
        "SpreadsheetDocumentКомандыВид",
        "Popup",
        "Вид",
        false,
        &[],
    ),
    empty_auto(
        194,
        "SpreadsheetDocumentКомандыФорматирование",
        "Popup",
        "Форматирование",
        false,
        &[
            empty_auto(
                196,
                "SpreadsheetDocumentКомандыШрифт",
                "ButtonGroup",
                "Шрифт",
                true,
                &[],
            ),
            empty_auto(
                198,
                "SpreadsheetDocumentКомандыГраницы",
                "Popup",
                "Границы",
                false,
                &[],
            ),
            empty_auto(
                200,
                "SpreadsheetDocumentКомандыВыравнивание",
                "ButtonGroup",
                "Выравнивание",
                true,
                &[],
            ),
        ],
    ),
    empty_auto(
        202,
        "SpreadsheetDocumentКомандыГруппы",
        "Popup",
        "Группы",
        false,
        &[],
    ),
    empty_auto(
        208,
        "SpreadsheetDocumentКомандыИмена",
        "Popup",
        "Имена",
        false,
        &[],
    ),
    empty_auto(
        220,
        "SpreadsheetDocumentКомандыНастройкиПечати",
        "Popup",
        "Настройки печати",
        false,
        &[],
    ),
    empty_auto(
        236,
        "SpreadsheetDocumentКомандыРисунки",
        "Popup",
        "Рисунки",
        false,
        &[],
    ),
    empty_auto(
        252,
        "SpreadsheetDocumentКомандыВыравниваниеРисунков",
        "Popup",
        "Выравнивание",
        false,
        &[],
    ),
    empty_auto(
        266,
        "SpreadsheetDocumentКомандыРазмер",
        "Popup",
        "Размер",
        false,
        &[],
    ),
    empty_auto(
        274,
        "SpreadsheetDocumentКомандыРаспределить",
        "Popup",
        "Распределить",
        false,
        &[],
    ),
    empty_auto(
        280,
        "SpreadsheetDocumentКомандыПорядок",
        "Popup",
        "Порядок",
        false,
        &[],
    ),
    empty_auto(
        290,
        "SpreadsheetDocumentКомандыПримечания",
        "Popup",
        "Примечания",
        false,
        &[],
    ),
    empty_auto(
        300,
        "SpreadsheetDocumentКомандыЯчейки",
        "Popup",
        "Ячейки",
        false,
        &[
            empty_auto(
                302,
                "SpreadsheetDocumentКомандыОбъединение",
                "ButtonGroup",
                "Объединение",
                false,
                &[],
            ),
            empty_auto(
                304,
                "SpreadsheetDocumentКомандыВставить",
                "ButtonGroup",
                "Вставить",
                false,
                &[],
            ),
            empty_auto(
                306,
                "SpreadsheetDocumentКомандыВставкаСтрок",
                "ButtonGroup",
                "Вставка строк",
                false,
                &[],
            ),
            empty_auto(
                308,
                "SpreadsheetDocumentКомандыВставкаКолонок",
                "ButtonGroup",
                "Вставка колонок",
                false,
                &[],
            ),
            empty_auto(
                310,
                "SpreadsheetDocumentКомандыОчистка",
                "ButtonGroup",
                "Очистка",
                false,
                &[],
            ),
            empty_auto(
                312,
                "SpreadsheetDocumentКомандыОтобразитьСкрытьЯчейки",
                "ButtonGroup",
                "Скрытие/отображение ячеек",
                false,
                &[],
            ),
            empty_auto(
                314,
                "SpreadsheetDocumentКомандыРазмеры",
                "ButtonGroup",
                "Размеры",
                false,
                &[],
            ),
        ],
    ),
    empty_auto(
        316,
        "SpreadsheetDocumentКомандыПрочееОткат",
        "ButtonGroup",
        "Прочее: откат",
        false,
        &[],
    ),
    empty_auto(
        318,
        "SpreadsheetDocumentКомандыПрочееБуферОбмена",
        "ButtonGroup",
        "Прочее: буфер обмена",
        false,
        &[],
    ),
    empty_auto(
        320,
        "SpreadsheetDocumentКомандыПрочееСвойства",
        "ButtonGroup",
        "Прочее: свойства",
        false,
        &[],
    ),
    Node85::Button(Btn85 {
        id: 114,
        name: "SpreadsheetDocumentFont",
        ru_ext: false,
        visible: true,
        cmd: "1:05e95a55-947e-4dde-a657-16ec11750a2f",
        elem_repres: None,
        elem_loc: Some("InCommandBar"),
        not_important: false,
        repres: Some("Picture"),
        hippo_loc: "InCommandBar",
        sticky_taxi: false,
        title_85: "Шрифт",
        title_taxi: None,
        tooltip: "Шрифт",
        pic_85: Some(PicRef::Url {
            url: "v8res://core/font.zip",
            gx: Some(0),
        }),
        pic_in_taxi: true,
        shortcut: None,
    }),
    Node85::Group {
        id: 94,
        name: "GroupFormat",
        auto: false,
        ru_ext: false,
        kind: "ButtonGroup",
        title: Some("Group format"),
        tooltip: None,
        compact: true,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::Separators,
        children: &[
            Node85::Button(Btn85 {
                id: 108,
                name: "SpreadsheetDocumentBold",
                ru_ext: false,
                visible: true,
                cmd: "1:f20eefc2-f819-4ab1-be67-87b3ca2e26e6",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Полужирный",
                title_taxi: None,
                tooltip: "Полужирный",
                pic_85: Some(pic("v8res://mngcore/_formatBold.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "B")),
            }),
            Node85::Button(Btn85 {
                id: 110,
                name: "SpreadsheetDocumentItalic",
                ru_ext: false,
                visible: true,
                cmd: "1:a8631f01-318a-4da2-80a9-9075c7524463",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Курсив",
                title_taxi: None,
                tooltip: "Курсив",
                pic_85: Some(pic("v8res://mngcore/_formatItalic.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "I")),
            }),
            Node85::Button(Btn85 {
                id: 112,
                name: "SpreadsheetDocumentUnderline",
                ru_ext: false,
                visible: true,
                cmd: "1:85bd789b-0047-46f9-9b2e-845907fc1b1d",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Подчеркивание",
                title_taxi: None,
                tooltip: "Подчеркивание",
                pic_85: Some(pic("v8res://mngcore/_formatUnderline.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "U")),
            }),
            Node85::Button(Btn85 {
                id: 82,
                name: "SpreadsheetDocumentTextColor",
                ru_ext: false,
                visible: true,
                cmd: "1:71007f7d-1995-44aa-9125-9926e70a35b5",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Цвет текста",
                title_taxi: None,
                tooltip: "Изменение цвета текста",
                pic_85: Some(pic("v8res://core/_formatTextColor.zip")),
                pic_in_taxi: true,
                shortcut: None,
            }),
        ],
    },
    Node85::Group {
        id: 142,
        name: "SpreadsheetDocumentGroup1",
        auto: false,
        ru_ext: false,
        kind: "ButtonGroup",
        title: None,
        tooltip: None,
        compact: false,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::Separators,
        children: &[Node85::Button(Btn85 {
            id: 140,
            name: "SpreadsheetDocumentSwitchFmtSimpleStr",
            ru_ext: false,
            visible: true,
            cmd: "1:96a49a89-ccb4-4b16-8e6e-1b0e678f67a1",
            elem_repres: None,
            elem_loc: Some("InCommandBar"),
            not_important: false,
            repres: Some("Picture"),
            hippo_loc: "InCommandBar",
            sticky_taxi: false,
            title_85: "Форматированная строка",
            title_taxi: None,
            tooltip: "Форматированная строка",
            pic_85: Some(pic("v8res://moxel/_lettersABC.zip")),
            pic_in_taxi: true,
            shortcut: Some(sc(true, false, true, "F")),
        })],
    },
    Node85::Group {
        id: 84,
        name: "GroupAlign",
        auto: false,
        ru_ext: false,
        kind: "ButtonGroup",
        title: Some("Group align"),
        tooltip: None,
        compact: true,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::Separators,
        children: &[
            Node85::Button(Btn85 {
                id: 86,
                name: "SpreadsheetDocumentAlignLeft",
                ru_ext: false,
                visible: true,
                cmd: "1:87ecfbdd-8e2b-4ba2-a315-0897020f382f",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Влево",
                title_taxi: None,
                tooltip: "Выравнивание текста по левому краю",
                pic_85: Some(pic("v8res://core/_formatAlignLeft.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "L")),
            }),
            Node85::Button(Btn85 {
                id: 92,
                name: "SpreadsheetDocumentAlignCenter",
                ru_ext: false,
                visible: true,
                cmd: "1:ab0ebc39-68ee-4034-b2f4-43eee55bd651",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "По центру",
                title_taxi: None,
                tooltip: "Выравнивание текста по центру",
                pic_85: Some(pic("v8res://core/_formatAlignCenter.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "E")),
            }),
            Node85::Button(Btn85 {
                id: 90,
                name: "SpreadsheetDocumentAlignRight",
                ru_ext: false,
                visible: true,
                cmd: "1:e428af27-c4f7-4577-b80e-95a79f94322d",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Вправо",
                title_taxi: None,
                tooltip: "Выравнивание текста по правому краю",
                pic_85: Some(pic("v8res://core/_formatAlignRight.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "R")),
            }),
            Node85::Button(Btn85 {
                id: 88,
                name: "SpreadsheetDocumentAlignJustify",
                ru_ext: false,
                visible: true,
                cmd: "1:56ae90b6-588f-406e-919c-cc5cc7f86297",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "По ширине",
                title_taxi: None,
                tooltip: "Выравнивание по ширине",
                pic_85: Some(pic("v8res://core/_formatAlignJustify.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "J")),
            }),
        ],
    },
    Node85::Group {
        id: 76,
        name: "GroupColors",
        auto: false,
        ru_ext: false,
        kind: "ButtonGroup",
        title: Some("Group colors"),
        tooltip: None,
        compact: true,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::Separators,
        children: &[
            Node85::Button(Btn85 {
                id: 80,
                name: "SpreadsheetDocumentBackColor",
                ru_ext: false,
                visible: true,
                cmd: "1:17724105-6e59-4d52-8a42-cf0fb4838037",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Цвет фона",
                title_taxi: None,
                tooltip: "Изменение цвета фона",
                pic_85: Some(pic("v8res://core/_formatColorFill.zip")),
                pic_in_taxi: true,
                shortcut: None,
            }),
            Node85::Group {
                id: 28,
                name: "SubGroupBorder",
                auto: false,
                ru_ext: false,
                kind: "Popup",
                title: Some("Границы"),
                tooltip: None,
                compact: false,
                submenu_repres: Some("Picture"),
                submenu_pic: Some(pic("v8res://moxel/_borderAll.zip")),
                sticky_taxi: true,
                hippo_tooltip: false,
                layout: GroupLayout::Submenu,
                children: &[
                    Node85::Button(Btn85 {
                        id: 6,
                        name: "SpreadsheetDocumentBorderLeft",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:635136cc-3a47-43d1-8893-d7d536bf37c4",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница слева",
                        title_taxi: None,
                        tooltip: "Граница слева",
                        pic_85: Some(pic("v8res://moxel/_borderLeft.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 26,
                        name: "SpreadsheetDocumentBorderTop",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:81be7ad1-a93f-4936-92d0-d59c10213f28",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница сверху",
                        title_taxi: None,
                        tooltip: "Граница сверху",
                        pic_85: Some(pic("v8res://moxel/_borderTop.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 22,
                        name: "SpreadsheetDocumentBorderRight",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:e05dddd1-40ad-44a2-8ae7-0a551f0b1809",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница справа",
                        title_taxi: None,
                        tooltip: "Граница справа",
                        pic_85: Some(pic("v8res://moxel/_borderRight.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 20,
                        name: "SpreadsheetDocumentBorderBottom",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:5ff37d88-ba18-428c-bf49-9ccde4c46268",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница снизу",
                        title_taxi: None,
                        tooltip: "Граница снизу",
                        pic_85: Some(pic("v8res://moxel/_borderBottom.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 24,
                        name: "SpreadsheetDocumentBorderAll",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:4efdcc95-9f24-4652-a5ed-febfaa51f135",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница везде",
                        title_taxi: None,
                        tooltip: "Граница везде",
                        pic_85: Some(pic("v8res://moxel/_borderAll.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 18,
                        name: "SpreadsheetDocumentBorderOutline",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:05183b65-aa1f-401c-ac34-d99a6ff4ff60",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница вокруг",
                        title_taxi: None,
                        tooltip: "Граница вокруг",
                        pic_85: Some(pic("v8res://moxel/_borderOuter.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 16,
                        name: "SpreadsheetDocumentBorderInside",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:c4713141-07d1-411f-8804-172d4b8c4f01",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Граница внутри",
                        title_taxi: None,
                        tooltip: "Граница внутри",
                        pic_85: Some(pic("v8res://moxel/_borderInner.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 14,
                        name: "SpreadsheetDocumentThickBorderOutline",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:08872d94-c57a-470f-a050-0d4d81765df2",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Толстая граница вокруг",
                        title_taxi: None,
                        tooltip: "Толстая граница вокруг",
                        pic_85: Some(pic("v8res://moxel/_borderOuterBold.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 10,
                        name: "SpreadsheetDocumentThickBorderTop",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:a01654df-d7f1-4ec5-8b03-258d953de2e7",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Толстая граница сверху",
                        title_taxi: None,
                        tooltip: "Толстая граница сверху",
                        pic_85: Some(pic("v8res://moxel/_borderTopBold.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 12,
                        name: "SpreadsheetDocumentThickBorderBottom",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:65ee8b9b-8a0a-4de8-9a71-3a7a8c43c4ba",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Толстая граница снизу",
                        title_taxi: None,
                        tooltip: "Толстая граница снизу",
                        pic_85: Some(pic("v8res://moxel/_borderBottomBold.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                    Node85::Button(Btn85 {
                        id: 8,
                        name: "SpreadsheetDocumentBorderNone",
                        ru_ext: false,
                        visible: true,
                        cmd: "1:1177792e-7da2-4755-81a9-997f2d0e3dce",
                        elem_repres: None,
                        elem_loc: Some("InCommandBar"),
                        not_important: false,
                        repres: None,
                        hippo_loc: "InCommandBar",
                        sticky_taxi: false,
                        title_85: "Нет границы",
                        title_taxi: None,
                        tooltip: "Нет границы",
                        pic_85: Some(pic("v8res://moxel/_borderClear.zip")),
                        pic_in_taxi: true,
                        shortcut: None,
                    }),
                ],
            },
            Node85::Button(Btn85 {
                id: 78,
                name: "SpreadsheetDocumentBorderColor",
                ru_ext: false,
                visible: true,
                cmd: "1:c1c95e8a-37b4-477c-9df1-7bc0fdbc1bd3",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Цвет границы",
                title_taxi: None,
                tooltip: "Цвет границы",
                pic_85: Some(pic("v8res://core/_pencilLine.zip")),
                pic_in_taxi: true,
                shortcut: None,
            }),
            Node85::Button(Btn85 {
                id: 34,
                name: "SpreadsheetDocumentMerge",
                ru_ext: false,
                visible: true,
                cmd: "1:f4df676f-eefb-48bd-9117-83ee6c207cb5",
                elem_repres: Some("Picture"),
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Picture"),
                hippo_loc: "InCommandBar",
                sticky_taxi: true,
                title_85: "Объединить",
                title_taxi: None,
                tooltip: "Объединить выделенные ячейки, либо разъединить, если они уже были объединены",
                pic_85: Some(pic("v8res://moxel/_joinCells.zip")),
                pic_in_taxi: true,
                shortcut: None,
            }),
        ],
    },
    Node85::Group {
        id: 169,
        name: "GroupCells",
        auto: false,
        ru_ext: true,
        kind: "ButtonGroup",
        title: Some("Group cells"),
        tooltip: Some("Group cells"),
        compact: false,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::Separators,
        children: &[Node85::Group {
            id: 30,
            name: "SubGroupCells",
            auto: false,
            ru_ext: false,
            kind: "Popup",
            title: Some("Ячейки"),
            tooltip: None,
            compact: false,
            submenu_repres: None,
            submenu_pic: None,
            sticky_taxi: false,
            hippo_tooltip: false,
            layout: GroupLayout::Submenu,
            children: &[
                Node85::Button(Btn85 {
                    id: 32,
                    name: "SpreadsheetDocumentGoToCell",
                    ru_ext: false,
                    visible: true,
                    cmd: "1:25d773e7-9961-49fc-a9c8-527079090143",
                    elem_repres: None,
                    elem_loc: Some("InCommandBar"),
                    not_important: false,
                    repres: Some("Text"),
                    hippo_loc: "InCommandBar",
                    sticky_taxi: false,
                    title_85: "Перейти к ячейке...",
                    title_taxi: None,
                    tooltip: "Перейти к заданной ячейке",
                    pic_85: None,
                    pic_in_taxi: false,
                    shortcut: Some(sc(true, false, false, "G")),
                }),
                Node85::Button(Btn85 {
                    id: 36,
                    name: "SpreadsheetDocumentInsertRows",
                    ru_ext: false,
                    visible: true,
                    cmd: "1:e5c3a5a6-695d-41bf-9c88-4367fd2a2a6e",
                    elem_repres: None,
                    elem_loc: Some("InCommandBar"),
                    not_important: false,
                    repres: Some("Text"),
                    hippo_loc: "InCommandBar",
                    sticky_taxi: false,
                    title_85: "Вставить ячейки",
                    title_taxi: Some("Раздвинуть"),
                    tooltip: "Раздвинуть таблицу для вставки ячеек",
                    pic_85: Some(pic("v8res://moxel/_insertCell.zip")),
                    pic_in_taxi: false,
                    shortcut: None,
                }),
                Node85::Button(Btn85 {
                    id: 38,
                    name: "SpreadsheetDocumentSplitCell",
                    ru_ext: false,
                    visible: true,
                    cmd: "1:02bdf755-7bc7-4e41-a199-f65cef10e6bc",
                    elem_repres: None,
                    elem_loc: Some("InCommandBar"),
                    not_important: false,
                    repres: Some("Text"),
                    hippo_loc: "InCommandBar",
                    sticky_taxi: false,
                    title_85: "Разбить ячейку",
                    title_taxi: None,
                    tooltip: "Разбить ячейку",
                    pic_85: Some(pic("v8res://moxel/_splitCell.zip")),
                    pic_in_taxi: false,
                    shortcut: None,
                }),
                Node85::Group {
                    id: 46,
                    name: "GroupInsertRows",
                    auto: false,
                    ru_ext: false,
                    kind: "ButtonGroup",
                    title: Some("Group insert rows"),
                    tooltip: None,
                    compact: false,
                    submenu_repres: None,
                    submenu_pic: None,
                    sticky_taxi: false,
                    hippo_tooltip: false,
                    layout: GroupLayout::Separators,
                    children: &[
                        Node85::Button(Btn85 {
                            id: 56,
                            name: "SpreadsheetDocumentInsertRowsTop",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:4ecc8cf1-2a26-446f-9fb6-93db4ffee068",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Вставить строки выше",
                            title_taxi: Some("Вставить строки сверху"),
                            tooltip: "Вставить строки над строками выделения",
                            pic_85: Some(pic("v8res://moxel/_insertRowsAbove.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 58,
                            name: "SpreadsheetDocumentInsertRowsBottom",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:1d6dbce7-a813-437b-89b8-450319ed13bd",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Вставить строки ниже",
                            title_taxi: Some("Вставить строки снизу"),
                            tooltip: "Вставить строки под строками выделения",
                            pic_85: Some(pic("v8res://moxel/_insertRowsBelow.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 44,
                            name: "SpreadsheetDocumentDeleteRows",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:7b63d2c2-5b6b-472e-8f6c-7438d952be73",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Удалить строки",
                            title_taxi: None,
                            tooltip: "Удалить строки",
                            pic_85: None,
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                    ],
                },
                Node85::Group {
                    id: 48,
                    name: "GroupInsertColumns",
                    auto: false,
                    ru_ext: false,
                    kind: "ButtonGroup",
                    title: Some("Group insert columns"),
                    tooltip: None,
                    compact: false,
                    submenu_repres: None,
                    submenu_pic: None,
                    sticky_taxi: false,
                    hippo_tooltip: false,
                    layout: GroupLayout::Separators,
                    children: &[
                        Node85::Button(Btn85 {
                            id: 50,
                            name: "SpreadsheetDocumentInsertColumnsLeft",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:468dca2b-17be-4657-bae8-64b94fcf6187",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Вставить колонки слева",
                            title_taxi: None,
                            tooltip: "Вставить колонки слева от колонок выделения",
                            pic_85: Some(pic("v8res://moxel/_insertColumnsLeft.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 54,
                            name: "SpreadsheetDocumentInsertColumnsRight",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:0a2d962b-5178-4fce-983b-19068b919f41",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Вставить колонки справа",
                            title_taxi: None,
                            tooltip: "Вставить колонки справа от колонок выделения",
                            pic_85: Some(pic("v8res://moxel/_insertColumnsRight.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 52,
                            name: "SpreadsheetDocumentDeleteColumns",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:202efa3a-32e6-482c-8bc9-1a596bdd57f4",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Удалить колонки",
                            title_taxi: None,
                            tooltip: "Удалить колонки",
                            pic_85: None,
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                    ],
                },
                Node85::Group {
                    id: 42,
                    name: "GroupClear",
                    auto: false,
                    ru_ext: false,
                    kind: "ButtonGroup",
                    title: Some("Group clear"),
                    tooltip: None,
                    compact: false,
                    submenu_repres: None,
                    submenu_pic: None,
                    sticky_taxi: false,
                    hippo_tooltip: false,
                    layout: GroupLayout::Separators,
                    children: &[
                        Node85::Button(Btn85 {
                            id: 60,
                            name: "SpreadsheetDocumentClearAll",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:59e67a77-8141-42cf-b062-7cb92e210b6d",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Очистить все",
                            title_taxi: None,
                            tooltip: "Очистить выделенные ячейки",
                            pic_85: None,
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 62,
                            name: "SpreadsheetDocumentClearContent",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:7eae9c22-db31-4f27-a56a-b4dd62d21a2c",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Очистить содержимое",
                            title_taxi: None,
                            tooltip: "Очистить содержимое выделеных ячеек",
                            pic_85: None,
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                    ],
                },
                Node85::Group {
                    id: 64,
                    name: "GroupShowHide",
                    auto: false,
                    ru_ext: false,
                    kind: "ButtonGroup",
                    title: Some("Group show hide"),
                    tooltip: None,
                    compact: false,
                    submenu_repres: None,
                    submenu_pic: None,
                    sticky_taxi: false,
                    hippo_tooltip: false,
                    layout: GroupLayout::Separators,
                    children: &[
                        Node85::Button(Btn85 {
                            id: 66,
                            name: "SpreadsheetDocumentHide",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:b573b54a-ce87-4078-bd21-4f06709157c6",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Скрыть",
                            title_taxi: None,
                            tooltip: "Скрыть выделенные строки или колонки",
                            pic_85: Some(pic("v8res://moxel/_hide.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 68,
                            name: "SpreadsheetDocumentShow",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:1b680da5-a5ca-4ea7-8db9-df079de39b61",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Отобразить",
                            title_taxi: None,
                            tooltip: "Отобразить скрытые строки или колонки",
                            pic_85: Some(pic("v8res://moxel/_show.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                    ],
                },
                Node85::Group {
                    id: 70,
                    name: "GroupSize",
                    auto: false,
                    ru_ext: false,
                    kind: "ButtonGroup",
                    title: Some("Group size"),
                    tooltip: None,
                    compact: false,
                    submenu_repres: None,
                    submenu_pic: None,
                    sticky_taxi: false,
                    hippo_tooltip: false,
                    layout: GroupLayout::Separators,
                    children: &[
                        Node85::Button(Btn85 {
                            id: 72,
                            name: "SpreadsheetDocumentRowHeight",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:17b9f6bb-74b3-439d-b719-eb236b2fe001",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Высота строк...",
                            title_taxi: None,
                            tooltip: "Изменение высоты строк",
                            pic_85: Some(pic("v8res://moxel/_rowHeight.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                        Node85::Button(Btn85 {
                            id: 74,
                            name: "SpreadsheetDocumentColumnWidth",
                            ru_ext: false,
                            visible: true,
                            cmd: "1:97407339-2c9f-400b-bd5b-3d97b6d00c21",
                            elem_repres: None,
                            elem_loc: Some("InCommandBar"),
                            not_important: false,
                            repres: Some("Text"),
                            hippo_loc: "InCommandBar",
                            sticky_taxi: false,
                            title_85: "Ширина колонок...",
                            title_taxi: None,
                            tooltip: "Ширина колонок...",
                            pic_85: Some(pic("v8res://moxel/_columnWidth.zip")),
                            pic_in_taxi: false,
                            shortcut: None,
                        }),
                    ],
                },
                Node85::Button(Btn85 {
                    id: 124,
                    name: "SpreadsheetDocumentProperties",
                    ru_ext: false,
                    visible: true,
                    cmd: "1:be8800c3-8ccf-444a-bbf0-8f3078ff0ded",
                    elem_repres: None,
                    elem_loc: Some("InCommandBar"),
                    not_important: false,
                    repres: Some("Text"),
                    hippo_loc: "InCommandBar",
                    sticky_taxi: false,
                    title_85: "Свойства",
                    title_taxi: None,
                    tooltip: "Свойства",
                    pic_85: Some(pic("v8res://core/_documentHand.zip")),
                    pic_in_taxi: true,
                    shortcut: None,
                }),
            ],
        }],
    },
    Node85::Group {
        id: 118,
        name: "Search",
        auto: false,
        ru_ext: false,
        kind: "Popup",
        title: Some("Поиск"),
        tooltip: Some("Search"),
        compact: false,
        submenu_repres: Some("Picture"),
        submenu_pic: Some(PicRef::StdRef("Find")),
        sticky_taxi: false,
        hippo_tooltip: true,
        layout: GroupLayout::Submenu,
        children: &[
            Node85::Button(Btn85 {
                id: 116,
                name: "Find",
                ru_ext: false,
                visible: true,
                cmd: "1:0cf34151-92d3-42fd-954f-5938433908a4",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Text"),
                hippo_loc: "InCommandBar",
                sticky_taxi: false,
                title_85: "Найти...",
                title_taxi: None,
                tooltip: "Поиск определенного текста",
                pic_85: Some(pic("v8res://core/_search.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, false, false, "F")),
            }),
            Node85::Button(Btn85 {
                id: 120,
                name: "SpreadsheetDocumentFindNext",
                ru_ext: false,
                visible: true,
                cmd: "1:29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Text"),
                hippo_loc: "InCommandBar",
                sticky_taxi: false,
                title_85: "Найти следующий",
                title_taxi: None,
                tooltip: "Повторить предыдущий поиск вперед",
                pic_85: Some(pic("v8res://core/_searchArrowNext.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(false, false, false, "F3")),
            }),
            Node85::Button(Btn85 {
                id: 122,
                name: "SpreadsheetDocumentFindPrevious",
                ru_ext: false,
                visible: true,
                cmd: "1:474180f3-c5bd-49bf-bfd4-fddb03918295",
                elem_repres: None,
                elem_loc: Some("InCommandBar"),
                not_important: false,
                repres: Some("Text"),
                hippo_loc: "InCommandBar",
                sticky_taxi: false,
                title_85: "Найти предыдущий",
                title_taxi: None,
                tooltip: "Повторить предыдущий поиск назад",
                pic_85: Some(pic("v8res://core/_searchArrowPrev.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(false, true, false, "F3")),
            }),
        ],
    },
    Node85::Group {
        id: 145,
        name: "GroupGroup",
        auto: false,
        ru_ext: true,
        kind: "Popup",
        title: Some("Группы"),
        tooltip: Some("Group group"),
        compact: false,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: true,
        layout: GroupLayout::Submenu,
        children: &[
            Node85::Button(Btn85 {
                id: 149,
                name: "SpreadsheetDocumentСвернутьВсеГруппы",
                ru_ext: true,
                visible: false,
                cmd: "1:ff5c34f8-b172-4ef2-91d3-48283a66a725",
                elem_repres: None,
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky_taxi: false,
                title_85: "Свернуть все группы",
                title_taxi: None,
                tooltip: "Свернуть все группы",
                pic_85: Some(pic("v8res://core/_arrowFold.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, true, false, "NumSubtract")),
            }),
            Node85::Button(Btn85 {
                id: 147,
                name: "SpreadsheetDocumentРазвернутьВсеГруппы",
                ru_ext: true,
                visible: false,
                cmd: "1:12acffde-8389-4e5e-bd86-ff248262d84a",
                elem_repres: None,
                elem_loc: None,
                not_important: true,
                repres: Some("Text"),
                hippo_loc: "InAdditionalSubmenu",
                sticky_taxi: false,
                title_85: "Развернуть все группы",
                title_taxi: None,
                tooltip: "Развернуть все группы",
                pic_85: Some(pic("v8res://core/_arrowUnfold.zip")),
                pic_in_taxi: true,
                shortcut: Some(sc(true, true, false, "NumAdd")),
            }),
        ],
    },
    Node85::Group {
        id: 134,
        name: "UndoGroup",
        auto: false,
        ru_ext: false,
        kind: "ButtonGroup",
        title: Some("Undo group"),
        tooltip: Some("Undo group"),
        compact: false,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::None,
        children: &[],
    },
    Node85::Group {
        id: 126,
        name: "CopyGroup",
        auto: false,
        ru_ext: false,
        kind: "ButtonGroup",
        title: Some("Copy group"),
        tooltip: Some("Copy group"),
        compact: false,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::None,
        children: &[],
    },
    Node85::Group {
        id: 155,
        name: "OtherGroup",
        auto: false,
        ru_ext: true,
        kind: "ButtonGroup",
        title: Some("Other group"),
        tooltip: Some("Other group"),
        compact: false,
        submenu_repres: None,
        submenu_pic: None,
        sticky_taxi: false,
        hippo_tooltip: false,
        layout: GroupLayout::Separators,
        children: &[Node85::Button(Btn85 {
            id: 153,
            name: "SpreadsheetDocumentПараметрыСтраницы",
            ru_ext: true,
            visible: false,
            cmd: "1:41c1bb40-1027-4fd1-a19e-17976100e64b",
            elem_repres: None,
            elem_loc: None,
            not_important: true,
            repres: Some("Text"),
            hippo_loc: "InAdditionalSubmenu",
            sticky_taxi: false,
            title_85: "Параметры страницы...",
            title_taxi: None,
            tooltip: "Установка параметров страницы документов",
            pic_85: Some(pic("v8res://core/_arrowsFromCenter.zip")),
            pic_in_taxi: true,
            shortcut: None,
        })],
    },
    Node85::Button(Btn85 {
        id: 167,
        name: "SpreadsheetDocumentПредварительныйПросмотр",
        ru_ext: true,
        visible: false,
        cmd: "1:5aa38159-2001-42ae-8451-f8cabe0762c3",
        elem_repres: None,
        elem_loc: None,
        not_important: true,
        repres: Some("Text"),
        hippo_loc: "InAdditionalSubmenu",
        sticky_taxi: false,
        title_85: "Предварительный просмотр...",
        title_taxi: None,
        tooltip: "Предварительный просмотр документа перед печатью",
        pic_85: Some(pic("v8res://core/_documentSearch.zip")),
        pic_in_taxi: true,
        shortcut: None,
    }),
    Node85::Button(Btn85 {
        id: 165,
        name: "SpreadsheetDocumentПечать",
        ru_ext: true,
        visible: false,
        cmd: "1:d673d512-f71a-48a6-ae5d-527a64ffd813",
        elem_repres: None,
        elem_loc: None,
        not_important: true,
        repres: Some("Text"),
        hippo_loc: "InAdditionalSubmenu",
        sticky_taxi: false,
        title_85: "Печать...",
        title_taxi: None,
        tooltip: "Печать документа",
        pic_85: Some(pic("v8res://core/_print1.zip")),
        pic_in_taxi: true,
        shortcut: Some(sc(true, false, false, "P")),
    }),
    Node85::Button(Btn85 {
        id: 163,
        name: "SpreadsheetDocumentСохранить",
        ru_ext: true,
        visible: false,
        cmd: "1:d8e20c4d-3519-49aa-80e5-d6d66fee741a",
        elem_repres: None,
        elem_loc: None,
        not_important: true,
        repres: Some("Text"),
        hippo_loc: "InAdditionalSubmenu",
        sticky_taxi: false,
        title_85: "Сохранить",
        title_taxi: None,
        tooltip: "Сохранить документ",
        pic_85: Some(pic("v8res://core/_floppy.zip")),
        pic_in_taxi: true,
        shortcut: Some(sc(true, false, false, "S")),
    }),
];

fn write_node_elements(out: &mut String, node: &Node85) {
    match node {
        Node85::Button(b) => {
            let id_s = b.id.to_string();
            let mut attrs: Vec<(&str, &str)> = vec![("id", &id_s), ("name", b.name)];
            attrs.push(("kind", "CommandBarButton"));
            if !b.visible {
                attrs.push(("visible", "false"));
            }
            if let Some(r) = b.elem_repres {
                attrs.push(("repres", r));
            }
            if let Some(loc) = b.elem_loc {
                attrs.push(("locationInCommandBar", loc));
            }
            open(out, "lf:button", &attrs, false);
            leaf(out, "lf:command", &[], b.cmd);
            out.push_str("<lf:commandParam xsi:nil=\"true\"/>");
            write_ext_tooltip(out, b.id + 1, b.name, b.ru_ext);
            end(out, "lf:button");
        }
        Node85::Group {
            id,
            name,
            auto,
            ru_ext,
            kind,
            title,
            tooltip,
            compact,
            submenu_repres,
            submenu_pic,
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
            write_ext_tooltip(out, id + 1, name, *ru_ext);
            if *compact {
                out.push_str("<lf:buttonsData><lf:repres>Compact</lf:repres></lf:buttonsData>");
            }
            if submenu_repres.is_some() || submenu_pic.is_some() {
                out.push_str("<lf:subMenuData");
                if let Some(r) = submenu_repres {
                    out.push_str(&format!(" repres=\"{r}\""));
                }
                out.push('>');
                if let Some(p) = submenu_pic {
                    match p {
                        PicRef::Url { url, gx } => {
                            out.push_str("<lf:pic");
                            if let Some(gx) = gx {
                                out.push_str(&format!(" gx=\"{gx}\""));
                            }
                            out.push_str(&format!(" url=\"{url}\"/>"));
                        }
                        PicRef::StdRef(name) => {
                            out.push_str(&format!(
                                "<lf:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d5p1:{name}\"/>"
                            ));
                        }
                    }
                }
                out.push_str("</lf:subMenuData>");
            }
            for child in *children {
                write_node_elements(out, child);
            }
            end(out, "lf:group");
        }
    }
}

fn collect_used_names(node: &Node85, used: &mut HashSet<String>) {
    match node {
        Node85::Button(b) => {
            used.insert(b.name.to_lowercase());
        }
        Node85::Group { name, children, .. } => {
            used.insert(name.to_lowercase());
            for child in *children {
                collect_used_names(child, used);
            }
        }
    }
}

fn unique_name(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_lowercase()) {
        return base.to_string();
    }
    let mut n = 1u32;
    loop {
        let cand = format!("{base}{n}");
        if used.insert(cand.to_lowercase()) {
            return cand;
        }
        n += 1;
    }
}

pub(crate) fn elements_spreadsheet85(cfg: &Configuration) -> String {
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" lockMode=\"DontBlock\" grouping=\"Vertical\" \
scrollMode=\"useIfNecessary\" commandBarLocation=\"Top\" showCommandBar=\"true\" clearEvents=\"true\">"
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
    out.push_str(
        "<lf:commands><lf:uuid>198ea630-fda2-4cda-8a23-f999f4c67ee6</lf:uuid></lf:commands>",
    );
    out.push_str("<lf:navigator id=\"0\" name=\"Navigator\" kind=\"Navigator\"><lf:predefined><lf:extTooltipRef id=\"0\" name=\"NavigatorExtendedTooltip\"/></lf:predefined>");
    for (id, name, title, tooltip, pic_url, cmd_group) in [
        (
            322u32,
            "ВажноеNavigator",
            "Важное",
            "Важное",
            "v8res://mngcore/GroupImpFormNav.zip",
            "0:dc11a6be-de1f-4b64-a7a5-9b17bf4ec9f2",
        ),
        (
            324,
            "ПерейтиNavigator",
            "Перейти",
            "Перейти",
            "v8res://mngcore/GroupGoto.zip",
            "0:eacad741-96b9-4b3a-bf79-dde9ecead1a1",
        ),
        (
            326,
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

    let mut used: HashSet<String> = [
        "navigator",
        "важноеnavigator",
        "перейтиnavigator",
        "смтакжеnavigator",
        "формакоманднаяпанель",
        "формасоздатьнаосновании",
        "формасохранить",
        "формапечать",
        "формапредварительныйпросмотр",
        "формасправка",
        "commandpanel",
        "spreadsheetdocument",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    for node in COMMAND_PANEL_85 {
        collect_used_names(node, &mut used);
    }

    out.push_str(
        "<lf:autoCommandBar id=\"-1\" name=\"ФормаКоманднаяПанель\" kind=\"AutoCommandBar\">\
<lf:group id=\"332\" name=\"ФормаСоздатьНаОсновании\" org=\"AutoGenerated\" kind=\"Popup\">\
<lf:title>Создать на основании</lf:title><lf:tooltip>Создать на основании</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"333\" name=\"ФормаСоздатьНаОснованииРасширеннаяПодсказка\"/></lf:predefined>\
<lf:subMenuData><lf:cmdGroups>0:dc2ade0f-383e-4c78-85f2-c0dabc0e2dc0</lf:cmdGroups></lf:subMenuData></lf:group>",
    );
    let mut next_id = 334u32;
    for g in cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommandGroup)
        .filter(|o| matches!(o.prop("Category"), Some(Value::Text(c)) if c == "FormCommandBar"))
    {
        let name = unique_name(&format!("Форма{}", g.name), &mut used);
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
    for (id, name, cmd) in [
        (
            157u32,
            "ФормаСохранить",
            "1:d8e20c4d-3519-49aa-80e5-d6d66fee741a",
        ),
        (159, "ФормаПечать", "1:d673d512-f71a-48a6-ae5d-527a64ffd813"),
        (
            161,
            "ФормаПредварительныйПросмотр",
            "1:5aa38159-2001-42ae-8451-f8cabe0762c3",
        ),
    ] {
        out.push_str(&format!(
            "<lf:button id=\"{id}\" name=\"{name}\" kind=\"CommandBarButton\" \
repres=\"Picture\" locationInCommandBar=\"InCommandBar\">\
<lf:command>{cmd}</lf:command><lf:commandParam xsi:nil=\"true\"/>"
        ));
        write_ext_tooltip(&mut out, id + 1, name, true);
        out.push_str("</lf:button>");
    }
    out.push_str(
        "<lf:button id=\"330\" name=\"ФормаСправка\" org=\"AutoGenerated\" \
kind=\"CommandBarButton\" plcm=\"mainCmdsLeft\">\
<lf:command>0:39bb0fe9-771d-4dd5-8a6e-2d16984523af</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"331\" name=\"ФормаСправкаРасширеннаяПодсказка\"/></lf:predefined>\
</lf:button></lf:autoCommandBar>",
    );

    out.push_str(
        "<lf:group id=\"4\" name=\"CommandPanel\" kind=\"CommandBar\">\
<lf:title>Command panel</lf:title><lf:tooltip>Command panel</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"5\" name=\"CommandPanelExtendedTooltip\"/></lf:predefined>\
<lf:menuData><lf:cmdGroups>1:02023637-7868-4a5f-8576-835a76e0c9ba</lf:cmdGroups></lf:menuData>",
    );
    for node in COMMAND_PANEL_85 {
        write_node_elements(&mut out, node);
    }
    out.push_str("</lf:group>");

    out.push_str(
        "<lf:field id=\"1\" name=\"SpreadsheetDocument\" kind=\"SpreadsheetDocumentField\" \
titleLocation=\"None\" footerHAlign=\"Left\" clearEvents=\"true\">\
<lf:prop><lf:id>1</lf:id></lf:prop><lf:propName>SPREADSHEETDOCUMENT</lf:propName>\
<lf:tdp><v8:Type xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\">mxl:SpreadsheetDocument</v8:Type></lf:tdp><lf:commands>",
    );
    for uuid in FIELD_COMMANDS_85 {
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

fn write_hippo_shortcut(out: &mut String, s: Shortcut) {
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

fn write_hippo_pic(out: &mut String, p: PicRef, pics: &mut Vec<&'static str>) {
    match p {
        PicRef::Url { url, gx } => {
            if !pics.contains(&url) {
                pics.push(url);
            }
            out.push_str("<hlfl:pic");
            if let Some(gx) = gx {
                out.push_str(&format!(" gx=\"{gx}\""));
            }
            out.push_str(&format!(" url=\"{url}\"/>"));
        }
        PicRef::StdRef(name) => {
            out.push_str(&format!(
                "<hlfl:pic xmlns:d5p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d5p1:{name}\"/>"
            ));
        }
    }
}

fn write_hippo_node85(
    out: &mut String,
    parent: &str,
    node: &Node85,
    v85: bool,
    pics: &mut Vec<&'static str>,
) {
    match node {
        Node85::Button(b) => {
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
            if !v85 && b.sticky_taxi {
                out.push_str(" sticky=\"true\"");
            }
            out.push('>');
            leaf(out, "hlfl:tooltip", &[], b.tooltip);
            if let Some(s) = b.shortcut {
                write_hippo_shortcut(out, s);
            }
            if let Some(p) = b.pic_85
                && (v85 || b.pic_in_taxi)
            {
                write_hippo_pic(out, p, pics);
            }
            out.push_str(&format!("<hlfl:e formItem=\"{}\"", b.name));
            if !b.visible {
                out.push_str(" visible=\"false\"");
            }
            out.push('>');
            let title = if v85 {
                b.title_85
            } else {
                b.title_taxi.unwrap_or(b.title_85)
            };
            leaf(out, "hlfl:title", &[], title);
            out.push_str("<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
        }
        Node85::Group {
            name,
            title,
            tooltip,
            submenu_repres,
            submenu_pic,
            sticky_taxi,
            hippo_tooltip,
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
                    write_hippo_node85(out, parent, child, v85, pics);
                }
                out.push_str(&format!(
                    "<hlfl:item name=\"{name}#endSep\" create=\"true\"><hlfl:parent>{parent}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{name}\"/></hlfl:elem></hlfl:item>"
                ));
            }
            GroupLayout::Submenu => {
                out.push_str(&format!(
                    "<hlfl:item name=\"{name}\" create=\"true\"><hlfl:parent>{parent}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Submenu\""
                ));
                if let Some(r) = submenu_repres {
                    out.push_str(&format!(" repres=\"{r}\""));
                }
                if !v85 && *sticky_taxi {
                    out.push_str(" sticky=\"true\"");
                }
                out.push('>');
                if *hippo_tooltip && let Some(tt) = tooltip {
                    leaf(out, "hlfl:tooltip", &[], tt);
                }
                if let Some(p) = submenu_pic {
                    write_hippo_pic(out, *p, pics);
                }
                out.push_str(&format!("<hlfl:e formItem=\"{name}\">"));
                if let Some(t) = title {
                    leaf(out, "hlfl:title", &[], t);
                }
                out.push_str("<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
                for child in *children {
                    write_hippo_node85(out, name, child, v85, pics);
                }
            }
        },
    }
}

fn write_top_bar_buttons(
    out: &mut String,
    bar_name: &str,
    v85: bool,
    pics: &mut Vec<&'static str>,
) {
    let buttons = [
        (
            "ФормаСохранить",
            false,
            "Picture",
            "InCommandBar",
            v85,
            "Сохранить документ",
            "Сохранить",
            Some(sc(true, false, false, "S")),
            "v8res://core/_floppy.zip",
        ),
        (
            "ФормаПечать",
            false,
            "Picture",
            "InCommandBar",
            v85,
            "Печать документа",
            "Печать...",
            Some(sc(true, false, false, "P")),
            "v8res://core/_print1.zip",
        ),
        (
            "ФормаПредварительныйПросмотр",
            false,
            "Picture",
            "InCommandBar",
            v85,
            "Предварительный просмотр документа перед печатью",
            "Предварительный просмотр...",
            None,
            "v8res://core/_documentSearch.zip",
        ),
        (
            "ФормаСправка",
            true,
            "Picture",
            "InAdditionalSubmenu",
            true,
            "Открыть справку",
            "Справка",
            Some(sc(false, false, false, "F1")),
            "v8res://core/_circleInfo.zip",
        ),
    ];
    for (name, not_important, repres, loc, right, tooltip, title, shortcut, url) in buttons {
        out.push_str(&format!(
            "<hlfl:item name=\"{name}\" create=\"true\"><hlfl:parent>{bar_name}</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\""
        ));
        if not_important {
            out.push_str(" important=\"false\"");
        }
        out.push_str(&format!(
            " repres=\"{repres}\" locationInCommandBar=\"{loc}\""
        ));
        if right {
            out.push_str(" right=\"true\"");
        }
        out.push('>');
        leaf(out, "hlfl:tooltip", &[], tooltip);
        if let Some(s) = shortcut {
            write_hippo_shortcut(out, s);
        }
        write_hippo_pic(out, pic(url), pics);
        out.push_str(&format!("<hlfl:e formItem=\"{name}\">"));
        leaf(out, "hlfl:title", &[], title);
        out.push_str("<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>");
    }
}

pub(crate) fn layouter_spreadsheet85(cfg: &Configuration) -> String {
    let v85 = window_interface(cfg) == "Версия8_5";
    let mut hippo = String::new();
    let mut pics: Vec<&'static str> = Vec::new();
    if v85 {
        hippo.push_str(
            "<hlfl:item name=\"\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:Form\" convRepr=\"DontShow\">\
<hlfl:fg grouping=\"Vertical\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"ФормаВерхняяКоманднаяПанель\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormTop\">\
<hlfl:e formItem=\"ФормаКоманднаяПанель\"><hlfl:cats>\
<hlfl:item>NoCalcHorContent</hlfl:item><hlfl:item>NoCalcVerContent</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>TopCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
        );
        write_top_bar_buttons(&mut hippo, "ФормаВерхняяКоманднаяПанель", true, &mut pics);
        hippo.push_str(
            "<hlfl:item name=\"$scrl\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:Panel\"><hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Any\"/><hlfl:fg grouping=\"Vertical\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandPanel\" create=\"true\"><hlfl:parent>$scrl</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"SpreadsheetDocument\">\
<hlfl:e formItem=\"CommandPanel\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
        );
    } else {
        hippo.push_str(
            "<hlfl:item name=\"\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:Form\" convRepr=\"DontShow\">\
<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fg grouping=\"Vertical\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"ФормаКоманднаяПанель\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormTop\">\
<hlfl:e formItem=\"ФормаКоманднаяПанель\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
        );
        write_top_bar_buttons(&mut hippo, "ФормаКоманднаяПанель", false, &mut pics);
        hippo.push_str(
            "<hlfl:item name=\"CommandPanel\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"SpreadsheetDocument\">\
<hlfl:e formItem=\"CommandPanel\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>",
        );
    }
    for node in COMMAND_PANEL_85 {
        write_hippo_node85(&mut hippo, "CommandPanel", node, v85, &mut pics);
    }
    if v85 {
        hippo.push_str(
            "<hlfl:item name=\"SpreadsheetDocument#richGroup\" create=\"true\"><hlfl:parent>$scrl</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"SpreadsheetDocument\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocument#group\" create=\"true\"><hlfl:parent>SpreadsheetDocument#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"true\"><hlfl:e formItem=\"SpreadsheetDocument\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocument\" create=\"true\"><hlfl:parent>SpreadsheetDocument#group</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Moxel\" grid=\"true\" headers=\"true\" horScroll=\"UseAlways\" verScroll=\"UseAlways\" \
selShow=\"WhenActive\" edit=\"true\" startDrag=\"true\" drag=\"true\">\
<hlfl:e formItem=\"SpreadsheetDocument\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
<hlfl:item>Anchor</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"120\" height=\"40\" minHeight=\"1\" stretch=\"Any\" anchorName=\"SpreadsheetDocument\"/>\
<hlfl:ewcm><hlfl:cm>SpreadsheetDocumentКонтекстноеМеню</hlfl:cm></hlfl:ewcm>\
<hlfl:ewsiap><hlfl:name>SpreadsheetDocumentПанельДействийВыделенныхСтрок</hlfl:name></hlfl:ewsiap></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocumentКонтекстноеМеню\" create=\"true\">\
<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"SpreadsheetDocumentКонтекстноеМеню\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocumentПанельДействийВыделенныхСтрок#floatinggroup\" create=\"true\">\
<hlfl:parent>SpreadsheetDocument#group</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:SeparatePanel\" apr=\"SelectedItemsActionsPanel\">\
<hlfl:e formItem=\"SpreadsheetDocumentПанельДействийВыделенныхСтрок\"><hlfl:cats>\
<hlfl:item>Layered</hlfl:item><hlfl:item>LinkToAnchor</hlfl:item>\
<hlfl:item>SelectedItemsActionsPanelGroup</hlfl:item>\
<hlfl:item>SelectedItemsActionsPanelInMoxelGroup</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe anchorName=\"SpreadsheetDocument\" layerNumber=\"2\"/>\
<hlfl:fg grouping=\"AlwaysHorizontal\" horizontalSpacing=\"None\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocumentПанельДействийВыделенныхСтрок\" create=\"true\">\
<hlfl:parent>SpreadsheetDocumentПанельДействийВыделенныхСтрок#floatinggroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" source=\"SpreadsheetDocument\" secCB=\"false\">\
<hlfl:e formItem=\"SpreadsheetDocumentПанельДействийВыделенныхСтрок\"><hlfl:cats>\
<hlfl:item>Primary</hlfl:item><hlfl:item>SelectedItemsActionsPanelCommandBar</hlfl:item>\
<hlfl:item>SelectedItemsActionsPanelInMoxelCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"SpreadsheetDocumentПанельДействийВыделенныхСтрокКнопкаЯрлыка\" create=\"true\">\
<hlfl:parent>SpreadsheetDocumentПанельДействийВыделенныхСтрок</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBar\">\
<hlfl:tooltip>Количество выделенных элементов</hlfl:tooltip>\
<hlfl:e formItem=\"SpreadsheetDocumentПанельДействийВыделенныхСтрокКнопкаЯрлыка\">\
<hlfl:title>Количество выделенных элементов</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>SelectedItemsActionsPanelLabelButton</hlfl:item></hlfl:cats>\
</hlfl:e></hlfl:elem></hlfl:item>",
        );
    } else {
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
    }
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><picmnf>"
    ));
    for url in pics.iter().rev() {
        if let Some(m) = picture_manifest(url) {
            out.push_str(m);
        }
    }
    out.push_str("</picmnf><hippo full=\"true\">");
    out.push_str(&hippo);
    out.push_str("</hippo></response>");
    out
}
