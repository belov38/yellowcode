use appobj::Application;
use bsl_vm::{Arg, Execution, Value};
use md_model::MdKind;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, leaf};

pub(crate) const ALL_FUNCTIONS_KEY: &str = "sysForm:AllFunctionsForm";
const ALL_FUNCTIONS_UUID: &str = "bf98db9c-c0d8-4df5-bff2-207013a59bf5";
pub(crate) const ALL_FUNCTIONS_FORM_ID: &str = "urn:form:sys:bf98db9c-c0d8-4df5-bff2-207013a59bf5";
const MOD_CTX: &str = "urn:module:sysform:bf98db9c-c0d8-4df5-bff2-207013a59bf5@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:bf98db9c-c0d8-4df5-bff2-207013a59bf5@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";
const TABLE_ID: u32 = 98;

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:app="http://v8.1c.ru/8.2/managed-application/core" xmlns:cfg="http://v8.1c.ru/8.1/data/enterprise/current-config" xmlns:dcscor="http://v8.1c.ru/8.1/data-composition-system/core" xmlns:dcssch="http://v8.1c.ru/8.1/data-composition-system/schema" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:ent="http://v8.1c.ru/8.1/data/enterprise" xmlns:lf="http://v8.1c.ru/8.2/managed-application/logform" xmlns:pal="http://v8.1c.ru/8.1/data/ui/colors/palette" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:sys="http://v8.1c.ru/8.1/data/ui/fonts/system" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:web="http://v8.1c.ru/8.1/data/ui/colors/web" xmlns:win="http://v8.1c.ru/8.1/data/ui/colors/windows" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Функции для технического специалиста</v8:content>
</v8:item>
</Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<AutoTitle>false</AutoTitle>
<Group>Vertical</Group>
<Customizable>false</Customizable>
<CommandBarLocation>None</CommandBarLocation>
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandSet>
<ExcludedCommand>Abort</ExcludedCommand>
<ExcludedCommand>Cancel</ExcludedCommand>
<ExcludedCommand>Close</ExcludedCommand>
<ExcludedCommand>Ignore</ExcludedCommand>
<ExcludedCommand>No</ExcludedCommand>
<ExcludedCommand>OK</ExcludedCommand>
<ExcludedCommand>RestoreValues</ExcludedCommand>
<ExcludedCommand>Retry</ExcludedCommand>
<ExcludedCommand>SaveValues</ExcludedCommand>
<ExcludedCommand>Yes</ExcludedCommand>
</CommandSet>
<ShowTitle>false</ShowTitle>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1">
<Autofill>false</Autofill>
<ChildItems>
<Button name="FormHelpV85" id="144">
<Type>CommandBarButton</Type>
<CommandName>Form.StandardCommand.Help</CommandName>
<LocationInCommandBar>InCommandBar</LocationInCommandBar>
<ExtendedTooltip name="FormHelpV85ExtendedTooltip" id="145"/>
</Button>
</ChildItems>
</AutoCommandBar>
<Events>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Table name="Table" id="98">
<Representation>Tree</Representation>
<CommandBarLocation>Top</CommandBarLocation>
<ReadOnly>true</ReadOnly>
<SkipOnInput>false</SkipOnInput>
<ChangeRowOrder>false</ChangeRowOrder>
<Width>60</Width>
<HeightInTableRows>20</HeightInTableRows>
<ChoiceMode>true</ChoiceMode>
<SelectionMode>SingleRow</SelectionMode>
<RowSelectionMode>Row</RowSelectionMode>
<Header>false</Header>
<HorizontalLinesBWA>false</HorizontalLinesBWA>
<VerticalLinesBWA>false</VerticalLinesBWA>
<UseAlternationRowColorBWA>false</UseAlternationRowColorBWA>
<AutoAddIncomplete>false</AutoAddIncomplete>
<AutoMarkIncomplete>false</AutoMarkIncomplete>
<SearchOnInput>Use</SearchOnInput>
<RowActionsShowType>ShowOnHover</RowActionsShowType>
<FileDragMode>AsFile</FileDragMode>
<DataPath>MetadataTree</DataPath>
<RowPictureDataPath>MetadataTree.Picture</RowPictureDataPath>
<CommandSet>
<ExcludedCommand>Add</ExcludedCommand>
<ExcludedCommand>Change</ExcludedCommand>
<ExcludedCommand>Choose</ExcludedCommand>
<ExcludedCommand>Copy</ExcludedCommand>
<ExcludedCommand>CopyToClipboard</ExcludedCommand>
<ExcludedCommand>Delete</ExcludedCommand>
<ExcludedCommand>EndEdit</ExcludedCommand>
<ExcludedCommand>HierarchicalList</ExcludedCommand>
<ExcludedCommand>List</ExcludedCommand>
<ExcludedCommand>MoveDown</ExcludedCommand>
<ExcludedCommand>MoveUp</ExcludedCommand>
<ExcludedCommand>OutputList</ExcludedCommand>
<ExcludedCommand>SearchEverywhere</ExcludedCommand>
<ExcludedCommand>ShowRowRearrangement</ExcludedCommand>
<ExcludedCommand>SortListAsc</ExcludedCommand>
<ExcludedCommand>SortListDesc</ExcludedCommand>
<ExcludedCommand>Tree</ExcludedCommand>
</CommandSet>
<ViewStatusLocation>Top</ViewStatusLocation>
<ContextMenu name="TableКонтекстноеМеню" id="99">
<ChildItems>
<Button name="CommandOpen1" id="103">
<Type>CommandBarButton</Type>
<Representation>PictureAndText</Representation>
<DefaultButton>true</DefaultButton>
<SkipOnInput>false</SkipOnInput>
<CommandName>Form.Command.CommandOpen</CommandName>
<LocationInCommandBar>InCommandBarAndInAdditionalSubmenu</LocationInCommandBar>
<ButtonImportance>Main</ButtonImportance>
<ExtendedTooltip name="CommandOpen1ExtendedTooltip" id="109"/>
</Button>
</ChildItems>
</ContextMenu>
<AutoCommandBar name="TableКоманднаяПанель" id="100">
<Autofill>false</Autofill>
<ChildItems>
<Button name="CommandOpen" id="94">
<Type>CommandBarButton</Type>
<Representation>PictureAndText</Representation>
<DefaultButton>true</DefaultButton>
<SkipOnInput>false</SkipOnInput>
<CommandName>Form.Command.CommandOpen</CommandName>
<LocationInCommandBar>InCommandBarAndInAdditionalSubmenu</LocationInCommandBar>
<ButtonImportance>Main</ButtonImportance>
<ExtendedTooltip name="CommandOpenExtendedTooltip" id="108"/>
</Button>
<Button name="FormHelp" id="114">
<Type>CommandBarButton</Type>
<CommandName>Form.StandardCommand.Help</CommandName>
<LocationInCommandBar>InCommandBarAndInAdditionalSubmenu</LocationInCommandBar>
<ExtendedTooltip name="FormHelpExtendedTooltip" id="115"/>
</Button>
<SearchStringAddition name="SearchStr" id="133">
<AdditionSource>
<Item>Table</Item>
<Type>SearchStringRepresentation</Type>
</AdditionSource>
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Search str</v8:content>
</v8:item>
</Title>
<ContextMenu name="SearchStrКонтекстноеМеню" id="134"/>
<ExtendedTooltip name="SearchStrРасширеннаяПодсказка" id="135"/>
</SearchStringAddition>
</ChildItems>
</AutoCommandBar>
<ExtendedTooltip name="TableExtendedTooltip" id="110"/>
<SearchStringAddition name="TableSearchString" id="116">
<AdditionSource>
<Item>Table</Item>
<Type>SearchStringRepresentation</Type>
</AdditionSource>
<ContextMenu name="TableSearchStringContextMenu" id="117"/>
<ExtendedTooltip name="TableSearchStringExtendedTooltip" id="118"/>
</SearchStringAddition>
<ViewStatusAddition name="TableViewStatus" id="119">
<AdditionSource>
<Item>Table</Item>
<Type>ViewStatusRepresentation</Type>
</AdditionSource>
<ContextMenu name="TableViewStatusContextMenu" id="120"/>
<ExtendedTooltip name="TableViewStatusExtendedTooltip" id="121"/>
</ViewStatusAddition>
<SearchControlAddition name="TableSearchControl" id="122">
<AdditionSource>
<Item>Table</Item>
<Type>SearchControl</Type>
</AdditionSource>
<ContextMenu name="TableSearchControlContextMenu" id="123"/>
<ExtendedTooltip name="TableSearchControlExtendedTooltip" id="124"/>
</SearchControlAddition>
<Events>
<Event name="Selection">TableSelection</Event>
</Events>
<ChildItems>
<InputField name="Name" id="101">
<DataPath>MetadataTree.Name</DataPath>
<WarningOnEditRepresentation>DontShow</WarningOnEditRepresentation>
<Wrap>false</Wrap>
<ContextMenu name="NameКонтекстноеМеню" id="102"/>
<ExtendedTooltip name="NameExtendedTooltip" id="113"/>
</InputField>
</ChildItems>
</Table>
</ChildItems>
<Attributes>
<Attribute name="MetadataTree" id="1">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Metadata tree</v8:content>
</v8:item>
</Title>
<Type>
<v8:Type>v8:ValueTree</v8:Type>
</Type>
<Columns>
<Column name="Name" id="1">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Имя</v8:content>
</v8:item>
</Title>
<Type>
<v8:Type>xs:string</v8:Type>
<v8:StringQualifiers>
<v8:Length>0</v8:Length>
<v8:AllowedLength>Variable</v8:AllowedLength>
</v8:StringQualifiers>
</Type>
</Column>
<Column name="Form" id="2">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Form</v8:content>
</v8:item>
</Title>
<Type>
<v8:Type>xs:string</v8:Type>
<v8:StringQualifiers>
<v8:Length>0</v8:Length>
<v8:AllowedLength>Variable</v8:AllowedLength>
</v8:StringQualifiers>
</Type>
</Column>
<Column name="Picture" id="3">
<Type>
<v8:Type>v8ui:Picture</v8:Type>
</Type>
</Column>
<Column name="Type" id="4">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Type</v8:content>
</v8:item>
</Title>
<Type>
<v8:Type>xs:string</v8:Type>
<v8:StringQualifiers>
<v8:Length>0</v8:Length>
<v8:AllowedLength>Variable</v8:AllowedLength>
</v8:StringQualifiers>
</Type>
</Column>
<Column name="PictureIndex" id="5">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Picture index</v8:content>
</v8:item>
</Title>
<Type>
<v8:Type>xs:decimal</v8:Type>
<v8:NumberQualifiers>
<v8:Digits>10</v8:Digits>
<v8:FractionDigits>0</v8:FractionDigits>
<v8:AllowedSign>Any</v8:AllowedSign>
</v8:NumberQualifiers>
</Type>
</Column>
</Columns>
</Attribute>
<Attribute name="SelectedForm" id="2">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Selected form</v8:content>
</v8:item>
</Title>
<Type>
<v8:Type>xs:string</v8:Type>
<v8:StringQualifiers>
<v8:Length>0</v8:Length>
<v8:AllowedLength>Variable</v8:AllowedLength>
</v8:StringQualifiers>
</Type>
</Attribute>
</Attributes>
<Commands>
<Command name="CommandOpen" id="1">
<Title>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Открыть</v8:content>
</v8:item>
</Title>
<ToolTip>
<v8:item>
<v8:lang>ru</v8:lang>
<v8:content>Открыть форму</v8:content>
</v8:item>
</ToolTip>
<Picture>
<xr:Ref>StdPicture.InputFieldOpen</xr:Ref>
<xr:LoadTransparent>true</xr:LoadTransparent>
</Picture>
<Action>CommandOpen</Action>
<CurrentRowUse>Use</CurrentRowUse>
<AssociatedTableElementId xsi:type="xs:string">Table</AssociatedTableElementId>
<ActionPurpose>Finish</ActionPurpose>
</Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: ALL_FUNCTIONS_KEY,
    uuid: ALL_FUNCTIONS_UUID,
    name: "AllFunctionsForm",
    form_xml: PLATFORM_FORM_XML,
    last_id: 170,
    collections_first: false,
    row_actions: true,
};

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure CommandOpen(Command)\r\n\
\tIf CanOpen() Then\r\n\
\t\tSelectedForm = Items.Table.CurrentData.Form;\r\n\
\t\tClose(True);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure TableSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tIf CanOpen() Then\r\n\
\t\tStandardProcessing = False;\r\n\
\t\tSelectedForm = Items.Table.CurrentData.Form;\r\n\
\t\tClose(True);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Function CanOpen()\r\n\
\tReturn Items.Table.CurrentData <> Undefined And Items.Table.CurrentData.Form <> \"\";\r\n\
EndFunction\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

