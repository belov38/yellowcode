use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const HELP_KEY: &str = "sysForm:Help";
pub(crate) const HELP_FORM_ID: &str = "urn:form:sys:47d51d53-9b9a-4d91-8b48-4f8945fd16ca";

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Справка</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Top</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<Autofill>false</Autofill>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
<Event name="OnClose">OnClose</Event>
</Events>
<ChildItems>
<UsualGroup name="CommandArea" id="1">
<ScrollOnCompress>true</ScrollOnCompress>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Group>Horizontal</Group>
<ExtendedTooltip name="CommandAreaExtendedTooltip" id="108"/>
<ChildItems>
<CommandBar name="MainCmdBar" id="4">
<AppearanceMode>CommandBar</AppearanceMode>
<ExtendedTooltip name="MainCmdBarExtendedTooltip" id="110"/>
<ChildItems>
<Popup name="HistorySubmenu" id="223">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>История</v8:content></v8:item></Title>
<ExtendedTooltip name="HistorySubmenuExtendedTooltip" id="224"/>
</Popup>
<ButtonGroup name="LinkCmds" id="5">
<Representation>Compact</Representation>
<ExtendedTooltip name="LinkCmdsExtendedTooltip" id="111"/>
<ChildItems>
<Button name="LinkBckCmd" id="6">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Переход назад</v8:content></v8:item></Title>
<Representation>Picture</Representation>
<Enabled>false</Enabled>
<CommandName>Form.Command.LinkBckCmd</CommandName>
<Picture><xr:Ref>StdPicture.Back</xr:Ref></Picture>
<ExtendedTooltip name="LinkBckCmdExtendedTooltip" id="112"/>
</Button>
<Button name="LinkFwdCmd" id="7">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Переход вперед</v8:content></v8:item></Title>
<Representation>Picture</Representation>
<Enabled>false</Enabled>
<CommandName>Form.Command.LinkFwdCmd</CommandName>
<Picture><xr:Ref>StdPicture.Forward</xr:Ref></Picture>
<ExtendedTooltip name="LinkFwdCmdExtendedTooltip" id="113"/>
</Button>
</ChildItems>
</ButtonGroup>
<Button name="FindCurCmd" id="12">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Найти текущий элемент в дереве</v8:content></v8:item></Title>
<Representation>Picture</Representation>
<Enabled>false</Enabled>
<CommandName>Form.Command.FindCurCmd</CommandName>
<Picture><xr:Ref>StdPicture.SyncContents</xr:Ref></Picture>
<ExtendedTooltip name="FindCurCmdExtendedTooltip" id="118"/>
</Button>
<ButtonGroup name="NavigateCmds" id="11">
<Representation>Compact</Representation>
<ExtendedTooltip name="NavigateCmdsExtendedTooltip" id="117"/>
<ChildItems>
<Button name="LinkPrevCmd" id="13">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Переход к предыдущему</v8:content></v8:item></Title>
<Representation>Picture</Representation>
<Enabled>false</Enabled>
<CommandName>Form.Command.LinkPrevCmd</CommandName>
<Picture><xr:Ref>StdPicture.Previous</xr:Ref></Picture>
<ExtendedTooltip name="LinkPrevCmdExtendedTooltip" id="119"/>
</Button>
<Button name="LinkNextCmd" id="14">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Переход к следующему</v8:content></v8:item></Title>
<Representation>Picture</Representation>
<Enabled>false</Enabled>
<CommandName>Form.Command.LinkNextCmd</CommandName>
<Picture><xr:Ref>StdPicture.Next</xr:Ref></Picture>
<ExtendedTooltip name="LinkNextCmdExtendedTooltip" id="120"/>
</Button>
</ChildItems>
</ButtonGroup>
<Button name="PrintCmd" id="15">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Печать</v8:content></v8:item></Title>
<Representation>Picture</Representation>
<CommandName>Form.Command.PrintCmd</CommandName>
<Picture><xr:Ref>StdPicture.Print</xr:Ref></Picture>
<ExtendedTooltip name="PrintCmdExtendedTooltip" id="121"/>
</Button>
<ButtonGroup name="PagesCmds" id="16">
<Representation>Compact</Representation>
<ExtendedTooltip name="PagesCmdsExtendedTooltip" id="122"/>
<ChildItems>
<Button name="ContentCmd" id="17">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Содержание</v8:content></v8:item></Title>
<CommandName>Form.Command.ContentCmd</CommandName>
<ExtendedTooltip name="ContentCmdExtendedTooltip" id="123"/>
</Button>
<Button name="IndexCmd" id="18">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Индекс</v8:content></v8:item></Title>
<CommandName>Form.Command.IndexCmd</CommandName>
<ExtendedTooltip name="IndexCmdExtendedTooltip" id="124"/>
</Button>
<Button name="FindCmd" id="19">
<Type>CommandBarButton</Type>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Поиск</v8:content></v8:item></Title>
<CommandName>Form.Command.FindCmd</CommandName>
<ExtendedTooltip name="FindCmdExtendedTooltip" id="125"/>
</Button>
</ChildItems>
</ButtonGroup>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
<UsualGroup name="WorkArea" id="2">
<ScrollOnCompress>true</ScrollOnCompress>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Group>AutoScreenTypeSensitive</Group>
<ExtendedTooltip name="WorkAreaExtendedTooltip" id="126"/>
<ChildItems>
<Pages name="NavigatePages" id="20">
<Width>40</Width>
<PagesRepresentation>None</PagesRepresentation>
<ExtendedTooltip name="NavigatePagesExtendedTooltip" id="127"/>
<ChildItems>
<Page name="ContentPage" id="21">
<Group>Vertical</Group>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="ContentPageExtendedTooltip" id="128"/>
<ChildItems>
<Table name="ContentTable" id="39">
<Representation>Tree</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<InitialRowActivation>Activate</InitialRowActivation>
<RowActionsShowType>DontShow</RowActionsShowType>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<FileDragMode>AsFile</FileDragMode>
<ShowCommandBar>false</ShowCommandBar>
<DataPath>ContentTable</DataPath>
<ContextMenu name="ContentTableContextMenu" id="40"><Autofill>false</Autofill></ContextMenu>
<AutoCommandBar name="ContentTableCommandBar" id="41"><Autofill>false</Autofill></AutoCommandBar>
<ExtendedTooltip name="ContentTableExtendedTooltip" id="129"/>
<SearchStringAddition name="ContentTableСтрокаПоиска" id="171"><AdditionSource><Item>ContentTable</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="ContentTableСтрокаПоискаКонтекстноеМеню" id="172"/><ExtendedTooltip name="ContentTableСтрокаПоискаРасширеннаяПодсказка" id="173"/></SearchStringAddition>
<ViewStatusAddition name="ContentTableСостояниеПросмотра" id="174"><AdditionSource><Item>ContentTable</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="ContentTableСостояниеПросмотраКонтекстноеМеню" id="175"/><ExtendedTooltip name="ContentTableСостояниеПросмотраРасширеннаяПодсказка" id="176"/></ViewStatusAddition>
<SearchControlAddition name="ContentTableУправлениеПоиском" id="177"><AdditionSource><Item>ContentTable</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="ContentTableУправлениеПоискомКонтекстноеМеню" id="178"/><ExtendedTooltip name="ContentTableУправлениеПоискомРасширеннаяПодсказка" id="179"/></SearchControlAddition>
<Events><Event name="Selection">ContentTableSelection</Event><Event name="OnActivateRow">ContentTableOnActivateRow</Event><Event name="BeforeExpand">ContentTableBeforeExpand</Event></Events>
<ChildItems>
<ColumnGroup name="ContentTableGroup" id="54">
<Group>InCell</Group>
<ExtendedTooltip name="ContentTableGroupExtendedTooltip" id="130"/>
<ChildItems>
<PictureField name="ContentTablePicture" id="55">
<ReadOnly>true</ReadOnly>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<FileDragMode>AsFile</FileDragMode>
<DataPath>ContentTable.Picture</DataPath>
<ContextMenu name="ContentTablePictureContextMenu" id="56"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="ContentTablePictureExtendedTooltip" id="131"/>
</PictureField>
<InputField name="ContentTableName" id="42">
<ReadOnly>true</ReadOnly>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<DataPath>ContentTable.Name</DataPath>
<ContextMenu name="ContentTableNameContextMenu" id="43"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="ContentTableNameExtendedTooltip" id="132"/>
</InputField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
</ChildItems>
</Page>
<Page name="IndexPage" id="22">
<Group>Vertical</Group>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="IndexPageExtendedTooltip" id="133"/>
<ChildItems>
<InputField name="Indexfield" id="29">
<TitleLocation>None</TitleLocation>
<Width>50</Width>
<AutoMaxWidth>false</AutoMaxWidth>
<ChoiceListButton>true</ChoiceListButton>
<DropListButton>true</DropListButton>
<EditTextUpdate>OnValueChange</EditTextUpdate>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ChoiceButtonPicture><xr:Ref>StdPicture.DataSearch</xr:Ref></ChoiceButtonPicture>
<DataPath>Indexfield</DataPath>
<ContextMenu name="IndexfieldContextMenu" id="30"/>
<ExtendedTooltip name="IndexfieldExtendedTooltip" id="134"/>
<Events><Event name="AutoComplete">IndexfieldAutoComplete</Event><Event name="TextEditEnd">IndexfieldTextEditEnd</Event><Event name="ChoiceProcessing">IndexfieldChoiceProcessing</Event></Events>
</InputField>
<Table name="IndexTable" id="57">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<RowActionsShowType>DontShow</RowActionsShowType>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<FileDragMode>AsFile</FileDragMode>
<ShowCommandBar>false</ShowCommandBar>
<DataPath>IndexTable</DataPath>
<ContextMenu name="IndexTableContextMenu" id="58"><Autofill>false</Autofill></ContextMenu>
<AutoCommandBar name="IndexTableCommandBar" id="59"><Autofill>false</Autofill></AutoCommandBar>
<ExtendedTooltip name="IndexTableExtendedTooltip" id="135"/>
<SearchStringAddition name="IndexTableСтрокаПоиска" id="180"><AdditionSource><Item>IndexTable</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="IndexTableСтрокаПоискаКонтекстноеМеню" id="181"/><ExtendedTooltip name="IndexTableСтрокаПоискаРасширеннаяПодсказка" id="182"/></SearchStringAddition>
<ViewStatusAddition name="IndexTableСостояниеПросмотра" id="183"><AdditionSource><Item>IndexTable</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="IndexTableСостояниеПросмотраКонтекстноеМеню" id="184"/><ExtendedTooltip name="IndexTableСостояниеПросмотраРасширеннаяПодсказка" id="185"/></ViewStatusAddition>
<SearchControlAddition name="IndexTableУправлениеПоиском" id="186"><AdditionSource><Item>IndexTable</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="IndexTableУправлениеПоискомКонтекстноеМеню" id="187"/><ExtendedTooltip name="IndexTableУправлениеПоискомРасширеннаяПодсказка" id="188"/></SearchControlAddition>
<Events><Event name="Selection">IndexTableSelection</Event><Event name="OnActivateRow">IndexTableOnActivateRow</Event></Events>
<ChildItems>
<InputField name="IndexTableName" id="62">
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<DataPath>IndexTable.Name</DataPath>
<ContextMenu name="IndexTableNameContextMenu" id="63"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="IndexTableNameExtendedTooltip" id="136"/>
</InputField>
</ChildItems>
</Table>
</ChildItems>
</Page>
<Page name="FindPage" id="23">
<Group>Vertical</Group>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="FindPageExtendedTooltip" id="137"/>
<ChildItems>
<UsualGroup name="FindFieldGroup" id="162">
<ScrollOnCompress>true</ScrollOnCompress>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Group>Horizontal</Group>
<ExtendedTooltip name="FindFieldGroupExtendedTooltip" id="163"/>
<ChildItems>
<InputField name="FindField" id="33">
<TitleLocation>None</TitleLocation>
<AutoMaxWidth>false</AutoMaxWidth>
<DropListButton>true</DropListButton>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ChoiceButtonPicture><xr:Ref>StdPicture.DataSearch</xr:Ref></ChoiceButtonPicture>
<DataPath>FindField</DataPath>
<ContextMenu name="FindFieldContextMenu" id="34"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="FindFieldExtendedTooltip" id="138"/>
<Events><Event name="EditTextChange">FindFieldEditTextChange</Event><Event name="TextEditEnd">FindFieldTextEditEnd</Event><Event name="ChoiceProcessing">FindFieldChoiceProcessing</Event></Events>
</InputField>
<Button name="FindFindCmd" id="164">
<Type>UsualButton</Type>
<Representation>Picture</Representation>
<CommandName>Form.Command.FindFindCmd</CommandName>
<Picture><xr:Ref>StdPicture.Find</xr:Ref></Picture>
<ExtendedTooltip name="FindFindCmdExtendedTooltip" id="165"/>
</Button>
</ChildItems>
</UsualGroup>
<UsualGroup name="FindCountGroup" id="166">
<ScrollOnCompress>true</ScrollOnCompress>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Group>Horizontal</Group>
<ExtendedTooltip name="FindCountGroupExtendedTooltip" id="167"/>
<ChildItems>
<LabelDecoration name="FindCountTitle" id="168">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Найдено:</v8:content></v8:item></Title>
<ContextMenu name="FindCountTitleContextMenu" id="169"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="FindCountTitleExtendedTooltip" id="170"/>
</LabelDecoration>
<LabelDecoration name="FindCount" id="37">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>0</v8:content></v8:item></Title>
<ContextMenu name="FindCountContextMenu" id="38"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="FindCountExtendedTooltip" id="139"/>
</LabelDecoration>
</ChildItems>
</UsualGroup>
<Table name="FindTable" id="148">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<RowActionsShowType>DontShow</RowActionsShowType>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<FileDragMode>AsFile</FileDragMode>
<ShowCommandBar>false</ShowCommandBar>
<DataPath>FindTable</DataPath>
<ContextMenu name="FindTableContextMenu" id="149"><Autofill>false</Autofill></ContextMenu>
<AutoCommandBar name="FindTableCommandBar" id="150"/>
<ExtendedTooltip name="FindTableExtendedTooltip" id="151"/>
<SearchStringAddition name="FindTableСтрокаПоиска" id="189"><AdditionSource><Item>FindTable</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="FindTableСтрокаПоискаКонтекстноеМеню" id="190"/><ExtendedTooltip name="FindTableСтрокаПоискаРасширеннаяПодсказка" id="191"/></SearchStringAddition>
<ViewStatusAddition name="FindTableСостояниеПросмотра" id="192"><AdditionSource><Item>FindTable</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="FindTableСостояниеПросмотраКонтекстноеМеню" id="193"/><ExtendedTooltip name="FindTableСостояниеПросмотраРасширеннаяПодсказка" id="194"/></ViewStatusAddition>
<SearchControlAddition name="FindTableУправлениеПоиском" id="195"><AdditionSource><Item>FindTable</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="FindTableУправлениеПоискомКонтекстноеМеню" id="196"/><ExtendedTooltip name="FindTableУправлениеПоискомРасширеннаяПодсказка" id="197"/></SearchControlAddition>
<Events><Event name="Selection">FindTableSelection</Event></Events>
<ChildItems>
<InputField name="FindTableName" id="155">
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<DataPath>FindTable.Name</DataPath>
<ContextMenu name="FindTableNameContextMenu" id="156"/>
<ExtendedTooltip name="FindTableNameExtendedTooltip" id="157"/>
</InputField>
</ChildItems>
</Table>
</ChildItems>
</Page>
</ChildItems>
</Pages>
<UsualGroup name="ViewArea" id="24">
<ScrollOnCompress>true</ScrollOnCompress>
<HorizontalStretch>true</HorizontalStretch>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<Group>Vertical</Group>
<ExtendedTooltip name="ViewAreaExtendedTooltip" id="142"/>
<ChildItems>
<HTMLDocumentField name="ViewField" id="25">
<TitleLocation>None</TitleLocation>
<DataPath>ViewField</DataPath>
<ContextMenu name="ViewFieldContextMenu" id="26"><ChildItems><ButtonGroup name="CmdGr1" id="105"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Cmd gr1</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Cmd gr1</v8:content></v8:item></ToolTip><ExtendedTooltip name="CmdGr1ExtendedTooltip" id="143"/><ChildItems><Button name="LinkBack" id="104"><Type>CommandBarButton</Type><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Назад</v8:content></v8:item></Title><Enabled>false</Enabled><CommandName>Form.Command.LinkBckCmd</CommandName><ExtendedTooltip name="LinkBackExtendedTooltip" id="144"/></Button><Button name="LinkForward" id="102"><Type>CommandBarButton</Type><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вперед</v8:content></v8:item></Title><Enabled>false</Enabled><CommandName>Form.Command.LinkFwdCmd</CommandName><ExtendedTooltip name="LinkForwardExtendedTooltip" id="145"/></Button></ChildItems></ButtonGroup><Button name="FindInTree" id="107"><Type>CommandBarButton</Type><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Найти в дереве</v8:content></v8:item></Title><Enabled>false</Enabled><CommandName>Form.Command.FindCurCmd</CommandName><ExtendedTooltip name="FindInTreeExtendedTooltip" id="146"/></Button></ChildItems></ContextMenu>
<ExtendedTooltip name="ViewFieldExtendedTooltip" id="147"/>
<Events><Event name="DocumentComplete">ViewFieldDocumentComplete</Event><Event name="OnClick">ViewFieldOnClick</Event></Events>
</HTMLDocumentField>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>

