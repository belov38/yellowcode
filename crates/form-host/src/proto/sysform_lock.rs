use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::pform::PlatformForm;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of, window_interface};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const BLOCKING_KEY: &str = "sysForm:ObjectBlocking";
pub(crate) const BLOCKING_FORM_ID: &str = "urn:form:sys:5d545548-ad8b-4d61-bfe1-5affc016ee16";
const BLOCKING_MOD_CTX: &str = "urn:module:sysform:5d545548-ad8b-4d61-bfe1-5affc016ee16@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const BLOCKING_MOD_WOC: &str = "urn:module:sysform:5d545548-ad8b-4d61-bfe1-5affc016ee16@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

pub(crate) const CHANGED_KEY: &str = "sysForm:ObjectChangedOrDeleted";
pub(crate) const CHANGED_FORM_ID: &str = "urn:form:sys:e20a9891-9265-419f-af3f-0b68a75bf095";
const CHANGED_MOD_CTX: &str = "urn:module:sysform:e20a9891-9265-419f-af3f-0b68a75bf095@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const CHANGED_MOD_WOC: &str = "urn:module:sysform:e20a9891-9265-419f-af3f-0b68a75bf095@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const BLOCKING_TITLE_KEY: &str = "mngcore:IDS_BLOCK_OBJECT_CANT_START_EDITING";
const CHANGED_TITLE: &str = "Данные были изменены";
const CHANGED_MESSAGE: &str = "Данные были изменены или удалены другим пользователем или в другом сеансе.\n\
Необходимо перечитать данные и начать редактирование заново.\n\
(в этом случае будут потеряны сделанные вами изменения)";
const CHANGED_OK_V85: &str = "Обновить";

const BLOCKING_PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<AutoTitle>false</AutoTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<VerticalSpacing>Double</VerticalSpacing>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<CommandSet>
<ExcludedCommand>Abort</ExcludedCommand>
<ExcludedCommand>Cancel</ExcludedCommand>
<ExcludedCommand>Ignore</ExcludedCommand>
<ExcludedCommand>No</ExcludedCommand>
<ExcludedCommand>OK</ExcludedCommand>
<ExcludedCommand>Retry</ExcludedCommand>
<ExcludedCommand>Yes</ExcludedCommand>
</CommandSet>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="CommandButtonOK" id="50"><Type>CommandBarButton</Type><CommandName>Form.Command.CommandOK</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="CommandButtonOKРасширеннаяПодсказка" id="51"/></Button>
<Button name="FormCommandRetryV85" id="66"><Type>CommandBarButton</Type><Visible>false</Visible><DefaultButton>true</DefaultButton><CommandName>Form.Command.CommandRetry</CommandName><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="FormCommandRetryV85ExtendedTooltip" id="67"/></Button>
<Button name="CommandButtonUnblock" id="26"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.CommandUnblock</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="CommandButtonUnblockРасширеннаяПодсказка" id="27"/></Button>
<Button name="CommandButtonCancel" id="28"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.CommandCancel</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="CommandButtonCancelРасширеннаяПодсказка" id="29"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreate</Event>
</Events>
<ChildItems>
<UsualGroup name="Group1" id="64">
<Group>Vertical</Group>
<Behavior>Auto</Behavior>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="65"/>
<ChildItems>
<LabelDecoration name="FieldErrorMessage" id="52">
<AutoMaxWidth>false</AutoMaxWidth>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>FieldErrorMessage</v8:content></v8:item></Title>
<ToolTipRepresentation>None</ToolTipRepresentation>
<ContextMenu name="FieldErrorMessageКонтекстноеМеню" id="53"/>
<ExtendedTooltip name="FieldErrorMessageРасширеннаяПодсказка" id="54"/>
</LabelDecoration>
<Button name="CommandButtonSendMessage" id="55">
<Type>Hyperlink</Type>
<AutoMaxWidth>false</AutoMaxWidth>
<CommandName>Form.Command.CommandSendMessage</CommandName>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Написать сообщение пользователю</v8:content></v8:item></Title>
<ToolTipRepresentation>None</ToolTipRepresentation>
<ExtendedTooltip name="CommandButtonSendMessageРасширеннаяПодсказка" id="56"/>
</Button>
<LabelDecoration name="FieldDecoration" id="60">
<Visible>false</Visible>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Field decoration</v8:content></v8:item></Title>
<ContextMenu name="FieldDecorationКонтекстноеМеню" id="61"/>
<ExtendedTooltip name="FieldDecorationРасширеннаяПодсказка" id="62"/>
</LabelDecoration>
<LabelField name="AttributeTimer" id="57">
<DataPath>AttributeTimer</DataPath>
<HorizontalAlign>Left</HorizontalAlign>
<ToolTipRepresentation>None</ToolTipRepresentation>
<AutoMaxWidth>false</AutoMaxWidth>
<ContextMenu name="AttributeTimerКонтекстноеМеню" id="58"/>
<ExtendedTooltip name="AttributeTimerРасширеннаяПодсказка" id="59"/>
</LabelField>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="AttributeMessage" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Attribute message</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="AttributeTimer" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ожидание возможности начать редактирование</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>0</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="AttributeFormPresentation" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Attribute form presentation</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="AttributeFormURL" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Attribute form URL</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
</Attributes>
<Commands>
<Command name="CommandUnblock" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Перехватить редактирование</v8:content></v8:item></Title><Action>CommandUnblock</Action></Command>
<Command name="CommandCancel" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><Action>CommandCancel</Action></Command>
<Command name="CommandSendMessage" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отправить сообщение</v8:content></v8:item></Title><Action>CommandSendMessage</Action></Command>
<Command name="CommandOK" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>OK</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Command OK</v8:content></v8:item></ToolTip><Action>CommandOK</Action></Command>
<Command name="CommandRetry" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Повторить попытку ()</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Command retry</v8:content></v8:item></ToolTip><Action>RetryBlock</Action></Command>
</Commands>
</Form>"#;

