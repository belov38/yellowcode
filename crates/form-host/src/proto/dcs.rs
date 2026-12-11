use md_model::{ChildTag, Configuration, MdKind, MdObject, TypeDescription, Value as MdValue};
use roxmltree::Node;

use super::dlist::MainTable;
use super::host::Tokens;
use super::query::QueryError;
use super::xml::{PROLOG, escape};

pub(crate) const SETTINGS_FORM_ID: &str = "urn:form:md:21";

const QUERY_TEMPLATE: &str = include_str!("dcs/settings_query.xml");
const ELEMENTS: &str = include_str!("dcs/settings_elements.xml");
const LAYOUTER: &str = include_str!("dcs/settings_layouter.xml");
const DATA_DESCR: &str = include_str!("dcs/settings_data_descr.xml");

const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";
const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_DL: &str = "http://v8.1c.ru/8.2/managed-application/dynamic-list";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_CORE: &str = "http://v8.1c.ru/8.1/data/core";
const NS_CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

const SETTINGS_DECLS: &str = " xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

const PREFIXES: &[(&str, &str)] = &[
    ("cfg", NS_CFG),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    (
        "hlfl",
        "http://v8.1c.ru/8.3/managed-application/logform/hippo",
    ),
    ("lf", "http://v8.1c.ru/8.2/managed-application/logform"),
    (
        "lfl",
        "http://v8.1c.ru/8.2/managed-application/logform/layouter",
    ),
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("v8", NS_CORE),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", NS_XSI),
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
];

const USER_SETTINGS: &[&str] = &[
    "Filter",
    "Order",
    "ConditionalAppearance",
    "SettingStructure",
];

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn parse(body: &[u8]) -> Result<roxmltree::Document<'_>, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("dcs: not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    roxmltree::Document::parse(text).map_err(|e| QueryError::Request(format!("dcs: {e}")))
}

fn kid<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn kid_text<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    kid(n, name).and_then(|c| c.text()).unwrap_or("").trim()
}

pub(crate) fn is_settings_query(body: &[u8]) -> bool {
    parse(body).is_ok_and(|d| kid_text(d.root_element(), "id") == SETTINGS_FORM_ID)
}

#[derive(Clone, Debug)]
pub(crate) struct SettingsForm {
    pub(crate) fid: String,
    pub(crate) list_fid: String,
}

struct Params<'a, 'i> {
    source: Node<'a, 'i>,
    settings: Node<'a, 'i>,
    user: Node<'a, 'i>,
    fixed: Node<'a, 'i>,
}

fn params<'a, 'i>(root: Node<'a, 'i>) -> Result<Params<'a, 'i>, QueryError> {
    let prms =
        kid(root, "prms").ok_or_else(|| unobserved("the settings form without parameters"))?;
    let mut found: Vec<(&str, Node)> = Vec::new();
    for p in prms.children().filter(|c| c.is_element()) {
        let name = kid_text(p, "name");
        let val = kid(p, "val")
            .ok_or_else(|| unobserved(format!("the parameter {name} without a value")))?;
        if !matches!(
            name,
            "ИсточникДоступныхНастроек"
                | "Настройки"
                | "ПользовательскиеНастройки"
                | "ФиксированныеНастройки"
        ) {
            return Err(unobserved(format!(
                "the parameter {name} of the settings form of a list"
            )));
        }
        found.push((name, val));
    }
    let get = |n: &str| {
        found
            .iter()
            .find(|(k, _)| *k == n)
            .map(|(_, v)| *v)
            .ok_or_else(|| {
                unobserved(format!(
                    "the settings form of a list without the parameter {n}"
                ))
            })
    };
    Ok(Params {
        source: get("ИсточникДоступныхНастроек")?,
        settings: get("Настройки")?,
        user: get("ПользовательскиеНастройки")?,
        fixed: get("ФиксированныеНастройки")?,
    })
}

pub(crate) fn source_form(body: &[u8]) -> Result<String, QueryError> {
    let d = parse(body)?;
    let p = params(d.root_element())?;
    let id =
        kid(p.source, "sourceID").ok_or_else(|| unobserved("a settings source without its id"))?;
    if id.attribute((NS_XSI, "type")).map(|t| t.rsplit(':').next())
        != Some(Some("ULSettingsSourceFormCreationParam"))
    {
        return Err(unobserved(
            "a settings source of another kind than a list form",
        ));
    }
    Ok(kid_text(id, "formUUID").to_string())
}