</ChildItems>
<Attributes>
<Attribute name="Indexfield" id="1"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="ViewField" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="FindField" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="State" id="4"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="ContentTable" id="8"><Type><v8:Type>v8:ValueTree</v8:Type></Type><Columns><Column name="Value" id="1"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column><Column name="Name" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column><Column name="Picture" id="3"><Type><v8:Type>v8ui:Picture</v8:Type></Type></Column><Column name="Vid" id="4"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column><Column name="Loaded" id="5"><Type><v8:Type>xs:boolean</v8:Type></Type></Column><Column name="HasChild" id="6"><Type><v8:Type>xs:boolean</v8:Type></Type></Column></Columns></Attribute>
<Attribute name="IndexTable" id="9"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns><Column name="Value" id="1"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Column><Column name="Name" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column></Columns></Attribute>
<Attribute name="FindTable" id="10"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns><Column name="Value" id="1"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column><Column name="Name" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column><Column name="Cont" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column></Columns></Attribute>
<Attribute name="HLinks" id="11"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Attribute>
<Attribute name="ForDlgState" id="12"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="IndexEdited" id="14"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="HighlightWords" id="13"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Attribute>
<Attribute name="NeedHighlight" id="15"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="LinkFwdCmd" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Link fwd cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Переход вперед</v8:content></v8:item></ToolTip><Shortcut>Alt+R</Shortcut><Action>LinkFwdCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="LinkBckCmd" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Link bck cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Переход назад</v8:content></v8:item></ToolTip><Shortcut>Alt+L</Shortcut><Action>LinkBckCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="FindCurCmd" id="8"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Find cur cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Найти текущий элемент в дереве</v8:content></v8:item></ToolTip><Action>FindCurCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="LinkPrevCmd" id="9"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Link prev cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Переход к предыдущему</v8:content></v8:item></ToolTip><Action>LinkPrevCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="LinkNextCmd" id="10"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Link next cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Переход к следующему</v8:content></v8:item></ToolTip><Action>LinkNextCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="PrintCmd" id="11"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Print cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Печать</v8:content></v8:item></ToolTip><Shortcut>Ctrl+P</Shortcut><Action>PrintCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="ContentCmd" id="12"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Content cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Содержание</v8:content></v8:item></ToolTip><Action>ContentCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="IndexCmd" id="13"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Index cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Индекс</v8:content></v8:item></ToolTip><Action>IndexCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="FindCmd" id="14"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Find cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Поиск</v8:content></v8:item></ToolTip><Action>FindCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="FindFindCmd" id="15"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Find find cmd</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Найти</v8:content></v8:item></ToolTip><Action>FindFindCmd</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: HELP_KEY,
    uuid: "47d51d53-9b9a-4d91-8b48-4f8945fd16ca",
    name: "Help",
    form_xml: PLATFORM_FORM_XML,
    last_id: 330,
    collections_first: true,
    row_actions: false,
};