const CHANGED_PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<AutoTitle>false</AutoTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<VerticalSpacing>Double</VerticalSpacing>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<CommandSet>
<ExcludedCommand>Abort</ExcludedCommand>
<ExcludedCommand>Cancel</ExcludedCommand>
<ExcludedCommand>Ignore</ExcludedCommand>
<ExcludedCommand>No</ExcludedCommand>
<ExcludedCommand>OK</ExcludedCommand>
<ExcludedCommand>Retry</ExcludedCommand>
<ExcludedCommand>Yes</ExcludedCommand>
</CommandSet>
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="CommandButtonOK" id="50"><Type>CommandBarButton</Type><CommandName>Form.Command.CommandOK</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="CommandButtonOKРасширеннаяПодсказка" id="51"/></Button>
<Button name="CommandButtonCancel" id="28"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.CommandCancel</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="CommandButtonCancelРасширеннаяПодсказка" id="29"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreate</Event>
</Events>
<ChildItems>
<LabelDecoration name="FieldErrorMessage" id="52">
<AutoMaxWidth>false</AutoMaxWidth>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>FieldErrorMessage</v8:content></v8:item></Title>
<ToolTipRepresentation>None</ToolTipRepresentation>
<ContextMenu name="FieldErrorMessageКонтекстноеМеню" id="53"/>
<ExtendedTooltip name="FieldErrorMessageРасширеннаяПодсказка" id="54"/>
</LabelDecoration>
</ChildItems>
<Attributes/>
<Commands>
<Command name="CommandCancel" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><Action>CommandCancel</Action></Command>
<Command name="CommandOK" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Перечитать</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Command OK</v8:content></v8:item></ToolTip><Action>CommandOK</Action></Command>
</Commands>
</Form>"#;

pub(crate) const BLOCKING_FORM: PlatformForm = PlatformForm {
    key: BLOCKING_KEY,
    uuid: "5d545548-ad8b-4d61-bfe1-5affc016ee16",
    name: "ObjectBlocking",
    form_xml: BLOCKING_PLATFORM_FORM_XML,
    last_id: 68,
    collections_first: false,
    row_actions: false,
};

pub(crate) const CHANGED_FORM: PlatformForm = PlatformForm {
    key: CHANGED_KEY,
    uuid: "e20a9891-9265-419f-af3f-0b68a75bf095",
    name: "ObjectChangedOrDeleted",
    form_xml: CHANGED_PLATFORM_FORM_XML,
    last_id: 54,
    collections_first: false,
    row_actions: false,
};

const BLOCKING_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="AttributeMessage" id="1"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="AttributeTimer" id="4"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>0</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="AttributeFormPresentation" id="2"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="AttributeFormURL" id="3"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const CHANGED_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes/>
</Form>"#;

