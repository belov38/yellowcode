use appobj::Application;
use bsl_vm::{Arg, Execution, Value};

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const HISTORY_PREFIX: &str = "urn:form:md:23:";
pub(crate) const HISTORY_KIND: &str = "23";
pub(crate) const HISTORY_FORM_ID: &str = "urn:form:sys:cc60aa57-a0cc-471c-a23d-80a0e52c2cc5";
const MOD_CTX: &str = "urn:module:sysform:cc60aa57-a0cc-471c-a23d-80a0e52c2cc5@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:cc60aa57-a0cc-471c-a23d-80a0e52c2cc5@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>История изменений</v8:content></v8:item></Title>
<AutoTitle>false</AutoTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1">
<ChildItems>
<Button name="ФормаОбновить" id="34"><Type>CommandBarButton</Type><CommandName>Form.Command.Обновить</CommandName><ExtendedTooltip name="ФормаОбновитьРасширеннаяПодсказка" id="35"/></Button>
<ButtonGroup name="ФормаГруппаОтбор" id="62">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Форма группа отбор</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Форма группа отбор</v8:content></v8:item></ToolTip>
<Representation>Compact</Representation>
<ExtendedTooltip name="ФормаГруппаОтборРасширеннаяПодсказка" id="63"/>
<ChildItems>
<Button name="ФормаУстановитьОтбор" id="36"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><CommandName>Form.Command.УстановитьОтбор</CommandName><ExtendedTooltip name="ФормаУстановитьОтборРасширеннаяПодсказка" id="37"/></Button>
<Button name="ФормаОтключитьОтбор" id="48"><Type>CommandBarButton</Type><Representation>Picture</Representation><CommandName>Form.Command.ОтключитьОтбор</CommandName><ExtendedTooltip name="ФормаОтключитьОтборРасширеннаяПодсказка" id="49"/></Button>
</ChildItems>
</ButtonGroup>
<Button name="ФормаОткрытьВерсию" id="38"><Type>CommandBarButton</Type><CommandName>Form.Command.ОткрытьВерсию</CommandName><ExtendedTooltip name="ФормаОткрытьВерсиюРасширеннаяПодсказка" id="39"/></Button>
<Button name="ФормаСравнитьСПредыдущей" id="40"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьСПредыдущей</CommandName><ExtendedTooltip name="ФормаСравнитьСПредыдущейРасширеннаяПодсказка" id="41"/></Button>
<Button name="ФормаСравнитьСТекущей" id="42"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьСТекущей</CommandName><ExtendedTooltip name="ФормаСравнитьСТекущейРасширеннаяПодсказка" id="43"/></Button>
<Button name="ФормаСравнитьВерсии" id="44"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьВерсии</CommandName><ExtendedTooltip name="ФормаСравнитьВерсииРасширеннаяПодсказка" id="45"/></Button>
<Button name="ФормаПерейтиНаВерсию" id="46"><Type>CommandBarButton</Type><CommandName>Form.Command.ПерейтиНаВерсию</CommandName><ExtendedTooltip name="ФормаПерейтиНаВерсиюРасширеннаяПодсказка" id="47"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">ПриСозданииНаСервере</Event>
</Events>
<ChildItems>
<UsualGroup name="ГруппаВерсий" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Группа версий</v8:content></v8:item></Title>
<Group>HorizontalIfPossible</Group>
<Behavior>Usual</Behavior>
<Representation>WeakSeparation</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="ГруппаВерсийРасширеннаяПодсказка" id="2"/>
<ChildItems>
<Table name="Версии" id="3" layoutWidth="64">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<RowSelectionMode>Row</RowSelectionMode>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoAddIncomplete>false</AutoAddIncomplete>
<AutoMarkIncomplete>false</AutoMarkIncomplete>
<RowActionsShowType>ShowOnHover</RowActionsShowType>
<DataPath>Версии</DataPath>
<RowPictureDataPath>Версии.ВидИзмененияДанных</RowPictureDataPath>
<RowsPicture><xr:Abs>RowsPicture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></RowsPicture>
<ContextMenu name="ВерсииКонтекстноеМеню" id="4">
<ChildItems>
<Button name="ВерсииКонтекстноеМенюОткрытьВерсию" id="52"><Type>CommandBarButton</Type><CommandName>Form.Command.ОткрытьВерсию</CommandName><ExtendedTooltip name="ВерсииКонтекстноеМенюОткрытьВерсиюРасширеннаяПодсказка" id="53"/></Button>
<Button name="ВерсииКонтекстноеМенюСравнитьСПредыдущей" id="54"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьСПредыдущей</CommandName><ExtendedTooltip name="ВерсииКонтекстноеМенюСравнитьСПредыдущейРасширеннаяПодсказка" id="55"/></Button>
<Button name="ВерсииКонтекстноеМенюСравнитьСТекущей" id="56"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьСТекущей</CommandName><ExtendedTooltip name="ВерсииКонтекстноеМенюСравнитьСТекущейРасширеннаяПодсказка" id="57"/></Button>
<Button name="ВерсииКонтекстноеМенюСравнитьВерсии" id="58"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьВерсии</CommandName><ExtendedTooltip name="ВерсииКонтекстноеМенюСравнитьВерсииРасширеннаяПодсказка" id="59"/></Button>
<Button name="ВерсииКонтекстноеМенюПерейтиНаВерсию" id="60"><Type>CommandBarButton</Type><CommandName>Form.Command.ПерейтиНаВерсию</CommandName><ExtendedTooltip name="ВерсииКонтекстноеМенюПерейтиНаВерсиюРасширеннаяПодсказка" id="61"/></Button>
</ChildItems>
</ContextMenu>
<AutoCommandBar name="ВерсииКоманднаяПанель" id="5">
<Autofill>false</Autofill>
<ChildItems>
<Button name="Обновить" id="78"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><CommandName>Form.Command.Обновить</CommandName><ExtendedTooltip name="ОбновитьExtendedTooltip" id="79"/></Button>
<Button name="УстановитьОтбор" id="82"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><CommandName>Form.Command.УстановитьОтбор</CommandName><ExtendedTooltip name="УстановитьОтборExtendedTooltip" id="83"/></Button>
<Button name="ОтключитьОтбор" id="80"><Type>CommandBarButton</Type><CommandName>Form.Command.ОтключитьОтбор</CommandName><ExtendedTooltip name="ОтключитьОтборExtendedTooltip" id="81"/></Button>
<Button name="ВерсииСравнитьВерсии" id="105"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьВерсииV85</CommandName><ExtendedTooltip name="ВерсииСравнитьВерсииExtendedTooltip" id="106"/></Button>
<Button name="ВерсииОткрытьВерсию" id="107"><Type>CommandBarButton</Type><CommandName>Form.Command.ОткрытьВерсиюV85</CommandName><Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="ВерсииОткрытьВерсиюExtendedTooltip" id="108"/></Button>
<Button name="ВерсииПерейтиНаВерсию" id="113"><Type>CommandBarButton</Type><CommandName>Form.Command.ПерейтиНаВерсиюV85</CommandName><Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="ВерсииПерейтиНаВерсиюExtendedTooltip" id="114"/></Button>
<Button name="ВерсииСравнитьСТекущей" id="111"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьСТекущейV85</CommandName><Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="ВерсииСравнитьСТекущейExtendedTooltip" id="112"/></Button>
<Button name="ВерсииСравнитьСПредыдущей" id="109"><Type>CommandBarButton</Type><CommandName>Form.Command.СравнитьСПредыдущейV85</CommandName><Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="ВерсииСравнитьСПредыдущейExtendedTooltip" id="110"/></Button>
</ChildItems>
</AutoCommandBar>
<ExtendedTooltip name="ВерсииРасширеннаяПодсказка" id="6"/>
<SearchStringAddition name="ВерсииСтрокаПоиска" id="7"><AdditionSource><Item>Версии</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="ВерсииСтрокаПоискаКонтекстноеМеню" id="8"/><ExtendedTooltip name="ВерсииСтрокаПоискаРасширеннаяПодсказка" id="9"/></SearchStringAddition>
<ViewStatusAddition name="ВерсииСостояниеПросмотра" id="10"><AdditionSource><Item>Версии</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="ВерсииСостояниеПросмотраКонтекстноеМеню" id="11"/><ExtendedTooltip name="ВерсииСостояниеПросмотраРасширеннаяПодсказка" id="12"/></ViewStatusAddition>
<SearchControlAddition name="ВерсииУправлениеПоиском" id="13"><AdditionSource><Item>Версии</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="ВерсииУправлениеПоискомКонтекстноеМеню" id="14"/><ExtendedTooltip name="ВерсииУправлениеПоискомРасширеннаяПодсказка" id="15"/></SearchControlAddition>
<Events><Event name="Selection">ВерсииВыбор</Event></Events>
<ChildItems>
<InputField name="ВерсииНомерВерсии" id="16"><DataPath>Версии.НомерВерсии</DataPath><ReadOnly>true</ReadOnly><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="ВерсииНомерВерсииКонтекстноеМеню" id="17"/><ExtendedTooltip name="ВерсииНомерВерсииРасширеннаяПодсказка" id="18"/></InputField>
<InputField name="ВерсииДата" id="19"><DataPath>Версии.Дата</DataPath><ReadOnly>true</ReadOnly><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="ВерсииДатаКонтекстноеМеню" id="20"/><ExtendedTooltip name="ВерсииДатаРасширеннаяПодсказка" id="21"/></InputField>
<InputField name="ВерсииИмяПользователя" id="22"><DataPath>Версии.ИмяПользователя</DataPath><ReadOnly>true</ReadOnly><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="ВерсииИмяПользователяКонтекстноеМеню" id="23"/><ExtendedTooltip name="ВерсииИмяПользователяРасширеннаяПодсказка" id="24"/></InputField>
<InputField name="ВерсииУзел" id="31"><DataPath>Версии.Узел</DataPath><ReadOnly>true</ReadOnly><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="ВерсииУзелКонтекстноеМеню" id="32"/><ExtendedTooltip name="ВерсииУзелРасширеннаяПодсказка" id="33"/></InputField>
<InputField name="ВерсииКомментарий" id="25"><DataPath>Версии.Комментарий</DataPath><EditMode>EnterOnInput</EditMode><AutoEditMode>true</AutoEditMode><ExtendedEditMultipleValues>false</ExtendedEditMultipleValues><ContextMenu name="ВерсииКомментарийКонтекстноеМеню" id="26"/><ExtendedTooltip name="ВерсииКомментарийРасширеннаяПодсказка" id="27"/><Events><Event name="OnChange">ВерсииКомментарийПриИзменении</Event></Events></InputField>
</ChildItems>
</Table>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="Отбор" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отбор</v8:content></v8:item></Title><Type/></Attribute>
<Attribute name="Версии" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Версии</v8:content></v8:item></Title><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns>
<Column name="НомерВерсии" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>№</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Column>
<Column name="Дата" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Дата</v8:content></v8:item></Title><Type><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Column>
<Column name="ИмяПользователя" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Автор изменений</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Комментарий" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Комментарий</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="ВидИзмененияДанных" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вид изменения данных</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Column>
<Column name="Узел" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Источник изменений</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="КартинкаИзмененияДанных" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Картинка изменения данных</v8:content></v8:item></Title><Type><v8:Type>v8ui:Picture</v8:Type></Type></Column>
</Columns></Attribute>
</Attributes>
<Commands>
<Command name="ОтключитьОтбор" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отключить отбор</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Отключить отбор</v8:content></v8:item></ToolTip><Picture><xr:Ref>StdPicture.ClearFilter</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><Action>ОтключитьОтбор</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Обновить" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Обновить</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Обновить</v8:content></v8:item></ToolTip><Picture><xr:Ref>StdPicture.Refresh</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><Action>Обновить</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="УстановитьОтбор" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отбор</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Установить отбор</v8:content></v8:item></ToolTip><Picture><xr:Ref>StdPicture.FilterCriterion</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><Action>УстановитьОтбор</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="ПерейтиНаВерсию" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Перейти на версию</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Перейти на версию</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>ПерейтиНаВерсию</Action></Command>
<Command name="ОткрытьВерсию" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Открыть версию</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Открыть версию</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>ОткрытьВерсию</Action></Command>
<Command name="СравнитьВерсии" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить версии</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить версии</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>СравнитьВерсии</Action></Command>
<Command name="СравнитьСТекущей" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с текущей</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с текущей</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>СравнитьСТекущей</Action></Command>
<Command name="СравнитьСПредыдущей" id="8"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с предыдущей</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с предыдущей</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>СравнитьСПредыдущей</Action></Command>
<Command name="ОткрытьВерсиюV85" id="9"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Открыть версию</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Открыть версию</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>ОткрытьВерсию</Action></Command>
<Command name="ПерейтиНаВерсиюV85" id="10"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Перейти на версию</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Перейти на версию</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>ПерейтиНаВерсию</Action></Command>
<Command name="СравнитьВерсииV85" id="11"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить версии</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить версии</v8:content></v8:item></ToolTip><Action>СравнитьВерсии</Action></Command>
<Command name="СравнитьСПредыдущейV85" id="12"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с предыдущей</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с предыдущей</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>СравнитьСПредыдущей</Action></Command>
<Command name="СравнитьСТекущейV85" id="13"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с текущей</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Сравнить с текущей</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>СравнитьСТекущей</Action></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: "sysForm:DataHistoryChangeHistoryRuForm",
    uuid: "cc60aa57-a0cc-471c-a23d-80a0e52c2cc5",
    name: "DataHistoryChangeHistoryRuForm",
    form_xml: PLATFORM_FORM_XML,
    last_id: 162,
    collections_first: false,
    row_actions: false,
};
pub(crate) const ROWS_PICTURE: &[u8] = include_bytes!("sysform_history/rows_pict.png");

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="Отбор" id="1"/>
<Attribute name="Версии" id="2"/>
</Attributes>
</Form>"#;

