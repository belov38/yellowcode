use md_model::{Configuration, MdKind, MdObject, ModuleKind, SubKind, Value};
use sha2::{Digest, Sha256};

use super::xml::{PROLOG, end, escape, leaf, open};

const PROP_APP_MODULE: &str = "d22e852a-cf8a-4f77-8ccb-3548e7792bea";
const PROP_MODULE: &str = "d5963243-262e-4398-b4d7-fb16d06484f6";
const PROP_FORM_MODULE: &str = "32e087ab-1491-49b6-aba7-43571b41ac2b";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";

pub(crate) const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";
const NS_APP: &str = "http://v8.1c.ru/8.2/managed-application/core";
pub(crate) const NS_CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
pub(crate) const NS_V8: &str = "http://v8.1c.ru/8.1/data/core";
pub(crate) const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
pub(crate) const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub fn token(seed: &[u8]) -> String {
    hex_token(&Sha256::digest(seed))
}

pub(crate) fn hex_token(h: &[u8]) -> String {
    let mut s: String = h[..16].iter().map(|b| format!("{b:02x}")).collect();
    s.push_str("00000000");
    s
}

pub fn uuid_of(seed: &[u8]) -> String {
    let h = Sha256::digest(seed);
    let b = &h[..16];
    let x: Vec<String> = b.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        x[..4].concat(),
        x[4..6].concat(),
        x[6..8].concat(),
        x[8..10].concat(),
        x[10..].concat()
    )
}

pub struct ServerInfo {
    pub alias: String,
    pub instance: String,
    pub build: String,
}

fn text_prop<'a>(props: &'a [md_model::Prop], name: &str) -> &'a str {
    props
        .iter()
        .find(|p| p.name == name)
        .and_then(|p| match &p.value {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

fn bool_prop(o: &MdObject, name: &str) -> bool {
    matches!(o.prop(name), Some(Value::Bool(true)))
        || matches!(o.prop(name), Some(Value::Text(t)) if t == "true")
}

pub fn config_token(cfg: &Configuration) -> String {
    let mut seed = cfg.id.to_string().into_bytes();
    for m in &cfg.modules {
        seed.extend_from_slice(&m.source);
    }
    seed.extend_from_slice(text_prop(&cfg.props, "Version").as_bytes());
    seed.extend_from_slice(&(cfg.objects.len() as u64).to_le_bytes());
    token(&seed)
}

pub use super::forms_token::forms_token;

pub fn types_token(cfg: &Configuration) -> String {
    token(types_body(cfg).as_bytes())
}

fn ns_open(out: &mut String, root: &str, ns: &[(&str, &str)], attrs: &[(&str, &str)]) {
    out.push_str(PROLOG);
    out.push('<');
    out.push_str(root);
    for (p, u) in ns {
        if p.is_empty() {
            out.push_str(&format!(" xmlns=\"{u}\""));
        } else {
            out.push_str(&format!(" xmlns:{p}=\"{u}\""));
        }
    }
    for (k, v) in attrs {
        out.push_str(&format!(" {k}=\""));
        escape(v, out);
        out.push('"');
    }
    out.push('>');
}

fn el(out: &mut String, name: &str, text: &str) {
    leaf(out, name, &[], text);
}

pub(crate) fn window_interface(cfg: &Configuration) -> &'static str {
    interface_of(text_prop(&cfg.props, "InterfaceCompatibilityMode"))
}

pub(crate) fn client_interface_variant(cfg: &Configuration) -> &'static str {
    match text_prop(&cfg.props, "InterfaceCompatibilityMode") {
        "Version8_5" | "Version8_5EnableTaxi" => "Version8_5",
        "Version8_2" | "Version8_2EnableTaxi" => "Version8_2",
        _ => "Taxi",
    }
}

fn interface_of(mode: &str) -> &'static str {
    if matches!(mode, "Version8_5" | "Version8_5EnableTaxi") {
        "Версия8_5"
    } else {
        "Такси"
    }
}

pub(crate) fn wokey(cfg: &Configuration, name: &str) -> String {
    wokey_in(text_prop(&cfg.props, "InterfaceCompatibilityMode"), name)
}

fn wokey_in(mode: &str, name: &str) -> String {
    let interface = interface_of(mode);
    let settings = if mode == "TaxiEnableVersion8_2" {
        "НастройкиОкна"
    } else {
        "НастройкиОкнаТонкогоКлиента"
    };
    format!("{name}/{interface}/{settings}")
}

