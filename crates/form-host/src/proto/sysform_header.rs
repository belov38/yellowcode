use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{
    BOOLEAN, DATE, Descr, Field, FieldKind, FieldType, NUMBER, PICTURE, STRING, Structure,
};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, leaf};

pub(crate) const NOTIFICATIONS_KEY: &str = "sysForm:NotificationsDlgNew";
const NOTIFICATIONS_UUID: &str = "dfc4ed67-6894-44bd-9fba-89b64bd20bcb";
const NOTIFICATIONS_FORM_ID: &str = "urn:form:sys:dfc4ed67-6894-44bd-9fba-89b64bd20bcb";
const NTF_MOD_CTX: &str = "urn:module:sysform:dfc4ed67-6894-44bd-9fba-89b64bd20bcb@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const NTF_MOD_WOC: &str = "urn:module:sysform:dfc4ed67-6894-44bd-9fba-89b64bd20bcb@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

const NOTIFICATIONS_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21" rootLast="true">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Оповещения</v8:content></v8:item></Title>
<ShowTitle>false</ShowTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<BaseFontVariant>Normal</BaseFontVariant>
<VerticalScroll>useIfNecessary</VerticalScroll>
<Customizable>false</Customizable>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<UsualGroup name="Group1" id="21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group1</v8:content></v8:item></Title>
<Height>2</Height>
<Group>Vertical</Group>
<VerticalAlign>Center</VerticalAlign>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="22"/>
<ChildItems>
<UsualGroup name="Group2" id="71">
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group2ExtendedTooltip" id="72"/>
<ChildItems>
<LabelDecoration name="FitDecoration" id="23">
<HorizontalStretch>true</HorizontalStretch>
<AutoMaxWidth>false</AutoMaxWidth>
<AutoMaxHeight>false</AutoMaxHeight>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Оповещения</v8:content></v8:item></Title>
<Font ref="style:LargeTextFont" bold="true" italic="false" underline="false" strikeout="false" kind="StyleItem"/>
<ContextMenu name="FitDecorationКонтекстноеМеню" id="24"/>
<ExtendedTooltip name="FitDecorationРасширеннаяПодсказка" id="25"/>
</LabelDecoration>
<PictureDecoration name="ImgClose" id="33">
<HorizontalStretch>false</HorizontalStretch>
<VerticalStretch>false</VerticalStretch>
<GroupHorizontalAlign>Right</GroupHorizontalAlign>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Закрыть</v8:content></v8:item></ToolTip>
<Hyperlink>true</Hyperlink>
<Picture><xr:Ref>v8res://core/CloseMedium.zip</xr:Ref><xr:LoadTransparent>false</xr:LoadTransparent></Picture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="ImgCloseContextMenu" id="34"/>
<ExtendedTooltip name="ImgCloseExtendedTooltip" id="35"/>
<Events><Event name="Click">ImgCloseClick</Event></Events>
</PictureDecoration>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<CommandBar name="Group3" id="85">
<HorizontalLocation>Right</HorizontalLocation>
<ExtendedTooltip name="Group3ExtendedTooltip" id="86"/>
<ChildItems>
<Button name="FormShowECSCommand" id="87"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><ShapeRepresentation>None</ShapeRepresentation><CommandName>Form.Command.ShowECSCommand</CommandName><Picture><xr:Ref>StdPicture.Conversations</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture><ButtonImportance>Supplementary</ButtonImportance><ExtendedTooltip name="FormShowECSCommandExtendedTooltip" id="88"/></Button>
<Button name="FormDeleteAllCommand" id="89"><Type>CommandBarButton</Type><ShapeRepresentation>None</ShapeRepresentation><CommandName>Form.Command.DeleteAllCommand</CommandName><ButtonImportance>Supplementary</ButtonImportance><ExtendedTooltip name="FormDeleteAllCommandExtendedTooltip" id="90"/></Button>
</ChildItems>
</CommandBar>
<Table name="NtfList" id="1">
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
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<FileDragMode>AsFile</FileDragMode>
<DataPath>NtfList</DataPath>
<BorderColor>web:White</BorderColor>
<CommandSet><ExcludedCommand>Add</ExcludedCommand><ExcludedCommand>CancelSearch</ExcludedCommand><ExcludedCommand>Change</ExcludedCommand><ExcludedCommand>Choose</ExcludedCommand><ExcludedCommand>Copy</ExcludedCommand><ExcludedCommand>CopyToClipboard</ExcludedCommand><ExcludedCommand>Delete</ExcludedCommand><ExcludedCommand>EndEdit</ExcludedCommand><ExcludedCommand>Find</ExcludedCommand><ExcludedCommand>FindByCurrentValue</ExcludedCommand><ExcludedCommand>MoveDown</ExcludedCommand><ExcludedCommand>MoveUp</ExcludedCommand><ExcludedCommand>OutputList</ExcludedCommand><ExcludedCommand>SortListAsc</ExcludedCommand><ExcludedCommand>SortListDesc</ExcludedCommand></CommandSet>
<ContextMenu name="NtfListContextMenu" id="2"><Autofill>false</Autofill></ContextMenu>
<AutoCommandBar name="NtfListCommandBar" id="3"/>
<ExtendedTooltip name="NtfListExtendedTooltip" id="4"/>
<SearchStringAddition name="NtfListSearchString" id="36"><AdditionSource><Item>NtfList</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="NtfListSearchStringContextMenu" id="37"/><ExtendedTooltip name="NtfListSearchStringExtendedTooltip" id="38"/></SearchStringAddition>
<ViewStatusAddition name="NtfListViewStatus" id="39"><AdditionSource><Item>NtfList</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="NtfListViewStatusContextMenu" id="40"/><ExtendedTooltip name="NtfListViewStatusExtendedTooltip" id="41"/></ViewStatusAddition>
<SearchControlAddition name="NtfListSearchControl" id="42"><AdditionSource><Item>NtfList</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="NtfListSearchControlContextMenu" id="43"/><ExtendedTooltip name="NtfListSearchControlExtendedTooltip" id="44"/></SearchControlAddition>
<Events>
<Event name="Selection">NtfListSelection</Event>
<Event name="OnChange">NtfListOnChange</Event>
</Events>
<ChildItems>
<ColumnGroup name="NtfListGroup4" id="76">
<ExtendedTooltip name="NtfListGroup4ExtendedTooltip" id="77"/>
<ChildItems>
<ColumnGroup name="NtfListGroup1" id="56">
<Group>Horizontal</Group>
<ExtendedTooltip name="NtfListGroup1ExtendedTooltip" id="57"/>
<ChildItems>
<PictureField name="NtfListPict" id="26">
<DataPath>NtfList.Pict</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ReadOnly>true</ReadOnly>
<CellHyperlink>true</CellHyperlink>
<ShowInFooter>false</ShowInFooter>
<HorizontalAlign>Center</HorizontalAlign>
<HeaderHorizontalAlign>Center</HeaderHorizontalAlign>
<Width>6</Width>
<HorizontalStretch>false</HorizontalStretch>
<VerticalStretch>false</VerticalStretch>
<PictureSize>AutoSize</PictureSize>
<Hyperlink>true</Hyperlink>
<Border width="1"><v8ui:style xsi:type="v8ui:ControlBorderType">WithoutBorder</v8ui:style></Border>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="NtfListPictContextMenu" id="27"/>
<ExtendedTooltip name="NtfListPictExtendedTooltip" id="28"/>
</PictureField>
<ColumnGroup name="NtfListGroup3" id="83">
<ExtendedTooltip name="NtfListGroup3ExtendedTooltip" id="84"/>
<ChildItems>
<InputField name="NtfListBody" id="66">
<DataPath>NtfList.Body</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ReadOnly>true</ReadOnly>
<CellHyperlink>true</CellHyperlink>
<AutoCellHeight>true</AutoCellHeight>
<Height>4</Height>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<Font ref="style:NormalTextFont" kind="StyleItem"/>
<ContextMenu name="NtfListBodyContextMenu" id="67"/>
<ExtendedTooltip name="NtfListBodyExtendedTooltip" id="68"/>
</InputField>
<LabelField name="NtfListDate" id="63">
<DataPath>NtfList.Date</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<Enabled>false</Enabled>
<ReadOnly>true</ReadOnly>
<HeaderHorizontalAlign>Center</HeaderHorizontalAlign>
<VerticalAlign>Top</VerticalAlign>
<Height>1</Height>
<HorizontalStretch>true</HorizontalStretch>
<TextColor>#888888</TextColor>
<Font ref="style:NormalTextFont" kind="StyleItem"/>
<ContextMenu name="NtfListDateContextMenu" id="64"/>
<ExtendedTooltip name="NtfListDateExtendedTooltip" id="65"/>
</LabelField>
</ChildItems>
</ColumnGroup>
<PictureField name="NtfListDel" id="50">
<DataPath>NtfList.Del</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ReadOnly>true</ReadOnly>
<CellHyperlink>true</CellHyperlink>
<ShowInFooter>false</ShowInFooter>
<HeaderHorizontalAlign>Center</HeaderHorizontalAlign>
<Width>1</Width>
<Hyperlink>true</Hyperlink>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="NtfListDelContextMenu" id="51"/>
<ExtendedTooltip name="NtfListDelExtendedTooltip" id="52"/>
</PictureField>
</ChildItems>
</ColumnGroup>
<LabelField name="NtfListEmpty" id="80">
<DataPath>NtfList.Empty</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<Enabled>false</Enabled>
<ReadOnly>true</ReadOnly>
<SkipOnInput>true</SkipOnInput>
<Height>1</Height>
<ContextMenu name="NtfListEmptyContextMenu" id="81"/>
<ExtendedTooltip name="NtfListEmptyExtendedTooltip" id="82"/>
</LabelField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
</ChildItems>
<Attributes>
<Attribute name="NtfList" id="1"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns>
<Column name="Date" id="1"><Type><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Column>
<Column name="Title" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Pict" id="5"><Type><v8:Type>v8ui:Picture</v8:Type></Type></Column>
<Column name="Body" id="6"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Del" id="7"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Id" id="2"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="Empty" id="4"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
</Columns></Attribute>
</Attributes>
<Commands>
<Command name="DeleteAllCommand" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Очистить</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Пометить все прочитанными</v8:content></v8:item></ToolTip><Representation>Text</Representation><Action>DeleteAllCommand</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="ShowECSCommand" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Обсуждения</v8:content></v8:item></Title><Action>ShowECSCommand</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const NOTIFICATIONS: super::pform::PlatformForm = super::pform::PlatformForm {
    key: NOTIFICATIONS_KEY,
    uuid: NOTIFICATIONS_UUID,
    name: "NotificationsDlgNew",
    form_xml: NOTIFICATIONS_FORM_XML,
    last_id: 123,
    collections_first: false,
    row_actions: false,
};

