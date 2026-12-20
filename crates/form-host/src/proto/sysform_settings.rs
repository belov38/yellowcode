pub(crate) const SETTINGS_FORM_ID: &str = "urn:form:md:21";

const DESCRIPTION_KEY: &str = "5e7c1a8b-21d0-4c2e-9a6f-0d21f0a1c021";

const FORM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" xmlns:dcsset="http://v8.1c.ru/8.1/data-composition-system/settings" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" version="2.21">
<VerticalScroll>useIfNecessary</VerticalScroll>
<CommandBarLocation>Bottom</CommandBarLocation>
<ConversationsRepresentation>DontShow</ConversationsRepresentation>
<CustomSettingsFolder>КомпоновщикНастроекПользовательскиеНастройки</CustomSettingsFolder>
<AutoCommandBar name="ФормаКоманднаяПанель" id="-1">
<HorizontalAlign>Right</HorizontalAlign>
</AutoCommandBar>
<ChildItems>
<UsualGroup name="КомпоновщикНастроекПользовательскиеНастройки" id="1">
<Title><v8:item><v8:lang>ru</v8:lang><v8:content>Пользовательские настройки</v8:content></v8:item></Title>
<Group>Vertical</Group>
<Behavior>Auto</Behavior>
<Representation>None</Representation>
<ShowTitle>false</ShowTitle>
<ExtendedTooltip name="КомпоновщикНастроекПользовательскиеНастройкиРасширеннаяПодсказка" id="2"/>
</UsualGroup>
</ChildItems>
<Attributes>
<Attribute name="КомпоновщикНастроек" id="1"><Type><v8:Type>dcsset:SettingsComposer</v8:Type></Type><MainAttribute>true</MainAttribute></Attribute>
</Attributes>
</Form>"#;

pub(crate) fn client_title() -> &'static str {
    super::hippo::platform_text("mngcore:IDS_SETUP_LIST_CAPTION").unwrap_or_default()
}

pub(crate) const FORM: super::pform::PlatformForm = super::pform::PlatformForm {
    key: SETTINGS_FORM_ID,
    uuid: DESCRIPTION_KEY,
    name: "DynamicListSettingsForm",
    form_xml: FORM_XML,
    last_id: 2,
    collections_first: true,
    row_actions: false,
};

pub(crate) struct Opening<'a> {
    pub(crate) fid: &'a str,
    pub(crate) fover: &'a str,
    pub(crate) confver: &'a str,
    pub(crate) elchs: &'a str,
    pub(crate) props: &'a str,
    pub(crate) cd: &'a str,
    pub(crate) dd: &'a str,
    pub(crate) picmnf: &'a str,
    pub(crate) hippo: &'a str,
    pub(crate) thin_window: bool,
}

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";

const STRING_TYPE: &str = "9b6abf8b-0173-48e5-b0a0-83b21fcf63c5";

pub(crate) fn opening_answer(o: &Opening<'_>) -> String {
    use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI};
    use super::xml::{NS_UO, PROLOG, leaf};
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
    leaf(&mut out, "id", &[], SETTINGS_FORM_ID);
    leaf(&mut out, "fid", &[], o.fid);
    leaf(&mut out, "fover", &[], o.fover);
    leaf(&mut out, "assemblyVersion", &[], o.confver);
    leaf(&mut out, "name", &[], FORM.name);
    leaf(&mut out, "name", &[], NAME_RU);
    out.push_str("<objname/><objname/>");
    out.push_str(&format!("<elchs>{}</elchs>", o.elchs));
    out.push_str("<property id=\"1\" main=\"true\"/>");
    leaf(&mut out, "remotekey", &[], &o.fid.to_uppercase());
    out.push_str(o.props);
    out.push_str(&format!(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"><uo:field id=\"4\" name=\"PurposeUseKey\" nameRu=\"КлючНазначенияИспользования\">\
<uo:type length=\"0\">{STRING_TYPE}</uo:type></uo:field></uo:structure></descriptions><type>parameters</type>\
<data><uo:v/></data></prms>"
    ));
    out.push_str(&format!("<cd>{}</cd><dd>{}</dd>", o.cd, o.dd));
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    let window = if o.thin_window {
        "НастройкиОкнаТонкогоКлиента"
    } else {
        "НастройкиОкна"
    };
    out.push_str(&format!("<wokey>{NAME_RU}/Такси/{window}</wokey>"));
    out.push_str("<ucDsc/>");
    out.push_str(&format!(
        "<picmnf>{}</picmnf><hippo>{}</hippo>",
        o.picmnf, o.hippo
    ));
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");
    out
}

const NAME_RU: &str = "ФормаНастроекДинамическихСписков";