pub(crate) fn open_settings(
    cfg: &Configuration,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, SettingsForm), QueryError> {
    open_with(&bar_group(cfg)?, body, seq, tokens)
}

fn open_with(
    group: &BarGroup,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, SettingsForm), QueryError> {
    let text =
        std::str::from_utf8(body).map_err(|_| QueryError::Request("query: not UTF-8".into()))?;
    let d = parse(body)?;
    let p = params(d.root_element())?;
    let sid =
        kid(p.source, "sourceID").ok_or_else(|| unobserved("a settings source without its id"))?;
    if p.source.attribute("behaviour") != Some("2") || kid_text(sid, "kind") != "0" {
        return Err(unobserved(
            "a settings source of a list other than observed",
        ));
    }
    let list_fid = kid_text(sid, "formUUID").to_string();
    let data = raw_text(text, "dl:data")
        .ok_or_else(|| unobserved("a settings source without its data"))?;
    let kinds: Vec<&str> = p
        .user
        .children()
        .filter(|c| c.is_element())
        .map(|c| {
            c.attribute((NS_XSI, "type"))
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("")
        })
        .collect();
    if kinds != USER_SETTINGS {
        return Err(unobserved(format!(
            "the settings form of a list with the user settings {kinds:?}"
        )));
    }
    if p.fixed.children().any(|c| c.is_element()) {
        return Err(unobserved(
            "the settings form of a list with fixed settings",
        ));
    }
    let mut props = String::from("<props><uo:v>");
    write_settings(&mut props, "settings", p.settings, false)?;
    props.push_str(&format!(
        "<source xmlns=\"{NS_DCS_SETTINGS}\" behaviour=\"2\"><sourceID xmlns:dl=\"{NS_DL}\" \
xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>0</dl:kind><dl:formUUID>"
    ));
    escape(&list_fid, &mut props);
    props.push_str("</dl:formUUID><dl:data>");
    props.push_str(data);
    props.push_str("</dl:data></sourceID></source>");
    write_settings(&mut props, "userSettings", p.user, true)?;
    props.push_str(&format!("<fixedSettings{SETTINGS_DECLS}/>"));
    props.push_str("</uo:v></props>");
    let fid = super::session::uuid_of(format!("list-settings:{seq}:{list_fid}").as_bytes());
    let answer = with_group(QUERY_TEMPLATE, group)
        .replace("{FID}", &fid)
        .replace("{REMOTEKEY}", &fid.to_uppercase())
        .replace("{FOVER}", &tokens.fover)
        .replace("{CONFVER}", &tokens.confver)
        .replace("{PROPS}", &props);
    Ok((format!("{PROLOG}{answer}"), SettingsForm { fid, list_fid }))
}

fn raw_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let a = text.find(&open)? + open.len();
    let b = text[a..].find(&format!("</{tag}>"))?;
    Some(&text[a..a + b])
}

fn write_settings(out: &mut String, name: &str, val: Node, user: bool) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::{X, xml::Writer};
    let mut x = X::from_node(val, false);
    for k in &x.kids {
        if k.ns != NS_DCS_SETTINGS {
            return Err(unobserved(format!(
                "an item {} of the {name} of a list",
                k.name
            )));
        }
    }
    if user {
        for k in &mut x.kids {
            super::query::with_item_ids(k);
        }
    } else {
        super::query::with_item_ids(&mut x);
    }
    out.push_str(&format!("<{name}{SETTINGS_DECLS}"));
    if x.kids.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    let mut w = Writer::new(out, PREFIXES);
    for k in &x.kids {
        w.element(k, NS_DCS_SETTINGS);
    }
    out.push_str(&format!("</{name}>"));
    Ok(())
}

struct BarGroup {
    id: String,
    name: String,
    title: String,
}

fn bar_group(cfg: &Configuration) -> Result<BarGroup, QueryError> {
    let groups: Vec<&MdObject> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::CommandGroup)
        .filter(|o| matches!(o.prop("Category"), Some(MdValue::Text(c)) if c.trim() == "FormCommandBar"))
        .collect();
    let [g] = groups.as_slice() else {
        return Err(unobserved(format!(
            "the settings form of a list in a configuration with {} command groups of the form command bar",
            groups.len()
        )));
    };
    let title = g
        .synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map(|(_, t)| t.clone())
        .unwrap_or_else(|| g.name.clone());
    Ok(BarGroup {
        id: g.id.to_string(),
        name: g.name.clone(),
        title,
    })
}