pub fn start_window_versions(
    cfg: &Configuration,
    mut version_of: impl FnMut(&str) -> Option<String>,
) -> [(&'static str, String); 4] {
    let compat: u32 = compat_number(cfg).parse().unwrap_or(80501);
    let desktop = if compat < 80303 {
        "РабочийСтол"
    } else if compat < 80309 {
        "СтартоваяСтраница"
    } else {
        "НачальнаяСтраница"
    };
    let zero = "00000000-0000-0000-0000-000000000000";
    let mut ver = |name: &str| version_of(&wokey(cfg, name)).unwrap_or_else(|| zero.to_string());
    [
        ("mainWindowOptionsVer", ver("ОсновноеОкно")),
        ("notifyWindowOptionsVer", ver("ОкноОповещений")),
        ("stateWindowOptionsVer", ver("ОкноСостояния")),
        ("desktopSpliterPosVer", ver(desktop)),
    ]
}

pub(crate) fn compat_code(cfg: &Configuration) -> u32 {
    let m = text_prop(&cfg.props, "CompatibilityMode");
    let digits: Vec<u32> = m
        .trim_start_matches("Version")
        .split('_')
        .filter_map(|p| p.parse().ok())
        .collect();
    match digits.as_slice() {
        [a, b, c] => a * 10000 + b * 100 + c,
        _ => 80501,
    }
}

fn compat_number(cfg: &Configuration) -> String {
    compat_code(cfg).to_string()
}

pub fn login_body(cfg: &Configuration, s: &ServerInfo, seance: &str, seance_no: u32) -> String {
    let mut out = String::new();
    ns_open(
        &mut out,
        "response",
        &[
            ("", NS_WS),
            ("app", NS_APP),
            ("cfg", NS_CFG),
            ("v8", NS_V8),
            ("xs", NS_XS),
            ("xsi", NS_XSI),
        ],
        &[
            ("noFontConfigOnServer", "false"),
            ("noFontsOnServer", "false"),
            ("confNotSaved", "false"),
        ],
    );
    el(&mut out, "app:infoBaseInstanceID", &s.instance);
    el(&mut out, "app:infoBaseAlias", &s.alias);
    leaf(
        &mut out,
        "app:locale",
        &[
            ("name", "ru_RU"),
            ("useSeanceFormats", "true"),
            ("firstDayOfWeek", "0"),
        ],
        "",
    );
    let langs: Vec<&MdObject> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Language)
        .collect();
    let code = |o: &MdObject| text_prop(&o.props, "LanguageCode").to_string();
    let first = langs
        .first()
        .map(|o| code(o))
        .unwrap_or_else(|| "ru".into());
    open(
        &mut out,
        "app:langs",
        &[("alias", &first), ("current", &first), ("default", &first)],
        false,
    );
    for o in &langs {
        let c = code(o);
        let text = o
            .synonym
            .0
            .iter()
            .find(|(l, _)| *l == first)
            .map(|(_, t)| t.as_str())
            .unwrap_or(&o.name);
        leaf(&mut out, "app:lang", &[("id", &c), ("code", &o.name)], text);
    }
    end(&mut out, "app:langs");
    let conf = config_token(cfg);
    el(&mut out, "app:config", &conf);
    el(&mut out, "app:assemblyVersion", &conf);
    el(
        &mut out,
        "app:types",
        &token(types_body(cfg).as_bytes())[..32],
    );
    el(
        &mut out,
        "app:user",
        &uuid_of(format!("user:{seance}").as_bytes()),
    );
    el(&mut out, "app:rolesID", "0");
    el(&mut out, "app:seance", seance);
    el(&mut out, "app:seanceNo", &seance_no.to_string());
    el(&mut out, "app:userRunMode", "2");
    el(&mut out, "app:configRunMode", "1");
    let compat = compat_number(cfg);
    el(&mut out, "app:compatibilityMode", &compat);
    el(&mut out, "app:compatibilityModeLive", &compat);
    el(&mut out, "app:interfaceCompatibilityMode", "0");
    el(&mut out, "app:userSeparatorsEmpty", "true");
    el(&mut out, "app:training", "false");
    el(&mut out, "app:modalityUseMode", "2");
    el(&mut out, "app:rigthClientsStart", "127");
    el(&mut out, "app:syncCallsUseMode", "2");
    el(&mut out, "app:interactiveSecurity", "1");
    el(&mut out, "app:defaultPaperWidth", "210");
    el(&mut out, "app:defaultPaperHeight", "297");
    el(&mut out, "app:beginningOfCentury", "1950");
    el(&mut out, "app:infoBaseInFileMode", "true");
    el(&mut out, "app:countryUA", "false");
    el(&mut out, "app:credAns6", "");
    el(&mut out, "app:passwordRequirementsComplianceStatus", "0");
    el(&mut out, "app:passwordExpirationTicksLeft", "0");
    el(&mut out, "app:passwordMinLength", "0");
    el(&mut out, "app:cannotChangePassword", "false");
    out.push_str("</response>");
    out
}

fn type_id(cfg: &Configuration, name: &str) -> Option<String> {
    cfg.index
        .types
        .iter()
        .find(|(_, n)| n.as_str() == name)
        .map(|(id, _)| id.to_string())
}

const REF_KINDS: &[(MdKind, &str, &str, &str, &str, &str)] = &[
    (
        MdKind::ChartOfCharacteristicTypes,
        "refs",
        "99892482-ed55-4fb5-a7f7-20888820a758",
        "cfg:ChartOfCharacteristicTypesRef",
        "ChartOfCharacteristicTypesRef",
        "ПланВидовХарактеристикСсылка",
    ),
    (
        MdKind::ExchangePlan,
        "refs",
        "0a52f9de-73ea-4507-81e8-66217bead73a",
        "cfg:ExchangePlanRef",
        "ExchangePlanRef",
        "ПланОбменаСсылка",
    ),
    (
        MdKind::Catalog,
        "refs",
        "e61ef7b8-f3e1-4f4b-8ac7-676e90524997",
        "cfg:CatalogRef",
        "CatalogRef",
        "СправочникСсылка",
    ),
    (
        MdKind::Document,
        "refs",
        "38bfd075-3e63-4aaa-a93e-94521380d579",
        "cfg:DocumentRef",
        "DocumentRef",
        "ДокументСсылка",
    ),
];

const TYPE_SETS: &[(&str, &str, Option<MdKind>)] = &[
    (
        "cc48cafe-e438-41a6-a8fc-b4e5abc0f313",
        "cfg:ConstantValueManager",
        None,
    ),
    (
        "0a52f9de-73ea-4507-81e8-66217bead73a",
        "cfg:ExchangePlanRef",
        Some(MdKind::ExchangePlan),
    ),
    ("280f5f0e-9c8a-49cc-bf6d-4d296cc17a63", "cfg:AnyRef", None),
    (
        "214fa4d8-6ba4-4748-a5e1-6332b5887780",
        "cfg:BusinessProcessRef",
        Some(MdKind::BusinessProcess),
    ),
    (
        "11e5f865-1501-40c6-b4d4-022095a296a5",
        "cfg:BusinessProcessRoutePointRef",
        Some(MdKind::BusinessProcess),
    ),
    (
        "99892482-ed55-4fb5-a7f7-20888820a758",
        "cfg:ChartOfCharacteristicTypesRef",
        Some(MdKind::ChartOfCharacteristicTypes),
    ),
    (
        "6291e9b3-8df5-44e1-b6b2-d9fe008016c0",
        "cfg:TaskRef",
        Some(MdKind::Task),
    ),
    (
        "ac606d60-0209-4159-8e4c-794bc091ce38",
        "cfg:ChartOfAccountsRef",
        Some(MdKind::ChartOfAccounts),
    ),
    (
        "593cd424-0877-470d-91f9-b90a982059b4",
        "cfg:ChartOfCalculationTypesRef",
        Some(MdKind::ChartOfCalculationTypes),
    ),
];

fn table_of(cfg: &Configuration, o: &MdObject) -> String {
    let i = cfg.objects.iter().position(|x| x.id == o.id).unwrap_or(0);
    (i + 1).to_string()
}

