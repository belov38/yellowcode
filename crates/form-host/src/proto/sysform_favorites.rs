use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

pub(crate) const FAVORITES_KEY: &str = "sysForm:FavoritesDlgNew";
const FAVORITES_UUID: &str = "5d3e0f72-94c8-4eab-a8fa-0ce9723cd4e1";
const FAVORITES_FORM_ID: &str = "urn:form:sys:5d3e0f72-94c8-4eab-a8fa-0ce9723cd4e1";
const FAV_MOD_CTX: &str = "urn:module:sysform:5d3e0f72-94c8-4eab-a8fa-0ce9723cd4e1@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const FAV_MOD_WOC: &str = "urn:module:sysform:5d3e0f72-94c8-4eab-a8fa-0ce9723cd4e1@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const FAVORITES_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Избранное</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<BaseFontVariant>Normal</BaseFontVariant>
<Customizable>false</Customizable>
<VerticalScroll>useIfNecessary</VerticalScroll>
<AutoCommandBar name="FormCommandBar" id="-1"><Autofill>false</Autofill></AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
</Events>
<ChildItems>
<UsualGroup name="Group1" id="32">
<HorizontalStretch>true</HorizontalStretch>
<Group>Horizontal</Group>
<VerticalAlign>Center</VerticalAlign>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="33"/>
<ChildItems>
<LabelDecoration name="FitDecoration" id="37">
<HorizontalStretch>true</HorizontalStretch>
<Font ref="style:LargeTextFont" bold="true" italic="false" underline="false" strikeout="false" kind="StyleItem"/>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Избранное</v8:content></v8:item></Title>
<ContextMenu name="FitDecorationContextMenu" id="38"/>
<ExtendedTooltip name="FitDecorationExtendedTooltip" id="39"/>
</LabelDecoration>
<UsualGroup name="Группа1" id="55">
<GroupHorizontalAlign>Right</GroupHorizontalAlign>
<Group>Horizontal</Group>
<Behavior>Usual</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Группа1РасширеннаяПодсказка" id="56"/>
<ChildItems>
<SearchStringAddition name="SearchString" id="59">
<AdditionSource><Item>Favs</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Search string</v8:content></v8:item></Title>
<ContextMenu name="SearchStringКонтекстноеМеню" id="60"/>
<ExtendedTooltip name="SearchStringРасширеннаяПодсказка" id="61"/>
</SearchStringAddition>
<PictureDecoration name="ImgClose" id="40">
<HorizontalStretch>false</HorizontalStretch>
<VerticalStretch>false</VerticalStretch>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Закрыть</v8:content></v8:item></ToolTip>
<Hyperlink>true</Hyperlink>
<Picture><xr:Ref>v8res://core/CloseMedium.zip</xr:Ref><xr:LoadTransparent>false</xr:LoadTransparent></Picture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="ImgCloseContextMenu" id="41"/>
<ExtendedTooltip name="ImgCloseExtendedTooltip" id="42"/>
<Events><Event name="Click">ImgCloseClick</Event></Events>
</PictureDecoration>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<LabelField name="UndoDelete" id="52">
<DataPath>UndoDelete</DataPath>
<TitleLocation>None</TitleLocation>
<HorizontalAlign>Right</HorizontalAlign>
<AutoMaxWidth>false</AutoMaxWidth>
<HorizontalStretch>true</HorizontalStretch>
<Hiperlink>true</Hiperlink>
<ContextMenu name="UndoDeleteContextMenu" id="53"/>
<ExtendedTooltip name="UndoDeleteExtendedTooltip" id="54"/>
<Events><Event name="Click">UndoDeleteClick</Event></Events>
</LabelField>
<Table name="Favs" id="8" layoutWidth="52">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<DefaultItem>true</DefaultItem>
<ChoiceMode>true</ChoiceMode>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Cell</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoInsertNewRow>true</AutoInsertNewRow>
<EnableStartDrag>true</EnableStartDrag>
<EnableDrag>true</EnableDrag>
<FileDragMode>AsFile</FileDragMode>
<DataPath>Favs</DataPath>
<BorderColor>web:White</BorderColor>
<CommandSet><ExcludedCommand>Add</ExcludedCommand><ExcludedCommand>CancelSearch</ExcludedCommand><ExcludedCommand>Choose</ExcludedCommand><ExcludedCommand>Copy</ExcludedCommand><ExcludedCommand>CopyToClipboard</ExcludedCommand><ExcludedCommand>EndEdit</ExcludedCommand><ExcludedCommand>Find</ExcludedCommand><ExcludedCommand>FindByCurrentValue</ExcludedCommand><ExcludedCommand>OutputList</ExcludedCommand><ExcludedCommand>SortListAsc</ExcludedCommand><ExcludedCommand>SortListDesc</ExcludedCommand></CommandSet>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<ContextMenu name="FavsContextMenu" id="9"/>
<AutoCommandBar name="FavsCommandBar" id="10"><Autofill>false</Autofill></AutoCommandBar>
<ExtendedTooltip name="FavsExtendedTooltip" id="11"/>
<SearchStringAddition name="FavsСтрокаПоиска" id="43"><AdditionSource><Item>Favs</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="FavsСтрокаПоискаКонтекстноеМеню" id="44"/><ExtendedTooltip name="FavsСтрокаПоискаРасширеннаяПодсказка" id="45"/></SearchStringAddition>
<ViewStatusAddition name="FavsСостояниеПросмотра" id="46"><AdditionSource><Item>Favs</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="FavsСостояниеПросмотраКонтекстноеМеню" id="47"/><ExtendedTooltip name="FavsСостояниеПросмотраРасширеннаяПодсказка" id="48"/></ViewStatusAddition>
<SearchControlAddition name="FavsУправлениеПоиском" id="49"><AdditionSource><Item>Favs</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="FavsУправлениеПоискомКонтекстноеМеню" id="50"/><ExtendedTooltip name="FavsУправлениеПоискомРасширеннаяПодсказка" id="51"/></SearchControlAddition>
<Events>
<Event name="Selection">ListSelection</Event>
<Event name="BeforeAddRow">FavsBeforeAddRow</Event>
<Event name="BeforeDeleteRow">FavsBeforeDeleteRow</Event>
<Event name="AfterDeleteRow">FavsAfterDeleteRow</Event>
</Events>
<ChildItems>
<PictureField name="FavsPictDrl" id="29">
<DataPath>Favs.PictDrlColumn</DataPath>
<ReadOnly>true</ReadOnly>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>1</v8:content></v8:item></Title>
<EditMode>EnterOnInput</EditMode>
<CellHyperlink>true</CellHyperlink>
<AutoEditMode>true</AutoEditMode>
<CellHyperlinkRepresentation>Show</CellHyperlinkRepresentation>
<CellHyperlinkDisplayVariant>Always</CellHyperlinkDisplayVariant>
<Width>1</Width>
<HorizontalStretch>false</HorizontalStretch>
<Hyperlink>true</Hyperlink>
<ValuesPicture><xr:Abs>ValuesPicture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></ValuesPicture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="FavsPictDrlContextMenu" id="30"/>
<ExtendedTooltip name="FavsPictDrlExtendedTooltip" id="31"/>
</PictureField>
<InputField name="FavsText" id="12">
<DataPath>Favs.TextColumn</DataPath>
<CellHyperlink>true</CellHyperlink>
<CellHyperlinkRepresentation>Show</CellHyperlinkRepresentation>
<CellHyperlinkDisplayVariant>Always</CellHyperlinkDisplayVariant>
<ContextMenu name="FavsTextContextMenu" id="13"/>
<ExtendedTooltip name="FavsTextExtendedTooltip" id="14"/>
</InputField>
<PictureField name="FavsPictEdt" id="23">
<DataPath>Favs.PictEdtColumn</DataPath>
<ReadOnly>true</ReadOnly>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>2</v8:content></v8:item></Title>
<EditMode>EnterOnInput</EditMode>
<CellHyperlink>true</CellHyperlink>
<AutoEditMode>true</AutoEditMode>
<CellHyperlinkRepresentation>Show</CellHyperlinkRepresentation>
<CellHyperlinkDisplayVariant>Always</CellHyperlinkDisplayVariant>
<Width>1</Width>
<HorizontalStretch>false</HorizontalStretch>
<Hyperlink>true</Hyperlink>
<ValuesPicture><xr:Abs>ValuesPicture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></ValuesPicture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="FavsPictEdtContextMenu" id="24"/>
<ExtendedTooltip name="FavsPictEdtExtendedTooltip" id="25"/>
</PictureField>
<PictureField name="FavsPictDel" id="26">
<DataPath>Favs.PictDelColumn</DataPath>
<ReadOnly>true</ReadOnly>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>3</v8:content></v8:item></Title>
<EditMode>EnterOnInput</EditMode>
<CellHyperlink>true</CellHyperlink>
<AutoEditMode>true</AutoEditMode>
<CellHyperlinkRepresentation>Show</CellHyperlinkRepresentation>
<CellHyperlinkDisplayVariant>Always</CellHyperlinkDisplayVariant>
<Width>1</Width>
<HorizontalStretch>false</HorizontalStretch>
<Hyperlink>true</Hyperlink>
<ValuesPicture><xr:Abs>ValuesPicture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></ValuesPicture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="FavsPictDelContextMenu" id="27"/>
<ExtendedTooltip name="FavsPictDelExtendedTooltip" id="28"/>
</PictureField>
</ChildItems>
</Table>
</ChildItems>
<Attributes>
<Attribute name="Favs" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Favs</v8:content></v8:item></Title><Type><v8:Type>v8:ValueTable</v8:Type></Type><SavedData>true</SavedData><Columns>
<Column name="TextColumn" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Text column</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="URLColumn" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>URLColumn</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="OrigTextColumn" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Orig text column</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="OrigPresColumn" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Orig pres column</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="DarlingColumn" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Darling column</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="PictEdtColumn" id="6"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Pict edt column</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="PictDelColumn" id="7"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Pict del column</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="PictDrlColumn" id="8"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Pict drl column</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Column>
<Column name="VisibleColumn" id="9"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Visible column</v8:content></v8:item></Title><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
</Columns></Attribute>
<Attribute name="SearchString" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Search string</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="SearchText" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Search text</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="UndoDelete" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Undo delete</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<ConditionalAppearance>
<dcsset:item><dcsset:selection><dcsset:item><dcsset:field>FavsText</dcsset:field></dcsset:item></dcsset:selection><dcsset:filter><dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:left xsi:type="dcscor:Field">Favs.DarlingColumn</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type="xs:boolean">true</dcsset:right></dcsset:item></dcsset:filter><dcsset:appearance><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>Шрифт</dcscor:parameter><dcscor:value xsi:type="v8ui:Font" ref="style:NormalTextFont" bold="true" italic="false" underline="false" strikeout="false" kind="StyleItem"/></dcscor:item></dcsset:appearance></dcsset:item>
</ConditionalAppearance>
</Attributes>
</Form>"#;

