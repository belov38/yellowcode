use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, leaf};

pub(crate) const PERIOD_KEY: &str = "sysForm:PeriodList";
pub(crate) const PERIOD_FORM_ID: &str = "urn:form:sys:b6223e39-9182-4fb5-900c-5d1c0ca51d77";

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выберите период</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
</Events>
<ChildItems>
<UsualGroup name="GroupDates" id="5">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group dates</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group dates</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GroupDatesExtendedTooltip" id="6"/>
<ChildItems>
<InputField name="DateBegin" id="7">
<DataPath>PeriodValue.StartDate</DataPath>
<TitleLocation>None</TitleLocation>
<ClearButton>true</ClearButton>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="DateBeginContextMenu" id="8"/>
<ExtendedTooltip name="DateBeginExtendedTooltip" id="9"/>
<Events><Event name="OnChange">DateOnChange</Event></Events>
</InputField>
<LabelDecoration name="DatesSeparator" id="210">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>–</v8:content></v8:item></Title>
<HorizontalAlign>Center</HorizontalAlign>
<ContextMenu name="DatesSeparatorContextMenu" id="211"/>
<ExtendedTooltip name="DatesSeparatorExtendedTooltip" id="212"/>
</LabelDecoration>
<InputField name="DateEnd" id="10">
<DataPath>PeriodValue.EndDate</DataPath>
<TitleLocation>None</TitleLocation>
<ClearButton>true</ClearButton>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="DateEndContextMenu" id="11"/>
<ExtendedTooltip name="DateEndExtendedTooltip" id="12"/>
<Events><Event name="OnChange">DateOnChange</Event></Events>
</InputField>
<Button name="ClearPeriod" id="13">
<Type>Hyperlink</Type>
<CommandName>Form.Command.ClearPeriod</CommandName>
<ToolTipRepresentation>None</ToolTipRepresentation>
<ExtendedTooltip name="ClearPeriodExtendedTooltip" id="14"/>
</Button>
</ChildItems>
</UsualGroup>
<Pages name="GroupPeriodPages" id="18">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group period pages</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group period pages</v8:content></v8:item></ToolTip>
<PagesRepresentation>None</PagesRepresentation>
<ExtendedTooltip name="GroupPeriodPagesExtendedTooltip" id="19"/>
<ChildItems>
<Page name="GroupArbitaryPeriod" id="20">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group arbitary period</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group arbitary period</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<ScrollOnCompress>false</ScrollOnCompress>
<ExtendedTooltip name="GroupArbitaryPeriodExtendedTooltip" id="21"/>
<ChildItems>
<UsualGroup name="Group1" id="176">
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="177"/>
<ChildItems>
<PeriodField name="PeriodValue" id="63">
<DataPath>PeriodValue</DataPath>
<TitleLocation>None</TitleLocation>
<ContextMenu name="PeriodValueКонтекстноеМеню" id="64"/>
<ExtendedTooltip name="PeriodValueРасширеннаяПодсказка" id="65"/>
<Events><Event name="Selection">PeriodValueSelection</Event></Events>
</PeriodField>
</ChildItems>
</UsualGroup>
</ChildItems>
</Page>
<Page name="GroupStandardPeriod" id="22">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group standard period</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group standard period</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<ScrollOnCompress>false</ScrollOnCompress>
<ExtendedTooltip name="GroupStandardPeriodExtendedTooltip" id="23"/>
<ChildItems>
<Table name="PeriodVariantTable" id="43">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<Width>35</Width>
<Height>7</Height>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<SearchOnInput>DontUse</SearchOnInput>
<FileDragMode>AsFile</FileDragMode>
<DataPath>PeriodVariantTable</DataPath>
<RowPictureDataPath>PeriodVariantTable.Picture</RowPictureDataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="PeriodVariantTableContextMenu" id="44"/>
<AutoCommandBar name="PeriodVariantTableCommandBar" id="45"/>
<ExtendedTooltip name="PeriodVariantTableExtendedTooltip" id="46"/>
<SearchStringAddition name="PeriodVariantTableСтрокаПоиска" id="201">
<AdditionSource><Item>PeriodVariantTable</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableСтрокаПоискаКонтекстноеМеню" id="202"/>
<ExtendedTooltip name="PeriodVariantTableСтрокаПоискаРасширеннаяПодсказка" id="203"/>
</SearchStringAddition>
<ViewStatusAddition name="PeriodVariantTableСостояниеПросмотра" id="204">
<AdditionSource><Item>PeriodVariantTable</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableСостояниеПросмотраКонтекстноеМеню" id="205"/>
<ExtendedTooltip name="PeriodVariantTableСостояниеПросмотраРасширеннаяПодсказка" id="206"/>
</ViewStatusAddition>
<SearchControlAddition name="PeriodVariantTableУправлениеПоиском" id="207">
<AdditionSource><Item>PeriodVariantTable</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableУправлениеПоискомКонтекстноеМеню" id="208"/>
<ExtendedTooltip name="PeriodVariantTableУправлениеПоискомРасширеннаяПодсказка" id="209"/>
</SearchControlAddition>
<Events>
<Event name="Selection">PeriodVariantSelection</Event>
<Event name="OnActivateRow">PeriodVariantOnActivateRow</Event>
</Events>
<ChildItems>
<InputField name="PeriodVariantTableValue" id="121">
<DataPath>PeriodVariantTable.Value</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="PeriodVariantTableValueContextMenu" id="122"/>
<ExtendedTooltip name="PeriodVariantTableValueExtendedTooltip" id="123"/>
</InputField>
</ChildItems>
</Table>
<UsualGroup name="Group2" id="180">
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group2ExtendedTooltip" id="181"/>
<ChildItems>
<Button name="DayVariant" id="182"><Type>UsualButton</Type><CommandName>Form.Command.DayVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>День</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="DayVariantExtendedTooltip" id="183"/></Button>
<Button name="WeekVaraint" id="184"><Type>UsualButton</Type><CommandName>Form.Command.WeekVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Неделя</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="WeekVaraintExtendedTooltip" id="185"/></Button>
<Button name="DecadeVariant" id="186"><Type>UsualButton</Type><CommandName>Form.Command.DecadeVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Декада</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="DecadeVariantExtendedTooltip" id="187"/></Button>
<Button name="MonthPeriod" id="188"><Type>UsualButton</Type><CommandName>Form.Command.MonthPeriod</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Месяц</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="MonthPeriodExtendedTooltip" id="189"/></Button>
<Button name="QuarterVariant" id="190"><Type>UsualButton</Type><CommandName>Form.Command.QuarterVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Квартал</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="QuarterVariantExtendedTooltip" id="191"/></Button>
<Button name="HalfYearVaraint" id="192"><Type>UsualButton</Type><CommandName>Form.Command.HalfYearVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Полугодие</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="HalfYearVaraintExtendedTooltip" id="193"/></Button>
<Button name="YearVariant" id="194"><Type>UsualButton</Type><CommandName>Form.Command.YearVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Год</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="YearVariantExtendedTooltip" id="195"/></Button>
<Button name="OtherVariant" id="196"><Type>UsualButton</Type><CommandName>Form.Command.OtherVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Прочее</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="OtherVariantExtendedTooltip" id="197"/></Button>
</ChildItems>
</UsualGroup>
</ChildItems>
</Page>
</ChildItems>
</Pages>
<CheckBoxField name="UseThisSetAtFormOpen" id="167">
<DataPath>UseThisSetAtFormOpen</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Запомнить выбранный период</v8:content></v8:item></Title>
<TitleLocation>Right</TitleLocation>
<ContextMenu name="UseThisSetAtFormOpenContextMenu" id="168"/>
<ExtendedTooltip name="UseThisSetAtFormOpenExtendedTooltip" id="169"/>
</CheckBoxField>
<UsualGroup name="GroupBottom" id="146">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group bottom</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group bottom</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GroupBottomExtendedTooltip" id="147"/>
<ChildItems>
<LabelField name="SwitchText" id="198">
<DataPath>SwitchText</DataPath>
<TitleLocation>None</TitleLocation>
<HorizontalStretch>true</HorizontalStretch>
<AutoMaxWidth>false</AutoMaxWidth>
<Hiperlink>true</Hiperlink>
<ContextMenu name="SwitchTextContextMenu" id="199"/>
<ExtendedTooltip name="SwitchTextExtendedTooltip" id="200"/>
<Events><Event name="Click">SwitchTextClick</Event></Events>
</LabelField>
<CommandBar name="GroupFormCommandPanel" id="144">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group form command panel</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group form command panel</v8:content></v8:item></ToolTip>
<HorizontalLocation>Right</HorizontalLocation>
<HorizontalStretch>false</HorizontalStretch>
<ExtendedTooltip name="GroupFormCommandPanelExtendedTooltip" id="145"/>
<ChildItems>
<Button name="Select" id="142"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><CommandName>Form.Command.Select</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="SelectExtendedTooltip" id="143"/></Button>
<Button name="FormCancel" id="3"><Type>CommandBarButton</Type><CommandName>Form.StandardCommand.Cancel</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="FormCancelExtendedTooltip" id="4"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="PeriodVariantTable" id="4"><Type><v8:Type>v8:ValueListType</v8:Type></Type><Settings xsi:type="v8:TypeDescription"><v8:Type>v8:StandardPeriodVariant</v8:Type></Settings></Attribute>
<Attribute name="PeriodValue" id="6"><Type><v8:Type>v8:StandardPeriod</v8:Type></Type></Attribute>
<Attribute name="UseThisSetAtFormOpen" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="SwitchText" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
</Attributes>
<Commands>
<Command name="ClearPeriod" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Очистить период</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Очистить период</v8:content></v8:item></ToolTip><Action>ClearPeriod</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Select" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Select</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Select</v8:content></v8:item></ToolTip><Action>Select</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="DayVariant" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Day variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Day variant</v8:content></v8:item></ToolTip><Action>DayVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="WeekVariant" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Week variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Week variant</v8:content></v8:item></ToolTip><Action>WeekVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="DecadeVariant" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Decade variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Decade variant</v8:content></v8:item></ToolTip><Action>DecadeVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="MonthPeriod" id="8"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Month period</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Month period</v8:content></v8:item></ToolTip><Action>MonthPeriod</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="QuarterVariant" id="9"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Quarter variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Quarter variant</v8:content></v8:item></ToolTip><Action>QuarterVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="HalfYearVariant" id="10"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Half year variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Half year variant</v8:content></v8:item></ToolTip><Action>HalfYearVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="YearVariant" id="11"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Year variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Year variant</v8:content></v8:item></ToolTip><Action>YearVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="OtherVariant" id="12"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Other variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Other variant</v8:content></v8:item></ToolTip><Action>OtherVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: PERIOD_KEY,
    uuid: "b6223e39-9182-4fb5-900c-5d1c0ca51d77",
    name: "PeriodList",
    form_xml: PLATFORM_FORM_XML,
    last_id: 228,
    collections_first: true,
    row_actions: false,
};