fn with_group(t: &str, g: &BarGroup) -> String {
    let mut name = String::new();
    escape(&g.name, &mut name);
    let mut title = String::new();
    escape(&g.title, &mut title);
    t.replace("{GROUP_ID}", &g.id)
        .replace("{GROUP_TITLE}", &title)
        .replace("{GROUP}", &name)
}

pub(crate) fn elements(cfg: &Configuration) -> Result<String, QueryError> {
    Ok(format!(
        "{PROLOG}{}",
        with_group(ELEMENTS, &bar_group(cfg)?)
    ))
}

pub(crate) fn layouter() -> String {
    format!("{PROLOG}{LAYOUTER}")
}

pub(crate) fn data_descr() -> String {
    format!("{PROLOG}{DATA_DESCR}")
}

pub(crate) fn ul_form(body: &[u8]) -> Result<String, QueryError> {
    let d = parse(body)?;
    let r = d.root_element();
    let ul = kid(r, "ulForm")
        .ok_or_else(|| unobserved("a request of the composer without its list form"))?;
    if kid_text(ul, "kind") != "0" {
        return Err(unobserved(
            "a request of the composer of another kind than a list form",
        ));
    }
    if !kid_text(r, "setupObjectPath").is_empty() {
        return Err(unobserved(
            "a request of the composer of a nested setup object",
        ));
    }
    Ok(kid_text(ul, "formUUID").to_string())
}

pub(super) fn answer(items: &str) -> String {
    format!(
        "{PROLOG}<request xmlns=\"{NS_WS}\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"{NS_XSI}\">{items}</request>"
    )
}