pub(crate) const FAVORITES: super::pform::PlatformForm = super::pform::PlatformForm {
    key: FAVORITES_KEY,
    uuid: FAVORITES_UUID,
    name: "FavoritesDlgNew",
    form_xml: FAVORITES_FORM_XML,
    last_id: 76,
    collections_first: true,
    row_actions: false,
};

const FAVORITES_SERVER_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="Favs" id="1"><Type><v8:Type>v8:ValueTable</v8:Type></Type></Attribute>
<Attribute name="SearchString" id="2"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="SearchText" id="4"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="UndoDelete" id="5"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const FAV_CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Var Removed, RemovedAt;\r\n\
\r\n\
&AtClient\r\n\
Procedure HideUndo()\r\n\
\tUndoDelete = \"\";\r\n\
\tItems.UndoDelete.Enabled = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tHideUndo();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ListSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tIf Field = Items.FavsText Then\r\n\
\t\tStandardProcessing = False;\r\n\
\t\tLink = Item.CurrentData.URLColumn;\r\n\
\t\tClose();\r\n\
\t\tGotoURL(Link);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FavsBeforeAddRow(Item, Cancel, Clone, Parent, IsFolder, Parameter)\r\n\
\tCancel = True;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FavsBeforeDeleteRow(Item, Cancel)\r\n\
\tRow = Item.CurrentData;\r\n\
\tRemoved = New Structure(\"TextColumn, URLColumn, OrigTextColumn, OrigPresColumn, DarlingColumn, PictEdtColumn, \
PictDelColumn, PictDrlColumn, VisibleColumn\");\r\n\
\tFillPropertyValues(Removed, Row);\r\n\
\tRemovedAt = Favs.IndexOf(Row);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FavsAfterDeleteRow(Item)\r\n\
\tIf Removed <> Undefined Then\r\n\
\t\tUndoDelete = NStr(\"ru = 'Отменить удаление'; en = 'Undo delete'\") + \" \"\"\" + Removed.TextColumn + \"\"\"\";\r\n\
\t\tItems.UndoDelete.Enabled = True;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ImgCloseClick(Item)\r\n\
\tClose();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure UndoDeleteClick(Item, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tIf Removed = Undefined Then\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tRow = Favs.Insert(Min(RemovedAt, Favs.Count()));\r\n\
\tFillPropertyValues(Row, Removed);\r\n\
\tItems.Favs.CurrentRow = Row.GetID();\r\n\
\tRemoved = Undefined;\r\n\
\tHideUndo();\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