const MOD_CTX: &str = "urn:module:sysform:47d51d53-9b9a-4d91-8b48-4f8945fd16ca@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:47d51d53-9b9a-4d91-8b48-4f8945fd16ca@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";
const CORRECT_OPENED: &str = "CorrectOpenedAtServer";
const CREATED_BUTTON_CLASS: &str = "b7adf1e3-d997-4e79-b49c-e190276230ad";
const NAVIGATE_PAGES_ID: &str = "20";

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
</Form>"#;

const CLIENT_MODULE_CTX: &str = r##"&AtClient
Var Ext;
&AtClient
Var History;
&AtClient
Var HistoryTitles;
&AtClient
Var Current;
&AtClient
Var Loading;
&AtClient
Var ContentReady;
&AtClient
Var IndexReady;
&AtClient
Var FirstActivation;
&AtClient
Var Completing;
&AtClient
Var SearchText;

&AtClient
Procedure Init(ExtObject)
	Ext = ExtObject;
EndProcedure

&AtClient
Procedure OnOpen(Cancel)
	History = New Array;
	HistoryTitles = New Array;
	Current = "";
	SearchText = "";
	Loading = False;
	ContentReady = False;
	IndexReady = False;
	FirstActivation = True;
	Completing = False;
	IndexEdited = False;
	ForDlgState = False;
	NeedHighlight = False;
	Ext.InitializeContent(ContentTable);
	Ext.LoadSettings(Items.FindField.ChoiceList, Items.Indexfield.ChoiceList);
	Cancel = Not Refresh();
