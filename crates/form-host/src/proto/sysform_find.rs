use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, leaf};

pub(crate) const FIND_KEY: &str = "sysForm:UniversalListFindExtForm";
pub(crate) const FIND_FORM_ID: &str = "urn:form:sys:19c4060c-4cf2-4eb3-8869-03bff459196a";
const MOD_CTX: &str = "urn:module:sysform:19c4060c-4cf2-4eb3-8869-03bff459196a@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:19c4060c-4cf2-4eb3-8869-03bff459196a@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<Attributes>
<Attribute name="FieldIndex" id="3"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="CurrentGroup" id="14"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="CompareType" id="20"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="OnlyCurrentGroup" id="4"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="ExcludeChildrenGroups" id="6"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="HaveHierarchy" id="5"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Найти</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<EnterKeyBehavior>DefaultButton</EnterKeyBehavior>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="Find" id="1"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.Find</CommandName><ExtendedTooltip name="FindExtendedTooltip" id="25"/></Button>
<Button name="Cancel" id="9"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.Cancel</CommandName><ExtendedTooltip name="CancelExtendedTooltip" id="27"/></Button>
<Button name="Справка" id="7"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="29"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<UsualGroup name="Main" id="4">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Main</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Main</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="MainExtendedTooltip" id="30"/>
<ChildItems>
<InputField name="FieldSelector" id="6">
<DataPath>FieldIndex</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>&amp;Где искать</v8:content></v8:item></Title>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<HorizontalStretch>true</HorizontalStretch>
<AutoMaxWidth>false</AutoMaxWidth>
<Wrap>false</Wrap>
<ListChoiceMode>true</ListChoiceMode>
<QuickChoice>true</QuickChoice>
<ChooseType>false</ChooseType>
<TypeDomainEnabled>false</TypeDomainEnabled>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="FieldSelectorКонтекстноеМеню" id="12"/>
<ExtendedTooltip name="FieldSelectorРасширеннаяПодсказка" id="32"/>
<Events><Event name="OnChange">FieldSelectorOnChange</Event></Events>
</InputField>
<InputField name="Pattern" id="3">
<DataPath>Pattern</DataPath>
<DefaultItem>true</DefaultItem>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>&amp;Что искать</v8:content></v8:item></Title>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<AutoMaxWidth>false</AutoMaxWidth>
<Wrap>false</Wrap>
<PasswordMode>false</PasswordMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="PatternКонтекстноеМеню" id="11"/>
<ExtendedTooltip name="PatternРасширеннаяПодсказка" id="31"/>
<Events><Event name="OnChange">PatternOnChange</Event><Event name="Clearing">PatternClearing</Event></Events>
</InputField>
<RadioButtonField name="CompareType" id="35">
<DataPath>CompareType</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Как искать</v8:content></v8:item></Title>
<RadioButtonType>RadioButtons</RadioButtonType>
<ChoiceList>
<xr:Item xmlns:xr="http://v8.1c.ru/8.3/xcf/readable"><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>По началу строки</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">0</Value></xr:Value></xr:Item>
<xr:Item xmlns:xr="http://v8.1c.ru/8.3/xcf/readable"><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>По части строки</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">1</Value></xr:Value></xr:Item>
<xr:Item xmlns:xr="http://v8.1c.ru/8.3/xcf/readable"><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>По точному совпадению</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">2</Value></xr:Value></xr:Item>
</ChoiceList>
<ContextMenu name="CompareTypeКонтекстноеМеню" id="36"/>
<ExtendedTooltip name="CompareTypeРасширеннаяПодсказка" id="37"/>
<Events><Event name="OnChange">CompareTypeOnChange</Event></Events>
</RadioButtonField>
<Pages name="HierarchyOptions" id="41">
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Hierarchy options</v8:content></v8:item></ToolTip>
<PagesRepresentation>None</PagesRepresentation>
<ExtendedTooltip name="HierarchyOptionsРасширеннаяПодсказка" id="42"/>
<ChildItems>
<Page name="HierNormal" id="43">
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Hier normal</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<ExtendedTooltip name="HierNormalРасширеннаяПодсказка" id="44"/>
<ChildItems>
<LabelField name="CurrentGroup" id="15">
<DataPath>CurrentGroup</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Текущая группа</v8:content></v8:item></Title>
<TitleLocation>Left</TitleLocation>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<Font ref="style:NormalTextFont" bold="true" italic="false" underline="false" strikeout="false" kind="StyleItem"/>
<ContextMenu name="CurrentGroupКонтекстноеМеню" id="16"/>
<ExtendedTooltip name="CurrentGroupРасширеннаяПодсказка" id="34"/>
</LabelField>
<UsualGroup name="Группа1" id="48">
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="Группа1РасширеннаяПодсказка" id="49"/>
<ChildItems>
<CheckBoxField name="OnlyCurrentGroup" id="45">
<DataPath>OnlyCurrentGroup</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Искать только в текущей группе</v8:content></v8:item></Title>
<TitleLocation>Right</TitleLocation>
<ContextMenu name="OnlyCurrentGroupКонтекстноеМеню" id="46"/>
<ExtendedTooltip name="OnlyCurrentGroupРасширеннаяПодсказка" id="47"/>
<Events><Event name="OnChange">OnlyCurrentGroupOnChange</Event></Events>
</CheckBoxField>
<CheckBoxField name="ExcludeChildrenGroups" id="50">
<DataPath>ExcludeChildrenGroups</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Исключить подчиненные группы</v8:content></v8:item></Title>
<TitleLocation>Right</TitleLocation>
<ContextMenu name="ExcludeChildrenGroupsКонтекстноеМеню" id="51"/>
<ExtendedTooltip name="ExcludeChildrenGroupsРасширеннаяПодсказка" id="52"/>
<Events><Event name="OnChange">ExcludeChildrenGroupsПриИзменении</Event></Events>
</CheckBoxField>
</ChildItems>
</UsualGroup>
</ChildItems>
</Page>
<Page name="HierNone" id="56">
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Hier none</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<ExtendedTooltip name="HierNoneРасширеннаяПодсказка" id="57"/>
<ChildItems>
<LabelDecoration name="Placeholder" id="53">
<ContextMenu name="PlaceholderКонтекстноеМеню" id="54"/>
<ExtendedTooltip name="PlaceholderРасширеннаяПодсказка" id="55"/>
</LabelDecoration>
</ChildItems>
</Page>
</ChildItems>
</Pages>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="Pattern" id="1"><Type/></Attribute>
<Attribute name="FieldIndex" id="3"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="AvailableFields" id="2"><Type><v8:Type>v8:ValueTable</v8:Type></Type>
<Columns>
<Column name="Name" id="1"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Title" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="TDP" id="3"><Type><v8:Type>v8:TypeDescription</v8:Type></Type></Column>
<Column name="ChoiceList" id="4"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Column>
<Column name="Format" id="5"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="EditFormat" id="6"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="IsPassword" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="UseChoiceList" id="8"><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="DisableCompareType" id="9"><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
</Columns>
</Attribute>
<Attribute name="CurrentGroup" id="14"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="SearchHistory" id="19"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Attribute>
<Attribute name="CompareType" id="20"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="OnlyCurrentGroup" id="4"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="ExcludeChildrenGroups" id="6"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="RefTypes" id="11"><Type><v8:Type>v8:TypeDescription</v8:Type></Type></Attribute>
<Attribute name="HaveHierarchy" id="5"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="Find" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>&amp;Найти</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Найти</v8:content></v8:item></ToolTip><Action>FindPattern</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Cancel" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Закрыть</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></ToolTip><Action>Cancel</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: FIND_KEY,
    uuid: "19c4060c-4cf2-4eb3-8869-03bff459196a",
    name: "UniversalListFindExtForm",
    form_xml: PLATFORM_FORM_XML,
    last_id: 69,
    collections_first: true,
    row_actions: false,
};

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Var CurrentPatternType;\r\n\
&AtClient\r\n\
Var KeepCompareType;\r\n\
\r\n\
&AtClient\r\n\
Procedure SyncCompareType()\r\n\
\tCanCompare = False;\r\n\
\tIf FieldIndex >= 0 And FieldIndex < AvailableFields.Count() Then\r\n\
\t\tNextCompare = 2;\r\n\
\t\tIf Not AvailableFields[FieldIndex].DisableCompareType Then\r\n\
\t\t\tIf CurrentPatternType = Type(\"String\") Then\r\n\
\t\t\t\tNextCompare = 1;\r\n\
\t\t\t\tCanCompare = True;\r\n\
\t\t\tElsIf RefTypes <> Undefined And RefTypes.ContainsType(CurrentPatternType) Then\r\n\
\t\t\t\tCanCompare = True;\r\n\
\t\t\tEndIf;\r\n\
\t\tEndIf;\r\n\
\t\tIf Not (KeepCompareType And CanCompare) Then\r\n\
\t\t\tCompareType = NextCompare;\r\n\
\t\tEndIf;\r\n\
\tEndIf;\r\n\
\tItems.CompareType.Enabled = CanCompare;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ApplyPatternTypes(PatternTypes)\r\n\
\tItems.Pattern.AvailableTypes = PatternTypes;\r\n\
\tItems.Pattern.TypeRestriction = PatternTypes;\r\n\
\tItems.Pattern.ClearButton = ?(PatternTypes <> Undefined And PatternTypes.Types().Count() > 1, True, Undefined);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SyncPatternType()\r\n\
\tSyncCompareType();\r\n\
\tIf Not Items.Pattern.ListChoiceMode Then\r\n\
\t\tItems.Pattern.ChoiceList.Clear();\r\n\
\t\tFor Each Entry In SearchHistory Do\r\n\
\t\t\tIf TypeOf(Entry.Value) = CurrentPatternType Then\r\n\
\t\t\t\tItems.Pattern.ChoiceList.Add(Entry.Value);\r\n\
\t\t\tEndIf;\r\n\
\t\tEndDo;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure NotifyPatternChanged()\r\n\
\tPrevType = CurrentPatternType;\r\n\
\tCurrentPatternType = TypeOf(Pattern);\r\n\
\tIf PrevType <> CurrentPatternType Then\r\n\
\t\tSyncPatternType();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CoercePattern()\r\n\
\tPrevValue = Pattern;\r\n\
\tIf Items.Pattern.TypeRestriction <> Undefined Then\r\n\
\t\tPattern = Items.Pattern.TypeRestriction.AdjustValue(PrevValue);\r\n\
\tEndIf;\r\n\
\tIf PrevValue = Undefined And TypeOf(Pattern) = Type(\"String\") Then\r\n\
\t\tPattern = \"\";\r\n\
\tEndIf;\r\n\
\tIf PrevValue <> Pattern Then\r\n\
\t\tNotifyPatternChanged();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure RebuildPattern()\r\n\
\tIf FieldIndex < 0 Or FieldIndex >= AvailableFields.Count() Then\r\n\
\t\tItems.Pattern.Enabled = False;\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tItems.Pattern.Enabled = True;\r\n\
\tField = AvailableFields[FieldIndex];\r\n\
\tApplyPatternTypes(Field.TDP);\r\n\
\tItems.Pattern.Format = Field.Format;\r\n\
\tItems.Pattern.EditFormat = Field.EditFormat;\r\n\
\tItems.Pattern.PasswordMode = Field.IsPassword;\r\n\
\tItems.Pattern.ListChoiceMode = Field.UseChoiceList;\r\n\
\tIf Field.UseChoiceList Then\r\n\
\t\tItems.Pattern.ChoiceList.LoadValues(Field.ChoiceList.UnloadValues());\r\n\
\tElse\r\n\
\t\tItems.Pattern.ChoiceList.Clear();\r\n\
\tEndIf;\r\n\
\tCoercePattern();\r\n\
\tSyncPatternType();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SyncGroupFlags()\r\n\
\tItems.ExcludeChildrenGroups.Enabled = OnlyCurrentGroup;\r\n\
\tIf Not OnlyCurrentGroup Then\r\n\
\t\tExcludeChildrenGroups = False;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tCurrentItem = Items.Pattern;\r\n\
\tCurrentPatternType = TypeOf(Pattern);\r\n\
\tKeepCompareType = False;\r\n\
\tChoices = Items.FieldSelector.ChoiceList;\r\n\
\tChoices.Clear();\r\n\
\tFor Index = 0 To AvailableFields.Count() - 1 Do\r\n\
\t\tChoices.Add(Index, AvailableFields[Index].Title);\r\n\
\tEndDo;\r\n\
\tInitialPattern = Pattern;\r\n\
\tInitialCompare = CompareType;\r\n\
\tRebuildPattern();\r\n\
\tItems.HierarchyOptions.CurrentPage = ?(HaveHierarchy, Items.HierNormal, Items.HierNone);\r\n\
\tIf HaveHierarchy And CurrentGroup = \"\" Then\r\n\
\t\tCurrentGroup = NStr(\"ru = 'Корневая группа'\");\r\n\
\tEndIf;\r\n\
\tSyncGroupFlags();\r\n\
\tIf InitialPattern <> Undefined Then\r\n\
\t\tIf InitialCompare <> CompareType And Items.CompareType.Enabled Then\r\n\
\t\t\tCompareType = InitialCompare;\r\n\
\t\t\tCompareTypeOnChange(Items.CompareType);\r\n\
\t\tEndIf;\r\n\
\t\tPattern = InitialPattern;\r\n\
\t\tCoercePattern();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FieldSelectorOnChange(Item)\r\n\
\tRebuildPattern();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure PatternOnChange(Item)\r\n\
\tNotifyPatternChanged();\r\n\
\tModified = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure PatternClearing(Item, StandardProcessing)\r\n\
\tRebuildPattern();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CompareTypeOnChange(Item)\r\n\
\tKeepCompareType = True;\r\n\
\tIf CompareType = 2 Then\r\n\
\t\tRebuildPattern();\r\n\
\tElse\r\n\
\t\tApplyPatternTypes(New TypeDescription(\"String\"));\r\n\
\t\tCoercePattern();\r\n\
\tEndIf;\r\n\
\tKeepCompareType = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnlyCurrentGroupOnChange(Item)\r\n\
\tSyncGroupFlags();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ExcludeChildrenGroupsПриИзменении(Item)\r\n\
\tSyncGroupFlags();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FindPattern(Command)\r\n\
\tIf CurrentPatternType = Type(\"String\") And IsBlankString(Pattern) Then\r\n\
\t\tShowMessageBox(, NStr(\"ru = 'Пожалуйста, укажите значение для поиска!'\"));\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tClose(1);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure Cancel(Command)\r\n\
\tClose(0);\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}\r\n";

#[derive(Clone, Copy)]
enum AttrType {
    Any,
    Number,
    String,
    Boolean,
    ValueList,
    TypeDescription,
    Table,
}

struct Attr {
    id: u32,
    ty: AttrType,
}

const ATTRS: &[Attr] = &[
    Attr {
        id: 1,
        ty: AttrType::Any,
    },
    Attr {
        id: 3,
        ty: AttrType::Number,
    },
    Attr {
        id: 2,
        ty: AttrType::Table,
    },
    Attr {
        id: 14,
        ty: AttrType::String,
    },
    Attr {
        id: 19,
        ty: AttrType::ValueList,
    },
    Attr {
        id: 20,
        ty: AttrType::Number,
    },
    Attr {
        id: 4,
        ty: AttrType::Boolean,
    },
    Attr {
        id: 6,
        ty: AttrType::Boolean,
    },
    Attr {
        id: 11,
        ty: AttrType::TypeDescription,
    },
    Attr {
        id: 5,
        ty: AttrType::Boolean,
    },
];

const FORM_COMMANDS: &[(&str, &str, &str)] =
    &[("1", "Find", "FindPattern"), ("3", "Cancel", "Cancel")];

pub(crate) fn is_find_key(key: &str) -> bool {
    key == FIND_KEY || key.eq_ignore_ascii_case(FIND_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(MOD_CTX) {
        Some(CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else {
        None
    }
}

fn descr() -> Descr {
    let field = |id: u32, name: &str, ty: &str| Field {
        id: id.to_string(),
        name: Some(name.into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Value(FieldType {
            ids: vec![ty.into()],
            ..FieldType::default()
        }),
    };
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![
                field(3, "FieldIndex", NUMBER),
                field(14, "CurrentGroup", STRING),
                field(20, "CompareType", NUMBER),
                field(4, "OnlyCurrentGroup", BOOLEAN),
                field(6, "ExcludeChildrenGroups", BOOLEAN),
                field(5, "HaveHierarchy", BOOLEAN),
            ],
        }],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

fn initial_value(ty: AttrType, out: &mut String) {
    match ty {
        AttrType::Any => out.push_str("<uo:v xsi:nil=\"true\"/>"),
        AttrType::Number => out.push_str("<uo:v>0</uo:v>"),
        AttrType::String | AttrType::TypeDescription => out.push_str("<uo:v/>"),
        AttrType::Boolean => out.push_str("<uo:v>false</uo:v>"),
        AttrType::ValueList => out.push_str(
            "<uo:v><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">-1</v8:lastId></uo:v>",
        ),
        AttrType::Table => out.push_str(
            "<uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/>",
        ),
    }
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{FIND_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "UniversalListFindExtForm", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{FIND_KEY}: {e}")))?;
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
    leaf(&mut out, "id", &[], FIND_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], FORM.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/UniversalListFindExt.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreateAtServer\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    for a in ATTRS {
        out.push_str(&format!("<property id=\"{}\"/>", a.id));
    }
    for (n, name, handler) in FORM_COMMANDS {
        out.push_str(&format!(
            "<command id=\"{n}:{COMMANDS}\" name=\"{name}\" currentRowUse=\"DontUse\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"{handler}\" callType=\"Before\"/></lf:handlers></command>"
        ));
    }
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props>");
    for a in ATTRS {
        initial_value(a.ty, &mut out);
    }
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m ce=\"3\" fsff=\"true\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>UniversalListFindExtForm/Такси/НастройкиОкнаТонкогоКлиента</wokey>");
    out.push_str("<ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(3),
        fid,
        form_id: FIND_FORM_ID.into(),
        form,
        descr: descr().into(),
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
        methods: (vec!["OnCreateAtServer".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}