pub fn types_body(cfg: &Configuration) -> String {
    let mut out = String::new();
    ns_open(
        &mut out,
        "response",
        &[
            ("", NS_WS),
            ("app", NS_APP),
            ("cfg", NS_CFG),
            ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
            ("v8", NS_V8),
            ("xs", NS_XS),
            ("xsi", NS_XSI),
        ],
        &[("namespace", NS_CFG)],
    );
    let of = |k: MdKind| cfg.objects.iter().filter(move |o| o.kind == k);
    if of(MdKind::Enum).next().is_some() {
        open(
            &mut out,
            "app:enums",
            &[
                ("clsid", "474c3bf6-08b5-4ddc-a2ad-989cedf11583"),
                ("name", "cfg:EnumRef"),
                ("en", "EnumRef"),
                ("ru", "ПеречислениеСсылка"),
            ],
            false,
        );
        for o in of(MdKind::Enum) {
            let id = type_id(cfg, &format!("EnumRef.{}", o.name)).unwrap_or_default();
            let table = table_of(cfg, o);
            open(
                &mut out,
                "app:type",
                &[("clsid", &id), ("table", &table), ("code", &o.name)],
                false,
            );
            for v in o
                .children
                .iter()
                .filter(|c| c.tag == md_model::ChildTag::EnumValue)
            {
                leaf(
                    &mut out,
                    "app:val",
                    &[
                        ("uuid", &v.id.to_string()),
                        ("code", &v.name),
                        ("color", "auto"),
                    ],
                    "",
                );
            }
            end(&mut out, "app:type");
        }
        end(&mut out, "app:enums");
    }
    for (kind, el_name, clsid, name, en, ru) in REF_KINDS {
        if of(*kind).next().is_none() {
            continue;
        }
        open(
            &mut out,
            &format!("app:{el_name}"),
            &[("clsid", clsid), ("name", name), ("en", en), ("ru", ru)],
            false,
        );
        for o in of(*kind) {
            let id = type_id(cfg, &format!("{en}.{}", o.name)).unwrap_or_default();
            let table = table_of(cfg, o);
            leaf(
                &mut out,
                "app:type",
                &[("clsid", &id), ("table", &table), ("code", &o.name)],
                "",
            );
        }
        end(&mut out, &format!("app:{el_name}"));
    }
    if of(MdKind::AccumulationRegister).next().is_some() {
        open(
            &mut out,
            "app:regs",
            &[
                ("en", "AccumulationRegisterRecordKey"),
                ("ru", "РегистрНакопленияКлючЗаписи"),
            ],
            false,
        );
        for o in of(MdKind::AccumulationRegister) {
            let id = type_id(cfg, &format!("AccumulationRegisterRecordKey.{}", o.name))
                .unwrap_or_default();
            let recorder = recorder_of(cfg, o);
            let mut a = vec![("clsid", id.as_str()), ("code", o.name.as_str())];
            if let Some(r) = &recorder {
                a.push(("recorder", r));
            }
            leaf(&mut out, "app:type", &a, "");
        }
        end(&mut out, "app:regs");
    }
    if of(MdKind::InformationRegister).next().is_some() {
        open(
            &mut out,
            "app:infoRegs",
            &[
                ("clsid", "07a69271-b204-40d7-842e-a5ce48c0c9bc"),
                ("name", "cfg:InformationRegisterRecordSet"),
                ("en", "InformationRegisterRecordKey"),
                ("ru", "РегистрСведенийКлючЗаписи"),
            ],
            false,
        );
        for o in of(MdKind::InformationRegister) {
            let id = type_id(cfg, &format!("InformationRegisterRecordKey.{}", o.name))
                .unwrap_or_default();
            let periodic = text_prop(&o.props, "InformationRegisterPeriodicity");
            let mut a = vec![("clsid", id.as_str()), ("code", o.name.as_str())];
            if !periodic.is_empty() && periodic != "Nonperiodical" {
                a.push(("period", "true"));
            }
            a.push(("present", o.name.as_str()));
            open(&mut out, "app:type", &a, false);
            for d in o
                .children
                .iter()
                .filter(|c| c.tag == md_model::ChildTag::Dimension)
            {
                let ty = d
                    .type_desc()
                    .map(|t| {
                        t.types
                            .iter()
                            .map(|r| r.name.to_string())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                leaf(&mut out, "app:dim", &[("name", &d.name), ("type", &ty)], "");
            }
            end(&mut out, "app:type");
        }
        end(&mut out, "app:infoRegs");
    }
    for o in of(MdKind::ChartOfCharacteristicTypes) {
        let name = format!("Characteristic.{}", o.name);
        let id = type_id(cfg, &name).unwrap_or_default();
        leaf(
            &mut out,
            "app:typeSet",
            &[("clsid", &id), ("name", &format!("cfg:{name}"))],
            "",
        );
    }
    for (clsid, name, kind) in TYPE_SETS {
        if kind.is_some_and(|k| of(k).next().is_some()) {
            continue;
        }
        leaf(
            &mut out,
            "app:typeSet",
            &[("clsid", clsid), ("name", name)],
            "",
        );
    }
    if of(MdKind::Constant).next().is_some() {
        open(
            &mut out,
            "app:constValueKeys",
            &[("en", "ConstantValueKey"), ("ru", "КонстантаКлючЗначения")],
            false,
        );
        for o in of(MdKind::Constant) {
            let id = type_id(cfg, &format!("ConstantValueKey.{}", o.name)).unwrap_or_default();
            leaf(
                &mut out,
                "app:type",
                &[("clsid", &id), ("code", &o.name)],
                "",
            );
        }
        end(&mut out, "app:constValueKeys");
    }
    out.push_str("</response>");
    out
}

fn recorder_of(cfg: &Configuration, reg: &MdObject) -> Option<String> {
    cfg.objects
        .iter()
        .filter(|o| o.kind == MdKind::Document)
        .find(|d| match d.prop("RegisterRecords") {
            Some(Value::RefList(l)) => l
                .iter()
                .any(|r| r.id == Some(reg.id) || r.name.ends_with(&format!(".{}", reg.name))),
            _ => false,
        })
        .map(|d| format!("cfg:DocumentRef.{}", d.name))
}

pub fn start_info_body(cfg: &Configuration, s: &ServerInfo) -> String {
    let name = cfg
        .objects
        .first()
        .map(|_| text_prop(&cfg.props, "Name"))
        .unwrap_or("");
    let vendor = text_prop(&cfg.props, "Vendor");
    let version = text_prop(&cfg.props, "Version");
    let cfg_id = cfg.id.to_string();
    let zero = "00000000-0000-0000-0000-000000000000";
    let mut out = String::new();
    ns_open(
        &mut out,
        "response",
        &[
            ("", NS_WS),
            ("app", NS_APP),
            ("cfg", NS_CFG),
            ("cmi", "http://v8.1c.ru/8.2/managed-application/cmi"),
            (
                "us",
                "http://v8.1c.ru/8.2/managed-application/user-settings",
            ),
            ("v8", NS_V8),
            ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
            ("xs", NS_XS),
            ("xsi", NS_XSI),
        ],
        &[
            ("hasConfigExt", "false"),
            ("mainWindowMode", "Normal"),
            ("infoBaseInstanceID", &s.instance),
            ("confName", name),
            ("commConfName", name),
            ("commConfURL", ""),
            ("commProvName", vendor),
            ("commProvURL", ""),
            ("subsystemsPanelVer", zero),
            ("foVer", &fo_version(cfg)),
            ("mainWindowOptionsVer", zero),
            ("notifyWindowOptionsVer", zero),
            ("stateWindowOptionsVer", zero),
            ("desktopSpliterPosVer", zero),
            (
                "desktopFormsWindowSettingsVerHash",
                "d41d8cd98f00b204e9800998ecf8427e",
            ),
            ("enableOutput", "true"),
            ("allowAllFunctionsMode", "true"),
            ("allowSaveUserData", "true"),
            ("clientSettings", "272"),
            ("debugServerHTTP", ""),
            ("allowFullTextSearch", "true"),
            ("taxi", "true"),
            ("clientInterfaceVariant", client_interface_variant(cfg)),
            ("clientInterfaceTheme", "Light"),
            ("clientInterfaceThemeFromAuto", "Light"),
            ("clientInterfaceScale", "Normal"),
            ("defWindowOpeningVariant", "OpenDataInDialogs"),
            ("newInterfaceByDefault", "true"),
            ("largeFont", "true"),
            ("searchFormPresent", "false"),
            ("allowMWMNormal", "true"),
            ("allowMWMWorkplace", "true"),
            ("allowMWMEmbeddedWorkplace", "true"),
            ("allowMWMFullscreenWorkplace", "true"),
            ("allowMWMKiosk", "true"),
        ],
    );
    leaf(
        &mut out,
        "app:navStartPoint",
        &[("fragment", &cfg_id), ("subTheme", &format!("0:{cfg_id}"))],
        "",
    );
    out.push_str(&config_desktop_xml(cfg, "app:"));
    el(&mut out, "app:styleEntries", "");
    el(&mut out, "app:fullConfName", &format!("{name} ({version})"));
    el(&mut out, "app:extensionLicensingText", "");
    el(
        &mut out,
        "app:configLicenseInfo",
        "Проверка лицензионного использования не выполнялась",
    );
    el(&mut out, "app:compress", "сжатие: ZSTD");
    out.push_str(
        "<app:panels><app:top><app:panel><app:uuid>b553047f-c9aa-4157-978d-448ecad24248</app:uuid></app:panel></app:top>\
<app:top><app:panel><app:uuid>b2735bd3-d822-4430-ba59-c9e869693b24</app:uuid></app:panel></app:top>\
<app:panelDef id=\"b553047f-c9aa-4157-978d-448ecad24248\"/><app:panelDef id=\"13322b22-3960-4d68-93a6-fe2dd7f28ca3\"/>\
<app:panelDef id=\"c933ac92-92cd-459d-81cc-e0c8a83ced99\"/><app:panelDef id=\"cbab57f2-a0f3-4f0a-89ea-4cb19570ab75\"/>\
<app:panelDef id=\"b2735bd3-d822-4430-ba59-c9e869693b24\"/></app:panels>",
    );
    for e in [
        "app:choiceHistory",
        "app:userName",
        "app:fullUserName",
        "app:externalResourceMode",
    ] {
        el(&mut out, e, "");
    }
    el(&mut out, "app:deploymentType", "2");
    out.push_str("<app:errorProcessingSettings>");
    for e in [
        "createReportMode",
        "createCrashReport",
        "addUserName",
        "addSystemInfo",
        "addScreenshot",
        "addErrorFullDescription",
        "addConfigInfo",
    ] {
        el(&mut out, &format!("app:{e}"), "AskUser");
    }
    el(&mut out, "app:sendCrashReportTo1C", "Send");
    out.push_str("</app:errorProcessingSettings>");
    el(&mut out, "app:configHash", &config_token(cfg));
    el(&mut out, "app:configCode", name);
    el(&mut out, "app:configVersion", version);
    el(&mut out, "app:dataZoneString", "");
    el(&mut out, "app:configChangeEnabled", "true");
    el(&mut out, "app:serverVersion", &s.build);
    el(&mut out, "app:serverType", "Windows_x86_64");
    el(&mut out, "app:serverDBMS", "DBEng8");
    el(&mut out, "app:serverNeedFunctionalities", "");
    el(&mut out, "app:urlExtDataSupport", "true");
    out.push_str(
        "<app:startupErrorProcessingSettings><app:helpTextFormatted>false</app:helpTextFormatted><app:helpText/>\
<app:helpUrl/><app:serviceUrl/><app:additionalInfo/></app:startupErrorProcessingSettings>",
    );
    for e in [
        "app:appVariant",
        "app:dataZoneStringExclCondOff",
        "app:confCaption",
        "app:confShortCaption",
    ] {
        el(&mut out, e, "");
    }
    out.push_str("</response>");
    out
}

pub fn fo_version(cfg: &Configuration) -> String {
    uuid_of(format!("fo:{}", config_token(cfg)).as_bytes())
}

pub struct ModuleDef {
    pub id: String,
    pub text: Vec<u8>,
}

pub(crate) fn module_id(owner: &str, property: &str, ext: Option<&str>, text: &[u8]) -> String {
    let ext = ext.map(|e| format!(";ext='{e}'")).unwrap_or_default();
    format!(
        "urn:module:md:{owner}@property='{property}'{ext};version='{}'",
        token(text)
    )
}

fn common_flag(o: &MdObject, name: &str) -> bool {
    bool_prop(o, name)
}

pub fn defs_body(cfg: &Configuration) -> String {
    let mut out = String::new();
    ns_open(
        &mut out,
        "response",
        &[
            ("", NS_WS),
            ("m", "http://v8.1c.ru/8.2/managed-application/modules"),
            ("xs", NS_XS),
            ("xsi", NS_XSI),
        ],
        &[("alias", "ru")],
    );
    let sec = |out: &mut String| {
        leaf(out, "m:securityInfo", &[], SECURITY_INFO);
    };
    if let Some(m) = cfg
        .modules
        .iter()
        .find(|m| m.kind == ModuleKind::ManagedApplicationModule)
    {
        let id = module_id(&cfg.id.to_string(), PROP_APP_MODULE, None, &m.source);
        open(
            &mut out,
            "m:main",
            &[
                ("id", &id),
                ("name", "МодульУправляемогоПриложения"),
                ("cached", "0"),
            ],
            false,
        );
        sec(&mut out);
        end(&mut out, "m:main");
    }
    let commons: Vec<&MdObject> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonModule)
        .collect();
    for o in &commons {
        if !common_flag(o, "ClientManagedApplication") {
            continue;
        }
        let text = o
            .modules
            .first()
            .map(|m| m.source.as_slice())
            .unwrap_or(&[]);
        let id = module_id(&o.id.to_string(), PROP_MODULE, None, text);
        let name = format!("ОбщийМодуль.{}.Модуль", o.name);
        let mut a = vec![
            ("id", id.as_str()),
            ("code", o.name.as_str()),
            ("name", name.as_str()),
        ];
        if common_flag(o, "Global") {
            a.push(("global", "true"));
        }
        a.push(("cached", "0"));
        open(&mut out, "m:client", &a, false);
        sec(&mut out);
        end(&mut out, "m:client");
    }
    for o in &commons {
        if !(common_flag(o, "Server") && common_flag(o, "ServerCall")) {
            continue;
        }
        let text = o
            .modules
            .first()
            .map(|m| m.source.as_slice())
            .unwrap_or(&[]);
        let id = module_id(&o.id.to_string(), PROP_MODULE, None, text);
        open(
            &mut out,
            "m:server",
            &[("id", &id), ("code", &o.name), ("cached", "0")],
            false,
        );
        sec(&mut out);
        end(&mut out, "m:server");
    }
    out.push_str("</response>");
    out
}

fn thin_client_text(text: &str) -> (String, Vec<bool>) {
    use bsl_syntax::{ExecContext, PreprocSymbols, SourceText, TokenKind};
    let src = SourceText::from_module_str("", text);
    let lexed = bsl_syntax::tokenize(&src);
    let pp = bsl_syntax::preprocess(
        &src,
        &lexed,
        PreprocSymbols::for_context(ExecContext::ThinClient),
        false,
    );
    let unchanged = || (text.to_string(), vec![false; source_lines(text).len()]);
    if pp
        .tokens
        .iter()
        .any(|t| matches!(t.kind, TokenKind::Bad(_)))
    {
        return unchanged();
    }
    let kept: std::collections::HashSet<u32> = pp.tokens.iter().map(|t| t.span.start).collect();
    let mut units = src.units().to_vec();
    let mut blank = |start: u32, end: u32| {
        for u in units
            .get_mut(start as usize..end as usize)
            .unwrap_or_default()
        {
            if !matches!(*u, 0x09 | 0x0A | 0x0D) {
                *u = 0x20;
            }
        }
    };
    let mut marks: Vec<(u32, u32, bool)> = Vec::with_capacity(lexed.tokens.len());
    for t in &lexed.tokens {
        let blanked = match t.kind {
            TokenKind::Directive => true,
            _ => !kept.contains(&t.span.start),
        };
        let first = src.pos(t.span.start).line;
        let last = src.pos(t.span.end.saturating_sub(1).max(t.span.start)).line;
        marks.push((first, last, blanked));
    }
    for t in &lexed.tokens {
        match t.kind {
            TokenKind::Directive => {
                let word: String = String::from_utf16_lossy(
                    src.units()
                        .get(t.span.start as usize..t.span.end as usize)
                        .unwrap_or_default(),
                )
                .trim_start_matches('#')
                .split(|c: char| !c.is_alphanumeric())
                .next()
                .unwrap_or("")
                .to_lowercase();
                if matches!(
                    word.as_str(),
                    "если"
                        | "if"
                        | "иначеесли"
                        | "elsif"
                        | "иначе"
                        | "else"
                        | "конецесли"
                        | "endif"
                ) {
                    blank(t.span.start, t.span.end);
                }
            }
            _ if !kept.contains(&t.span.start) => blank(t.span.start, t.span.end),
            _ => {}
        }
    }
    let out = String::from_utf16_lossy(&units);
    let between_blanked = |line: u32| {
        let before = marks.iter().rev().find(|(_, last, _)| *last < line);
        let after = marks.iter().find(|(first, _, _)| *first > line);
        matches!((before, after), (Some((_, _, true)), Some((_, _, true))))
    };
    let flags = source_lines(text)
        .into_iter()
        .zip(source_lines(&out))
        .enumerate()
        .map(|(i, ((a, _), (b, _)))| {
            (!a.trim().is_empty() && b.trim().is_empty())
                || (a.trim().is_empty() && u32::try_from(i + 1).is_ok_and(&between_blanked))
        })
        .collect();
    (out, flags)
}

fn source_lines(text: &str) -> Vec<(String, String)> {
    let src = bsl_syntax::SourceText::from_module_str("", text);
    let units = src.units();
    let count = src.line_count();
    let mut out = Vec::with_capacity(count as usize);
    let mut start = 0usize;
    for n in 1..=count {
        let line = src.line_units(n);
        let end = start + line.len();
        let next = if n == count {
            units.len()
        } else {
            (end + 1..=units.len())
                .find(|&k| u32::try_from(k).is_ok_and(|k| src.pos(k).line == n + 1))
                .unwrap_or(units.len())
        };
        out.push((
            String::from_utf16_lossy(line),
            String::from_utf16_lossy(units.get(end..next).unwrap_or_default()),
        ));
        start = next;
    }
    out
}

#[derive(Default)]
struct ModuleLayout {
    methods_end: usize,
    body: Option<(usize, usize)>,
    comments: std::collections::HashMap<usize, usize>,
}

fn module_layout(text: &str) -> ModuleLayout {
    use bsl_syntax::{Kw, SourceText, TokenKind};
    let src = SourceText::from_module_str("", text);
    let lexed = bsl_syntax::tokenize(&src);
    let tokens = &lexed.tokens;
    let mut out = ModuleLayout::default();
    if tokens.iter().any(|t| matches!(t.kind, TokenKind::Bad(_))) {
        return out;
    }
    let line = |at: u32| src.pos(at).line.saturating_sub(1) as usize;
    let mut i = 0;
    let mut end: Option<u32> = None;
    while let Some(t) = tokens.get(i) {
        let next = |mut i: usize, stop: &[TokenKind]| {
            while tokens
                .get(i)
                .is_some_and(|t| t.kind != TokenKind::Eof && !stop.contains(&t.kind))
            {
                i += 1;
            }
            i
        };
        match t.kind {
            TokenKind::Eof => break,
            TokenKind::Directive | TokenKind::Unknown => i += 1,
            TokenKind::Amp => {
                i += 2;
                if tokens.get(i).is_some_and(|t| t.kind == TokenKind::LParen) {
                    i = next(i, &[TokenKind::RParen]) + 1;
                }
            }
            TokenKind::Kw(Kw::Var) => i = next(i, &[TokenKind::Semicolon]) + 1,
            TokenKind::Kw(Kw::Procedure | Kw::Function) => {
                i = next(
                    i,
                    &[
                        TokenKind::Kw(Kw::EndProcedure),
                        TokenKind::Kw(Kw::EndFunction),
                    ],
                );
                if let Some(last) = tokens.get(i).filter(|t| t.kind != TokenKind::Eof) {
                    out.methods_end = line(last.span.start) + 1;
                    end = Some(last.span.end);
                }
                i += 1;
            }
            _ if tokens
                .get(i + 1)
                .is_some_and(|n| matches!(n.kind, TokenKind::Kw(Kw::Procedure | Kw::Function))) =>
            {
                i += 1;
            }
            _ => {
                let first = line(t.span.start);
                let after = end.filter(|e| line(*e) == first).unwrap_or(t.span.start);
                out.body = Some((first, src.pos(after).col.saturating_sub(1) as usize));
                break;
            }
        }
    }
    let units = src.units();
    let mut from = 0usize;
    for t in tokens {
        let to = t.span.start as usize;
        let mut k = from;
        while k + 1 < to {
            if units[k] == u16::from(b'/') && units[k + 1] == u16::from(b'/') {
                let pos = src.pos(u32::try_from(k).unwrap_or(u32::MAX));
                let l = pos.line.saturating_sub(1) as usize;
                out.comments
                    .entry(l)
                    .or_insert(pos.col.saturating_sub(1) as usize);
                while k < to && !matches!(units[k], 0x0A | 0x0D) {
                    k += 1;
                }
            } else {
                k += 1;
            }
        }
        from = t.span.end as usize;
    }
    out
}

pub fn form_module_part(text: &str, ext: &str) -> String {
    let whole = module_layout(text);
    let after_methods = whole.body.is_some().then_some(whole.methods_end);
    let (text, blanked) = thin_client_text(text);
    let text = text.as_str();
    let layout = module_layout(text);
    let client = ext == "3";
    let want: &[&str] = match ext {
        "3" => &["&наклиенте", "&atclient"],
        _ => &[
            "&наклиентенасерверебезконтекста",
            "&atclientatservernocontext",
        ],
    };
    let mut keep = false;
    let mut in_method = false;
    let mut pending: Option<bool> = None;
    let mut out = String::with_capacity(text.len());
    let lines = source_lines(text);
    for (i, (line, end)) in lines.iter().enumerate() {
        if after_methods.is_some_and(|m| i >= m) {
            (keep, in_method) = (false, false);
        }
        let of_body = layout.body.is_some_and(|(b, _)| i >= b);
        let shared = layout
            .body
            .filter(|(b, _)| i == *b && i < whole.methods_end);
        if shared.is_none() && client && of_body {
            if blanked.get(i).copied().unwrap_or(false) {
                out.push_str(line);
            } else if !line.trim_start().starts_with('#') {
                out.push_str(split_at(line, layout.comments.get(&i)).0);
            }
            out.push_str(end);
            continue;
        }
        if shared.is_none()
            && !client
            && (of_body || whole.methods_end > 0 && after_methods.is_some_and(|m| i >= m))
        {
            out.push_str(end);
            continue;
        }
        if blanked.get(i).copied().unwrap_or(false) {
            if keep || !in_method {
                out.push_str(line);
            }
            out.push_str(end);
            continue;
        }
        let t = line.trim().trim_start_matches('\u{feff}').to_lowercase();
        if t == "&ignore" {
            let of_part = lines
                .iter()
                .skip(i + 1)
                .map(|(l, _)| l.trim().to_lowercase())
                .take_while(|l| l.starts_with('&'))
                .any(|l| want.contains(&&*l));
            if of_part {
                out.push_str(line);
            }
            out.push_str(end);
            continue;
        }
        let starts = t.starts_with("процедура ")
            || t.starts_with("функция ")
            || t.starts_with("procedure ")
            || t.starts_with("function ")
            || t.starts_with("асинх ")
            || t.starts_with("async ");
        if t.starts_with('&') {
            let d = t
                .split(|c: char| c.is_whitespace() || c == '(')
                .next()
                .unwrap_or("");
            let is_ext_ann = matches!(
                d,
                "&перед"
                    | "&после"
                    | "&вместо"
                    | "&изменениеиконтроль"
                    | "&before"
                    | "&after"
                    | "&around"
                    | "&changeandvalidate"
            );
            if !is_ext_ann {
                pending = Some(want.contains(&d));
            }
        }
        if starts {
            keep = pending.take().unwrap_or(false);
            in_method = true;
        }
        let variables = !keep && (t.starts_with("перем ") || t.starts_with("var "));
        let variables_kept = variables && pending.take() == Some(true);
        let directive_kept = t.starts_with('&') && pending == Some(true);
        if let Some((_, col)) = shared {
            let code = split_at(line, layout.comments.get(&i)).0;
            out.push_str(match (client, keep) {
                (true, true) => code,
                (true, false) => split_at(code, Some(&col)).1,
                (false, true) => split_at(code, Some(&col)).0,
                (false, false) => "",
            });
        } else if keep || directive_kept || variables_kept {
            let indent = line.len() - line.trim_start().len();
            if line[indent..].starts_with("//") {
                out.push_str(&line[..indent]);
            } else {
                out.push_str(line);
            }
        }
        out.push_str(end);
        if t.starts_with("конецпроцедуры")
            || t.starts_with("конецфункции")
            || t.starts_with("endprocedure")
            || t.starts_with("endfunction")
        {
            keep = false;
            in_method = false;
        }
    }
    out
}

fn split_at<'l>(line: &'l str, at: Option<&usize>) -> (&'l str, &'l str) {
    let mut units = 0;
    let byte = at.and_then(|at| {
        line.char_indices().find_map(|(byte, c)| {
            let here = units >= *at;
            units += c.len_utf16();
            here.then_some(byte)
        })
    });
    line.split_at(byte.unwrap_or(line.len()))
}