EndProcedure

&AtClient
Procedure OnClose(Exit)
	If Not Exit Then
		Ext.StoreSettings(Items.FindField.ChoiceList, Items.Indexfield.ChoiceList);
	EndIf;
EndProcedure

&AtClient
Function Refresh()
	ShowState();
	If HLinks = Undefined Or HLinks.Count() = 0 Then
		UpdateCommands();
		Return True;
	EndIf;
	Return ShowTopics(HLinks);
EndFunction

&AtClient
Function ShowTopics(Links)
	Link = Ext.ShowTopic(Links);
	If Link = "" Then
		Return False;
	EndIf;
	ShowLink(Link);
	Return True;
EndFunction

&AtClient
Procedure ShowLink(Link)
	If Link <> Undefined And Link <> "" Then
		ViewField = Ext.ConvertLink(Link, True);
		Loading = True;
	EndIf;
EndProcedure

&AtClient
Procedure ShowState()
	Items.ContentCmd.Check = False;
	Items.IndexCmd.Check = False;
	Items.FindCmd.Check = False;
	If State = 0 Then
		Items.NavigatePages.Visible = False;
	Else
		Items.NavigatePages.Visible = True;
	EndIf;
	If State = 1 Then
		Items.NavigatePages.CurrentPage = Items.ContentPage;
		Items.ContentCmd.Check = True;
		ContentReady = True;
	ElsIf State = 2 Then
		If Not IndexReady Then
			Ext.InitializeIndex(IndexTable);
			IndexReady = True;
		EndIf;
		Items.NavigatePages.CurrentPage = Items.IndexPage;
		Items.IndexCmd.Check = True;
	ElsIf State = 3 Then
		Items.NavigatePages.CurrentPage = Items.FindPage;
		Items.FindCmd.Check = True;
	EndIf;
	UpdateCommands();
EndProcedure

&AtClient
Procedure SwitchState(Pane)
	If State = Pane Then
		State = 0;
	Else
		State = Pane;
	EndIf;
	ShowState();
