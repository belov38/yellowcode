use appobj::Application;
use bsl_vm::{Arg, Execution, Value};

use crate::open::{FormSpec, OpenOutcome, OpenParams, open_on_server};

use super::descr::{BOOLEAN, Descr, Field, FieldKind, FieldType, STRING, Structure, VALUE_LIST};
use super::host::Tokens;
use super::query::{Opened, QueryError};
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, uuid_of};
use super::xml::{NS_UO, PROLOG, escape, leaf};

const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const COMMANDS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";
const MODULE_PROPERTY: &str = "cc423ad5-7989-4cd4-9c57-40c6bc40a53b";
const EMPTY_VALUE_LIST: &str =
    "<uo:v><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">-1</v8:lastId></uo:v>";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Purpose {
    Load,
    Save,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    List,
    Report,
}

struct Storage {
    purpose: Purpose,
    owner: Owner,
    kind: u32,
    names: [&'static str; 2],
    standard: &'static str,
    property: &'static str,
    methods: &'static [(&'static str, &'static str, Option<u32>)],
    finish: bool,
    form: &'static super::pform::PlatformForm,
}

const LOAD_METHODS: &[(&str, &str, Option<u32>)] = &[
    ("proc", "OnCreate", Some(2)),
    ("func", "GetSettingsList", None),
    ("func", "DeleteSettingsItem", Some(1)),
];
const SAVE_METHODS: &[(&str, &str, Option<u32>)] = &[
    ("func", "FindByPresentationAtServer", Some(2)),
    ("func", "CreateNewSetting", None),
    ("proc", "OnCreate", Some(2)),
    ("proc", "ActivateCurrentSettingAtServer", Some(1)),
    ("func", "GetSettingsList", None),
    ("func", "DeleteSettingsItem", Some(1)),
];

pub(crate) const LIST_LOAD: super::pform::PlatformForm = super::pform::PlatformForm {
    key: "sysForm:UniversalListSettingsStorageLoadForm",
    uuid: "aac1baa7-b974-4869-9f34-71156ea42a02",
    name: "UniversalListSettingsStorageLoadForm",
    form_xml: include_str!("sysform_storage/ul_load.xml"),
    last_id: 53,
    collections_first: true,
    row_actions: false,
};
pub(crate) const LIST_SAVE: super::pform::PlatformForm = super::pform::PlatformForm {
    key: "sysForm:UniversalListSettingsStorageSaveForm",
    uuid: "1f5529d0-7223-4dc7-90b9-f85658815bba",
    name: "UniversalListSettingsStorageSaveForm",
    form_xml: include_str!("sysform_storage/ul_save.xml"),
    last_id: 46,
    collections_first: true,
    row_actions: false,
};
pub(crate) const REPORT_LOAD: super::pform::PlatformForm = super::pform::PlatformForm {
    key: "sysForm:ReportSettingsStorageLoadForm",
    uuid: "9a6eee1d-df61-46ad-98fa-d30d8f70dc64",
    name: "ReportSettingsStorageLoadForm",
    form_xml: include_str!("sysform_storage/report_load.xml"),
    last_id: 47,
    collections_first: true,
    row_actions: false,
};
pub(crate) const REPORT_SAVE: super::pform::PlatformForm = super::pform::PlatformForm {
    key: "sysForm:ReportSettingsStorageSaveForm",
    uuid: "2f8c32c5-95b6-4411-8c05-a185e6f2db74",
    name: "ReportSettingsStorageSaveForm",
    form_xml: include_str!("sysform_storage/report_save.xml"),
    last_id: 41,
    collections_first: true,
    row_actions: false,
};

const STORAGES: [Storage; 4] = [
    Storage {
        purpose: Purpose::Load,
        owner: Owner::Report,
        kind: 13,
        names: [
            "ReportUserSettingsLoadForm",
            "ФормаЗагрузкиПользовательскихНастроекОтчетов",
        ],
        standard: "ПолучитьСтандартноеХранилищеПользовательскихНастроекОтчетов",
        property: "ReportsUserSettingsStorage",
        methods: LOAD_METHODS,
        finish: true,
        form: &REPORT_LOAD,
    },
    Storage {
        purpose: Purpose::Save,
        owner: Owner::Report,
        kind: 14,
        names: [
            "ReportUserSettingsSaveForm",
            "ФормаСохраненияПользовательскихНастроекОтчетов",
        ],
        standard: "ПолучитьСтандартноеХранилищеПользовательскихНастроекОтчетов",
        property: "ReportsUserSettingsStorage",
        methods: SAVE_METHODS,
        finish: false,
        form: &REPORT_SAVE,
    },
    Storage {
        purpose: Purpose::Load,
        owner: Owner::List,
        kind: 19,
        names: [
            "DynamicListUserSettingsLoadForm",
            "ФормаЗагрузкиПользовательскихНастроекДинамическихСписков",
        ],
        standard: "ПолучитьСтандартноеХранилищеПользовательскихНастроекДинамическихСписков",
        property: "DynamicListsUserSettingsStorage",
        methods: LOAD_METHODS,
        finish: true,
        form: &LIST_LOAD,
    },
    Storage {
        purpose: Purpose::Save,
        owner: Owner::List,
        kind: 20,
        names: [
            "DynamicListUserSettingsSaveForm",
            "ФормаСохраненияПользовательскихНастроекДинамическихСписков",
        ],
        standard: "ПолучитьСтандартноеХранилищеПользовательскихНастроекДинамическихСписков",
        property: "DynamicListsUserSettingsStorage",
        methods: SAVE_METHODS,
        finish: true,
        form: &LIST_SAVE,
    },
];

fn storage_of(cfg: &md_model::Configuration, key: &str) -> Option<&'static Storage> {
    let rest = key.strip_prefix("urn:form:md:")?;
    let (kind, id) = rest.split_once(':')?;
    let kind: u32 = kind.parse().ok()?;
    if !id.eq_ignore_ascii_case(&cfg.id.to_string()) {
        return None;
    }
    STORAGES.iter().find(|s| s.kind == kind)
}