pub(crate) fn is_favorites_key(key: &str) -> bool {
    key == FAVORITES_KEY || key.eq_ignore_ascii_case(FAVORITES_FORM_ID)
}

fn head(out: &mut String) {
    out.push_str(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:uo=\"{NS_UO}\" xmlns:v8=\"{NS_V8}\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\">"
    ));
}

fn field(id: &str, name: &str, ty: FieldType) -> Field {
    Field {
        id: id.into(),
        name: Some(name.into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Value(ty),
    }
}

fn text() -> FieldType {
    FieldType {
        ids: vec![STRING.into()],
        length: Some(0),
        ..FieldType::default()
    }
}

fn one(id: &str) -> FieldType {
    FieldType {
        ids: vec![id.into()],
        ..FieldType::default()
    }
}

fn favorites_descr() -> Descr {
    Descr {
        structures: vec![
            Structure {
                name: "root".into(),
                fields: vec![
                    Field {
                        id: "1".into(),
                        name: Some("Favs".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Object("root.Favs".into()),
                    },
                    field("2", "SearchString", text()),
                    field("4", "SearchText", text()),
                    field("5", "UndoDelete", text()),
                ],
            },
            Structure {
                name: "root.Favs.item".into(),
                fields: vec![
                    field("1", "TextColumn", text()),
                    field("2", "URLColumn", text()),
                    field("3", "OrigTextColumn", text()),
                    field("4", "OrigPresColumn", text()),
                    field("5", "DarlingColumn", one(BOOLEAN)),
                    field("6", "PictEdtColumn", one(BOOLEAN)),
                    field("7", "PictDelColumn", one(BOOLEAN)),
                    field(
                        "8",
                        "PictDrlColumn",
                        FieldType {
                            number: Some((10, 0, false)),
                            ..one(NUMBER)
                        },
                    ),
                    field("9", "VisibleColumn", one(BOOLEAN)),
                ],
            },
        ],
        collections: vec![super::descr::Collection {
            name: "root.Favs".into(),
            item: "root.Favs.item".into(),
            line_no: None,
        }],
        trees: Vec::new(),
        modes: Default::default(),
    }
}

fn opened(
    fid: String,
    form_id: &str,
    form: crate::open::ServerForm,
    descr: Descr,
    spec: FormSpec,
    opening_ce: i32,
    methods: Vec<String>,
) -> Opened {
    Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(opening_ce),
        fid,
        form_id: form_id.into(),
        form,
        descr: descr.into(),
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        spec_items: spec.desc.items,
        created_base: None,
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (methods, Vec::new()),
        properties: Vec::new(),
        added_lines: Default::default(),
    }
}

pub(crate) fn open_favorites(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{FAVORITES_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, FAVORITES.name, FAVORITES_SERVER_XML)
        .map_err(|e| QueryError::Unobserved(format!("{FAVORITES_KEY}: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let descr = favorites_descr();
    let mut out = String::new();
    head(&mut out);
    leaf(&mut out, "id", &[], FAVORITES_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FAVORITES.name);
    leaf(&mut out, "name", &[], FAVORITES.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/FavoritesDlgNew.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], FAV_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], FAV_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods/></moduleIds><property id=\"1\" storedData=\"true\"/><property id=\"2\"/><property id=\"4\"/>\
<property id=\"5\"/>",
    );
    let offset = super::query::session_offset(ex);
    out.push_str(&super::appearance::opening_part(
        FAVORITES_FORM_XML,
        &descr,
        offset,
        &|_| None,
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str(
        "<props><uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/><uo:v/><uo:v/>\
<uo:v/></props>",
    );
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<cd><t id=\"8\"><ccn>clientFavoritesTable</ccn></t></cd><dd><m ce=\"8\" fsff=\"true\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>FavoritesDlgNew/Такси/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    Ok((
        out,
        opened(fid, FAVORITES_FORM_ID, form, descr, spec, 8, Vec::new()),
    ))
}

pub(crate) const ADD_LIST_KEY: &str = "sysForm:AddToFavsListForm";
const ADD_LIST_UUID: &str = "731d8d38-51e3-41d9-972b-8e50706e57b1";
const ADD_LIST_FORM_ID: &str = "urn:form:sys:731d8d38-51e3-41d9-972b-8e50706e57b1";
const ADD_MOD_CTX: &str = "urn:module:sysform:731d8d38-51e3-41d9-972b-8e50706e57b1@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const ADD_MOD_WOC: &str = "urn:module:sysform:731d8d38-51e3-41d9-972b-8e50706e57b1@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const ADD_LIST_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21" rootLast="true">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Добавление в избранное</v8:content></v8:item></Title>
<Width>43</Width>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<EnterKeyBehavior>DefaultButton</EnterKeyBehavior>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="btnHelp" id="21"><Type>CommandBarButton</Type><Representation>Picture</Representation><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><ShapeRepresentation>WhenActive</ShapeRepresentation><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="btnHelpExtendedTooltip" id="22"/></Button>
<Button name="btnAddToFavorites" id="19"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><CommandName>Form.Command.AddUrlToFavorites</CommandName><ButtonImportance>Main</ButtonImportance><ExtendedTooltip name="btnAddToFavoritesExtendedTooltip" id="20"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreate</Event>
</Events>
<ChildItems>
<UsualGroup name="Group1" id="25">
<Group>Vertical</Group>
<Behavior>Auto</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="26"/>
<ChildItems>
<RadioButtonField name="URLSelector" id="1">
<DataPath>URLSelector</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выберите вид ссылки</v8:content></v8:item></Title>
<RadioButtonType>RadioButtons</RadioButtonType>
<ColumnsCount>1</ColumnsCount>
<ChoiceList><xr:Item><xr:Presentation/><xr:CheckState>0</xr:CheckState><xr:Value xsi:type="FormChoiceListDesTimeValue"><Presentation/><Value xsi:type="xs:decimal">0</Value></xr:Value></xr:Item></ChoiceList>
<ContextMenu name="URLSelectorКонтекстноеМеню" id="2"/>
<ExtendedTooltip name="URLSelectorРасширеннаяПодсказка" id="3"/>
<Events><Event name="OnChange">URLSelectorOnChange</Event></Events>
</RadioButtonField>
<InputField name="URLPresentation" id="9">
<DataPath>URLPresentation</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Введите имя ссылки</v8:content></v8:item></Title>
<WarningOnEditRepresentation>DontShow</WarningOnEditRepresentation>
<AutoMaxWidth>false</AutoMaxWidth>
<ChooseType>false</ChooseType>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="URLPresentationContextMenu" id="10"/>
<ExtendedTooltip name="URLPresentationExtendedTooltip" id="11"/>
<Events><Event name="OnChange">URLPresentationOnChange</Event></Events>
</InputField>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="CurrentNavPointContent" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ссылка</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="URLList" id="3"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns>
<Column name="Key" id="1"><Type/></Column>
<Column name="Presentation" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="AskUserPresentation" id="3"><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="URL" id="4"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
</Columns></Attribute>
<Attribute name="URLPresentation" id="4"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Имя ссылки</v8:content></v8:item></Title><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="URLSelector" id="5"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вид ссылки</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>0</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
</Attributes>
<Commands>
<Command name="AddUrlToFavorites" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>&amp;Добавить в избранное</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Добавить ссылку в Избранное</v8:content></v8:item></ToolTip><Action>AddUrlToFavorites</Action><CurrentRowUse>DontUse</CurrentRowUse><ActionPurpose>Finish</ActionPurpose></Command>
</Commands>
</Form>"#;

pub(crate) const ADD_LIST: super::pform::PlatformForm = super::pform::PlatformForm {
    key: ADD_LIST_KEY,
    uuid: ADD_LIST_UUID,
    name: "AddToFavsListForm",
    form_xml: ADD_LIST_FORM_XML,
    last_id: 28,
    collections_first: true,
    row_actions: false,
};

const ADD_LIST_SERVER_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="CurrentNavPointContent" id="2"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="URLList" id="3"><Type><v8:Type>v8:ValueTable</v8:Type></Type></Attribute>
<Attribute name="URLPresentation" id="4"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="URLSelector" id="5"><Type><v8:Type>xs:decimal</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const ADD_CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Var Helper;\r\n\
\r\n\
&AtClient\r\n\
Procedure Init(Ext)\r\n\
\tHelper = Ext;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Function Chosen()\r\n\
\tFor Each Row In URLList Do\r\n\
\t\tIf Row.Key = URLSelector Then\r\n\
\t\t\tReturn Row;\r\n\
\t\tEndIf;\r\n\
\tEndDo;\r\n\
\tReturn URLList[0];\r\n\
EndFunction\r\n\
\r\n\
&AtClient\r\n\
Procedure ShowChosen()\r\n\
\tRow = Chosen();\r\n\
\tURLPresentation = Row.Presentation;\r\n\
\tItems.URLPresentation.Visible = Row.AskUserPresentation;\r\n\
\tIf Row.URL <> \"\" Then\r\n\
\t\tCurrentNavPointContent = Row.URL;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tIf URLList.Count() < 2 Then\r\n\
\t\tCancel = True;\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tShowChosen();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure URLSelectorOnChange(Item)\r\n\
\tShowChosen();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure URLPresentationOnChange(Item)\r\n\
\tRow = Chosen();\r\n\
\tRow.Presentation = URLPresentation;\r\n\
\tIf Row.URL <> \"\" And Row.AskUserPresentation Then\r\n\
\t\tHelper.SetURLExtdataPresentation(Row.URL, URLPresentation);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure AddUrlToFavorites(Command)\r\n\
\tRow = Chosen();\r\n\
\tIf Row.URL = \"\" Then\r\n\
\t\tRow.URL = Helper.GetURLByKey(Row.Key, URLPresentation);\r\n\
\tEndIf;\r\n\
\tCurrentNavPointContent = Row.URL;\r\n\
\tHelper.AddUrlToFavorites(Row.URL, URLPresentation);\r\n\
\tClose(1);\r\n\
EndProcedure\r\n";

pub(crate) fn is_add_list_key(key: &str) -> bool {
    key == ADD_LIST_KEY || key.eq_ignore_ascii_case(ADD_LIST_FORM_ID)
}

struct Kind {
    key: String,
    presentation: String,
    ask: bool,
}

fn kinds(body: &[u8]) -> Result<Vec<Kind>, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let prms = doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "prms")
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "prm");
    let mut out = None;
    for p in prms {
        let child = |name: &str| p.children().find(|n| n.tag_name().name() == name);
        let name = child("name").and_then(|n| n.text()).unwrap_or("");
        if name != "URLList" {
            return Err(QueryError::Unobserved(format!(
                "the parameter {name} of the form {ADD_LIST_KEY}"
            )));
        }
        let val = child("val").ok_or_else(|| {
            QueryError::Unobserved(format!("URLList without a value in {ADD_LIST_KEY}"))
        })?;
        if !val
            .attribute((NS_XSI, "type"))
            .is_some_and(|t| t.ends_with("ValueListType"))
        {
            return Err(QueryError::Unobserved(format!(
                "URLList that is not a value list in {ADD_LIST_KEY}"
            )));
        }
        let mut list = Vec::new();
        for item in val.children().filter(|n| n.tag_name().name() == "item") {
            let get = |name: &str| item.children().find(|n| n.tag_name().name() == name);
            let value = get("value").ok_or_else(|| {
                QueryError::Unobserved(format!(
                    "an item of URLList without a value in {ADD_LIST_KEY}"
                ))
            })?;
            let number = value
                .attribute((NS_XSI, "type"))
                .is_some_and(|t| t.ends_with(":decimal"))
                .then(|| value.text().unwrap_or("").trim().to_string())
                .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
            let Some(key) = number else {
                return Err(QueryError::Unobserved(format!(
                    "an item of URLList that is not a number in {ADD_LIST_KEY}"
                )));
            };
            list.push(Kind {
                key,
                presentation: get("presentation")
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .to_string(),
                ask: get("checkState").and_then(|n| n.text()) == Some("1"),
            });
        }
        out = Some(list);
    }
    match out {
        Some(list) if !list.is_empty() => Ok(list),
        _ => Err(QueryError::Unobserved(format!(
            "the form {ADD_LIST_KEY} without the kinds of the link"
        ))),
    }
}