pub fn modules(cfg: &Configuration) -> Vec<ModuleDef> {
    let mut out = Vec::new();
    if let Some(m) = cfg
        .modules
        .iter()
        .find(|m| m.kind == ModuleKind::ManagedApplicationModule)
    {
        out.push(ModuleDef {
            id: module_id(&cfg.id.to_string(), PROP_APP_MODULE, None, &m.source),
            text: m.source.clone(),
        });
    }
    for o in &cfg.objects {
        if o.kind == MdKind::CommonModule {
            if let Some(m) = o.modules.first() {
                out.push(ModuleDef {
                    id: module_id(&o.id.to_string(), PROP_MODULE, None, &m.source),
                    text: m.source.clone(),
                });
            }
            continue;
        }
        out.extend(form_modules_of(o));
    }
    out
}

fn form_modules_of(o: &MdObject) -> Vec<ModuleDef> {
    let mut out = Vec::new();
    for f in o.forms.iter().filter(|f| f.kind == SubKind::Form) {
        let source = f.module.as_ref().map_or(&[][..], |m| &m.source[..]);
        out.extend(form_parts(&f.id.to_string(), source));
    }
    if o.kind == MdKind::CommonForm {
        let source = o
            .modules
            .iter()
            .find(|m| m.kind == ModuleKind::FormModule)
            .map_or(&[][..], |m| &m.source[..]);
        out.extend(form_parts(&o.id.to_string(), source));
    }
    out
}

