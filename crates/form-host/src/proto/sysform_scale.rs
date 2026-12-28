use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Field, FieldKind, FieldType, NUMBER, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, leaf};

pub(crate) const SCALE_KEY: &str = "sysForm:ScaleForm";
const SCALE_UUID: &str = "308aef5a-290c-4e0c-b521-c8abb670b490";
pub(crate) const SCALE_FORM_ID: &str = "urn:form:sys:308aef5a-290c-4e0c-b521-c8abb670b490";
const MOD_CTX: &str = "urn:module:sysform:308aef5a-290c-4e0c-b521-c8abb670b490@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:308aef5a-290c-4e0c-b521-c8abb670b490@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xr="http://v8.1c.ru/8.3/xcf/readable" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Масштаб</v8:content></v8:item></Title>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<VerticalSpacing>None</VerticalSpacing>
<BaseFontVariant>Normal</BaseFontVariant>
<CommandBarLocation>None</CommandBarLocation>
<ShowCommandBar>false</ShowCommandBar>
<AutoCommandBar name="FormCommandBar" id="-1"/>
<Events>
<Event name="OnOpen">OnOpen</Event>
</Events>
<ChildItems>
<UsualGroup name="Группа1" id="40">
<Group>Vertical</Group>
<VerticalSpacing>None</VerticalSpacing>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<ExtendedTooltip name="Группа1РасширеннаяПодсказка" id="41"/>
<ChildItems>
<UsualGroup name="MainGroup" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Main group</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Main group</v8:content></v8:item></ToolTip>
<VerticalStretch>true</VerticalStretch>
<Group>Horizontal</Group>
<VerticalAlign>Center</VerticalAlign>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<BackColor>#FFFFFF</BackColor>
<ExtendedTooltip name="MainGroupExtendedTooltip" id="2"/>
<ChildItems>
<PictureDecoration name="Decoration1" id="17">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Decoration1</v8:content></v8:item></Title>
<Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="Decoration1КонтекстноеМеню" id="18"/>
<ExtendedTooltip name="Decoration1РасширеннаяПодсказка" id="19"/>
</PictureDecoration>
<LabelDecoration name="DecorationSmaller" id="3">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Мельче</v8:content></v8:item></Title>
<Height>2</Height>
<GroupVerticalAlign>Center</GroupVerticalAlign>
<VerticalAlign>Center</VerticalAlign>
<ContextMenu name="DecorationSmallerContextMenu" id="4"/>
<ExtendedTooltip name="DecorationSmallerExtendedTooltip" id="5"/>
</LabelDecoration>
<TrackBarField name="FieldScale" id="6">
<DataPath>ScaleObj</DataPath>
<TitleLocation>None</TitleLocation>
<Width>24</Width>
<Height>3</Height>
<MinValue>50</MinValue>
<MaxValue>400</MaxValue>
<Step>10</Step>
<LargeStep>50</LargeStep>
<MarkingStep>50</MarkingStep>
<MarkingAppearance>TopLeft</MarkingAppearance>
<ContextMenu name="FieldScaleContextMenu" id="7"/>
<ExtendedTooltip name="FieldScaleExtendedTooltip" id="8"/>
<Events><Event name="OnChange">FieldScaleOnChange</Event></Events>
</TrackBarField>
<LabelDecoration name="DecorationLarger" id="9">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Крупнее</v8:content></v8:item></Title>
<Height>2</Height>
<GroupVerticalAlign>Center</GroupVerticalAlign>
<VerticalAlign>Center</VerticalAlign>
<ContextMenu name="DecorationLargerContextMenu" id="10"/>
<ExtendedTooltip name="DecorationLargerExtendedTooltip" id="11"/>
</LabelDecoration>
<PictureDecoration name="Decoration2" id="34">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Decoration2</v8:content></v8:item></Title>
<Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="Decoration2КонтекстноеМеню" id="35"/>
<ExtendedTooltip name="Decoration2РасширеннаяПодсказка" id="36"/>
</PictureDecoration>
</ChildItems>
</UsualGroup>
</ChildItems>
</UsualGroup>
<UsualGroup name="ButtonGroup" id="58">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Button group</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Button group</v8:content></v8:item></ToolTip>
<HorizontalStretch>true</HorizontalStretch>
<Group>Horizontal</Group>
<HorizontalAlign>Right</HorizontalAlign>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ScrollOnCompress>true</ScrollOnCompress>
<BackColor>#F2F2F2</BackColor>
<ExtendedTooltip name="ButtonGroupExtendedTooltip" id="59"/>
<ChildItems>
<Button name="ApplyToAll" id="42">
<Type>UsualButton</Type>
<CommandName>Form.Command.ApplyToAll</CommandName>
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Установить для всех</v8:content></v8:item></Title>
<ExtendedTooltip name="ApplyToAllExtendedTooltip" id="43"/>
</Button>
<PictureDecoration name="Decoration3" id="37">
<Title formatted="false"><v8:item><v8:lang>ru</v8:lang><v8:content>Decoration3</v8:content></v8:item></Title>
<Picture><xr:Abs>Picture.png</xr:Abs><xr:LoadTransparent>false</xr:LoadTransparent></Picture>
<FileDragMode>AsFile</FileDragMode>
<ContextMenu name="Decoration3КонтекстноеМеню" id="38"/>
<ExtendedTooltip name="Decoration3РасширеннаяПодсказка" id="39"/>
</PictureDecoration>
</ChildItems>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="ScaleObj" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Scale obj</v8:content></v8:item></Title><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>3</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="ExtObj" id="3"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Ext obj</v8:content></v8:item></Title><Type/></Attribute>
</Attributes>
<Commands>
<Command name="ApplyToAll" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Apply to all</v8:content></v8:item></Title><Action>ApplyToAll</Action><CurrentRowUse>DontUse</CurrentRowUse></Command>
<Command name="Команда1" id="2"><CurrentRowUse>DontUse</CurrentRowUse></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: SCALE_KEY,
    uuid: SCALE_UUID,
    name: "ScaleForm",
    form_xml: PLATFORM_FORM_XML,
    last_id: 60,
    collections_first: false,
    row_actions: false,
};

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="ScaleObj" id="1"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>3</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="ExtObj" id="3"/>
</Attributes>
</Form>"#;

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tScaleObj = ExtObj.ScaleObj;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure FieldScaleOnChange(Item)\r\n\
\tExtObj.ScaleObj = ScaleObj;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ApplyToAll(Command)\r\n\
\tExtObj.ApplyToAll = True;\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}";