pub(crate) fn initial_info() -> String {
    answer("<haveParameterFields>false</haveParameterFields>")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FieldUse {
    Filter,
    Order,
    Selection,
}

#[derive(Clone, Debug)]
pub(super) enum Kind {
    Str(u32),
    Num {
        digits: u32,
        fraction: u32,
        nonnegative: bool,
    },
    Date(&'static str),
    Bool,
    Ref(String),
    Table,
}

pub(super) struct Field {
    pub(super) int: String,
    pub(super) rus: Option<&'static str>,
    pub(super) title: String,
    pub(super) kind: Kind,
    pub(super) predefined_name: bool,
    pub(super) quick: bool,
    pub(super) folders: Option<String>,
    pub(super) links: Vec<(String, String, String)>,
    pub(super) inputs: bool,
}

pub(crate) fn child_fields(
    cfg: &Configuration,
    body: &[u8],
    t: &MainTable,
) -> Result<String, QueryError> {
    let d = parse(body)?;
    let r = d.root_element();
    let usage = match kid_text(r, "fieldUse") {
        "2" => FieldUse::Filter,
        "5" => FieldUse::Order,
        "1" => FieldUse::Selection,
        u => return Err(unobserved(format!("getChildFields of the use {u}"))),
    };
    if !kid_text(r, "parentFieldPath").is_empty() {
        return Err(unobserved("getChildFields of the fields of a field"));
    }
    for (tag, want) in [
        ("levelCount", "1"),
        ("orderType", "1"),
        ("onlyWithUserAccess", "true"),
        ("onlyWithFeatureAccess", "true"),
    ] {
        let v = kid_text(r, tag);
        if v != want {
            return Err(unobserved(format!("getChildFields with {tag} {v}")));
        }
    }
    let mut fields = fields_of(cfg, t)?;
    fields.retain(|f| match usage {
        FieldUse::Filter => true,
        FieldUse::Order => !matches!(f.kind, Kind::Table | Kind::Str(0)) && !f.predefined_name,
        FieldUse::Selection => !matches!(f.kind, Kind::Table | Kind::Str(0)),
    });
    fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
    let mut out = String::new();
    for f in &fields {
        write_field(&mut out, f, usage);
    }
    Ok(answer(&out))
}

pub(super) fn write_field(out: &mut String, f: &Field, usage: FieldUse) {
    out.push_str("<item><dataPathInt>");
    escape(&f.int, out);
    out.push_str("</dataPathInt>");
    if let Some(r) = f.rus {
        out.push_str("<dataPathRus>");
        escape(r, out);
        out.push_str("</dataPathRus>");
    }
    out.push_str("<title>");
    escape(&f.title, out);
    out.push_str("</title>");
    let core = format!(" xmlns=\"{NS_CORE}\"");
    match &f.kind {
        Kind::Table => {
            out.push_str("<isFolder>true</isFolder><isTable>true</isTable><availableCompareKind>1048575</availableCompareKind>");
            out.push_str("</item>");
            return;
        }
        Kind::Str(len) => out.push_str(&format!(
            "<valueType><Type{core}>xs:string</Type><StringQualifiers{core}><Length>{len}</Length>\
<AllowedLength>Variable</AllowedLength></StringQualifiers></valueType>"
        )),
        Kind::Num { digits, fraction, nonnegative } => out.push_str(&format!(
            "<valueType><Type{core}>xs:decimal</Type><NumberQualifiers{core}><Digits>{digits}</Digits>\
<FractionDigits>{fraction}</FractionDigits><AllowedSign>{}</AllowedSign></NumberQualifiers></valueType>",
            if *nonnegative { "Nonnegative" } else { "Any" }
        )),
        Kind::Date(fr) => out.push_str(&format!(
            "<valueType><Type{core}>xs:dateTime</Type><DateQualifiers{core}><DateFractions>{fr}</DateFractions>\
</DateQualifiers></valueType>"
        )),
        Kind::Bool => out.push_str(&format!("<valueType><Type{core}>xs:boolean</Type></valueType>")),
        Kind::Ref(r) => {
            out.push_str(&format!("<valueType><Type{core} xmlns:d4p1=\"{NS_CFG}\">d4p1:"));
            escape(r, out);
            out.push_str("</Type></valueType>");
        }
    }
    if matches!(f.kind, Kind::Str(_) | Kind::Num { .. } | Kind::Bool) {
        out.push_str("<isLeaf>true</isLeaf>");
    }
    if usage == FieldUse::Selection && matches!(f.kind, Kind::Date(_)) {
        out.push_str(
            "<isDateAdditionAvailable xsi:type=\"xs:boolean\">true</isDateAdditionAvailable>",
        );
    }
    if usage != FieldUse::Filter {
        out.push_str("</item>");
        return;
    }
    let compare = match &f.kind {
        _ if f.predefined_name => 51331,
        Kind::Str(0) => 1_033_280,
        Kind::Str(_) => 1_035_519,
        Kind::Num { .. } | Kind::Date(_) => 51391,
        Kind::Bool => 49155,
        Kind::Ref(_) => 64387,
        Kind::Table => 1_048_575,
    };
    out.push_str(&format!(
        "<availableCompareKind>{compare}</availableCompareKind>"
    ));
    if !f.inputs {
        out.push_str("</item>");
        return;
    }
    out.push_str("<inputParameters>");
    for (p, field, mode) in &f.links {
        out.push_str("<choiceParameter><parameter>");
        escape(p, out);
        out.push_str("</parameter><field>");
        escape(field, out);
        out.push_str("</field><mode>");
        escape(mode, out);
        out.push_str("</mode></choiceParameter>");
    }
    out.push_str(&format!("<quickChoice>{}</quickChoice>", f.quick));
    if let Some(c) = &f.folders {
        out.push_str("<choiceFoldersAndItems>");
        escape(c, out);
        out.push_str("</choiceFoldersAndItems>");
    }
    out.push_str("</inputParameters></item>");
}

fn standard_synonym(o: &MdObject, name: &str) -> Option<String> {
    fn xml_ru(x: &md_model::XmlElem) -> Option<String> {
        x.children
            .iter()
            .filter(|i| i.name.ends_with("item"))
            .find(|i| {
                i.children
                    .iter()
                    .any(|c| c.name.ends_with("lang") && c.text.as_deref() == Some("ru"))
            })
            .and_then(|i| i.children.iter().find(|c| c.name.ends_with("content")))
            .and_then(|c| c.text.clone())
            .filter(|t| !t.is_empty())
    }
    match o.prop("StandardAttributes")? {
        MdValue::StandardAttributes(l) => {
            let a = l.iter().find(|a| a.name == name)?;
            a.props
                .iter()
                .find(|p| p.name == "Synonym" || p.name.ends_with(":Synonym"))
                .and_then(|p| match &p.value {
                    MdValue::LStr(l) => {
                        l.0.iter()
                            .find(|(lang, t)| lang == "ru" && !t.is_empty())
                            .map(|(_, t)| t.clone())
                    }
                    MdValue::Xml(x) => xml_ru(x),
                    _ => None,
                })
        }
        MdValue::Xml(x) => {
            let a = x.children.iter().find(|c| {
                c.name.ends_with("StandardAttribute")
                    && c.attrs.iter().any(|(k, v)| k == "name" && v == name)
            })?;
            xml_ru(a.children.iter().find(|c| c.name.ends_with("Synonym"))?)
        }
        _ => None,
    }
}

fn text_of<'a>(o: &'a MdObject, name: &str) -> Option<&'a str> {
    match o.prop(name)? {
        MdValue::Text(t) => Some(t.trim()),
        _ => None,
    }
}

