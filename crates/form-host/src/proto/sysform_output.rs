use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, leaf};

pub(crate) const OUTPUT_KEY: &str = "sysForm:UniversalListOutput";
const MOD_CTX: &str = "urn:module:sysform:d48a6079-b477-4f4e-b4f0-5b7f2cc77903@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:d48a6079-b477-4f4e-b4f0-5b7f2cc77903@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вывести список</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Bottom</CommandBarLocation>
<ShowCommandBar>true</ShowCommandBar>
<CommandSet><ExcludedCommand>Abort</ExcludedCommand><ExcludedCommand>Close</ExcludedCommand><ExcludedCommand>CustomizeForm</ExcludedCommand><ExcludedCommand>Ignore</ExcludedCommand><ExcludedCommand>No</ExcludedCommand><ExcludedCommand>Retry</ExcludedCommand><ExcludedCommand>Yes</ExcludedCommand></CommandSet>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
<ChildItems>
<Button name="Ok" id="14"><Type>CommandBarButton</Type><DefaultButton>true</DefaultButton><SkipOnInput>false</SkipOnInput><ButtonImportance>Main</ButtonImportance><CommandName>Form.Command.Ok</CommandName><ExtendedTooltip name="OkExtendedTooltip" id="28"/></Button>
<Button name="Отменить" id="7"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Cancel</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Отмена</v8:content></v8:item></Title><ExtendedTooltip name="ОтменитьExtendedTooltip" id="29"/></Button>
<Button name="Справка" id="8"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.StandardCommand.Help</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="СправкаExtendedTooltip" id="30"/></Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<UsualGroup name="FormLogicElementsGroup" id="9">
<Group>Vertical</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="FormLogicElementsGroupExtendedTooltip" id="31"/>
<ChildItems>
<InputField name="DocumentTypeElement" id="1">
<DataPath>DocumentTypeString</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выводить в</v8:content></v8:item></Title>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<HorizontalStretch>true</HorizontalStretch>
<AutoMaxWidth>false</AutoMaxWidth>
<Wrap>false</Wrap>
<ListChoiceMode>true</ListChoiceMode>
<ChooseType>false</ChooseType>
<TypeDomainEnabled>false</TypeDomainEnabled>
<TextEdit>false</TextEdit>
<ExtendedEditMultipleValues>false</ExtendedEditMultipleValues>
<ContextMenu name="DocumentTypeElementКонтекстноеМеню" id="15"/>
<ExtendedTooltip name="DocumentTypeElementExtendedTooltip" id="32"/>
<Events><Event name="OnChange">DocumentTypeElementOnChange</Event></Events>
</InputField>
<UsualGroup name="AvailableColumnsElementTitleAndCommand" id="22">
<Group>Horizontal</Group>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="AvailableColumnsElementTitleAndCommandExtendedTooltip" id="33"/>
<ChildItems>
<LabelDecoration name="AvailableColumnsElementTitle" id="26">
<SkipOnInput>false</SkipOnInput>
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Выводить колонки:</v8:content></v8:item></Title>
<ContextMenu name="AvailableColumnsElementTitleКонтекстноеМеню" id="27"/>
<ExtendedTooltip name="AvailableColumnsElementTitleExtendedTooltip" id="34"/>
</LabelDecoration>
<CommandBar name="AvailableColumnsElementCommands" id="23">
<HorizontalLocation>Right</HorizontalLocation>
<ExtendedTooltip name="AvailableColumnsElementCommandsExtendedTooltip" id="35"/>
<ChildItems>
<Button name="CheckAll" id="24"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Item.AvailableColumnsElement.StandardCommand.CheckAll</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="CheckAllExtendedTooltip" id="36"/></Button>
<Button name="UnckeckAll" id="25"><Type>CommandBarButton</Type><SkipOnInput>false</SkipOnInput><CommandName>Form.Item.AvailableColumnsElement.StandardCommand.UncheckAll</CommandName><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="UnckeckAllExtendedTooltip" id="37"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
<UsualGroup name="AvailableColumnsElementTitleAndCommandV85" id="65">
<Visible>false</Visible>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Вывод колонок</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Available columns element title and command v85</v8:content></v8:item></ToolTip>
<Group>Horizontal</Group>
<Representation>NormalSeparation</Representation>
<ExtendedTooltip name="AvailableColumnsElementTitleAndCommandV85ExtendedTooltip" id="66"/>
<ChildItems>
<CommandBar name="AvailableColumnsElementCommandsV85" id="70">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Available columns element commands v85</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Available columns element commands v85</v8:content></v8:item></ToolTip>
<AppearanceMode>CommandBar</AppearanceMode>
<ExtendedTooltip name="AvailableColumnsElementCommandsV85ExtendedTooltip" id="71"/>
<ChildItems>
<Button name="CheckAllV85" id="72"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><SkipOnInput>false</SkipOnInput><CommandName>Form.Item.AvailableColumnsElement.StandardCommand.CheckAll</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Включить все</v8:content></v8:item></Title><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="CheckAllV85ExtendedTooltip" id="73"/></Button>
<Button name="UnckeckAllV85" id="74"><Type>CommandBarButton</Type><Representation>PictureAndText</Representation><SkipOnInput>false</SkipOnInput><CommandName>Form.Item.AvailableColumnsElement.StandardCommand.UncheckAll</CommandName><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выключить все</v8:content></v8:item></Title><LocationInCommandBar>InCommandBar</LocationInCommandBar><ExtendedTooltip name="UnckeckAllV85ExtendedTooltip" id="75"/></Button>
</ChildItems>
</CommandBar>
</ChildItems>
</UsualGroup>
<Table name="AvailableColumnsElement" id="2">
<Representation>List</Representation>
<CommandBarLocation>None</CommandBarLocation>
<SkipOnInput>false</SkipOnInput>
<ChangeRowSet>false</ChangeRowSet>
<ChangeRowOrder>false</ChangeRowOrder>
<Width>40</Width>
<HeightInTableRows>4</HeightInTableRows>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<RowsPicture/>
<FileDragMode>AsFile</FileDragMode>
<DataPath>AvailableColumns</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Наименование</v8:content></v8:item></Title>
<SearchStringLocation>None</SearchStringLocation>
<ViewStatusLocation>None</ViewStatusLocation>
<SearchControlLocation>None</SearchControlLocation>
<RowActionsShowType>DontShow</RowActionsShowType>
<Output>Disable</Output>
<CommandSet><ExcludedCommand>Add</ExcludedCommand><ExcludedCommand>Change</ExcludedCommand><ExcludedCommand>Copy</ExcludedCommand><ExcludedCommand>Delete</ExcludedCommand><ExcludedCommand>EndEdit</ExcludedCommand><ExcludedCommand>MoveDown</ExcludedCommand><ExcludedCommand>MoveUp</ExcludedCommand><ExcludedCommand>Pickup</ExcludedCommand><ExcludedCommand>SearchEverywhere</ExcludedCommand><ExcludedCommand>ShowRowRearrangement</ExcludedCommand><ExcludedCommand>SortListAsc</ExcludedCommand><ExcludedCommand>SortListDesc</ExcludedCommand></CommandSet>
<ContextMenu name="AvailableColumnsElementКонтекстноеМеню" id="16"/>
<AutoCommandBar name="AvailableColumnsElementКоманднаяПанель" id="17">
<HorizontalAlign>Right</HorizontalAlign>
<Autofill>false</Autofill>
</AutoCommandBar>
<ExtendedTooltip name="AvailableColumnsElementExtendedTooltip" id="38"/>
<SearchStringAddition name="AvailableColumnsElementSearchString" id="45">
<AdditionSource><Item>AvailableColumnsElement</Item><Type>SearchStringRepresentation</Type></AdditionSource>
<ContextMenu name="AvailableColumnsElementSearchStringContextMenu" id="46"/>
<ExtendedTooltip name="AvailableColumnsElementSearchStringExtendedTooltip" id="47"/>
</SearchStringAddition>
<ViewStatusAddition name="AvailableColumnsElementViewStatus" id="48">
<AdditionSource><Item>AvailableColumnsElement</Item><Type>ViewStatusRepresentation</Type></AdditionSource>
<ContextMenu name="AvailableColumnsElementViewStatusContextMenu" id="49"/>
<ExtendedTooltip name="AvailableColumnsElementViewStatusExtendedTooltip" id="50"/>
</ViewStatusAddition>
<SearchControlAddition name="AvailableColumnsElementSearchControl" id="51">
<AdditionSource><Item>AvailableColumnsElement</Item><Type>SearchControl</Type></AdditionSource>
<ContextMenu name="AvailableColumnsElementSearchControlContextMenu" id="52"/>
<ExtendedTooltip name="AvailableColumnsElementSearchControlExtendedTooltip" id="53"/>
</SearchControlAddition>
<ChildItems>
<ColumnGroup name="Columns" id="13">
<Group>InCell</Group>
<ExtendedTooltip name="ColumnsExtendedTooltip" id="39"/>
<ChildItems>
<CheckBoxField name="Check" id="12">
<DataPath>AvailableColumns.Check</DataPath>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<ContextMenu name="CheckКонтекстноеМеню" id="18"/>
<ExtendedTooltip name="CheckExtendedTooltip" id="40"/>
</CheckBoxField>
<LabelField name="Presentation" id="11">
<DataPath>AvailableColumns.Presentation</DataPath>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<ContextMenu name="PresentationКонтекстноеМеню" id="19"/>
<ExtendedTooltip name="PresentationExtendedTooltip" id="41"/>
</LabelField>
</ChildItems>
</ColumnGroup>
</ChildItems>
</Table>
<UsualGroup name="OptionsControlGroup" id="5">
<Group>Horizontal</Group>
<Representation>NormalSeparation</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="OptionsControlGroupExtendedTooltip" id="42"/>
<ChildItems>
<CheckBoxField name="OnlySelectedElement" id="3">
<DataPath>OnlySelected</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Только выделенные</v8:content></v8:item></Title>
<TitleLocation>Right</TitleLocation>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<ContextMenu name="OnlySelectedElementКонтекстноеМеню" id="20"/>
<ExtendedTooltip name="OnlySelectedElementExtendedTooltip" id="43"/>
<Events><Event name="OnChange">OnlySelectedElementOnChange</Event></Events>
</CheckBoxField>
<CheckBoxField name="WithChildrenElement" id="4">
<DataPath>WithChildren</DataPath>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>С подчиненными</v8:content></v8:item></Title>
<TitleLocation>Right</TitleLocation>
<FooterHorizontalAlign>Left</FooterHorizontalAlign>
<ContextMenu name="WithChildrenElementКонтекстноеМеню" id="21"/>
<ExtendedTooltip name="WithChildrenElementExtendedTooltip" id="44"/>
<Events><Event name="OnChange">WithSubElementsElementOnChange</Event></Events>
</CheckBoxField>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="DocumentType" id="1"><Type/></Attribute>
<Attribute name="AvailableColumns" id="2"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Attribute>
<Attribute name="OnlySelected" id="3"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="WithChildren" id="4"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="AvailableDocumentTypes" id="5"><Type><v8:Type>v8:ValueListType</v8:Type></Type></Attribute>
<Attribute name="DocumentTypeString" id="6"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="ShowOnlySelected" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="ShowWithChildren" id="8"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
<Commands>
<Command name="SelectAll" id="1"><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="DeselectAll" id="2"><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Ok" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>ОК</v8:content></v8:item></Title><ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Ok</v8:content></v8:item></ToolTip><Action>OkВыполнить</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: OUTPUT_KEY,
    uuid: "d48a6079-b477-4f4e-b4f0-5b7f2cc77903",
    name: "UniversalListOutput",
    form_xml: PLATFORM_FORM_XML,
    last_id: 90,
    collections_first: true,
    row_actions: false,
};