const BLOCKING_CLIENT_CTX: &str = "\u{feff}&AtClient\r\n\
Var ExternalObject;\r\n\
&AtClient\r\n\
Var TriesLeft;\r\n\
\r\n\
&AtClient\r\n\
Procedure Init(Owner)\r\n\
\tExternalObject = Owner;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tAttributeTimer = 10;\r\n\
\tAttachIdleHandler(\"UpdateTimer\", 1);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure UpdateTimer()\r\n\
\tIf AttributeTimer > 1 Then\r\n\
\t\tAttributeTimer = AttributeTimer - 1;\r\n\
\tElse\r\n\
\t\tAttributeTimer = 10;\r\n\
\t\tAskLockAgain();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure AskLockAgain()\r\n\
\tAnswer = ExternalObject.RetryBlock();\r\n\
\tIf Answer = 1 Then\r\n\
\t\tDetachIdleHandler(\"UpdateTimer\");\r\n\
\t\tDetachIdleHandler(\"TryTakeOver\");\r\n\
\t\tClose();\r\n\
\tElsIf Answer = 2 Then\r\n\
\t\tDetachIdleHandler(\"UpdateTimer\");\r\n\
\t\tDetachIdleHandler(\"TryTakeOver\");\r\n\
\t\tOpenForm(\"sysForm:ObjectChangedOrDeleted\", , , , , ,\r\n\
\t\t\tNew NotifyDescription(\"AfterDataChanged\", ThisObject), FormWindowOpeningMode.LockWholeInterface);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure AfterDataChanged(Result, Parameters) Export\r\n\
\tIf Result <> Undefined Then\r\n\
\t\tExternalObject.UpdateData();\r\n\
\tEndIf;\r\n\
\tClose();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandUnblock(Command)\r\n\
\tTakeOver(True);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure TakeOver(WithServer)\r\n\
\tAnswer = ExternalObject.ForceUnlock(WithServer);\r\n\
\tIf Answer = 1 Then\r\n\
\t\tDetachIdleHandler(\"UpdateTimer\");\r\n\
\t\tDetachIdleHandler(\"TryTakeOver\");\r\n\
\t\tClose();\r\n\
\tElsIf Answer = 2 Then\r\n\
\t\tDetachIdleHandler(\"UpdateTimer\");\r\n\
\t\tDetachIdleHandler(\"TryTakeOver\");\r\n\
\t\tOpenForm(\"sysForm:ObjectChangedOrDeleted\", , , , , ,\r\n\
\t\t\tNew NotifyDescription(\"AfterDataChanged\", ThisObject), FormWindowOpeningMode.LockWholeInterface);\r\n\
\tElsIf Answer = 0 Then\r\n\
\t\tItems.CommandButtonUnblock.Enabled = False;\r\n\
\t\tDetachIdleHandler(\"UpdateTimer\");\r\n\
\t\tTriesLeft = 5;\r\n\
\t\tAttachIdleHandler(\"TryTakeOver\", 1);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure TryTakeOver()\r\n\
\tIf TriesLeft = 0 Then\r\n\
\t\tItems.CommandButtonUnblock.Enabled = True;\r\n\
\t\tDetachIdleHandler(\"TryTakeOver\");\r\n\
\t\tTakeOver(False);\r\n\
\t\tAttachIdleHandler(\"UpdateTimer\", 1);\r\n\
\tElse\r\n\
\t\tTriesLeft = TriesLeft - 1;\r\n\
\t\tAskLockAgain();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandCancel(Command)\r\n\
\tClose(False);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandOK(Command)\r\n\
\tClose(False);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure RetryBlock(Command)\r\n\
\tAttributeTimer = 10;\r\n\
\tAskLockAgain();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandSendMessage(Command)\r\n\
EndProcedure\r\n";

const CHANGED_CLIENT_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandOK(Command)\r\n\
\tClose(True);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandCancel(Command)\r\n\
\tClose(False);\r\n\
EndProcedure\r\n";

const EMPTY_MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn is_blocking_key(key: &str) -> bool {
    key == BLOCKING_KEY || key.eq_ignore_ascii_case(BLOCKING_FORM_ID)
}

