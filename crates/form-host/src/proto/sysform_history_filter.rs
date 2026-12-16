use appobj::Application;
use bsl_vm::{Arg, Execution, Value};
use md_model::{
    Child, ChildTag, Configuration, DateFractions, MdKind, MdObject, TypeDescription,
    Value as MdValue,
};

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{
    BOOLEAN, Collection, DATE, Descr, Field, FieldKind, FieldType, STRING, Structure,
    TYPE_DESCRIPTION,
};
use super::host::Tokens;
use super::pform::PlatformForm;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of, window_interface};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const FILTER_KEY: &str = "sysForm:DataHistoryVersionsFilterDialog";
pub(crate) const FILTER_UUID: &str = "d0da3fc7-c8a2-43f6-a556-8d9f21761579";
pub(crate) const FILTER_FORM_ID: &str = "urn:form:sys:d0da3fc7-c8a2-43f6-a556-8d9f21761579";
const FILTER_MOD_CTX: &str = "urn:module:sysform:d0da3fc7-c8a2-43f6-a556-8d9f21761579@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const FILTER_MOD_WOC: &str = "urn:module:sysform:d0da3fc7-c8a2-43f6-a556-8d9f21761579@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

pub(crate) const USERS_KEY: &str = "sysForm:DataHistoryUsersChooseDialog";
pub(crate) const USERS_UUID: &str = "9325d21d-9312-40ce-8c4b-62864b862656";
pub(crate) const USERS_FORM_ID: &str = "urn:form:sys:9325d21d-9312-40ce-8c4b-62864b862656";
const USERS_MOD_CTX: &str = "urn:module:sysform:9325d21d-9312-40ce-8c4b-62864b862656@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const USERS_MOD_WOC: &str = "urn:module:sysform:9325d21d-9312-40ce-8c4b-62864b862656@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const VALUE_LIST_UUID: &str = "4772b3b4-f4a3-49c0-a1a5-8cb5961511a3";
const CALL_NS: &str = "xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