pub(crate) const DIALOG_KEY: &str = "sysForm:Period";
pub(crate) const DIALOG_FORM_ID: &str = "urn:form:sys:0732d07a-0179-43a5-969b-c5c918f63fbe";

const DIALOG_PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выберите период</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="SelectV85" id="221"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><CommandName>Form.Command.Select</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="SelectV85ExtendedTooltip" id="222"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<UsualGroup name="GroupDates" id="5">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group dates</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group dates</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GroupDatesExtendedTooltip" id="6"/>
<ChildItems>
<InputField name="DateBegin" id="7">
<DataPath>PeriodValue.StartDate</DataPath>
<TitleLocation>None</TitleLocation>
<HorizontalStretch>false</HorizontalStretch>
<ClearButton>true</ClearButton>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="DateBeginContextMenu" id="8"/>
<ExtendedTooltip name="DateBeginExtendedTooltip" id="9"/>
<Events><Event name="OnChange">DateOnChange</Event></Events>
</InputField>
<LabelDecoration name="DatesSeparator" id="210">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>–</v8:content></v8:item></Title>
<HorizontalAlign>Center</HorizontalAlign>
<ContextMenu name="DatesSeparatorContextMenu" id="211"/>
<ExtendedTooltip name="DatesSeparatorExtendedTooltip" id="212"/>
</LabelDecoration>
<InputField name="DateEnd" id="10">
<DataPath>PeriodValue.EndDate</DataPath>
<TitleLocation>None</TitleLocation>
<HorizontalStretch>false</HorizontalStretch>
<ClearButton>true</ClearButton>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="DateEndContextMenu" id="11"/>
<ExtendedTooltip name="DateEndExtendedTooltip" id="12"/>
<Events><Event name="OnChange">DateOnChange</Event></Events>
</InputField>
<Button name="ClearPeriod" id="13">
<Type>Hyperlink</Type>
<CommandName>Form.Command.ClearPeriod</CommandName>
<ToolTipRepresentation>None</ToolTipRepresentation>
<ExtendedTooltip name="ClearPeriodExtendedTooltip" id="14"/>
</Button>
</ChildItems>
</UsualGroup>
<UsualGroup name="GroupMain" id="223">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group main</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group main</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<Behavior>Auto</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GroupMainExtendedTooltip" id="224"/>
<ChildItems>
<Pages name="GroupPeriodPages" id="18">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group period pages</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group period pages</v8:content></v8:item></ToolTip>
<PagesRepresentation>None</PagesRepresentation>
<ExtendedTooltip name="GroupPeriodPagesExtendedTooltip" id="19"/>
<ChildItems>
<Page name="GroupArbitaryPeriod" id="20">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group arbitary period</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group arbitary period</v8:content></v8:item></ToolTip>
<Group>Vertical</Group>
<ScrollOnCompress>false</ScrollOnCompress>
<ExtendedTooltip name="GroupArbitaryPeriodExtendedTooltip" id="21"/>
<ChildItems>
<UsualGroup name="Group1" id="176">
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="177"/>
<ChildItems>
<PeriodField name="PeriodValue" id="63">
<DataPath>PeriodValue</DataPath>
<TitleLocation>None</TitleLocation>
<ContextMenu name="PeriodValueКонтекстноеМеню" id="64"/>
<ExtendedTooltip name="PeriodValueРасширеннаяПодсказка" id="65"/>
<Events><Event name="Selection">PeriodValueSelection</Event></Events>
</PeriodField>
</ChildItems>
</UsualGroup>
</ChildItems>
</Page>
<Page name="GroupStandardPeriod" id="22">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group standard period</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group standard period</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<ScrollOnCompress>false</ScrollOnCompress>
<ExtendedTooltip name="GroupStandardPeriodExtendedTooltip" id="23"/>
<ChildItems>
<Table name="PeriodVariantTable" id="43">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<Width>35</Width>
<Height>7</Height>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<SearchOnInput>DontUse</SearchOnInput>
<FileDragMode>AsFile</FileDragMode>
<DataPath>PeriodVariantTable</DataPath>
<RowPictureDataPath>PeriodVariantTable.Picture</RowPictureDataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="PeriodVariantTableContextMenu" id="44"/>
<AutoCommandBar name="PeriodVariantTableCommandBar" id="45"/>
<ExtendedTooltip name="PeriodVariantTableExtendedTooltip" id="46"/>
<SearchStringAddition name="PeriodVariantTableСтрокаПоиска" id="201">
<AdditionSource><Item>PeriodVariantTable</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableСтрокаПоискаКонтекстноеМеню" id="202"/>
<ExtendedTooltip name="PeriodVariantTableСтрокаПоискаРасширеннаяПодсказка" id="203"/>
</SearchStringAddition>
<ViewStatusAddition name="PeriodVariantTableСостояниеПросмотра" id="204">
<AdditionSource><Item>PeriodVariantTable</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableСостояниеПросмотраКонтекстноеМеню" id="205"/>
<ExtendedTooltip name="PeriodVariantTableСостояниеПросмотраРасширеннаяПодсказка" id="206"/>
</ViewStatusAddition>
<SearchControlAddition name="PeriodVariantTableУправлениеПоиском" id="207">
<AdditionSource><Item>PeriodVariantTable</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableУправлениеПоискомКонтекстноеМеню" id="208"/>
<ExtendedTooltip name="PeriodVariantTableУправлениеПоискомРасширеннаяПодсказка" id="209"/>
</SearchControlAddition>
<Events>
<Event name="Selection">PeriodVariantSelection</Event>
<Event name="OnActivateRow">PeriodVariantOnActivateRow</Event>
</Events>
<ChildItems>
<InputField name="PeriodVariantTableValue" id="121">
<DataPath>PeriodVariantTable.Value</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="PeriodVariantTableValueContextMenu" id="122"/>
<ExtendedTooltip name="PeriodVariantTableValueExtendedTooltip" id="123"/>
</InputField>
</ChildItems>
</Table>
<UsualGroup name="Group2" id="180">
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group2ExtendedTooltip" id="181"/>
<ChildItems>
<Button name="DayVariant" id="182"><Type>UsualButton</Type><CommandName>Form.Command.DayVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>День</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="DayVariantExtendedTooltip" id="183"/></Button>
<Button name="WeekVaraint" id="184"><Type>UsualButton</Type><CommandName>Form.Command.WeekVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Неделя</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="WeekVaraintExtendedTooltip" id="185"/></Button>
<Button name="DecadeVariant" id="186"><Type>UsualButton</Type><CommandName>Form.Command.DecadeVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Декада</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="DecadeVariantExtendedTooltip" id="187"/></Button>
<Button name="MonthPeriod" id="188"><Type>UsualButton</Type><CommandName>Form.Command.MonthPeriod</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Месяц</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="MonthPeriodExtendedTooltip" id="189"/></Button>
<Button name="QuarterVariant" id="190"><Type>UsualButton</Type><CommandName>Form.Command.QuarterVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Квартал</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="QuarterVariantExtendedTooltip" id="191"/></Button>
<Button name="HalfYearVaraint" id="192"><Type>UsualButton</Type><CommandName>Form.Command.HalfYearVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Полугодие</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="HalfYearVaraintExtendedTooltip" id="193"/></Button>
<Button name="YearVariant" id="194"><Type>UsualButton</Type><CommandName>Form.Command.YearVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Год</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="YearVariantExtendedTooltip" id="195"/></Button>
<Button name="OtherVariant" id="196"><Type>UsualButton</Type><CommandName>Form.Command.OtherVariant</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Прочее</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="OtherVariantExtendedTooltip" id="197"/></Button>
</ChildItems>
</UsualGroup>
</ChildItems>
</Page>
</ChildItems>
</Pages>
<UsualGroup name="GroupBottom" id="146">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group bottom</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group bottom</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="GroupBottomExtendedTooltip" id="147"/>
<ChildItems>
<LabelField name="SwitchText" id="198">
<DataPath>SwitchText</DataPath>
<TitleLocation>None</TitleLocation>
<HorizontalStretch>true</HorizontalStretch>
<AutoMaxWidth>false</AutoMaxWidth>
<Hiperlink>true</Hiperlink>
<ContextMenu name="SwitchTextContextMenu" id="199"/>
<ExtendedTooltip name="SwitchTextExtendedTooltip" id="200"/>
<Events><Event name="Click">SwitchTextClick</Event></Events>
</LabelField>
<CommandBar name="GroupFormCommandPanel" id="144">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group form command panel</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Group form command panel</v8:content></v8:item></ToolTip>
<HorizontalLocation>Right</HorizontalLocation>
<HorizontalStretch>false</HorizontalStretch>
<ExtendedTooltip name="GroupFormCommandPanelExtendedTooltip" id="145"/>
<ChildItems>
<Button name="Select" id="142"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><CommandName>Form.Command.Select</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбрать</v8:content></v8:item></Title><ToolTipRepresentation>None</ToolTipRepresentation><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="SelectExtendedTooltip" id="143"/></Button>
<Button name="FormCancel" id="3"><Type>CommandBarButton</Type><CommandName>Form.StandardCommand.Cancel</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><ExtendedTooltip name="FormCancelExtendedTooltip" id="4"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<PeriodField name="PeriodValueV85" id="225">
<DataPath>PeriodValue</DataPath>
<Visible>false</Visible>
<TitleLocation>None</TitleLocation>
<ContextMenu name="PeriodValueV85ContextMenu" id="226"/>
<ExtendedTooltip name="PeriodValueV85ExtendedTooltip" id="227"/>
<Events><Event name="Selection">PeriodValueSelection</Event></Events>
</PeriodField>
<RadioButtonField name="StandardPeriodVariantV85" id="250">
<DataPath>StandardPeriodVariantSelected</DataPath>
<Visible>false</Visible>
<TitleLocation>None</TitleLocation>
<RadioButtonType>Tumbler</RadioButtonType>
<ChoiceList>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>День</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">1</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Неделя</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">2</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Декада</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">3</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Месяц</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">4</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Квартал</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">5</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Полугодие</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">6</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Год</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">7</Value></xr:Value></xr:Item>
<xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation><v8:item><v8:lang>ru</v8:lang><v8:content>Прочее</v8:content></v8:item></Presentation><Value xsi:type="xs:decimal">8</Value></xr:Value></xr:Item>
</ChoiceList>
<ContextMenu name="StandardPeriodVariantV85ContextMenu" id="251"/>
<ExtendedTooltip name="StandardPeriodVariantV85ExtendedTooltip" id="252"/>
<Events><Event name="OnChange">StandardPeriodVariantV85OnChange</Event></Events>
</RadioButtonField>
<Table name="PeriodVariantTableV85" id="229">
<Representation>List</Representation>
<Visible>false</Visible>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<Height>7</Height>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<VerticalScrollBar>DontUse</VerticalScrollBar>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<SearchOnInput>DontUse</SearchOnInput>
<VerticalStretch>false</VerticalStretch>
<FileDragMode>AsFile</FileDragMode>
<DataPath>PeriodVariantTable</DataPath>
<RowPictureDataPath>PeriodVariantTable.Picture</RowPictureDataPath>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="PeriodVariantTableV85ContextMenu" id="230"/>
<AutoCommandBar name="PeriodVariantTableV85CommandBar" id="231"/>
<ExtendedTooltip name="PeriodVariantTableV85ExtendedTooltip" id="232"/>
<SearchStringAddition name="PeriodVariantTableV85SearchString" id="233">
<AdditionSource><Item>PeriodVariantTableV85</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableV85SearchStringContextMenu" id="234"/>
<ExtendedTooltip name="PeriodVariantTableV85SearchStringExtendedTooltip" id="235"/>
</SearchStringAddition>
<ViewStatusAddition name="PeriodVariantTableV85ViewStatus" id="236">
<AdditionSource><Item>PeriodVariantTableV85</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableV85ViewStatusContextMenu" id="237"/>
<ExtendedTooltip name="PeriodVariantTableV85ViewStatusExtendedTooltip" id="238"/>
</ViewStatusAddition>
<SearchControlAddition name="PeriodVariantTableV85SearchControl" id="239">
<AdditionSource><Item>PeriodVariantTableV85</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="PeriodVariantTableV85SearchControlContextMenu" id="240"/>
<ExtendedTooltip name="PeriodVariantTableV85SearchControlExtendedTooltip" id="241"/>
</SearchControlAddition>
<Events>
<Event name="Selection">PeriodVariantSelection</Event>
<Event name="OnActivateRow">PeriodVariantOnActivateRow</Event>
</Events>
<ChildItems>
<InputField name="PeriodVariantTableValue1" id="244">
<DataPath>PeriodVariantTable.Value</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="PeriodVariantTableValue1ContextMenu" id="245"/>
<ExtendedTooltip name="PeriodVariantTableValue1ExtendedTooltip" id="246"/>
</InputField>
</ChildItems>
</Table>
<Button name="SwitchVariantV85" id="248"><Type>UsualButton</Type><Visible>false</Visible><CommandName>Form.Command.SwitchVariant</CommandName><ToolTipRepresentation>None</ToolTipRepresentation><ButtonImportance>Supplementary</ButtonImportance><ExtendedTooltip name="SwitchVariantV85ExtendedTooltip" id="249"/></Button>
</ChildItems>
<Attributes>
<Attribute name="PeriodVariantTable" id="4"><Type><v8:Type>v8:ValueListType</v8:Type></Type><Settings xsi:type="v8:TypeDescription"><v8:Type>v8:StandardPeriodVariant</v8:Type></Settings></Attribute>
<Attribute name="PeriodValue" id="6"><Type><v8:Type>v8:StandardPeriod</v8:Type></Type></Attribute>
<Attribute name="SwitchText" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="StandardPeriodVariantSelected" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Standard period variant selected</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
</Attributes>
<Commands>
<Command name="ClearPeriod" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Очистить период</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Очистить период</v8:content></v8:item></ToolTip><Action>ClearPeriod</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Select" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Select</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Select</v8:content></v8:item></ToolTip><Action>Select</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="DayVariant" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Day variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Day variant</v8:content></v8:item></ToolTip><Action>DayVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="WeekVariant" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Week variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Week variant</v8:content></v8:item></ToolTip><Action>WeekVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="DecadeVariant" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Decade variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Decade variant</v8:content></v8:item></ToolTip><Action>DecadeVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="MonthPeriod" id="8"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Month period</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Month period</v8:content></v8:item></ToolTip><Action>MonthPeriod</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="QuarterVariant" id="9"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Quarter variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Quarter variant</v8:content></v8:item></ToolTip><Action>QuarterVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="HalfYearVariant" id="10"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Half year variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Half year variant</v8:content></v8:item></ToolTip><Action>HalfYearVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="YearVariant" id="11"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Year variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Year variant</v8:content></v8:item></ToolTip><Action>YearVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="OtherVariant" id="12"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Other variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Other variant</v8:content></v8:item></ToolTip><Action>OtherVariant</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="SwitchVariant" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Switch variant</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Switch variant</v8:content></v8:item></ToolTip><Action>SwitchVariant</Action></Command>
</Commands>
</Form>"#;