pub(crate) fn is_storage_key(cfg: &md_model::Configuration, key: &str) -> bool {
    storage_of(cfg, key).is_some()
}

pub(crate) fn configured_storage<'c>(
    cfg: &'c md_model::Configuration,
    prop: &str,
) -> Option<&'c md_model::MdObject> {
    storage_named(
        cfg,
        cfg.props.iter().find(|p| p.name == prop).map(|p| &p.value),
    )
}

pub(crate) fn variants_storage<'c>(
    cfg: &'c md_model::Configuration,
    report: &md_model::MdObject,
) -> Option<&'c md_model::MdObject> {
    storage_named(cfg, report.prop("VariantsStorage"))
}

fn storage_named<'c>(
    cfg: &'c md_model::Configuration,
    v: Option<&md_model::Value>,
) -> Option<&'c md_model::MdObject> {
    let Some(md_model::Value::Ref(r)) = v else {
        return None;
    };
    let mut storages = cfg
        .objects
        .iter()
        .filter(|o| o.kind == md_model::MdKind::SettingsStorage);
    if let Some(id) = r.id {
        return storages.find(|o| o.id == id);
    }
    let (word, name) = r.name.split_once('.')?;
    let word = bsl_prim::fold_name(word);
    if word != bsl_prim::fold_name("SettingsStorage")
        && word != bsl_prim::fold_name("ХранилищеНастроек")
    {
        return None;
    }
    storages.find(|o| bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name))
}

fn configured(cfg: &md_model::Configuration, prop: &str) -> bool {
    configured_storage(cfg, prop).is_some()
}

const VARIANT_FORMS: [(u32, &str, [&str; 2]); 2] = [
    (
        15,
        "DefaultLoadForm",
        ["ReportVariantsLoadForm", "ФормаЗагрузкиВариантовОтчетов"],
    ),
    (
        16,
        "DefaultSaveForm",
        ["ReportVariantsSaveForm", "ФормаСохраненияВариантовОтчетов"],
    ),
];