const FILTER_PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отбор</v8:content></v8:item></Title>
<WindowOpeningMode>LockOwner</WindowOpeningMode>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="FormOKCommand" id="11"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><DisplayImportance>VeryHigh</DisplayImportance><CommandName>Form.Command.OKCommand</CommandName><ExtendedTooltip name="FormOKCommandExtendedTooltip" id="12"/></Button>
<Button name="FormCancelCommand" id="131"><Type>CommandBarButton</Type><CommandName>Form.StandardCommand.Cancel</CommandName><ExtendedTooltip name="FormCancelCommandРасширеннаяПодсказка" id="132"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<UsualGroup name="DateInterval" id="1">
<Group>Horizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="DateIntervalExtendedTooltip" id="2"/>
<ChildItems>
<InputField name="StartDate" id="3"><DataPath>StartDate</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Период, с</v8:content></v8:item></Title><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="StartDateContextMenu" id="4"/><ExtendedTooltip name="StartDateExtendedTooltip" id="5"/><Events><Event name="ChoiceProcessing">StartDateChoiceProcessing</Event></Events></InputField>
<InputField name="EndDate" id="6"><DataPath>EndDate</DataPath><Title><v8:item><v8:lang>ru</v8:lang><v8:content>по</v8:content></v8:item></Title><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="EndDateContextMenu" id="7"/><ExtendedTooltip name="EndDateExtendedTooltip" id="8"/><Events><Event name="ChoiceProcessing">EndDateChoiceProcessing</Event></Events></InputField>
<Button name="SelectPeriod" id="9"><Type>UsualButton</Type><CommandName>Form.Command.SelectPeriod</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>...</v8:content></v8:item></Title><ExtendedTooltip name="SelectPeriodExtendedTooltip" id="10"/></Button>
</ChildItems>
</UsualGroup>
<UsualGroup name="MainPropertiesGroup" id="13">
<Group>Horizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ExtendedTooltip name="MainPropertiesGroupExtendedTooltip" id="14"/>
<ChildItems>
<UsualGroup name="MainGroup" id="15">
<Group>Vertical</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="MainGroupExtendedTooltip" id="16"/>
<ChildItems>
<InputField name="Users" id="133"><DataPath>Users</DataPath><ChooseType>false</ChooseType><TextEdit>false</TextEdit><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="UsersContextMenu" id="134"/><ExtendedTooltip name="UsersExtendedTooltip" id="135"/><Events><Event name="StartChoice">UsersStartChoice</Event></Events></InputField>
<InputField name="Comment" id="23"><DataPath>Comment</DataPath><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="CommentContextMenu" id="24"/><ExtendedTooltip name="CommentExtendedTooltip" id="25"/></InputField>
<InputField name="Node" id="26"><DataPath>Node</DataPath><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="NodeContextMenu" id="27"/><ExtendedTooltip name="NodeExtendedTooltip" id="28"/></InputField>
</ChildItems>
</UsualGroup>
<UsualGroup name="DataChangeTypeGroup" id="29">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вид изменения данных:</v8:content></v8:item></Title>
<Group>Vertical</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ExtendedTooltip name="DataChangeTypeGroupExtendedTooltip" id="30"/>
<ChildItems>
<CheckBoxField name="DataChangeTypeCreate" id="161"><DataPath>DataChangeTypeCreate</DataPath><TitleLocation>Right</TitleLocation><ContextMenu name="DataChangeTypeCreateКонтекстноеМеню" id="162"/><ExtendedTooltip name="DataChangeTypeCreateРасширеннаяПодсказка" id="163"/></CheckBoxField>
<CheckBoxField name="DataChangeTypeUpdate" id="164"><DataPath>DataChangeTypeUpdate</DataPath><TitleLocation>Right</TitleLocation><ContextMenu name="DataChangeTypeUpdateКонтекстноеМеню" id="165"/><ExtendedTooltip name="DataChangeTypeUpdateРасширеннаяПодсказка" id="166"/></CheckBoxField>
<CheckBoxField name="DataChangeTypeDelete" id="167"><DataPath>DataChangeTypeDelete</DataPath><TitleLocation>Right</TitleLocation><ContextMenu name="DataChangeTypeDeleteКонтекстноеМеню" id="168"/><ExtendedTooltip name="DataChangeTypeDeleteРасширеннаяПодсказка" id="169"/></CheckBoxField>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<UsualGroup name="FieldsGroup" id="61">
<Group>Vertical</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ExtendedTooltip name="FieldsGroupРасширеннаяПодсказка" id="62"/>
<ChildItems>
<UsualGroup name="MetadataFieldsHeadGroup" id="63">
<Group>Horizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="MetadataFieldsHeadGroupРасширеннаяПодсказка" id="64"/>
<ChildItems>
<LabelDecoration name="Decoration1" id="138"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Поля:</v8:content></v8:item></Title><ContextMenu name="Decoration1ContextMenu" id="139"/><ExtendedTooltip name="Decoration1ExtendedTooltip" id="140"/></LabelDecoration>
<CommandBar name="MetadataFieldsHeadPanel" id="68">
<HorizontalStretch>true</HorizontalStretch>
<GroupHorizontalAlign>Right</GroupHorizontalAlign>
<HorizontalAlign>Right</HorizontalAlign>
<ExtendedTooltip name="MetadataFieldsHeadPanelРасширеннаяПодсказка" id="69"/>
<ChildItems>
<Button name="MetadataFields_SetAll" id="70"><Type>CommandBarButton</Type><GroupHorizontalAlign>Right</GroupHorizontalAlign><CommandName>Form.Command.Fields_SetAll</CommandName><ExtendedTooltip name="MetadataFields_SetAllРасширеннаяПодсказка" id="71"/></Button>
<Button name="MetadataFields_ClearAll" id="72"><Type>CommandBarButton</Type><GroupHorizontalAlign>Right</GroupHorizontalAlign><CommandName>Form.Command.Fields_ClearAll</CommandName><ExtendedTooltip name="MetadataFields_ClearAllРасширеннаяПодсказка" id="73"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
<Table name="Fields" id="74">
<Representation>Tree</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Fields</DataPath>
<ContextMenu name="FieldsКонтекстноеМеню" id="75"/>
<AutoCommandBar name="FieldsКоманднаяПанель" id="76">
<ChildItems>
<Button name="MetadataFields_SetAllV85" id="198"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><GroupHorizontalAlign>Right</GroupHorizontalAlign><CommandName>Form.Command.Fields_SetAll</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Включить все</v8:content></v8:item></Title><ExtendedTooltip name="MetadataFields_SetAllV85ExtendedTooltip" id="199"/></Button>
<Button name="MetadataFields_ClearAllV85" id="196"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><GroupHorizontalAlign>Right</GroupHorizontalAlign><CommandName>Form.Command.Fields_ClearAll</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выключить все</v8:content></v8:item></Title><ExtendedTooltip name="MetadataFields_ClearAllV85ExtendedTooltip" id="197"/></Button>
</ChildItems>
</AutoCommandBar>
<ExtendedTooltip name="FieldsРасширеннаяПодсказка" id="77"/>
<SearchStringAddition name="FieldsСтрокаПоиска" id="78"><AdditionSource><Item>Fields</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="FieldsСтрокаПоискаКонтекстноеМеню" id="79"/><ExtendedTooltip name="FieldsСтрокаПоискаРасширеннаяПодсказка" id="80"/></SearchStringAddition>
<ViewStatusAddition name="FieldsСостояниеПросмотра" id="81"><AdditionSource><Item>Fields</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="FieldsСостояниеПросмотраКонтекстноеМеню" id="82"/><ExtendedTooltip name="FieldsСостояниеПросмотраРасширеннаяПодсказка" id="83"/></ViewStatusAddition>
<SearchControlAddition name="FieldsУправлениеПоиском" id="84"><AdditionSource><Item>Fields</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="FieldsУправлениеПоискомКонтекстноеМеню" id="85"/><ExtendedTooltip name="FieldsУправлениеПоискомРасширеннаяПодсказка" id="86"/></SearchControlAddition>
<Events><Event name="OnChange">FieldsOnChange</Event></Events>
<ChildItems>
<LabelField name="FieldsPresentation" id="90"><DataPath>Fields.Presentation</DataPath><ReadOnly>true</ReadOnly><SkipOnInput>true</SkipOnInput><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="FieldsPresentationКонтекстноеМеню" id="91"/><ExtendedTooltip name="FieldsPresentationРасширеннаяПодсказка" id="92"/></LabelField>
<CheckBoxField name="FieldsIsChange" id="99"><DataPath>Fields.IsChange</DataPath><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="FieldsIsChangeКонтекстноеМеню" id="100"/><ExtendedTooltip name="FieldsIsChangeРасширеннаяПодсказка" id="101"/></CheckBoxField>
<ColumnGroup name="FieldsGroupValueAfterChange" id="144">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<ShowInHeader>true</ShowInHeader>
<ExtendedTooltip name="FieldsGroupValueAfterChangeРасширеннаяПодсказка" id="145"/>
<ChildItems>
<CheckBoxField name="FieldsIsValueAfterChange" id="141"><DataPath>Fields.IsValueAfterChange</DataPath><TitleLocation>None</TitleLocation><ShowInHeader>false</ShowInHeader><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="FieldsIsValueAfterChangeКонтекстноеМеню" id="142"/><ExtendedTooltip name="FieldsIsValueAfterChangeРасширеннаяПодсказка" id="143"/></CheckBoxField>
<InputField name="FieldsValueAfterChange" id="93"><DataPath>Fields.ValueAfterChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ClearButton>true</ClearButton><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><TypeLink><xr:DataPath>Items.Fields.CurrentData.ValueType</xr:DataPath></TypeLink><ContextMenu name="FieldsValueAfterChangeКонтекстноеМеню" id="94"/><ExtendedTooltip name="FieldsValueAfterChangeРасширеннаяПодсказка" id="95"/><Events><Event name="Clearing">FieldsValueAfterChangeClearing</Event></Events></InputField>
</ChildItems>
</ColumnGroup>
<ColumnGroup name="FieldsGroupValueBeforeChange" id="146">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<ShowInHeader>true</ShowInHeader>
<ExtendedTooltip name="FieldsGroupValueBeforeChangeРасширеннаяПодсказка" id="147"/>
<ChildItems>
<CheckBoxField name="FieldsIsValueBeforeChange" id="148"><DataPath>Fields.IsValueBeforeChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="FieldsIsValueBeforeChangeКонтекстноеМеню" id="149"/><ExtendedTooltip name="FieldsIsValueBeforeChangeРасширеннаяПодсказка" id="150"/></CheckBoxField>
<InputField name="FieldsValueBeforeChange" id="96"><DataPath>Fields.ValueBeforeChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ClearButton>true</ClearButton><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><TypeLink><xr:DataPath>Items.Fields.CurrentData.ValueType</xr:DataPath></TypeLink><ContextMenu name="FieldsValueBeforeChangeКонтекстноеМеню" id="97"/><ExtendedTooltip name="FieldsValueBeforeChangeРасширеннаяПодсказка" id="98"/><Events><Event name="Clearing">FieldsValueBeforeChangeClearing</Event></Events></InputField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
</ChildItems>
</UsualGroup>
<UsualGroup name="ExtendedFieldsGroup" id="136">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Расширенный отбор по полям</v8:content></v8:item></Title>
<Group>HorizontalIfPossible</Group>
<Behavior>Collapsible</Behavior>
<Collapsed>true</Collapsed>
<Representation>WeakSeparation</Representation>
<ExtendedTooltip name="ExtendedFieldsGroupExtendedTooltip" id="137"/>
<ChildItems>
<Table name="MissingFields" id="102">
<Representation>List</Representation>
<RowSelectionMode>Cell</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>MissingFields</DataPath>
<ContextMenu name="MissingFieldsКонтекстноеМеню" id="103"/>
<AutoCommandBar name="MissingFieldsКоманднаяПанель" id="104">
<Autofill>false</Autofill>
<ChildItems>
<Button name="MissingFieldsAdd" id="124"><Type>CommandBarButton</Type><CommandName>Form.Item.MissingFields.StandardCommand.Add</CommandName><ExtendedTooltip name="MissingFieldsAddРасширеннаяПодсказка" id="125"/></Button>
<Button name="MissingFieldsDelete" id="126"><Type>CommandBarButton</Type><CommandName>Form.Item.MissingFields.StandardCommand.Delete</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Удалить</v8:content></v8:item></Title><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="MissingFieldsDeleteРасширеннаяПодсказка" id="127"/></Button>
</ChildItems>
</AutoCommandBar>
<ExtendedTooltip name="MissingFieldsРасширеннаяПодсказка" id="105"/>
<SearchStringAddition name="MissingFieldsСтрокаПоиска" id="106"><AdditionSource><Item>MissingFields</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="MissingFieldsСтрокаПоискаКонтекстноеМеню" id="107"/><ExtendedTooltip name="MissingFieldsСтрокаПоискаРасширеннаяПодсказка" id="108"/></SearchStringAddition>
<ViewStatusAddition name="MissingFieldsСостояниеПросмотра" id="109"><AdditionSource><Item>MissingFields</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="MissingFieldsСостояниеПросмотраКонтекстноеМеню" id="110"/><ExtendedTooltip name="MissingFieldsСостояниеПросмотраРасширеннаяПодсказка" id="111"/></ViewStatusAddition>
<SearchControlAddition name="MissingFieldsУправлениеПоиском" id="112"><AdditionSource><Item>MissingFields</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="MissingFieldsУправлениеПоискомКонтекстноеМеню" id="113"/><ExtendedTooltip name="MissingFieldsУправлениеПоискомРасширеннаяПодсказка" id="114"/></SearchControlAddition>
<Events><Event name="OnChange">MissingFieldsOnChange</Event></Events>
<ChildItems>
<InputField name="MissingFieldsName" id="115"><DataPath>MissingFields.Name</DataPath><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="MissingFieldsNameКонтекстноеМеню" id="116"/><ExtendedTooltip name="MissingFieldsNameРасширеннаяПодсказка" id="117"/></InputField>
<CheckBoxField name="MissingFieldsIsChange" id="128"><DataPath>MissingFields.IsChange</DataPath><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="MissingFieldsIsChangeКонтекстноеМеню" id="129"/><ExtendedTooltip name="MissingFieldsIsChangeРасширеннаяПодсказка" id="130"/></CheckBoxField>
<ColumnGroup name="MissingFieldsGroupValueAfterChange" id="151">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<ShowInHeader>true</ShowInHeader>
<ExtendedTooltip name="MissingFieldsGroupValueAfterChangeExtendedTooltip" id="152"/>
<ChildItems>
<CheckBoxField name="MissingFieldsIsValueAfterChange" id="153"><DataPath>MissingFields.IsValueAfterChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="MissingFieldsIsValueAfterChangeContextMenu" id="154"/><ExtendedTooltip name="MissingFieldsIsValueAfterChangeExtendedTooltip" id="155"/></CheckBoxField>
<InputField name="MissingFieldsValueAfterChange" id="118"><DataPath>MissingFields.ValueAfterChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ClearButton>true</ClearButton><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="MissingFieldsValueAfterChangeКонтекстноеМеню" id="119"/><ExtendedTooltip name="MissingFieldsValueAfterChangeРасширеннаяПодсказка" id="120"/></InputField>
</ChildItems>
</ColumnGroup>
<ColumnGroup name="MissingFieldsGroupValueBeforeChange" id="156">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<ShowInHeader>true</ShowInHeader>
<ExtendedTooltip name="MissingFieldsGroupValueBeforeChangeExtendedTooltip" id="157"/>
<ChildItems>
<CheckBoxField name="MissingFieldsIsValueBeforeChange" id="158"><DataPath>MissingFields.IsValueBeforeChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ContextMenu name="MissingFieldsIsValueBeforeChangeContextMenu" id="159"/><ExtendedTooltip name="MissingFieldsIsValueBeforeChangeExtendedTooltip" id="160"/></CheckBoxField>
<InputField name="MissingFieldsValueBeforeChange" id="121"><DataPath>MissingFields.ValueBeforeChange</DataPath><ShowInHeader>false</ShowInHeader><ShowInFooter>false</ShowInFooter><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ClearButton>true</ClearButton><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="MissingFieldsValueBeforeChangeКонтекстноеМеню" id="122"/><ExtendedTooltip name="MissingFieldsValueBeforeChangeРасширеннаяПодсказка" id="123"/></InputField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="EndDate" id="1"><Type><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Attribute>
<Attribute name="StartDate" id="2"><Type><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Attribute>
<Attribute name="Comment" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Комментарий</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="Node" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Источник изменений</v8:content></v8:item></Title><Type><v8:TypeSet>cfg:ExchangePlanRef</v8:TypeSet></Type></Attribute>
<Attribute name="Fields" id="8"><Type><v8:Type>v8:ValueTree</v8:Type></Type><Columns>
<Column name="Name" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Имя</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Presentation" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Поле</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="ValueAfterChange" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения</v8:content></v8:item></Title><Type><v8:TypeSet>cfg:AnyRef</v8:TypeSet><v8:Type>xs:boolean</v8:Type><v8:Type>xs:string</v8:Type><v8:Type>xs:dateTime</v8:Type><v8:Type>xs:decimal</v8:Type><v8:Type>v8:UUID</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Column>
<Column name="ValueBeforeChange" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения</v8:content></v8:item></Title><Type><v8:TypeSet>cfg:AnyRef</v8:TypeSet><v8:Type>xs:boolean</v8:Type><v8:Type>xs:string</v8:Type><v8:Type>xs:dateTime</v8:Type><v8:Type>xs:decimal</v8:Type><v8:Type>v8:UUID</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Column>
<Column name="IsChange" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение менялось</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="ValueType" id="6"><Type><v8:Type>v8:TypeDescription</v8:Type></Type></Column>
<Column name="IsValueAfterChange" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения менялось</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="IsValueBeforeChange" id="8"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения менялось</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="IsDisableFilterByValue" id="9"><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
</Columns></Attribute>
<Attribute name="MissingFields" id="9"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns>
<Column name="Name" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Поле</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="ValueAfterChange" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения</v8:content></v8:item></Title><Type/></Column>
<Column name="ValueBeforeChange" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения</v8:content></v8:item></Title><Type/></Column>
<Column name="IsChange" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение менялось</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="IsValueAfterChange" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение после изменения менялось</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="IsValueBeforeChange" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Значение до изменения менялось</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
</Columns></Attribute>
<Attribute name="Users" id="10"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Авторы изменений</v8:content></v8:item></Title><Type><v8:Type>v8:ValueListType</v8:Type></Type><Settings xsi:type="v8:TypeDescription"><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Settings></Attribute>
<Attribute name="DataChangeTypeCreate" id="11"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Добавление</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="DataChangeTypeUpdate" id="12"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Изменение</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="DataChangeTypeDelete" id="13"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Удаление</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="OKCommand" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>ОК</v8:content></v8:item></Title><Action>OKCommand</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="SelectPeriod" id="2"><Action>SelectPeriod</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Fields_ClearAll" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Снять все флажки</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Снять все флажки</v8:content></v8:item></ToolTip><Picture><xr:Ref>StdPicture.UncheckAll</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><Action>Fields_ClearAll</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Fields_SetAll" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Установить все флажки</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Установить все флажки</v8:content></v8:item></ToolTip><Picture><xr:Ref>StdPicture.CheckAll</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><Action>Fields_SetAll</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