pub(crate) const DIALOG: super::pform::PlatformForm = super::pform::PlatformForm {
    key: DIALOG_KEY,
    uuid: "0732d07a-0179-43a5-969b-c5c918f63fbe",
    name: "Period",
    form_xml: DIALOG_PLATFORM_FORM_XML,
    last_id: 291,
    row_actions: true,
    collections_first: true,
};

const DIALOG_MOD_CTX: &str = "urn:module:sysform:0732d07a-0179-43a5-969b-c5c918f63fbe@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const DIALOG_MOD_WOC: &str = "urn:module:sysform:0732d07a-0179-43a5-969b-c5c918f63fbe@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const DIALOG_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<Attributes>
<Attribute name="SwitchText" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="StandardPeriodVariantSelected" id="1"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
</Attributes>
</Form>"#;

const DIALOG_CLIENT_EXTRA: &str = "\r\n\r\n&AtClient\r\n\
Procedure StandardPeriodVariantV85OnChange(Item)\r\n\
\tRaise \"Period.StandardPeriodVariantV85OnChange: the variants of the interface 8.5 (not observed)\";\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SwitchVariant(Command)\r\n\
\tRaise \"Period.SwitchVariant: the variants of the interface 8.5 (not observed)\";\r\n\
EndProcedure\r\n";