pub(crate) fn variants_form(
    cfg: &md_model::Configuration,
    key: &str,
) -> Option<(String, Option<[&'static str; 2]>)> {
    let rest = key.strip_prefix("urn:form:md:")?;
    let (kind, id) = rest.split_once(':')?;
    let kind: u32 = kind.parse().ok()?;
    let named = |storage: &md_model::MdObject, prop: &str| {
        let md_model::Value::Ref(r) = storage.prop(prop)? else {
            return None;
        };
        let form = storage.forms.iter().find(|f| {
            f.kind == md_model::SubKind::Form
                && (r.id == Some(f.id) || r.name.ends_with(&format!(".{}", f.name)))
        })?;
        Some(format!(
            "ХранилищеНастроек.{}.Форма.{}",
            storage.name, form.name
        ))
    };
    if let Some(prop) = match kind {
        10 => Some("DefaultLoadForm"),
        11 => Some("DefaultSaveForm"),
        _ => None,
    } {
        let storage = cfg.objects.iter().find(|o| {
            o.kind == md_model::MdKind::SettingsStorage
                && id.eq_ignore_ascii_case(&o.id.to_string())
        })?;
        return Some((named(storage, prop)?, None));
    }
    if !id.eq_ignore_ascii_case(&cfg.id.to_string()) {
        return None;
    }
    let (_, prop, names) = VARIANT_FORMS.iter().find(|(k, _, _)| *k == kind)?;
    let storage = configured_storage(cfg, "ReportsVariantsStorage")?;
    Some((named(storage, prop)?, Some(*names)))
}

pub(crate) struct Param<'a> {
    pub(crate) name: &'a str,
    pub(crate) nil: bool,
    pub(crate) text: &'a str,
}

pub(crate) fn check(
    cfg: &md_model::Configuration,
    key: &str,
    params: &[Param],
) -> Result<(), QueryError> {
    let Some(s) = storage_of(cfg, key) else {
        return Err(QueryError::Unobserved(format!("the form {key}")));
    };
    if configured(cfg, s.property) {
        return Err(QueryError::Unobserved(format!(
            "the form {key} of a storage of the configuration ({})",
            s.property
        )));
    }
    for p in params {
        match p.name {
            "КлючОбъекта" | "ObjectKey" if !p.nil => {}
            "КлючТекущихНастроек" | "CurrentSettingsKey" => {}
            "СтандартныеНастройки" | "StandardSettings" if p.nil => {}
            "СтандартныеНастройки" | "StandardSettings" if s.purpose == Purpose::Load =>
            {
                return Err(QueryError::Unobserved(format!(
                    "the standard settings given to the form {}",
                    s.form.name
                )));
            }
            "MobileVariant" => {}
            _ => {
                return Err(QueryError::Unobserved(format!(
                    "the parameter {} of the form {}",
                    p.name, s.form.name
                )));
            }
        }
    }
    if !params
        .iter()
        .any(|p| matches!(p.name, "КлючОбъекта" | "ObjectKey"))
    {
        return Err(QueryError::Unobserved(format!(
            "the form {} without the key of the object",
            s.form.name
        )));
    }
    Ok(())
}

pub(crate) fn is_storage_form_id(form_id: &str) -> bool {
    storage_by_form_id(form_id).is_some()
}

fn storage_by_form_id(form_id: &str) -> Option<&'static Storage> {
    let uuid = form_id.strip_prefix("urn:form:sys:")?;
    STORAGES
        .iter()
        .find(|s| s.form.uuid.eq_ignore_ascii_case(uuid))
}

fn load_settings_list(
    ex: &mut Execution,
    s: &Storage,
    object_key: &str,
) -> Result<Value, QueryError> {
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let storage = ex.call_global(s.standard, &mut []).map_err(failed)?;
    let list = ex
        .call_method(
            &storage,
            "ПолучитьСписок",
            &mut [Arg::Val(Value::from(object_key))],
            true,
        )
        .map_err(failed)?;
    ex.call_method(&list, "СортироватьПоПредставлению", &mut [], false)
        .map_err(failed)?;
    Ok(list)
}