struct Group {
    title: &'static str,
    kind: Option<MdKind>,
    collection: &'static str,
    suffix: &'static str,
    ty: &'static str,
    picture: &'static str,
}

const GROUPS: &[Group] = &[
    Group {
        title: "Константы",
        kind: Some(MdKind::Constant),
        collection: "Константы",
        suffix: ".ConstantsForm",
        ty: "Form",
        picture: "Constant",
    },
    Group {
        title: "Справочники",
        kind: Some(MdKind::Catalog),
        collection: "Справочники",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "Catalog",
    },
    Group {
        title: "Документы",
        kind: Some(MdKind::Document),
        collection: "Документы",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "Document",
    },
    Group {
        title: "Журналы документов",
        kind: Some(MdKind::DocumentJournal),
        collection: "ЖурналыДокументов",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "DocumentJournal",
    },
    Group {
        title: "Отчеты",
        kind: Some(MdKind::Report),
        collection: "Отчеты",
        suffix: ".Form",
        ty: "Form",
        picture: "Report",
    },
    Group {
        title: "Обработки",
        kind: Some(MdKind::DataProcessor),
        collection: "Обработки",
        suffix: ".Form",
        ty: "Form",
        picture: "DataProcessor",
    },
    Group {
        title: "Планы видов характеристик",
        kind: Some(MdKind::ChartOfCharacteristicTypes),
        collection: "ПланыВидовХарактеристик",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "ChartOfCharacteristicTypes",
    },
    Group {
        title: "Планы счетов",
        kind: Some(MdKind::ChartOfAccounts),
        collection: "ПланыСчетов",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "ChartOfAccounts",
    },
    Group {
        title: "Планы видов расчета",
        kind: Some(MdKind::ChartOfCalculationTypes),
        collection: "ПланыВидовРасчета",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "ChartOfCalculationTypes",
    },
    Group {
        title: "Регистры сведений",
        kind: Some(MdKind::InformationRegister),
        collection: "РегистрыСведений",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "InformationRegister",
    },
    Group {
        title: "Регистры накопления",
        kind: Some(MdKind::AccumulationRegister),
        collection: "РегистрыНакопления",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "AccumulationRegister",
    },
    Group {
        title: "Регистры бухгалтерии",
        kind: Some(MdKind::AccountingRegister),
        collection: "РегистрыБухгалтерии",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "AccountingRegister",
    },
    Group {
        title: "Регистры расчета",
        kind: Some(MdKind::CalculationRegister),
        collection: "РегистрыРасчета",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "CalculationRegister",
    },
    Group {
        title: "Бизнес процессы",
        kind: Some(MdKind::BusinessProcess),
        collection: "БизнесПроцессы",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "BusinessProcess",
    },
    Group {
        title: "Задачи",
        kind: Some(MdKind::Task),
        collection: "Задачи",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "Task",
    },
    Group {
        title: "Внешние источники данных",
        kind: Some(MdKind::ExternalDataSource),
        collection: "ВнешниеИсточникиДанных",
        suffix: "",
        ty: "",
        picture: "ExternalDataSource",
    },
    Group {
        title: "Планы обмена",
        kind: Some(MdKind::ExchangePlan),
        collection: "ПланыОбмена",
        suffix: ".ListForm",
        ty: "ListForm",
        picture: "ExchangePlan",
    },
    Group {
        title: "Стандартные",
        kind: None,
        collection: "",
        suffix: "",
        ty: "",
        picture: "Form",
    },
];

