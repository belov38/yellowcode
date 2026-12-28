use appobj::Application;
use bsl_vm::Execution;
use md_model::{Configuration, Value};

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Field, FieldKind, FieldType, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const HOME_KEY: &str = "sysForm:G5HomePlaceholder";
pub(crate) const HOME_FORM_ID: &str = "urn:form:sys:8b2419ec-619b-45de-9bbb-dc92d652aefc";

const PLATFORM_FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:v8ui="http://v8.1c.ru/8.1/data/ui" xmlns:style="http://v8.1c.ru/8.1/data/ui/style" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Начало</v8:content></v8:item></Title>
<AutoTitle>false</AutoTitle>
<WindowOpeningMode>DontBlock</WindowOpeningMode>
<Group>Vertical</Group>
<HorizontalAlign>Center</HorizontalAlign>
<VerticalAlign>Center</VerticalAlign>
<Customizable>false</Customizable>
<CommandBarLocation>Top</CommandBarLocation>
<ConversationsRepresentation>DontShow</ConversationsRepresentation>
<AutoCommandBar name="FormCommandBar" id="-1"/>
<Events>
<Event name="OnOpen">OnOpen</Event>
<Event name="OnCreateAtServer">OnCreateAtServer</Event>
</Events>
<ChildItems>
<Pages name="ConfLogoGroup" id="15">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo group</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo group</v8:content></v8:item></ToolTip>
<PagesRepresentation>None</PagesRepresentation>
<ToolTipRepresentation>None</ToolTipRepresentation>
<ExtendedTooltip name="ConfLogoGroupРасширеннаяПодсказка" id="16"/>
<ChildItems>
<Page name="ConfLogoPage" id="17">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo page</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo page</v8:content></v8:item></ToolTip>
<HorizontalAlign>Center</HorizontalAlign>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="ConfLogoPageРасширеннаяПодсказка" id="18"/>
<ChildItems>
<PictureField name="ConfLogo" id="5">
<DataPath>ConfLogo</DataPath>
<TitleLocation>None</TitleLocation>
<Width>11</Width>
<Height>2</Height>
<HorizontalStretch>false</HorizontalStretch>
<VerticalStretch>false</VerticalStretch>
<PictureSize>Proportionally</PictureSize>
<ContextMenu name="ConfLogoContextMenu" id="6"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="ConfLogoExtendedTooltip" id="7"/>
</PictureField>
</ChildItems>
</Page>
<Page name="ConfLogoPageWeb" id="19">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo page web</v8:content></v8:item></Title>
<ToolTip><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo page web</v8:content></v8:item></ToolTip>
<HorizontalAlign>Center</HorizontalAlign>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="ConfLogoPageWebРасширеннаяПодсказка" id="20"/>
<ChildItems>
<PictureField name="ConfLogoWeb" id="21">
<DataPath>ConfLogoWeb</DataPath>
<TitleLocation>None</TitleLocation>
<Width>11</Width>
<Height>2</Height>
<HorizontalStretch>false</HorizontalStretch>
<VerticalStretch>false</VerticalStretch>
<PictureSize>Proportionally</PictureSize>
<ContextMenu name="ConfLogoWebКонтекстноеМеню" id="22"><Autofill>false</Autofill></ContextMenu>
<ExtendedTooltip name="ConfLogoWebРасширеннаяПодсказка" id="23"/>
</PictureField>
</ChildItems>
</Page>
</ChildItems>
</Pages>
<LabelDecoration name="ConfDescription" id="11">
<MaxWidth>40</MaxWidth>
<HorizontalAlign>Center</HorizontalAlign>
<ContextMenu name="ConfDescriptionКонтекстноеМеню" id="12"/>
<ExtendedTooltip name="ConfDescriptionРасширеннаяПодсказка" id="13"/>
</LabelDecoration>
<Button name="ChooseForm" id="9">
<Type>UsualButton</Type>
<ButtonImportance>Supplementary</ButtonImportance>
<CommandName>Form.Command.ChooseForm</CommandName>
<ExtendedTooltip name="ChooseFormExtendedTooltip" id="10"/>
</Button>
</ChildItems>
<Attributes>
<Attribute name="ConfLogo" id="2"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Conf logo</v8:content></v8:item></Title><Type><v8:Type>v8:ValueStorage</v8:Type></Type></Attribute>
<Attribute name="ConfLogoWeb" id="1"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
</Attributes>
<Parameters>
<Parameter name="EnableChoice"><Type><v8:Type>xs:boolean</v8:Type></Type></Parameter>
</Parameters>
<Commands>
<Command name="ChooseForm" id="1"><Title><v8:item><v8:lang>ru</v8:lang><v8:content>Выбор начальной страницы</v8:content></v8:item></Title><Action>ChooseForm</Action></Command>
</Commands>
</Form>"#;

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: HOME_KEY,
    uuid: "8b2419ec-619b-45de-9bbb-dc92d652aefc",
    name: "G5HomePlaceholder",
    form_xml: PLATFORM_FORM_XML,
    last_id: 26,
    collections_first: true,
    row_actions: false,
};

