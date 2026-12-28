use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const URL_KEY: &str = "sysForm:GetURLForm";
pub(crate) const URL_FORM_ID: &str = "urn:form:sys:8d75973c-7445-4862-8dd0-41dde716e742";
const URL_MOD_CTX: &str = "urn:module:sysform:8d75973c-7445-4862-8dd0-41dde716e742@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const URL_MOD_WOC: &str = "urn:module:sysform:8d75973c-7445-4862-8dd0-41dde716e742@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const URL_VARIANTS: [&str; 2] = ["ListCurrentRowObject", "ListCurrentRowRecord"];

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Получение ссылки</v8:content></v8:item></Title>
<AutoTitle>false</AutoTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<EnterKeyBehavior>DefaultButton</EnterKeyBehavior>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<Autofill>false</Autofill>
<ChildItems>
<Button name="btnCopyToClipboardV85" id="91"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.CopyUrlToClipboardAndClose</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Копировать</v8:content></v8:item></Title><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="btnCopyToClipboardV85ExtendedTooltip" id="92"/></Button>
<Button name="btnAddToFavoritesV85" id="93"><Type>CommandBarHyperlink</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.AddUrlToFavorites</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Добавить в избранное</v8:content></v8:item></Title><ExtendedTooltip name="btnAddToFavoritesV85ExtendedTooltip" id="94"/></Button>
<Button name="btnHelpV85" id="95"><Type>CommandBarButton</Type><Representation>Picture</Representation><ShapeRepresentation>WhenActive</ShapeRepresentation><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="btnHelpV85ExtendedTooltip" id="96"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreate</Event>
</Events>
<ChildItems>
<UsualGroup name="MainGroup" id="36">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Main group</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Main group</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Behavior>Auto</Behavior>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="MainGroupExtendedTooltip" id="37"/>
<ChildItems>
<LabelField name="URLSelector" id="1">
<DataPath>URLSelector</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ссылка на</v8:content></v8:item></Title>
<ContextMenu name="URLSelectorContextMenu" id="2"/>
<ExtendedTooltip name="URLSelectorExtendedTooltip" id="3"/>
</LabelField>
<InputField name="URLPresentation" id="9">
<DataPath>URLPresentation</DataPath>
<Visible>false</Visible>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Введите имя ссылки</v8:content></v8:item></Title>
<WarningOnEditRepresentation>DontShow</WarningOnEditRepresentation>
<AutoMaxWidth>false</AutoMaxWidth>
<ChooseType>false</ChooseType>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="URLPresentationContextMenu" id="10"/>
<ExtendedTooltip name="URLPresentationExtendedTooltip" id="11"/>
</InputField>
<UsualGroup name="URLGroup" id="12">
<Group>AlwaysHorizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="URLGroupExtendedTooltip" id="13"/>
<ChildItems>
<InputField name="CurrentNavPointContent" id="14">
<DataPath>CurrentNavPointContent</DataPath>
<Visible>false</Visible>
<ReadOnly>true</ReadOnly>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ссылка</v8:content></v8:item></Title>
<TitleLocation>Left</TitleLocation>
<WarningOnEditRepresentation>DontShow</WarningOnEditRepresentation>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<Width>1</Width>
<Height>1</Height>
<AutoMaxWidth>false</AutoMaxWidth>
<Wrap>false</Wrap>
<ChoiceButton>false</ChoiceButton>
<ChooseType>false</ChooseType>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="CurrentNavPointContentКонтекстноеМеню" id="15"/>
<ExtendedTooltip name="CurrentNavPointContentExtendedTooltip" id="16"/>
</InputField>
<UsualGroup name="GetURLCmdGroup" id="17">
<Group>HorizontalIfPossible</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GetURLCmdGroupExtendedTooltip" id="18"/>
<ChildItems>
<CommandBar name="GetURLCmdPanel" id="19">
<ExtendedTooltip name="GetURLCmdPanelExtendedTooltip" id="20"/>
<ChildItems>
<Button name="btnGetURL" id="21"><Type>CommandBarHyperlink</Type><Representation>Text</Representation><CommandName>Form.Command.ConfirmPresentation</CommandName><ExtendedTooltip name="btnGetURLExtendedTooltip" id="22"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<UsualGroup name="SelectedURLCmdGroup" id="23">
<GroupVerticalAlign>Bottom</GroupVerticalAlign>
<Group>Horizontal</Group>
<Behavior>Usual</Behavior>
<Representation>NormalSeparation</Representation>
<ShowTitle>false</ShowTitle>
<HorizontalAlign>Right</HorizontalAlign>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="SelectedURLCmdGroupExtendedTooltip" id="24"/>
<ChildItems>
<CheckBoxField name="fldAbsoluteNavpointCheck" id="25">
<DataPath>AbsoluteNavpointCheck</DataPath>
<TitleLocation>Right</TitleLocation>
<GroupHorizontalAlign>Left</GroupHorizontalAlign>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Внешняя ссылка нужна для возможности открытия ссылки в браузере или другом приложении</v8:content></v8:item></ToolTip>
<CheckBoxType>Switcher</CheckBoxType>
<ContextMenu name="fldAbsoluteNavpointCheckContextMenu" id="26"/>
<ExtendedTooltip name="fldAbsoluteNavpointCheckExtendedTooltip" id="27"/>
<Events><Event name="OnChange">AbsoluteNavpointCheckOnChange</Event></Events>
</CheckBoxField>
<CheckBoxField name="fldCopyPresentationCheck" id="49">
<DataPath>CopyPresentationCheck</DataPath>
<TitleLocation>Right</TitleLocation>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Копировать ссылку вместе с названием</v8:content></v8:item></ToolTip>
<CheckBoxType>Switcher</CheckBoxType>
<ContextMenu name="fldCopyPresentationCheckContextMenu" id="50"/>
<ExtendedTooltip name="fldCopyPresentationCheckExtendedTooltip" id="51"/>
</CheckBoxField>
<CommandBar name="SelectedURLCmdPanel" id="28">
<HorizontalLocation>Right</HorizontalLocation>
<ExtendedTooltip name="SelectedURLCmdPanelExtendedTooltip" id="29"/>
<ChildItems>
<Button name="btnCopyToClipboard" id="30"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.CopyUrlToClipboardAndClose</CommandName><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="btnCopyToClipboardExtendedTooltip" id="31"/></Button>
<Button name="btnAddToFavorites" id="32"><Type>CommandBarHyperlink</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.AddUrlToFavorites</CommandName><ExtendedTooltip name="btnAddToFavoritesExtendedTooltip" id="33"/></Button>
<Button name="btnHelp" id="34"><Type>CommandBarButton</Type><Representation>Picture</Representation><ShapeRepresentation>WhenActive</ShapeRepresentation><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="btnHelpExtendedTooltip" id="35"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<UsualGroup name="MainGroupV85" id="57">
<Visible>false</Visible>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Main group</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Main group</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Behavior>Auto</Behavior>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="MainGroupV85ExtendedTooltip" id="58"/>
<ChildItems>
<LabelField name="URLSelectorV85" id="59">
<DataPath>URLSelector</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ссылка на</v8:content></v8:item></Title>
<ContextMenu name="URLSelectorV85ContextMenu" id="60"/>
<ExtendedTooltip name="URLSelectorV85ExtendedTooltip" id="61"/>
</LabelField>
<InputField name="URLPresentationV85" id="63">
<DataPath>URLPresentation</DataPath>
<Visible>false</Visible>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Введите имя ссылки</v8:content></v8:item></Title>
<WarningOnEditRepresentation>DontShow</WarningOnEditRepresentation>
<AutoMaxWidth>false</AutoMaxWidth>
<ChooseType>false</ChooseType>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="URLPresentationV85ContextMenu" id="64"/>
<ExtendedTooltip name="URLPresentationV85ExtendedTooltip" id="65"/>
</InputField>
<UsualGroup name="Group1" id="102">
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<VerticalSpacing>Double</VerticalSpacing>
<Behavior>Auto</Behavior>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="103"/>
<ChildItems>
<UsualGroup name="URLGroupV85" id="67">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>URLGroup v85</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>URLGroup v85</v8:content></v8:item></ToolTip>
<HorizontalStretch>true</HorizontalStretch>
<Group>AlwaysHorizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="URLGroupV85ExtendedTooltip" id="68"/>
<ChildItems>
<InputField name="CurrentNavPointContentV85" id="69">
<DataPath>CurrentNavPointContent</DataPath>
<Visible>false</Visible>
<ReadOnly>true</ReadOnly>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ссылка</v8:content></v8:item></Title>
<WarningOnEditRepresentation>DontShow</WarningOnEditRepresentation>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<HorizontalStretch>true</HorizontalStretch>
<AutoMaxWidth>false</AutoMaxWidth>
<Wrap>false</Wrap>
<ChoiceButton>false</ChoiceButton>
<ChooseType>false</ChooseType>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="CurrentNavPointContentV85ContextMenu" id="70"/>
<ExtendedTooltip name="CurrentNavPointContentV85ExtendedTooltip" id="71"/>
</InputField>
<UsualGroup name="GetURLCmdGroupV85" id="73">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Get URLCmd group v85</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Get URLCmd group v85</v8:content></v8:item></ToolTip>
<Group>HorizontalIfPossible</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GetURLCmdGroupV85ExtendedTooltip" id="74"/>
<ChildItems>
<CommandBar name="GetURLCmdPanelV85" id="75">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Get URLCmd panel v85</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Get URLCmd panel v85</v8:content></v8:item></ToolTip>
<ExtendedTooltip name="GetURLCmdPanelV85ExtendedTooltip" id="76"/>
<ChildItems>
<Button name="btnGetURLV85" id="77"><Type>CommandBarHyperlink</Type><Representation>Text</Representation><ShapeRepresentation>None</ShapeRepresentation><CommandName>Form.Command.ConfirmPresentation</CommandName><ButtonImportance>Supplementary</ButtonImportance><ExtendedTooltip name="btnGetURLV85ExtendedTooltip" id="78"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<UsualGroup name="SelectedURLCmdGroupV85" id="79">
<Visible>false</Visible>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Selected URLCmd group v85</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Selected URLCmd group v85</v8:content></v8:item></ToolTip>
<GroupVerticalAlign>Bottom</GroupVerticalAlign>
<Group>Vertical</Group>
<Behavior>Usual</Behavior>
<Representation>NormalSeparation</Representation>
<ShowTitle>false</ShowTitle>
<HorizontalAlign>Right</HorizontalAlign>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="SelectedURLCmdGroupV85ExtendedTooltip" id="80"/>
<ChildItems>
<CheckBoxField name="fldAbsoluteNavpointCheckV85" id="81">
<DataPath>AbsoluteNavpointCheck</DataPath>
<TitleLocation>Right</TitleLocation>
<GroupHorizontalAlign>Left</GroupHorizontalAlign>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Внешняя ссылка нужна для возможности открытия ссылки в браузере или другом приложении</v8:content></v8:item></ToolTip>
<CheckBoxType>Switcher</CheckBoxType>
<ContextMenu name="fldAbsoluteNavpointCheckV85ContextMenu" id="82"/>
<ExtendedTooltip name="fldAbsoluteNavpointCheckV85ExtendedTooltip" id="83"/>
<Events><Event name="OnChange">AbsoluteNavpointCheckOnChange</Event></Events>
</CheckBoxField>
<CheckBoxField name="fldCopyPresentationCheckV85" id="85">
<DataPath>CopyPresentationCheck</DataPath>
<TitleLocation>Right</TitleLocation>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Копировать ссылку вместе с названием</v8:content></v8:item></ToolTip>
<CheckBoxType>Switcher</CheckBoxType>
<ContextMenu name="fldCopyPresentationCheckV85ContextMenu" id="86"/>
<ExtendedTooltip name="fldCopyPresentationCheckV85ExtendedTooltip" id="87"/>
</CheckBoxField>
</ChildItems>
</UsualGroup>
<UsualGroup name="NoURLGroup" id="41">
<Visible>false</Visible>
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Behavior>Auto</Behavior>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="NoURLGroupExtendedTooltip" id="42"/>
<ChildItems>
<LabelDecoration name="NoURLDecoration" id="38">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Навигационная ссылка не предусмотрена</v8:content></v8:item></Title>
<Font ref="style:TextFont" kind="StyleItem" scale="150"/>
<ContextMenu name="NoURLDecorationContextMenu" id="39"/>
<ExtendedTooltip name="NoURLDecorationExtendedTooltip" id="40"/>
</LabelDecoration>
<CommandBar name="NoURLCmdGroup" id="45">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>No URLCmd group</v8:content></v8:item></Title>
<HorizontalLocation>Right</HorizontalLocation>
<ExtendedTooltip name="NoURLCmdGroupExtendedTooltip" id="46"/>
<ChildItems>
<Button name="btnOK" id="47"><Type>CommandBarButton</Type><CommandName>Form.StandardCommand.OK</CommandName><ExtendedTooltip name="btnOKExtendedTooltip" id="48"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="AbsoluteNavpointCheck" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Внешняя ссылка</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="AskUserPresentation" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="CurrentNavPointContent" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ссылка</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="URLKey" id="4"><Type/></Attribute>
<Attribute name="URLPresentation" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Имя ссылки</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="URLSelector" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вид ссылки</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="CopyPresentationCheck" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Копировать название</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="ConfirmPresentation" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Показать ссылку</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Показать навигационную ссылку</v8:content></v8:item></ToolTip><Picture><xr:Ref>StdPicture.GetURL</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><Action>ConfirmPresentation</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="CopyUrlToClipboardAndClose" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>&amp;Копировать и закрыть</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Копировать ссылку в буфер обмена и закрыть диалог</v8:content></v8:item></ToolTip><Action>CopyUrlToClipboardAndClose</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="AddUrlToFavorites" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>&amp;Добавить в избранное</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Добавить ссылку в Избранное</v8:content></v8:item></ToolTip><Action>AddUrlToFavorites</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: URL_KEY,
    uuid: "8d75973c-7445-4862-8dd0-41dde716e742",
    name: "GetURLForm",
    form_xml: PLATFORM_FORM_XML,
    last_id: 113,
    collections_first: true,
    row_actions: false,
};

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="AbsoluteNavpointCheck" id="1"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="AskUserPresentation" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="CurrentNavPointContent" id="3"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="URLKey" id="4"/>
<Attribute name="URLPresentation" id="5"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="URLSelector" id="6"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="CopyPresentationCheck" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Var Helper;\r\n\
\r\n\
&AtClient\r\n\
Procedure Init(Ext)\r\n\
\tHelper = Ext;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Function Tail(Link)\r\n\
\tReturn Mid(Link, Find(Link, \"#\") + 1);\r\n\
EndFunction\r\n\
\r\n\
&AtClient\r\n\
Function Shown(Link)\r\n\
\tIf AbsoluteNavpointCheck Then\r\n\
\t\tReturn GetInfoBaseURL() + \"#\" + Tail(Link);\r\n\
\tEndIf;\r\n\
\tReturn Tail(Link);\r\n\
EndFunction\r\n\
\r\n\
&AtClient\r\n\
Procedure MakeLink()\r\n\
\tIf CurrentNavPointContent = \"\" Then\r\n\
\t\tCurrentNavPointContent = Shown(Helper.GetURLByKey(URLKey, URLPresentation));\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tItems.URLPresentation.Visible = AskUserPresentation;\r\n\
\tItems.URLPresentationV85.Visible = AskUserPresentation;\r\n\
\tCurrentItem = Items.btnCopyToClipboard;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ConfirmPresentation(Command)\r\n\
\tMakeLink();\r\n\
\tItems.CurrentNavPointContent.Visible = True;\r\n\
\tItems.CurrentNavPointContentV85.Visible = True;\r\n\
\tItems.GetURLCmdGroup.Visible = False;\r\n\
\tItems.GetURLCmdGroupV85.Visible = False;\r\n\
\tCurrentItem = Items.CurrentNavPointContent;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CopyUrlToClipboardAndClose()\r\n\
\tMakeLink();\r\n\
\tHelper.BeforeCopyToClipboard();\r\n\
\tIf CopyPresentationCheck Then\r\n\
\t\tClose(2);\r\n\
\tElse\r\n\
\t\tClose(1);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure AddUrlToFavorites()\r\n\
\tMakeLink();\r\n\
\tHelper.AddUrlToFavorites(CurrentNavPointContent, URLPresentation);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure AbsoluteNavpointCheckOnChange(Item)\r\n\
\tIf CurrentNavPointContent <> \"\" Then\r\n\
\t\tCurrentNavPointContent = Shown(CurrentNavPointContent);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

pub(crate) fn is_url_key(key: &str) -> bool {
    key == URL_KEY
}

struct UrlParams {
    ask: bool,
    variant: String,
    presentation: String,
}

fn params(body: &[u8]) -> Result<UrlParams, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let mut out = UrlParams {
        ask: false,
        variant: String::new(),
        presentation: String::new(),
    };
    let prms = doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "prms")
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "prm");
    for p in prms {
        let child = |name: &str| p.children().find(|n| n.tag_name().name() == name);
        let name = child("name").and_then(|n| n.text()).unwrap_or("");
        let value = child("val")
            .and_then(|n| n.text())
            .unwrap_or("")
            .to_string();
        match name {
            "AskUserPresentation" => out.ask = value == "true",
            "URLKey" => out.variant = value,
            "URLPresentation" => out.presentation = value,
            "PurposeUseKey" | "КлючНазначенияИспользования" => {}
            other => {
                return Err(QueryError::Unobserved(format!(
                    "the parameter {other} of the form {URL_KEY}"
                )));
            }
        }
    }
    if out.ask {
        return Err(QueryError::Unobserved(format!(
            "the parameter AskUserPresentation true of the form {URL_KEY}"
        )));
    }
    if !URL_VARIANTS.contains(&out.variant.as_str()) {
        return Err(QueryError::Unobserved(format!(
            "the link {} of the form {URL_KEY}",
            out.variant
        )));
    }
    Ok(out)
}