EndProcedure

&AtClient
Procedure UpdateCommands()
	Position = Undefined;
	Count = 0;
	If History <> Undefined Then
		Count = History.Count();
		Position = History.Find(Current);
	EndIf;
	Back = Count > 1 And Position <> Undefined And Position > 0;
	Forward = Count > 1 And Position <> Undefined And Position < Count - 1;
	Items.LinkBckCmd.Enabled = Back;
	Items.LinkFwdCmd.Enabled = Forward;
	Items.LinkBack.Enabled = Back;
	Items.LinkForward.Enabled = Forward;
	Items.LinkPrevCmd.Enabled = ContentReady;
	Items.LinkNextCmd.Enabled = ContentReady;
	Items.FindCurCmd.Enabled = Count > 0;
	Items.FindInTree.Enabled = Count > 0;
	If Count > 0 Then
		For Each Entry In Items.HistorySubmenu.ChildItems Do
			Index = HistoryIndex(Entry.Name);
			Entry.Check = Index < Count And History[Index] = Current;
		EndDo;
	EndIf;
EndProcedure

&AtClient
Function HistoryIndex(Name)
	Return Number(StrReplace(StrReplace(Name, "_", ""), "HistoryItem", ""));
EndFunction

&AtClient
Function PageBase()
	Anchor = StrFind(ViewField, "#");
	If Anchor > 0 Then
		Return Left(ViewField, Anchor - 1);
	EndIf;
	Return ViewField;
EndFunction

&AtClient
Function FullLink(Link)
	Base = PageBase();
	If Left(Link, 1) = "#" Then
		Return Base + Link;
	ElsIf Left(Link, 15) = "applewebdata://" Then
		Return Base + Mid(Link, 53);
	EndIf;
	Return StrReplace(Link, "about:blank", Base);
EndFunction

&AtClient
Function PlainTitle(TopicTitle)
	Return StrReplace(StrReplace(TopicTitle, Chars.NBSp, " "), "&nbsp;", " ");
EndFunction

&AtClient
Procedure ViewFieldDocumentComplete(Item)
	Document = Item.Document;
	If Document = Undefined Then
		Return;
	EndIf;
	TopicTitle = "";
	For Each Heading In Document.getElementsByTagName("h1") Do
		TopicTitle = Heading.innerHTML;
		Break;
	EndDo;
	If TopicTitle = "" Then
		TopicTitle = Document.title;
	EndIf;
	Link = Ext.ConvertLink(FullLink(Document.URL), False);
	If Not Loading And Ext.ConvertLink(ViewField, False) <> Link Then
		ViewField = Ext.ConvertLink(Link, True);
	EndIf;
	Loading = False;
	If History <> Undefined And TopicTitle <> "" And History.Find(Link) = Undefined Then
		AddToHistory(Link, TopicTitle);
	EndIf;
	Current = Link;
	UpdateCommands();
	If NeedHighlight Then
		For Each Body In Document.getElementsByTagName("body") Do
			Body.innerHTML = Ext.Highlight(Body.innerHTML, HighlightWords);
			Break;
		EndDo;
		NeedHighlight = False;
	EndIf;
EndProcedure

&AtClient
Procedure AddToHistory(Link, TopicTitle)
	Position = History.Find(Current);
	If Position <> Undefined Then
		While History.Count() > Position + 1 Do
			History.Delete(History.Count() - 1);
			HistoryTitles.Delete(HistoryTitles.Count() - 1);
		EndDo;
	EndIf;
	History.Add(Link);
	HistoryTitles.Add(PlainTitle(TopicTitle));
	CorrectOpenedAtServer(History, HistoryTitles);
EndProcedure

&AtClient
Procedure ViewFieldOnClick(Item, EventData, StandardProcessing)
	If EventData.Anchor <> Undefined And EventData.Anchor.target = "_blank" Then
		StandardProcessing = False;
		If EventData.Href <> Undefined Then
			GotoURL(EventData.Href);
		EndIf;
		Return;
	EndIf;
	Href = EventData.Href;
	If Href <> Undefined And Href <> ViewField And Href = FullLink(Href) Then
		ViewField = Href;
	EndIf;
EndProcedure

&AtClient
Procedure HistoryItemCmd(Command)
	Index = HistoryIndex(Command.Name);
	If Index >= 0 And Index < History.Count() Then
		ShowLink(History[Index]);
	EndIf;
EndProcedure

&AtClient
Procedure LinkBckCmd(Command)
	Position = History.Find(Current);
	If Position <> Undefined And Position > 0 Then
		ShowLink(History[Position - 1]);
	EndIf;
EndProcedure

&AtClient
Procedure LinkFwdCmd(Command)
	Position = History.Find(Current);
	If Position <> Undefined And Position < History.Count() - 1 Then
		ShowLink(History[Position + 1]);
	EndIf;
EndProcedure

&AtClient
Function Siblings(Row)
	Parent = Row.GetParent();
	If Parent = Undefined Then
		Return ContentTable.GetItems();
	EndIf;
	Return Parent.GetItems();
EndFunction

&AtClient
Function OpenedChildren(Row)
	Id = Row.GetID();
	If Not Row.Loaded Then
		Ext.ExpandContent(ContentTable, Id);
	EndIf;
	If Not Items.ContentTable.Expanded(Id) Then
		Items.ContentTable.Expand(Id);
	EndIf;
	Return Row.GetItems();
EndFunction

&AtClient
Function NextRow(Row)
	If Row.HasChild Then
		Children = OpenedChildren(Row);
		If Children.Count() > 0 Then
			Return Children[0];
		EndIf;
	EndIf;
	Step = Row;
	While Step <> Undefined Do
		Rows = Siblings(Step);
		Index = Rows.IndexOf(Step);
		If Index < Rows.Count() - 1 Then
			Return Rows[Index + 1];
		EndIf;
		Step = Step.GetParent();
	EndDo;
	Return Row;
EndFunction