fn parse_md_module_id(id: &str) -> Option<(brace::Guid, &str, Option<&str>)> {
    let rest = id.strip_prefix("urn:module:md:")?;
    let base = rest.split(";version=").next().unwrap_or(rest);
    let (guid_str, attrs) = base.split_once("@property='")?;
    let guid = brace::Guid::parse(guid_str)?;
    let (prop, tail) = attrs.split_once('\'')?;
    let ext = if tail.is_empty() {
        None
    } else {
        let ext_val = tail.strip_prefix(";ext='")?.strip_suffix('\'')?;
        Some(ext_val)
    };
    Some((guid, prop, ext))
}

pub(crate) fn form_source(cfg: &Configuration, id: brace::Guid) -> Option<String> {
    let source = cfg.objects.iter().find_map(|o| {
        if o.kind == MdKind::CommonForm && o.id == id {
            return o
                .modules
                .iter()
                .find(|m| m.kind == ModuleKind::FormModule)
                .map(|m| &m.source[..]);
        }
        o.forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id == id)
            .and_then(|f| f.module.as_ref())
            .map(|m| &m.source[..])
    })?;
    Some(String::from_utf8_lossy(source).into_owned())
}

pub fn form_module_src(cfg: &Configuration, id: &str) -> Option<Vec<u8>> {
    if let Some(t) = super::sysform::module_src(id) {
        return Some(t);
    }
    if let Some(t) = super::adopted::module_src(cfg, id) {
        return Some(t);
    }
    let (guid, prop, ext) = parse_md_module_id(id)?;
    if prop != PROP_FORM_MODULE {
        return None;
    }
    let ext = ext.filter(|&e| e == "3" || e == "4")?;
    for o in cfg
        .objects
        .iter()
        .filter(|o| o.kind != MdKind::CommonModule)
    {
        if let Some(f) = o
            .forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id == guid)
        {
            let source = f.module.as_ref().map_or(&[][..], |m| &m.source[..]);
            let text = String::from_utf8_lossy(source);
            return Some(as_served(form_module_part(&text, ext).as_bytes()));
        }
        if o.kind == MdKind::CommonForm && o.id == guid {
            let source = o
                .modules
                .iter()
                .find(|m| m.kind == ModuleKind::FormModule)
                .map_or(&[][..], |m| &m.source[..]);
            let text = String::from_utf8_lossy(source);
            return Some(as_served(form_module_part(&text, ext).as_bytes()));
        }
    }
    None
}