const CLIENT_MODULE_CTX: &str = "\u{feff}&НаКлиенте\r\n\
Процедура НеРеализовано(Что)\r\n\
\tВызватьИсключение \"Не реализовано в реплике: История изменений: \" + Что;\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Функция ВерсияВыбрана()\r\n\
\tЕсли Элементы.Версии.ТекущиеДанные = Неопределено Тогда\r\n\
\t\tПоказатьПредупреждение(, \"Выберите версию\");\r\n\
\t\tВозврат Ложь;\r\n\
\tКонецЕсли;\r\n\
\tВозврат Истина;\r\n\
КонецФункции\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура Обновить(Команда)\r\n\
\tВерсии.Очистить();\r\n\
\tВыбратьВерсии();\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ОтключитьОтбор(Команда)\r\n\
\tОтбор = Новый Структура(\"Данные\", Параметры.Данные);\r\n\
\tВерсии.Очистить();\r\n\
\tВыбратьВерсии();\r\n\
\tОбновитьДоступностьОтключенияОтбора();\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура УстановитьОтбор(Команда)\r\n\
\tДиалогФильтра = Новый ДиалогОтбораВерсийИсторииДанных(Параметры.Данные);\r\n\
\tДиалогФильтра.Отбор = Отбор;\r\n\
\tОповещение = Новый ОписаниеОповещения(\"УстановитьОтборОповещение\", ЭтаФорма);\r\n\
\tДиалогФильтра.Показать(Оповещение);\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура УстановитьОтборОповещение(РезультатОтбора, ДополнительныеПараметры) Экспорт\r\n\
\tЕсли РезультатОтбора <> Неопределено Тогда\r\n\
\t\tВерсии.Очистить();\r\n\
\t\tОтбор = РезультатОтбора;\r\n\
\t\tОтбор.Вставить(\"Данные\", Параметры.Данные);\r\n\
\t\tВыбратьВерсии();\r\n\
\t\tОбновитьДоступностьОтключенияОтбора();\r\n\
\tКонецЕсли;\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ОткрытьВерсию(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Открыть версию\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ВерсииВыбор(Элемент, ВыбраннаяСтрока, Поле, СтандартнаяОбработка)\r\n\
\tСтандартнаяОбработка = Ложь;\r\n\
\tНеРеализовано(\"Открыть версию\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура СравнитьВерсии(Команда)\r\n\
\tВыделено = Элементы.Версии.ВыделенныеСтроки.Количество();\r\n\
\tЕсли Выделено = 0 Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tЕсли Выделено <> 2 Тогда\r\n\
\t\tПоказатьПредупреждение(, \"Выберите две версии для сравнения\");\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Сравнить версии\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура СравнитьСТекущей(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tЕсли Элементы.Версии.ТекущиеДанные.НомерВерсии = ПолучитьНомерТекущейВерсии() Тогда\r\n\
\t\tПоказатьПредупреждение(, \"Версия является текущей\");\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Сравнить с текущей\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура СравнитьСПредыдущей(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Сравнить с предыдущей\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ПерейтиНаВерсию(Команда)\r\n\
\tЕсли Не ВерсияВыбрана() Тогда\r\n\
\t\tВозврат;\r\n\
\tКонецЕсли;\r\n\
\tНеРеализовано(\"Перейти на версию\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ВерсииКомментарийПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"Комментарий версии\");\r\n\
КонецПроцедуры\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

