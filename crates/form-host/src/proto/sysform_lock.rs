use appobj::Application;
use bsl_vm::Execution;

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{Descr, Field, FieldKind, FieldType, NUMBER, STRING, Structure};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

pub(crate) const BLOCKING_KEY: &str = "sysForm:ObjectBlocking";
pub(crate) const BLOCKING_FORM_ID: &str = "urn:form:sys:5d545548-ad8b-4d61-bfe1-5affc016ee16";
const BLOCKING_MOD_CTX: &str = "urn:module:sysform:5d545548-ad8b-4d61-bfe1-5affc016ee16@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const BLOCKING_MOD_WOC: &str = "urn:module:sysform:5d545548-ad8b-4d61-bfe1-5affc016ee16@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

pub(crate) const CHANGED_KEY: &str = "sysForm:ObjectChangedOrDeleted";
pub(crate) const CHANGED_FORM_ID: &str = "urn:form:sys:e20a9891-9265-419f-af3f-0b68a75bf095";
const CHANGED_MOD_CTX: &str = "urn:module:sysform:e20a9891-9265-419f-af3f-0b68a75bf095@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='3'";
const CHANGED_MOD_WOC: &str = "urn:module:sysform:e20a9891-9265-419f-af3f-0b68a75bf095@property='cc423ad5-7989-4cd4-9c57-40c6bc40a53b';ext='4'";

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const DEFAULT_BLOCKING_TITLE: &str = "Не удалось начать редактирование";
const CHANGED_TITLE: &str = "Данные были изменены";
const CHANGED_MESSAGE: &str = "Данные были изменены или удалены другим пользователем или в другом сеансе.\n\
Необходимо перечитать данные и начать редактирование заново.\n\
(в этом случае будут потеряны сделанные вами изменения)";

const BLOCKING_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes>
<Attribute name="AttributeMessage" id="1"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="AttributeTimer" id="4"><Type><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>0</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></Type></Attribute>
<Attribute name="AttributeFormPresentation" id="2"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
<Attribute name="AttributeFormURL" id="3"><Type><v8:Type>xs:string</v8:Type></Type></Attribute>
</Attributes>
</Form>"#;

const CHANGED_FORM_XML: &str = r#"<Form xmlns="http://v8.1c.ru/8.3/xcf/logform" xmlns:v8="http://v8.1c.ru/8.1/data/core" version="2.21">
<AutoCommandBar name="Форма_КоманднаяПанель" id="-1"/>
<ChildItems/>
<Attributes/>
</Form>"#;

const BLOCKING_CLIENT_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
\tAttributeTimer = 10;\r\n\
\tAttachIdleHandler(\"UpdateTimer\", 1);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure UpdateTimer()\r\n\
\tIf AttributeTimer > 1 Then\r\n\
\t\tAttributeTimer = AttributeTimer - 1;\r\n\
\tElse\r\n\
\t\tAttributeTimer = 10;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandUnblock(Command)\r\n\
\tClose(True);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandCancel(Command)\r\n\
\tClose(False);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandOK(Command)\r\n\
\tClose(False);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure RetryBlock(Command)\r\n\
\tAttributeTimer = 10;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandSendMessage(Command)\r\n\
EndProcedure\r\n";

const CHANGED_CLIENT_CTX: &str = "\u{feff}&AtClient\r\n\
Procedure OnOpen(Cancel)\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandOK(Command)\r\n\
\tClose(True);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure CommandCancel(Command)\r\n\
\tClose(False);\r\n\
EndProcedure\r\n";

const EMPTY_MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn is_blocking_key(key: &str) -> bool {
    key == BLOCKING_KEY || key.eq_ignore_ascii_case(BLOCKING_FORM_ID)
}

pub(crate) fn is_changed_key(key: &str) -> bool {
    key == CHANGED_KEY || key.eq_ignore_ascii_case(CHANGED_FORM_ID)
}

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base.eq_ignore_ascii_case(BLOCKING_MOD_CTX) {
        Some(BLOCKING_CLIENT_CTX.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(BLOCKING_MOD_WOC)
        || base.eq_ignore_ascii_case(CHANGED_MOD_WOC)
    {
        Some(EMPTY_MODULE_WOC.as_bytes().to_vec())
    } else if base.eq_ignore_ascii_case(CHANGED_MOD_CTX) {
        Some(CHANGED_CLIENT_CTX.as_bytes().to_vec())
    } else {
        None
    }
}

struct BlockingParams {
    title: String,
    error_message: String,
    form_presentation: String,
    form_url: String,
}

fn node_text_deep(node: roxmltree::Node<'_, '_>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        if desc.is_text()
            && let Some(t) = desc.text()
        {
            out.push_str(t);
        }
    }
    out
}

fn extract_blocking_params(body: &[u8]) -> BlockingParams {
    let mut out = BlockingParams {
        title: DEFAULT_BLOCKING_TITLE.into(),
        error_message: DEFAULT_BLOCKING_TITLE.into(),
        form_presentation: String::new(),
        form_url: String::new(),
    };
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}');
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    let Some(prms) = doc
        .root_element()
        .children()
        .find(|n| n.tag_name().name() == "prms")
    else {
        return out;
    };
    for p in prms.children().filter(|n| n.tag_name().name() == "prm") {
        let name = p
            .children()
            .find(|n| n.tag_name().name() == "name")
            .and_then(|n| n.text())
            .unwrap_or("");
        let Some(val) = p.children().find(|n| n.tag_name().name() == "val") else {
            continue;
        };
        let value = node_text_deep(val);
        match name {
            "Title" if !value.is_empty() => out.title = value,
            "ErrorMessage" if !value.is_empty() => out.error_message = value,
            "FormPresentation" => out.form_presentation = value,
            "FormURL" => out.form_url = value,
            _ => {}
        }
    }
    out
}