&AtClient
Function PreviousRow(Row)
	Rows = Siblings(Row);
	Index = Rows.IndexOf(Row);
	If Index = 0 Then
		Parent = Row.GetParent();
		Return ?(Parent = Undefined, Row, Parent);
	EndIf;
	Result = Rows[Index - 1];
	While Result.HasChild Do
		Children = OpenedChildren(Result);
		If Children.Count() = 0 Then
			Break;
		EndIf;
		Result = Children[Children.Count() - 1];
	EndDo;
	Return Result;
EndFunction

&AtClient
Procedure MoveInContent(Forward)
	If Not ContentReady Or Items.ContentTable.CurrentRow = Undefined Then
		Return;
	EndIf;
	Row = ContentTable.FindByID(Items.ContentTable.CurrentRow);
	If Forward Then
		Target = NextRow(Row);
	Else
		Target = PreviousRow(Row);
	EndIf;
	ShowLink(Target.Value);
	Items.ContentTable.CurrentRow = Target.GetID();
EndProcedure

&AtClient
Procedure LinkPrevCmd(Command)
	MoveInContent(False);
EndProcedure

&AtClient
Procedure LinkNextCmd(Command)
	MoveInContent(True);
EndProcedure

&AtClient
Function SelectByVid(Rows, Vid)
	For Each Row In Rows Do
		If Row.Vid = Vid Then
			Items.ContentTable.CurrentRow = Row.GetID();
			Return True;
		EndIf;
		If Row.HasChild And SelectByVid(Row.GetItems(), Vid) Then
			Return True;
		EndIf;
	EndDo;
	Return False;
EndFunction

&AtClient
Procedure FindCurCmd(Command)
	If State <> 1 Then
		State = 1;
		ShowState();
	EndIf;
	Vid = Ext.FindContent(ContentTable, Current);
	If Vid <> Undefined Then
		SelectByVid(ContentTable.GetItems(), Vid);
	EndIf;
EndProcedure

&AtClient
Procedure PrintCmd(Command)
	Ext.Print(Items.ViewField);
EndProcedure

&AtClient
Procedure ContentCmd(Command)
	SwitchState(1);
EndProcedure

&AtClient
Procedure IndexCmd(Command)
	SwitchState(2);
EndProcedure

&AtClient
Procedure FindCmd(Command)
	SwitchState(3);
EndProcedure

&AtClient
Procedure ContentTableSelection(Item, SelectedRow, Field, StandardProcessing)
	ShowLink(Item.CurrentData.Value);
EndProcedure

&AtClient
Procedure ContentTableBeforeExpand(Item, Row, Cancel)
	Ext.ExpandContent(ContentTable, Row);
EndProcedure

&AtClient
Procedure ContentTableOnActivateRow(Item)
	If FirstActivation Then
		FirstActivation = False;
		Items.ContentTable.Expand(ContentTable.GetItems()[0].GetID());
	EndIf;
EndProcedure

&AtClient
Procedure IndexChosen(Link, Text) Export
	If TypeOf(Link) = Type("String") Then
		If Text <> Undefined And Text <> "" Then
			RememberIndexText(Text);
		EndIf;
		ShowLink(Link);
	EndIf;
EndProcedure

&AtClient
Procedure IndexTableSelection(Item, SelectedRow, Field, StandardProcessing)
	Links = Item.CurrentData.Value;
	If Links.Count() > 1 Then
		Dialog = GetForm("sysForm:HelpDlg");
		Dialog.LinksList = Links;
		Dialog.OnCloseNotifyDescription = New NotifyDescription("IndexChosen", ThisForm, Item.CurrentData.Name);
		Dialog.Open();
	Else
		RememberIndexText(Item.CurrentData.Name);
		ShowLink(Links[0].Value);
	EndIf;
EndProcedure

&AtClient
Procedure IndexTableOnActivateRow(Item)
	If State = 2 And Not Completing And Items.IndexTable.CurrentRow <> Undefined Then
		Indexfield = IndexTable.FindByID(Items.IndexTable.CurrentRow).Name;
	EndIf;
EndProcedure

&AtClient
Procedure RememberIndexText(Text)
	List = Items.Indexfield.ChoiceList;
	Entry = List.FindByValue(Text);
	If Entry = Undefined Then
		List.Insert(0, Text);
	Else
		Index = List.IndexOf(Entry);
		List.Move(Index, -Index);
	EndIf;
EndProcedure

&AtClient
Procedure ShowIndexText(Text)
	If Text = Undefined Or Text = "" Then
		Return;
	EndIf;
	Start = Lower(Text);
	For Each Row In IndexTable Do
		If StrStartsWith(Lower(Row.Name), Start) Then
			Items.IndexTable.CurrentRow = Row.GetID();
			Return;
		EndIf;
	EndDo;
EndProcedure

&AtClient
Procedure IndexfieldAutoComplete(Item, Text, ChoiceData, Wait, StandardProcessing)
	Completing = True;
	ShowIndexText(Text);
	Completing = False;
EndProcedure

&AtClient
Procedure IndexfieldTextEditEnd(Item, Text, ChoiceData, StandardProcessing)
	If Text <> "" Then
		Items.Indexfield.ChoiceList.Add(Text);
	EndIf;
EndProcedure

&AtClient
Procedure IndexfieldChoiceProcessing(Item, SelectedValue, StandardProcessing)
	ShowIndexText(SelectedValue);
EndProcedure

&AtClient
Procedure FoundCount(Count, Parameters) Export
	Items.FindCount.Title = ?(Count = Undefined, "0", String(Count));
EndProcedure

&AtClient
Procedure RunSearch()
	If SearchText = "" Then
		Return;
	EndIf;
	If Items.FindField.ChoiceList.FindByValue(SearchText) = Undefined Then
		Items.FindField.ChoiceList.Insert(0, SearchText);
	EndIf;
	FindField = SearchText;
	Ext.Find(New NotifyDescription("FoundCount", ThisForm), FindTable, SearchText);
EndProcedure

&AtClient
Procedure FindFindCmd(Command)
	RunSearch();
EndProcedure

&AtClient
Procedure FindFieldChoiceProcessing(Item, SelectedValue, StandardProcessing)
	SearchText = SelectedValue;
	AttachIdleHandler("RunSearch", 0.1, True);