struct Row {
    name: String,
    form: String,
    ty: &'static str,
    picture: &'static str,
}

pub(crate) fn is_all_functions_key(key: &str) -> bool {
    key == ALL_FUNCTIONS_KEY || key.eq_ignore_ascii_case(ALL_FUNCTIONS_FORM_ID)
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

fn vm(e: &bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(e))
}

fn group_rows(app: &Application, ex: &mut Execution, g: &Group) -> Result<Vec<Row>, QueryError> {
    let Some(kind) = g.kind else {
        return Ok(Vec::new());
    };
    let cfg = &app.model().config;
    let names: Vec<&str> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == kind)
        .map(|o| o.name.as_str())
        .collect();
    if names.is_empty() {
        return Ok(Vec::new());
    }
    if kind == MdKind::ExternalDataSource {
        return Err(QueryError::Unobserved(
            "the external data sources of the form sysForm:AllFunctionsForm".into(),
        ));
    }
    let md = ex.global_property("Метаданные").map_err(|e| vm(&e))?;
    let coll = ex.get_member(&md, g.collection).map_err(|e| vm(&e))?;
    let list = ex
        .construct_by_name("СписокЗначений", &mut [])
        .map_err(|e| vm(&e))?;
    let mut rows = Vec::new();
    for name in names {
        let o = ex.get_member(&coll, name).map_err(|e| vm(&e))?;
        let view = ex
            .call_global(
                "ПравоДоступа",
                &mut [Arg::Val(Value::from("Просмотр")), Arg::Val(o.clone())],
            )
            .map_err(|e| vm(&e))?;
        if !matches!(view, Value::Bool(true)) {
            continue;
        }
        let shown = match ex
            .call_method(&o, "Представление", &mut [], true)
            .map_err(|e| vm(&e))?
        {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        let full = match ex
            .call_method(&o, "ПолноеИмя", &mut [], true)
            .map_err(|e| vm(&e))?
        {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        ex.call_method(
            &list,
            "Добавить",
            &mut [
                Arg::Val(Value::from(shown.as_str())),
                Arg::Val(Value::from(rows.len().to_string().as_str())),
            ],
            false,
        )
        .map_err(|e| vm(&e))?;
        rows.push(Row {
            name: shown,
            form: format!("{full}{}", g.suffix),
            ty: g.ty,
            picture: g.picture,
        });
    }
    ex.call_method(&list, "СортироватьПоЗначению", &mut [], false)
        .map_err(|e| vm(&e))?;
    let mut order = Vec::with_capacity(rows.len());
    let count = match ex
        .call_method(&list, "Количество", &mut [], true)
        .map_err(|e| vm(&e))?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    for i in 0..count {
        let item = ex
            .call_method(
                &list,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(|e| vm(&e))?;
        let p = match ex.get_member(&item, "Представление").map_err(|e| vm(&e))? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        order.push(
            p.parse::<usize>()
                .map_err(|_| QueryError::Unobserved("the order of the tree".into()))?,
        );
    }
    let mut taken: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    Ok(order
        .into_iter()
        .filter_map(|i| taken.get_mut(i).and_then(Option::take))
        .collect())
}

fn write_row(
    out: &mut String,
    id: &mut u32,
    name: &str,
    form: &str,
    picture: &str,
    ty: &str,
    children: &[Row],
) {
    out.push_str(&format!("<uo:item id=\"{id}\">"));
    *id += 1;
    leaf(out, "uo:v", &[], name);
    leaf(out, "uo:v", &[], form);
    out.push_str(&format!("<uo:v t=\"false\" ref=\"v8ui:{picture}\"/>"));
    leaf(out, "uo:v", &[], ty);
    out.push_str("<uo:v>0</uo:v>");
    for r in children {
        write_row(out, id, &r.name, &r.form, r.picture, r.ty, &[]);
    }
    out.push_str("</uo:item>");
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let mut groups = Vec::with_capacity(GROUPS.len());
    for g in GROUPS {
        groups.push((g, group_rows(app, ex, g)?));
    }
    let fid = uuid_of(format!("fid:{ALL_FUNCTIONS_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, FORM.name, PLATFORM_FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{ALL_FUNCTIONS_KEY}: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let descr = super::descr::descr_of(&app.model().config, ALL_FUNCTIONS_FORM_ID)
        .map_err(|e| QueryError::Unobserved(format!("{ALL_FUNCTIONS_KEY}: {e:?}")))?;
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
    leaf(&mut out, "id", &[], ALL_FUNCTIONS_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], FORM.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/AllFunctions.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd>\
<proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"FillTree\" params=\"2\"/>\
<proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"OnCreateAtServer\" params=\"2\"/>\
</srvMtd></methods></moduleIds>",
    );
    out.push_str("<property id=\"1\"/><property id=\"2\"/>");
    out.push_str(&format!(
        "<command id=\"1:{COMMANDS}\" name=\"CommandOpen\" currentRowUse=\"Use\" \
associatedTableElementId=\"{TABLE_ID}\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandOpen\" callType=\"Before\"/></lf:handlers></command>"
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props><uo:v>");
    let mut id = 0u32;
    for (g, rows) in &groups {
        write_row(&mut out, &mut id, g.title, "", g.picture, "", rows);
    }
    out.push_str("</uo:v><uo:v/></props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str(&format!(
        "<cd><t id=\"{TABLE_ID}\"><ccn>universalTree</ccn></t></cd>"
    ));
    out.push_str(&format!("<dd><m ce=\"{TABLE_ID}\"/></dd>"));
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>{}/Такси/НастройкиОкнаТонкогоКлиента</wokey>",
        FORM.name
    ));
    out.push_str("<ucDsc/>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(TABLE_ID as i32),
        fid,
        form_id: ALL_FUNCTIONS_FORM_ID.into(),
        form,
        descr,
        lists: Vec::new(),
        counters: super::call::Counters::default(),
        writes: std::cell::Cell::new(0),
        spec_items: spec.desc.items,
        created_base: None,
        events: Vec::new(),
        main: None,
        constants: false,
        owner: None,
        source: Vec::new(),
        dd: std::cell::RefCell::new(String::new()),
        methods: (
            vec!["FillTree".to_string(), "OnCreateAtServer".to_string()],
            Vec::new(),
        ),
        properties: Vec::new(),
        added_lines: Default::default(),
    };
    Ok((out, opened))
}
