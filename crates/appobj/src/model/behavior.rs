use super::kinds::ObjKind;
use super::{Usage, Uuid16};
use md_model::{DataLockControlMode, MdObject, MdRef, Value};
use mdschema::Codec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CodeType {
    #[default]
    String,
    Number,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CodeSeries {
    #[default]
    WholeCatalog,
    WithinSubordination,
    WithinOwnerSubordination,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NumberPeriodicity {
    #[default]
    Nonperiodical,
    Year,
    Quarter,
    Month,
    Day,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Posting {
    #[default]
    Allow,
    Deny,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RecordsDeletion {
    #[default]
    AutoDelete,
    AutoDeleteOnUnpost,
    AutoDeleteOff,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RecordsWriting {
    #[default]
    WriteModified,
    WriteSelected,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InfoRegWriteMode {
    #[default]
    Independent,
    RecorderSubordinate,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Periodicity {
    #[default]
    Nonperiodical,
    Second,
    Day,
    Month,
    Quarter,
    Year,
    RecorderPosition,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AccumRegType {
    #[default]
    Balance,
    Turnovers,
}

#[derive(Clone, Debug)]
pub struct Behavior {
    pub hierarchical: bool,
    pub hierarchy_folders: bool,
    pub levels: Option<u32>,
    pub folders_on_top: bool,
    pub owners: Vec<Uuid16>,
    pub subordination_use: Usage,
    pub code_length: u32,
    pub code_fixed: bool,
    pub code_type: CodeType,
    pub code_series: CodeSeries,
    pub check_unique: bool,
    pub autonumbering: bool,
    pub description_length: u32,
    pub present_by_code: bool,
    pub number_length: u32,
    pub number_type: CodeType,
    pub number_periodicity: NumberPeriodicity,
    pub number_fixed: bool,
    pub numerator: Option<Uuid16>,
    pub posting: Posting,
    pub realtime_posting: Posting,
    pub register_records: Vec<Uuid16>,
    pub unknown: Option<String>,
    pub register_records_deletion: RecordsDeletion,
    pub register_records_writing: RecordsWriting,
    pub post_in_privileged_mode: bool,
    pub unpost_in_privileged_mode: bool,
    pub sequences: Vec<Uuid16>,
    pub sequence_auto_fill: bool,
    pub bounded_sequences: Vec<Uuid16>,
    pub moves_back: bool,
    pub move_boundary: bool,
    pub write_mode: Option<InfoRegWriteMode>,
    pub periodicity: Option<Periodicity>,
    pub slice_totals: [bool; 2],
    pub register_type: Option<AccumRegType>,
    pub data_lock_control: DataLockControlMode,
    pub predefined_count: usize,
    pub exchange_date: bool,
    pub correspondence: bool,
    pub action_period: bool,
    pub base_period: bool,
    pub action_period_use: bool,
    pub order_length: u32,
}

impl Default for Behavior {
    fn default() -> Self {
        Behavior {
            hierarchical: false,
            hierarchy_folders: false,
            levels: None,
            folders_on_top: false,
            owners: Vec::new(),
            subordination_use: Usage::ForItem,
            code_length: 0,
            code_fixed: false,
            code_type: CodeType::default(),
            code_series: CodeSeries::default(),
            check_unique: false,
            autonumbering: false,
            description_length: 0,
            present_by_code: false,
            number_length: 0,
            number_type: CodeType::default(),
            number_periodicity: NumberPeriodicity::default(),
            number_fixed: false,
            numerator: None,
            posting: Posting::default(),
            realtime_posting: Posting::Deny,
            register_records: Vec::new(),
            unknown: None,
            register_records_deletion: RecordsDeletion::default(),
            register_records_writing: RecordsWriting::default(),
            post_in_privileged_mode: true,
            unpost_in_privileged_mode: true,
            sequences: Vec::new(),
            sequence_auto_fill: true,
            bounded_sequences: Vec::new(),
            moves_back: false,
            move_boundary: true,
            write_mode: None,
            periodicity: None,
            slice_totals: [false; 2],
            register_type: None,
            data_lock_control: DataLockControlMode::default(),
            predefined_count: 0,
            exchange_date: false,
            correspondence: false,
            action_period: false,
            base_period: false,
            action_period_use: false,
            order_length: 0,
        }
    }
}

fn text<'a>(o: &'a MdObject, name: &str) -> Option<&'a str> {
    match o.prop(name) {
        Some(Value::Text(t)) => Some(t.as_str()),
        _ => None,
    }
}

fn choice<T: Copy>(
    o: &MdObject,
    name: &str,
    known: &[(&str, T)],
    absent: T,
    unknown: &mut Vec<String>,
) -> T {
    let Some(prop) = o
        .props
        .iter()
        .find(|p| p.name == name && p.codec != Codec::Unknown)
    else {
        return absent;
    };
    let given = match &prop.value {
        Value::Text(t) => t.as_str(),
        Value::Xml(e) => e.text.as_deref().unwrap_or(""),
        _ => "",
    };
    if let Some((_, v)) = known.iter().find(|(k, _)| *k == given) {
        return *v;
    }
    unknown.push(format!(
        "{}.{}: неизвестное значение {given:?} свойства {name}",
        o.kind.as_str(),
        o.name
    ));
    absent
}

fn flag(o: &MdObject, name: &str) -> Option<bool> {
    match o.prop(name) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::Text(t)) => match t.as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn number(o: &MdObject, name: &str) -> Option<u32> {
    text(o, name).and_then(|t| t.trim().parse().ok())
}

fn refs(o: &MdObject, name: &str, resolve: &dyn Fn(&MdRef) -> Option<Uuid16>) -> Vec<Uuid16> {
    match o.prop(name) {
        Some(Value::RefList(l)) => l.iter().filter_map(resolve).collect(),
        _ => Vec::new(),
    }
}

pub fn parse_usage(t: &str) -> Usage {
    match t {
        "ForFolder" | "ToFolders" => Usage::ForFolder,
        "ForFolderAndItem" | "ToFoldersAndItems" => Usage::ForFolderAndItem,
        _ => Usage::ForItem,
    }
}

const CODE_TYPES: &[(&str, CodeType)] =
    &[("Number", CodeType::Number), ("String", CodeType::String)];
const POSTINGS: &[(&str, Posting)] = &[("Allow", Posting::Allow), ("Deny", Posting::Deny)];
const PERIODICITIES: &[(&str, Periodicity)] = &[
    ("Nonperiodical", Periodicity::Nonperiodical),
    ("Second", Periodicity::Second),
    ("Day", Periodicity::Day),
    ("Month", Periodicity::Month),
    ("Quarter", Periodicity::Quarter),
    ("Year", Periodicity::Year),
    ("RecorderPosition", Periodicity::RecorderPosition),
];

#[allow(clippy::field_reassign_with_default)]
pub(crate) fn parse<'a>(
    kind: ObjKind,
    o: &MdObject,
    config_lock: DataLockControlMode,
    resolve: &dyn Fn(&MdRef) -> Option<Uuid16>,
    numerator: &dyn Fn(&MdRef) -> Option<&'a MdObject>,
    unknown: &mut Vec<String>,
) -> Behavior {
    let mut b = Behavior::default();
    let has_code = matches!(
        kind,
        ObjKind::Catalog
            | ObjKind::ChartOfCharacteristicTypes
            | ObjKind::ChartOfAccounts
            | ObjKind::ChartOfCalculationTypes
            | ObjKind::ExchangePlan
    );
    b.hierarchical = flag(o, "Hierarchical").unwrap_or(false);
    b.hierarchy_folders = choice(
        o,
        "HierarchyType",
        &[
            ("HierarchyFoldersAndItems", true),
            ("HierarchyOfItems", false),
        ],
        true,
        unknown,
    );
    b.levels = match flag(o, "LimitLevelCount") {
        Some(true) => number(o, "LevelCount"),
        _ => None,
    };
    b.folders_on_top = flag(o, "FoldersOnTop").unwrap_or(false);
    b.owners = refs(o, "Owners", resolve);
    b.subordination_use = choice(
        o,
        "SubordinationUse",
        &[
            ("ToItems", Usage::ForItem),
            ("ToFolders", Usage::ForFolder),
            ("ToFoldersAndItems", Usage::ForFolderAndItem),
        ],
        Usage::ForItem,
        unknown,
    );
    b.code_length = number(o, "CodeLength").unwrap_or(if has_code { 9 } else { 0 });
    b.code_fixed = text(o, "CodeAllowedLength") == Some("Fixed");
    b.code_type = choice(o, "CodeType", CODE_TYPES, CodeType::String, unknown);
    b.code_series = choice(
        o,
        "CodeSeries",
        &[
            ("WholeCatalog", CodeSeries::WholeCatalog),
            ("WholeChartOfAccounts", CodeSeries::WholeCatalog),
            ("WholeCharacteristicKind", CodeSeries::WholeCatalog),
            ("WithinSubordination", CodeSeries::WithinSubordination),
            (
                "WithinOwnerSubordination",
                CodeSeries::WithinOwnerSubordination,
            ),
        ],
        CodeSeries::WholeCatalog,
        unknown,
    );
    b.check_unique = flag(o, "CheckUnique").unwrap_or(false);
    b.autonumbering = flag(o, "Autonumbering").unwrap_or(false);
    b.description_length = number(o, "DescriptionLength").unwrap_or(if has_code { 25 } else { 0 });
    b.present_by_code = choice(
        o,
        "DefaultPresentation",
        &[
            ("AsCode", true),
            ("AsDescription", false),
            ("AsNumber", false),
        ],
        false,
        unknown,
    );
    b.order_length = number(o, "OrderLength").unwrap_or(0);
    b.action_period_use = flag(o, "ActionPeriodUse").unwrap_or(false);
    let numbered = match o.prop("Numerator") {
        Some(Value::Ref(r)) if !r.name.is_empty() || r.id.is_some_and(|id| !id.is_nil()) => {
            match numerator(r) {
                Some(n) => {
                    b.numerator = Some(n.id);
                    b.check_unique = flag(n, "CheckUnique").unwrap_or(false);
                    n
                }
                None => {
                    unknown.push(format!(
                        "{}.{}: нумератор {} не найден",
                        o.kind.as_str(),
                        o.name,
                        r.name
                    ));
                    o
                }
            }
        }
        _ => o,
    };
    b.number_length = number(numbered, "NumberLength").unwrap_or(0);
    b.number_type = choice(
        numbered,
        "NumberType",
        CODE_TYPES,
        CodeType::String,
        unknown,
    );
    b.number_fixed = text(numbered, "NumberAllowedLength") == Some("Fixed");
    b.number_periodicity = choice(
        numbered,
        "NumberPeriodicity",
        &[
            ("Nonperiodical", NumberPeriodicity::Nonperiodical),
            ("Year", NumberPeriodicity::Year),
            ("Quarter", NumberPeriodicity::Quarter),
            ("Month", NumberPeriodicity::Month),
            ("Day", NumberPeriodicity::Day),
        ],
        NumberPeriodicity::Nonperiodical,
        unknown,
    );
    b.posting = choice(o, "Posting", POSTINGS, Posting::Allow, unknown);
    b.realtime_posting = choice(o, "RealTimePosting", POSTINGS, Posting::Deny, unknown);
    b.register_records = refs(o, "RegisterRecords", resolve);
    b.register_records_deletion = choice(
        o,
        "RegisterRecordsDeletion",
        &[
            ("AutoDelete", RecordsDeletion::AutoDelete),
            ("AutoDeleteOnUnpost", RecordsDeletion::AutoDeleteOnUnpost),
            ("AutoDeleteOff", RecordsDeletion::AutoDeleteOff),
        ],
        RecordsDeletion::AutoDelete,
        unknown,
    );
    b.register_records_writing = choice(
        o,
        "RegisterRecordsWritingOnPost",
        &[
            ("WriteModified", RecordsWriting::WriteModified),
            ("WriteSelected", RecordsWriting::WriteSelected),
        ],
        RecordsWriting::WriteModified,
        unknown,
    );
    b.post_in_privileged_mode = flag(o, "PostInPrivilegedMode").unwrap_or(true);
    b.unpost_in_privileged_mode = flag(o, "UnpostInPrivilegedMode").unwrap_or(true);
    match kind {
        ObjKind::Document => {
            b.sequence_auto_fill = choice(
                o,
                "SequenceFilling",
                &[("AutoFill", true), ("AutoFillOff", false)],
                true,
                unknown,
            );
        }
        ObjKind::Sequence => {
            b.move_boundary = choice(
                o,
                "MoveBoundaryOnPosting",
                &[("Move", true), ("DontMove", false)],
                true,
                unknown,
            );
        }
        ObjKind::InformationRegister => {
            b.write_mode = Some(choice(
                o,
                "WriteMode",
                &[
                    ("Independent", InfoRegWriteMode::Independent),
                    ("RecorderSubordinate", InfoRegWriteMode::RecorderSubordinate),
                ],
                InfoRegWriteMode::Independent,
                unknown,
            ));
            b.periodicity = Some(choice(
                o,
                "InformationRegisterPeriodicity",
                PERIODICITIES,
                Periodicity::Nonperiodical,
                unknown,
            ));
            b.slice_totals = ["EnableTotalsSliceLast", "EnableTotalsSliceFirst"]
                .map(|name| flag(o, name).unwrap_or(false));
        }
        ObjKind::CalculationRegister => {
            b.periodicity = Some(choice(
                o,
                "Periodicity",
                PERIODICITIES,
                Periodicity::Nonperiodical,
                unknown,
            ));
            b.action_period = flag(o, "ActionPeriod").unwrap_or(false);
            b.base_period = flag(o, "BasePeriod").unwrap_or(false);
        }
        ObjKind::AccumulationRegister => {
            b.register_type = Some(choice(
                o,
                "RegisterType",
                &[
                    ("Balance", AccumRegType::Balance),
                    ("Turnovers", AccumRegType::Turnovers),
                ],
                AccumRegType::Balance,
                unknown,
            ));
        }
        ObjKind::AccountingRegister => {
            b.correspondence = flag(o, "Correspondence").unwrap_or(false)
        }
        _ => {}
    }
    b.data_lock_control = choice(
        o,
        "DataLockControlMode",
        &[
            ("Automatic", DataLockControlMode::Automatic),
            ("Managed", DataLockControlMode::Managed),
            (
                "AutomaticAndManaged",
                DataLockControlMode::AutomaticAndManaged,
            ),
        ],
        config_lock,
        unknown,
    );
    b.predefined_count = o.predefined().map_or(0, |p| p.iter().count());
    b
}