EndProcedure

&AtClient
Procedure FindFieldEditTextChange(Item, Text, StandardProcessing)
	StandardProcessing = False;
EndProcedure

&AtClient
Procedure FindFieldTextEditEnd(Item, Text, ChoiceData, Parameters, StandardProcessing)
	SearchText = Text;
	AttachIdleHandler("RunSearch", 0.1, True);
EndProcedure

&AtClient
Procedure FoundTopic(Link, Words, Parameters) Export
	HighlightWords = Words;
	If Link <> Undefined And Link <> "" Then
		ShowLink(Link);
		NeedHighlight = True;
	EndIf;
EndProcedure

&AtClient
Procedure FindTableSelection(Item, SelectedRow, Field, StandardProcessing)
	Ext.FindWords(New NotifyDescription("FoundTopic", ThisForm), Item.CurrentData.Value, Item.CurrentData.Cont);
EndProcedure
"##;

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(MOD_CTX) {
        Some(format!("\u{feff}{}", CLIENT_MODULE_CTX.replace('\n', "\r\n")).into_bytes())
    } else if base.eq_ignore_ascii_case(MOD_WOC) {
        Some("\u{feff}\r\n".as_bytes().to_vec())
    } else {
        None
    }
}

pub(crate) fn is_help_key(key: &str) -> bool {
    key == HELP_KEY || key.eq_ignore_ascii_case(HELP_FORM_ID)
}

const FORM_COMMANDS: &[(&str, &str)] = &[
    ("4", "LinkFwdCmd"),
    ("5", "LinkBckCmd"),
    ("8", "FindCurCmd"),
    ("9", "LinkPrevCmd"),
    ("10", "LinkNextCmd"),
    ("11", "PrintCmd"),
    ("12", "ContentCmd"),
    ("13", "IndexCmd"),
    ("14", "FindCmd"),
    ("15", "FindFindCmd"),
];

fn commands_xml() -> String {
    FORM_COMMANDS
        .iter()
        .map(|(n, name)| {
            format!(
                "<command id=\"{n}:{COMMANDS}\" name=\"{name}\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"{name}\" callType=\"Before\"/></lf:handlers></command>"
            )
        })
        .collect()
}