const OUTPUT_FORM_ID: &str = "urn:form:sys:d48a6079-b477-4f4e-b4f0-5b7f2cc77903";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1"/>
<Attributes>
<Attribute name="OnlySelected" id="3"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="WithChildren" id="4"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="DocumentTypeString" id="6"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
<Attribute name="ShowOnlySelected" id="7"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
<Attribute name="ShowWithChildren" id="8"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const EMPTY_VALUE_LIST: &str =
    "<uo:v><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">-1</v8:lastId></uo:v>";

const FORM_COMMANDS: &[(&str, &str, &str, bool)] = &[
    ("1", "SelectAll", "", false),
    ("2", "DeselectAll", "", false),
    ("3", "Ok", "OkВыполнить", true),
];

pub(crate) fn is_output_key(key: &str) -> bool {
    key == OUTPUT_KEY || key.eq_ignore_ascii_case(OUTPUT_FORM_ID)
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{OUTPUT_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "UniversalListOutput", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{OUTPUT_KEY}: {e}")))?;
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
    leaf(&mut out, "id", &[], OUTPUT_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], FORM.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/UniversalListOutput.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreateAtServer\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    for id in 1..=8 {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    for (n, name, handler, finish) in FORM_COMMANDS {
        let purpose = if *finish {
            " actionPurpose=\"Finish\""
        } else {
            ""
        };
        out.push_str(&format!(
            "<command id=\"{n}:{COMMANDS}\" name=\"{name}\" currentRowUse=\"DontUse\"{purpose}>\
<lf:handlers><lf:handler handlerName=\"{handler}\" callType=\"Before\"/></lf:handlers></command>"
        ));
    }
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props><uo:v xsi:nil=\"true\"/>");
    out.push_str(EMPTY_VALUE_LIST);
    out.push_str("<uo:v>false</uo:v><uo:v>false</uo:v>");
    out.push_str(EMPTY_VALUE_LIST);
    out.push_str("<uo:v/><uo:v>false</uo:v><uo:v>false</uo:v></props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<cd><t id=\"2\"><ccn>valueList</ccn></t></cd><dd><m ce=\"1\"/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>UniversalListOutput/Такси/НастройкиОкнаТонкогоКлиента</wokey>");
    out.push_str("<ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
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
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(1),
        fid,
        form_id: OUTPUT_FORM_ID.into(),
        form,
        descr: Descr {
            structures: vec![Structure {
                name: "root".into(),
                fields: vec![
                    field(3, "OnlySelected", BOOLEAN),
                    field(4, "WithChildren", BOOLEAN),
                    field(6, "DocumentTypeString", STRING),
                    field(7, "ShowOnlySelected", BOOLEAN),
                    field(8, "ShowWithChildren", BOOLEAN),
                ],
            }],
            collections: Vec::new(),
            trees: Vec::new(),
            modes: Default::default(),
        }
        .into(),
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

const SPREADSHEET_DOCUMENT_TYPE: &str = "e555a6fe-768f-476a-bf4b-1d945aa56099";

struct OutputColumn {
    path: String,
    width: u32,
    master: bool,
    header: String,
    align: String,
    header_text: String,
    header_back: String,
    font: String,
    text: String,
    back: String,
}

pub(crate) struct OutputAsk {
    pub(crate) fid: String,
    pub(crate) table: i32,
    columns: Vec<OutputColumn>,
    pub(crate) source: Option<i32>,
    border: String,
}

pub(crate) fn read_output(body: &[u8]) -> Result<OutputAsk, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("outputUL: not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(format!("outputUL: {e}")))?;
    let r = doc.root_element();
    let refuse = |what: &str| QueryError::Unobserved(format!("outputUL {what}"));
    let kid = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .and_then(|c| c.text())
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    if kid(r, "docType") != SPREADSHEET_DOCUMENT_TYPE {
        return Err(refuse("to a document other than a spreadsheet"));
    }
    if r.children()
        .find(|c| c.tag_name().name() == "list")
        .and_then(|l| l.attribute("ChangeState"))
        != Some("0")
    {
        return Err(refuse("of a list with changed settings"));
    }
    if kid(r, "hl") != "true" || kid(r, "vl") != "true" {
        return Err(refuse("without its lines"));
    }
    if let Some(p) = r.children().find(|c| c.tag_name().name() == "period")
        && (kid(p, "startDate") != "0001-01-01T00:00:00"
            || kid(p, "endDate") != "0001-01-01T00:00:00")
    {
        return Err(refuse("of a list with a period"));
    }
    let mut columns = Vec::new();
    for c in r.children().filter(|c| c.tag_name().name() == "colInfo") {
        let font = c
            .children()
            .find(|f| f.tag_name().name() == "hf")
            .map(|f| {
                let mut a = String::new();
                for name in [
                    "faceName",
                    "height",
                    "bold",
                    "italic",
                    "underline",
                    "strikeout",
                    "kind",
                    "scale",
                ] {
                    if let Some(v) = f.attribute(name) {
                        let mut e = String::new();
                        super::xml::escape(v, &mut e);
                        a.push_str(&format!(" {name}=\"{e}\""));
                    }
                }
                a
            })
            .ok_or_else(|| refuse("of a column without the font of its header"))?;
        columns.push(OutputColumn {
            path: c.attribute("colPath").unwrap_or("").to_string(),
            width: c
                .attribute("w")
                .and_then(|w| w.parse().ok())
                .ok_or_else(|| refuse("of a column without its width"))?,
            master: c.attribute("master") == Some("true"),
            header: c.attribute("header").unwrap_or("").to_string(),
            align: c.attribute("ha").unwrap_or("Left").to_string(),
            header_text: kid(c, "htc"),
            header_back: kid(c, "hbc"),
            font,
            text: kid(c, "ctc"),
            back: kid(c, "cbc"),
        });
    }
    if columns.is_empty() {
        return Err(refuse("without columns"));
    }
    if columns.iter().any(|c| c.font != columns[0].font) {
        return Err(refuse("with the headers in several fonts"));
    }
    Ok(OutputAsk {
        fid: kid(r, "formUUID").to_lowercase(),
        table: kid(r, "tableId").parse().unwrap_or(0),
        columns,
        source: kid(r, "source").parse().ok(),
        border: kid(r, "bc"),
    })
}

pub(crate) fn output_answer(
    ask: &OutputAsk,
    rows: &super::rows::OutputRows,
    appearance: bool,
) -> String {
    use super::xml::escape;
    let mut formats: Vec<String> = Vec::new();
    let mut format = |f: String| -> usize {
        match formats.iter().position(|x| *x == f) {
            Some(i) => i + 1,
            None => {
                formats.push(f);
                formats.len()
            }
        }
    };
    let esc = |v: &str| {
        let mut e = String::new();
        escape(v, &mut e);
        e
    };
    let widths: Vec<usize> = ask
        .columns
        .iter()
        .map(|c| {
            format(format!(
                "<mxl:format><mxl:width>{}</mxl:width></mxl:format>",
                c.width * 8
            ))
        })
        .collect();
    let border = esc(&ask.border);
    let text_of = |v: &str| {
        v.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let cell = |text: &str, f: usize| {
        if text.is_empty() {
            format!("<mxl:c><mxl:c><mxl:f>{f}</mxl:f><mxl:tl/></mxl:c></mxl:c>")
        } else {
            format!(
                "<mxl:c><mxl:c><mxl:f>{f}</mxl:f><mxl:tl><v8:item><v8:lang>#</v8:lang><v8:content>{}</v8:content>\
</v8:item></mxl:tl></mxl:c></mxl:c>",
                text_of(text)
            )
        }
    };
    let mut body = String::new();
    body.push_str("<mxl:rowsItem><mxl:index>0</mxl:index><mxl:row>");
    for c in &ask.columns {
        let f = format(format!(
            "<mxl:format><mxl:font>0</mxl:font><mxl:border>0</mxl:border><mxl:borderColor>{border}</mxl:borderColor>\
<mxl:horizontalAlignment>{}</mxl:horizontalAlignment><mxl:verticalAlignment>Top</mxl:verticalAlignment>\
<mxl:textColor>{}</mxl:textColor><mxl:backColor>{}</mxl:backColor></mxl:format>",
            esc(&c.align),
            esc(&c.header_text),
            esc(&c.header_back)
        ));
        body.push_str(&cell(&c.header, f));
    }
    body.push_str("</mxl:row></mxl:rowsItem>");
    for (i, row) in rows.iter().enumerate() {
        body.push_str(&format!(
            "<mxl:rowsItem><mxl:index>{}</mxl:index><mxl:row>",
            i + 1
        ));
        for (c, (text, color)) in ask.columns.iter().zip(row) {
            let f = format(format!(
                "<mxl:format><mxl:border>0</mxl:border><mxl:borderColor>{border}</mxl:borderColor>\
<mxl:horizontalAlignment>Auto</mxl:horizontalAlignment><mxl:verticalAlignment>Top</mxl:verticalAlignment>\
<mxl:textColor>{}</mxl:textColor><mxl:backColor>{}</mxl:backColor>{}</mxl:format>",
                esc(color.as_deref().unwrap_or(&c.text)),
                esc(&c.back),
                if c.master {
                    "<mxl:autoIndent>2</mxl:autoIndent>"
                } else {
                    ""
                }
            ));
            body.push_str(&cell(text, f));
        }
        body.push_str("</mxl:row></mxl:rowsItem>");
    }
    let default = format("<mxl:format><mxl:width>72</mxl:width></mxl:format>".to_string());
    let height = rows.len() + 1;
    let mut out = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" ",
    );
    if appearance {
        out.push_str(
            "xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><result xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xsi:type=\"mxl:SpreadsheetDocument\">",
        );
    } else {
        out.push_str(
            "xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><result xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"mxl:SpreadsheetDocument\">",
        );
    }
    out.push_str(&format!(
        "<mxl:columns><mxl:size>{}</mxl:size>",
        ask.columns.len()
    ));
    for (i, f) in widths.iter().enumerate() {
        out.push_str(&format!(
            "<mxl:columnsItem><mxl:index>{i}</mxl:index><mxl:column><mxl:formatIndex>{f}</mxl:formatIndex></mxl:column>\
</mxl:columnsItem>"
        ));
    }
    out.push_str("</mxl:columns>");
    out.push_str(&body);
    out.push_str(&format!(
        "<mxl:defaultFormatIndex>{default}</mxl:defaultFormatIndex><mxl:height>{height}</mxl:height>\
<mxl:vgRows>{height}</mxl:vgRows><mxl:viewSettings><mxl:currentColumn>0</mxl:currentColumn><mxl:currentRow>0</mxl:currentRow>\
<mxl:scale>100</mxl:scale><mxl:showGrid>true</mxl:showGrid><mxl:showHeaders>true</mxl:showHeaders><mxl:showNames>false</mxl:showNames>\
<mxl:showGroups>true</mxl:showGroups><mxl:showGroupsText>true</mxl:showGroupsText><mxl:showPageBreaks>false</mxl:showPageBreaks>\
<mxl:blackAndWhite>false</mxl:blackAndWhite><mxl:fixedRow>1</mxl:fixedRow><mxl:fixationPointColumn>0</mxl:fixationPointColumn>\
<mxl:fixationPointRow>0</mxl:fixationPointRow><mxl:topFixationPointColumn>0</mxl:topFixationPointColumn>\
<mxl:topFixationPointRow>0</mxl:topFixationPointRow><mxl:screenBeginPointColumn>0</mxl:screenBeginPointColumn>\
<mxl:screenBeginPointRow>0</mxl:screenBeginPointRow><mxl:showNamedRowsAndColumns>false</mxl:showNamedRowsAndColumns>\
<mxl:showNamedRowsAndColumnsText>false</mxl:showNamedRowsAndColumnsText><mxl:currentLanguage/><mxl:showComments>false</mxl:showComments>\
</mxl:viewSettings><mxl:line width=\"1\" gap=\"false\"><v8ui:style xsi:type=\"v8ui:SpreadsheetDocumentCellLineType\">Solid</v8ui:style>\
</mxl:line><mxl:font{}/>",
        ask.columns[0].font
    ));
    for f in &formats {
        out.push_str(f);
    }
    out.push_str("</result></response>");
    out
}

pub(crate) fn output_paths(ask: &OutputAsk) -> Vec<String> {
    ask.columns.iter().map(|c| c.path.clone()).collect()
}

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tKinds = Items.DocumentTypeElement.ChoiceList;\r\n\
\tKinds.Clear();\r\n\
\tFor Each Kind In AvailableDocumentTypes Do\r\n\
\t\tKinds.Add(Kind.Presentation, , Kind.Check, Kind.Picture);\r\n\
\tEndDo;\r\n\
\tIf AvailableDocumentTypes.Count() > 0 Then\r\n\
\t\tDocumentTypeString = AvailableDocumentTypes[0].Presentation;\r\n\
\tEndIf;\r\n\
\tItems.OnlySelectedElement.Visible = ShowOnlySelected;\r\n\
\tItems.WithChildrenElement.Visible = ShowWithChildren;\r\n\
\tItems.OptionsControlGroup.Visible = ShowOnlySelected Or ShowWithChildren;\r\n\
\tModified = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure DocumentTypeElementOnChange(Item)\r\n\
\tModified = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OnlySelectedElementOnChange(Item)\r\n\
\tModified = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure WithSubElementsElementOnChange(Item)\r\n\
\tModified = False;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure OkВыполнить()\r\n\
\tNamed = Upper(DocumentTypeString);\r\n\
\tFor Each Kind In AvailableDocumentTypes Do\r\n\
\t\tIf Upper(Kind.Presentation) = Named Then\r\n\
\t\t\tDocumentType = Kind.Value;\r\n\
\t\t\tClose(1);\r\n\
\t\t\tReturn;\r\n\
\t\tEndIf;\r\n\
\tEndDo;\r\n\
\tShowMessageBox(, NStr(\"ru = 'Тип документа указан не верно!'\"));\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}\r\n";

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