fn bool_of(v: Option<&MdValue>) -> bool {
    match v {
        Some(MdValue::Bool(b)) => *b,
        Some(MdValue::Text(t)) => t.trim() == "true",
        _ => false,
    }
}

fn ref_object<'a>(cfg: &'a Configuration, r: &str) -> Option<&'a MdObject> {
    let (kind, name) = r.split_once('.')?;
    let kind = match kind {
        "CatalogRef" => MdKind::Catalog,
        "EnumRef" => MdKind::Enum,
        "DocumentRef" => MdKind::Document,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

pub(super) fn quick_choice(
    cfg: &Configuration,
    r: &str,
    own: Option<&str>,
) -> Result<bool, QueryError> {
    match own.unwrap_or("Auto") {
        "Use" => Ok(true),
        "DontUse" => Ok(false),
        "Auto" => Ok(ref_object(cfg, r).is_some_and(|o| bool_of(o.prop("QuickChoice")))),
        v => Err(unobserved(format!(
            "the quick choice {v} of an available field"
        ))),
    }
}

pub(super) fn kind_of(name: &str, t: &TypeDescription) -> Result<Kind, QueryError> {
    let [one] = t.types.as_slice() else {
        return Err(unobserved(format!(
            "an available field {name} of a composite type"
        )));
    };
    let ty = one.name.to_string();
    Ok(match ty.as_str() {
        "xs:string" => match t.string {
            Some(q) if !q.fixed => Kind::Str(q.length),
            _ => {
                return Err(unobserved(format!(
                    "an available field {name} of a fixed string"
                )));
            }
        },
        "xs:decimal" => {
            let n = t
                .number
                .ok_or_else(|| unobserved(format!("a number {name} without qualifiers")))?;
            Kind::Num {
                digits: n.digits,
                fraction: n.fraction,
                nonnegative: n.nonnegative,
            }
        }
        "xs:dateTime" => Kind::Date(match t.date {
            Some(md_model::DateFractions::Date) => "Date",
            Some(md_model::DateFractions::Time) => "Time",
            _ => "DateTime",
        }),
        "xs:boolean" => Kind::Bool,
        _ => match ty.strip_prefix("cfg:") {
            Some(r) if r.contains("Ref.") => Kind::Ref(r.to_string()),
            _ => {
                return Err(unobserved(format!(
                    "an available field {name} of the type {ty}"
                )));
            }
        },
    })
}

fn links(o: &MdObject, a: &md_model::Child) -> Result<Vec<(String, String, String)>, QueryError> {
    if let Some(MdValue::Xml(p)) = a.prop("ChoiceParameters")
        && !p.children.is_empty()
    {
        return Err(unobserved(format!(
            "the choice parameters of the available field {}",
            a.name
        )));
    }
    let Some(MdValue::Xml(l)) = a.prop("ChoiceParameterLinks") else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for link in &l.children {
        let get = |tag: &str| {
            link.children
                .iter()
                .find(|c| c.name.rsplit(':').next() == Some(tag))
                .and_then(|c| c.text.clone())
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let path = get("DataPath");
        let steps: Vec<&str> = path.split('.').collect();
        let field = match steps.as_slice() {
            [_, owner, "StandardAttribute", "Ref"] if *owner == o.name => "Ссылка".to_string(),
            [_, owner, "Attribute", f] if *owner == o.name => (*f).to_string(),
            _ => {
                return Err(unobserved(format!(
                    "the link {path} of the choice parameters of the available field {}",
                    a.name
                )));
            }
        };
        out.push((get("Name"), field, get("ValueChange")));
    }
    Ok(out)
}

fn fields_of(cfg: &Configuration, t: &MainTable) -> Result<Vec<Field>, QueryError> {
    let o = t.object;
    let own_ref = t
        .object
        .generated_types
        .iter()
        .find(|g| g.category == "Ref")
        .map(|_| match o.kind {
            MdKind::Catalog => format!("CatalogRef.{}", o.name),
            _ => format!("DocumentRef.{}", o.name),
        })
        .ok_or_else(|| unobserved("an available field Ref without a type"))?;
    let own_quick = bool_of(o.prop("QuickChoice"));
    let mut out = Vec::new();
    match o.kind {
        MdKind::Catalog | MdKind::Document => {}
        k => {
            return Err(unobserved(format!(
                "the available fields of a list of {k:?}"
            )));
        }
    }
    if o.kind == MdKind::Catalog
        && t.hierarchical
        && text_of(o, "HierarchyType") != Some("HierarchyFoldersAndItems")
    {
        return Err(unobserved(
            "the available fields of a hierarchical catalog without groups",
        ));
    }
    for (en, ru) in &t.standard {
        let (kind, default_title, folders) = match *en {
            "Ref" => (
                Kind::Ref(own_ref.clone()),
                "Ссылка",
                Some("FoldersAndItems"),
            ),
            "Parent" => (
                Kind::Ref(own_ref.clone()),
                "Родитель",
                Some("FoldersAndItems"),
            ),
            "Code" => {
                if text_of(o, "CodeType").is_some_and(|t| t != "String") {
                    return Err(unobserved("an available field Code of a number"));
                }
                (
                    Kind::Str(super::dlist::num_prop(o, "CodeLength")),
                    "Код",
                    None,
                )
            }
            "Description" => (
                Kind::Str(super::dlist::num_prop(o, "DescriptionLength")),
                "Наименование",
                None,
            ),
            "Number" => {
                if text_of(o, "NumberType").is_some_and(|t| t != "String") {
                    return Err(unobserved("an available field Number of a number"));
                }
                (
                    Kind::Str(super::dlist::num_prop(o, "NumberLength")),
                    "Номер",
                    None,
                )
            }
            "Date" => (Kind::Date("DateTime"), "Дата", None),
            "DeletionMark" => (Kind::Bool, "Пометка удаления", None),
            "Predefined" => (Kind::Bool, "Предопределенный", None),
            "IsFolder" => (Kind::Bool, "Это группа", None),
            "Posted" => (Kind::Bool, "Проведен", None),
            "PredefinedDataName" => (Kind::Str(256), "Имя предопределенных данных", None),
            "PointInTime" => continue,
            other => return Err(unobserved(format!("the available field {other} of a list"))),
        };
        let quick = matches!(kind, Kind::Ref(_)) && own_quick;
        out.push(Field {
            int: (*en).to_string(),
            rus: Some(ru),
            title: standard_synonym(o, en).unwrap_or_else(|| default_title.to_string()),
            predefined_name: *en == "PredefinedDataName",
            quick: quick && *en != "Ref" && *en != "Parent",
            folders: folders.map(str::to_string),
            kind,
            links: Vec::new(),
            inputs: true,
        });
    }
    for c in &o.children {
        let title = c
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| c.name.clone());
        match c.tag {
            ChildTag::Attribute => {
                let ty = c.type_desc().ok_or_else(|| {
                    unobserved(format!("an available field {} without a type", c.name))
                })?;
                let kind = kind_of(&c.name, ty)?;
                let own = match c.prop("QuickChoice") {
                    Some(MdValue::Text(t)) => Some(t.trim()),
                    _ => None,
                };
                let (quick, folders) = match &kind {
                    Kind::Ref(r) => {
                        let folders = match c.prop("ChoiceFoldersAndItems") {
                            Some(MdValue::Text(t)) => t.trim().to_string(),
                            _ => "Items".to_string(),
                        };
                        (quick_choice(cfg, r, own)?, Some(folders))
                    }
                    _ => (false, None),
                };
                out.push(Field {
                    int: c.name.clone(),
                    rus: None,
                    title,
                    kind,
                    predefined_name: false,
                    quick,
                    folders,
                    links: links(o, c)?,
                    inputs: true,
                });
            }
            ChildTag::TabularSection => out.push(Field {
                int: c.name.clone(),
                rus: None,
                title,
                kind: Kind::Table,
                predefined_name: false,
                quick: false,
                folders: None,
                links: Vec::new(),
                inputs: true,
            }),
            _ => {}
        }
    }
    Ok(out)
}