const MOD_CTX: &str = "urn:module:sysform:8b2419ec-619b-45de-9bbb-dc92d652aefc@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const MOD_WOC: &str = "urn:module:sysform:8b2419ec-619b-45de-9bbb-dc92d652aefc@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

const FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="FormCommandBar" id="-1"/>
<Attributes>
<Attribute name="ConfLogoWeb" id="1"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute>
</Attributes>
</Form>"#;

const CLIENT_MODULE_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure ChooseForm(Command)\r\n\
\tRaise \"G5HomePlaceholder.ChooseForm: the choice of the home page (not observed)\";\r\n\
EndProcedure\r\n";

const CLIENT_MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn is_home_key(key: &str) -> bool {
    key == HOME_KEY || key.eq_ignore_ascii_case(HOME_FORM_ID)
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

fn config_lstr(cfg: &Configuration, name: &str) -> Option<String> {
    let p = cfg.props.iter().find(|p| p.name == name)?;
    match &p.value {
        Value::LStr(s) => s.0.iter().find(|(l, _)| l == "ru").map(|(_, t)| t.clone()),
        Value::Text(t) => Some(t.clone()),
        _ => None,
    }
}

pub(crate) fn check(
    cfg: &Configuration,
    enable_choice: Option<bool>,
) -> Result<String, QueryError> {
    if super::session::window_interface(cfg) != "Версия8_5" {
        return Err(QueryError::Unobserved(format!(
            "{HOME_KEY} in an interface other than Version8_5 / Version8_5EnableTaxi"
        )));
    }
    if enable_choice != Some(false) {
        return Err(QueryError::Unobserved(format!(
            "{HOME_KEY} with EnableChoice other than false"
        )));
    }
    if cfg.config_picture("Logo").is_some() {
        return Err(QueryError::Unobserved(format!(
            "{HOME_KEY} of a configuration with a logo"
        )));
    }
    let synonym = config_lstr(cfg, "Synonym").unwrap_or_default();
    let brief = config_lstr(cfg, "BriefInformation").unwrap_or_default();
    if synonym != brief {
        return Err(QueryError::Unobserved(format!(
            "{HOME_KEY} of a configuration whose synonym is not its brief information"
        )));
    }
    Ok(synonym)
}

fn descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![Field {
                id: "1".into(),
                name: Some("ConfLogoWeb".into()),
                name_ru: None,
                read_only: false,
                ty: FieldKind::Value(FieldType {
                    ids: vec![STRING.into()],
                    ..FieldType::default()
                }),
            }],
        }],
        collections: Vec::new(),
        trees: Vec::new(),
        modes: Default::default(),
    }
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    enable_choice: Option<bool>,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let cfg: &Configuration = &app.model().config;
    let text = check(cfg, enable_choice)?;
    let fid = uuid_of(format!("fid:{HOME_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "G5HomePlaceholder", FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("{HOME_KEY}: {e}")))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(f)) => f,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    let mut esc = String::new();
    escape(&text, &mut esc);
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
    leaf(&mut out, "id", &[], HOME_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], FORM.name);
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/G5Home.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"OnCreateAtServer\" \
params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str(&format!(
        "<elchs><lf:elemcs type=\"3\" id=\"9\"><lf:button visible=\"false\"/></lf:elemcs><lf:elemcs type=\"3\" id=\"11\">\
<lf:decoration><lf:title><lf:str>{esc}</lf:str></lf:title><lf:textData/></lf:decoration></lf:elemcs></elchs>"
    ));
    out.push_str("<property id=\"2\"/><property id=\"1\"/>");
    out.push_str(&format!(
        "<command id=\"1:{COMMANDS}\" name=\"ChooseForm\"><lf:handlers><lf:handler handlerName=\"ChooseForm\" \
callType=\"Before\"/></lf:handlers></command>"
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props><uo:v>AQEIAAAAAAAAAO+7v3siVSJ9</uo:v><uo:v/></props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>{}</wokey>",
        super::session::wokey(cfg, FORM.name)
    ));
    out.push_str("<ucDsc/>");
    out.push_str(&format!(
        "<hippo><key/><pre><hlfl:item name=\"ConfDescription#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\">\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item><hlfl:item name=\"ConfDescription\"><hlfl:elem xsi:type=\"hlfl:Label\">\
<hlfl:e><hlfl:title>{esc}</hlfl:title><hlfl:cats><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority\
</hlfl:item><hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData\
</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item><hlfl:item name=\"ChooseForm#richGroup\">\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item><hlfl:item name=\"ChooseForm\">\
<hlfl:elem xsi:type=\"hlfl:Button\"><hlfl:e visible=\"false\" groupVisible=\"false\"/></hlfl:elem></hlfl:item></pre></hippo>"
    ));
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: None,
        fid,
        form_id: HOME_FORM_ID.into(),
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