const SPACER: &[u8] = include_bytes!("sysform_scale/spacer.png");

pub(crate) fn picture(path: &str) -> Option<&'static [u8]> {
    let q = path.split_once('?')?.1;
    let get = |k: &str| {
        q.split('&')
            .find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, b)| b))
    };
    let field = get("field")?.split_once(':')?;
    (get("form")?.eq_ignore_ascii_case(SCALE_FORM_ID)
        && get("prop")? == "pict"
        && field
            .1
            .eq_ignore_ascii_case("02023637-7868-4a5f-8576-835a76e0c9ba")
        && matches!(field.0, "17" | "34" | "37"))
    .then_some(SPACER)
}

pub(crate) fn is_scale_key(key: &str) -> bool {
    key == SCALE_KEY || key.eq_ignore_ascii_case(SCALE_FORM_ID)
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
    let field = |id: &str, name: &str, ty: FieldType| Field {
        id: id.into(),
        name: Some(name.into()),
        name_ru: None,
        read_only: false,
        ty: FieldKind::Value(ty),
    };
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![
                field(
                    "1",
                    "ScaleObj",
                    FieldType {
                        ids: vec![NUMBER.into()],
                        number: Some((3, 0, false)),
                        ..FieldType::default()
                    },
                ),
                field("3", "ExtObj", FieldType::default()),
            ],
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
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{SCALE_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, FORM.name, FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{SCALE_KEY}: {e}")))?;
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
    leaf(&mut out, "id", &[], SCALE_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], FORM.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/Scale.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("<methods/></moduleIds>");
    for id in [1, 3] {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    out.push_str(&format!(
        "<command id=\"1:{COMMANDS}\" name=\"ApplyToAll\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"ApplyToAll\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:{COMMANDS}\" name=\"Команда1\" currentRowUse=\"DontUse\">\
<lf:handlers><lf:handler handlerName=\"\" callType=\"Before\"/></lf:handlers></command>"
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props><uo:v>0</uo:v><uo:v xsi:nil=\"true\"/></props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m ce=\"6\"/></dd>");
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
        opening_ce: Some(6),
        fid,
        form_id: SCALE_FORM_ID.into(),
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
        methods: (Vec::new(), Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}