fn form_parts(form: &str, source: &[u8]) -> Vec<ModuleDef> {
    let text = String::from_utf8_lossy(source);
    ["3", "4"]
        .iter()
        .map(|ext| ModuleDef {
            id: module_id(form, PROP_FORM_MODULE, Some(ext), source),
            text: form_module_part(&text, ext).into_bytes(),
        })
        .collect()
}

pub fn form_module_id(form: &str, source: &[u8], ext: &str) -> String {
    module_id(form, PROP_FORM_MODULE, Some(ext), source)
}

pub fn module_defs(cfg: &Configuration, app: &appobj::Application, id: &str) -> Option<String> {
    let key = |s: &str| s.split(";version=").next().unwrap_or(s).to_string();
    let want = key(id);
    let o = cfg.objects.iter().find(|o| {
        o.kind == MdKind::CommonModule
            && common_flag(o, "Server")
            && common_flag(o, "ServerCall")
            && o.modules.first().is_some_and(|m| {
                key(&module_id(&o.id.to_string(), PROP_MODULE, None, &m.source)) == want
            })
    })?;
    let r = app
        .modules()
        .module_ref(&format!("ОбщийМодуль.{}.Модуль", o.name))
        .or_else(|| app.modules().module_ref(&format!("ОбщийМодуль.{}", o.name)))?;
    let compiled = app.modules().compiled(r).ok()?;
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\">"
    ));
    for m in compiled
        .methods
        .iter()
        .filter(|m| m.export && !m.callable_only)
    {
        let func = format!("{:?}", m.kind) == "Function";
        let tag = if func { "func" } else { "proc" };
        let n = m.params.len().to_string();
        let name = m.name.name.to_string();
        let mut a = vec![
            ("xmlns", "http://v8.1c.ru/8.2/managed-application/modules"),
            ("name", name.as_str()),
        ];
        if !m.params.is_empty() {
            a.push(("params", n.as_str()));
        }
        let params: Vec<String> = m
            .params
            .iter()
            .enumerate()
            .filter(|(_, p)| p.default.is_some() || p.by_val)
            .map(|(i, p)| {
                let mut s = format!("<param pos=\"{i}\"");
                if p.default.is_some() {
                    s.push_str(" def=\"true\"");
                }
                if p.by_val {
                    s.push_str(" dir=\"In\"");
                }
                s.push_str("/>");
                s
            })
            .collect();
        if params.is_empty() {
            leaf(&mut out, tag, &a, "");
        } else {
            open(&mut out, tag, &a, false);
            out.push_str(&params.concat());
            end(&mut out, tag);
        }
    }
    out.push_str("</response>");
    Some(out)
}