const NOTIFICATIONS_SERVER_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="NtfList" id="1"><Type><v8:Type>v8:ValueTable</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const NTF_CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Var Helper;\r\n\
\r\n\
&AtClient\r\n\
Procedure Init(Ext)\r\n\
\tHelper = Ext;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure Refresh()\r\n\
\tItems.FormDeleteAllCommand.Enabled = NtfList.Count() > 0;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tRefresh();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure NtfListOnChange(Item)\r\n\
\tRefresh();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ImgCloseClick(Item)\r\n\
\tClose();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure DeleteAllCommand(Command)\r\n\
\tIf Helper <> Undefined Then\r\n\
\t\tHelper.DeleteAll();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ShowECSCommand(Command)\r\n\
\tClose();\r\n\
\tIf Helper <> Undefined Then\r\n\
\t\tHelper.ShowECSMessages();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure NtfListSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tIf Field = Items.NtfListBody And Helper <> Undefined Then\r\n\
\t\tStandardProcessing = False;\r\n\
\t\tHelper.RunNotification(Item.CurrentData.Id);\r\n\
\t\tClose();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

pub(crate) fn is_notifications_key(key: &str) -> bool {
    key == NOTIFICATIONS_KEY || key.eq_ignore_ascii_case(NOTIFICATIONS_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(NTF_MOD_CTX) {
        Some(NTF_CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(NTF_MOD_WOC) || base.eq_ignore_ascii_case(HIST_MOD_WOC) {
        Some(CLIENT_MODULE_WOC.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(HIST_MOD_CTX) {
        Some(HIST_CLIENT_MODULE_CTX.as_bytes().to_vec())
    } else {
        None
    }
}

pub(crate) fn check_notifications(body: &[u8]) -> Result<(), QueryError> {
    client_notifications(body).map(|_| ())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ClientNotification {
    id: String,
    title: String,
    body: String,
    date: String,
}

fn client_notifications(body: &[u8]) -> Result<Vec<ClientNotification>, QueryError> {
    let text = String::from_utf8_lossy(body);
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| QueryError::Request(e.to_string()))?;
    let prms = doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "prms")
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "prm");
    let refused =
        |what: &str| QueryError::Unobserved(format!("{what} of the form {NOTIFICATIONS_KEY}"));
    let xsi_type = |n: roxmltree::Node| {
        n.attributes()
            .find(|a| a.name() == "type")
            .map(|a| a.value().rsplit(':').next().unwrap_or_default().to_string())
    };
    let mut out = Vec::new();
    for p in prms {
        let child = |name: &str| p.children().find(|n| n.tag_name().name() == name);
        let name = child("name").and_then(|n| n.text()).unwrap_or("");
        if name != "Notifications" {
            return Err(refused(&format!("the parameter {name}")));
        }
        let Some(val) = child("val") else { continue };
        for item in val.children().filter(|c| c.is_element()) {
            if xsi_type(item).as_deref() != Some("Structure") {
                return Err(refused("a notification of the client not a structure"));
            }
            let mut n = ClientNotification::default();
            for prop in item
                .children()
                .filter(|c| c.tag_name().name() == "Property")
            {
                let Some(v) = prop.children().find(|c| c.tag_name().name() == "Value") else {
                    continue;
                };
                let (slot, ty) = match prop.attribute("name") {
                    Some("Id") => (&mut n.id, "string"),
                    Some("Title") => (&mut n.title, "string"),
                    Some("Body") => (&mut n.body, "string"),
                    Some("Date") => (&mut n.date, "dateTime"),
                    _ => continue,
                };
                if xsi_type(v).as_deref() != Some(ty) {
                    return Err(refused(
                        "a property of a notification of the client of another type",
                    ));
                }
                *slot = v.text().unwrap_or_default().to_string();
            }
            out.push(n);
        }
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(out)
}

fn notifications_props(list: &[ClientNotification]) -> String {
    if list.is_empty() {
        return "<uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/>".into();
    }
    let ids: Vec<String> = (0..list.len()).map(|i| i.to_string()).collect();
    let mut out = format!(
        "<uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"0\" ids=\"{}\">",
        list.len(),
        list.len() - 1,
        ids.join(" ")
    );
    let v = |out: &mut String, t: &str| {
        if t.is_empty() {
            out.push_str("<uo:v/>");
        } else {
            out.push_str("<uo:v>");
            super::xml::escape_text(t, out);
            out.push_str("</uo:v>");
        }
    };
    for (i, n) in list.iter().enumerate() {
        out.push_str(&format!("<uo:item index=\"{i}\" id=\"{i}\">"));
        v(&mut out, &n.date);
        v(&mut out, &n.title);
        out.push_str("<uo:v t=\"false\"/>");
        v(&mut out, &n.body);
        out.push_str("<uo:v/>");
        v(&mut out, &n.id);
        out.push_str("<uo:v/></uo:item>");
    }
    out.push_str("</uo:v>");
    out
}

fn notifications_descr() -> Descr {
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
    let one = |id: &str| FieldType {
        ids: vec![id.into()],
        ..FieldType::default()
    };
    Descr {
        structures: vec![
            Structure {
                name: "root.NtfList.item".into(),
                fields: vec![
                    field("1", "Date", one(DATE)),
                    field("3", "Title", text()),
                    field("5", "Pict", one(PICTURE)),
                    field("6", "Body", text()),
                    field("7", "Del", text()),
                    field("2", "Id", text()),
                    field("4", "Empty", text()),
                ],
            },
            Structure {
                name: "root".into(),
                fields: vec![Field {
                    id: "1".into(),
                    name: Some("NtfList".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Object("root.NtfList".into()),
                }],
            },
        ],
        collections: vec![super::descr::Collection {
            name: "root.NtfList".into(),
            item: "root.NtfList.item".into(),
            line_no: None,
        }],
        trees: Vec::new(),
        modes: Default::default(),
    }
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

pub(crate) fn open_notifications(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{NOTIFICATIONS_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, NOTIFICATIONS.name, NOTIFICATIONS_SERVER_XML)
        .map_err(|e| QueryError::Unobserved(format!("{NOTIFICATIONS_KEY}: {e}")))?;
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
    leaf(&mut out, "id", &[], NOTIFICATIONS_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], NOTIFICATIONS.name);
    leaf(&mut out, "name", &[], NOTIFICATIONS.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/NotificationsDlgNew.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], NTF_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], NTF_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"OnCreateAtServer\" \
params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str("<property id=\"1\"/>");
    for (n, name) in [("1", "DeleteAllCommand"), ("2", "ShowECSCommand")] {
        out.push_str(&format!(
            "<command id=\"{n}:{COMMANDS}\" name=\"{name}\" currentRowUse=\"DontUse\"><lf:handlers>\
<lf:handler handlerName=\"{name}\" callType=\"Before\"/></lf:handlers></command>"
        ));
    }
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props>");
    out.push_str(&notifications_props(&client_notifications(body)?));
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<cd><t id=\"1\"><ccn>clientNotificationsTable</ccn></t></cd><dd><m ce=\"1\" fsff=\"true\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>NotificationsDlgNew/Такси/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(1),
        fid,
        form_id: NOTIFICATIONS_FORM_ID.into(),
        form,
        descr: notifications_descr().into(),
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
        methods: (vec!["OnCreateAtServer".into()], Vec::new()),
        properties: Vec::new(),
        added_lines: Default::default(),
    };
    Ok((out, opened))
}

pub(crate) const HISTORY_KEY: &str = "sysForm:HistoryDlgNew";
const HISTORY_UUID: &str = "2c6b78db-036f-4a67-9cc2-25eaed7c4114";
const HISTORY_FORM_ID: &str = "urn:form:sys:2c6b78db-036f-4a67-9cc2-25eaed7c4114";
const HIST_MOD_CTX: &str = "urn:module:sysform:2c6b78db-036f-4a67-9cc2-25eaed7c4114@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const HIST_MOD_WOC: &str = "urn:module:sysform:2c6b78db-036f-4a67-9cc2-25eaed7c4114@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const HISTORY_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" version="2.21" rootLast="true">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>История</v8:content></v8:item></Title>
<ShowTitle>false</ShowTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<BaseFontVariant>Normal</BaseFontVariant>
<VerticalScroll>useIfNecessary</VerticalScroll>
<Customizable>false</Customizable>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<Events>
<Event name="OnOpen">OnOpen</Event>
</Events>
<ChildItems>
<UsualGroup name="Group1" id="21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Group1</v8:content></v8:item></Title>
<Height>2</Height>
<HorizontalStretch>true</HorizontalStretch>
<Group>Horizontal</Group>
<VerticalAlign>Center</VerticalAlign>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Group1ExtendedTooltip" id="22"/>
<ChildItems>
<LabelDecoration name="FitDecoration" id="23">
<HorizontalStretch>true</HorizontalStretch>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>История</v8:content></v8:item></Title>
<Font ref="style:LargeTextFont" bold="true" italic="false" underline="false" strikeout="false" kind="StyleItem"/>
<ContextMenu name="FitDecorationКонтекстноеМеню" id="24"/>
<ExtendedTooltip name="FitDecorationРасширеннаяПодсказка" id="25"/>
</LabelDecoration>
<UsualGroup name="Группа1" id="45">
<GroupHorizontalAlign>Right</GroupHorizontalAlign>
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Группа1РасширеннаяПодсказка" id="46"/>
<ChildItems>
<SearchStringAddition name="SearchString" id="50">
<AdditionSource><Item>HistList</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Search string</v8:content></v8:item></Title>
<ContextMenu name="SearchStringКонтекстноеМеню" id="51"/>
<ExtendedTooltip name="SearchStringРасширеннаяПодсказка" id="52"/>
</SearchStringAddition>
<PictureDecoration name="ImgClose" id="33">
<HorizontalStretch>false</HorizontalStretch>
<VerticalStretch>false</VerticalStretch>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Закрыть</v8:content></v8:item></ToolTip>
<Hyperlink>true</Hyperlink>
<Picture><xr:Ref>v8res://core/CloseMedium.zip</xr:Ref><xr:LoadTransparent>false</xr:LoadTransparent></Picture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="ImgCloseContextMenu" id="34"/>
<ExtendedTooltip name="ImgCloseExtendedTooltip" id="35"/>
<Events><Event name="Click">ImgCloseClick</Event></Events>
</PictureDecoration>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<Table name="HistList" id="1">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<DefaultItem>true</DefaultItem>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<ChoiceMode>true</ChoiceMode>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Cell</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<SearchOnInput>Use</SearchOnInput>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<FileDragMode>AsFile</FileDragMode>
<DataPath>HistList</DataPath>
<BorderColor>web:White</BorderColor>
<CommandSet><ExcludedCommand>Add</ExcludedCommand><ExcludedCommand>CancelSearch</ExcludedCommand><ExcludedCommand>Change</ExcludedCommand><ExcludedCommand>Choose</ExcludedCommand><ExcludedCommand>Copy</ExcludedCommand><ExcludedCommand>CopyToClipboard</ExcludedCommand><ExcludedCommand>Delete</ExcludedCommand><ExcludedCommand>EndEdit</ExcludedCommand><ExcludedCommand>Find</ExcludedCommand><ExcludedCommand>FindByCurrentValue</ExcludedCommand><ExcludedCommand>MoveDown</ExcludedCommand><ExcludedCommand>MoveUp</ExcludedCommand><ExcludedCommand>OutputList</ExcludedCommand><ExcludedCommand>SelectAll</ExcludedCommand><ExcludedCommand>SortListAsc</ExcludedCommand><ExcludedCommand>SortListDesc</ExcludedCommand></CommandSet>
<ContextMenu name="HistListКонтекстноеМеню" id="2"/>
<AutoCommandBar name="HistListКоманднаяПанель" id="3"/>
<ExtendedTooltip name="HistListРасширеннаяПодсказка" id="4"/>
<SearchStringAddition name="HistListСтрокаПоиска" id="36"><AdditionSource><Item>HistList</Item><Type>SearchStringRepresentation</Type></AdditionSource><ContextMenu name="HistListСтрокаПоискаКонтекстноеМеню" id="37"/><ExtendedTooltip name="HistListСтрокаПоискаРасширеннаяПодсказка" id="38"/></SearchStringAddition>
<ViewStatusAddition name="HistListСостояниеПросмотра" id="39"><AdditionSource><Item>HistList</Item><Type>ViewStatusRepresentation</Type></AdditionSource><ContextMenu name="HistListСостояниеПросмотраКонтекстноеМеню" id="40"/><ExtendedTooltip name="HistListСостояниеПросмотраРасширеннаяПодсказка" id="41"/></ViewStatusAddition>
<SearchControlAddition name="HistListУправлениеПоиском" id="42"><AdditionSource><Item>HistList</Item><Type>SearchControl</Type></AdditionSource><ContextMenu name="HistListУправлениеПоискомКонтекстноеМеню" id="43"/><ExtendedTooltip name="HistListУправлениеПоискомРасширеннаяПодсказка" id="44"/></SearchControlAddition>
<Events>
<Event name="Selection">HistListSelection</Event>
</Events>
<ChildItems>
<ColumnGroup name="HistListGroup1" id="29">
<ExtendedTooltip name="HistListGroup1РасширеннаяПодсказка" id="30"/>
<ChildItems>
<LabelField name="HistListDateColumn" id="8">
<DataPath>HistList.DateColumn</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<Enabled>false</Enabled>
<VerticalAlign>Bottom</VerticalAlign>
<Height>2</Height>
<HorizontalStretch>true</HorizontalStretch>
<Format>DLF=D</Format>
<TextColor>style:AccentColor</TextColor>
<Font ref="style:NormalTextFont" kind="StyleItem"/>
<ContextMenu name="HistListDateColumnКонтекстноеМеню" id="9"/>
<ExtendedTooltip name="HistListDateColumnРасширеннаяПодсказка" id="10"/>
</LabelField>
<ColumnGroup name="HistListGroup2" id="31">
<Group>Horizontal</Group>
<ExtendedTooltip name="HistListGroup2РасширеннаяПодсказка" id="32"/>
<ChildItems>
<PictureField name="HistListPictFavColumn" id="26">
<DataPath>HistList.PictFavColumn</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<ReadOnly>true</ReadOnly>
<CellHyperlink>true</CellHyperlink>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>2</v8:content></v8:item></Title>
<Width>1</Width>
<HorizontalStretch>false</HorizontalStretch>
<Hyperlink>true</Hyperlink>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="HistListPictFavColumnКонтекстноеМеню" id="27"/>
<ExtendedTooltip name="HistListPictFavColumnРасширеннаяПодсказка" id="28"/>
</PictureField>
<PictureField name="HistListPictEcsColumn" id="47">
<DataPath>HistList.PictEcsColumn</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<CellHyperlink>true</CellHyperlink>
<Width>1</Width>
<HorizontalStretch>false</HorizontalStretch>
<Hyperlink>true</Hyperlink>
<ContextMenu name="HistListPictEcsColumnКонтекстноеМеню" id="48"/>
<ExtendedTooltip name="HistListPictEcsColumnРасширеннаяПодсказка" id="49"/>
<Events><Event name="Click">HistListContentColumnClick</Event></Events>
</PictureField>
<LabelField name="HistListContentColumn" id="5">
<DataPath>HistList.ContentColumn</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<CellHyperlink>true</CellHyperlink>
<VerticalAlign>Center</VerticalAlign>
<HorizontalStretch>true</HorizontalStretch>
<Hiperlink>true</Hiperlink>
<ContextMenu name="HistListContentColumnКонтекстноеМеню" id="6"/>
<ExtendedTooltip name="HistListContentColumnРасширеннаяПодсказка" id="7"/>
<Events><Event name="Click">HistListContentColumnClick</Event></Events>
</LabelField>
<LabelField name="HistListTimeColumn" id="11">
<DataPath>HistList.TimeColumn</DataPath>
<EditMode>EnterOnInput</EditMode>
<AutoEditMode>true</AutoEditMode>
<Enabled>false</Enabled>
<HorizontalAlign>Right</HorizontalAlign>
<VerticalAlign>Center</VerticalAlign>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>1</v8:content></v8:item></Title>
<Width>13</Width>
<HorizontalStretch>false</HorizontalStretch>
<Format>DLF=T</Format>
<TextColor>#888888</TextColor>
<Font ref="style:NormalTextFont" kind="StyleItem"/>
<ContextMenu name="HistListTimeColumnКонтекстноеМеню" id="12"/>
<ExtendedTooltip name="HistListTimeColumnРасширеннаяПодсказка" id="13"/>
</LabelField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
</ChildItems>
<Attributes>
<Attribute name="HistList" id="1"><Type><v8:Type>v8:ValueTable</v8:Type></Type><Columns>
<Column name="DateColumn" id="1"><Type><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>Date</v8:DateFractions></v8:DateQualifiers></Type></Column>
<Column name="TimeColumn" id="2"><Type><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></Type></Column>
<Column name="ContentColumn" id="3"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="URLColumn" id="4"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Column>
<Column name="PictFavColumn" id="5"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Column>
<Column name="IsHeadColumn" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Column>
<Column name="PictEcsColumn" id="9"><Type><v8:Type>v8ui:Picture</v8:Type></Type></Column>
</Columns></Attribute>
<ConditionalAppearance>
<dcsset:item><dcsset:selection><dcsset:item><dcsset:field>HistListDateColumn</dcsset:field></dcsset:item></dcsset:selection><dcsset:filter><dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:left xsi:type="dcscor:Field">HistList.IsHeadColumn</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type="xs:boolean">false</dcsset:right></dcsset:item></dcsset:filter><dcsset:appearance><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>Видимость</dcscor:parameter><dcscor:value xsi:type="xs:boolean">false</dcscor:value></dcscor:item></dcsset:appearance></dcsset:item>
<dcsset:item><dcsset:selection><dcsset:item><dcsset:field>HistListTimeColumn</dcsset:field></dcsset:item><dcsset:item><dcsset:field>HistListContentColumn</dcsset:field></dcsset:item></dcsset:selection><dcsset:filter><dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:left xsi:type="dcscor:Field">HistList.IsHeadColumn</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type="xs:boolean">true</dcsset:right></dcsset:item></dcsset:filter><dcsset:appearance><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>Видимость</dcscor:parameter><dcscor:value xsi:type="xs:boolean">false</dcscor:value></dcscor:item></dcsset:appearance></dcsset:item>
<dcsset:item><dcsset:selection><dcsset:item><dcsset:field>HistListPictFavColumn</dcsset:field></dcsset:item><dcsset:item><dcsset:field>HistListPictEcsColumn</dcsset:field></dcsset:item></dcsset:selection><dcsset:filter><dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:left xsi:type="dcscor:Field">HistList.IsHeadColumn</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type="xs:boolean">true</dcsset:right></dcsset:item></dcsset:filter><dcsset:appearance><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>Видимость</dcscor:parameter><dcscor:value xsi:type="xs:boolean">false</dcscor:value></dcscor:item></dcsset:appearance></dcsset:item>
<dcsset:item><dcsset:selection><dcsset:item><dcsset:field>HistListPictFavColumn</dcsset:field></dcsset:item><dcsset:item><dcsset:field>HistListContentColumn</dcsset:field></dcsset:item><dcsset:item><dcsset:field>HistListTimeColumn</dcsset:field></dcsset:item></dcsset:selection><dcsset:filter><dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:left xsi:type="dcscor:Field">HistList.URLColumn</dcsset:left><dcsset:comparisonType>NotFilled</dcsset:comparisonType></dcsset:item><dcsset:item xsi:type="dcsset:FilterItemComparison"><dcsset:left xsi:type="dcscor:Field">HistList.IsHeadColumn</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type="xs:boolean">false</dcsset:right></dcsset:item></dcsset:filter><dcsset:appearance><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>Доступность</dcscor:parameter><dcscor:value xsi:type="xs:boolean">false</dcscor:value></dcscor:item><dcscor:item xsi:type="dcsset:SettingsParameterValue"><dcscor:parameter>ТолькоПросмотр</dcscor:parameter><dcscor:value xsi:type="xs:boolean">true</dcscor:value></dcscor:item></dcsset:appearance></dcsset:item>
</ConditionalAppearance>
</Attributes>
</Form>"#;

pub(crate) const HISTORY: super::pform::PlatformForm = super::pform::PlatformForm {
    key: HISTORY_KEY,
    uuid: HISTORY_UUID,
    name: "HistoryDlgNew",
    form_xml: HISTORY_FORM_XML,
    last_id: 75,
    collections_first: false,
    row_actions: false,
};

const HISTORY_SERVER_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="HistList" id="1"><Type><v8:Type>v8:ValueTable</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const HIST_CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tItems.HistListPictEcsColumn.Visible = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure Go()\r\n\
\tRow = Items.HistList.CurrentData;\r\n\
\tIf Row <> Undefined And Row.URLColumn <> \"\" Then\r\n\
\t\tClose();\r\n\
\t\tGotoURL(Row.URLColumn);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure HistListSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tIf Field = Items.HistListContentColumn Or Field = Items.HistListPictEcsColumn Then\r\n\
\t\tStandardProcessing = False;\r\n\
\t\tGo();\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure HistListContentColumnClick(Item, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tGo();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ImgCloseClick(Item)\r\n\
\tClose();\r\n\
EndProcedure\r\n";

const HISTORY_ANSWERED: bool = true;

pub(crate) fn is_history_key(key: &str) -> bool {
    HISTORY_ANSWERED && (key == HISTORY_KEY || key.eq_ignore_ascii_case(HISTORY_FORM_ID))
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
    let one = |id: &str| FieldType {
        ids: vec![id.into()],
        ..FieldType::default()
    };
    Descr {
        structures: vec![
            Structure {
                name: "root.HistList.item".into(),
                fields: vec![
                    field(
                        "1",
                        "DateColumn",
                        FieldType {
                            date: Some(md_model::DateFractions::Date),
                            ..one(DATE)
                        },
                    ),
                    field("2", "TimeColumn", one(DATE)),
                    field("3", "ContentColumn", text()),
                    field("4", "URLColumn", text()),
                    field("5", "PictFavColumn", one(NUMBER)),
                    field("7", "IsHeadColumn", one(BOOLEAN)),
                    field("9", "PictEcsColumn", one(PICTURE)),
                ],
            },
            Structure {
                name: "root".into(),
                fields: vec![Field {
                    id: "1".into(),
                    name: Some("HistList".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Object("root.HistList".into()),
                }],
            },
        ],
        collections: vec![super::descr::Collection {
            name: "root.HistList".into(),
            item: "root.HistList.item".into(),
            line_no: None,
        }],
        trees: Vec::new(),
        modes: Default::default(),
    }
}

pub(crate) fn open_history(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{HISTORY_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, HISTORY.name, HISTORY_SERVER_XML)
        .map_err(|e| QueryError::Unobserved(format!("{HISTORY_KEY}: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let descr = history_descr();
    let mut out = String::new();
    head(&mut out);
    leaf(&mut out, "id", &[], HISTORY_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], HISTORY.name);
    leaf(&mut out, "name", &[], HISTORY.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/HistoryDlgNew.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], HIST_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], HIST_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("<methods/></moduleIds><property id=\"1\"/>");
    let offset = super::query::session_offset(ex);
    out.push_str(&super::appearance::opening_part(
        HISTORY_FORM_XML,
        &descr,
        offset,
        &|_| None,
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str(
        "<props><uo:v count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"-1\" ids=\"\"/></props>",
    );
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<cd><t id=\"1\"><ccn>clientHistoryTable</ccn></t></cd><dd><m ce=\"1\" fsff=\"true\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>HistoryDlgNew/Такси/НастройкиОкнаТонкогоКлиента</wokey><ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(1),
        fid,
        form_id: HISTORY_FORM_ID.into(),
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
        methods: (Vec::new(), Vec::new()),
        properties: Vec::new(),
        added_lines: Default::default(),
    };
    Ok((out, opened))
}