fn activate_current_setting(
    ex: &mut Execution,
    list: &Value,
    current_key: Option<&str>,
) -> Result<(String, Option<i64>), QueryError> {
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    if let Some(key) = current_key
        && !key.is_empty()
    {
        let found = ex
            .call_method(
                list,
                "НайтиПоЗначению",
                &mut [Arg::Val(Value::from(key))],
                true,
            )
            .map_err(failed)?;
        if !matches!(found, Value::Undefined) {
            let pres = match ex.get_member(&found, "Представление").map_err(failed)? {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            let id = match ex
                .call_method(&found, "ПолучитьИдентификатор", &mut [], true)
                .map_err(failed)?
            {
                Value::Number(n) => n.to_string().parse::<i64>().ok(),
                _ => None,
            };
            return Ok((pres, id));
        }
    }
    let count = match ex
        .call_method(list, "Количество", &mut [], true)
        .map_err(failed)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut existing = Vec::with_capacity(count);
    for i in 0..count {
        let item = ex
            .call_method(
                list,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(failed)?;
        if let Value::String(s) = ex.get_member(&item, "Представление").map_err(failed)?
        {
            existing.push(s.to_string_lossy());
        }
    }
    let mut num = 1usize;
    loop {
        let candidate = if num == 1 {
            "Настройки".to_string()
        } else {
            format!("Настройки {num}")
        };
        if !existing.iter().any(|p| p == &candidate) {
            return Ok((candidate, None));
        }
        num += 1;
    }
}

fn current_row_id_in(
    ex: &mut Execution,
    list: &Value,
    current_key: Option<&str>,
) -> Result<Option<i64>, QueryError> {
    let Some(key) = current_key.filter(|k| !k.is_empty()) else {
        return Ok(None);
    };
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let found = ex
        .call_method(
            list,
            "НайтиПоЗначению",
            &mut [Arg::Val(Value::from(key))],
            true,
        )
        .map_err(failed)?;
    if matches!(found, Value::Undefined) {
        return Ok(None);
    }
    match ex
        .call_method(&found, "ПолучитьИдентификатор", &mut [], true)
        .map_err(failed)?
    {
        Value::Number(n) => Ok(n.to_string().parse::<i64>().ok()),
        _ => Ok(None),
    }
}

pub(crate) fn open(
    app: &Application,
    ex: &mut Execution,
    key: &str,
    object_key: &str,
    current_key: Option<&str>,
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, Opened), QueryError> {
    let cfg = &app.model().config;
    let s =
        storage_of(cfg, key).ok_or_else(|| QueryError::Unobserved(format!("the form {key}")))?;
    let f = s.form;
    let settings_list = load_settings_list(ex, s, object_key)?;
    let (save_name, current_row_id) = match s.purpose {
        Purpose::Save => activate_current_setting(ex, &settings_list, current_key)?,
        Purpose::Load => (
            String::new(),
            current_row_id_in(ex, &settings_list, current_key)?,
        ),
    };
    let form_id = format!("urn:form:sys:{}", f.uuid);
    let fid = uuid_of(format!("fid:{form_id}:{seq}").as_bytes());
    let spec = FormSpec::from_text(app, f.name, f.form_xml)
        .map_err(|e| QueryError::Unobserved(format!("{}: {e}", f.name)))?;
    let params = OpenParams {
        uuid: Some(fid.clone()),
        ..OpenParams::default()
    };
    let form = match open_on_server(ex, &spec, &params) {
        Ok(OpenOutcome::Opened(form)) => form,
        Ok(OpenOutcome::Cancelled) => return Err(QueryError::Cancelled),
        Err(e) => return Err(QueryError::Code(super::exc_text(&e))),
    };
    form.form
        .set_attribute("SettingsList", settings_list.clone());
    form.form
        .set_attribute("ObjectKey", Value::from(object_key));
    if s.purpose == Purpose::Save {
        form.form
            .set_attribute("SaveSettingsName", Value::from(save_name.as_str()));
        form.form.set_attribute("Initialization", Value::Bool(true));
    }
    let module = |ext: u32| {
        format!(
            "urn:module:sysform:{}@property='{MODULE_PROPERTY}';ext='{ext}'",
            f.uuid
        )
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
    leaf(&mut out, "id", &[], &form_id);
    leaf(&mut out, "altId", &[], key);
    leaf(&mut out, "fid", &[], &fid);
    leaf(&mut out, "fover", &[], &tokens.fover);
    leaf(&mut out, "assemblyVersion", &[], &tokens.confver);
    leaf(&mut out, "name", &[], f.name);
    leaf(&mut out, "name", &[], f.name);
    leaf(&mut out, "name", &[], s.names[0]);
    leaf(&mut out, "name", &[], s.names[1]);
    out.push_str("<objname/><objname/>");
    out.push_str(&format!(
        "<moduleIds><moduleName>mngbase/{}.lf</moduleName>",
        f.name
    ));
    leaf(&mut out, "contextModuleId", &[], &module(3));
    leaf(&mut out, "woContextModuleId", &[], &module(4));
    leaf(&mut out, "securityInfo", &[], SECURITY_INFO);
    out.push_str("<methods><srvMtd>");
    for (tag, name, params) in s.methods {
        let p = params
            .map(|n| format!(" params=\"{n}\""))
            .unwrap_or_default();
        out.push_str(&format!(
            "<{tag} xmlns=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"{name}\"{p}/>"
        ));
    }
    out.push_str("</srvMtd></methods></moduleIds>");
    let hidden_search = s.purpose == Purpose::Load && s.owner == Owner::List;
    if hidden_search {
        out.push_str(
            "<elchs><lf:elemcs type=\"3\" id=\"38\"><lf:addition visible=\"false\"><lf:searchStringData/>\
</lf:addition></lf:elemcs></elchs>",
        );
    }
    let (ids, command): (&[u32], &str) = match s.purpose {
        Purpose::Load => (&[1, 3, 5], "Load"),
        Purpose::Save => (&[1, 2, 3, 4], "Save"),
    };
    for id in ids {
        out.push_str(&format!("<property id=\"{id}\"/>"));
    }
    let purpose = if s.finish {
        " actionPurpose=\"Finish\""
    } else {
        ""
    };
    let handler = match s.purpose {
        Purpose::Load => "DoLoad",
        Purpose::Save => "DoSave",
    };
    out.push_str(&format!(
        "<command id=\"1:{COMMANDS}\" name=\"{command}\"{purpose}><lf:handlers>\
<lf:handler handlerName=\"{handler}\" callType=\"Before\"/></lf:handlers></command>"
    ));
    leaf(&mut out, "remotekey", &[], &fid.to_uppercase());
    let mut object = String::new();
    escape(object_key, &mut object);
    out.push_str("<props>");
    super::query::write_xdto(&mut out, ex, &settings_list)?;
    match s.purpose {
        Purpose::Load => {
            out.push_str(EMPTY_VALUE_LIST);
            out.push_str(&format!("<uo:v>{object}</uo:v>"));
        }
        Purpose::Save => {
            let mut escaped_name = String::new();
            escape(&save_name, &mut escaped_name);
            out.push_str(&format!("<uo:v>{escaped_name}</uo:v>"));
            out.push_str(&format!("<uo:v>{object}</uo:v>"));
            out.push_str("<uo:v>true</uo:v>");
        }
    }
    out.push_str("</props>");
    out.push_str(
        "<prms><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" seqUo=\"0\">\
<uo:structure name=\"parameters\"/></descriptions><type>parameters</type><data/></prms>",
    );
    let table = match s.purpose {
        Purpose::Load => 3,
        Purpose::Save => 1,
    };
    out.push_str(&format!(
        "<cd><t id=\"{table}\"><ccn>valueList</ccn></t></cd><dd><m ce=\"3\" fsff=\"true\"/>"
    ));
    if let Some(row_id) = current_row_id {
        out.push_str(&format!(
            "<t id=\"{table}\"><cr xsi:type=\"xs:decimal\">{row_id}</cr></t>"
        ));
    }
    out.push_str("</dd>");
    out.push_str("<cacheformid>00000000-0000-0000-0000-000000000000</cacheformid>");
    out.push_str(&format!(
        "<wokey>{}/Такси/НастройкиОкнаТонкогоКлиента</wokey>",
        f.name
    ));
    out.push_str("<ucDsc/>");
    if hidden_search {
        out.push_str(
            "<hippo><key/><pre><hlfl:item name=\"AdditionSearch#richGroup\"><hlfl:elem xsi:type=\"hlfl:RichElement\">\
<hlfl:e visible=\"false\"/></hlfl:elem></hlfl:item><hlfl:item name=\"AdditionSearch\">\
<hlfl:elem xsi:type=\"hlfl:TextBox\"><hlfl:e visible=\"false\" groupVisible=\"false\"/></hlfl:elem></hlfl:item>\
</pre></hippo>",
        );
    }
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
    let fields = match s.purpose {
        Purpose::Load => vec![
            field(1, "SettingsList", VALUE_LIST),
            field(3, "StandardSettings", VALUE_LIST),
            field(5, "ObjectKey", STRING),
        ],
        Purpose::Save => vec![
            field(1, "SettingsList", VALUE_LIST),
            field(2, "SaveSettingsName", STRING),
            field(3, "ObjectKey", STRING),
            field(4, "Initialization", BOOLEAN),
        ],
    };
    let opened = Opened {
        settings_key: None,
        rights: Default::default(),
        opening_ce: Some(3),
        fid,
        form_id,
        form,
        descr: Descr {
            structures: vec![Structure {
                name: "root".into(),
                fields,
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
        methods: (
            s.methods
                .iter()
                .map(|(_, name, _)| (*name).to_string())
                .collect(),
            Vec::new(),
        ),
        properties: Vec::new(),
    };
    Ok((out, opened))
}

pub(crate) fn call_method(
    ex: &mut Execution,
    o: &Opened,
    method: &str,
    args: &[Arg],
) -> Result<Value, QueryError> {
    let s = storage_by_form_id(&o.form_id)
        .ok_or_else(|| QueryError::Request(format!("call: unknown storage form {}", o.form_id)))?;
    let failed = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let str_attr = |name: &str| -> String {
        match o.form.form.attribute(name) {
            Some(Value::String(v)) => v.to_string_lossy(),
            _ => String::new(),
        }
    };
    let arg_val = |idx: usize| -> Value {
        match args.get(idx) {
            Some(Arg::Val(v)) => v.clone(),
            Some(Arg::Place(p)) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        }
    };
    match method {
        "CreateNewSetting" => {
            let object_key = str_attr("ObjectKey");
            let save_name = str_attr("SaveSettingsName");
            let descr = ex
                .construct_by_name("ОписаниеНастроек", &mut [])
                .map_err(failed)?;
            ex.set_member(&descr, "Представление", Value::from(save_name.as_str()))
                .map_err(failed)?;
            let storage = ex.call_global(s.standard, &mut []).map_err(failed)?;
            ex.call_method(
                &storage,
                "УстановитьОписание",
                &mut [
                    Arg::Val(Value::from(object_key.as_str())),
                    Arg::Val(Value::Undefined),
                    Arg::Val(descr),
                ],
                false,
            )
            .map_err(failed)
        }
        "GetSettingsList" => {
            let object_key = str_attr("ObjectKey");
            load_settings_list(ex, s, &object_key)
        }
        "DeleteSettingsItem" => {
            let object_key = str_attr("ObjectKey");
            let key_to_delete = arg_val(0);
            let user = ex.call_global("ИмяПользователя", &mut []).map_err(failed)?;
            let storage = ex.call_global(s.standard, &mut []).map_err(failed)?;
            ex.call_method(
                &storage,
                "Удалить",
                &mut [
                    Arg::Val(Value::from(object_key.as_str())),
                    Arg::Val(key_to_delete),
                    Arg::Val(user),
                ],
                false,
            )
            .map_err(failed)?;
            load_settings_list(ex, s, &object_key)
        }
        "FindByPresentationAtServer" => {
            let list = arg_val(0);
            let want = match arg_val(1) {
                Value::String(v) => v.to_string_lossy(),
                _ => String::new(),
            };
            let count = match ex
                .call_method(&list, "Количество", &mut [], true)
                .map_err(failed)?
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
                    .map_err(failed)?;
                if let Value::String(p) = ex.get_member(&item, "Представление").map_err(failed)?
                    && p.to_string_lossy() == want
                {
                    return Ok(item);
                }
            }
            Ok(Value::Undefined)
        }
        "ActivateCurrentSettingAtServer" => {
            let cur = match arg_val(0) {
                Value::String(v) => Some(v.to_string_lossy()),
                _ => None,
            };
            let list = o
                .form
                .form
                .attribute("SettingsList")
                .unwrap_or(Value::Undefined);
            let (name, _) = activate_current_setting(ex, &list, cur.as_deref())?;
            o.form
                .form
                .set_attribute("SaveSettingsName", Value::from(name.as_str()));
            Ok(Value::Undefined)
        }
        _ => Err(QueryError::Request(format!(
            "call: {method} is not a server method of {}",
            s.form.name
        ))),
    }
}

const LOAD_MODULE: &str = "\u{feff}&AtClient\r\n\
Procedure DoLoad(Command)\r\n\
\tIf Items.SettingsList.CurrentRow = Undefined Then\r\n\
\t\tClose();\r\n\
\tElse\r\n\
\t\tListItem = SettingsList.FindById(Items.SettingsList.CurrentRow);\r\n\
\t\tClose(New SettingsChoice(ListItem.Value));\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tIf SelectedRow <> Undefined Then\r\n\
\t\tListItem = SettingsList.FindById(SelectedRow);\r\n\
\t\tClose(New SettingsChoice(ListItem.Value));\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeAddRow(Item, Cancel, Clone, Parent, Folder)\r\n\
\tCancel = True;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeRowChange(Item, Cancel)\r\n\
\tCancel = True;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeDeleteRow(Item, Cancel)\r\n\
\tCancel = True;\r\n\
\tIf Item.CurrentRow = Undefined Then\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tListItem = SettingsList.FindById(Item.CurrentRow);\r\n\
\tShowQueryBox(New NotifyDescription(\"SettingsListBeforeDeleteRowComplete\", ThisObject, ListItem), \"Удалить настройки \"\"\" + ListItem.Presentation + \"\"\"?\", QuestionDialogMode.YesNo);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeDeleteRowComplete(Result, ListItem) Export\r\n\
\tIf Result = DialogReturnCode.Yes Then\r\n\
\t\tSettingsList = DeleteSettingsItem(ListItem.Value);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n";

const SAVE_MODULE: &str = "\u{feff}&AtClient\r\n\
Function FindByPresentationAtClient(List, Presentation)\r\n\
\tFor Each Item In List Do\r\n\
\t\tIf Item.Presentation = Presentation Then\r\n\
\t\t\tReturn Item;\r\n\
\t\tEndIf;\r\n\
\tEndDo;\r\n\
\tReturn Undefined;\r\n\
EndFunction\r\n\
\r\n\
&AtClient\r\n\
Procedure SelectSetting()\r\n\
\tTempItem = FindByPresentationAtClient(SettingsList, SaveSettingsName);\r\n\
\tIf TempItem <> Undefined Then\r\n\
\t\tShowQueryBox(New NotifyDescription(\"SelectSettingComplete\", ThisObject, TempItem), \"Заменить ранее сохраненные настройки \"\"\" + SaveSettingsName + \"\"\"?\", QuestionDialogMode.YesNo);\r\n\
\tElse\r\n\
\t\tResSettingsKey = CreateNewSetting();\r\n\
\t\tClose(New SettingsChoice(ResSettingsKey));\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SelectSettingComplete(Result, TempItem) Export\r\n\
\tIf Result <> DialogReturnCode.Yes Then\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tClose(New SettingsChoice(TempItem.Value));\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure DoSave(Command)\r\n\
\tSelectSetting();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListSelection(Item, SelectedRow, Field, StandardProcessing)\r\n\
\tStandardProcessing = False;\r\n\
\tSelectSetting();\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListOnActivateRow(Item)\r\n\
\tIf Initialization Then\r\n\
\t\tInitialization = False;\r\n\
\tElsIf Item.CurrentRow <> Undefined Then\r\n\
\t\tSaveSettingsName = SettingsList.FindById(Item.CurrentRow).Presentation;\r\n\
\tEndIf;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeRowChange(Item, Cancel)\r\n\
\tCancel = True;\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeDeleteRow(Item, Cancel)\r\n\
\tCancel = True;\r\n\
\tIf Item.CurrentRow = Undefined Then\r\n\
\t\tReturn;\r\n\
\tEndIf;\r\n\
\tListItem = SettingsList.FindById(Item.CurrentRow);\r\n\
\tShowQueryBox(New NotifyDescription(\"SettingsListBeforeDeleteRowComplete\", ThisObject, ListItem), \"Удалить настройки \"\"\" + ListItem.Presentation + \"\"\"?\", QuestionDialogMode.YesNo);\r\n\
EndProcedure\r\n\
\r\n\
&AtClient\r\n\
Procedure SettingsListBeforeDeleteRowComplete(Result, ListItem) Export\r\n\
\tIf Result = DialogReturnCode.Yes Then\r\n\
\t\tSettingsList = DeleteSettingsItem(ListItem.Value);\r\n\
\tEndIf;\r\n\
EndProcedure\r\n";

const MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    let rest = base.strip_prefix("urn:module:sysform:")?;
    let (uuid, tail) = rest.split_once('@')?;
    let s = STORAGES
        .iter()
        .find(|s| s.form.uuid.eq_ignore_ascii_case(uuid))?;
    match tail {
        t if t == format!("property='{MODULE_PROPERTY}';ext='3'") => Some(
            match s.purpose {
                Purpose::Load => LOAD_MODULE,
                Purpose::Save => SAVE_MODULE,
            }
            .as_bytes()
            .to_vec(),
        ),
        t if t == format!("property='{MODULE_PROPERTY}';ext='4'") => {
            Some(MODULE_WOC.as_bytes().to_vec())
        }
        _ => None,
    }
}