const USERS_PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Авторы изменений</v8:content></v8:item></Title>
<WindowOpeningMode>LockOwner</WindowOpeningMode>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="FormOKCommand" id="19"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><DisplayImportance>VeryHigh</DisplayImportance><CommandName>Form.Command.OKCommand</CommandName><ExtendedTooltip name="FormOKCommandExtendedTooltip" id="20"/></Button>
<Button name="FormCancel" id="21"><Type>CommandBarButton</Type><CommandName>Form.StandardCommand.Cancel</CommandName><ExtendedTooltip name="FormCancelExtendedTooltip" id="22"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Table name="Users" id="1">
<Representation>List</Representation>
<Header>false</Header>
<RowSelectionMode>Row</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<DataPath>Users</DataPath>
<ContextMenu name="UsersContextMenu" id="2"/>
<AutoCommandBar name="UsersCommandBar" id="3">
<Autofill>false</Autofill>
<ChildItems>
<Button name="UsersAdd" id="17"><Type>CommandBarButton</Type><CommandName>Form.Item.Users.StandardCommand.Add</CommandName><ExtendedTooltip name="UsersAddExtendedTooltip" id="18"/></Button>
</ChildItems>
</AutoCommandBar>
<ExtendedTooltip name="UsersExtendedTooltip" id="4"/>
<SearchStringAddition name="UsersSearchString" id="5"><AdditionSource><Item>Users</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="UsersSearchStringContextMenu" id="6"/><ExtendedTooltip name="UsersSearchStringExtendedTooltip" id="7"/></SearchStringAddition>
<ViewStatusAddition name="UsersViewStatus" id="8"><AdditionSource><Item>Users</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="UsersViewStatusContextMenu" id="9"/><ExtendedTooltip name="UsersViewStatusExtendedTooltip" id="10"/></ViewStatusAddition>
<SearchControlAddition name="UsersSearchControl" id="11"><AdditionSource><Item>Users</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="UsersSearchControlContextMenu" id="12"/><ExtendedTooltip name="UsersSearchControlExtendedTooltip" id="13"/></SearchControlAddition>
<ChildItems>
<InputField name="UsersValue" id="14"><DataPath>Users.Value</DataPath><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ListChoiceMode>true</ListChoiceMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="UsersValueContextMenu" id="15"/><ExtendedTooltip name="UsersValueExtendedTooltip" id="16"/></InputField>
</ChildItems>
</Table>
</ChildItems>
<Attributes>
<Attribute name="Users" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Авторы изменений</v8:content></v8:item></Title><Type><v8:Type>v8:ValueListType</v8:Type></Type><Settings xsi:type="v8:TypeDescription"><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Settings></Attribute>
</Attributes>
<Commands>
<Command name="OKCommand" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>ОК</v8:content></v8:item></Title><Action>OKCommand</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FILTER_FORM: PlatformForm = PlatformForm {
    key: FILTER_KEY,
    uuid: FILTER_UUID,
    name: "DataHistoryVersionsFilterDialog",
    form_xml: FILTER_PLATFORM_FORM_XML,
    last_id: 243,
    collections_first: false,
    row_actions: false,
};

pub(crate) const USERS_FORM: PlatformForm = PlatformForm {
    key: USERS_KEY,
    uuid: USERS_UUID,
    name: "DataHistoryUsersChooseDialog",
    form_xml: USERS_PLATFORM_FORM_XML,
    last_id: 31,
    collections_first: false,
    row_actions: false,
};

const FILTER_SERVER_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="EndDate" id="1"/>
<Attribute name="StartDate" id="2"/>
<Attribute name="Comment" id="5"/>
<Attribute name="Node" id="6"/>
<Attribute name="Fields" id="8"/>
<Attribute name="MissingFields" id="9"/>
<Attribute name="Users" id="10"/>
<Attribute name="DataChangeTypeCreate" id="11"/>
<Attribute name="DataChangeTypeUpdate" id="12"/>
<Attribute name="DataChangeTypeDelete" id="13"/>
</Attributes>
</Form>"#;

const USERS_SERVER_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="Users" id="1"/>
</Attributes>
</Form>"#;