const MOD_CTX: &str = "urn:module:sysform:b6223e39-9182-4fb5-900c-5d1c0ca51d77@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:b6223e39-9182-4fb5-900c-5d1c0ca51d77@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<Attributes>
<Attribute name="UseThisSetAtFormOpen" id="2"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="SwitchText" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
</Attributes>
</Form>"#;

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Function Variants(Kind)\r\n\
\tResult = New Array;\r\n\
\tIf Kind = \"Day\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.Today);\r\n\
\t\tResult.Add(StandardPeriodVariant.Yesterday);\r\n\
\t\tResult.Add(StandardPeriodVariant.Tomorrow);\r\n\
\tElsIf Kind = \"Week\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.ThisWeek);\r\n\
\t\tResult.Add(StandardPeriodVariant.LastWeek);\r\n\
\t\tResult.Add(StandardPeriodVariant.NextWeek);\r\n\
\t\tResult.Add(StandardPeriodVariant.FromBeginningOfThisWeek);\r\n\
\t\tResult.Add(StandardPeriodVariant.TillEndOfThisWeek);\r\n\
\tElsIf Kind = \"TenDays\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.ThisTenDays);\r\n\
\t\tResult.Add(StandardPeriodVariant.LastTenDays);\r\n\
\t\tResult.Add(StandardPeriodVariant.NextTenDays);\r\n\
\t\tResult.Add(StandardPeriodVariant.FromBeginningOfThisTenDays);\r\n\
\t\tResult.Add(StandardPeriodVariant.TillEndOfThisTenDays);\r\n\
\tElsIf Kind = \"Month\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.ThisMonth);\r\n\
\t\tResult.Add(StandardPeriodVariant.LastMonth);\r\n\
\t\tResult.Add(StandardPeriodVariant.NextMonth);\r\n\
\t\tResult.Add(StandardPeriodVariant.FromBeginningOfThisMonth);\r\n\
\t\tResult.Add(StandardPeriodVariant.TillEndOfThisMonth);\r\n\
\tElsIf Kind = \"Quarter\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.ThisQuarter);\r\n\
\t\tResult.Add(StandardPeriodVariant.LastQuarter);\r\n\
\t\tResult.Add(StandardPeriodVariant.NextQuarter);\r\n\
\t\tResult.Add(StandardPeriodVariant.FromBeginningOfThisQuarter);\r\n\
\t\tResult.Add(StandardPeriodVariant.TillEndOfThisQuarter);\r\n\
\tElsIf Kind = \"HalfYear\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.ThisHalfYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.LastHalfYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.NextHalfYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.FromBeginningOfThisHalfYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.TillEndOfThisHalfYear);\r\n\
\tElsIf Kind = \"Year\" Then\r\n\
\t\tResult.Add(StandardPeriodVariant.ThisYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.LastYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.NextYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.FromBeginningOfThisYear);\r\n\
\t\tResult.Add(StandardPeriodVariant.TillEndOfThisYear);\r\n\
\tElse\r\n\
\t\tResult.Add(StandardPeriodVariant.Last7Days);\r\n\
\t\tResult.Add(StandardPeriodVariant.Next7Days);\r\n\
\tEndIf;\r\n\
\tReturn Result;\r\n\
EndFunction\r\n\
\r\n\
&AtClient\r\n\
Procedure ShowArbitrary()\r\n\
\tItems.GroupPeriodPages.CurrentPage = Items.GroupArbitaryPeriod;\r\n\
\tSwitchText = NStr(\"ru = 'Показать стандартные периоды'\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ShowVariants(Kind)\r\n\
\tPeriodVariantTable.Clear();\r\n\
\tCurrent = Undefined;\r\n\
\tFor Each Variant In Variants(Kind) Do\r\n\
\t\tItem = PeriodVariantTable.Add(Variant);\r\n\
\t\tIf Current = Undefined Or Variant = PeriodValue.Variant Then\r\n\
\t\t\tCurrent = Item.GetID();\r\n\
\t\tEndIf;\r\n\
\tEndDo;\r\n\
\tItems.GroupPeriodPages.CurrentPage = Items.GroupStandardPeriod;\r\n\
\tIf Current <> Undefined Then\r\n\
\t\tItems.PeriodVariantTable.CurrentRow = Current;\r\n\
\t\tPeriodValue.Variant = PeriodVariantTable.FindByID(Current).Value;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tIf PeriodValue.Variant = StandardPeriodVariant.Custom Then\r\n\
\t\tShowArbitrary();\r\n\
\tElse\r\n\
\t\tShowVariants(\"Other\");\r\n\
\t\tFound = PeriodVariantTable.FindByValue(PeriodValue.Variant);\r\n\
\t\tIf Found = Undefined Then\r\n\
\t\t\tPeriodVariantTable.Add(PeriodValue.Variant);\r\n\
\t\tEndIf;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ClearPeriod(Command)\r\n\
\tPeriodValue = New StandardPeriod;\r\n\
\tShowArbitrary();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SwitchTextClick(Item, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tIf Items.GroupPeriodPages.CurrentPage = Items.GroupArbitaryPeriod Then\r\n\
\t\tShowVariants(\"Month\");\r\n\
\t\tSwitchText = NStr(\"ru = 'Показать произвольный период'\");\r\n\
\tElse\r\n\
\t\tShowArbitrary();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure PeriodVariantOnActivateRow(Item)\r\n\
\tRow = Items.PeriodVariantTable.CurrentData;\r\n\
\tIf Row <> Undefined Then\r\n\
\t\tPeriodValue.Variant = Row.Value;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure Select(Command)\r\n\
\tIf Items.GroupPeriodPages.CurrentPage = Items.GroupStandardPeriod Then\r\n\
\t\tRow = Items.PeriodVariantTable.CurrentData;\r\n\
\t\tIf Row <> Undefined Then\r\n\
\t\t\tPeriodValue.Variant = Row.Value;\r\n\
\t\tEndIf;\r\n\
\tEndIf;\r\n\
\tClose(1);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure PeriodVariantSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tSelect(Undefined);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure DateOnChange(Item)\r\n\
\tPeriodValue.Variant = StandardPeriodVariant.Custom;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure PeriodValueSelection(Item, SelectedPeriod)\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure DayVariant(Command)\r\n\
\tShowVariants(\"Day\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure WeekVariant(Command)\r\n\
\tShowVariants(\"Week\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure DecadeVariant(Command)\r\n\
\tShowVariants(\"TenDays\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure MonthPeriod(Command)\r\n\
\tShowVariants(\"Month\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure QuarterVariant(Command)\r\n\
\tShowVariants(\"Quarter\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure HalfYearVariant(Command)\r\n\
\tShowVariants(\"HalfYear\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure YearVariant(Command)\r\n\
\tShowVariants(\"Year\");\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OtherVariant(Command)\r\n\
\tShowVariants(\"Other\");\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}\r\n";