pub(crate) fn check(body: &[u8]) -> Result<(), QueryError> {
    params(body).map(|_| ())
}

fn str_val(out: &mut String, s: &str) {
    if s.is_empty() {
        out.push_str("<uo:v/>");
    } else {
        out.push_str("<uo:v>");
        escape(s, out);
        out.push_str("</uo:v>");
    }
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let p = params(body)?;
    let fid = uuid_of(format!("fid:{URL_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "GetURLForm", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{URL_KEY}: {e}")))?;
    let open_params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &open_params) {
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
    leaf(&mut out, "id", &[], URL_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "GetURLForm");
    leaf(&mut out, "name", &[], "GetURLForm");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/GetURLDlg.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], URL_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], URL_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"InitURL\"/>\
<proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"OnCreate\" params=\"2\"/></srvMtd></methods>\
</moduleIds>",
    );
    for id in 1..=7 {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    out.push_str(
        "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ConfirmPresentation\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"ConfirmPresentation\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CopyUrlToClipboardAndClose\" currentRowUse=\"DontUse\" \
actionPurpose=\"Finish\"><lf:handlers><lf:handler handlerName=\"CopyUrlToClipboardAndClose\" callType=\"Before\"/>\
</lf:handlers></command>\
<command id=\"3:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"AddUrlToFavorites\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"AddUrlToFavorites\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props><uo:v>false</uo:v><uo:v>false</uo:v><uo:v/>");
    out.push_str("<uo:v xsi:type=\"lf:FormStandardURLVariant\">");
    escape(&p.variant, &mut out);
    out.push_str("</uo:v>");
    str_val(&mut out, &p.presentation);
    str_val(&mut out, &p.presentation);
    out.push_str("<uo:v>false</uo:v></props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m ce=\"25\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>GetURLForm/Такси/НастройкиОкнаТонкогоКлиента</wokey>");
    out.push_str("<ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: None,
        fid,
        form_id: URL_FORM_ID.into(),
        form,
        descr: url_descr().into(),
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
        methods: (vec!["InitURL".into(), "OnCreate".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

fn url_descr() -> Descr {
    let field = |id: &str, name: &str, ty: FieldType| Field {
        id: id.into(),
        name: Some(name.into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Value(ty),
    };
    let flag = || FieldType {
        ids: vec![BOOLEAN.into()],
        ..FieldType::default()
    };
    let text = || FieldType {
        ids: vec![STRING.into()],
        length: Some(0),
        ..FieldType::default()
    };
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![
                field("1", "AbsoluteNavpointCheck", flag()),
                field("2", "AskUserPresentation", flag()),
                field("3", "CurrentNavPointContent", text()),
                field("4", "URLKey", FieldType::default()),
                field("5", "URLPresentation", text()),
                field("6", "URLSelector", text()),
                field("7", "CopyPresentationCheck", flag()),
            ],
        }],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(URL_MOD_CTX) {
        Some(CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(URL_MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else {
        None
    }
}