fn blocking_descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: vec![
                Field {
                    id: "1".into(),
                    name: Some("AttributeMessage".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![STRING.into()],
                        length: Some(0),
                        ..FieldType::default()
                    }),
                },
                Field {
                    id: "4".into(),
                    name: Some("AttributeTimer".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![NUMBER.into()],
                        number: Some((0, 0, false)),
                        ..FieldType::default()
                    }),
                },
                Field {
                    id: "2".into(),
                    name: Some("AttributeFormPresentation".into()),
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
                    name: Some("AttributeFormURL".into()),
                    name_ru: None,
                    read_only: false,
                    ty: FieldKind::Value(FieldType {
                        ids: vec![STRING.into()],
                        length: Some(0),
                        ..FieldType::default()
                    }),
                },
            ],
        }],
        collections: Vec::new(),
        trees: Vec::new(),
    }
}

fn changed_descr() -> Descr {
    Descr {
        structures: vec![Structure {
            name: "root".into(),
            fields: Vec::new(),
        }],
        collections: Vec::new(),
        trees: Vec::new(),
    }
}

pub(crate) fn open_blocking(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let p = extract_blocking_params(body);
    let can_unblock = p.error_message.contains("Все равно")
        || p.error_message.contains("в другом сеансе")
        || p.error_message.contains("edit anyway");
    let fid = uuid_of(format!("fid:{BLOCKING_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "ObjectBlocking", BLOCKING_FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("sysForm:ObjectBlocking: {e}")))?;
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
    leaf(&mut out, "id", &[], BLOCKING_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "ObjectBlocking");
    leaf(&mut out, "name", &[], "ObjectBlocking");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/ObjectBlocking.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], BLOCKING_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], BLOCKING_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreate\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str("<elchs><lf:elemcs type=\"3\" id=\"0\"><lf:main>");
    leaf(&mut out, "lf:title", &[], &p.title);
    out.push_str("</lf:main></lf:elemcs><lf:elemcs type=\"3\" id=\"52\"><lf:decoration><lf:title>");
    leaf(&mut out, "lf:str", &[], &p.error_message);
    out.push_str(
        "<lf:formatted>true</lf:formatted></lf:title><lf:textData/></lf:decoration></lf:elemcs>",
    );
    out.push_str("<lf:elemcs type=\"3\" id=\"55\"><lf:button visible=\"false\"/></lf:elemcs>");
    if can_unblock {
        out.push_str("<lf:elemcs type=\"3\" id=\"50\"><lf:button visible=\"false\"/></lf:elemcs>");
    } else {
        out.push_str("<lf:elemcs type=\"3\" id=\"26\"><lf:button visible=\"false\"/></lf:elemcs>");
        out.push_str("<lf:elemcs type=\"3\" id=\"28\"><lf:button visible=\"false\"/></lf:elemcs>");
    }
    out.push_str("</elchs>");
    out.push_str(
        "<property id=\"1\"/><property id=\"4\"/><property id=\"2\"/><property id=\"3\"/>",
    );
    out.push_str(
        "<command id=\"1:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandUnblock\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandUnblock\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"4:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandCancel\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandCancel\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"3:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandSendMessage\">\
<lf:handlers><lf:handler handlerName=\"CommandSendMessage\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandOK\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandOK\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"2:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandRetry\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"RetryBlock\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props><uo:v/><uo:v>0</uo:v>");
    write_str_val(&mut out, &p.form_presentation);
    write_str_val(&mut out, &p.form_url);
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>ObjectBlocking/Такси/НастройкиОкнаТонкогоКлиента</wokey>");
    out.push_str("<ucDsc/>");
    out.push_str(
        "<hippo><key>AB1C7B63FBA3C0D6B5511AEECE555B7CE706000000000000</key><pre>\
<hlfl:item name=\"FieldErrorMessage#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessage\"><hlfl:elem xsi:type=\"hlfl:Label\" formatted=\"true\"><hlfl:e>",
    );
    leaf(&mut out, "hlfl:title", &[], &p.error_message);
    out.push_str(
        "<hlfl:cats><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats>\
</hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonSendMessage#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonSendMessage#text\"><hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e visible=\"false\" groupVisible=\"false\"/></hlfl:elem></hlfl:item>",
    );
    if can_unblock {
        out.push_str(
            "<hlfl:item name=\"CommandButtonOK\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    } else {
        out.push_str(
            "<hlfl:item name=\"CommandButtonUnblock\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonCancel\"><hlfl:elem xsi:type=\"hlfl:Command\"><hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item>",
        );
    }
    out.push_str("</pre><post><hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e>");
    leaf(&mut out, "hlfl:title", &[], &p.title);
    out.push_str("</hlfl:e></hlfl:elem></hlfl:item></post></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");

    let opened = Opened {
        settings_key: None,
        opening_ce: None,
        fid,
        form_id: BLOCKING_FORM_ID.into(),
        form,
        descr: blocking_descr(),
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
        methods: (vec!["OnCreate".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

pub(crate) fn open_changed(
    app: &Application,
    ex: &mut Execution,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let fid = uuid_of(format!("fid:{CHANGED_FORM_ID}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, "ObjectChangedOrDeleted", CHANGED_FORM_XML)
        .map_err(|e| QueryError::Unobserved(format!("sysForm:ObjectChangedOrDeleted: {e}")))?;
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
    leaf(&mut out, "id", &[], CHANGED_FORM_ID);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], "ObjectChangedOrDeleted");
    leaf(&mut out, "name", &[], "ObjectChangedOrDeleted");
    out.push_str("<objname/><objname/>");
    out.push_str("<moduleIds><moduleName>mngbase/ObjectChangedOrDeleted.lf</moduleName>");
    leaf(&mut out, "contextModuleId", &[], CHANGED_MOD_CTX);
    leaf(&mut out, "woContextModuleId", &[], CHANGED_MOD_WOC);
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str(
        "<methods><srvMtd><proc xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" \
name=\"OnCreate\" params=\"2\"/></srvMtd></methods></moduleIds>",
    );
    out.push_str("<elchs><lf:elemcs type=\"3\" id=\"0\"><lf:main>");
    leaf(&mut out, "lf:title", &[], CHANGED_TITLE);
    out.push_str("</lf:main></lf:elemcs><lf:elemcs type=\"3\" id=\"52\"><lf:decoration><lf:title>");
    leaf(&mut out, "lf:str", &[], CHANGED_MESSAGE);
    out.push_str("</lf:title><lf:textData/></lf:decoration></lf:elemcs></elchs>");
    out.push_str(
        "<command id=\"4:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandCancel\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandCancel\" callType=\"Before\"/></lf:handlers></command>\
<command id=\"5:409b9a53-7f7e-4178-86c1-33176c7c7a7a\" name=\"CommandOK\" actionPurpose=\"Finish\">\
<lf:handlers><lf:handler handlerName=\"CommandOK\" callType=\"Before\"/></lf:handlers></command>",
    );
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    out.push_str("<props/>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    out.push_str("<dd><m/></dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str("<wokey>ObjectChangedOrDeleted/Такси/НастройкиОкнаТонкогоКлиента</wokey>");
    out.push_str("<ucDsc/>");
    out.push_str(
        "<hippo><key>7D045A8022E325FA528631283CF3C7814604000000000000</key><pre>\
<hlfl:item name=\"FieldErrorMessage#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessage\"><hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e>",
    );
    leaf(&mut out, "hlfl:title", &[], CHANGED_MESSAGE);
    out.push_str(
        "<hlfl:cats><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats>\
</hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item></pre>\
<post><hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e>",
    );
    leaf(&mut out, "hlfl:title", &[], CHANGED_TITLE);
    out.push_str("</hlfl:e></hlfl:elem></hlfl:item></post></hippo>");
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("</response>");

    let opened = Opened {
        settings_key: None,
        opening_ce: None,
        fid,
        form_id: CHANGED_FORM_ID.into(),
        form,
        descr: changed_descr(),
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
        methods: (vec!["OnCreate".into()], Vec::new()),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

fn write_str_val(out: &mut String, s: &str) {
    if s.is_empty() {
        out.push_str("<uo:v/>");
    } else {
        out.push_str("<uo:v>");
        escape(s, out);
        out.push_str("</uo:v>");
    }
}

pub(crate) fn describe(form_id: &str) -> Option<String> {
    if form_id.eq_ignore_ascii_case(BLOCKING_FORM_ID) {
        Some(format!(
            "{PROLOG}<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><descr xmlns:uo=\"{NS_UO}\">\
<uo:structure name=\"root\">\
<uo:field id=\"1\" name=\"AttributeMessage\"><uo:type length=\"0\">{STRING}</uo:type></uo:field>\
<uo:field id=\"4\" name=\"AttributeTimer\"><uo:type digits=\"0\">{NUMBER}</uo:type></uo:field>\
<uo:field id=\"2\" name=\"AttributeFormPresentation\"><uo:type length=\"0\">{STRING}</uo:type></uo:field>\
<uo:field id=\"3\" name=\"AttributeFormURL\"><uo:type length=\"0\">{STRING}</uo:type></uo:field>\
</uo:structure></descr></response>"
        ))
    } else if form_id.eq_ignore_ascii_case(CHANGED_FORM_ID) {
        Some(format!(
            "{PROLOG}<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><descr xmlns:uo=\"{NS_UO}\">\
<uo:structure name=\"root\"/></descr></response>"
        ))
    } else {
        None
    }
}

const FORM_COMMANDS: &str = "\
<lf:commands>\
<lf:uuid>06ee6a21-061e-47f8-81c5-92ae8b8f3b5d</lf:uuid>\
<lf:uuid>3f01ed62-97f8-465b-b4f7-6517ac2bc994</lf:uuid>\
<lf:uuid>5174ad3f-0569-42fd-8adf-011d8206db6c</lf:uuid>\
<lf:uuid>5d41082e-9619-42ec-b96f-98b082b3a2f0</lf:uuid>\
<lf:uuid>679b62d9-ff72-4329-bf3a-c0c32b311dd2</lf:uuid>\
<lf:uuid>d7e9e72c-8fa7-430c-a3e9-aeadfd57dfc7</lf:uuid>\
<lf:uuid>f3613d5c-20c6-46e5-b4d5-7d712ece1296</lf:uuid>\
</lf:commands>";

pub(crate) fn write_navigator(out: &mut String, base_id: u32) {
    out.push_str(&format!(
        "<lf:navigator id=\"0\" name=\"Navigator\" kind=\"Navigator\">\
<lf:predefined><lf:extTooltipRef id=\"0\" name=\"NavigatorExtendedTooltip\"/></lf:predefined>\
<lf:group id=\"{}\" name=\"ВажноеNavigator\" org=\"AutoGenerated\" kind=\"Popup\">\
<lf:title>Важное</lf:title><lf:tooltip>Важное</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"{}\" name=\"ВажноеNavigatorРасширеннаяПодсказка\"/></lf:predefined>\
<lf:subMenuData><lf:pic tx=\"0\" ty=\"0\" url=\"v8res://mngcore/GroupImpFormNav.zip\"/>\
<lf:cmdGroups>0:dc11a6be-de1f-4b64-a7a5-9b17bf4ec9f2</lf:cmdGroups></lf:subMenuData></lf:group>\
<lf:group id=\"{}\" name=\"ПерейтиNavigator\" org=\"AutoGenerated\" kind=\"Popup\">\
<lf:title>Перейти</lf:title><lf:tooltip>Перейти</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"{}\" name=\"ПерейтиNavigatorРасширеннаяПодсказка\"/></lf:predefined>\
<lf:subMenuData><lf:pic tx=\"0\" ty=\"0\" url=\"v8res://mngcore/GroupGoto.zip\"/>\
<lf:cmdGroups>0:eacad741-96b9-4b3a-bf79-dde9ecead1a1</lf:cmdGroups></lf:subMenuData></lf:group>\
<lf:group id=\"{}\" name=\"СмТакжеNavigator\" org=\"AutoGenerated\" kind=\"Popup\">\
<lf:title>См. также</lf:title><lf:tooltip>Смотри также</lf:tooltip>\
<lf:predefined><lf:extTooltipRef id=\"{}\" name=\"СмТакжеNavigatorРасширеннаяПодсказка\"/></lf:predefined>\
<lf:subMenuData><lf:pic tx=\"0\" ty=\"0\" url=\"v8res://mngcore/GroupSeeAlsoFormNav.zip\"/>\
<lf:cmdGroups>0:8ab1540c-0bfa-4fa6-a1e1-5d5069efc7d8</lf:cmdGroups></lf:subMenuData></lf:group>\
</lf:navigator>",
        base_id,
        base_id + 1,
        base_id + 2,
        base_id + 3,
        base_id + 4,
        base_id + 5,
    ));
}

pub(crate) fn elements(form_id: &str) -> Option<String> {
    if form_id.eq_ignore_ascii_case(BLOCKING_FORM_ID) {
        let mut out = String::from(PROLOG);
        out.push_str(&format!(
            "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" lockMode=\"DontBlock\" autoTitle=\"false\" \
grouping=\"Vertical\" verticalSpacing=\"Double\" customizable=\"false\" \
commandBarLocation=\"Bottom\" showCommandBar=\"true\" clearEvents=\"true\">\
<lf:event id=\"3ccc650e-f631-4cae-8e33-3eaac610b5f9\"><lf:handlers><lf:handler handlerName=\"OnOpen\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b\"><lf:handlers><lf:handler handlerName=\"OnCreate\" callType=\"Before\"/></lf:handlers></lf:event>"
        ));
        out.push_str(FORM_COMMANDS);
        write_navigator(&mut out, 69);
        out.push_str(
            "<lf:autoCommandBar id=\"-1\" name=\"Форма_КоманднаяПанель\" kind=\"AutoCommandBar\">\
<lf:autoMenuData hAlign=\"Right\" fillStd=\"false\"/>\
<lf:button id=\"50\" name=\"CommandButtonOK\" kind=\"CommandBarButton\" tooltipRepres=\"None\">\
<lf:command>5:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"51\" name=\"CommandButtonOKРасширеннаяПодсказка\"/></lf:predefined></lf:button>\
<lf:button id=\"66\" name=\"FormCommandRetryV85\" kind=\"CommandBarButton\" visible=\"false\" defButton=\"true\" buttonImportance=\"Main\">\
<lf:command>2:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"67\" name=\"FormCommandRetryV85ExtendedTooltip\"/></lf:predefined></lf:button>\
<lf:button id=\"26\" name=\"CommandButtonUnblock\" kind=\"CommandBarButton\" tooltipRepres=\"None\" skipOnInput=\"false\" locationInCommandBar=\"InCommandBar\">\
<lf:command>1:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"27\" name=\"CommandButtonUnblockРасширеннаяПодсказка\"/></lf:predefined></lf:button>\
<lf:button id=\"28\" name=\"CommandButtonCancel\" kind=\"CommandBarButton\" tooltipRepres=\"None\" skipOnInput=\"false\" locationInCommandBar=\"InCommandBar\">\
<lf:command>4:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"29\" name=\"CommandButtonCancelРасширеннаяПодсказка\"/></lf:predefined></lf:button>\
</lf:autoCommandBar>\
<lf:group id=\"64\" name=\"Group1\" kind=\"UsualGroup\">\
<lf:predefined><lf:extTooltipRef id=\"65\" name=\"Group1ExtendedTooltip\"/></lf:predefined>\
<lf:usualData showTitle=\"false\" grouping=\"Vertical\"/>\
<lf:decoration id=\"52\" name=\"FieldErrorMessage\" kind=\"Label\" autoMaxWidth=\"false\" tooltipRepres=\"None\">\
<lf:title><lf:str>FieldErrorMessage</lf:str></lf:title>\
<lf:predefined><lf:contextMenuRef id=\"53\" name=\"FieldErrorMessageКонтекстноеМеню\"/></lf:predefined>\
<lf:predefined><lf:extTooltipRef id=\"54\" name=\"FieldErrorMessageРасширеннаяПодсказка\"/></lf:predefined></lf:decoration>\
<lf:button id=\"55\" name=\"CommandButtonSendMessage\" kind=\"Hyperlink\" tooltipRepres=\"None\" autoMaxWidth=\"false\">\
<lf:command>3:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:title>Написать сообщение пользователю</lf:title>\
<lf:predefined><lf:extTooltipRef id=\"56\" name=\"CommandButtonSendMessageРасширеннаяПодсказка\"/></lf:predefined></lf:button>\
<lf:decoration id=\"60\" name=\"FieldDecoration\" kind=\"Label\" visible=\"false\">\
<lf:title><lf:str>Field decoration</lf:str></lf:title>\
<lf:predefined><lf:contextMenuRef id=\"61\" name=\"FieldDecorationКонтекстноеМеню\"/></lf:predefined>\
<lf:predefined><lf:extTooltipRef id=\"62\" name=\"FieldDecorationРасширеннаяПодсказка\"/></lf:predefined></lf:decoration>\
<lf:field id=\"57\" name=\"AttributeTimer\" kind=\"LabelField\" hAlign=\"Left\" tooltipRepres=\"None\" clearEvents=\"true\">\
<lf:prop><lf:id>4</lf:id></lf:prop><lf:propName>ATTRIBUTETIMER</lf:propName>\
<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>0</v8:Digits><v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Any</v8:AllowedSign></v8:NumberQualifiers></lf:tdp>\
<lf:predefined><lf:contextMenuRef id=\"58\" name=\"AttributeTimerКонтекстноеМеню\"/></lf:predefined>\
<lf:predefined><lf:extTooltipRef id=\"59\" name=\"AttributeTimerРасширеннаяПодсказка\"/></lf:predefined>\
<lf:textData autoMaxWidth=\"false\" clearEvents=\"true\"/></lf:field>\
</lf:group></response>",
        );
        Some(out)
    } else if form_id.eq_ignore_ascii_case(CHANGED_FORM_ID) {
        let mut out = String::from(PROLOG);
        out.push_str(&format!(
            "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" lockMode=\"DontBlock\" autoTitle=\"false\" \
grouping=\"Vertical\" verticalSpacing=\"Double\" customizable=\"false\" \
commandBarLocation=\"Bottom\" showCommandBar=\"true\" clearEvents=\"true\">\
<lf:event id=\"3ccc650e-f631-4cae-8e33-3eaac610b5f9\"><lf:handlers><lf:handler handlerName=\"OnOpen\" callType=\"Before\"/></lf:handlers></lf:event>\
<lf:event id=\"9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b\"><lf:handlers><lf:handler handlerName=\"OnCreate\" callType=\"Before\"/></lf:handlers></lf:event>"
        ));
        out.push_str(FORM_COMMANDS);
        write_navigator(&mut out, 55);
        out.push_str(
            "<lf:autoCommandBar id=\"-1\" name=\"Форма_КоманднаяПанель\" kind=\"AutoCommandBar\">\
<lf:autoMenuData hAlign=\"Right\" fillStd=\"false\"/>\
<lf:button id=\"50\" name=\"CommandButtonOK\" kind=\"CommandBarButton\" tooltipRepres=\"None\">\
<lf:command>5:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"51\" name=\"CommandButtonOKРасширеннаяПодсказка\"/></lf:predefined></lf:button>\
<lf:button id=\"28\" name=\"CommandButtonCancel\" kind=\"CommandBarButton\" tooltipRepres=\"None\" skipOnInput=\"false\" locationInCommandBar=\"InCommandBar\">\
<lf:command>4:409b9a53-7f7e-4178-86c1-33176c7c7a7a</lf:command><lf:commandParam xsi:nil=\"true\"/>\
<lf:predefined><lf:extTooltipRef id=\"29\" name=\"CommandButtonCancelРасширеннаяПодсказка\"/></lf:predefined></lf:button>\
</lf:autoCommandBar>\
<lf:decoration id=\"52\" name=\"FieldErrorMessage\" kind=\"Label\" autoMaxWidth=\"false\" tooltipRepres=\"None\">\
<lf:title><lf:str>FieldErrorMessage</lf:str></lf:title>\
<lf:predefined><lf:contextMenuRef id=\"53\" name=\"FieldErrorMessageКонтекстноеМеню\"/></lf:predefined>\
<lf:predefined><lf:extTooltipRef id=\"54\" name=\"FieldErrorMessageРасширеннаяПодсказка\"/></lf:predefined></lf:decoration>\
</response>",
        );
        Some(out)
    } else {
        None
    }
}

pub(crate) fn layouter(form_id: &str) -> Option<String> {
    if form_id.eq_ignore_ascii_case(BLOCKING_FORM_ID) {
        Some(format!(
            "{PROLOG}<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><hippo full=\"true\">\
<hlfl:item name=\"\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:Form\" convRepr=\"DontShow\">\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"Double\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"$scrl\" create=\"true\"><hlfl:parent/><hlfl:elem xsi:type=\"hlfl:Panel\" verScroll=\"use\">\
<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Any\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"Double\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"Group1#richGroup\" create=\"true\"><hlfl:parent>$scrl</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"Group1\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"Group1\" create=\"true\"><hlfl:parent>Group1#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:LogGroup\" repr=\"NoneBigTitle\" throughAlign=\"false\">\
<hlfl:fnt xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" ref=\"sys:DefaultGUIFont\" kind=\"WindowsFont\"/>\
<hlfl:e formItem=\"Group1\"/><hlfl:fg grouping=\"Vertical\" verticalSpacing=\"Double\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessage#richGroup\" create=\"true\"><hlfl:parent>Group1</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"FieldErrorMessage\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessage\" create=\"true\"><hlfl:parent>FieldErrorMessage#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"Left\" vAlign=\"Auto\">\
<hlfl:e formItem=\"FieldErrorMessage\" skip=\"true\"><hlfl:title>FieldErrorMessage</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe minWidth=\"1\"/><hlfl:ewcm><hlfl:cm>FieldErrorMessageКонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessageКонтекстноеМеню\" create=\"true\">\
<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"FieldErrorMessageКонтекстноеМеню\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonSendMessage#richGroup\" create=\"true\"><hlfl:parent>Group1</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"CommandButtonSendMessage\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonSendMessage#text\" create=\"true\"><hlfl:parent>CommandButtonSendMessage#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\" hyper=\"true\"><hlfl:e formItem=\"CommandButtonSendMessage\" skip=\"true\">\
<hlfl:title>Написать сообщение пользователю</hlfl:title>\
<hlfl:cats><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe minWidth=\"1\" minHeight=\"1\" stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldDecoration#richGroup\" create=\"true\"><hlfl:parent>Group1</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"FieldDecoration\" visible=\"false\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldDecoration\" create=\"true\"><hlfl:parent>FieldDecoration#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"Left\" vAlign=\"Auto\">\
<hlfl:e formItem=\"FieldDecoration\" visible=\"false\" groupVisible=\"false\" skip=\"true\"><hlfl:title>Field decoration</hlfl:title>\
<hlfl:cats><hlfl:item>WidthDependedHeight</hlfl:item><hlfl:item>HorStretchPriority</hlfl:item>\
<hlfl:item>Primary</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe minWidth=\"1\" maxWidth=\"40\" stretch=\"Hor\"/><hlfl:ewcm><hlfl:cm>FieldDecorationКонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldDecorationКонтекстноеМеню\" create=\"true\">\
<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"FieldDecorationКонтекстноеМеню\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"AttributeTimer#richGroup\" create=\"true\"><hlfl:parent>Group1</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"Auto\"><hlfl:e formItem=\"AttributeTimer\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"AttributeTimer#title\" create=\"true\"><hlfl:parent>AttributeTimer#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"AttributeTimer\"><hlfl:title>Ожидание возможности начать редактирование</hlfl:title>\
<hlfl:cats><hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"AttributeTimer\" create=\"true\"><hlfl:parent>AttributeTimer#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"Left\" vAlign=\"Auto\" useStdFontForMaxWidthCalculate=\"true\">\
<hlfl:e formItem=\"AttributeTimer\"><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
<hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"6\" height=\"1\" minHeight=\"1\" stretch=\"Hor\"/>\
<hlfl:ewcm><hlfl:cm>AttributeTimerКонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"AttributeTimerКонтекстноеМеню\" create=\"true\">\
<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"AttributeTimerКонтекстноеМеню\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"Форма_КоманднаяПанель\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" hAlign=\"Right\" secCB=\"false\" loc=\"FormBottom\">\
<hlfl:e formItem=\"Форма_КоманднаяПанель\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonOK\" create=\"true\"><hlfl:parent>Форма_КоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:e formItem=\"CommandButtonOK\"><hlfl:title>OK</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FormCommandRetryV85\" create=\"true\"><hlfl:parent>Форма_КоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" defBtn=\"true\" repres=\"Text\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:tooltip>Command retry</hlfl:tooltip><hlfl:e formItem=\"FormCommandRetryV85\" visible=\"false\">\
<hlfl:title>Повторить попытку ()</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonUnblock\" create=\"true\"><hlfl:parent>Форма_КоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBar\">\
<hlfl:e formItem=\"CommandButtonUnblock\"><hlfl:title>Перехватить редактирование</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonCancel\" create=\"true\"><hlfl:parent>Форма_КоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBar\">\
<hlfl:e formItem=\"CommandButtonCancel\"><hlfl:title>Отмена</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
</hippo></response>"
        ))
    } else if form_id.eq_ignore_ascii_case(CHANGED_FORM_ID) {
        Some(format!(
            "{PROLOG}<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" \
xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><hippo full=\"true\">\
<hlfl:item name=\"\" create=\"true\"><hlfl:elem xsi:type=\"hlfl:Form\" convRepr=\"DontShow\">\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"Double\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"$scrl\" create=\"true\"><hlfl:parent/><hlfl:elem xsi:type=\"hlfl:Panel\" verScroll=\"use\">\
<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Any\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"Double\" vAlign=\"Auto\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessage#richGroup\" create=\"true\"><hlfl:parent>$scrl</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"FieldErrorMessage\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessage\" create=\"true\"><hlfl:parent>FieldErrorMessage#richGroup</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Label\" hAlign=\"Left\" vAlign=\"Auto\">\
<hlfl:e formItem=\"FieldErrorMessage\" skip=\"true\"><hlfl:title>FieldErrorMessage</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>AmpersandIsData</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe minWidth=\"1\"/><hlfl:ewcm><hlfl:cm>FieldErrorMessageКонтекстноеМеню</hlfl:cm></hlfl:ewcm></hlfl:elem></hlfl:item>\
<hlfl:item name=\"FieldErrorMessageКонтекстноеМеню\" create=\"true\">\
<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"FieldErrorMessageКонтекстноеМеню\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"Форма_КоманднаяПанель\" create=\"true\"><hlfl:parent/>\
<hlfl:elem xsi:type=\"hlfl:CommandBar\" hAlign=\"Right\" secCB=\"false\" loc=\"FormBottom\">\
<hlfl:e formItem=\"Форма_КоманднаяПанель\"><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe stretch=\"Hor\"/></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonOK\" create=\"true\"><hlfl:parent>Форма_КоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBarAndInAdditionalSubmenu\">\
<hlfl:e formItem=\"CommandButtonOK\"><hlfl:title>Перечитать</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
<hlfl:item name=\"CommandButtonCancel\" create=\"true\"><hlfl:parent>Форма_КоманднаяПанель</hlfl:parent>\
<hlfl:elem xsi:type=\"hlfl:Command\" repres=\"Text\" locationInCommandBar=\"InCommandBar\">\
<hlfl:e formItem=\"CommandButtonCancel\"><hlfl:title>Отмена</hlfl:title>\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem></hlfl:item>\
</hippo></response>"
        ))
    } else {
        None
    }
}