const FORM_COMMANDS: &[(&str, &str)] = &[
    ("1", "ClearPeriod"),
    ("2", "Select"),
    ("5", "DayVariant"),
    ("6", "WeekVariant"),
    ("7", "DecadeVariant"),
    ("8", "MonthPeriod"),
    ("9", "QuarterVariant"),
    ("10", "HalfYearVariant"),
    ("11", "YearVariant"),
    ("12", "OtherVariant"),
];

pub(crate) fn is_period_key(key: &str) -> bool {
    key == PERIOD_KEY || key.eq_ignore_ascii_case(PERIOD_FORM_ID) || is_dialog_key(key)
}

fn is_dialog_key(key: &str) -> bool {
    key == DIALOG_KEY || key.eq_ignore_ascii_case(DIALOG_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(MOD_CTX) {
        Some(CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(MOD_WOC) || base.eq_ignore_ascii_case(DIALOG_MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(DIALOG_MOD_CTX) {
        Some(dialog_module().into_bytes())
    } else {
        None
    }
}

fn dialog_module() -> String {
    let base = CLIENT_MODULE_CTX.trim_end().replace(
        "\tSwitchText = NStr(\"ru = 'Показать стандартные периоды'\");\r\n",
        "\tSwitchText = NStr(\"ru = 'Показать стандартные периоды'\");\r\n\tItems.SwitchVariantV85.Title = SwitchText;\r\n",
    );
    let base = base.replace(
        "\t\tSwitchText = NStr(\"ru = 'Показать произвольный период'\");\r\n",
        "\t\tSwitchText = NStr(\"ru = 'Показать произвольный период'\");\r\n\t\tItems.SwitchVariantV85.Title = SwitchText;\r\n",
    );
    format!("{base}{DIALOG_CLIENT_EXTRA}")
}

fn descr(dialog: bool) -> Descr {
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
            fields: if dialog {
                vec![
                    field(3, "SwitchText", STRING),
                    field(1, "StandardPeriodVariantSelected", NUMBER),
                ]
            } else {
                vec![
                    field(2, "UseThisSetAtFormOpen", BOOLEAN),
                    field(3, "SwitchText", STRING),
                ]
            },
        }],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
    key: &str,
) -> Result<(String, Opened), QueryError> {
    let dialog = is_dialog_key(key);
    let (form_id, pform, server_xml) = if dialog {
        (DIALOG_FORM_ID, &DIALOG, DIALOG_FORM_XML)
    } else {
        (PERIOD_FORM_ID, &FORM, FORM_XML)
    };
    let fid = uuid_of(format!("fid:{form_id}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, pform.name, server_xml)
        .map_err(|e| QueryError::Unobserved(format!("{}: {e}", pform.key)))?;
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
    leaf(&mut out, "name", &[], pform.name);
    leaf(&mut out, "name", &[], pform.name);
    out.push_str("<objname/><objname/>");
    out.push_str(&format!(
        "<moduleIds><moduleName>mngbase/{}.lf</moduleName>",
        pform.name
    ));
    leaf(
        &mut out,
        "contextModuleId",
        &[],
        if dialog { DIALOG_MOD_CTX } else { MOD_CTX },
    );
    leaf(
        &mut out,
        "woContextModuleId",
        &[],
        if dialog { DIALOG_MOD_WOC } else { MOD_WOC },
    );
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    if dialog {
        out.push_str(
            "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreateAtServer\" params=\"2\"/></srvMtd></methods></moduleIds>",
        );
    } else {
        out.push_str("<methods/></moduleIds>");
    }
    let properties: &[u32] = if dialog { &[4, 6, 3, 1] } else { &[4, 6, 2, 3] };
    for id in properties {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    for (n, name) in FORM_COMMANDS {
        let purpose = if dialog && *name == "Select" {
            " actionPurpose=\"Finish\""
        } else {
            ""
        };
        out.push_str(&format!(
            "<command id=\"{n}:{COMMANDS}\" name=\"{name}\" currentRowUse=\"DontUse\"{purpose}>\
<lf:handlers><lf:handler handlerName=\"{name}\" callType=\"Before\"/></lf:handlers></command>"
        ));
    }
    if dialog {
        out.push_str(&format!(
            "<command id=\"3:{COMMANDS}\" name=\"SwitchVariant\"><lf:handlers>\
<lf:handler handlerName=\"SwitchVariant\" callType=\"Before\"/></lf:handlers></command>"
        ));
    }
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str(&format!(
        "<props><uo:v><v8:valueType><v8:Type>v8:StandardPeriodVariant</v8:Type></v8:valueType>\
<v8:lastId xsi:type=\"xs:decimal\">-1</v8:lastId></uo:v><uo:v><v8:variant xsi:type=\"v8:StandardPeriodVariant\">Custom\
</v8:variant><v8:startDate>0001-01-01T00:00:00</v8:startDate><v8:endDate>0001-01-01T00:00:00</v8:endDate></uo:v>\
{}</props>",
        if dialog { "<uo:v/><uo:v>0</uo:v>" } else { "<uo:v>false</uo:v><uo:v/>" }
    ));
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<cd><t id=\"43\"><ccn>valueList</ccn></t>");
    if dialog {
        out.push_str("<t id=\"229\"><ccn>valueList</ccn></t>");
    }
    out.push_str("</cd><dd><m ce=\"7\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>{}/Такси/НастройкиОкнаТонкогоКлиента</wokey>",
        pform.name
    ));
    out.push_str("<ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(7),
        fid,
        form_id: form_id.into(),
        form,
        descr: descr(dialog).into(),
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
        methods: (Vec::new(), Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}