const COMMANDS: &str = "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ОтключитьОтбор\" currentRowUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"ОтключитьОтбор\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"Обновить\" currentRowUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"Обновить\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"3:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"УстановитьОтбор\" currentRowUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"УстановитьОтбор\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"4:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ПерейтиНаВерсию\"><lf:handlers><lf:handler handlerName=\"ПерейтиНаВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ОткрытьВерсию\"><lf:handlers><lf:handler handlerName=\"ОткрытьВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"6:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьВерсии\"><lf:handlers><lf:handler handlerName=\"СравнитьВерсии\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"7:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСТекущей\"><lf:handlers><lf:handler handlerName=\"СравнитьСТекущей\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"8:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСПредыдущей\"><lf:handlers><lf:handler handlerName=\"СравнитьСПредыдущей\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"9:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ОткрытьВерсиюV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"ОткрытьВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"10:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"ПерейтиНаВерсиюV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"ПерейтиНаВерсию\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"11:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьВерсииV85\" currentRowUse=\"DontUse\" associatedTableElementId=\"3\" selectedRowsUse=\"Use\"><lf:handlers><lf:handler handlerName=\"СравнитьВерсии\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"12:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСПредыдущейV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"СравнитьСПредыдущей\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"13:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"СравнитьСТекущейV85\" currentRowUse=\"Use\" associatedTableElementId=\"3\" selectedRowsUse=\"DontUse\"><lf:handlers><lf:handler handlerName=\"СравнитьСТекущей\" callType=\"Before\"/></lf:handlers></command>";

