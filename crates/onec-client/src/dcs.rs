use std::collections::HashMap;

use roxmltree::{Document, Node};

use crate::answer::{AnswerError, NS_LF, NS_VRS, NS_WS, boolean, unsigned};
use crate::dlist::{Comparison, Filter};
use crate::formdescr::NS_UO;
use crate::metadata::{MdKind, MdType};
use crate::report::{EMPTY_PCHS, FormAttribute};
use crate::value::{Date, Decimal, NS_CONFIG, NS_CORE, NS_XS, Uuid, fold_key};
use crate::xml::{self, escape_text};

pub const NS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
pub const NS_DCS_CORE: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
pub const NS_DETAILS: &str = "http://v8.1c.ru/8.1/data-composition-system/details";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_V8UI: &str = "http://v8.1c.ru/8.1/data/ui";
const NS_WEB_COLORS: &str = "http://v8.1c.ru/8.1/data/ui/colors/web";

const STRUCTURE: &str = "SettingStructure";
const APPEARANCE: &str = "ConditionalAppearance";
const APPEARANCE_PARAMETERS: &[(&str, &str)] =
    &[("ЦветТекста", "TextColor"), ("ЦветФона", "BackColor")];

pub const COMPOSE_RESULT: &str = "controller::composeResult";
pub const VARIANT_PARAM: &str = "КлючВарианта";
const COMPOSER_FIELD: &str = "SettingsComposer";
const REPORT_TYPE_FIELD: &str = "ReportObjectTypeID";

const PROP_VARIANT_KEY: u32 = 13;
const PROP_VARIANTS: u32 = 17;
const PROP_VARIANT_PRESENTATION: u32 = 18;