const FILTER_CLIENT_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OKCommand(Command)\r\n\
\tClose(FilterFromUI());\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SelectPeriod(Command)\r\n\
\tDialog = New StandardPeriodEditDialog;\r\n\
\tDialog.Period.StartDate = StartDate;\r\n\
\tDialog.Period.EndDate = EndDate;\r\n\
\tCallback = New NotifyDescription(\"SelectPeriodCallback\", ThisObject, Dialog);\r\n\
\tDialog.Show(Callback);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SelectPeriodCallback(Result, ExtraParameters) Export\r\n\
\tIf Result <> Undefined Then\r\n\
\t\tStartDate = ExtraParameters.Period.StartDate;\r\n\
\t\tEndDate = ExtraParameters.Period.EndDate;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure Fields_ClearAll(Command)\r\n\
\tSetFieldsIsChange(False);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure Fields_SetAll(Command)\r\n\
\tSetFieldsIsChange(True);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SetFieldsIsChange(IsChange)\r\n\
\tFor Each Row In Fields.GetItems() Do\r\n\
\t\tRow.IsChange = IsChange;\r\n\
\t\tFor Each SubRow In Row.GetItems() Do\r\n\
\t\t\tSubRow.IsChange = IsChange;\r\n\
\t\tEndDo;\r\n\
\tEndDo;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tFor Each Row In Fields.GetItems() Do\r\n\
\t\tItems.Fields.Expand(Row.GetID());\r\n\
\tEndDo;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure UsersStartChoice(Item, ChoiceData, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tDialog = New DataHistoryUsersChooseDialog(Parameters.Data);\r\n\
\tDialog.Users = Users.UnloadValues();\r\n\
\tCallback = New NotifyDescription(\"UsersChooseCallback\", ThisObject);\r\n\
\tDialog.Show(Callback);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure UsersChooseCallback(Result, ExtraParameters) Export\r\n\
\tIf Result <> Undefined Then\r\n\
\t\tUsers.LoadValues(Result);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FieldsOnChange(Item)\r\n\
\tIf Item.CurrentData = Undefined Then\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tIf Item.CurrentItem = Items.FieldsValueAfterChange Then\r\n\
\t\tItem.CurrentData.IsValueAfterChange = True;\r\n\
\tElsIf Item.CurrentItem = Items.FieldsValueBeforeChange Then\r\n\
\t\tItem.CurrentData.IsValueBeforeChange = True;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure MissingFieldsOnChange(Item)\r\n\
\tIf Item.CurrentData = Undefined Then\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tIf Item.CurrentItem = Items.MissingFieldsValueAfterChange Then\r\n\
\t\tItem.CurrentData.IsValueAfterChange = True;\r\n\
\tElsIf Item.CurrentItem = Items.MissingFieldsValueBeforeChange Then\r\n\
\t\tItem.CurrentData.IsValueBeforeChange = True;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n";

const USERS_CLIENT_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OKCommand(Command)\r\n\
\tIndex = Users.Count() - 1;\r\n\
\tWhile Index >= 0 Do\r\n\
\t\tIf IsBlankString(Users[Index].Value) Then\r\n\
\t\t\tUsers.Delete(Index);\r\n\
\t\tEndIf;\r\n\
\t\tIndex = Index - 1;\r\n\
\tEndDo;\r\n\
\tClose(Users.UnloadValues());\r\n\
EndProcedure\r\n";

const EMPTY_MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn is_filter_key(key: &str) -> bool {
    key == FILTER_KEY || key.eq_ignore_ascii_case(FILTER_FORM_ID)
}

pub(crate) fn is_filter_id(id: &str) -> bool {
    id.eq_ignore_ascii_case(FILTER_FORM_ID)
}

pub(crate) fn is_users_key(key: &str) -> bool {
    key == USERS_KEY || key.eq_ignore_ascii_case(USERS_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(FILTER_MOD_CTX) {
        Some(FILTER_CLIENT_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(FILTER_MOD_WOC) || base.eq_ignore_ascii_case(USERS_MOD_WOC)
    {
        Some(EMPTY_MODULE_WOC.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(USERS_MOD_CTX) {
        Some(USERS_CLIENT_CTX.as_bytes().to_vec())
    } else {
        None
    }
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn ru_synonym(syn: &md_model::LocalString, fallback: &str) -> String {
    syn.0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map(|(_, t)| t.clone())
        .unwrap_or_else(|| fallback.to_string())
}

fn is_single_disabled_type(t: &TypeDescription) -> bool {
    t.types.len() == 1
        && t.types
            .iter()
            .all(|x| matches!(x.name.to_string().as_str(), "v8:ValueStorage" | "v8:UUID"))
}

fn write_type_description(out: &mut String, t: &TypeDescription) {
    for x in &t.types {
        leaf(out, "v8:Type", &[], &x.name.to_string());
    }
    if let Some(n) = &t.number {
        out.push_str(&format!(
            "<v8:NumberQualifiers><v8:Digits>{}</v8:Digits><v8:FractionDigits>{}</v8:FractionDigits>\
<v8:AllowedSign>{}</v8:AllowedSign></v8:NumberQualifiers>",
            n.digits,
            n.fraction,
            if n.nonnegative { "Nonnegative" } else { "Any" }
        ));
    }
    if let Some(s) = &t.string {
        out.push_str(&format!(
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{}</v8:AllowedLength></v8:StringQualifiers>",
            s.length,
            if s.fixed { "Fixed" } else { "Variable" }
        ));
    }
    if let Some(d) = &t.date {
        let f = match d {
            DateFractions::Date => "Date",
            DateFractions::Time => "Time",
            DateFractions::DateTime => "DateTime",
        };
        out.push_str(&format!(
            "<v8:DateQualifiers><v8:DateFractions>{f}</v8:DateFractions></v8:DateQualifiers>"
        ));
    }
}

fn write_empty_value_for_type(out: &mut String, t: &TypeDescription) {
    if t.types.len() != 1 {
        out.push_str("<uo:v xsi:nil=\"true\"/>");
        return;
    }
    let ty = t.types[0].name.to_string();
    match ty.as_str() {
        "xs:boolean" => out.push_str("<uo:v xsi:type=\"xs:boolean\">false</uo:v>"),
        "xs:decimal" => out.push_str("<uo:v xsi:type=\"xs:decimal\">0</uo:v>"),
        "xs:string" => out.push_str("<uo:v xsi:type=\"xs:string\"/>"),
        "xs:dateTime" => out.push_str("<uo:v xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</uo:v>"),
        "v8:UUID" | "v8:ValueStorage" => out.push_str("<uo:v xsi:nil=\"true\"/>"),
        other if other.starts_with("cfg:") => {
            out.push_str("<uo:v xsi:type=\"");
            escape(other, out);
            out.push_str("\">00000000-0000-0000-0000-000000000000</uo:v>");
        }
        _ => out.push_str("<uo:v xsi:nil=\"true\"/>"),
    }
}

struct FieldRow {
    id: usize,
    name: String,
    presentation: String,
    ty: Option<TypeDescription>,
    disable_value: bool,
    children: Vec<FieldRow>,
}

fn std_type(qname: &str) -> TypeDescription {
    let mut t = TypeDescription::default();
    if let Some(name) = md_model::XmlTypeName::from_qname(qname) {
        t.types.push(md_model::TypeRef {
            name,
            set: false,
            type_id: None,
        });
    }
    t
}

fn standard_fields_for(o: &MdObject) -> Vec<(String, String, TypeDescription)> {
    let mut out = Vec::new();
    let num_len = |prop: &str, default: u32| match o.prop(prop) {
        Some(MdValue::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    let is_hier = matches!(o.prop("Hierarchical"), Some(MdValue::Bool(true)));
    let has_owners = matches!(o.prop("Owners"), Some(MdValue::RefList(r)) if !r.is_empty());
    match o.kind {
        MdKind::Document => {
            if !matches!(o.prop("Posting"), Some(MdValue::Text(t)) if t == "Deny") {
                out.push(("Проведен".into(), "Проведен".into(), std_type("xs:boolean")));
            }
            out.push((
                "ПометкаУдаления".into(),
                "Пометка удаления".into(),
                std_type("xs:boolean"),
            ));
            let mut dt = std_type("xs:dateTime");
            dt.date = Some(DateFractions::DateTime);
            out.push(("Дата".into(), "Дата".into(), dt));
            let nlen = num_len("NumberLength", 9);
            if nlen > 0 {
                let mut nt = std_type("xs:string");
                nt.string = Some(md_model::StringQualifiers {
                    length: nlen,
                    fixed: false,
                });
                out.push(("Номер".into(), "Номер".into(), nt));
            }
        }
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes => {
            out.push((
                "ПометкаУдаления".into(),
                "Пометка удаления".into(),
                std_type("xs:boolean"),
            ));
            if is_hier {
                let kind_ref = if o.kind == MdKind::Catalog {
                    format!("cfg:CatalogRef.{}", o.name)
                } else {
                    format!("cfg:ChartOfCharacteristicTypesRef.{}", o.name)
                };
                out.push(("Родитель".into(), "Родитель".into(), std_type(&kind_ref)));
            }
            if has_owners && let Some(MdValue::RefList(owners)) = o.prop("Owners") {
                let mut t = TypeDescription::default();
                for r in owners {
                    if let Some((k, n)) = r.name.split_once('.') {
                        let prefix = match k {
                            "Catalog" => "cfg:CatalogRef",
                            "ChartOfCharacteristicTypes" => "cfg:ChartOfCharacteristicTypesRef",
                            _ => continue,
                        };
                        if let Some(name) =
                            md_model::XmlTypeName::from_qname(&format!("{prefix}.{n}"))
                        {
                            t.types.push(md_model::TypeRef {
                                name,
                                set: false,
                                type_id: None,
                            });
                        }
                    }
                }
                out.push(("Владелец".into(), "Владелец".into(), t));
            }
            let clen = num_len("CodeLength", 9);
            if clen > 0 {
                let mut ct = std_type("xs:string");
                ct.string = Some(md_model::StringQualifiers {
                    length: clen,
                    fixed: false,
                });
                out.push(("Код".into(), "Код".into(), ct));
            }
            let dlen = num_len("DescriptionLength", 25);
            if dlen > 0 {
                let mut dt = std_type("xs:string");
                dt.string = Some(md_model::StringQualifiers {
                    length: dlen,
                    fixed: false,
                });
                out.push(("Наименование".into(), "Наименование".into(), dt));
            }
            if o.kind == MdKind::ChartOfCharacteristicTypes {
                out.push((
                    "ТипЗначения".into(),
                    "Тип значения".into(),
                    std_type("v8:TypeDescription"),
                ));
            }
        }
        MdKind::InformationRegister => {
            if matches!(
                o.prop("InformationRegisterPeriodicity"),
                Some(MdValue::Text(p)) if p != "Nonperiodical"
            ) {
                let mut dt = std_type("xs:dateTime");
                dt.date = Some(DateFractions::DateTime);
                out.push(("Период".into(), "Период".into(), dt));
            }
        }
        _ => {}
    }
    out
}

fn md_object_of<'a>(cfg: &'a Configuration, ty: &str) -> Option<&'a MdObject> {
    let (word, name) = ty.strip_prefix("cfg:")?.split_once('.')?;
    let kind = match word {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "InformationRegisterRecordKey" => MdKind::InformationRegister,
        "ConstantValueManager" => MdKind::Constant,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn build_field_rows(o: &MdObject) -> Vec<FieldRow> {
    let mut rows = Vec::new();
    let mut next_id = 0usize;
    let push_child = |rows: &mut Vec<FieldRow>, next_id: &mut usize, c: &Child| {
        let ty = c.type_desc().cloned();
        let disable_value = ty.as_ref().is_some_and(is_single_disabled_type);
        let id = *next_id;
        *next_id += 1;
        rows.push(FieldRow {
            id,
            name: c.name.clone(),
            presentation: ru_synonym(&c.synonym, &c.name),
            ty,
            disable_value,
            children: Vec::new(),
        });
    };

    for (name, pres, ty) in standard_fields_for(o) {
        let disable_value = is_single_disabled_type(&ty);
        let id = next_id;
        next_id += 1;
        rows.push(FieldRow {
            id,
            name,
            presentation: pres,
            ty: Some(ty),
            disable_value,
            children: Vec::new(),
        });
    }
    if o.kind == MdKind::InformationRegister {
        for tag in [ChildTag::Dimension, ChildTag::Resource] {
            for c in o.children.iter().filter(|c| c.tag == tag) {
                push_child(&mut rows, &mut next_id, c);
            }
        }
    }
    for c in o.attributes() {
        push_child(&mut rows, &mut next_id, c);
    }
    for ts in o.tabular_sections() {
        let mut ts_children = Vec::new();
        let ts_id = next_id;
        next_id += 1;
        for col in ts.children.iter().filter(|c| c.tag == ChildTag::Attribute) {
            push_child(&mut ts_children, &mut next_id, col);
        }
        if ts_children.is_empty() {
            next_id = ts_id;
            continue;
        }
        rows.push(FieldRow {
            id: ts_id,
            name: ts.name.clone(),
            presentation: ru_synonym(&ts.synonym, &ts.name),
            ty: None,
            disable_value: true,
            children: ts_children,
        });
    }
    rows
}

#[derive(Default)]
struct IncomingFilter {
    start_date: Option<String>,
    end_date: Option<String>,
    comment: String,
    node_xml: Option<String>,
    user_ids: Vec<String>,
    create: bool,
    update: bool,
    delete: bool,
    changed_fields: Vec<String>,
}

fn parse_incoming_filter(filter_node: Option<roxmltree::Node<'_, '_>>) -> IncomingFilter {
    let mut out = IncomingFilter::default();
    let Some(node) = filter_node else {
        return out;
    };
    for prop in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Property")
    {
        let name = prop.attribute("name").unwrap_or("");
        let Some(val) = child(prop, "Value") else {
            continue;
        };
        let text = val.text().unwrap_or("");
        match name {
            "StartDate" | "ДатаНачала" if !text.is_empty() => {
                out.start_date = Some(text.into())
            }
            "EndDate" | "ДатаОкончания" if !text.is_empty() => {
                out.end_date = Some(text.into())
            }
            "Comment" | "Комментарий" => out.comment = text.into(),
            "Node" | "Узел" if !text.is_empty() => out.node_xml = Some(text.into()),
            "User" | "Пользователь" => {
                if !text.is_empty() {
                    out.user_ids.push(text.to_string());
                }
                for v in val
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "Value")
                {
                    if let Some(t) = v.text()
                        && !t.is_empty()
                    {
                        out.user_ids.push(t.to_string());
                    }
                }
            }
            "DataChangeType" | "ВидИзмененияДанных" => {
                for v in val
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "Value")
                {
                    match v.text().unwrap_or("") {
                        "Create" | "Добавление" => out.create = true,
                        "Update" | "Изменение" => out.update = true,
                        "Delete" | "Удаление" => out.delete = true,
                        _ => {}
                    }
                }
            }
            "FieldValuesChange" | "ИзменениеЗначенийПолей" => {
                for v in val
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "Value")
                {
                    if let Some(t) = v.text() {
                        out.changed_fields.push(t.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn write_field_row(out: &mut String, row: &FieldRow, parent: Option<&str>, changed: &[String]) {
    let full_name = match parent {
        Some(p) => format!("{p}.{}", row.name),
        None => row.name.clone(),
    };
    let is_change = changed.iter().any(|f| f.eq_ignore_ascii_case(&full_name));
    out.push_str(&format!("<uo:item id=\"{}\">", row.id));
    leaf(out, "uo:v", &[], &row.name);
    leaf(out, "uo:v", &[], &row.presentation);
    if row.disable_value {
        out.push_str("<uo:v xsi:nil=\"true\"/><uo:v xsi:nil=\"true\"/>");
    } else if let Some(t) = &row.ty {
        write_empty_value_for_type(out, t);
        write_empty_value_for_type(out, t);
    } else {
        out.push_str("<uo:v xsi:nil=\"true\"/><uo:v xsi:nil=\"true\"/>");
    }
    leaf(out, "uo:v", &[], if is_change { "true" } else { "false" });
    if let Some(t) = &row.ty {
        out.push_str("<uo:v>");
        write_type_description(out, t);
        out.push_str("</uo:v>");
    } else {
        out.push_str("<uo:v/>");
    }
    out.push_str("<uo:v>false</uo:v><uo:v>false</uo:v>");
    leaf(
        out,
        "uo:v",
        &[],
        if row.disable_value { "true" } else { "false" },
    );
    for ch in &row.children {
        write_field_row(out, ch, Some(&row.name), changed);
    }
    out.push_str("</uo:item>");
}

fn filter_descr() -> Descr {
    Descr {
        structures: vec![
            Structure {
                name: "root".into(),
                fields: vec![
                    Field {
                        id: "1".into(),
                        name: Some("EndDate".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[DATE])),
                    },
                    Field {
                        id: "2".into(),
                        name: Some("StartDate".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[DATE])),
                    },
                    Field {
                        id: "5".into(),
                        name: Some("Comment".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType {
                            ids: vec![STRING.into()],
                            length: Some(0),
                            ..FieldType::default()
                        }),
                    },
                    Field {
                        id: "6".into(),
                        name: Some("Node".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::default()),
                    },
                    Field {
                        id: "8".into(),
                        name: Some("Fields".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Object("root.Fields".into()),
                    },
                    Field {
                        id: "9".into(),
                        name: Some("MissingFields".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Object("root.MissingFields".into()),
                    },
                    Field {
                        id: "10".into(),
                        name: Some("Users".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[VALUE_LIST_UUID])),
                    },
                    Field {
                        id: "11".into(),
                        name: Some("DataChangeTypeCreate".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "12".into(),
                        name: Some("DataChangeTypeUpdate".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "13".into(),
                        name: Some("DataChangeTypeDelete".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                ],
            },
            Structure {
                name: "root.Fields.item".into(),
                fields: vec![
                    Field {
                        id: "1".into(),
                        name: Some("Name".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType {
                            ids: vec![STRING.into()],
                            length: Some(0),
                            ..FieldType::default()
                        }),
                    },
                    Field {
                        id: "2".into(),
                        name: Some("Presentation".into()),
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
                        name: Some("ValueAfterChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::default()),
                    },
                    Field {
                        id: "4".into(),
                        name: Some("ValueBeforeChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::default()),
                    },
                    Field {
                        id: "5".into(),
                        name: Some("IsChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "6".into(),
                        name: Some("ValueType".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[TYPE_DESCRIPTION])),
                    },
                    Field {
                        id: "7".into(),
                        name: Some("IsValueAfterChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "8".into(),
                        name: Some("IsValueBeforeChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "9".into(),
                        name: Some("IsDisableFilterByValue".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                ],
            },
            Structure {
                name: "root.MissingFields.item".into(),
                fields: vec![
                    Field {
                        id: "1".into(),
                        name: Some("Name".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType {
                            ids: vec![STRING.into()],
                            length: Some(0),
                            ..FieldType::default()
                        }),
                    },
                    Field {
                        id: "2".into(),
                        name: Some("ValueAfterChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::default()),
                    },
                    Field {
                        id: "3".into(),
                        name: Some("ValueBeforeChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::default()),
                    },
                    Field {
                        id: "4".into(),
                        name: Some("IsChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "5".into(),
                        name: Some("IsValueAfterChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                    Field {
                        id: "6".into(),
                        name: Some("IsValueBeforeChange".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Value(FieldType::of(&[BOOLEAN])),
                    },
                ],
            },
        ],
        collections: vec![Collection {
            name: "root.MissingFields".into(),
            item: "root.MissingFields.item".into(),
            line_no: None,
        }],
        trees: vec![Collection {
            name: "root.Fields".into(),
            item: "root.Fields.item".into(),
            line_no: None,
        }],
    }
}

fn users_descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![Field {
                id: "1".into(),
                name: Some("Users".into()),
                name_ru: None,
                read_only: false,
                ty: FieldKind::Value(FieldType::of(&[VALUE_LIST_UUID])),
            }],
        }],
        collections: Vec::new(),
        trees: Vec::new(),
    }
}

pub(crate) fn filter_elchs_hippo(is_constant: bool, is_v85: bool) -> (String, String) {
    let mut elchs = String::new();
    let mut hippo_pre = String::new();
    if is_constant {
        elchs.push_str("<lf:elemcs type=\"3\" id=\"29\"><lf:group visible=\"false\"/></lf:elemcs>");
        hippo_pre.push_str(
            "<hlfl:item name=\"DataChangeTypeGroup\"><hlfl:elem xsi:type=\"hlfl:LogGroup\">\
<hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    if is_v85 {
        elchs.push_str(
            "<lf:elemcs type=\"3\" id=\"131\"><lf:button visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"11\"><lf:button><lf:title>Сохранить</lf:title></lf:button></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"13\"><lf:group showTitle=\"false\"><lf:usualGroupData group=\"Vertical\"/></lf:group></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"29\"><lf:group><lf:title>Вид изменения данных</lf:title><lf:usualGroupData group=\"Horizontal\"/></lf:group></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"61\"><lf:group><lf:title>Поля</lf:title><lf:usualGroupData representation=\"Auto\"/></lf:group></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"63\"><lf:group visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"74\"><lf:table showCommandBar=\"true\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"26\"><lf:field><lf:inputData openBtn=\"false\"/></lf:field></lf:elemcs>",
        );
        hippo_pre.push_str(
            "<hlfl:item name=\"FormCancelCommand\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FormOKCommand\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e><hlfl:title>Сохранить</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"MainPropertiesGroup\"><hlfl:elem xsi:type=\"hlfl:LogGroup\"><hlfl:e showTitle=\"false\" group=\"Vertical\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"DataChangeTypeGroup\"><hlfl:elem xsi:type=\"hlfl:LogGroup\"><hlfl:e group=\"Horizontal\"><hlfl:title>Вид изменения данных</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldsGroup\"><hlfl:elem xsi:type=\"hlfl:LogGroup\"><hlfl:e representation=\"Auto\"><hlfl:title>Поля</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"MetadataFieldsHeadGroup\"><hlfl:elem xsi:type=\"hlfl:LogGroup\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"Fields\"><hlfl:elem xsi:type=\"hlfl:Table\"><hlfl:e showCommandBar=\"true\"/></hlfl:elem></hlfl:item>",
        );
    }
    let elchs_xml = if elchs.is_empty() {
        String::new()
    } else {
        format!("<elchs>{elchs}</elchs>")
    };
    let hippo_xml = if hippo_pre.is_empty() {
        String::new()
    } else {
        format!("<hippo><key/><pre>{hippo_pre}</pre></hippo>")
    };
    (elchs_xml, hippo_xml)
}

pub(crate) fn users_elchs_hippo(choices: &[String], is_v85: bool) -> (String, String) {
    let mut elchs = String::new();
    let mut hippo_pre = String::new();
    if !choices.is_empty() {
        elchs.push_str("<lf:elemcs type=\"3\" id=\"14\"><lf:field><lf:inputData><lf:choiceList>");
        for c in choices {
            elchs.push_str("<v8:item><v8:value xsi:type=\"xs:string\">");
            escape(c, &mut elchs);
            elchs.push_str("</v8:value></v8:item>");
        }
        elchs.push_str("</lf:choiceList></lf:inputData></lf:field></lf:elemcs>");
    }
    if is_v85 {
        elchs.push_str(
            "<lf:elemcs type=\"3\" id=\"21\"><lf:button visible=\"false\"/></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"19\"><lf:button><lf:title>Выбрать</lf:title></lf:button></lf:elemcs>",
        );
        hippo_pre.push_str(
            "<hlfl:item name=\"FormCancel\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FormOKCommand\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e><hlfl:title>Выбрать</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>",
        );
    }
    let elchs_xml = if elchs.is_empty() {
        String::new()
    } else {
        format!("<elchs>{elchs}</elchs>")
    };
    let hippo_xml = if hippo_pre.is_empty() {
        String::new()
    } else {
        format!("<hippo><key/><pre>{hippo_pre}</pre></hippo>")
    };
    (elchs_xml, hippo_xml)
}

fn version_users(ex: &mut Execution, data: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(filter) = ex.construct_by_name("Структура", &mut []) else {
        return out;
    };
    if ex
        .call_method(
            &filter,
            "Вставить",
            &mut [Arg::Val(Value::from("Данные")), Arg::Val(data.clone())],
            false,
        )
        .is_err()
    {
        return out;
    }
    let Ok(mgr) = ex.global_property("ИсторияДанных") else {
        return out;
    };
    let Ok(tbl) = ex.call_method(
        &mgr,
        "ВыбратьВерсии",
        &mut [
            Arg::Val(filter),
            Arg::Val(Value::from(
                "ПолноеИмяПользователя,ИмяПользователя,Пользователь",
            )),
        ],
        true,
    ) else {
        return out;
    };
    let Ok(Value::Number(cnt)) = ex.call_method(&tbl, "Количество", &mut [], true) else {
        return out;
    };
    let count = cnt.to_string().parse::<usize>().unwrap_or(0);
    for i in 0..count {
        let Ok(row) = ex.call_method(
            &tbl,
            "Получить",
            &mut [Arg::Val(Value::from(i as i64))],
            true,
        ) else {
            continue;
        };
        let full = ex
            .get_member(&row, "ПолноеИмяПользователя")
            .ok()
            .and_then(|v| ex.present(&v).ok())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let name = if full.is_empty() {
            ex.get_member(&row, "ИмяПользователя")
                .ok()
                .and_then(|v| ex.present(&v).ok())
                .map(|s| s.to_string_lossy())
                .unwrap_or_default()
        } else {
            full
        };
        let uuid = ex
            .get_member(&row, "Пользователь")
            .ok()
            .and_then(|v| ex.present(&v).ok())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        if !name.is_empty() && !uuid.is_empty() {
            out.push((name, uuid));
        }
    }
    out
}

pub(crate) fn open_filter(
    cfg: &Configuration,
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let prms = child(doc.root_element(), "prms").ok_or_else(|| {
        QueryError::Unobserved("DataHistoryVersionsFilterDialog without parameters".into())
    })?;
    let mut data_node = None;
    let mut filter_node = None;
    for p in prms
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "prm")
    {
        let name = child(p, "name").and_then(|n| n.text()).unwrap_or("");
        let val = child(p, "val");
        match name {
            "Data" | "Данные" => data_node = val,
            "Filter" | "Отбор" => filter_node = val,
            _ => {}
        }
    }
    let data_node = data_node.ok_or_else(|| {
        QueryError::Unobserved("DataHistoryVersionsFilterDialog without Data".into())
    })?;
    let data_ty = data_node
        .attribute((NS_XSI, "type"))
        .unwrap_or("")
        .to_string();
    let data_inner = data_node
        .first_child()
        .map(|_| {
            let mut s = String::new();
            for ch in data_node.children() {
                s.push_str(&doc.input_text()[ch.range()]);
            }
            s
        })
        .unwrap_or_default();
    let md_obj = md_object_of(cfg, &data_ty).ok_or_else(|| {
        QueryError::Unobserved(format!(
            "DataHistoryVersionsFilterDialog for unsupported Data type {data_ty}"
        ))
    })?;
    let is_constant = md_obj.kind == MdKind::Constant;
    let incoming = parse_incoming_filter(filter_node);
    let field_rows = build_field_rows(md_obj);
    let mut selected_users: Vec<String> = Vec::new();
    if !incoming.user_ids.is_empty()
        && let Ok(dv) = super::query::typed_value(cfg, ex, data_node)
    {
        let pairs = version_users(ex, &dv);
        for (name, uid) in pairs {
            if incoming
                .user_ids
                .iter()
                .any(|u| u.eq_ignore_ascii_case(&uid))
                && !selected_users.contains(&name)
            {
                selected_users.push(name);
            }
        }
    }

    let iface = window_interface(cfg);
    let is_v85 = iface == "Версия8_5";
    let fid = uuid_of(format!("fid:{FILTER_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(
        app,
        "DataHistoryVersionsFilterDialog",
        FILTER_SERVER_FORM_XML,
    )
    .map_err(|e| QueryError::Unobserved(format!("DataHistoryVersionsFilterDialog: {e}")))?;
    let open_params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &open_params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };

    let mut field_map = String::new();
    for r in &field_rows {
        field_map.push_str(&format!("{}:{}\n", r.id, r.name));
        for ch in &r.children {
            field_map.push_str(&format!("{}:{}.{}\n", ch.id, r.name, ch.name));
        }
    }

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
    leaf(&mut out, "id", &[], FILTER_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "DataHistoryVersionsFilterDialog");
    leaf(&mut out, "name", &[], "DataHistoryVersionsFilterDialog");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/DataHistoryVersionsFilterDialog.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], FILTER_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], FILTER_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd>\
<proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"OnCreateAtServer\" params=\"2\"/>\
<func xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"FilterFromUI\"/>\
</srvMtd></methods></moduleIds>",
    );
    let (elchs_xml, hippo_xml) = filter_elchs_hippo(is_constant, is_v85);
    out.push_str(&elchs_xml);
    out.push_str(
        "<property id=\"1\"/><property id=\"2\"/><property id=\"5\"/><property id=\"6\"/>\
<property id=\"8\"/><property id=\"9\"/><property id=\"10\"/>\
<property id=\"11\"/><property id=\"12\"/><property id=\"13\"/>",
    );
    out.push_str(
        "<fmi name=\"Fields.IsDisableFilterByValue\"><path><lf:id>8</lf:id><lf:id>9</lf:id></path>\
<tpath><lf:id>8</lf:id></tpath></fmi>",
    );
    out.push_str(
        "<settings xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\">\
<conditionalAppearance xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\">\
<item><selection>\
<item><field>FieldsIsValueAfterChange</field></item>\
<item><field>FieldsValueAfterChange</field></item>\
<item><field>FieldsIsValueBeforeChange</field></item>\
<item><field>FieldsValueBeforeChange</field></item>\
</selection><filter><item xsi:type=\"FilterItemComparison\">\
<left xsi:type=\"dcscor:Field\">Fields.IsDisableFilterByValue</left>\
<comparisonType>Equal</comparisonType>\
<right xsi:type=\"xs:boolean\">true</right></item></filter>\
<appearance><dcscor:item xsi:type=\"SettingsParameterValue\">\
<dcscor:parameter>Доступность</dcscor:parameter>\
<dcscor:value xsi:type=\"xs:boolean\">false</dcscor:value>\
</dcscor:item></appearance></item></conditionalAppearance></settings>",
    );
    out.push_str(
        "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"OKCommand\" currentRowUse=\"DontUse\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"OKCommand\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"SelectPeriod\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"SelectPeriod\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"Fields_ClearAll\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"Fields_ClearAll\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"6:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"Fields_SetAll\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"Fields_SetAll\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props>");
    leaf(
        &mut out,
        "uo:v",
        &[],
        incoming
            .end_date
            .as_deref()
            .unwrap_or("0001-01-01T00:00:00"),
    );
    leaf(
        &mut out,
        "uo:v",
        &[],
        incoming
            .start_date
            .as_deref()
            .unwrap_or("0001-01-01T00:00:00"),
    );
    if incoming.comment.is_empty() {
        out.push_str("<uo:v/>");
    } else {
        leaf(&mut out, "uo:v", &[], &incoming.comment);
    }
    leaf(
        &mut out,
        "uo:v",
        &[],
        incoming
            .node_xml
            .as_deref()
            .unwrap_or("00000000-0000-0000-0000-000000000000"),
    );
    if field_rows.is_empty() {
        out.push_str("<uo:v/>");
    } else {
        out.push_str("<uo:v>");
        for row in &field_rows {
            write_field_row(&mut out, row, None, &incoming.changed_fields);
        }
        out.push_str("</uo:v>");
    }
    out.push_str(
        "<uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/>",
    );
    out.push_str(
        "<uo:v><v8:valueType><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></v8:valueType>",
    );
    for (i, u) in selected_users.iter().enumerate() {
        out.push_str("<v8:item><v8:value xsi:type=\"xs:string\">");
        escape(u, &mut out);
        out.push_str(&format!("</v8:value><v8:id>{i}</v8:id></v8:item>"));
    }
    let u_last = if selected_users.is_empty() {
        -1i64
    } else {
        (selected_users.len() - 1) as i64
    };
    out.push_str(&format!(
        "<v8:lastId xsi:type=\"xs:decimal\">{u_last}</v8:lastId></uo:v>"
    ));
    leaf(
        &mut out,
        "uo:v",
        &[],
        if incoming.create { "true" } else { "false" },
    );
    leaf(
        &mut out,
        "uo:v",
        &[],
        if incoming.update { "true" } else { "false" },
    );
    leaf(
        &mut out,
        "uo:v",
        &[],
        if incoming.delete { "true" } else { "false" },
    );
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"><uo:field id=\"0\" name=\"Data\"><uo:type/></uo:field></uo:structure>\
</descriptions><type>parameters</type><data><uo:v xsi:type=\"",
    );
    escape(&data_ty, &mut out);
    out.push_str("\">");
    out.push_str(&data_inner);
    out.push_str("</uo:v></data></prms>");
    out.push_str(
        "<cd><t id=\"74\"><ccn>universalTree</ccn></t><t id=\"102\"><ccn>universalCollection</ccn></t></cd>",
    );
    out.push_str("<dd><m ce=\"3\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>DataHistoryVersionsFilterDialog/{iface}/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>"
    ));
    out.push_str(&hippo_xml);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");

    let opened = Opened {
        rights: Default::default(),
        settings_key: None,
        opening_ce: Some(3),
        fid,
        form_id: FILTER_FORM_ID.into(),
        form,
        descr: filter_descr(),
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
        source: field_map.into_bytes(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (
            vec!["OnCreateAtServer".into(), "FilterFromUI".into()],
            Vec::new(),
        ),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

pub(crate) fn call_filter(
    app: &Application,
    ex: &mut Execution,
    opened: &Opened,
    text: &str,
    method: &str,
) -> Result<String, QueryError> {
    if method != "FilterFromUI" {
        return Err(QueryError::Unobserved(format!(
            "the method {method} of DataHistoryVersionsFilterDialog"
        )));
    }
    let cfg = &app.model().config;
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let raw = |n: roxmltree::Node<'_, '_>| doc.input_text()[n.range()].to_string();

    let is_en = matches!(
        cfg.props.iter().find(|p| p.name == "ScriptVariant").map(|p| &p.value),
        Some(MdValue::Text(t)) if t == "English"
    );
    let key_name = |en: &'static str, ru: &'static str| if is_en { en } else { ru };

    let mut end_date = String::new();
    let mut start_date = String::new();
    let mut comment = String::new();
    let mut node_ref = String::new();
    let mut node_ty = String::new();
    let mut user_names: Vec<String> = Vec::new();
    let mut create = false;
    let mut update = false;
    let mut delete = false;
    let mut changed_fields: Vec<String> = Vec::new();

    let field_names: std::collections::HashMap<usize, String> =
        String::from_utf8_lossy(&opened.source)
            .lines()
            .filter_map(|l| {
                let (id, name) = l.split_once(':')?;
                Some((id.parse().ok()?, name.to_string()))
            })
            .collect();

    if let Some(pchs) = child(root, "pchs")
        && let Some(st) = child(pchs, "structure")
    {
        let fields_attr = st.attribute("fields").unwrap_or("");
        let indices: Vec<usize> = if fields_attr.is_empty() {
            (0..10).collect()
        } else {
            fields_attr
                .split_whitespace()
                .filter_map(|s| s.parse::<usize>().ok())
                .collect()
        };
        let vals: Vec<roxmltree::Node<'_, '_>> = st.children().filter(|c| c.is_element()).collect();
        for (idx, val) in indices.into_iter().zip(vals) {
            let txt = val.text().unwrap_or("");
            match idx {
                0 => end_date = txt.to_string(),
                1 => start_date = txt.to_string(),
                2 => comment = txt.to_string(),
                3 => {
                    node_ref = txt.to_string();
                    node_ty = val.attribute((NS_XSI, "type")).unwrap_or("").to_string();
                }
                4 => {
                    collect_changed_tree_items(val, &field_names, &mut changed_fields);
                }
                6 => {
                    for item in val
                        .children()
                        .filter(|c| c.is_element() && c.tag_name().name() == "item")
                    {
                        if let Some(v) = child(item, "value")
                            && let Some(t) = v.text()
                            && !t.is_empty()
                        {
                            user_names.push(t.to_string());
                        }
                    }
                }
                7 => create = txt == "true",
                8 => update = txt == "true",
                9 => delete = txt == "true",
                _ => {}
            }
        }
    }

    let mut user_ids: Vec<String> = Vec::new();
    if !user_names.is_empty()
        && let Some(data_el) = child(root, "prms")
            .and_then(|p| child(p, "data"))
            .and_then(|d| d.children().find(|c| c.is_element()))
        && let Ok(dv) = super::query::typed_value(cfg, ex, data_el)
    {
        for (name, uid) in version_users(ex, &dv) {
            if user_names.iter().any(|u| u == &name) && !user_ids.contains(&uid) {
                user_ids.push(uid);
            }
        }
    }

    let mut props_xml = String::new();
    let empty_date = |d: &str| d.is_empty() || d == "0001-01-01T00:00:00";
    if !empty_date(&start_date) {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"xs:dateTime\">",
            key_name("StartDate", "ДатаНачала")
        ));
        escape(&start_date, &mut props_xml);
        props_xml.push_str("</v8:Value></v8:Property>");
    }
    if !empty_date(&end_date) {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"xs:dateTime\">",
            key_name("EndDate", "ДатаОкончания")
        ));
        escape(&end_date, &mut props_xml);
        props_xml.push_str("</v8:Value></v8:Property>");
    }
    if !user_ids.is_empty() {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"v8:Array\">",
            key_name("User", "Пользователь")
        ));
        for uid in &user_ids {
            props_xml.push_str("<v8:Value xsi:type=\"v8:UUID\">");
            escape(uid, &mut props_xml);
            props_xml.push_str("</v8:Value>");
        }
        props_xml.push_str("</v8:Value></v8:Property>");
    }
    if !comment.is_empty() {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"xs:string\">",
            key_name("Comment", "Комментарий")
        ));
        escape(&comment, &mut props_xml);
        props_xml.push_str("</v8:Value></v8:Property>");
    }
    if !node_ref.is_empty()
        && node_ref != "00000000-0000-0000-0000-000000000000"
        && !node_ty.is_empty()
    {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"",
            key_name("Node", "Узел")
        ));
        escape(&node_ty, &mut props_xml);
        props_xml.push_str("\">");
        escape(&node_ref, &mut props_xml);
        props_xml.push_str("</v8:Value></v8:Property>");
    }
    if create || update || delete {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"v8:Array\">",
            key_name("DataChangeType", "ВидИзмененияДанных")
        ));
        if create {
            props_xml.push_str("<v8:Value xsi:type=\"v8:DataChangeType\">Create</v8:Value>");
        }
        if update {
            props_xml.push_str("<v8:Value xsi:type=\"v8:DataChangeType\">Update</v8:Value>");
        }
        if delete {
            props_xml.push_str("<v8:Value xsi:type=\"v8:DataChangeType\">Delete</v8:Value>");
        }
        props_xml.push_str("</v8:Value></v8:Property>");
    }
    if !changed_fields.is_empty() {
        props_xml.push_str(&format!(
            "<v8:Property name=\"{}\"><v8:Value xsi:type=\"v8:Array\">",
            key_name("FieldValuesChange", "ИзменениеЗначенийПолей")
        ));
        for name in &changed_fields {
            props_xml.push_str("<v8:Value xsi:type=\"xs:string\">");
            escape(name, &mut props_xml);
            props_xml.push_str("</v8:Value>");
        }
        props_xml.push_str("</v8:Value></v8:Property>");
    }

    let mut out = String::from(PROLOG);
    out.push_str(&format!("<request {CALL_NS}>"));
    for tag in ["id", "fid", "fover"] {
        if let Some(n) = child(root, tag) {
            leaf(&mut out, tag, &[], n.text().unwrap_or(""));
        }
    }
    out.push_str(
        "<prm xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"FilterFromUI\">",
    );
    if props_xml.is_empty() {
        out.push_str("<m:ret xsi:type=\"v8:Structure\"/>");
    } else {
        out.push_str("<m:ret xsi:type=\"v8:Structure\">");
        out.push_str(&props_xml);
        out.push_str("</m:ret>");
    }
    out.push_str("</prm><pchs/>");
    if let Some(dd) = child(root, "dd") {
        out.push_str(&raw(dd));
    }
    out.push_str("</request>");
    Ok(out)
}

fn collect_changed_tree_items(
    node: roxmltree::Node<'_, '_>,
    names: &std::collections::HashMap<usize, String>,
    out: &mut Vec<String>,
) {
    for desc in node
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let Some(id) = desc.attribute("id").and_then(|s| s.parse::<usize>().ok()) else {
            continue;
        };
        let Some(st) = child(desc, "structure") else {
            continue;
        };
        let fields_attr = st.attribute("fields").unwrap_or("");
        let indices: Vec<usize> = if fields_attr.is_empty() {
            (0..9).collect()
        } else {
            fields_attr
                .split_whitespace()
                .filter_map(|s| s.parse::<usize>().ok())
                .collect()
        };
        let vals: Vec<roxmltree::Node<'_, '_>> = st.children().filter(|c| c.is_element()).collect();
        for (idx, v) in indices.into_iter().zip(vals) {
            if idx == 4
                && v.text() == Some("true")
                && let Some(name) = names.get(&id)
                && !out.contains(name)
            {
                out.push(name.clone());
            }
        }
    }
}

pub(crate) fn open_users(
    cfg: &Configuration,
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let prms = child(doc.root_element(), "prms").ok_or_else(|| {
        QueryError::Unobserved("DataHistoryUsersChooseDialog without parameters".into())
    })?;
    let mut selected: Vec<String> = Vec::new();
    let mut data_val: Option<Value> = None;
    for p in prms
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "prm")
    {
        let name = child(p, "name").and_then(|n| n.text()).unwrap_or("");
        let Some(val) = child(p, "val") else {
            continue;
        };
        match name {
            "Users" | "Пользователи" => {
                for v in val
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "Value")
                {
                    if let Some(t) = v.text()
                        && !t.is_empty()
                    {
                        selected.push(t.to_string());
                    }
                }
            }
            "Data" | "Данные" => {
                if let Ok(v) = super::query::typed_value(cfg, ex, val) {
                    data_val = Some(v);
                }
            }
            _ => {}
        }
    }
    let mut choices: Vec<String> = Vec::new();
    if let Some(dv) = data_val {
        let failed = |_: bsl_vm::Exception| ();
        if let Ok(filter) = ex.construct_by_name("Структура", &mut []).map_err(failed)
            && ex
                .call_method(
                    &filter,
                    "Вставить",
                    &mut [Arg::Val(Value::from("Данные")), Arg::Val(dv)],
                    false,
                )
                .is_ok()
            && let Ok(mgr) = ex.global_property("ИсторияДанных")
            && let Ok(tbl) = ex.call_method(
                &mgr,
                "ВыбратьВерсии",
                &mut [
                    Arg::Val(filter),
                    Arg::Val(Value::from("ПолноеИмяПользователя,ИмяПользователя")),
                ],
                true,
            )
            && let Ok(Value::Number(cnt)) = ex.call_method(&tbl, "Количество", &mut [], true)
        {
            let count = cnt.to_string().parse::<usize>().unwrap_or(0);
            for i in 0..count {
                if let Ok(row) = ex.call_method(
                    &tbl,
                    "Получить",
                    &mut [Arg::Val(Value::from(i as i64))],
                    true,
                ) {
                    let full = ex
                        .get_member(&row, "ПолноеИмяПользователя")
                        .ok()
                        .and_then(|v| ex.present(&v).ok())
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    let name = if full.is_empty() {
                        ex.get_member(&row, "ИмяПользователя")
                            .ok()
                            .and_then(|v| ex.present(&v).ok())
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_default()
                    } else {
                        full
                    };
                    if !name.is_empty() && !choices.contains(&name) {
                        choices.push(name);
                    }
                }
            }
        }
    }

    let iface = window_interface(cfg);
    let fid = uuid_of(format!("fid:{USERS_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "DataHistoryUsersChooseDialog", USERS_SERVER_FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("DataHistoryUsersChooseDialog: {e}")))?;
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
    leaf(&mut out, "id", &[], USERS_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "DataHistoryUsersChooseDialog");
    leaf(&mut out, "name", &[], "DataHistoryUsersChooseDialog");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/DataHistoryUsersChooseDialog.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], USERS_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], USERS_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreateAtServer\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    let is_v85 = iface == "Версия8_5";
    let (users_elchs, users_hippo) = users_elchs_hippo(&choices, is_v85);
    out.push_str(&users_elchs);
    out.push_str("<property id=\"1\"/>");
    out.push_str(
        "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"OKCommand\" currentRowUse=\"DontUse\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"OKCommand\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str(
        "<props><uo:v><v8:valueType><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></v8:valueType>",
    );
    for (i, u) in selected.iter().enumerate() {
        out.push_str("<v8:item><v8:value xsi:type=\"xs:string\">");
        escape(u, &mut out);
        out.push_str(&format!("</v8:value><v8:id>{i}</v8:id></v8:item>"));
    }
    let last_id = if selected.is_empty() {
        -1i64
    } else {
        (selected.len() - 1) as i64
    };
    out.push_str(&format!(
        "<v8:lastId xsi:type=\"xs:decimal\">{last_id}</v8:lastId></uo:v></props>"
    ));
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<cd><t id=\"1\"><ccn>universalCollection</ccn></t></cd><dd><m ce=\"1\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>DataHistoryUsersChooseDialog/{iface}/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>"
    ));
    out.push_str(&users_hippo);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");

    let opened = Opened {
        rights: Default::default(),
        settings_key: None,
        opening_ce: Some(1),
        fid,
        form_id: USERS_FORM_ID.into(),
        form,
        descr: users_descr(),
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
        methods: (vec!["OnCreateAtServer".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}