pub(crate) fn is_changed_key(key: &str) -> bool {
    key == CHANGED_KEY || key.eq_ignore_ascii_case(CHANGED_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(BLOCKING_MOD_CTX) {
        Some(BLOCKING_CLIENT_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(BLOCKING_MOD_WOC)
        || base.eq_ignore_ascii_case(CHANGED_MOD_WOC)
    {
        Some(EMPTY_MODULE_WOC.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(CHANGED_MOD_CTX) {
        Some(CHANGED_CLIENT_CTX.as_bytes().to_vec())
    } else {
        None
    }
}

struct BlockingParams {
    title: String,
    error_message: String,
    form_presentation: String,
    form_url: String,
    user_message: Option<String>,
    detail_info: Option<String>,
}

fn default_blocking_title() -> &'static str {
    super::hippo::platform_text(BLOCKING_TITLE_KEY).unwrap_or("Не удалось начать редактирование")
}

fn node_text_deep(node: roxmltree::Node<'_, '_>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        if desc.is_text()
            && let Some(t) = desc.text()
        {
            out.push_str(t);
        }
    }
    out
}

fn is_nil(node: roxmltree::Node<'_, '_>) -> bool {
    node.attribute((NS_XSI, "nil")) == Some("true")
}

fn extract_blocking_params(body: &[u8]) -> BlockingParams {
    let default_title = default_blocking_title();
    let mut out = BlockingParams {
        title: default_title.into(),
        error_message: default_title.into(),
        form_presentation: String::new(),
        form_url: String::new(),
        user_message: None,
        detail_info: None,
    };
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    let Some(prms) = doc
        .root_element()
        .children()
        .find(|n| n.tag_name().name() == "prms")
    else {
        return out;
    };
    for p in prms.children().filter(|n| n.tag_name().name() == "prm") {
        let name = p
            .children()
            .find(|n| n.tag_name().name() == "name")
            .and_then(|n| n.text())
            .unwrap_or("");
        let Some(val) = p.children().find(|n| n.tag_name().name() == "val") else {
            continue;
        };
        if is_nil(val) {
            continue;
        }
        let value = node_text_deep(val);
        match name {
            "Title" if !value.is_empty() => out.title = value,
            "ErrorMessage" if !value.is_empty() => out.error_message = value,
            "FormPresentation" => out.form_presentation = value,
            "FormURL" => out.form_url = value,
            "UserMessage" => out.user_message = Some(value),
            "DetailInfo" => out.detail_info = Some(value),
            _ => {}
        }
    }
    out
}

fn blocking_descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![
                Field {
                    id: "1".into(),
                    name: Some("AttributeMessage".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![STRING.into()],
                        length: Some(0),
                        ..FieldType::default()
                    }),
                },
                Field {
                    id: "4".into(),
                    name: Some("AttributeTimer".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![NUMBER.into()],
                        number: Some((0, 0, false)),
                        ..FieldType::default()
                    }),
                },
                Field {
                    id: "2".into(),
                    name: Some("AttributeFormPresentation".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![STRING.into()],
                        length: Some(0),
                        ..FieldType::default()
                    }),
                },
                Field {
                    id: "3".into(),
                    name: Some("AttributeFormURL".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![STRING.into()],
                        length: Some(0),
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

fn changed_descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: Vec::new(),
        }],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

fn write_label_title_patch(out: &mut String, name: &str, title: &str, formatted: bool, show: bool) {
    let wraps = title.contains(' ');
    let rich_vis = if show { " visible=\"true\"" } else { "" };
    let child_vis = if show {
        " visible=\"true\" groupVisible=\"true\""
    } else {
        ""
    };
    if wraps || show {
        out.push_str(&format!(
            "<hlfl:item name=\"{name}#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\">"
        ));
        if show {
            out.push_str(&format!("<hlfl:e{rich_vis}/>"));
        }
        if wraps {
            out.push_str("<hlfl:fe stretch=\"Hor\"/>");
        }
        out.push_str("</hlfl:elem></hlfl:item>");
    }
    let fmt_attr = if formatted { " formatted=\"true\"" } else { "" };
    out.push_str(&format!(
        "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:Label\"{fmt_attr}><hlfl:e{child_vis}>"
    ));
    leaf(out, "hlfl:title", &[], title);
    if wraps {
        out.push_str(
            "<hlfl:cats><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats>\
</hlfl:e><hlfl:fe stretch=\"Hor\"/>",
        );
    } else {
        out.push_str(
            "<hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e>",
        );
    }
    out.push_str("</hlfl:elem></hlfl:item>");
}

fn blocking_query_xml(p: &BlockingParams, iface: &str, fid: &str, tokens: &Tokens) -> String {
    let is_v85 = iface == "Версия8_5";
    let has_detail = p.detail_info.is_some();
    let has_user_msg = p.user_message.is_some();
    let ok_visible = !is_v85 && has_detail;
    let unblock_visible = !has_detail;
    let cancel_visible = !is_v85 && !has_detail;
    let retry_visible = is_v85;
    let timer_visible = !is_v85;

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
    leaf(&mut out, "id", &[], BLOCKING_FORM_ID);
    leaf(&mut out, "fid", &[], fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "ObjectBlocking");
    leaf(&mut out, "name", &[], "ObjectBlocking");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/ObjectBlocking.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], BLOCKING_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], BLOCKING_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreate\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str("<elchs><lf:elemcs type=\"3\" id=\"0\"><lf:main>");
    leaf(&mut out, "lf:title", &[], &p.title);
    out.push_str("</lf:main></lf:elemcs><lf:elemcs type=\"3\" id=\"52\"><lf:decoration><lf:title>");
    leaf(&mut out, "lf:str", &[], &p.error_message);
    out.push_str(
        "<lf:formatted>true</lf:formatted></lf:title><lf:textData/></lf:decoration></lf:elemcs>",
    );
    if !has_user_msg {
        out.push_str("<lf:elemcs type=\"3\" id=\"55\"><lf:button visible=\"false\"/></lf:elemcs>");
    }
    if let Some(detail) = &p.detail_info {
        out.push_str("<lf:elemcs type=\"3\" id=\"60\"><lf:decoration visible=\"true\"><lf:title>");
        leaf(&mut out, "lf:str", &[], detail);
        out.push_str("</lf:title><lf:textData/></lf:decoration></lf:elemcs>");
    }
    if !ok_visible {
        out.push_str("<lf:elemcs type=\"3\" id=\"50\"><lf:button visible=\"false\"/></lf:elemcs>");
    }
    if retry_visible {
        out.push_str("<lf:elemcs type=\"3\" id=\"66\"><lf:button visible=\"true\"/></lf:elemcs>");
    }
    if !unblock_visible {
        out.push_str("<lf:elemcs type=\"3\" id=\"26\"><lf:button visible=\"false\"/></lf:elemcs>");
    }
    if !cancel_visible {
        out.push_str("<lf:elemcs type=\"3\" id=\"28\"><lf:button visible=\"false\"/></lf:elemcs>");
    }
    if !timer_visible {
        out.push_str("<lf:elemcs type=\"3\" id=\"57\"><lf:field visible=\"false\"/></lf:elemcs>");
    }
    out.push_str("</elchs>");
    out.push_str(
        "<property id=\"1\"/><property id=\"4\"/><property id=\"2\"/><property id=\"3\"/>",
    );
    out.push_str(
        "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandUnblock\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandUnblock\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"4:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandCancel\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandCancel\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"3:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandSendMessage\">\
<lf:handlers><lf:handler handlerName=\"CommandSendMessage\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandOK\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandOK\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandRetry\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"RetryBlock\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props>");
    write_str_val(&mut out, p.user_message.as_deref().unwrap_or(""));
    out.push_str("<uo:v>0</uo:v>");
    write_str_val(&mut out, &p.form_presentation);
    write_str_val(&mut out, &p.form_url);
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>ObjectBlocking/{iface}/НастройкиОкнаТонкогоКлиента</wokey>"
    ));
    out.push_str("<ucDsc/>");
    out.push_str("<hippo><key>AB1C7B63FBA3C0D6B5511AEECE555B7CE706000000000000</key><pre>");
    write_label_title_patch(&mut out, "FieldErrorMessage", &p.error_message, true, false);
    if !has_user_msg {
        out.push_str(
            "<hlfl:item name=\"CommandButtonSendMessage#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonSendMessage#text\"><hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e visible=\"false\" groupVisible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    if let Some(detail) = &p.detail_info {
        write_label_title_patch(&mut out, "FieldDecoration", detail, false, true);
    }
    if !ok_visible {
        out.push_str(
            "<hlfl:item name=\"CommandButtonOK\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    if retry_visible {
        out.push_str(
            "<hlfl:item name=\"FormCommandRetryV85\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"true\"/></hlfl:elem></hlfl:item>",
        );
    }
    if !unblock_visible {
        out.push_str(
            "<hlfl:item name=\"CommandButtonUnblock\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    if !cancel_visible {
        out.push_str(
            "<hlfl:item name=\"CommandButtonCancel\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    if !timer_visible {
        out.push_str(
            "<hlfl:item name=\"AttributeTimer#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"AttributeTimer#title\"><hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e visible=\"false\" groupVisible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"AttributeTimer\"><hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e visible=\"false\" groupVisible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    out.push_str("</pre><post><hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e>");
    leaf(&mut out, "hlfl:title", &[], &p.title);
    out.push_str("</hlfl:e></hlfl:elem></hlfl:item></post></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    out
}

pub(crate) fn open_blocking(
    cfg: &md_model::Configuration,
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let p = extract_blocking_params(body);
    let iface = window_interface(cfg);
    let fid = uuid_of(format!("fid:{BLOCKING_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "ObjectBlocking", BLOCKING_FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("sysForm:ObjectBlocking: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let out = blocking_query_xml(&p, iface, &fid, tokens);

    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: None,
        fid,
        form_id: BLOCKING_FORM_ID.into(),
        form,
        descr: blocking_descr().into(),
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        added_lines: Default::default(),
        spec_items: spec.desc.items,
        created_base: None,
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (vec!["OnCreate".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

fn changed_query_xml(iface: &str, fid: &str, tokens: &Tokens) -> String {
    let is_v85 = iface == "Версия8_5";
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
    leaf(&mut out, "id", &[], CHANGED_FORM_ID);
    leaf(&mut out, "fid", &[], fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "ObjectChangedOrDeleted");
    leaf(&mut out, "name", &[], "ObjectChangedOrDeleted");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/ObjectChangedOrDeleted.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], CHANGED_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], CHANGED_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreate\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str("<elchs><lf:elemcs type=\"3\" id=\"0\"><lf:main>");
    leaf(&mut out, "lf:title", &[], CHANGED_TITLE);
    out.push_str("</lf:main></lf:elemcs><lf:elemcs type=\"3\" id=\"52\"><lf:decoration><lf:title>");
    leaf(&mut out, "lf:str", &[], CHANGED_MESSAGE);
    out.push_str("</lf:title><lf:textData/></lf:decoration></lf:elemcs>");
    if is_v85 {
        out.push_str("<lf:elemcs type=\"3\" id=\"28\"><lf:button visible=\"false\"/></lf:elemcs>");
        out.push_str("<lf:elemcs type=\"3\" id=\"50\"><lf:button>");
        leaf(&mut out, "lf:title", &[], CHANGED_OK_V85);
        out.push_str("</lf:button></lf:elemcs>");
    }
    out.push_str("</elchs>");
    out.push_str(
        "<command id=\"4:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandCancel\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandCancel\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandOK\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandOK\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props/>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>ObjectChangedOrDeleted/{iface}/НастройкиОкнаТонкогоКлиента</wokey>"
    ));
    out.push_str("<ucDsc/>");
    out.push_str("<hippo><key>7D045A8022E325FA528631283CF3C7814604000000000000</key><pre>");
    write_label_title_patch(&mut out, "FieldErrorMessage", CHANGED_MESSAGE, false, false);
    if is_v85 {
        out.push_str(
            "<hlfl:item name=\"CommandButtonCancel\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonOK\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e>",
        );
        leaf(&mut out, "hlfl:title", &[], CHANGED_OK_V85);
        out.push_str("</hlfl:e></hlfl:elem></hlfl:item>");
    }
    out.push_str("</pre><post><hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e>");
    leaf(&mut out, "hlfl:title", &[], CHANGED_TITLE);
    out.push_str("</hlfl:e></hlfl:elem></hlfl:item></post></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    out
}

pub(crate) fn open_changed(
    cfg: &md_model::Configuration,
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let iface = window_interface(cfg);
    let fid = uuid_of(format!("fid:{CHANGED_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "ObjectChangedOrDeleted", CHANGED_FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("sysForm:ObjectChangedOrDeleted: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let out = changed_query_xml(iface, &fid, tokens);

    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: None,
        fid,
        form_id: CHANGED_FORM_ID.into(),
        form,
        descr: changed_descr().into(),
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        added_lines: Default::default(),
        spec_items: spec.desc.items,
        created_base: None,
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (vec!["OnCreate".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

fn write_str_val(out: &mut String, s: &str) {
    if s.is_empty() {
        out.push_str("<uo:v/>");
    } else {
        out.push_str("<uo:v>");
        escape(s, out);
        out.push_str("</uo:v>");
    }
}