const PERIOD_VARIANTS: &[&str] = &[
    "Custom",
    "Today",
    "ThisWeek",
    "ThisTenDays",
    "ThisMonth",
    "ThisQuarter",
    "ThisHalfYear",
    "ThisYear",
    "FromBeginningOfThisWeek",
    "FromBeginningOfThisTenDays",
    "FromBeginningOfThisMonth",
    "FromBeginningOfThisQuarter",
    "FromBeginningOfThisHalfYear",
    "FromBeginningOfThisYear",
    "Yesterday",
    "LastWeek",
    "LastTenDays",
    "LastMonth",
    "LastQuarter",
    "LastHalfYear",
    "LastYear",
    "LastWeekTillSameWeekDay",
    "LastTenDaysTillSameDayNumber",
    "LastMonthTillSameDate",
    "LastQuarterTillSameDate",
    "LastHalfYearTillSameDate",
    "LastYearTillSameDate",
    "Tomorrow",
    "NextWeek",
    "NextTenDays",
    "NextMonth",
    "NextQuarter",
    "NextHalfYear",
    "NextYear",
    "NextWeekTillSameWeekDay",
    "NextTenDaysTillSameDayNumber",
    "NextMonthTillSameDate",
    "NextQuarterTillSameDate",
    "NextHalfYearTillSameDate",
    "NextYearTillSameDate",
    "TillEndOfThisWeek",
    "TillEndOfThisTenDays",
    "TillEndOfThisMonth",
    "TillEndOfThisQuarter",
    "TillEndOfThisHalfYear",
    "TillEndOfThisYear",
    "Month",
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DcsError {
    #[error(transparent)]
    Answer(#[from] AnswerError),
    #[error(
        "the form has no settings of a data composition schema (no report object whose {COMPOSER_FIELD} has \
         settings): it is not a report form on a schema; a server procedure of the form is called with --call"
    )]
    NoComposer,
    #[error(
        "the form gave no spreadsheet document: «Сформировать» of this form is code of the configuration (e.g. \
         a report form of the standard subsystems library), not the platform command; call a server procedure of \
         the form with --call (with --poll when it generates the report in the background)"
    )]
    NoDocument,
    #[error(
        "the details of the report have more than {limit} items; the report is too large to read whole"
    )]
    TooManyDetails { limit: usize },
    #[error("the report has no variant {name:?}; its variants: {known}")]
    NoVariant { name: String, known: String },
    #[error("the server opened the form on the variant {got:?}, not {asked:?}")]
    VariantNotOpened { asked: String, got: String },
    #[error("{name:?} is not a {what} of the user settings of the report; they are: {known}")]
    NoSetting {
        name: String,
        what: &'static str,
        known: String,
    },
    #[error("{name:?} names {count} user settings of the report; name one by its title or its id")]
    Ambiguous { name: String, count: usize },
    #[error("{name:?} is not an available field of the report (for the {what}); they are: {known}")]
    NoField {
        name: String,
        what: &'static str,
        known: String,
    },
    #[error(
        "{name:?} is a field of the report and the name or title of {count} filters on other fields; name the filter \
         by its id (`--format json`)"
    )]
    FilterTitle { name: String, count: usize },
    #[error("{name:?} is the title of {count} fields of the report; name the field by its path")]
    AmbiguousField { name: String, count: usize },
    #[error(
        "{name}: the field has no filter of its own, and the report has {count} filters as a whole the user may change \
         (of several groupings); which one is meant is not known"
    )]
    SeveralFilters { name: String, count: usize },
    #[error("the report has no {what} the user may change (no such user setting)")]
    NoCollection { what: &'static str },
    #[error(
        "the report has a {what} the user may change in several groupings ({known}); name the grouping before the \
         field: '[Группировка] Поле' ('[]' for the report as a whole)"
    )]
    SeveralCollections { what: &'static str, known: String },
    #[error("{name:?} is not a grouping of the report with user settings; they are: {known}")]
    NoGrouping { name: String, known: String },
    #[error(
        "the details of the cell offer no «Расшифровать» (the menu of the cell has no drill down)"
    )]
    NoDrillDown,
    #[error(
        "the result has no details data (its address is not in the answer); the report has no details"
    )]
    NoDetailsData,
    #[error("the report has no object type (ReportObjectTypeID) in the data of its form")]
    NoReportType,
    #[error("the report is still being generated after {seconds} s")]
    GenerationTimeout { seconds: u64 },
    #[error("the user setting {name:?} is changed twice")]
    Twice { name: String },
    #[error("{name}: {reason}")]
    Value { name: String, reason: String },
    #[error("{name}: the value of the type {ty} is not implemented")]
    NotImplemented { name: String, ty: String },
    #[error(
        "{name}: the setting has the types {types}; name the type before the value, e.g. 'decimal:5' or \
         'CatalogRef.<Имя>:<представление>'"
    )]
    Composite { name: String, types: String },
    #[error(
        "{name}: the type of the value is not known (neither the schema nor the setting names it)"
    )]
    NoType { name: String },
    #[error("{name}: no object of {ty} is found by {text:?}; give its uuid")]
    NotFound {
        name: String,
        ty: String,
        text: String,
    },
    #[error(
        "{name}: {count} objects of {ty} are found by {text:?} ({found}); give the uuid of one"
    )]
    Several {
        name: String,
        ty: String,
        text: String,
        count: usize,
        found: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub key: String,
    pub presentation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingKind {
    Parameter {
        name: String,
    },
    Filter {
        field: Option<String>,
        comparison: String,
    },
    Selection {
        items: Vec<FieldItem>,
    },
    Order {
        items: Vec<FieldItem>,
    },
    Filters,
    Group {
        fields: Vec<String>,
    },
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldItem {
    pub field: Option<String>,
    pub used: bool,
    pub direction: Option<String>,
    raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingValue {
    pub type_name: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSetting {
    pub id: String,
    pub kind: SettingKind,
    pub used: bool,
    pub value: Option<SettingValue>,
    pub title: Option<String>,
    pub grouping: Option<Grouping>,
    raw: String,
    raw_value: Option<String>,
    raw_items: Vec<String>,
}

impl UserSetting {
    pub fn name(&self) -> &str {
        match &self.kind {
            SettingKind::Parameter { name } => name,
            SettingKind::Filter {
                field: Some(field), ..
            } => field,
            _ => self.title.as_deref().unwrap_or(&self.id),
        }
    }

    pub fn label(&self) -> &str {
        match &self.kind {
            _ if self.title.is_some() => self.name(),
            SettingKind::Group { fields } if !fields.is_empty() => &fields[0],
            SettingKind::Selection { .. } => "Выбранные поля",
            SettingKind::Order { .. } => "Сортировка",
            SettingKind::Filters => "Отбор",
            SettingKind::Other(t) if t == STRUCTURE => "Структура",
            SettingKind::Other(t) if t == APPEARANCE => "Условное оформление",
            _ => self.name(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grouping {
    at: usize,
    pub fields: Vec<String>,
    pub id: Option<String>,
    pub title: Option<String>,
    pub path: String,
}

impl Grouping {
    pub fn label(&self) -> String {
        match &self.title {
            Some(t) => t.clone(),
            None if self.fields.is_empty() => "Детальные записи".into(),
            None => self.fields.join(", "),
        }
    }

    fn named(&self, k: &str) -> bool {
        let is = |t: &str| fold_key(t) == k;
        self.id.as_deref().is_some_and(is)
            || self.title.as_deref().is_some_and(is)
            || is(&self.fields.join(", "))
            || self.fields.iter().any(|f| is(f))
            || is(&self.label())
            || is(&self.path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    pub name: String,
    pub title: Option<String>,
    pub types: Vec<String>,
    pub visible: bool,
    pub folder: bool,
    pub compare: Option<u32>,
    pub alias: Option<String>,
}

impl Available {
    fn is_path(&self, k: &str) -> bool {
        fold_key(&self.name) == k || self.alias.as_deref().is_some_and(|a| fold_key(a) == k)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ComposerPlace {
    attribute: usize,
    field: usize,
    raw_fields: Vec<String>,
    counters: (u64, u64, u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DcsForm {
    pub variant: Option<Variant>,
    pub variants: Vec<Variant>,
    pub settings: Vec<UserSetting>,
    pub parameters: Vec<Available>,
    pub fields: Vec<Available>,
    pub report_type: Option<String>,
    place: ComposerPlace,
}

pub fn read_variants(query: &[u8]) -> Result<(Option<Variant>, Vec<Variant>), DcsError> {
    let text = utf8(query);
    let doc = parse("logForm/query", &text)?;
    Ok(variants_of(doc.root_element()))
}

pub fn read_form(
    query: &[u8],
    descr: &[u8],
    attributes: &[FormAttribute],
) -> Result<DcsForm, DcsError> {
    const ANSWER: &str = "logForm/query";
    let (attribute, field, fields, type_field) = composer_of(descr, attributes)?;
    let text = utf8(query);
    let doc = parse(ANSWER, &text)?;
    let root = doc.root_element();
    let (variant, variants) = variants_of(root);
    let Some(object) =
        uo_child(root, NS_WS, "props").and_then(|p| uo_values(p).get(attribute).copied())
    else {
        return Err(DcsError::NoComposer);
    };
    let values = uo_values(object);
    if values.is_empty() {
        return Err(DcsError::NoComposer);
    }
    if values.len() != fields {
        return Err(AnswerError::Bad {
            answer: ANSWER,
            field: "the value of the report object".into(),
            value: format!("{} values for {fields} fields", values.len()),
        }
        .into());
    }
    let raw_fields = values.iter().map(|v| raw(&text, *v)).collect();
    let report_type = type_field
        .and_then(|i| values.get(i))
        .and_then(|v| v.text())
        .map(str::to_string)
        .filter(|t| !t.is_empty());
    let composer = values[field];
    if !composer
        .children()
        .filter(|n| is(*n, NS_SETTINGS, "settings"))
        .any(|n| n.children().any(|c| c.is_element()))
    {
        return Err(DcsError::NoComposer);
    }
    let (parameters, fields) = available(root);
    let settings = settings_of(&text, composer, &parameters, &fields)?;
    Ok(DcsForm {
        variant,
        variants,
        settings,
        parameters,
        fields,
        report_type,
        place: ComposerPlace {
            attribute,
            field,
            raw_fields,
            counters: opening_counters(root),
        },
    })
}

impl DcsForm {
    pub fn groupings(&self) -> Vec<&Grouping> {
        let mut out: Vec<&Grouping> = Vec::new();
        for g in self.settings.iter().filter_map(|s| s.grouping.as_ref()) {
            if !out.iter().any(|o| o.at == g.at) {
                out.push(g);
            }
        }
        out
    }

    pub fn find_variant(&self, name: &str) -> Result<&Variant, DcsError> {
        find_variant(&self.variants, name)
    }

    pub fn compose_pchs(&self, edits: &[Edit]) -> Result<String, DcsError> {
        if edits.is_empty() {
            return Ok(EMPTY_PCHS.to_string());
        }
        let mut items = String::new();
        for (i, s) in self.settings.iter().enumerate() {
            let mine: Vec<&Edit> = edits.iter().filter(|e| e.setting == i).collect();
            if mine.is_empty() {
                items.push_str(&s.raw);
            } else {
                items.push_str(&item_xml(s, &mine)?);
            }
        }
        let mut object = String::new();
        for (i, r) in self.place.raw_fields.iter().enumerate() {
            if i == self.place.field {
                object.push_str(&format!(
                    "<uo:v><SettingsComposer xmlns=\"{NS_SETTINGS}\" xmlns:dcscor=\"{NS_DCS_CORE}\" \
xmlns:v8ui=\"{NS_V8UI}\" xmlns:web=\"{NS_WEB_COLORS}\"><userSettings>{items}</userSettings></SettingsComposer></uo:v>"
                ));
            } else {
                object.push_str(r);
            }
        }
        let (desc, sin, seq) = self.place.counters;
        Ok(format!(
            "<pchs sinDesc=\"{desc}\" sin=\"{sin}\" seq=\"{seq}\"><uo:structure fields=\"{}\"><uo:v>{object}</uo:v>\
</uo:structure></pchs>",
            self.place.attribute
        ))
    }
}

pub fn user_setting_types(query: &[u8]) -> Option<Vec<Vec<String>>> {
    let text = utf8(query);
    let doc = xml_tree::parse(&text).ok()?;
    let root = doc.root_element();
    let composer = uo_child(root, NS_WS, "props")?
        .descendants()
        .find(|n| n.children().any(|c| is(c, NS_SETTINGS, "userSettings")))?;
    let (parameters, fields) = available(root);
    let settings = settings_of(&text, composer, &parameters, &fields).ok()?;
    let types_of = |list: &[Available], name: &str| {
        let k = fold_key(name);
        list.iter()
            .find(|a| a.is_path(&k))
            .map(|a| a.types.clone())
            .unwrap_or_default()
    };
    Some(
        settings
            .iter()
            .map(|s| match &s.kind {
                SettingKind::Parameter { name } => types_of(&parameters, name),
                SettingKind::Filter { field: Some(f), .. } => types_of(&fields, f),
                _ => Vec::new(),
            })
            .collect(),
    )
}

pub fn find_variant<'v>(variants: &'v [Variant], name: &str) -> Result<&'v Variant, DcsError> {
    let k = fold_key(name.trim());
    variants
        .iter()
        .find(|v| fold_key(&v.key) == k)
        .or_else(|| variants.iter().find(|v| fold_key(&v.presentation) == k))
        .ok_or_else(|| DcsError::NoVariant {
            name: name.to_string(),
            known: variant_list(variants),
        })
}

pub fn variant_key(variants: &[Variant], name: &str) -> Result<String, DcsError> {
    match find_variant(variants, name) {
        Ok(v) => Ok(v.key.clone()),
        Err(e) => match Uuid::parse(name.trim()) {
            Ok(_) => Ok(name.trim().to_string()),
            Err(_) => Err(e),
        },
    }
}

fn variant_list(v: &[Variant]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.iter()
        .map(|v| {
            if v.key == v.presentation {
                v.key.clone()
            } else {
                format!("{} ({})", v.key, v.presentation)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn compose_params(rows: u32) -> [crate::value::Value; 5] {
    use crate::value::Value;
    let n = |v: i64| Value::Number(Decimal::from_i64(v));
    [n(i64::from(rows)), n(2), n(0), n(0), Value::Bool(false)]
}

pub const CHECK_BACKGROUND: &str = "controller::checkBackgroundExecution";

pub fn generating(answer: &[u8]) -> bool {
    let text = utf8(answer);
    let Ok(doc) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
        return false;
    };
    doc.root_element()
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "dd")
        .flat_map(|dd| {
            dd.children()
                .filter(|n| n.is_element() && n.tag_name().name() == "m")
        })
        .flat_map(|m| {
            m.children()
                .filter(|n| n.is_element() && n.tag_name().name() == "jobs")
        })
        .any(|j| {
            j.text()
                .is_some_and(|t| t.split_whitespace().any(|w| w == "reportGeneration"))
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DcsComparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Contains,
    InList,
    InListByHierarchy,
    InHierarchy,
    NotContains,
    NotInList,
    NotInListByHierarchy,
    NotInHierarchy,
    Filled,
    NotFilled,
    BeginsWith,
    NotBeginsWith,
    Like,
    NotLike,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    Nothing,
    One,
    List,
}

struct ComparisonInfo {
    c: DcsComparison,
    xml: &'static str,
    russian: &'static str,
    bit: u32,
    operand: Operand,
    strings: bool,
}

const COMPARISONS: [ComparisonInfo; 20] = {
    use DcsComparison as C;
    use Operand::{List, Nothing, One};
    const fn c(
        c: DcsComparison,
        xml: &'static str,
        russian: &'static str,
        bit: u32,
        operand: Operand,
        strings: bool,
    ) -> ComparisonInfo {
        ComparisonInfo {
            c,
            xml,
            russian,
            bit,
            operand,
            strings,
        }
    }
    [
        c(C::Equal, "Equal", "Равно", 1, One, false),
        c(C::NotEqual, "NotEqual", "НеРавно", 2, One, false),
        c(C::Less, "Less", "Меньше", 4, One, false),
        c(
            C::LessOrEqual,
            "LessOrEqual",
            "МеньшеИлиРавно",
            8,
            One,
            false,
        ),
        c(C::Greater, "Greater", "Больше", 16, One, false),
        c(
            C::GreaterOrEqual,
            "GreaterOrEqual",
            "БольшеИлиРавно",
            32,
            One,
            false,
        ),
        c(C::Contains, "Contains", "Содержит", 64, One, true),
        c(C::InList, "InList", "ВСписке", 128, List, false),
        c(
            C::InListByHierarchy,
            "InListByHierarchy",
            "ВСпискеПоИерархии",
            256,
            List,
            false,
        ),
        c(C::InHierarchy, "InHierarchy", "ВИерархии", 512, One, false),
        c(C::NotContains, "NotContains", "НеСодержит", 1024, One, true),
        c(C::NotInList, "NotInList", "НеВСписке", 2048, List, false),
        c(
            C::NotInListByHierarchy,
            "NotInListByHierarchy",
            "НеВСпискеПоИерархии",
            4096,
            List,
            false,
        ),
        c(
            C::NotInHierarchy,
            "NotInHierarchy",
            "НеВИерархии",
            8192,
            One,
            false,
        ),
        c(C::Filled, "Filled", "Заполнено", 16384, Nothing, false),
        c(
            C::NotFilled,
            "NotFilled",
            "НеЗаполнено",
            32768,
            Nothing,
            false,
        ),
        c(C::BeginsWith, "BeginsWith", "НачинаетсяС", 65536, One, true),
        c(
            C::NotBeginsWith,
            "NotBeginsWith",
            "НеНачинаетсяС",
            131072,
            One,
            true,
        ),
        c(C::Like, "Like", "Подобно", 262144, One, true),
        c(C::NotLike, "NotLike", "НеПодобно", 524288, One, true),
    ]
};

impl DcsComparison {
    fn info(self) -> &'static ComparisonInfo {
        &COMPARISONS[self as usize]
    }

    pub fn xml(self) -> &'static str {
        self.info().xml
    }

    pub fn operand(self) -> Operand {
        self.info().operand
    }

    pub fn by_name(word: &str) -> Option<DcsComparison> {
        let k = fold_key(word);
        COMPARISONS
            .iter()
            .find(|i| fold_key(i.xml) == k || fold_key(i.russian) == k)
            .map(|i| i.c)
    }

    fn of(c: Comparison) -> DcsComparison {
        match c {
            Comparison::Equal => DcsComparison::Equal,
            Comparison::NotEqual => DcsComparison::NotEqual,
            Comparison::Less => DcsComparison::Less,
            Comparison::LessOrEqual => DcsComparison::LessOrEqual,
            Comparison::Greater => DcsComparison::Greater,
            Comparison::GreaterOrEqual => DcsComparison::GreaterOrEqual,
            Comparison::Contains => DcsComparison::Contains,
            Comparison::NotContains => DcsComparison::NotContains,
        }
    }
}

fn allowed_comparisons(mask: u32) -> String {
    let names: Vec<&str> = COMPARISONS
        .iter()
        .filter(|i| mask & i.bit != 0)
        .map(|i| i.xml)
        .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DcsFilter {
    pub field: String,
    pub comparison: DcsComparison,
    pub values: Vec<String>,
    pub grouping: Option<String>,
}

impl DcsFilter {
    pub fn parse(s: &str) -> Result<DcsFilter, String> {
        let bad = |why: &str| format!("{why}: {s:?}");
        let (grouping, rest) = split_grouping(s).map_err(|e| bad(&e))?;
        let symbolic = Filter::parse(rest).ok();
        let sym_at = symbolic.as_ref().map_or(rest.len(), |f| {
            rest.find(f.field.as_str()).unwrap_or(0) + f.field.len()
        });
        for (at, word) in words(rest) {
            if at >= sym_at {
                break;
            }
            let Some(comparison) = DcsComparison::by_name(word) else {
                continue;
            };
            let field = rest[..at].trim();
            if field.is_empty() {
                continue;
            }
            let operand = rest[at + word.len()..].trim_start();
            let values = match comparison.operand() {
                Operand::Nothing if operand.is_empty() => Vec::new(),
                Operand::Nothing if symbolic.is_some() => continue,
                Operand::Nothing => {
                    return Err(bad(&format!("{} takes no value", comparison.xml())));
                }
                Operand::One if operand.is_empty() => {
                    return Err(bad(&format!("{} needs a value", comparison.xml())));
                }
                Operand::One => vec![operand.to_string()],
                Operand::List => {
                    let v = split_list(operand);
                    if v.is_empty() {
                        return Err(bad(&format!("{} needs values", comparison.xml())));
                    }
                    v
                }
            };
            return Ok(DcsFilter {
                field: field.to_string(),
                comparison,
                values,
                grouping,
            });
        }
        let f = symbolic.ok_or_else(|| {
            bad("not ПОЛЕ ОП ЗНАЧЕНИЕ (ОП: = <> < <= > >= ~ !~ or the name of a comparison, e.g. InList)")
        })?;
        Ok(DcsFilter {
            field: f.field,
            comparison: DcsComparison::of(f.op),
            values: vec![f.value],
            grouping,
        })
    }
}

fn comma_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

fn words(s: &str) -> impl Iterator<Item = (usize, &str)> {
    s.split_whitespace()
        .map(move |w| (w.as_ptr() as usize - s.as_ptr() as usize, w))
}

fn split_list(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(n @ (';' | '\\')) => cur.push(n),
                Some(n) => {
                    cur.push('\\');
                    cur.push(n);
                }
                None => cur.push('\\'),
            },
            ';' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .collect()
}

fn split_grouping(s: &str) -> Result<(Option<String>, &str), String> {
    let t = s.trim_start();
    let Some(inner) = t.strip_prefix('[') else {
        return Ok((None, s));
    };
    let end = inner
        .find(']')
        .ok_or_else(|| "a grouping in brackets has no ']'".to_string())?;
    Ok((
        Some(inner[..end].trim().to_string()),
        inner[end + 1..].trim_start(),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Set {
        name: String,
        value: String,
    },
    Filter(DcsFilter),
    Off {
        name: String,
    },
    On {
        name: String,
    },
    Field {
        field: String,
        used: bool,
        grouping: Option<String>,
    },
    Order {
        field: String,
        desc: bool,
        grouping: Option<String>,
    },
    AddGroup {
        fields: Vec<String>,
    },
    Appearance {
        fields: Vec<String>,
        parameter: String,
        value: String,
    },
}

impl Change {
    pub fn parse_set(s: &str) -> Option<Change> {
        let (name, value) = s.split_once('=')?;
        let name = name.trim();
        (!name.is_empty()).then(|| Change::Set {
            name: name.to_string(),
            value: value.to_string(),
        })
    }

    pub fn parse_field(s: &str) -> Option<Change> {
        if s.trim().starts_with("--") {
            return None;
        }
        let (grouping, s) = split_grouping(s).ok()?;
        let s = s.trim();
        let (used, field) = match s.strip_prefix('-') {
            Some(rest) => (false, rest),
            None => (true, s.strip_prefix('+').unwrap_or(s)),
        };
        let field = field.trim();
        (!field.is_empty()).then(|| Change::Field {
            field: field.to_string(),
            used,
            grouping,
        })
    }

    pub fn parse_order(s: &str) -> Option<Change> {
        let (grouping, s) = split_grouping(s).ok()?;
        let s = s.trim();
        let (field, desc) = match s.rsplit_once(char::is_whitespace) {
            Some((f, d)) => match fold_key(d).as_str() {
                "asc" | "возр" => (f.trim(), false),
                "desc" | "убыв" => (f.trim(), true),
                _ => (s, false),
            },
            None => (s, false),
        };
        (!field.is_empty()).then(|| Change::Order {
            field: field.to_string(),
            desc,
            grouping,
        })
    }

    pub fn parse_group(s: &str) -> Option<Change> {
        let fields = comma_list(s);
        (!fields.is_empty()).then_some(Change::AddGroup { fields })
    }

    pub fn parse_appearance(s: &str) -> Option<Change> {
        let (fields, setting) = s.split_once(':')?;
        let (parameter, value) = setting.split_once('=')?;
        let fields = comma_list(fields);
        let (parameter, value) = (parameter.trim(), value.trim());
        (!fields.is_empty() && !parameter.is_empty() && !value.is_empty()).then(|| {
            Change::Appearance {
                fields,
                parameter: parameter.to_string(),
                value: value.to_string(),
            }
        })
    }

    fn grouping(&self) -> Option<&str> {
        match self {
            Change::Filter(f) => f.grouping.as_deref(),
            _ => None,
        }
    }

    fn name(&self) -> &str {
        match self {
            Change::Set { name, .. } | Change::Off { name } | Change::On { name } => name,
            Change::Filter(f) => &f.field,
            Change::Field { field, .. } | Change::Order { field, .. } => field,
            Change::AddGroup { fields } | Change::Appearance { fields, .. } => {
                fields.first().map_or("", String::as_str)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Xml {
        type_name: String,
        inner: String,
    },
    Search {
        type_name: String,
        clsid: Uuid,
        text: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Right {
    #[default]
    Keep,
    Nothing,
    One(Typed),
    List(Vec<Typed>),
}

impl Right {
    fn values_mut(&mut self) -> &mut [Typed] {
        match self {
            Right::One(t) => std::slice::from_mut(t),
            Right::List(v) => v,
            Right::Keep | Right::Nothing => &mut [],
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edit {
    pub setting: usize,
    pub used: bool,
    pub comparison: Option<&'static str>,
    pub value: Right,
    pub added: Option<String>,
    pub items: Option<Vec<FieldItem>>,
    pub extra: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct RefTypes {
    by_name: HashMap<String, (Uuid, Option<Vec<String>>)>,
}

impl RefTypes {
    pub fn new(types: &[MdType]) -> RefTypes {
        let mut by_name = HashMap::new();
        for t in types {
            let (Ok(clsid), Some((en, _))) = (Uuid::parse(&t.type_id), t.kind.value_type()) else {
                continue;
            };
            let values =
                (t.kind == MdKind::Enum).then(|| t.values.iter().map(|v| v.name.clone()).collect());
            by_name.insert(format!("{en}.{}", t.name), (clsid, values));
        }
        RefTypes { by_name }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Any,
    Top,
    At(usize),
}

impl Scope {
    fn fits(self, s: &UserSetting) -> bool {
        match self {
            Scope::Any => true,
            Scope::Top => s.grouping.is_none(),
            Scope::At(at) => s.grouping.as_ref().is_some_and(|g| g.at == at),
        }
    }
}

fn scope(form: &DcsForm, name: Option<&str>) -> Result<Scope, DcsError> {
    let Some(name) = name else {
        return Ok(Scope::Any);
    };
    if name.trim().is_empty() {
        return Ok(Scope::Top);
    }
    let all = form.groupings();
    let k = fold_key(name.trim());
    let found: Vec<&Grouping> = all.iter().copied().filter(|g| g.named(&k)).collect();
    let exact: Vec<&Grouping> = found
        .iter()
        .copied()
        .filter(|g| fold_key(&g.path) == k || g.id.as_deref().is_some_and(|i| fold_key(i) == k))
        .collect();
    match (exact.as_slice(), found.as_slice()) {
        ([g], _) | ([], [g]) => Ok(Scope::At(g.at)),
        ([], []) => Err(DcsError::NoGrouping {
            name: name.to_string(),
            known: if all.is_empty() {
                "none".into()
            } else {
                all.iter()
                    .map(|g| g.path.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
        }),
        (exact, found) => Err(DcsError::Ambiguous {
            name: name.to_string(),
            count: if exact.is_empty() {
                found.len()
            } else {
                exact.len()
            },
        }),
    }
}

fn prefer_top(form: &DcsForm, found: Vec<usize>) -> Vec<usize> {
    let top: Vec<usize> = found
        .iter()
        .copied()
        .filter(|i| form.settings[*i].grouping.is_none())
        .collect();
    if top.len() == 1 { top } else { found }
}

pub fn resolve(
    form: &DcsForm,
    changes: &[Change],
    types: &RefTypes,
) -> Result<Vec<Edit>, DcsError> {
    let mut edits: Vec<Edit> = Vec::new();
    let mut selections: Vec<(usize, Vec<FieldItem>)> = Vec::new();
    let mut orders: Vec<(usize, Vec<FieldItem>)> = Vec::new();
    for c in changes {
        match c {
            Change::Field {
                field,
                used,
                grouping,
            } => {
                let (i, items) = collection(form, "selection", grouping.as_deref())?;
                let at = match selections.iter().position(|(s, _)| *s == i) {
                    Some(at) => at,
                    None => {
                        selections.push((i, items));
                        selections.len() - 1
                    }
                };
                set_field(form, &mut selections[at].1, field, *used)?;
                continue;
            }
            Change::Order {
                field,
                desc,
                grouping,
            } => {
                let (i, _) = collection(form, "order", grouping.as_deref())?;
                let at = match orders.iter().position(|(s, _)| *s == i) {
                    Some(at) => at,
                    None => {
                        orders.push((i, Vec::new()));
                        orders.len() - 1
                    }
                };
                let items = &mut orders[at].1;
                let name = available_field(form, field, "order")?;
                if items.iter().any(|i| {
                    i.field
                        .as_deref()
                        .is_some_and(|f| fold_key(f) == fold_key(&name))
                }) {
                    return Err(DcsError::Twice { name });
                }
                items.push(FieldItem {
                    field: Some(name),
                    used: true,
                    direction: Some(if *desc { "Desc" } else { "Asc" }.into()),
                    raw: String::new(),
                });
                continue;
            }
            Change::AddGroup { fields } => {
                let setting = other_setting(form, STRUCTURE, "structure")?;
                let mut items = String::new();
                for f in fields {
                    let f = available_field(form, f, "grouping")?;
                    items.push_str(&format!(
                        "<item xsi:type=\"GroupItemField\"><field>{}</field><groupType>Items</groupType>\
<periodAdditionType>None</periodAdditionType><periodAdditionBegin xsi:type=\"xs:dateTime\">0001-01-01T00:00:00\
</periodAdditionBegin><periodAdditionEnd xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</periodAdditionEnd></item>",
                        escape_text(&f)
                    ));
                }
                edits.push(Edit {
                    setting,
                    extra: Some(format!(
                        "<item xsi:type=\"StructureItemGroup\"><groupItems>{items}</groupItems><order><item \
xsi:type=\"OrderItemAuto\"/></order><selection><item xsi:type=\"SelectedItemAuto\"/></selection></item>"
                    )),
                    ..Edit::default()
                });
                continue;
            }
            Change::Appearance {
                fields,
                parameter,
                value,
            } => {
                let setting = other_setting(form, APPEARANCE, "conditional appearance")?;
                let k = fold_key(parameter);
                let Some((name, _)) = APPEARANCE_PARAMETERS
                    .iter()
                    .find(|(ru, en)| fold_key(ru) == k || fold_key(en) == k)
                else {
                    return Err(DcsError::Value {
                        name: parameter.clone(),
                        reason: format!(
                            "not a parameter of appearance set here; they are: {}",
                            APPEARANCE_PARAMETERS
                                .iter()
                                .map(|(ru, en)| format!("{ru} ({en})"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    });
                };
                if !value.chars().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(DcsError::Value {
                        name: parameter.clone(),
                        reason: format!(
                            "{value:?} is not the name of a web color (e.g. Red, LightGreen)"
                        ),
                    });
                }
                let mut selection = String::new();
                for f in fields {
                    let f = available_field(form, f, "appearance")?;
                    selection.push_str(&format!("<item><field>{}</field></item>", escape_text(&f)));
                }
                edits.push(Edit {
                    setting,
                    extra: Some(format!(
                        "<item><selection>{selection}</selection><filter/><appearance><dcscor:item \
xsi:type=\"SettingsParameterValue\"><dcscor:parameter>{name}</dcscor:parameter><dcscor:value \
xsi:type=\"v8ui:Color\">web:{value}</dcscor:value></dcscor:item></appearance></item>"
                    )),
                    ..Edit::default()
                });
                continue;
            }
            _ => {}
        }
        let scope = scope(form, c.grouping())?;
        let edit = match (c, find_setting(form, c, scope)) {
            (Change::Filter(f), Err(e @ DcsError::NoSetting { .. })) => {
                let wholes: Vec<usize> = form
                    .settings
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.kind == SettingKind::Filters && scope.fits(s))
                    .map(|(i, _)| i)
                    .collect();
                let index = match prefer_top(form, wholes).as_slice() {
                    [] => return Err(e),
                    [i] => *i,
                    many => {
                        return Err(DcsError::SeveralFilters {
                            name: f.field.clone(),
                            count: many.len(),
                        });
                    }
                };
                let field = available_field(form, &f.field, "filter")?;
                if edits.iter().any(|e| {
                    e.setting == index
                        && e.added
                            .as_deref()
                            .is_some_and(|a| fold_key(a) == fold_key(&field))
                }) {
                    return Err(DcsError::Twice { name: field });
                }
                let ty = form
                    .fields
                    .iter()
                    .find(|a| a.name == field)
                    .map(|a| a.types.clone())
                    .unwrap_or_default();
                Edit {
                    setting: index,
                    used: true,
                    comparison: Some(f.comparison.xml()),
                    value: filter_value(form, &field, &ty, f, types)?,
                    added: Some(field),
                    items: None,
                    extra: None,
                }
            }
            (_, Err(e)) => return Err(e),
            (c, Ok(index)) => {
                if edits
                    .iter()
                    .any(|e| e.setting == index && e.added.is_none())
                {
                    return Err(DcsError::Twice {
                        name: c.name().to_string(),
                    });
                }
                let s = &form.settings[index];
                match c {
                    Change::Off { .. } | Change::On { .. } => Edit {
                        setting: index,
                        used: matches!(c, Change::On { .. }),
                        ..Edit::default()
                    },
                    Change::Set { value, .. } => Edit {
                        setting: index,
                        used: true,
                        value: Right::One(typed(form, s, value, types)?),
                        ..Edit::default()
                    },
                    Change::Filter(f) => {
                        let field = s.name().to_string();
                        Edit {
                            setting: index,
                            used: true,
                            comparison: Some(f.comparison.xml()),
                            value: filter_value(form, &field, &setting_types(form, s), f, types)?,
                            ..Edit::default()
                        }
                    }
                    Change::Field { .. }
                    | Change::Order { .. }
                    | Change::AddGroup { .. }
                    | Change::Appearance { .. } => unreachable!("handled above"),
                }
            }
        };
        edits.push(edit);
    }
    for (index, items) in selections.into_iter().chain(orders) {
        edits.push(Edit {
            setting: index,
            items: Some(items),
            ..Edit::default()
        });
    }
    Ok(edits)
}

fn other_setting(form: &DcsForm, ty: &str, what: &'static str) -> Result<usize, DcsError> {
    let found: Vec<usize> = form
        .settings
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(&s.kind, SettingKind::Other(t) if t == ty))
        .map(|(i, _)| i)
        .collect();
    match prefer_top(form, found).as_slice() {
        [i] => Ok(*i),
        [] => Err(DcsError::NoCollection { what }),
        many => Err(DcsError::Ambiguous {
            name: what.to_string(),
            count: many.len(),
        }),
    }
}

fn filter_value(
    form: &DcsForm,
    field: &str,
    ty: &[String],
    f: &DcsFilter,
    types: &RefTypes,
) -> Result<Right, DcsError> {
    let info = f.comparison.info();
    let refuse = |reason: String| DcsError::Value {
        name: field.to_string(),
        reason,
    };
    if let Some(mask) = form
        .fields
        .iter()
        .filter(|a| a.name == field)
        .find_map(|a| a.compare)
        && mask & info.bit == 0
    {
        return Err(refuse(format!(
            "the field does not allow the comparison {}; it allows: {}",
            info.xml,
            allowed_comparisons(mask)
        )));
    }
    if info.strings {
        if ty != ["xs:string"] {
            return Err(refuse(format!(
                "{} compares strings; the field is not a string",
                info.xml
            )));
        }
        return Ok(Right::One(Typed::Xml {
            type_name: "xs:string".into(),
            inner: escape_text(f.values.first().map_or("", String::as_str)),
        }));
    }
    match info.operand {
        Operand::Nothing => {
            if !f.values.is_empty() {
                return Err(refuse(format!("{} takes no value", info.xml)));
            }
            Ok(Right::Nothing)
        }
        Operand::One => match f.values.as_slice() {
            [v] => Ok(Right::One(typed_as(field, ty, v, types)?)),
            _ => Err(refuse(format!("{} takes one value", info.xml))),
        },
        Operand::List => {
            if f.values.is_empty() {
                return Err(refuse(format!("{} needs values", info.xml)));
            }
            f.values
                .iter()
                .map(|v| typed_as(field, ty, v, types))
                .collect::<Result<Vec<_>, _>>()
                .map(Right::List)
        }
    }
}

fn collection(
    form: &DcsForm,
    what: &'static str,
    grouping: Option<&str>,
) -> Result<(usize, Vec<FieldItem>), DcsError> {
    let scope = scope(form, grouping)?;
    let found: Vec<usize> =
        form.settings
            .iter()
            .enumerate()
            .filter(|(_, s)| scope.fits(s))
            .filter_map(|(i, s)| match (&s.kind, what) {
                (SettingKind::Selection { .. }, "selection")
                | (SettingKind::Order { .. }, "order") => Some(i),
                _ => None,
            })
            .collect();
    let items = |i: usize| match &form.settings[i].kind {
        SettingKind::Selection { items } | SettingKind::Order { items } => items.clone(),
        _ => Vec::new(),
    };
    match prefer_top(form, found).as_slice() {
        [i] => Ok((*i, items(*i))),
        [] => Err(DcsError::NoCollection { what }),
        many => Err(DcsError::SeveralCollections {
            what,
            known: many
                .iter()
                .map(|i| {
                    form.settings[*i]
                        .grouping
                        .as_ref()
                        .map_or_else(|| "[]".to_string(), |g| format!("[{}]", g.path))
                })
                .collect::<Vec<_>>()
                .join(", "),
        }),
    }
}

pub(crate) fn available_field(
    form: &DcsForm,
    name: &str,
    what: &'static str,
) -> Result<String, DcsError> {
    let k = fold_key(name.trim());
    let fields = || form.fields.iter().filter(|f| !f.folder);
    let mut by_title: Vec<&str> = Vec::new();
    for f in fields().filter(|f| f.title.as_deref().is_some_and(|t| fold_key(t) == k)) {
        if !by_title.contains(&f.name.as_str()) {
            by_title.push(&f.name);
        }
    }
    if by_title.len() > 1 && !fields().any(|f| f.is_path(&k)) {
        return Err(DcsError::AmbiguousField {
            name: name.to_string(),
            count: by_title.len(),
        });
    }
    fields()
        .find(|f| f.is_path(&k))
        .map(|f| f.name.clone())
        .or_else(|| by_title.first().map(|n| n.to_string()))
        .ok_or_else(|| DcsError::NoField {
            name: name.to_string(),
            what,
            known: {
                let mut names: Vec<&str> = Vec::new();
                for f in form.fields.iter().filter(|f| !f.folder) {
                    if !names.contains(&f.name.as_str()) {
                        names.push(&f.name);
                    }
                }
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            },
        })
}

fn set_field(
    form: &DcsForm,
    items: &mut Vec<FieldItem>,
    name: &str,
    used: bool,
) -> Result<(), DcsError> {
    let k = fold_key(name.trim());
    let title_of = |f: &str| {
        form.fields
            .iter()
            .find(|a| a.name == f)
            .and_then(|a| a.title.as_deref())
            .is_some_and(|t| fold_key(t) == k)
    };
    let path = form
        .fields
        .iter()
        .find(|a| !a.folder && a.is_path(&k))
        .map(|a| fold_key(&a.name));
    let mut at = items.iter().position(|i| {
        i.field
            .as_deref()
            .is_some_and(|f| fold_key(f) == k || path.as_deref() == Some(fold_key(f).as_str()))
    });
    let a_path = form.fields.iter().any(|a| !a.folder && a.is_path(&k));
    if at.is_none() && !a_path {
        let by_title: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.field.as_deref().is_some_and(title_of))
            .map(|(n, _)| n)
            .collect();
        match by_title.as_slice() {
            [] => {}
            [n] => at = Some(*n),
            many => {
                return Err(DcsError::AmbiguousField {
                    name: name.to_string(),
                    count: many.len(),
                });
            }
        }
    }
    if let Some(item) = at.map(|n| &mut items[n]) {
        if item.used != used {
            item.used = used;
            item.raw.clear();
        }
        return Ok(());
    }
    if !used {
        return Err(DcsError::NoSetting {
            name: name.to_string(),
            what: "field of the selection",
            known: {
                let names: Vec<&str> = items.iter().filter_map(|i| i.field.as_deref()).collect();
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            },
        });
    }
    let field = available_field(form, name, "selection")?;
    items.push(FieldItem {
        field: Some(field),
        used: true,
        direction: None,
        raw: String::new(),
    });
    Ok(())
}

fn find_setting(form: &DcsForm, c: &Change, scope: Scope) -> Result<usize, DcsError> {
    let name = c.name();
    let k = fold_key(name.trim());
    let (what, kind_fits): (&'static str, fn(&SettingKind) -> bool) = match c {
        Change::Set { .. } => ("parameter", |k| matches!(k, SettingKind::Parameter { .. })),
        Change::Filter(_) => ("filter", |k| matches!(k, SettingKind::Filter { .. })),
        _ => ("parameter, filter or grouping", |k| {
            matches!(
                k,
                SettingKind::Parameter { .. }
                    | SettingKind::Filter { .. }
                    | SettingKind::Group { .. }
            )
        }),
    };
    let fits = |s: &UserSetting| kind_fits(&s.kind) && scope.fits(s);
    let by = |key: &dyn Fn(&UserSetting) -> Option<String>| -> Vec<usize> {
        form.settings
            .iter()
            .enumerate()
            .filter(|(_, s)| fits(s) && key(s).is_some_and(|n| fold_key(&n) == k))
            .map(|(i, _)| i)
            .collect()
    };
    match by(&|s| Some(s.id.clone())).as_slice() {
        [] => {}
        [i] => return Ok(*i),
        many => {
            return Err(DcsError::Ambiguous {
                name: name.to_string(),
                count: many.len(),
            });
        }
    }
    let schema_field = match c {
        Change::Filter(_) => match available_field(form, name, "filter") {
            Ok(path) => Some(path),
            Err(e @ DcsError::AmbiguousField { .. }) => return Err(e),
            Err(_) => None,
        },
        _ => None,
    };
    let found: Vec<usize> = if let Some(path) = &schema_field {
        let p = fold_key(path);
        let on_field = by(&|s| match &s.kind {
            SettingKind::Filter { field, .. } => field
                .clone()
                .filter(|f| fold_key(f) == p)
                .map(|_| name.to_string()),
            _ => None,
        });
        let titled_other: Vec<usize> = by(&|s| s.title.clone())
            .into_iter()
            .chain(by(&|s| Some(s.name().to_string())))
            .filter(|i| !on_field.contains(i))
            .collect();
        if !titled_other.is_empty() {
            let mut others: Vec<usize> = Vec::new();
            for i in titled_other {
                if !others.contains(&i) {
                    others.push(i);
                }
            }
            return Err(DcsError::FilterTitle {
                name: name.to_string(),
                count: others.len(),
            });
        }
        on_field
    } else {
        let mut all: Vec<usize> = Vec::new();
        for i in by(&|s| Some(s.name().to_string()))
            .into_iter()
            .chain(by(&|s| s.title.clone()))
            .chain(by(&|s| Some(s.label().to_string())))
            .chain(by(&|s| match &s.kind {
                SettingKind::Group { fields } => Some(fields.join(", ")),
                _ => None,
            }))
            .chain(
                form.settings
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| match &s.kind {
                        SettingKind::Group { fields }
                            if fits(s) && fields.iter().any(|f| fold_key(f) == k) =>
                        {
                            Some(i)
                        }
                        _ => None,
                    }),
            )
        {
            if !all.contains(&i) {
                all.push(i);
            }
        }
        all
    };
    let found = if found
        .iter()
        .any(|i| matches!(form.settings[*i].kind, SettingKind::Group { .. }))
    {
        found
    } else {
        prefer_top(form, found)
    };
    match found.as_slice() {
        [i] => Ok(*i),
        [] => Err(DcsError::NoSetting {
            name: name.to_string(),
            what,
            known: {
                let names: Vec<String> = form
                    .settings
                    .iter()
                    .filter(|s| fits(s))
                    .map(|s| match &s.title {
                        Some(t) if t != s.name() => format!("{} ({t})", s.name()),
                        _ => s.name().to_string(),
                    })
                    .collect();
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            },
        }),
        many => Err(DcsError::Ambiguous {
            name: name.to_string(),
            count: many.len(),
        }),
    }
}

fn typed(form: &DcsForm, s: &UserSetting, text: &str, types: &RefTypes) -> Result<Typed, DcsError> {
    typed_as(s.name(), &setting_types(form, s), text, types)
}

fn typed_as(name: &str, ty: &[String], text: &str, types: &RefTypes) -> Result<Typed, DcsError> {
    let name = name.to_string();
    let (t, text) = match ty {
        [] => return Err(DcsError::NoType { name }),
        [t] => (t.clone(), text),
        many => match composite_part(many, text) {
            Some((t, rest)) => (t.to_string(), rest),
            None => {
                return Err(DcsError::Composite {
                    name,
                    types: many.join(", "),
                });
            }
        },
    };
    let err = |reason: String| DcsError::Value {
        name: name.clone(),
        reason,
    };
    let xml_of = |inner: String| Typed::Xml {
        type_name: t.clone(),
        inner,
    };
    let v = if t == "xs:string" { text } else { text.trim() };
    Ok(match t.as_str() {
        "xs:string" => xml_of(escape_text(v)),
        "xs:decimal" => xml_of(
            Decimal::parse(v)
                .map_err(|e| err(e.to_string()))?
                .to_string(),
        ),
        "xs:boolean" => xml_of(
            match fold_key(v).as_str() {
                "true" | "истина" | "да" => "true",
                "false" | "ложь" | "нет" => "false",
                _ => return Err(err(format!("not a boolean: {v:?}"))),
            }
            .to_string(),
        ),
        "xs:dateTime" => xml_of(date(v, false).map_err(err)?),
        "v8:StandardPeriod" => xml_of(period(v).map_err(err)?),
        "v8:StandardBeginningDate" => xml_of(format!(
            "<v8:variant xsi:type=\"v8:StandardBeginningDateVariant\">Custom</v8:variant><v8:date>{}</v8:date>",
            date(v, false).map_err(err)?
        )),
        _ => {
            let Some(local) = t.strip_prefix("cfg:") else {
                return Err(DcsError::NotImplemented {
                    name: name.clone(),
                    ty: t.clone(),
                });
            };
            let Some((clsid, values)) = types.by_name.get(local) else {
                return Err(err(format!(
                    "its type {t} is not among the types of the session"
                )));
            };
            match values {
                Some(values) => {
                    let k = fold_key(v);
                    let value = values
                        .iter()
                        .find(|n| fold_key(n) == k)
                        .ok_or_else(|| err(format!("{v:?} is not a value of {local}")))?;
                    xml_of(escape_text(value))
                }
                None => match Uuid::parse(v) {
                    Ok(u) => xml_of(u.to_string()),
                    Err(_) if v.is_empty() => return Err(err("an empty reference".into())),
                    Err(_) => Typed::Search {
                        type_name: t.clone(),
                        clsid: *clsid,
                        text: v.to_string(),
                    },
                },
            }
        }
    })
}

fn composite_part<'t, 'v>(types: &'t [String], text: &'v str) -> Option<(&'t str, &'v str)> {
    let lead = text.trim_start();
    types.iter().find_map(|t| {
        let local = t.split_once(':').map_or(t.as_str(), |(_, l)| l);
        let russian = match t.as_str() {
            "xs:string" => Some("строка"),
            "xs:decimal" => Some("число"),
            "xs:boolean" => Some("булево"),
            "xs:dateTime" => Some("дата"),
            _ => None,
        };
        [Some(t.as_str()), Some(local), russian]
            .into_iter()
            .flatten()
            .find_map(|name| {
                let head = lead.get(..name.len())?;
                let rest = lead[name.len()..].strip_prefix(':')?;
                (fold_key(head) == fold_key(name)).then_some((t.as_str(), rest))
            })
    })
}

fn setting_types(form: &DcsForm, s: &UserSetting) -> Vec<String> {
    let schema = match &s.kind {
        SettingKind::Parameter { name } => form.parameters.iter().find(|p| &p.name == name),
        SettingKind::Filter { field: Some(f), .. } => form.fields.iter().find(|p| &p.name == f),
        _ => None,
    };
    let mut ty: Vec<String> = schema.map(|a| a.types.clone()).unwrap_or_default();
    if ty.is_empty()
        && let Some(t) = s.value.as_ref().and_then(|v| v.type_name.clone())
    {
        ty.push(t);
    }
    ty
}

fn date(v: &str, end: bool) -> Result<String, String> {
    let full = if v.len() == 10 {
        format!("{v}T{}", if end { "23:59:59" } else { "00:00:00" })
    } else {
        v.to_string()
    };
    Date::parse(&full)
        .map(|d| d.to_string())
        .map_err(|e| e.to_string())
}

pub(crate) fn period(v: &str) -> Result<String, String> {
    Ok(match period_parts(v)? {
        (_, Some((from, to))) => format!(
            "<v8:variant xsi:type=\"v8:StandardPeriodVariant\">Custom</v8:variant><v8:startDate>{from}</v8:startDate>\
<v8:endDate>{to}</v8:endDate>"
        ),
        (variant, None) => {
            format!("<v8:variant xsi:type=\"v8:StandardPeriodVariant\">{variant}</v8:variant>")
        }
    })
}

pub(crate) type PeriodDates = Option<(String, String)>;

pub(crate) fn period_parts(v: &str) -> Result<(&'static str, PeriodDates), String> {
    if let Some((from, to)) = v.split_once("..") {
        return Ok((
            "Custom",
            Some((date(from.trim(), false)?, date(to.trim(), true)?)),
        ));
    }
    let k = fold_key(v);
    let variant = PERIOD_VARIANTS
        .iter()
        .find(|p| fold_key(p) == k && **p != "Custom")
        .ok_or_else(|| {
            format!(
                "not a period: {v:?} (a period is 'ГГГГ-ММ-ДД..ГГГГ-ММ-ДД' or a variant of a standard period, e.g. \
                 ThisYear, LastMonth)"
            )
        })?;
    Ok((variant, None))
}

fn item_xml(s: &UserSetting, edits: &[&Edit]) -> Result<String, DcsError> {
    let one = |e: &Edit, t: &Typed| -> Result<(String, String), DcsError> {
        match t {
            Typed::Xml { type_name, inner } => Ok((xml::escape_attr(type_name), inner.clone())),
            Typed::Search { text, .. } => Err(DcsError::Value {
                name: e.added.clone().unwrap_or_else(|| s.name().to_string()),
                reason: format!("the reference {text:?} is not found yet"),
            }),
        }
    };
    let value = |e: &Edit, tag: &str| -> Result<String, DcsError> {
        Ok(match &e.value {
            Right::One(t) => {
                let (ty, inner) = one(e, t)?;
                format!("<{tag} xsi:type=\"{ty}\">{inner}</{tag}>")
            }
            Right::List(values) => {
                let mut out = String::new();
                for t in values {
                    let (ty, inner) = one(e, t)?;
                    out.push_str(&format!("<{tag} xsi:type=\"{ty}\">{inner}</{tag}>"));
                }
                out
            }
            Right::Nothing => String::new(),
            Right::Keep => s.raw_value.clone().unwrap_or_default(),
        })
    };
    let id = escape_text(&s.id);
    let use_of = |e: &Edit, prefix: &str| {
        if e.used {
            String::new()
        } else {
            format!("<{prefix}use>false</{prefix}use>")
        }
    };
    let e = edits[0];
    Ok(match &s.kind {
        SettingKind::Parameter { name } => format!(
            "<item xsi:type=\"SettingsParameterValue\">{}<dcscor:parameter>{}</dcscor:parameter>{}\
<userSettingID>{id}</userSettingID></item>",
            use_of(e, "dcscor:"),
            escape_text(name),
            value(e, "dcscor:value")?
        ),
        SettingKind::Filter { comparison, .. } => format!(
            "<item xsi:type=\"FilterItemComparison\">{}<comparisonType>{}</comparisonType>{}\
<userSettingID>{id}</userSettingID></item>",
            use_of(e, ""),
            escape_text(e.comparison.unwrap_or(comparison)),
            value(e, "right")?
        ),
        SettingKind::Group { .. } => format!(
            "<item xsi:type=\"StructureItemGroup\">{}<userSettingID>{id}</userSettingID></item>",
            use_of(e, "")
        ),
        SettingKind::Selection { items } | SettingKind::Order { items } => {
            let (ty, item_ty) = match &s.kind {
                SettingKind::Selection { .. } => ("Selection", "SelectedItemField"),
                _ => ("Order", "OrderItemField"),
            };
            let mut out = format!("<item xsi:type=\"{ty}\">");
            for i in e.items.as_deref().unwrap_or(items) {
                match &i.field {
                    Some(f) if i.raw.is_empty() => out.push_str(&format!(
                        "<item xsi:type=\"{item_ty}\">{}<field>{}</field>{}</item>",
                        if i.used { "" } else { "<use>false</use>" },
                        escape_text(f),
                        i.direction.as_deref().map_or_else(String::new, |d| format!(
                            "<orderType>{}</orderType>",
                            escape_text(d)
                        ))
                    )),
                    _ => out.push_str(&i.raw),
                }
            }
            out.push_str(&format!("<userSettingID>{id}</userSettingID></item>"));
            out
        }
        SettingKind::Filters => {
            let mut out = String::from("<item xsi:type=\"Filter\">");
            for r in &s.raw_items {
                out.push_str(r);
            }
            for e in edits {
                let Some(field) = &e.added else {
                    continue;
                };
                out.push_str(&format!(
                    "<item xsi:type=\"FilterItemComparison\"><left xsi:type=\"dcscor:Field\">{}</left>\
<comparisonType>{}</comparisonType>{}</item>",
                    escape_text(field),
                    e.comparison.unwrap_or("Equal"),
                    value(e, "right")?
                ));
            }
            out.push_str(&format!("<userSettingID>{id}</userSettingID></item>"));
            out
        }
        SettingKind::Other(ty) => {
            let mut out = format!("<item xsi:type=\"{}\">", xml::escape_attr(ty));
            for r in &s.raw_items {
                out.push_str(r);
            }
            for e in edits {
                out.push_str(e.extra.as_deref().unwrap_or(""));
            }
            out.push_str(&format!("<userSettingID>{id}</userSettingID></item>"));
            out
        }
    })
}

fn composer_of(
    descr: &[u8],
    attributes: &[FormAttribute],
) -> Result<(usize, usize, usize, Option<usize>), DcsError> {
    const ANSWER: &str = "logForm/dataDescrWMethods";
    let text = utf8(descr);
    let doc = parse(ANSWER, &text)?;
    let structures: Vec<Node> = doc
        .descendants()
        .filter(|n| is(*n, NS_UO, "structure"))
        .collect();
    for a in attributes {
        let Some(object) = &a.object else {
            continue;
        };
        let Some(s) = structures
            .iter()
            .find(|s| s.attribute("name") == Some(object.as_str()))
        else {
            continue;
        };
        let fields: Vec<Node> = s.children().filter(|n| is(*n, NS_UO, "field")).collect();
        if let Some(i) = fields
            .iter()
            .position(|f| f.attribute("name") == Some(COMPOSER_FIELD))
        {
            let type_field = fields
                .iter()
                .position(|f| f.attribute("name") == Some(REPORT_TYPE_FIELD));
            return Ok((a.position, i, fields.len(), type_field));
        }
    }
    Err(DcsError::NoComposer)
}

fn opening_counters(root: Node) -> (u64, u64, u64) {
    let Some(p) = root.children().find(|n| is(*n, NS_WS, "pdchs")) else {
        return (0, 0, 0);
    };
    let c = |name: &str| p.attribute(name).and_then(|v| v.parse().ok()).unwrap_or(0);
    (c("sin"), c("sinUo"), c("seqUo"))
}

fn variants_of(root: Node) -> (Option<Variant>, Vec<Variant>) {
    let mut key = None;
    let mut presentation = None;
    let mut list = Vec::new();
    let props = root
        .children()
        .filter(|n| is(*n, NS_WS, "elchs"))
        .flat_map(|e| e.children().filter(|n| is(*n, NS_LF, "elemcs")))
        .filter(|e| e.attribute("type") == Some("3") && e.attribute("id") == Some("0"))
        .flat_map(|e| e.descendants().filter(|n| is(*n, NS_LF, "prop")));
    for p in props {
        let id = p
            .children()
            .find(|n| is(*n, NS_LF, "id"))
            .and_then(|n| n.text())
            .and_then(unsigned);
        let Some(val) = p.children().find(|n| is(*n, NS_LF, "val")) else {
            continue;
        };
        match id {
            Some(PROP_VARIANT_KEY) => key = val.text().map(str::to_string),
            Some(PROP_VARIANT_PRESENTATION) => presentation = val.text().map(str::to_string),
            Some(PROP_VARIANTS) => {
                list = val
                    .children()
                    .filter(|n| is(*n, NS_CORE, "item"))
                    .filter_map(|i| {
                        let text_of = |local: &str| {
                            i.children()
                                .find(|n| is(*n, NS_CORE, local))
                                .and_then(|n| n.text())
                                .map(str::to_string)
                        };
                        let key = text_of("value")?;
                        Some(Variant {
                            presentation: text_of("presentation").unwrap_or_else(|| key.clone()),
                            key,
                        })
                    })
                    .collect();
            }
            _ => {}
        }
    }
    let variant = match key.filter(|k| !k.is_empty()) {
        Some(key) => Some(Variant {
            presentation: presentation.unwrap_or_else(|| key.clone()),
            key,
        }),
        None => list.first().cloned(),
    };
    (variant, list)
}

fn available(root: Node) -> (Vec<Available>, Vec<Available>) {
    let Some(ccd) = root
        .children()
        .filter(|n| is(*n, NS_WS, "cd"))
        .flat_map(|cd| cd.children().filter(|n| is(*n, NS_WS, "m")))
        .find(|m| {
            m.children()
                .any(|n| is(n, NS_WS, "ccn") && n.text() == Some("report"))
        })
        .and_then(|m| m.children().find(|n| is(*n, NS_WS, "ccd")))
    else {
        return (Vec::new(), Vec::new());
    };
    let mut parameters = Vec::new();
    let mut fields = Vec::new();
    for n in ccd.descendants().filter(Node::is_element) {
        match n.tag_name().name() {
            "parameter" => parameters.extend(available_item(n)),
            "field" if n.parent().is_some_and(|p| p.tag_name().name() == "fields") => {
                fields.extend(available_item(n))
            }
            _ => {}
        }
    }
    (parameters, fields)
}

fn available_item(n: Node) -> Option<Available> {
    let text_of = |local: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == local)
            .and_then(|c| c.text())
            .map(str::to_string)
    };
    let types = n
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "valueType")
        .map(|vt| {
            vt.children()
                .filter(|c| is(*c, NS_CORE, "Type"))
                .filter_map(|c| c.text().map(|t| usual_qname(c, t)))
                .collect()
        })
        .unwrap_or_default();
    Some(Available {
        name: text_of("dataPathInt")?,
        title: text_of("title"),
        types,
        visible: text_of("visible").and_then(|v| boolean(&v)).unwrap_or(true),
        folder: text_of("isFolder")
            .and_then(|v| boolean(&v))
            .unwrap_or(false),
        compare: text_of("availableCompareKind").and_then(|v| v.trim().parse().ok()),
        alias: text_of("dataPathRus").filter(|a| !a.is_empty()),
    })
}

fn settings_of(
    text: &str,
    composer: Node,
    parameters: &[Available],
    fields: &[Available],
) -> Result<Vec<UserSetting>, DcsError> {
    let settings = composer
        .children()
        .find(|n| is(*n, NS_SETTINGS, "settings"));
    let Some(user) = composer
        .children()
        .find(|n| is(*n, NS_SETTINGS, "userSettings"))
    else {
        return Ok(Vec::new());
    };
    let mut of_variant: HashMap<String, Node> = HashMap::new();
    if let Some(s) = settings {
        for n in s.descendants().filter(Node::is_element) {
            if let Some(id) = child_any(n, "userSettingID").and_then(|i| i.text()) {
                of_variant.entry(id.to_string()).or_insert(n);
            }
        }
    }
    let mut out = Vec::new();
    for item in user.children().filter(|n| is(*n, NS_SETTINGS, "item")) {
        let Some(id) = child_any(item, "userSettingID")
            .and_then(|i| i.text())
            .map(str::to_string)
        else {
            continue;
        };
        let ty = item
            .attribute((NS_XSI, "type"))
            .map(|t| t.rsplit(':').next().unwrap_or(t).to_string())
            .unwrap_or_default();
        let variant_item = of_variant.get(&id).copied();
        let used = child_any(item, "use")
            .and_then(|u| u.text())
            .and_then(boolean)
            .unwrap_or(true);
        let presentation = variant_item
            .and_then(|n| child_any(n, "userSettingPresentation"))
            .or_else(|| child_any(item, "userSettingPresentation"))
            .and_then(|n| n.text())
            .map(str::to_string);
        let (kind, value_node, title) = match ty.as_str() {
            "SettingsParameterValue" => {
                let name = child_any(item, "parameter")
                    .or_else(|| variant_item.and_then(|n| child_any(n, "parameter")))
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .to_string();
                let title = parameters
                    .iter()
                    .find(|p| p.name == name)
                    .and_then(|p| p.title.clone());
                (
                    SettingKind::Parameter { name },
                    child_any(item, "value"),
                    title,
                )
            }
            "FilterItemComparison" => {
                let field = child_any(item, "left")
                    .or_else(|| variant_item.and_then(|n| child_any(n, "left")))
                    .and_then(|n| n.text())
                    .map(str::to_string);
                let comparison = child_any(item, "comparisonType")
                    .or_else(|| variant_item.and_then(|n| child_any(n, "comparisonType")))
                    .and_then(|n| n.text())
                    .unwrap_or("Equal")
                    .to_string();
                let title = field
                    .as_ref()
                    .and_then(|f| fields.iter().find(|a| &a.name == f))
                    .and_then(|a| a.title.clone());
                (
                    SettingKind::Filter { field, comparison },
                    child_any(item, "right"),
                    title,
                )
            }
            "Selection" | "Order" => {
                let items = setting_items(item).map(|i| field_item(text, i)).collect();
                let kind = if ty == "Selection" {
                    SettingKind::Selection { items }
                } else {
                    SettingKind::Order { items }
                };
                (kind, None, None)
            }
            "Filter" => (SettingKind::Filters, None, None),
            "StructureItemGroup" => {
                let fields = variant_item
                    .and_then(|n| child_any(n, "groupItems"))
                    .map(|g| {
                        setting_items(g)
                            .filter_map(|i| child_any(i, "field").and_then(|f| f.text()))
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                (SettingKind::Group { fields }, None, None)
            }
            _ => (SettingKind::Other(ty.clone()), None, None),
        };
        let raw_items = if matches!(&kind, SettingKind::Filters)
            || matches!(&kind, SettingKind::Other(t) if t == STRUCTURE || t == APPEARANCE)
        {
            setting_items(item).map(|i| raw(text, i)).collect()
        } else {
            Vec::new()
        };
        let rights: Vec<Node> = match value_node {
            Some(v) if v.tag_name().name() == "right" => item
                .children()
                .filter(|n| n.is_element() && n.tag_name().name() == "right")
                .collect(),
            Some(v) => vec![v],
            None => Vec::new(),
        };
        let value = value_node.map(|v| {
            let mut first = value_of(v);
            if v.tag_name().name() == "right" {
                first.text = rights
                    .iter()
                    .map(|r| value_of(*r).text)
                    .collect::<Vec<_>>()
                    .join("; ");
            }
            first
        });
        let raw_value =
            (!rights.is_empty()).then(|| rights.iter().map(|r| raw(text, *r)).collect::<String>());
        out.push(UserSetting {
            id,
            kind,
            used,
            value,
            title: presentation.or(title),
            grouping: variant_item.and_then(grouping_of),
            raw: raw(text, item),
            raw_value,
            raw_items,
        });
    }
    Ok(out)
}

fn is_structure_item(n: Node) -> bool {
    is(n, NS_SETTINGS, "item")
        && n.attribute((NS_XSI, "type")).is_some_and(|t| {
            t.rsplit(':')
                .next()
                .unwrap_or(t)
                .starts_with("StructureItem")
        })
}

fn grouping_of(n: Node) -> Option<Grouping> {
    let chain: Vec<Node> = n
        .ancestors()
        .skip(1)
        .filter(|a| is_structure_item(*a))
        .collect();
    let one = |g: Node| Grouping {
        at: g.range().start,
        fields: child_any(g, "groupItems")
            .map(|items| {
                setting_items(items)
                    .filter_map(|i| child_any(i, "field").and_then(|f| f.text()))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        id: child_any(g, "userSettingID")
            .and_then(|i| i.text())
            .map(str::to_string),
        title: child_any(g, "userSettingPresentation")
            .and_then(|t| t.text())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string),
        path: String::new(),
    };
    let mut g = one(*chain.first()?);
    g.path = chain
        .iter()
        .rev()
        .map(|a| one(*a).label())
        .collect::<Vec<_>>()
        .join("/");
    Some(g)
}

fn setting_items<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(|c| is(*c, NS_SETTINGS, "item"))
}

fn field_item(text: &str, i: Node) -> FieldItem {
    let ty = i
        .attribute((NS_XSI, "type"))
        .map(|t| t.rsplit(':').next().unwrap_or(t))
        .unwrap_or_default();
    let field = matches!(ty, "SelectedItemField" | "OrderItemField")
        .then(|| child_any(i, "field").and_then(|f| f.text()))
        .flatten()
        .map(str::to_string);
    FieldItem {
        field,
        used: child_any(i, "use")
            .and_then(|u| u.text())
            .and_then(boolean)
            .unwrap_or(true),
        direction: child_any(i, "orderType")
            .and_then(|d| d.text())
            .map(str::to_string),
        raw: raw(text, i),
    }
}

fn value_of(v: Node) -> SettingValue {
    let type_name = v.attribute((NS_XSI, "type")).map(|t| usual_qname(v, t));
    if v.attribute((NS_XSI, "nil")) == Some("true") {
        return SettingValue {
            type_name,
            text: String::new(),
        };
    }
    let core = |local: &str| {
        v.children()
            .find(|n| is(*n, NS_CORE, local))
            .and_then(|n| n.text())
            .unwrap_or("")
            .to_string()
    };
    let text = if type_name.as_deref() == Some("v8:ValueListType") {
        v.children()
            .filter(|n| is(*n, NS_CORE, "item"))
            .filter_map(|i| i.children().find(|n| is(*n, NS_CORE, "value")))
            .map(|x| value_of(x).text)
            .collect::<Vec<_>>()
            .join("; ")
    } else if type_name.as_deref() == Some("v8:StandardPeriod") {
        match core("variant").as_str() {
            "Custom" => format!("{}..{}", core("startDate"), core("endDate")),
            other => other.to_string(),
        }
    } else if v.children().any(|n| n.is_element()) {
        v.descendants()
            .filter(Node::is_text)
            .filter_map(|n| n.text())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        v.text().unwrap_or("").to_string()
    };
    SettingValue { type_name, text }
}

pub const FIELD_INFO: &str = "/e1cib/dcs?cmd=getFieldInfo";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldUse {
    Selection,
    Group,
    Filter,
    Order,
}

impl FieldUse {
    fn number(self) -> u32 {
        match self {
            FieldUse::Selection => FIELD_USE_SELECTION,
            FieldUse::Group => FIELD_USE_GROUP,
            FieldUse::Filter => FIELD_USE_FILTER,
            FieldUse::Order => FIELD_USE_ORDER,
        }
    }
}

const FIELD_USE_SELECTION: u32 = 0;
const FIELD_USE_GROUP: u32 = 1;
const FIELD_USE_FILTER: u32 = 2;
const FIELD_USE_ORDER: u32 = 5;

pub fn field_info_request(report_type: &str, what: FieldUse, path: &str) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\"><reportObjectType>{}</reportObjectType><setupObjectPath/><fieldUse>{}</fieldUse>\
<fieldPath>{}</fieldPath><onlyWithUserAccess>true</onlyWithUserAccess><onlyWithFeatureAccess>true\
</onlyWithFeatureAccess></request>",
        escape_text(report_type),
        what.number(),
        escape_text(path)
    )
    .into_bytes()
}

pub fn read_field_info(body: &[u8]) -> Result<Option<Available>, DcsError> {
    const ANSWER: &str = "dcs/getFieldInfo";
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let text = utf8(body);
    let doc = parse(ANSWER, &text)?;
    let root = doc.root_element();
    exception(ANSWER, root, body)?;
    Ok(root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .find_map(available_item)
        .filter(|a| !a.folder))
}

pub fn nested_fields(
    form: &DcsForm,
    changes: &[Change],
    by: Option<&str>,
) -> Vec<(FieldUse, String)> {
    let mut out: Vec<(FieldUse, String)> = Vec::new();
    let named = changes
        .iter()
        .filter_map(|c| match c {
            Change::Field { field, .. } => Some((FieldUse::Selection, field.as_str())),
            Change::Order { field, .. } => Some((FieldUse::Order, field.as_str())),
            Change::Filter(f) => Some((FieldUse::Filter, f.field.as_str())),
            _ => None,
        })
        .chain(changes.iter().flat_map(|c| {
            match c {
                Change::AddGroup { fields } => fields
                    .iter()
                    .map(|f| (FieldUse::Group, f.as_str()))
                    .collect(),
                Change::Appearance { fields, .. } => fields
                    .iter()
                    .map(|f| (FieldUse::Selection, f.as_str()))
                    .collect(),
                _ => Vec::new(),
            }
        }))
        .chain(by.map(|b| (FieldUse::Group, b)));
    for (what, name) in named {
        let name = name.trim();
        let k = fold_key(name);
        if !name.contains('.')
            || form
                .fields
                .iter()
                .any(|f| f.is_path(&k) || f.title.as_deref().is_some_and(|t| fold_key(t) == k))
            || form.settings.iter().any(|s| {
                fold_key(s.name()) == k || s.title.as_deref().is_some_and(|t| fold_key(t) == k)
            })
            || out.iter().any(|(w, n)| *w == what && fold_key(n) == k)
        {
            continue;
        }
        out.push((what, name.to_string()));
    }
    out
}

impl DcsForm {
    pub fn add_field(&mut self, a: Available) {
        if !self.fields.contains(&a) {
            self.fields.push(a);
        }
    }
}

pub fn details_address(call: &[u8]) -> Result<Option<String>, DcsError> {
    let text = utf8(call);
    let doc = parse("logForm/call", &text)?;
    let Some(pchs) = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "pchs")
    else {
        return Ok(None);
    };
    let mut found: Vec<String> = pchs
        .descendants()
        .filter(|n| is(*n, NS_UO, "v"))
        .filter_map(|n| {
            let t = n.text()?;
            (n.children().all(|c| c.is_text()) && t.starts_with("e1cib/tempstorage/"))
                .then(|| t.to_string())
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    match found.len() {
        0 => Ok(None),
        1 => Ok(found.pop()),
        n => Err(AnswerError::Bad {
            answer: "logForm/call",
            field: "the address of the details data".into(),
            value: format!("{n} addresses of the temporary storage among the changes of the form"),
        }
        .into()),
    }
}

pub fn search_request(clsid: Uuid, text: &str) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
xmlns:v8=\"{NS_CORE}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\"><type>{clsid}</type><choiceParams/><text>{}</text>\
<queryValuesCount>10</queryValuesCount><fillFmtdPres>true</fillFmtdPres><pres>false</pres>\
<needLimitSearchString>true</needLimitSearchString></request>",
        escape_text(text)
    )
    .into_bytes()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub uuid: Uuid,
    pub presentation: String,
}

pub fn read_search(body: &[u8]) -> Result<Vec<Found>, DcsError> {
    const ANSWER: &str = "logForm/querySearchResult";
    let text = utf8(body);
    let doc = parse(ANSWER, &text)?;
    let root = doc.root_element();
    exception(ANSWER, root, body)?;
    let Some(values) = root.children().find(|n| is(*n, NS_WS, "values")) else {
        return Ok(Vec::new());
    };
    values
        .children()
        .filter(|n| is(*n, NS_CORE, "item"))
        .map(|i| {
            let text_of = |local: &str| {
                i.children()
                    .find(|n| is(*n, NS_CORE, local))
                    .and_then(|n| n.text())
                    .unwrap_or("")
            };
            let v = text_of("value");
            let uuid = Uuid::parse(v).map_err(|_| AnswerError::Bad {
                answer: ANSWER,
                field: "value".into(),
                value: v.to_string(),
            })?;
            let shown = match text_of("formatPresentation") {
                "" => text_of("presentation").to_string(),
                f => strip_markup(f),
            };
            Ok(Found {
                uuid,
                presentation: shown,
            })
        })
        .collect()
}

fn strip_markup(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out
}

pub fn settle_searches(
    edits: &mut [Edit],
    form: &DcsForm,
    mut find: impl FnMut(Uuid, &str) -> Result<Vec<Found>, DcsError>,
) -> Result<(), DcsError> {
    for e in edits.iter_mut() {
        let name = e.added.clone().unwrap_or_else(|| {
            form.settings
                .get(e.setting)
                .map_or_else(|| e.setting.to_string(), |s| s.name().to_string())
        });
        for v in e.value.values_mut() {
            let Typed::Search {
                type_name,
                clsid,
                text,
            } = &*v
            else {
                continue;
            };
            let (ty, clsid, text) = (type_name.clone(), *clsid, text.clone());
            let name = name.clone();
            let found = find(clsid, &text)?;
            match found.as_slice() {
                [one] => {
                    *v = Typed::Xml {
                        type_name: ty,
                        inner: one.uuid.to_string(),
                    };
                }
                [] => {
                    return Err(DcsError::NotFound { name, ty, text });
                }
                many => {
                    return Err(DcsError::Several {
                        name,
                        ty,
                        text,
                        count: many.len(),
                        found: many
                            .iter()
                            .map(|f| format!("{} {}", f.presentation, f.uuid))
                            .collect::<Vec<_>>()
                            .join("; "),
                    });
                }
            }
        }
    }
    Ok(())
}

pub fn details_intervals(mut ids: Vec<u32>, max_len: u32) -> Vec<(u32, u32)> {
    ids.sort_unstable();
    ids.dedup();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for id in ids {
        match out.last_mut() {
            Some((from, to)) if id - *from < max_len => *to = id,
            _ => out.push((id, id)),
        }
    }
    out
}

pub fn details_bound(items: usize, limit: usize) -> Result<(), DcsError> {
    if items > limit {
        return Err(DcsError::TooManyDetails { limit });
    }
    Ok(())
}

pub fn details_request(address: &str, from: u32, to: u32) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\"><detailsInformationKey>{}</detailsInformationKey><needParents>true</needParents>\
<idsInterval><from>{from}</from><to>{to}</to></idsInterval></request>",
        escape_text(address)
    )
    .into_bytes()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailsValue {
    pub field: String,
    pub type_name: Option<String>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailsItem {
    pub id: u32,
    pub parent: Option<u32>,
    pub values: Vec<DetailsValue>,
    pub main_action: Option<String>,
}

pub fn read_details(body: &[u8]) -> Result<Vec<DetailsItem>, DcsError> {
    const ANSWER: &str = "dcs/loadDetailsPart";
    let text = utf8(body);
    let doc = parse(ANSWER, &text)?;
    let root = doc.root_element();
    exception(ANSWER, root, body)?;
    let Some(details) = root.children().find(|n| is(*n, NS_WS, "details")) else {
        return Err(AnswerError::Missing {
            answer: ANSWER,
            field: "details".into(),
        }
        .into());
    };
    let number = |n: Option<Node>, field: &str| -> Result<Option<u32>, DcsError> {
        let Some(n) = n else { return Ok(None) };
        let t = n.text().unwrap_or("");
        unsigned(t).map(Some).ok_or_else(|| {
            AnswerError::Bad {
                answer: ANSWER,
                field: field.into(),
                value: t.to_string(),
            }
            .into()
        })
    };
    let mut out = Vec::new();
    for item in details.children().filter(|n| is(*n, NS_DETAILS, "item")) {
        let id = number(child_any(item, "ID"), "ID")?.ok_or(AnswerError::Missing {
            answer: ANSWER,
            field: "ID".into(),
        })?;
        let values = item
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "fieldValue")
            .map(|fv| {
                let field = child_any(fv, "field")
                    .and_then(|f| f.text())
                    .unwrap_or("")
                    .to_string();
                let v = child_any(fv, "value");
                let nil = v.is_some_and(|v| v.attribute((NS_XSI, "nil")) == Some("true"));
                DetailsValue {
                    field,
                    type_name: v
                        .and_then(|v| v.attribute((NS_XSI, "type")).map(|t| usual_qname(v, t))),
                    text: v
                        .filter(|_| !nil)
                        .map(|v| value_of(v).text)
                        .filter(|t| !t.is_empty()),
                }
            })
            .collect();
        out.push(DetailsItem {
            id,
            parent: number(child_any(item, "parentID"), "parentID")?,
            values,
            main_action: child_any(item, "mainAction")
                .and_then(|n| n.text())
                .map(str::to_string),
        });
    }
    Ok(out)
}

fn utf8(body: &[u8]) -> String {
    String::from_utf8_lossy(body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)).into_owned()
}

fn parse<'i>(answer: &'static str, text: &'i str) -> Result<Document<'i>, AnswerError> {
    xml_tree::parse(text).map_err(|e| AnswerError::Parse {
        answer,
        message: e.to_string(),
    })
}

fn exception(answer: &'static str, root: Node, body: &[u8]) -> Result<(), AnswerError> {
    if is(root, NS_VRS, "exception") {
        return Err(AnswerError::Exception {
            answer,
            descr: xml::parse_exception(body),
        });
    }
    Ok(())
}

fn is(n: Node, ns: &str, local: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(ns) && n.tag_name().name() == local
}

fn uo_child<'a, 'i>(n: Node<'a, 'i>, ns: &str, local: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(*c, ns, local))
}

fn uo_values<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children().filter(|c| is(*c, NS_UO, "v")).collect()
}

fn child_any<'a, 'i>(n: Node<'a, 'i>, local: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == local)
}

fn usual_qname(n: Node, value: &str) -> String {
    let Some((prefix, local)) = value.split_once(':') else {
        return value.to_string();
    };
    let usual = match n.lookup_namespace_uri(Some(prefix)) {
        Some(NS_CORE) => "v8",
        Some(NS_CONFIG) => "cfg",
        Some(NS_XS) => "xs",
        _ => return value.to_string(),
    };
    format!("{usual}:{local}")
}

fn raw(text: &str, n: Node) -> String {
    let src = &text[n.range()];
    let name_end = src
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(src.len());
    let parent: Vec<(Option<&str>, &str)> = n
        .parent_element()
        .map(|p| p.namespaces().map(|ns| (ns.name(), ns.uri())).collect())
        .unwrap_or_default();
    let own = |prefix: Option<&str>, uri: &str| {
        !parent.contains(&(prefix, uri)) || declares(start_tag_of(src), prefix)
    };
    let mut decls = String::new();
    for ns in n.namespaces() {
        if ns.name() == Some("xml") || own(ns.name(), ns.uri()) {
            continue;
        }
        match ns.name() {
            Some(p) => decls.push_str(&format!(" xmlns:{p}=\"{}\"", xml::escape_attr(ns.uri()))),
            None => decls.push_str(&format!(" xmlns=\"{}\"", xml::escape_attr(ns.uri()))),
        }
    }
    format!("{}{decls}{}", &src[..name_end], &src[name_end..])
}

fn start_tag_of(src: &str) -> &str {
    let mut quote = None;
    for (i, c) in src.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return &src[..i],
            _ => {}
        }
    }
    src
}

fn declares(start_tag: &str, prefix: Option<&str>) -> bool {
    let name = prefix.map_or_else(|| "xmlns".to_string(), |p| format!("xmlns:{p}"));
    let mut rest = start_tag;
    while let Some(i) = rest.find(&name) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + name.len()..].trim_start();
        if before.is_some_and(char::is_whitespace) && after.starts_with('=') {
            return true;
        }
        rest = &rest[i + name.len()..];
    }
    false
}