pub(crate) fn is_history_key(key: &str) -> bool {
    key.get(..HISTORY_PREFIX.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(HISTORY_PREFIX))
}

pub(crate) fn is_history_id(id: &str) -> bool {
    id.eq_ignore_ascii_case(HISTORY_FORM_ID)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    pub(crate) number: u64,
    pub(crate) date: String,
    pub(crate) user: String,
    pub(crate) comment: String,
    pub(crate) kind: u8,
}

fn author_presentation(full_name: &str, name: &str) -> String {
    if !full_name.trim().is_empty() {
        full_name.to_string()
    } else {
        name.to_string()
    }
}

fn kind_picture(kind: u8) -> &'static str {
    match kind {
        0 => "CreateListItem",
        1 => "Change",
        _ => "Delete",
    }
}

fn data_xml(body: &[u8]) -> Result<(String, String), QueryError> {
    let text = String::from_utf8_lossy(body);
    let at = text.find("<name>Данные</name>").ok_or_else(|| {
        QueryError::Unobserved("the history of a form without the parameter Данные".into())
    })?;
    let rest = &text[at..];
    let open = rest
        .find("<val ")
        .ok_or_else(|| QueryError::Request("Данные without a value".into()))?;
    let rest = &rest[open..];
    let head_end = rest
        .find('>')
        .ok_or_else(|| QueryError::Request("Данные: an unclosed value".into()))?;
    let head = &rest[..head_end];
    let ty = head
        .split("xsi:type=\"")
        .nth(1)
        .and_then(|t| t.split('"').next())
        .ok_or_else(|| QueryError::Unobserved("Данные without a type".into()))?;
    let inner_end = rest
        .find("</val>")
        .ok_or_else(|| QueryError::Request("Данные: an unclosed value".into()))?;
    Ok((ty.to_string(), rest[head_end + 1..inner_end].to_string()))
}

const COLUMNS: &str =
    "НомерВерсии,Дата,ИмяПользователя,ПолноеИмяПользователя,Комментарий,ВидИзмененияДанных,Узел";