pub fn module_src(cfg: &Configuration, id: &str) -> Option<Vec<u8>> {
    if let Some(t) = super::sysform::module_src(id) {
        return Some(t);
    }
    let (guid, prop, ext) = parse_md_module_id(id)?;
    if prop == PROP_FORM_MODULE {
        return form_module_src(cfg, id);
    }
    if ext.is_some() {
        return None;
    }
    if prop == PROP_APP_MODULE && guid == cfg.id {
        let m = cfg
            .modules
            .iter()
            .find(|m| m.kind == ModuleKind::ManagedApplicationModule)?;
        return Some(as_served(&m.source));
    }
    if prop == PROP_MODULE {
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonModule && o.id == guid)?;
        let m = o.modules.first()?;
        return Some(as_served(&m.source));
    }
    None
}

fn as_served(text: &[u8]) -> Vec<u8> {
    let body = text.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(text);
    let mut out = vec![0xEF, 0xBB, 0xBF];
    let mut prev = 0u8;
    for &b in body {
        if b == b'\n' && prev != b'\r' {
            out.push(b'\r');
        }
        out.push(b);
        prev = b;
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct DesktopForm {
    pub side: &'static str,
    pub cid: String,
    pub uuid: String,
    pub height: String,
    pub visibility: DesktopVisibility,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DesktopVisibility {
    pub common: bool,
    pub roles: Vec<(String, bool)>,
}

impl DesktopVisibility {
    pub fn visible(&self, roles: &[String]) -> bool {
        if roles.is_empty() {
            return self.common;
        }
        roles.iter().any(|r| {
            self.roles
                .iter()
                .find(|(x, _)| x.eq_ignore_ascii_case(r))
                .map_or(self.common, |(_, v)| *v)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Desktop {
    pub state: String,
    pub forms: Vec<DesktopForm>,
}

fn flag(n: Option<&brace::Node>) -> Option<bool> {
    match n?.at(1)?.text()? {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

pub fn desktop(cfg: &Configuration) -> Option<Desktop> {
    let l = cfg.parts.home_page.as_ref()?.node.as_list()?;
    let state = l.get(1)?.text()?.to_owned();
    let mut out = Desktop {
        state,
        forms: Vec::new(),
    };
    let mut i = 2usize;
    for side in ["left", "right"] {
        let Some(n) = l
            .get(i)
            .and_then(|n| n.text())
            .and_then(|t| t.parse::<usize>().ok())
        else {
            break;
        };
        i += 1;
        for it in l.get(i..i + n).unwrap_or_default() {
            let id = it.at(1);
            let (Some("0"), Some(cid), Some(uuid), Some(height)) = (
                it.at(0).and_then(|k| k.text()),
                id.and_then(|f| f.at(0)).and_then(|u| u.text()),
                id.and_then(|f| f.at(1)).and_then(|u| u.text()),
                it.at(2).and_then(|h| h.text()),
            ) else {
                continue;
            };
            let roles_of = it.at(3).and_then(|v| v.at(1));
            let Some(common) = flag(roles_of.and_then(|v| v.at(1))) else {
                continue;
            };
            let count = roles_of
                .and_then(|v| v.at(2))
                .and_then(|c| c.text())
                .and_then(|c| c.parse::<usize>().ok())
                .unwrap_or(0);
            let roles: Option<Vec<(String, bool)>> = (0..count)
                .map(|k| {
                    let v = roles_of?;
                    Some((
                        v.at(3 + 2 * k)?.text()?.to_ascii_lowercase(),
                        flag(v.at(4 + 2 * k))?,
                    ))
                })
                .collect();
            let Some(roles) = roles else {
                continue;
            };
            out.forms.push(DesktopForm {
                side,
                cid: format!("{cid}:{uuid}"),
                uuid: uuid.to_ascii_lowercase(),
                height: height.to_string(),
                visibility: DesktopVisibility { common, roles },
            });
        }
        i += n;
    }
    Some(out)
}

pub fn desktop_xml(state: Option<&str>, forms: &[(&DesktopForm, bool)], prefix: &str) -> String {
    let mut out = format!(
        "<{prefix}desktop state=\"{}\" availFormCount=\"{}\"",
        state.unwrap_or("1"),
        forms.len()
    );
    let shown: Vec<&DesktopForm> = forms.iter().filter(|(_, v)| *v).map(|(f, _)| *f).collect();
    if shown.is_empty() {
        out.push_str("/>");
        return out;
    }
    out.push('>');
    for side in ["left", "right"] {
        for f in shown.iter().filter(|f| f.side == side) {
            out.push_str(&format!(
                "<{prefix}{side} id=\"urn:form:md:{}\" height=\"{}\" visible=\"true\"/>",
                f.cid, f.height
            ));
        }
    }
    out.push_str(&format!("</{prefix}desktop>"));
    out
}

pub fn config_desktop_xml(cfg: &Configuration, prefix: &str) -> String {
    let Some(d) = desktop(cfg) else {
        return desktop_xml(None, &[], prefix);
    };
    let forms: Vec<(&DesktopForm, bool)> = d
        .forms
        .iter()
        .filter(|f| brace::Guid::parse(&f.uuid).is_some_and(|g| cfg.full_name(g).is_some()))
        .map(|f| (f, f.visibility.visible(&[])))
        .collect();
    desktop_xml(Some(&d.state), &forms, prefix)
}