pub(crate) fn check_add_list(body: &[u8]) -> Result<(), QueryError> {
    kinds(body).map(|_| ())
}

fn add_list_descr() -> Descr {
    Descr {
        structures: vec![
            Structure {
                name: "root.URLList.item".into(),
                fields: vec![
                    field("1", "Key", FieldType::default()),
                    field("2", "Presentation", text()),
                    field("3", "AskUserPresentation", one(BOOLEAN)),
                    field("4", "URL", text()),
                ],
            },
            Structure {
                name: "root".into(),
                fields: vec![
                    field("2", "CurrentNavPointContent", text()),
                    Field {
                        id: "3".into(),
                        name: Some("URLList".into()),
                        name_ru: None,
                        read_only: false,
                        ty: FieldKind::Object("root.URLList".into()),
                    },
                    field("4", "URLPresentation", text()),
                    field(
                        "5",
                        "URLSelector",
                        FieldType {
                            number: Some((0, 0, false)),
                            ..one(NUMBER)
                        },
                    ),
                ],
            },
        ],
        collections: vec![super::descr::Collection {
            name: "root.URLList".into(),
            item: "root.URLList.item".into(),
            line_no: None,
        }],
        trees: Vec::new(),
        modes: Default::default(),
    }
}

fn layout_key(fid: &str) -> String {
    super::customize::delta_key(&uuid_of(format!("hippo:{fid}").as_bytes()), 1)
}