const SEARCH_FIELDS: [(&str, &str); 2] = [("29", "Indexfield"), ("33", "FindField")];

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{HELP_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "Help", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{HELP_KEY}: {e}")))?;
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
    leaf(&mut out, "id", &[], HELP_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], FORM.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/Help.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("<methods><srvMtd>");
    for m in ["OnCreateAtServer", CORRECT_OPENED] {
        out.push_str(&format!(
            "<proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{m}\" params=\"2\"/>"
        ));
    }
    out.push_str("</srvMtd></methods></moduleIds><elchs>");
    for (id, _) in SEARCH_FIELDS {
        out.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field><lf:inputData><lf:pict t=\"false\"/></lf:inputData>\
</lf:field></lf:elemcs>"
        ));
    }
    out.push_str("</elchs>");
    for id in [1, 2, 3, 4, 8, 9, 10, 11, 12, 14, 13, 15] {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    out.push_str(&commands_xml());
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    let table =
        "<uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/>";
    let list = "<uo:v><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">-1</v8:lastId></uo:v>";
    out.push_str(&format!(
        "<props><uo:v/><uo:v/><uo:v/><uo:v>0</uo:v><uo:v/>{table}{table}{list}<uo:v>false</uo:v><uo:v>false</uo:v>\
{list}<uo:v>false</uo:v></props>"
    ));
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str(
        "<cd><t id=\"39\"><ccn>universalTree</ccn></t><t id=\"57\"><ccn>universalCollection</ccn></t>\
<t id=\"148\"><ccn>universalCollection</ccn></t></cd><dd><m ce=\"39\"/></dd>",
    );
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>Help/Такси/НастройкиОкнаТонкогоКлиента</wokey>");
    out.push_str("<ucDsc/>");
    out.push_str("<picmnf><manifest><pic t=\"false\"/><extended>false</extended></manifest></picmnf><hippo><key/><pre>");
    for (_, name) in SEARCH_FIELDS {
        out.push_str(&format!(
            "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:TextBox\"><hlfl:pict t=\"false\"/></hlfl:elem>\
</hlfl:item>"
        ));
    }
    out.push_str("</pre></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(39),
        fid,
        form_id: HELP_FORM_ID.into(),
        form,
        descr: Descr {
            structures: vec![Structure {
                name: "root".into(),
                fields: Vec::new(),
            }],
            collections: Vec::new(),
            trees: Vec::new(),
        },
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        added_lines: Default::default(),
        spec_items: spec.desc.items,
        created_base: None,
        events: Vec::new(),
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (vec![CORRECT_OPENED.to_string()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

pub(crate) fn call(text: &str) -> Result<String, QueryError> {
    let refuse = |what: &str| Err(QueryError::Unobserved(format!("{HELP_KEY}: {what}")));
    let doc = roxmltree::Document::parse(text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let prm = child(r, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    if prm.attribute("name") != Some(CORRECT_OPENED) {
        return refuse(&format!(
            "the server method {}",
            prm.attribute("name").unwrap_or_default()
        ));
    }
    let arrays: Vec<Vec<String>> = prm
        .children()
        .filter(|c| c.is_element())
        .map(|p| {
            p.children()
                .filter(|v| v.is_element())
                .map(|v| v.text().unwrap_or_default().to_string())
                .collect()
        })
        .collect();
    let [links, titles] = arrays.as_slice() else {
        return refuse("CorrectOpenedAtServer without its two arrays");
    };
    if links.len() != 1 || titles.len() != 1 {
        return refuse("a history of more than one topic");
    }
    let hidden: Vec<(&str, &str)> = child(r, "elchs")
        .map(|e| {
            e.children()
                .filter(|c| c.is_element())
                .map(|c| {
                    let what = c.children().find(|g| g.is_element()).map(|g| {
                        (
                            g.tag_name().name(),
                            g.attribute("visible").unwrap_or_default(),
                            g.attributes().count(),
                        )
                    });
                    match (c.attribute("type"), c.attribute("id"), what) {
                        (Some("3"), Some(id), Some(("group", "false", 1))) => (id, "group"),
                        _ => ("", ""),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let pages_hidden = match hidden.as_slice() {
        [] => false,
        [(NAVIGATE_PAGES_ID, "group")] => true,
        _ => {
            return refuse(
                "the changes of the items of the client other than the navigation pages hidden",
            );
        }
    };
    let head = &text[..child(r, "elchs").map_or(0, |e| e.range().start)];
    let head = match (head.find("<rKey>"), head.find("</rKey>")) {
        (Some(a), Some(z)) => format!("{}{}", &head[..a], &head[z + "</rKey>".len()..]),
        _ => return refuse("the request without its rKey"),
    };
    let dd = child(r, "dd")
        .map(|d| &text[d.range()])
        .ok_or_else(|| QueryError::Request("call: no dd".into()))?;
    let title = esc(&titles[0]);
    let name = "_0HistoryItem";
    let id = last_element_id()? + 1;
    let command = format!("1:{COMMANDS}");
    let mut out = format!("\u{feff}{}", head.trim_start_matches('\u{feff}'));
    out.push_str(&format!(
        "<elchs><lf:elemcs type=\"0\" id=\"{id}\" pid=\"{HISTORY_SUBMENU_ID}\" aid=\"0\" name=\"{name}\">\
<lf:guid>{CREATED_BUTTON_CLASS}</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:button org=\"AddedFromContext\" kind=\"CommandBarButton\"><lf:command>{command}</lf:command>\
<lf:commandParam xsi:nil=\"true\"/><lf:title>{title}</lf:title></lf:button></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:button org=\"AddedFromContext\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:button kind=\"CommandBarButton\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:button><lf:title>{title}</lf:title></lf:button></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{id}\"><lf:button><lf:command>{command}</lf:command></lf:button></lf:elemcs></elchs><pchs/>"
    ));
    out.push_str(dd);
    out.push_str(&commands_xml());
    out.push_str(&format!(
        "<command id=\"{command}\" name=\"{name}\"><lf:handlers><lf:handler handlerName=\"HistoryItemCmd\" \
callType=\"Before\"/></lf:handlers></command><ucDsc/><hippo><key/><pre>\
<hlfl:item name=\"HistorySubmenu\" create=\"true\" index=\"0\"><hlfl:parent>MainCmdBar</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Submenu\"><hlfl:e formItem=\"HistorySubmenu\"><hlfl:title>История</hlfl:title><hlfl:cats>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"{name}\" create=\"true\"><hlfl:parent>HistorySubmenu</hlfl:parent><hlfl:elem xsi:type=\"hlfl:Command\" \
locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\"><hlfl:e formItem=\"{name}\"><hlfl:title>{title}</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>"
    ));
    if pages_hidden {
        out.push_str(&hidden_pages_pre()?);
    }
    out.push_str("</pre></hippo></request>");
    Ok(out)
}

const HISTORY_SUBMENU_ID: &str = "223";

fn last_element_id() -> Result<i64, QueryError> {
    let cfg = md_model::Configuration::default();
    let elements = super::elements::elements(&cfg, &FORM.id())
        .map_err(|e| QueryError::Unobserved(format!("{HELP_KEY}: {e:?}")))?;
    let doc = roxmltree::Document::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Unobserved(format!("{HELP_KEY}: {e}")))?;
    doc.descendants()
        .filter_map(|n| n.attribute("id")?.parse::<i64>().ok())
        .max()
        .ok_or_else(|| QueryError::Unobserved(format!("{HELP_KEY}: no ids")))
}

fn hidden_pages_pre() -> Result<String, QueryError> {
    const HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let fail = |e: String| QueryError::Unobserved(format!("{HELP_KEY}: {e}"));
    let cfg = md_model::Configuration::default();
    let id = FORM.id();
    let elements = super::elements::elements(&cfg, &id).map_err(|e| fail(format!("{e:?}")))?;
    let titles = super::elements::field_titles(&cfg, &id);
    let hidden = std::collections::BTreeSet::new();
    let pictures = std::collections::BTreeMap::new();
    let form = super::hippo::Form {
        titles: &titles,
        hidden: &hidden,
        cfg: &cfg,
        id: &id,
        pictures: &pictures,
    };
    let layout = super::hippo::layouter(&elements, &form).map_err(fail)?;
    let doc = roxmltree::Document::parse(layout.trim_start_matches('\u{feff}'))
        .map_err(|e| fail(e.to_string()))?;
    let mut inside: Vec<String> = Vec::new();
    let mut out = String::new();
    for n in doc.descendants().filter(|n| {
        n.has_tag_name((HL, "item")) && n.parent().is_some_and(|p| p.tag_name().name() == "hippo")
    }) {
        let name = n.attribute("name").unwrap_or_default();
        let parent = n
            .children()
            .find(|c| c.has_tag_name((HL, "parent")))
            .and_then(|p| p.text());
        let kind = n
            .children()
            .find(|c| c.has_tag_name((HL, "elem")))
            .and_then(|e| e.attribute((XSI, "type")))
            .unwrap_or_default();
        let e = if name == "NavigatePages#richGroup" || name == "NavigatePages" {
            "visible=\"false\" groupVisible=\"false\""
        } else if inside.is_empty() {
            continue;
        } else if parent.is_some_and(|p| inside.iter().any(|i| i == p)) {
            "visible=\"true\" groupVisible=\"false\""
        } else if parent.is_none() && kind == "hlfl:ContextMenu" {
            "visible=\"true\""
        } else {
            break;
        };
        inside.push(name.to_string());
        out.push_str(&format!(
            "<hlfl:item name=\"{}\"><hlfl:elem xsi:type=\"{}\"><hlfl:e {e}/></hlfl:elem></hlfl:item>",
            esc(name),
            esc(kind)
        ));
    }
    Ok(out)
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    escape(s, &mut out);
    out
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}