fn versions_with_filter(ex: &mut Execution, filter: &Value) -> Result<Vec<Version>, QueryError> {
    let failed = |e: bsl_vm::Exception| {
        QueryError::Unobserved(format!(
            "the versions of the history: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let manager = ex.global_property("ИсторияДанных").map_err(failed)?;
    let table = ex
        .call_method(
            &manager,
            "ВыбратьВерсии",
            &mut [Arg::Val(filter.clone()), Arg::Val(Value::from(COLUMNS))],
            true,
        )
        .map_err(failed)?;
    let rows = ex
        .call_method(&table, "Количество", &mut [], true)
        .map_err(failed)?;
    let count = match rows {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let row = ex
            .call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(failed)?;
        let mut get = |name: &str| ex.get_member(&row, name);
        let number = get("НомерВерсии").map_err(failed)?;
        let date = get("Дата").map_err(failed)?;
        let user_name = get("ИмяПользователя").map_err(failed)?;
        let user_full_name = get("ПолноеИмяПользователя").map_err(failed)?;
        let comment = get("Комментарий").map_err(failed)?;
        let kind = get("ВидИзмененияДанных").map_err(failed)?;
        let node = get("Узел").map_err(failed)?;
        if !matches!(node, Value::Undefined) {
            return Err(QueryError::Unobserved(
                "the history of a version of another node".into(),
            ));
        }
        let kind_text = ex.present(&kind).map_err(failed)?.to_string_lossy();
        let kind = match kind_text.as_str() {
            "Добавление" => 0,
            "Изменение" => 1,
            "Удаление" => 2,
            other => {
                return Err(QueryError::Unobserved(format!(
                    "the history of a version of the kind {other}"
                )));
            }
        };
        let xml_text = |ex: &mut Execution, v: Value| {
            ex.call_global("XMLСтрока", &mut [Arg::Val(v)])
                .map(|t| match t {
                    Value::String(s) => s.to_string_lossy(),
                    _ => String::new(),
                })
                .map_err(failed)
        };
        let number = xml_text(ex, number)?
            .parse::<u64>()
            .map_err(|_| QueryError::Unobserved("the number of a version".into()))?;
        let date = xml_text(ex, date)?;
        let full = xml_text(ex, user_full_name)?;
        let login = xml_text(ex, user_name)?;
        let user = author_presentation(&full, &login);
        let comment = xml_text(ex, comment)?;
        out.push(Version {
            number,
            date,
            user,
            comment,
            kind,
        });
    }
    out.sort_by_key(|v| std::cmp::Reverse(v.number));
    Ok(out)
}

fn versions(ex: &mut Execution, data: &Value) -> Result<Vec<Version>, QueryError> {
    let failed = |e: bsl_vm::Exception| {
        QueryError::Unobserved(format!(
            "the versions of the history: {}",
            crate::proto::exc_text(&e)
        ))
    };
    let filter = ex.construct_by_name("Структура", &mut []).map_err(failed)?;
    ex.call_method(
        &filter,
        "Вставить",
        &mut [Arg::Val(Value::from("Данные")), Arg::Val(data.clone())],
        false,
    )
    .map_err(failed)?;
    versions_with_filter(ex, &filter)
}

fn presentation(
    app: &Application,
    ex: &mut Execution,
    ty: &str,
    data: &Value,
) -> Result<String, QueryError> {
    let failed = |e: bsl_vm::Exception| QueryError::Unobserved(crate::proto::exc_text(&e));
    let Some(register) = ty.strip_prefix("cfg:InformationRegisterRecordKey.") else {
        return Ok(ex.present(data).map_err(failed)?.to_string_lossy());
    };
    let object = app
        .model()
        .config
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::InformationRegister && o.name == register);
    let periodicity = object
        .and_then(|o| match o.prop("InformationRegisterPeriodicity") {
            Some(md_model::Value::Text(t)) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_default();

    let fields = crate::data::record_key_fields(ex, data)
        .ok_or_else(|| QueryError::Unobserved(format!("the history of a value of the type {ty}")))?
        .map_err(failed)?;
    let mut parts = Vec::with_capacity(fields.len());
    for (en, ru, value, _) in fields {
        let text = if en == "Period" {
            if periodicity != "Day" {
                return Err(QueryError::Unobserved(format!(
                    "the title of the history of a register of the periodicity {periodicity}"
                )));
            }
            match ex.call_global(
                "Формат",
                &mut [Arg::Val(value), Arg::Val(Value::from("ДЛФ=D"))],
            ) {
                Ok(Value::String(t)) => t.to_string_lossy(),
                Ok(_) => String::new(),
                Err(e) => return Err(failed(e)),
            }
        } else {
            ex.present(&value).map_err(failed)?.to_string_lossy()
        };
        let label = if en == "Period" {
            ru
        } else {
            dimension_label(object, &ru)
        };
        parts.push(format!("{label}={text}"));
    }
    Ok(parts.join(";"))
}

fn dimension_label(register: Option<&md_model::MdObject>, name: &str) -> String {
    register
        .and_then(|o| {
            o.children
                .iter()
                .find(|c| c.tag == md_model::ChildTag::Dimension && c.name == name)
        })
        .and_then(|c| {
            c.synonym
                .0
                .iter()
                .find(|(lang, t)| lang == "ru" && !t.is_empty())
                .map(|(_, t)| t.clone())
        })
        .unwrap_or_else(|| name.to_string())
}

const CALL_NS: &str = "xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

fn object_of(ty: &str) -> Option<(&'static str, &str, bool)> {
    let (word, object) = ty.strip_prefix("cfg:")?.split_once('.')?;
    match word {
        "CatalogRef" => Some(("Справочник", object, false)),
        "DocumentRef" => Some(("Документ", object, false)),
        "InformationRegisterRecordKey" => Some(("РегистрСведений", object, true)),
        _ => None,
    }
}

pub(crate) fn write_versions_added(
    out: &mut String,
    filter: &str,
    versions: &[Version],
    (sin, seq, last_id): (u64, u64, u64),
) {
    let n = versions.len() as u64;
    let start = last_id + 1;
    out.push_str(&format!(
        "<pchs sinDesc=\"0\" sin=\"{}\" seq=\"{}\"><uo:structure>{filter}<uo:v count=\"{n}\" lastId=\"{}\" \
fullChanged=\"true\" firstAddedLine=\"0\">",
        sin + 1,
        seq + n,
        last_id + n
    ));
    if n > 0 {
        out.push_str(&format!(
            "<uo:operations><uo:addRange index1=\"0\" index2=\"{}\" startId=\"{start}\"/></uo:operations><uo:items>",
            n - 1
        ));
        for (i, v) in versions.iter().enumerate() {
            out.push_str(&format!(
                "<uo:item index=\"{i}\" id=\"{}\"><uo:structure><uo:v>{}</uo:v>",
                start + i as u64,
                v.number
            ));
            str_val(out, &v.date);
            str_val(out, &v.user);
            str_val(out, &v.comment);
            out.push_str(&format!(
                "<uo:v>{}</uo:v><uo:v>Это приложение</uo:v><uo:v xmlns:d8p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" \
ref=\"d8p1:{}\"/></uo:structure></uo:item>",
                v.kind,
                kind_picture(v.kind)
            ));
        }
        out.push_str("</uo:items>");
    }
    let numbers: u64 = versions.iter().map(|v| v.number).sum();
    let kinds: u64 = versions.iter().map(|v| u64::from(v.kind)).sum();
    out.push_str(&format!(
        "<uo:column id=\"1\" total=\"{numbers}\"/><uo:column id=\"5\" total=\"{kinds}\"/></uo:v></uo:structure></pchs>"
    ));
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn row_buttons_changes(enabled: bool) -> (String, String) {
    let v = if enabled { "true" } else { "false" };
    let mut elchs = String::from("<elchs>");
    for id in [38, 44, 40, 42, 46] {
        elchs.push_str(&format!(
            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:button enabled=\"{v}\"/></lf:elemcs>"
        ));
    }
    elchs.push_str("</elchs>");
    let mut hippo = String::from("<hippo><key/><pre>");
    for name in [
        "ФормаОткрытьВерсию",
        "ФормаСравнитьСПредыдущей",
        "ФормаСравнитьСТекущей",
        "ФормаСравнитьВерсии",
        "ФормаПерейтиНаВерсию",
    ] {
        hippo.push_str(&format!(
            "<hlfl:item name=\"{name}\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e enabled=\"{v}\"/></hlfl:elem></hlfl:item>"
        ));
    }
    hippo.push_str("</pre></hippo>");
    (elchs, hippo)
}

fn disable_filter_changes(enabled: bool) -> (String, String) {
    let v = if enabled { "true" } else { "false" };
    let elchs = format!(
        "<elchs><lf:elemcs type=\"3\" id=\"48\"><lf:button enabled=\"{v}\"/></lf:elemcs></elchs>"
    );
    let hippo = format!(
        "<hippo><key/><pre><hlfl:item name=\"ФормаОтключитьОтбор\"><hlfl:elem xsi:type=\"hlfl:Command\">\
<hlfl:e enabled=\"{v}\"/></hlfl:elem></hlfl:item></pre></hippo>"
    );
    (elchs, hippo)
}

const FLAG_HAS_FILTER: u64 = 1;
const FLAG_DISABLE_BTN: u64 = 2;
const FLAG_ROWS_ENABLED: u64 = 4;

pub(crate) fn call(
    app: &Application,
    ex: &mut Execution,
    opened: &Opened,
    text: &str,
    method: &str,
) -> Result<String, QueryError> {
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let raw = |n: roxmltree::Node<'_, '_>| doc.input_text()[n.range()].to_string();
    let data = child(root, "prms")
        .and_then(|p| child(p, "data"))
        .and_then(|d| d.children().find(|c| c.is_element()))
        .ok_or_else(|| QueryError::Unobserved("a call of the history without Данные".into()))?;
    let ty = data
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .unwrap_or("")
        .to_string();
    let (word, object, record) = object_of(&ty).ok_or_else(|| {
        QueryError::Unobserved(format!("the history of a value of the type {ty}"))
    })?;
    let cfg = &app.model().config;
    let value = super::query::typed_value(cfg, ex, data)?;
    let prm = child(root, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    let params: Vec<roxmltree::Node<'_, '_>> = prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .collect();
    let param_text = |i: usize| {
        params
            .get(i)
            .and_then(|p| p.text())
            .unwrap_or("")
            .to_string()
    };
    let mut pchs = "<pchs/>".to_string();
    let mut elchs = String::new();
    let mut hippo = String::new();
    let ret = match method {
        "ПолучитьНомерТекущейВерсии" => {
            let current = versions(ex, &value)?
                .first()
                .map(|v| v.number)
                .ok_or_else(|| {
                    QueryError::Unobserved("the current version of data without versions".into())
                })?;
            format!("<m:ret xsi:type=\"xs:decimal\">{current}</m:ret>")
        }
        "ПолучитьНомерПредыдущейВерсии" => {
            let of = param_text(0)
                .parse::<u64>()
                .map_err(|_| QueryError::Request("the number of a version".into()))?;
            let previous = versions(ex, &value)?
                .into_iter()
                .map(|v| v.number)
                .filter(|n| *n < of)
                .max()
                .ok_or_else(|| QueryError::Unobserved("the version before the first one".into()))?;
            format!("<m:ret xsi:type=\"xs:decimal\">{previous}</m:ret>")
        }
        "ПолучитьИмяФормыПоМетаданным" => {
            let mut t = String::new();
            escape(&format!("{word}.{object}.{}", param_text(0)), &mut t);
            format!("<m:ret xsi:type=\"xs:string\">{t}</m:ret>")
        }
        "ПолучитьИмяФормыПереходаНаВерсию" if !record => {
            let mut t = String::new();
            escape(&format!("{word}.{object}.ФормаОбъекта"), &mut t);
            format!("<m:ret xsi:type=\"xs:string\">{t}</m:ret>")
        }
        "ВыбратьВерсии" => {
            let client = child(root, "pchs").ok_or_else(|| {
                QueryError::Unobserved("ВыбратьВерсии without the cleared rows".into())
            })?;
            let attr = |n: roxmltree::Node<'_, '_>, a: &str| {
                n.attribute(a).and_then(|v| v.parse::<u64>().ok())
            };
            let structure = child(client, "structure").ok_or_else(|| {
                QueryError::Unobserved("ВыбратьВерсии without the cleared rows".into())
            })?;
            let parts: Vec<roxmltree::Node<'_, '_>> =
                structure.children().filter(|c| c.is_element()).collect();
            let [filter, rows] = parts.as_slice() else {
                return Err(QueryError::Unobserved(
                    "ВыбратьВерсии with other changes of the form".into(),
                ));
            };
            let cleared = child(*rows, "operations")
                .is_some_and(|o| o.children().any(|c| c.tag_name().name() == "clear"));
            let (Some(sin), Some(seq), Some(last)) = (
                attr(client, "sin"),
                attr(client, "seq"),
                attr(*rows, "lastId"),
            ) else {
                return Err(QueryError::Request("ВыбратьВерсии: the counters".into()));
            };
            if !cleared {
                return Err(QueryError::Unobserved(
                    "ВыбратьВерсии without the rows cleared by the client".into(),
                ));
            }
            let extra_keys = filter
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "Property")
                .filter(|p| {
                    let n = p.attribute("name").unwrap_or("");
                    !n.eq_ignore_ascii_case("Данные") && !n.eq_ignore_ascii_case("Data")
                })
                .count();
            let filter_val = super::query::typed_value(cfg, ex, *filter)?;
            let list = versions_with_filter(ex, &filter_val)?;
            let mut flags = opened.writes.get();
            if extra_keys > 0 {
                flags |= FLAG_HAS_FILTER;
            } else {
                flags &= !FLAG_HAS_FILTER;
            }
            let now_rows = !list.is_empty();
            let prev_rows = (flags & FLAG_ROWS_ENABLED) != 0;
            if prev_rows != now_rows {
                if now_rows {
                    flags |= FLAG_ROWS_ENABLED;
                } else {
                    flags &= !FLAG_ROWS_ENABLED;
                }
                let (e, h) = row_buttons_changes(now_rows);
                elchs = e;
                hippo = h;
            }
            opened.writes.set(flags);
            if !list.is_empty() {
                let mut p = String::new();
                write_versions_added(&mut p, &raw(*filter), &list, (sin, seq, last));
                pchs = p;
            }
            String::new()
        }
        "ОбновитьДоступностьОтключенияОтбора" => {
            let mut flags = opened.writes.get();
            let want = (flags & FLAG_HAS_FILTER) != 0;
            let have = (flags & FLAG_DISABLE_BTN) != 0;
            if want != have {
                if want {
                    flags |= FLAG_DISABLE_BTN;
                } else {
                    flags &= !FLAG_DISABLE_BTN;
                }
                opened.writes.set(flags);
                let (e, h) = disable_filter_changes(want);
                elchs = e;
                hippo = h;
            }
            String::new()
        }
        other => {
            return Err(QueryError::Unobserved(format!(
                "the method {other} of the history of the data"
            )));
        }
    };
    let mut out = String::from(PROLOG);
    out.push_str(&format!("<request {CALL_NS}>"));
    for tag in ["id", "fid", "fover"] {
        if let Some(n) = child(root, tag) {
            leaf(&mut out, tag, &[], n.text().unwrap_or(""));
        }
    }
    out.push_str(&format!(
        "<prm xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{method}\""
    ));
    if ret.is_empty() && params.is_empty() {
        out.push_str("/>");
    } else {
        out.push('>');
        out.push_str(&ret);
        for p in &params {
            out.push_str(&raw(*p));
        }
        out.push_str("</prm>");
    }
    out.push_str(&elchs);
    out.push_str(&pchs);
    if let Some(dd) = child(root, "dd") {
        out.push_str(&raw(dd));
    }
    out.push_str(&hippo);
    out.push_str("</request>");
    Ok(out)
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

pub(crate) fn write_versions(out: &mut String, versions: &[Version]) {
    let n = versions.len();
    let ids: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    out.push_str(&format!(
        "<uo:v count=\"{n}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"0\" ids=\"{}\">",
        n.saturating_sub(1),
        ids.join(" ")
    ));
    for (i, v) in versions.iter().enumerate() {
        out.push_str(&format!(
            "<uo:item index=\"{i}\" id=\"{i}\"><uo:v>{}</uo:v>",
            v.number
        ));
        str_val(out, &v.date);
        str_val(out, &v.user);
        str_val(out, &v.comment);
        out.push_str(&format!(
            "<uo:v>{}</uo:v><uo:v>Это приложение</uo:v><uo:v t=\"false\" ref=\"v8ui:{}\"/></uo:item>",
            v.kind,
            kind_picture(v.kind)
        ));
    }
    let numbers: u64 = versions.iter().map(|v| v.number).sum();
    let kinds: u64 = versions.iter().map(|v| u64::from(v.kind)).sum();
    out.push_str(&format!(
        "<uo:column id=\"1\" total=\"{numbers}\"/><uo:column id=\"5\" total=\"{kinds}\"/></uo:v>"
    ));
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    alt_id: &str,
    data: &Value,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let (ty, inner) = data_xml(body)?;
    let shown = presentation(app, ex, &ty, data)?;
    let title = format!("{shown} (История изменений)");
    let versions = versions(ex, data)?;
    let fid = uuid_of(format!("fid:{HISTORY_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "DataHistoryChangeHistoryRuForm", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("DataHistoryChangeHistoryRuForm: {e}")))?;
    let open_params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &open_params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let (word, object) = ty
        .strip_prefix("cfg:")
        .and_then(|t| t.split_once('.'))
        .ok_or_else(|| {
            QueryError::Unobserved(format!("the history of a value of the type {ty}"))
        })?;
    let (en, ru) = match word {
        "CatalogRef" => ("Catalog", "Справочник"),
        "DocumentRef" => ("Document", "Документ"),
        "InformationRegisterRecordKey" => ("InformationRegister", "РегистрСведений"),
        _ => {
            return Err(QueryError::Unobserved(format!(
                "the history of a value of the type {ty}"
            )));
        }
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
    leaf(&mut out, "id", &[], HISTORY_FORM_ID);
    leaf(&mut out, "altId", &[], alt_id);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "DataHistoryChangeHistoryRuForm");
    leaf(&mut out, "name", &[], "DataHistoryChangeHistoryRuForm");
    leaf(
        &mut out,
        "name",
        &[],
        &format!("{en}.{object}.DataHistoryChangeHistoryForm"),
    );
    leaf(
        &mut out,
        "name",
        &[],
        &format!("{ru}.{object}.ФормаИсторииИзмененийИсторииДанных"),
    );
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/DataHistoryChangeHistoryRuForm.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("<methods><srvMtd>");
    for (tag, name, params) in [
        ("proc", "ПриСозданииНаСервере", Some(2)),
        ("proc", "ВыбратьВерсии", None),
        ("proc", "ОбновитьДоступностьОтключенияОтбора", None),
        ("func", "ПолучитьИмяФормыПереходаНаВерсию", None),
        ("func", "ПолучитьИмяФормыПоМетаданным", Some(1)),
        ("func", "ПолучитьНомерПредыдущейВерсии", Some(1)),
        ("func", "ПолучитьНомерТекущейВерсии", None),
        ("func", "ПолучитьПредставлениеДанных", Some(2)),
    ] {
        let p = params
            .map(|n| format!(" params=\"{n}\""))
            .unwrap_or_default();
        out.push_str(&format!(
            "<{tag} xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{name}\"{p}/>"
        ));
    }
    out.push_str(
        "</srvMtd><srvWOCMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"ЗаписатьКомментарий\" params=\"3\"/></srvWOCMtd></methods></moduleIds>",
    );
    out.push_str("<elchs><lf:elemcs type=\"3\" id=\"0\"><lf:main>");
    leaf(&mut out, "lf:title", &[], &title);
    out.push_str(
        "</lf:main></lf:elemcs><lf:elemcs type=\"3\" id=\"48\"><lf:button enabled=\"false\"/></lf:elemcs></elchs>",
    );
    out.push_str("<property id=\"1\"/><property id=\"2\"/>");
    out.push_str(COMMANDS);
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str(
        "<props><uo:v xsi:type=\"v8:Structure\"><v8:Property name=\"Данные\"><v8:Value xsi:type=\"",
    );
    escape(&ty, &mut out);
    out.push_str("\">");
    out.push_str(&inner);
    out.push_str("</v8:Value></v8:Property></uo:v>");
    write_versions(&mut out, &versions);
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"><uo:field id=\"0\" name=\"Данные\"><uo:type/></uo:field></uo:structure>\
</descriptions><type>parameters</type><data><uo:v xsi:type=\"",
    );
    escape(&ty, &mut out);
    out.push_str("\">");
    out.push_str(&inner);
    out.push_str("</uo:v></data></prms>");
    out.push_str("<cd><t id=\"3\"><ccn>universalCollection</ccn></t></cd><dd><m ce=\"3\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(
        "<wokey>DataHistoryChangeHistoryRuForm/Такси/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>",
    );
    out.push_str(
        "<hippo><key>26FBCD53D97E8891741AD02FF5C86674C300000000000000</key><pre><hlfl:item name=\"ФормаОтключитьОтбор\">\
<hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e enabled=\"false\"/></hlfl:elem></hlfl:item></pre><post>\
<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e>",
    );
    leaf(&mut out, "hlfl:title", &[], &title);
    out.push_str("</hlfl:e></hlfl:elem></hlfl:item></post></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let has_rows = !versions.is_empty();
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: None,
        fid,
        form_id: HISTORY_FORM_ID.into(),
        form,
        descr: history_descr().into(),
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(if has_rows { FLAG_ROWS_ENABLED } else { 0 }),
        added_lines: Default::default(),
        spec_items: spec.desc.items,
        created_base: None,
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (vec!["ПриСозданииНаСервере".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

fn history_descr() -> Descr {
    let field = |id: &str, name: &str, ty: FieldType| Field {
        id: id.into(),
        name: Some(name.into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Value(ty),
    };
    let text = || FieldType {
        ids: vec![STRING.into()],
        length: Some(0),
        ..FieldType::default()
    };
    let number = || FieldType {
        ids: vec![NUMBER.into()],
        ..FieldType::default()
    };
    Descr {
        structures: vec![
            Structure {
                name: "root".into(),
                fields: vec![
                    field("1", "Отбор", FieldType::default()),
                    Field {
                        id: "2".into(),
                        name: Some("Версии".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Object("root.Версии".into()),
                    },
                ],
            },
            Structure {
                name: "root.Версии.item".into(),
                fields: vec![
                    field("1", "НомерВерсии", number()),
                    field("2", "Дата", FieldType::default()),
                    field("3", "ИмяПользователя", text()),
                    field("4", "Комментарий", text()),
                    field("5", "ВидИзмененияДанных", number()),
                    field("6", "Узел", text()),
                    field("7", "КартинкаИзмененияДанных", FieldType::default()),
                ],
            },
        ],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

pub(crate) fn rows_picture(path: &str) -> Option<&'static [u8]> {
    let q = path.split_once('?')?.1;
    let has = |k: &str, v: &str| {
        q.split('&').any(|kv| {
            kv.split_once('=')
                .is_some_and(|(a, b)| a == k && b.eq_ignore_ascii_case(v))
        })
    };
    (has("form", HISTORY_FORM_ID)
        && has("field", "3:02023637-7868-4a5f-8576-835a76e0c9ba")
        && has("prop", "rowsPict"))
    .then_some(ROWS_PICTURE)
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