pub(crate) fn open_add_list(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let kinds = kinds(body)?;
    let fid = uuid_of(format!("fid:{ADD_LIST_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, ADD_LIST.name, ADD_LIST_SERVER_XML)
        .map_err(|e| QueryError::Unobserved(format!("{ADD_LIST_KEY}: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let mut out = String::new();
    head(&mut out);
    leaf(&mut out, "id", &[], ADD_LIST_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], ADD_LIST.name);
    leaf(&mut out, "name", &[], ADD_LIST.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/AddToFavsListDlg.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], ADD_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], ADD_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    let proc = |name: &str, params: &str| {
        format!(
            "<proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{name}\"{params}/>"
        )
    };
    out.push_str(&format!(
        "<methods><srvMtd>{}{}{}</srvMtd></methods></moduleIds>",
        proc("InitURLSelector", ""),
        proc("InitURLList", ""),
        proc("OnCreate", " params=\"2\"")
    ));
    out.push_str(&format!(
        "<elchs><lf:elemcs type=\"3\" id=\"1\"><lf:field><lf:radioData><lf:valList><v8:valueType/>\
<v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
        kinds.len()
    ));
    for (i, k) in kinds.iter().enumerate() {
        out.push_str("<v8:item><v8:value xsi:type=\"xs:decimal\">");
        escape(&k.key, &mut out);
        out.push_str("</v8:value><v8:presentation>");
        escape(&k.presentation, &mut out);
        out.push_str("</v8:presentation>");
        if k.ask {
            out.push_str("<v8:checkState>1</v8:checkState>");
        }
        out.push_str(&format!(
            "<v8:id xsi:type=\"xs:decimal\">{}</v8:id></v8:item>",
            i + 1
        ));
    }
    out.push_str("</lf:valList></lf:radioData></lf:field></lf:elemcs></elchs>");
    for id in 2..=5 {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    out.push_str(&format!(
        "<command id=\"1:{COMMANDS}\" name=\"AddUrlToFavorites\" currentRowUse=\"DontUse\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"AddUrlToFavorites\" callType=\"Before\"/></lf:handlers></command>"
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    let ids: Vec<String> = (0..kinds.len()).map(|i| i.to_string()).collect();
    out.push_str(&format!(
        "<props><uo:v/><uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"true\" firstAddedLine=\"-1\" ids=\"{}\">",
        kinds.len(),
        kinds.len() - 1,
        ids.join(" ")
    ));
    for (i, k) in kinds.iter().enumerate() {
        out.push_str(&format!(
            "<uo:item index=\"{i}\" id=\"{i}\"><uo:v xsi:type=\"xs:decimal\">"
        ));
        escape(&k.key, &mut out);
        out.push_str("</uo:v>");
        if k.presentation.is_empty() {
            out.push_str("<uo:v/>");
        } else {
            out.push_str("<uo:v>");
            escape(&k.presentation, &mut out);
            out.push_str("</uo:v>");
        }
        out.push_str(&format!("<uo:v>{}</uo:v><uo:v/></uo:item>", k.ask));
    }
    out.push_str("</uo:v><uo:v/><uo:v>");
    escape(&kinds[0].key, &mut out);
    out.push_str("</uo:v></props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m ce=\"1\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>AddToFavsListForm/Такси/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>");
    out.push_str("<hippo>");
    leaf(&mut out, "key", &[], &layout_key(&fid));
    out.push_str(
        "<pre><hlfl:item name=\"URLSelector\"><hlfl:elem xsi:type=\"hlfl:RadioGroup\"><hlfl:titles>",
    );
    for k in &kinds {
        out.push_str("<hlfl:item>");
        escape(&k.presentation, &mut out);
        out.push_str("</hlfl:item>");
    }
    out.push_str("</hlfl:titles></hlfl:elem></hlfl:item></pre></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    Ok((
        out,
        opened(
            fid,
            ADD_LIST_FORM_ID,
            form,
            add_list_descr(),
            spec,
            1,
            vec![
                "InitURLSelector".into(),
                "InitURLList".into(),
                "OnCreate".into(),
            ],
        ),
    ))
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(FAV_MOD_CTX) {
        Some(FAV_CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(ADD_MOD_CTX) {
        Some(ADD_CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(FAV_MOD_WOC) || base.eq_ignore_ascii_case(ADD_MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else {
        None
    }
}

const PICT_DRL: &[u8] = include_bytes!("sysform_favorites/pict_29.png");
const PICT_EDT: &[u8] = include_bytes!("sysform_favorites/pict_23.png");
const PICT_DEL: &[u8] = include_bytes!("sysform_favorites/pict_26.png");

pub(crate) fn picture(path: &str) -> Option<&'static [u8]> {
    let q = path.split_once('?')?.1;
    let get = |k: &str| {
        q.split('&')
            .find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, b)| b))
    };
    let field = get("field")?.split_once(':')?;
    if !(get("form")?.eq_ignore_ascii_case(FAVORITES_FORM_ID)
        && get("prop")? == "pict"
        && field
            .1
            .eq_ignore_ascii_case("02023637-7868-4a5f-8576-835a76e0c9ba"))
    {
        return None;
    }
    match field.0 {
        "29" => Some(PICT_DRL),
        "23" => Some(PICT_EDT),
        "26" => Some(PICT_DEL),
        _ => None,
    }
}
