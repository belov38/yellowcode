pub(crate) mod keyless;

use appobj::Application;
use appobj::model::ObjKind;
use appobj::values::refs::{RefValue, as_ref};
use brace::binary::{Atom, BinNode, Writer, encode_all};
use bsl_prim::BslDate;
use std::collections::HashMap;
use std::rc::Rc;

use bsl_vm::{Arg, Execution, Value};
use md_model::{ChildTag, Configuration, MdKind, MdObject, Value as MdValue};

use super::dlist::{ListField, MainTable, base64_lines, generated, num_prop, text_prop};
use super::query::QueryError;
use super::xml::{end, escape, escape_text, leaf, open};

const FIRST_PORTION: usize = 45;

const PAGE: usize = 42;

const CODE_REF: i128 = b'#' as i128;
const CODE_BOOL: i128 = b'B' as i128;
const CODE_STR: i128 = b'S' as i128;
const CODE_NUM: i128 = b'N' as i128;
const CODE_DATE: i128 = b'D' as i128;
const CODE_BINARY: i128 = b'R' as i128;
const CODE_TYPE: i128 = b'T' as i128;
const CODE_UNDEF: i128 = b'U' as i128;
const CODE_NULL: i128 = b'L' as i128;

const CLSID_NULL: &str = "af40a278-63bc-478e-91a8-19e0d16b10b5";
const CLSID_BOOL: &str = "5d4125ad-f6e7-4313-be32-f71d0ab60915";
const CLSID_NUMBER: &str = "b0be78f2-0ee6-4d31-a3bb-77dd32ba5bec";
const CLSID_STRING: &str = "9b6abf8b-0173-48e5-b0a0-83b21fcf63c5";
const CLSID_DATE: &str = "aae38c48-a877-411c-a6d3-fbaa1f83c4bd";
const CLSID_BINARY: &str = "87126200-3e98-44e0-b931-ccb1d7edc497";
const CLSID_TYPE: &str = "d47d59f8-73f0-481c-8b5e-f6384c0a4804";
const CLSID_UUID: &str = "fc01b5df-97fe-449b-83d4-218a090e681e";
const CLSID_VALUE_STORAGE: &str = "e73e1337-53df-4b30-a78c-ee1e8cf30fc0";
const CLSID_FIXED_ARRAY: &str = "4d10ca00-111a-4d43-9c96-92cd773716de";
const CLSID_STRUCTURE: &str = "9cd510c8-abfc-11d4-9434-004095e12fc7";
const CLSID_FIXED_STRUCTURE: &str = "20da8ba7-aab3-445e-ae6b-6b206014abc9";
const CLSID_MAP: &str = "f5c65050-3bbb-11d5-b988-0050bae0a95d";
const CLSID_FIXED_MAP: &str = "60bd21eb-d418-446f-85a9-0fa3bf01c890";
const CLSID_VALUE_LIST: &str = "4772b3b4-f4a3-49c0-a1a5-8cb502b514b3";
const CLSID_VALUE_TABLE: &str = "acf6192e-81ca-46ef-93a6-5a6968b78663";
const CLSID_VALUE_TREE: &str = "e603c0f2-92fb-4d47-8f38-a44a381cf235";
const CLSID_STANDARD_PERIOD: &str = "8089abb5-ff39-4414-8252-c0dcef1c3d6b";
const CLSID_STANDARD_BEGINNING_DATE: &str = "3e4a7ff2-82a0-40ee-9000-3e83a3191b71";
const CLSID_OBJECT_VERSION: &str = "87024738-fc2a-4436-ada1-df79d395c424";
const CLSID_POINT_OF_TIME: &str = "5b2b819e-ebc7-4d0b-9af6-1d5e2c8cdb0c";
const CLSID_POINT_OF_TIME_ADJ: &str = "aa6f5c9e-2949-463e-a685-84f3e32b31a4";
const CLSID_BOUND: &str = "6733e851-ebd2-484a-acfc-6009b6d1ec2d";
const CLSID_ANY_REF: &str = "280f5f0e-9c8a-49cc-bf6d-4d296cc17a63";
const CLSID_ACCOUNT_TYPE: &str = "872f7198-7083-4e3e-b57e-a2a9802c769e";
const CLSID_ACCOUNTING_RECORD_TYPE: &str = "741ae838-6e42-4ac0-b6a4-17e5604b0669";

const CLSID_ARRAY: &str = "51e7a0d2-530b-11d4-b98a-008048da3034";

const TYPE_DESCRIPTION: &str = "f5c65050-3bbb-11d5-b988-0050bae0a95d";

const CLSID_ROW_GROUP: &str = "7c2a069c-8bdf-4e87-8ec0-1747f7f100f8";
const CLSID_GROUP_KEY: &str = "49f4f5fc-ca35-491c-9cf4-5817491409fa";

fn picmnf(urls: &[&str]) -> String {
    let mut out = String::from("<picmnf>");
    for url in urls {
        out.push_str(super::hippo::picture_manifest(url).unwrap_or_default());
    }
    out.push_str("</picmnf>");
    out
}

macro_rules! picmnf {
    ($(#[$doc:meta])* $name:ident, [$($url:expr),+]) => {
        $(#[$doc])*
        fn $name() -> &'static str {
            static ONCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            ONCE.get_or_init(|| picmnf(&[$($url),+]))
        }
    };
}

picmnf!(
    pictures_catalog,
    [
        "v8res://basic/_documentGroup.zip",
        "v8res://basic/_item.zip"
    ]
);
picmnf!(pictures_catalog_items, ["v8res://basic/_item.zip"]);
picmnf!(
    picture_catalog_item_predefined,
    ["v8res://basic/_itemDot.zip"]
);
picmnf!(
    picture_catalog_folder_marked,
    ["v8res://basic/_folderClose.zip"]
);
picmnf!(
    picture_catalog_item_marked,
    ["v8res://basic/_itemClose.zip"]
);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PictureKind {
    Folder,
    MarkedFolder,
    MarkedItem,
    Item,
    PredefinedItem,
}
picmnf!(pictures_grouped, ["tx:v8res://basic/_folderItems.zip"]);
picmnf!(pictures_document, ["v8res://basic/_documentCheck.zip"]);
picmnf!(picture_document_unposted, ["v8res://basic/_document.zip"]);
picmnf!(
    picture_document_marked_unposted,
    ["v8res://basic/_documentClose.zip"]
);
picmnf!(
    picture_document_marked_posted,
    ["v8res://basic/_documentCloseCheck.zip"]
);
picmnf!(
    picture_document_written,
    ["v8res://basic/_documentFoldedCheck.zip"]
);
picmnf!(
    picture_document_written_marked,
    ["v8res://basic/_documentFoldedCloseCheck.zip"]
);
picmnf!(picture_task_open, ["v8res://bp/_tablet.zip"]);
picmnf!(picture_task_executed, ["v8res://bp/_tabletCheck1.zip"]);
picmnf!(picture_task_marked, ["v8res://bp/_tabletClose.zip"]);
picmnf!(picture_accnt_dt_blue, ["v8res://accnt/_DtBlue.zip"]);
picmnf!(picture_accnt_ct_red, ["v8res://accnt/_CtRed.zip"]);
picmnf!(picture_accnt_dt, ["v8res://accnt/_Dt.zip"]);
picmnf!(picture_accnt_ct, ["v8res://accnt/_Ct.zip"]);
picmnf!(
    picture_accnt_dt_ct_blue_red,
    ["v8res://accnt/_DtCtBlueRed.zip"]
);
picmnf!(picture_accnt_dt_ct, ["v8res://accnt/_DtCt.zip"]);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TaskPicture {
    Open,
    Executed,
    Marked,
}

impl TaskPicture {
    fn of_row(row: &[(String, Value)], marked_col: &str, executed_col: &str) -> Option<Self> {
        let marked = col(row, marked_col).is_some_and(|v| matches!(v, Value::Bool(true)));
        let executed = col(row, executed_col).is_some_and(|v| matches!(v, Value::Bool(true)));
        match (marked, executed) {
            (false, false) => Some(Self::Open),
            (false, true) => Some(Self::Executed),
            (true, false) => Some(Self::Marked),
            (true, true) => None,
        }
    }

    fn manifest(self) -> &'static str {
        match self {
            Self::Open => picture_task_open(),
            Self::Executed => picture_task_executed(),
            Self::Marked => picture_task_marked(),
        }
    }
}

picmnf!(picture_process_grey, ["v8res://bp/_bpGrey.zip"]);
picmnf!(picture_process_grey_close, ["v8res://bp/_bpGreyClose.zip"]);
picmnf!(picture_process_grey_check, ["v8res://bp/_bpGreyCheck.zip"]);
picmnf!(
    picture_process_grey_close_check,
    ["v8res://bp/_bpGreyCloseCheck.zip"]
);
picmnf!(picture_process, ["v8res://bp/_bp.zip"]);
picmnf!(picture_process_close, ["v8res://bp/_bpClose.zip"]);
picmnf!(picture_process_check, ["v8res://bp/_bpCheck.zip"]);
picmnf!(
    picture_process_close_check,
    ["v8res://bp/_bpCloseCheck.zip"]
);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ProcessPicture {
    started: bool,
    completed: bool,
    marked: bool,
}

fn process_state() -> (String, String) {
    ("Стартован".to_string(), "Завершен".to_string())
}

impl ProcessPicture {
    fn of_row(row: &[(String, Value)], state: &(String, String), marked_col: &str) -> Self {
        let on = |c: &str| col(row, c).is_some_and(|v| matches!(v, Value::Bool(true)));
        Self {
            started: on(&state.0),
            completed: on(&state.1),
            marked: on(marked_col),
        }
    }

    fn manifest(self) -> &'static str {
        match (self.started, self.completed, self.marked) {
            (false, false, false) => picture_process_grey(),
            (false, false, true) => picture_process_grey_close(),
            (false, true, false) => picture_process_grey_check(),
            (false, true, true) => picture_process_grey_close_check(),
            (true, false, false) => picture_process(),
            (true, false, true) => picture_process_close(),
            (true, true, false) => picture_process_check(),
            (true, true, true) => picture_process_close_check(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AccntPicture {
    DtBlue,
    CtRed,
    Dt,
    Ct,
    DtCtBlueRed,
    DtCt,
}

impl AccntPicture {
    fn of_row(
        row: &[(String, Value)],
        correspondence: bool,
        active_col: &str,
        credit_col: &str,
    ) -> Self {
        let active = !matches!(col(row, active_col), Some(Value::Bool(false)));
        if correspondence {
            if active {
                Self::DtCtBlueRed
            } else {
                Self::DtCt
            }
        } else {
            let credit = col(row, credit_col).is_some_and(|v| matches!(v, Value::Bool(true)));
            match (active, credit) {
                (true, false) => Self::DtBlue,
                (true, true) => Self::CtRed,
                (false, false) => Self::Dt,
                (false, true) => Self::Ct,
            }
        }
    }

    fn manifest(self) -> &'static str {
        match self {
            Self::DtBlue => picture_accnt_dt_blue(),
            Self::CtRed => picture_accnt_ct_red(),
            Self::Dt => picture_accnt_dt(),
            Self::Ct => picture_accnt_ct(),
            Self::DtCtBlueRed => picture_accnt_dt_ct_blue_red(),
            Self::DtCt => picture_accnt_dt_ct(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CoaPicture {
    Normal,
    Predefined,
    Marked,
}

impl CoaPicture {
    fn of_row(row: &[(String, Value)], marked_col: &str) -> Self {
        let predefined =
            col(row, "Предопределенный").is_some_and(|v| matches!(v, Value::Bool(true)));
        if predefined {
            return Self::Predefined;
        }
        let marked = col(row, marked_col).is_some_and(|v| matches!(v, Value::Bool(true)));
        if marked { Self::Marked } else { Self::Normal }
    }

    fn stem(self) -> &'static str {
        match self {
            Self::Normal => "_T",
            Self::Predefined => "_TDot",
            Self::Marked => "_TClose",
        }
    }

    fn manifest(self) -> String {
        let s = self.stem();
        format!(
            "<manifest><pic url=\"v8res://accnt/{s}.zip\"/><extended>false</extended>\
<item name=\"{s}.svg\" scale=\"LowDPI\" iface=\"Version8_5\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/>\
<item name=\"{s}DarkTheme.svg\" scale=\"LowDPI\" iface=\"Version8_5\" theme=\"Dark\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/>\
<item name=\"{s}_85.png\" scale=\"BelowLowDPI\" width=\"14\" height=\"14\" glyphWidth=\"14\" glyphHeight=\"14\"/>\
<item name=\"{s}_100.png\" scale=\"LowDPI\" width=\"16\" height=\"16\" glyphWidth=\"16\" glyphHeight=\"16\"/>\
<item name=\"{s}_125.png\" scale=\"AboveLowDPI\" width=\"20\" height=\"20\" glyphWidth=\"20\" glyphHeight=\"20\"/>\
<item name=\"{s}_150.png\" scale=\"MediumDPI\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/>\
<item name=\"{s}_175.png\" scale=\"AboveMediumDPI\" width=\"28\" height=\"28\" glyphWidth=\"28\" glyphHeight=\"28\"/>\
<item name=\"{s}_200.png\" scale=\"HighDPI\" width=\"32\" height=\"32\" glyphWidth=\"32\" glyphHeight=\"32\"/>\
<item name=\"{s}_300.png\" scale=\"ExtraHighDPI\" width=\"48\" height=\"48\" glyphWidth=\"48\" glyphHeight=\"48\"/>\
<item name=\"{s}_400.png\" scale=\"UnltraHighDPI\" width=\"64\" height=\"64\" glyphWidth=\"64\" glyphHeight=\"64\"/>\
<item name=\"{s}.png\" scale=\"LowDPI\" iface=\"Version8_2\" width=\"16\" height=\"16\" glyphWidth=\"16\" glyphHeight=\"16\"/>\
<item name=\"{s}.png\" scale=\"LowDPI\" iface=\"Version8_2_OrdinaryApp\" width=\"16\" height=\"16\" glyphWidth=\"16\" glyphHeight=\"16\"/>\
<item name=\"{s}_old.png\" scale=\"LowDPI\" iface=\"Version8_0\" width=\"16\" height=\"16\" glyphWidth=\"16\" glyphHeight=\"16\"/>\
<item name=\"h.png\" scale=\"HighDPI\" iface=\"TaxiMobile\" mask=\"true\" width=\"32\" height=\"32\" glyphWidth=\"32\" glyphHeight=\"32\"/>\
<item name=\"l.png\" scale=\"LowDPI\" iface=\"TaxiMobile\" mask=\"true\" width=\"16\" height=\"16\" glyphWidth=\"16\" glyphHeight=\"16\"/>\
<item name=\"m.png\" scale=\"MediumDPI\" iface=\"TaxiMobile\" mask=\"true\" width=\"24\" height=\"24\" glyphWidth=\"24\" glyphHeight=\"24\"/>\
<item name=\"x.png\" scale=\"ExtraHighDPI\" iface=\"TaxiMobile\" mask=\"true\" width=\"48\" height=\"48\" glyphWidth=\"48\" glyphHeight=\"48\"/></manifest>"
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DocPicture {
    Posted,
    Unposted,
    MarkedUnposted,
    MarkedPosted,
    Written,
    WrittenMarked,
}

impl DocPicture {
    fn of_cols(
        row: &[(String, Value)],
        unpostable: bool,
        posted_col: &str,
        marked_col: &str,
    ) -> DocPicture {
        let posted = col(row, posted_col).is_some_and(|v| matches!(v, Value::Bool(true)));
        let marked = col(row, marked_col).is_some_and(|v| matches!(v, Value::Bool(true)));
        match (posted, marked) {
            (true, false) => DocPicture::Posted,
            (true, true) => DocPicture::MarkedPosted,
            (false, false) if unpostable => DocPicture::Written,
            (false, true) if unpostable => DocPicture::WrittenMarked,
            (false, false) => DocPicture::Unposted,
            (false, true) => DocPicture::MarkedUnposted,
        }
    }

    fn manifest(self) -> &'static str {
        match self {
            DocPicture::Posted => pictures_document(),
            DocPicture::Unposted => picture_document_unposted(),
            DocPicture::MarkedUnposted => picture_document_marked_unposted(),
            DocPicture::MarkedPosted => picture_document_marked_posted(),
            DocPicture::Written => picture_document_written(),
            DocPicture::WrittenMarked => picture_document_written_marked(),
        }
    }
}
picmnf!(pictures_info_register, ["v8res://basic/_trendFill.zip"]);
picmnf!(picture_info_register_inactive, ["v8res://basic/_trend.zip"]);
picmnf!(
    pictures_accumulation_register,
    ["v8res://basic/_plusGreen.zip"]
);
picmnf!(
    picture_accumulation_expense,
    ["v8res://basic/_minusRed.zip"]
);
picmnf!(
    picture_accumulation_receipt_inactive,
    ["v8res://basic/_plusGrey.zip"]
);
picmnf!(
    pictures_accumulation_turnovers,
    ["v8res://basic/_dotRed.zip"]
);
picmnf!(
    picture_accumulation_turnovers_inactive,
    ["v8res://basic/_dotGrey.zip"]
);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AccumPicture {
    PlusGreen,
    MinusRed,
    PlusGrey,
    DotRed,
    DotGrey,
}

impl AccumPicture {
    fn of(
        row: &[(String, Value)],
        balance: bool,
        active_col: &str,
        expense_col: &str,
    ) -> Option<Self> {
        let active = !matches!(col(row, active_col), Some(Value::Bool(false)));
        if balance {
            let expense = col(row, expense_col).is_some_and(|v| matches!(v, Value::Bool(true)));
            match (active, expense) {
                (true, false) => Some(Self::PlusGreen),
                (true, true) => Some(Self::MinusRed),
                (false, false) => Some(Self::PlusGrey),
                (false, true) => None,
            }
        } else if active {
            Some(Self::DotRed)
        } else {
            Some(Self::DotGrey)
        }
    }

    fn manifest(self) -> &'static str {
        match self {
            Self::PlusGreen => pictures_accumulation_register(),
            Self::MinusRed => picture_accumulation_expense(),
            Self::PlusGrey => picture_accumulation_receipt_inactive(),
            Self::DotRed => pictures_accumulation_turnovers(),
            Self::DotGrey => picture_accumulation_turnovers_inactive(),
        }
    }
}

fn balance_register(o: &MdObject) -> bool {
    matches!(o.prop("RegisterType"), Some(MdValue::Text(t)) if t == "Balance")
}

const NOT_APPLIED: &str = "сортировка и отбор этого списка пока не поддерживаются; закройте список и откройте его \
снова, чтобы вернуть строки";

const ROWS_NOT_SHOWN: &str =
    ", строки не показаны; закройте список и откройте его снова, чтобы вернуть строки";

const NO_SEARCH: &str = "поиск в этом списке пока не поддерживается; список сейчас пуст не потому, что ничего не найдено: \
закройте его и откройте снова, чтобы вернуть строки";

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn atom(a: Atom) -> BinNode {
    BinNode::Atom(a)
}

fn int(v: i128) -> BinNode {
    atom(Atom::int(v))
}

fn text(v: &str) -> BinNode {
    atom(Atom::str(v))
}

fn guid(v: &str) -> Result<BinNode, QueryError> {
    let g = brace::Guid::parse(v).ok_or_else(|| unobserved(format!("a uuid of a row: {v}")))?;
    Ok(atom(Atom::guid(g)))
}

#[derive(Debug, Clone)]
enum Cell {
    Ref {
        clsid: String,
    },
    AnyRef {
        clsids: Vec<String>,
    },
    Composite {
        clsids: Vec<String>,
    },
    Bool,
    Str,
    Num,
    Date,
    AccountType,
    AccountingRecordType,
    Type,
    TypeDesc,
    Uuid,
    Picture,
    DocType {
        clsids: Vec<String>,
    },
    InfoKey {
        clsid: String,
        dims: Vec<(String, Cell)>,
        period_col: String,
        recorder: Option<(Vec<String>, String)>,
    },
    AccumKey {
        clsid: String,
        recorders: Vec<String>,
        recorder_col: String,
        line_col: String,
    },
    Appearance {
        column: String,
    },
    GroupKey {
        group: String,
        name0: String,
        name1: String,
        cell: Box<Cell>,
    },
    Characteristic {
        multiple: bool,
        kind: String,
        clsids: Vec<String>,
        value: Option<Box<Cell>>,
    },
    CharAppearance {
        kind: Option<String>,
    },
}

#[derive(Debug, Clone)]
struct RowField {
    id: u32,
    en: String,
    ru: String,
    pattern: Vec<BinNode>,
    service: bool,
    column: Option<String>,
    cell: Cell,
}

#[derive(Default)]
struct Shape {
    user_filter: Vec<FilterNode>,
    compared: String,
    data_params: Vec<(String, Value)>,
    fields: Vec<RowField>,
    tables: Vec<(String, i128)>,
    part_attrs: Vec<(&'static str, String)>,
    period: Option<PeriodBounds>,
    period_col: Option<String>,
    request_namespaces: Vec<(String, String)>,
    key_column: Option<String>,
    hierarchical: bool,
    with_parent: bool,
    catalog: bool,
    select: Vec<(String, String)>,
    from: String,
    source: String,
    order: String,
    from_end: bool,
    by_page: bool,
    picture: bool,
    pictures: &'static str,
    normalize_keys: bool,
    main_field: String,
    manual: bool,
    own_columns: Vec<String>,
    unseen: Vec<String>,
    appearance: Vec<super::dlist::CellAppearance>,
    cas: std::cell::RefCell<Vec<usize>>,
    doc_pictures: std::cell::RefCell<Vec<DocPicture>>,
    doc_picture_base: i128,
    accum_pictures: std::cell::RefCell<Vec<AccumPicture>>,
    accum_balance: bool,
    info_subordinate: bool,
    info_pictures: std::cell::RefCell<Vec<bool>>,
    coa_pictures: std::cell::RefCell<Vec<CoaPicture>>,
    accnt_pictures: std::cell::RefCell<Vec<AccntPicture>>,
    accnt_corr: bool,
    task_pictures: std::cell::RefCell<Vec<TaskPicture>>,
    process_pictures: std::cell::RefCell<Vec<ProcessPicture>>,
    executed_col: String,
    state_cols: (String, String),
    journal_doc_clsids: Vec<String>,
    journal_unpostable_clsids: Vec<String>,
    posted_col: String,
    marked_col: String,
    active_col: String,
    expense_col: String,
    own_allowed: bool,
    predefined_picture: bool,
    group_parent: Option<String>,
    unpostable: bool,
    on_get: Option<Rc<OnGet>>,
    char_appearance: bool,
    chars: Vec<super::dlist::CharColumn>,
    char_values: std::cell::RefCell<HashMap<(String, String), Vec<Value>>>,
    char_read: std::cell::RefCell<std::collections::HashSet<String>>,
    char_cas: std::cell::RefCell<Vec<String>>,
}

impl Shape {
    fn items_hierarchy(&self) -> bool {
        self.catalog && self.hierarchical && !self.part_attrs.iter().any(|(a, _)| *a == "folder")
    }
}

pub(crate) struct OnGet {
    pub(crate) form: Rc<crate::form::ServerFormObject>,
    pub(crate) instance: Option<bsl_vm::ModuleInstanceRef>,
    pub(crate) handler: String,
    pub(crate) item: String,
    pub(crate) settings: Value,
    pub(crate) columns: Vec<(String, md_model::TypeDescription)>,
    pub(crate) key: String,
}

impl OnGet {
    fn run(&self, ex: &mut Execution, rows: &mut [Row]) -> Result<(), QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        let mut given = Vec::with_capacity(rows.len());
        for r in rows.iter() {
            let key = col(&r.cells, &self.key).cloned().unwrap_or_default();
            let mut fields = Vec::with_capacity(self.columns.len());
            for (c, ty) in &self.columns {
                let v = col(&r.cells, c).cloned().unwrap_or_default();
                let v = match (&v, ty.types.as_slice()) {
                    (Value::Null, [t]) if t.name.to_string() == "xs:decimal" => Value::from(0i64),
                    (Value::Null, [t]) if t.name.to_string() == "xs:string" => Value::from(""),
                    (Value::Null, [t]) if t.name.to_string() == "xs:boolean" => Value::Bool(false),
                    (Value::Null, _) => {
                        return Err(unobserved(format!(
                            "the value Null of the column {c} given to the event OnGetDataAtServer"
                        )));
                    }
                    _ => v,
                };
                fields.push((c.clone(), v));
            }
            given.push((key, fields));
        }
        let rows_obj = crate::dlist_rows::RowsObject::new(given);
        let args = vec![
            Value::from(self.item.as_str()),
            self.settings.clone(),
            Value::Object(rows_obj.clone() as bsl_vm::ObjRef),
        ];
        let places: Vec<bsl_vm::Place> = args.into_iter().map(bsl_vm::Place::temp).collect();
        let mut call_args: Vec<Arg> = places.iter().cloned().map(Arg::Place).collect();
        match &self.instance {
            Some(inst) => {
                let before = self.form.set_running(Some(inst.clone()));
                let r = ex.call(inst, &self.handler, &mut call_args);
                self.form.set_running(before);
                r.map_err(code)?;
            }
            None => {
                return Err(unobserved(
                    "the event OnGetDataAtServer of a form without the instance of its module",
                ));
            }
        }
        for (r, fields) in rows.iter_mut().zip(rows_obj.fields()) {
            for (c, v) in fields {
                let date_only = self.columns.iter().any(|(n, t)| {
                    *n == c
                        && t.types.len() == 1
                        && t.types[0].name.to_string() == "xs:dateTime"
                        && t.date == Some(md_model::DateFractions::Date)
                });
                let v = if date_only && matches!(v, Value::Date(_)) {
                    ex.call_global("НачалоДня", &mut [Arg::Val(v)])
                        .map_err(code)?
                } else {
                    v
                };
                if let Some(cell) = r.cells.iter_mut().find(|(a, _)| *a == c) {
                    cell.1 = v;
                }
            }
        }
        Ok(())
    }
}

fn with_defined_types(
    cfg: &Configuration,
    td: &md_model::TypeDescription,
) -> Option<md_model::TypeDescription> {
    let names: Vec<String> = td.types.iter().map(|t| t.name.to_string()).collect();
    if !names.iter().any(|n| n.starts_with("cfg:DefinedType."))
        || names.iter().any(|n| n.starts_with("cfg:Characteristic."))
    {
        return None;
    }
    Some(cfg.expand_type(td))
}

fn ref_set_clsids(cfg: &Configuration, local: &str) -> Option<Vec<String>> {
    let kind_cat = match local {
        "AnyRef" => None,
        "CatalogRef" => Some((MdKind::Catalog, "Ref")),
        "DocumentRef" => Some((MdKind::Document, "Ref")),
        "EnumRef" => Some((MdKind::Enum, "Ref")),
        "ChartOfCharacteristicTypesRef" => Some((MdKind::ChartOfCharacteristicTypes, "Ref")),
        "ChartOfAccountsRef" => Some((MdKind::ChartOfAccounts, "Ref")),
        "ChartOfCalculationTypesRef" => Some((MdKind::ChartOfCalculationTypes, "Ref")),
        "ExchangePlanRef" => Some((MdKind::ExchangePlan, "Ref")),
        "BusinessProcessRef" => Some((MdKind::BusinessProcess, "Ref")),
        "BusinessProcessRoutePointRef" => Some((MdKind::BusinessProcess, "RoutePointRef")),
        "TaskRef" => Some((MdKind::Task, "Ref")),
        _ => return None,
    };
    Some(match kind_cat {
        None => cfg
            .objects
            .iter()
            .filter_map(|o| generated(o, "Ref"))
            .collect(),
        Some((mk, cat)) => cfg
            .objects
            .iter()
            .filter(|o| o.kind == mk)
            .filter_map(|o| generated(o, cat))
            .collect(),
    })
}

fn ref_set_class(local: &str) -> Option<&'static str> {
    Some(match local {
        "AnyRef" | "AnyIBRef" => CLSID_ANY_REF,
        "CatalogRef" => "e61ef7b8-f3e1-4f4b-8ac7-676e90524997",
        "DocumentRef" => "38bfd075-3e63-4aaa-a93e-94521380d579",
        "EnumRef" => "474c3bf6-08b5-4ddc-a2ad-989cedf11583",
        "ChartOfCharacteristicTypesRef" => "99892482-ed55-4fb5-a7f7-20888820a758",
        "ExchangePlanRef" => "0a52f9de-73ea-4507-81e8-66217bead73a",
        "ChartOfAccountsRef" => "ac606d60-0209-4159-8e4c-794bc091ce38",
        "ChartOfCalculationTypesRef" => "593cd424-0877-470d-91f9-b90a982059b4",
        "BusinessProcessRef" => "214fa4d8-6ba4-4748-a5e1-6332b5887780",
        "BusinessProcessRoutePointRef" => "11e5f865-1501-40c6-b4d4-022095a296a5",
        "TaskRef" => "6291e9b3-8df5-44e1-b6b2-d9fe008016c0",
        _ => return None,
    })
}

fn defined_type_class(cfg: &Configuration, name: &str) -> Option<String> {
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::DefinedType && o.name == name)?;
    generated(o, "DefinedType")
}

fn pattern_entry_class(n: &BinNode) -> Option<String> {
    let BinNode::List(items) = n else {
        return None;
    };
    let code = match items.first() {
        Some(BinNode::Atom(a)) => a.as_int()?,
        _ => return None,
    };
    let fixed = match code {
        CODE_BOOL => CLSID_BOOL,
        CODE_STR => CLSID_STRING,
        CODE_NUM => CLSID_NUMBER,
        CODE_DATE => CLSID_DATE,
        CODE_BINARY => CLSID_BINARY,
        CODE_TYPE => CLSID_TYPE,
        CODE_NULL => CLSID_NULL,
        CODE_REF => {
            return match items.get(1) {
                Some(BinNode::Atom(a)) => a.as_guid().map(|g| g.to_string().to_lowercase()),
                _ => None,
            };
        }
        _ => return None,
    };
    Some(fixed.to_string())
}

fn pattern_of_type(
    cfg: &Configuration,
    td: &md_model::TypeDescription,
) -> Result<Vec<BinNode>, QueryError> {
    let mut out = Vec::new();
    let mut sets = false;
    for t in &td.types {
        let name = t.name.to_string();
        let set =
            match name.strip_prefix("cfg:") {
                Some(local) => match local.strip_prefix("DefinedType.") {
                    Some(n) => Some(defined_type_class(cfg, n).ok_or_else(|| {
                        unobserved(format!("the type {name} of a field of a list"))
                    })?),
                    None => ref_set_class(local).map(str::to_string),
                },
                None => None,
            };
        if let Some(class) = set {
            out.push(BinNode::List(vec![int(CODE_REF), guid(&class)?]));
            sets = true;
            continue;
        }
        let p = match name.as_str() {
            "xs:boolean" => vec![int(CODE_BOOL)],
            "xs:string" => {
                let q = td
                    .string
                    .ok_or_else(|| unobserved("a string field without qualifiers"))?;
                if q.length == 0 {
                    vec![int(CODE_STR)]
                } else {
                    vec![
                        int(CODE_STR),
                        int(i128::from(q.length)),
                        int(i128::from(!q.fixed)),
                    ]
                }
            }
            "xs:decimal" => {
                let q = td
                    .number
                    .ok_or_else(|| unobserved("a number field without qualifiers"))?;
                if q.digits == 0 {
                    vec![int(CODE_NUM)]
                } else {
                    vec![
                        int(CODE_NUM),
                        int(i128::from(q.digits)),
                        int(i128::from(q.fraction)),
                        int(i128::from(q.nonnegative)),
                    ]
                }
            }
            "xs:dateTime" => match td.date {
                Some(md_model::DateFractions::DateTime) | None => vec![int(CODE_DATE)],
                Some(md_model::DateFractions::Date) => vec![int(CODE_DATE), int(CODE_DATE)],
                Some(md_model::DateFractions::Time) => vec![int(CODE_DATE), int(b'T' as i128)],
            },
            "xs:base64Binary" => match td.binary {
                Some(q) if q.length != 0 => vec![
                    int(CODE_BINARY),
                    int(i128::from(q.length)),
                    int(i128::from(!q.fixed)),
                ],
                _ => vec![int(CODE_BINARY)],
            },
            "v8:Type" => vec![int(CODE_TYPE)],
            "v8:Null" => vec![int(CODE_NULL)],
            n if n.starts_with("cfg:") => {
                let clsid = ref_clsid(cfg, &n[4..])
                    .ok_or_else(|| unobserved(format!("the type {n} of a field of a list")))?;
                vec![int(CODE_REF), guid(&clsid)?]
            }
            "v8:TypeDescription" => vec![int(CODE_REF), guid(TYPE_DESCRIPTION)?],
            _ if platform_type_clsid(t.name.namespace_uri(), t.name.local.as_str()).is_some() => {
                let clsid = platform_type_clsid(t.name.namespace_uri(), t.name.local.as_str())
                    .unwrap_or_default();
                vec![int(CODE_REF), guid(clsid)?]
            }
            n => return Err(unobserved(format!("the type {n} of a field of a list"))),
        };
        out.push(BinNode::List(p));
    }
    if sets {
        let mut keyed = Vec::with_capacity(out.len());
        for n in out {
            let key = pattern_entry_class(&n)
                .ok_or_else(|| unobserved("an entry of a pattern of a list without its class"))?;
            keyed.push((key, n));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        keyed.dedup_by(|a, b| a.0 == b.0);
        out = keyed.into_iter().map(|(_, n)| n).collect();
    }
    Ok(out)
}

fn platform_type_clsid(uri: &str, local: &str) -> Option<&'static str> {
    Some(match (uri, local) {
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "UUID") => CLSID_UUID,
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "ValueStorage") => {
            CLSID_VALUE_STORAGE
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "Array") => CLSID_ARRAY,
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "FixedArray") => {
            CLSID_FIXED_ARRAY
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "Structure") => CLSID_STRUCTURE,
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "FixedStructure") => {
            CLSID_FIXED_STRUCTURE
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "Map") => CLSID_MAP,
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "FixedMap") => CLSID_FIXED_MAP,
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "ValueListType") => {
            CLSID_VALUE_LIST
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "ValueTable") => {
            CLSID_VALUE_TABLE
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "ValueTree") => CLSID_VALUE_TREE,
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "StandardPeriod") => {
            CLSID_STANDARD_PERIOD
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "StandardBeginningDate") => {
            CLSID_STANDARD_BEGINNING_DATE
        }
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "ObjectVersion") => {
            CLSID_OBJECT_VERSION
        }
        ("http://v8.1c.ru/8.1/data/enterprise", "PointOfTime") => CLSID_POINT_OF_TIME,
        ("http://v8.1c.ru/8.1/data/enterprise", "PointOfTimeWithPeriodAdjustment") => {
            CLSID_POINT_OF_TIME_ADJ
        }
        ("http://v8.1c.ru/8.1/data/enterprise", "Bound") => CLSID_BOUND,
        ("http://v8.1c.ru/8.1/data/enterprise", "AnyRef" | "AnyIBRef") => CLSID_ANY_REF,
        ("http://v8.1c.ru/8.1/data/enterprise/accounts", "AccountType") => CLSID_ACCOUNT_TYPE,
        ("http://v8.1c.ru/8.1/data/enterprise", "AccountingRecordType") => {
            CLSID_ACCOUNTING_RECORD_TYPE
        }
        _ => return None,
    })
}

fn ref_clsid(cfg: &Configuration, type_name: &str) -> Option<String> {
    let (kind, name) = type_name.split_once('.')?;
    let (mk, cat) = match kind {
        "CatalogRef" => (MdKind::Catalog, "Ref"),
        "DocumentRef" => (MdKind::Document, "Ref"),
        "EnumRef" => (MdKind::Enum, "Ref"),
        "ChartOfCharacteristicTypesRef" => (MdKind::ChartOfCharacteristicTypes, "Ref"),
        "ChartOfAccountsRef" => (MdKind::ChartOfAccounts, "Ref"),
        "ChartOfCalculationTypesRef" => (MdKind::ChartOfCalculationTypes, "Ref"),
        "ExchangePlanRef" => (MdKind::ExchangePlan, "Ref"),
        "BusinessProcessRef" => (MdKind::BusinessProcess, "Ref"),
        "BusinessProcessRoutePointRef" => (MdKind::BusinessProcess, "RoutePointRef"),
        "TaskRef" => (MdKind::Task, "Ref"),
        "Characteristic" => (MdKind::ChartOfCharacteristicTypes, "Characteristic"),
        _ => return None,
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == mk && o.name == name)?;
    generated(o, cat)
}

fn cell_of_type(cfg: &Configuration, td: &md_model::TypeDescription) -> Result<Cell, QueryError> {
    if let [t] = td.types.as_slice()
        && let Some(chart) = t.name.to_string().strip_prefix("cfg:Characteristic.")
    {
        let o = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.name == chart)
            .ok_or_else(|| unobserved(format!("no chart of characteristic types {chart}")))?;
        let Some(MdValue::Type(types)) = o.prop("Type") else {
            return Err(unobserved(format!("the types of the values of {chart}")));
        };
        return composite_cell(cfg, types);
    }
    if let Some(expanded) = with_defined_types(cfg, td) {
        return cell_of_type(cfg, &expanded);
    }
    if td.types.len() != 1 {
        return composite_cell(cfg, td);
    }
    single_cell(cfg, td)
}

fn composite_cell(cfg: &Configuration, td: &md_model::TypeDescription) -> Result<Cell, QueryError> {
    {
        let mut clsids = Vec::new();
        for t in &td.types {
            let n = t.name.to_string();
            match n.as_str() {
                "xs:boolean" | "xs:string" | "xs:decimal" | "xs:dateTime" | "v8:Type"
                | "v8:Null" | "v8:UUID" | "v8:ValueStorage" => {}
                n if n.starts_with("cfg:") && !n[4..].contains('.') => {
                    clsids.extend(
                        ref_set_clsids(cfg, &n[4..]).ok_or_else(|| {
                            unobserved(format!("the type {n} of a field of a list"))
                        })?,
                    );
                }
                n if n.starts_with("cfg:") => {
                    clsids.push(
                        ref_clsid(cfg, &n[4..])
                            .ok_or_else(|| unobserved(format!("the type {n}")))?,
                    );
                }
                n => return Err(unobserved(format!("the type {n} of a field of a list"))),
            }
        }
        Ok(Cell::Composite { clsids })
    }
}

fn single_cell(cfg: &Configuration, td: &md_model::TypeDescription) -> Result<Cell, QueryError> {
    let n = td
        .types
        .first()
        .map(|t| t.name.to_string())
        .unwrap_or_default();
    Ok(match n.as_str() {
        "xs:boolean" => Cell::Bool,
        "xs:string" => Cell::Str,
        "xs:decimal" => Cell::Num,
        "xs:dateTime" => Cell::Date,
        "v8:Type" => Cell::Type,
        "v8:UUID" => Cell::Uuid,
        n if n.starts_with("cfg:") && !n.contains('.') => composite_cell(cfg, td)?,
        n if n.starts_with("cfg:") => Cell::Ref {
            clsid: ref_clsid(cfg, &n[4..]).ok_or_else(|| unobserved(format!("the type {n}")))?,
        },
        "v8:TypeDescription" => Cell::TypeDesc,
        _ if td
            .types
            .first()
            .is_some_and(|t| t.name.local == "AccountType") =>
        {
            Cell::AccountType
        }
        _ if td
            .types
            .first()
            .is_some_and(|t| t.name.local == "AccountingRecordType") =>
        {
            Cell::AccountingRecordType
        }
        n => return Err(unobserved(format!("the type {n} of a field of a list"))),
    })
}

fn child_type<'a>(o: &'a MdObject, name: &str) -> Option<&'a md_model::TypeDescription> {
    let c = o.children.iter().find(|c| {
        matches!(
            c.tag,
            ChildTag::Attribute
                | ChildTag::AddressingAttribute
                | ChildTag::Dimension
                | ChildTag::Resource
        ) && c.name == name
    })?;
    match c.props.iter().find(|p| p.name == "Type").map(|p| &p.value) {
        Some(MdValue::Type(t)) => Some(t),
        _ => None,
    }
}

fn string_pattern(len: u32) -> Vec<BinNode> {
    vec![BinNode::List(vec![
        int(CODE_STR),
        int(i128::from(len)),
        int(1),
    ])]
}

fn doc_num_source<'a>(cfg: &'a Configuration, doc: &'a MdObject) -> &'a MdObject {
    let md_ref = match doc.prop("Numerator") {
        Some(MdValue::Ref(r)) => Some(r),
        Some(MdValue::RefList(l)) => l.first(),
        _ => None,
    };
    if let Some(r) = md_ref {
        let name = r.name.strip_prefix("DocumentNumerator.").unwrap_or(&r.name);
        if let Some(n) = cfg.objects.iter().find(|o| {
            o.kind == MdKind::DocumentNumerator
                && (r.id.is_some_and(|u| u == o.id)
                    || (!name.is_empty() && o.name.eq_ignore_ascii_case(name)))
        }) {
            return n;
        }
    }
    doc
}

fn doc_num_spec(cfg: &Configuration, doc: &MdObject) -> (u32, bool, bool) {
    let src = doc_num_source(cfg, doc);
    let len = text_prop(src, "NumberLength")
        .and_then(|t| t.parse::<u32>().ok())
        .unwrap_or(9);
    let is_number = text_prop(src, "NumberType") == Some("Number");
    let varying = len == 0 || text_prop(src, "NumberAllowedLength") != Some("Fixed");
    (len, is_number, varying)
}

fn code_field(o: &MdObject) -> (Vec<BinNode>, Cell) {
    let length = num_prop(o, "CodeLength");
    if text_prop(o, "CodeType") == Some("Number") {
        let digits = vec![int(CODE_NUM), int(i128::from(length)), int(0), int(1)];
        return (vec![BinNode::List(digits)], Cell::Num);
    }
    (string_pattern(length), Cell::Str)
}

fn doc_number_field(cfg: &Configuration, doc: &MdObject) -> Option<(Vec<BinNode>, Cell)> {
    let (len, is_number, varying) = doc_num_spec(cfg, doc);
    if len == 0 {
        return None;
    }
    if is_number {
        Some((
            vec![BinNode::List(vec![
                int(CODE_NUM),
                int(i128::from(len)),
                int(0),
                int(1),
            ])],
            Cell::Num,
        ))
    } else {
        Some((
            vec![BinNode::List(vec![
                int(CODE_STR),
                int(i128::from(len)),
                int(i128::from(varying)),
            ])],
            Cell::Str,
        ))
    }
}

fn journal_number_field(cfg: &Configuration, docs: &[&MdObject]) -> Option<(Vec<BinNode>, Cell)> {
    if docs.is_empty() {
        return None;
    }
    let mut has_str = false;
    let mut has_num = false;
    let mut has_zero = false;
    let mut str_varying = false;
    let mut max_str = 0u32;
    let mut max_num = 0u32;
    for d in docs {
        let (len, is_number, varying) = doc_num_spec(cfg, d);
        if len == 0 {
            has_zero = true;
        } else if is_number {
            has_num = true;
            max_num = max_num.max(len);
        } else {
            has_str = true;
            max_str = max_str.max(len);
            if varying {
                str_varying = true;
            }
        }
    }
    if !has_str && !has_num {
        return None;
    }
    let mut pattern = Vec::new();
    if has_str {
        pattern.push(BinNode::List(vec![
            int(CODE_STR),
            int(i128::from(max_str)),
            int(i128::from(str_varying || max_str == 0)),
        ]));
    }
    if has_zero {
        pattern.push(BinNode::List(vec![int(CODE_NULL)]));
    }
    if has_num {
        pattern.push(BinNode::List(vec![
            int(CODE_NUM),
            int(i128::from(max_num)),
            int(0),
            int(1),
        ]));
    }
    let cell = if has_str && !has_num && !has_zero {
        Cell::Str
    } else if has_num && !has_str && !has_zero {
        Cell::Num
    } else {
        Cell::Composite { clsids: Vec::new() }
    };
    Some((pattern, cell))
}

fn simple(code: i128) -> Vec<BinNode> {
    vec![BinNode::List(vec![int(code)])]
}

fn owner_clsids(cfg: &Configuration, o: &MdObject) -> Result<Vec<String>, QueryError> {
    let mut owners: Vec<String> = match o.prop("Owners") {
        Some(MdValue::RefList(l)) if o.kind == MdKind::Catalog => l
            .iter()
            .map(|r| {
                let name = r
                    .name
                    .replacen(
                        "ChartOfCharacteristicTypes.",
                        "ChartOfCharacteristicTypesRef.",
                        1,
                    )
                    .replacen("Catalog.", "CatalogRef.", 1);
                ref_clsid(cfg, &name)
                    .ok_or_else(|| unobserved(format!("the owner {} of a catalog", r.name)))
            })
            .collect::<Result<_, _>>()?,
        _ => Vec::new(),
    };
    owners.sort_by_key(|c| c.to_ascii_lowercase());
    Ok(owners)
}

fn ref_pattern(clsid: &str) -> Result<Vec<BinNode>, QueryError> {
    Ok(vec![BinNode::List(vec![int(CODE_REF), guid(clsid)?])])
}

fn own_field(cfg: &Configuration, t: &MainTable, f: &ListField) -> Result<RowField, QueryError> {
    let o = t.object;
    if o.kind == MdKind::ChartOfAccounts
        && o.children
            .iter()
            .any(|c| c.tag == ChildTag::AccountingFlag && c.name == f.ru)
    {
        return Ok(RowField {
            id: f.id,
            en: f.ru.clone(),
            ru: f.ru.clone(),
            pattern: simple(CODE_BOOL),
            service: false,
            column: Some(f.ru.clone()),
            cell: Cell::Bool,
        });
    }
    if o.kind == MdKind::AccountingRegister {
        let corr = matches!(o.prop("Correspondence"), Some(MdValue::Bool(true)));
        let child = o.children.iter().find(|c| {
            if !matches!(
                c.tag,
                ChildTag::Dimension | ChildTag::Resource | ChildTag::Attribute
            ) {
                return false;
            }
            if c.name == f.ru {
                return true;
            }
            if corr
                && matches!(c.tag, ChildTag::Dimension | ChildTag::Resource)
                && !matches!(c.prop("Balance"), Some(MdValue::Bool(true)))
            {
                return f.ru.strip_suffix("Дт") == Some(c.name.as_str())
                    || f.ru.strip_suffix("Кт") == Some(c.name.as_str());
            }
            false
        });
        if let Some(child) = child
            && let Some(td) = child.type_desc()
        {
            let has_flag = matches!(
                child.prop("AccountingFlag"),
                Some(MdValue::Ref(r)) if r.id.is_some() || !r.name.is_empty()
            ) && matches!(child.tag, ChildTag::Dimension | ChildTag::Resource);
            let mut pattern = pattern_of_type(cfg, td)?;
            let cell = if has_flag {
                if !pattern
                    .iter()
                    .any(|n| *n == BinNode::List(vec![int(CODE_NULL)]))
                {
                    pattern.push(BinNode::List(vec![int(CODE_NULL)]));
                }
                composite_cell(cfg, td)?
            } else {
                cell_of_type(cfg, td)?
            };
            return Ok(RowField {
                id: f.id,
                en: f.ru.clone(),
                ru: f.ru.clone(),
                pattern,
                service: false,
                column: Some(f.ru.clone()),
                cell,
            });
        }
    }
    let owned_td;
    let td = if let Some((_, ty)) = t
        .computed
        .iter()
        .chain(t.own_types.iter())
        .find(|(n, _)| *n == f.ru)
    {
        ty
    } else if o.kind == MdKind::DocumentJournal {
        owned_td = super::dlist::journal_column_type(cfg, o, &f.ru)
            .ok_or_else(|| unobserved(format!("the type of the journal column {}", f.ru)))?;
        &owned_td
    } else {
        child_type(o, &f.ru)
            .or_else(|| {
                super::generated::catalog_common_attr(cfg, o, &f.ru)
                    .and_then(super::generated::md_type_desc)
            })
            .ok_or_else(|| unobserved(format!("the type of the field {}", f.ru)))?
    };
    Ok(RowField {
        id: f.id,
        en: f.ru.clone(),
        ru: f.ru.clone(),
        pattern: pattern_of_type(cfg, td)?,
        service: false,
        column: Some(f.ru.clone()),
        cell: cell_of_type(cfg, td)?,
    })
}

fn service(
    en: &str,
    ru: &str,
    pattern: Vec<BinNode>,
    column: Option<&str>,
    cell: Cell,
) -> RowField {
    RowField {
        id: 0,
        en: en.into(),
        ru: ru.into(),
        pattern,
        service: true,
        column: column.map(str::to_string),
        cell,
    }
}

fn shown(en: &str, ru: &str, f: &ListField, pattern: Vec<BinNode>, cell: Cell) -> RowField {
    RowField {
        id: f.id,
        en: en.into(),
        ru: ru.into(),
        pattern,
        service: false,
        column: Some(ru.to_string()),
        cell,
    }
}

pub(crate) fn first_row_picture(folders: bool) -> String {
    let all = if folders {
        pictures_catalog()
    } else {
        pictures_catalog_items()
    };
    let Some(a) = all.find("<manifest>") else {
        return String::new();
    };
    let Some(b) = all[a..].find("</manifest>") else {
        return String::new();
    };
    all[a + "<manifest>".len()..a + b].to_string()
}

pub(crate) fn row_picture_path(form_text: &str, list: &str) -> Option<String> {
    let doc = xml_tree::parse(form_text).ok()?;
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Table")
        .filter(|n| {
            n.children()
                .any(|c| c.tag_name().name() == "DataPath" && c.text().map(str::trim) == Some(list))
        })
        .find_map(|n| {
            n.children().find_map(|c| {
                (c.tag_name().name() == "RowPictureDataPath")
                    .then(|| c.text().map(str::trim))
                    .flatten()
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
            })
        })
}

pub(crate) fn has_row_picture(form_text: &str, list: &str) -> bool {
    row_picture_path(form_text, list)
        .is_some_and(|t| t.ends_with(".DefaultPicture") || t.ends_with(".СтандартнаяКартинка"))
}

#[allow(clippy::too_many_arguments)]
fn shape(
    cfg: &Configuration,
    t: &MainTable,
    all_used: &[ListField],
    hidden: &[u32],
    chars: &[super::dlist::CharColumn],
    picture: bool,
    appearance: &[super::dlist::CellAppearance],
    flat: bool,
) -> Result<Shape, QueryError> {
    let with_parent = t.hierarchical && !flat;
    let shown_used: Vec<ListField> = all_used
        .iter()
        .filter(|f| !hidden.contains(&f.id))
        .cloned()
        .collect();
    let used: &[ListField] = &shown_used;
    let o = t.object;
    let key_clsid = t.key_type.clone();
    let mut fields: Vec<RowField> = Vec::new();
    let is_used = |en: &str| used.iter().find(|f| f.en == Some(en));
    let mut ordered: Vec<&ListField> = used.iter().collect();
    if o.kind != MdKind::InformationRegister {
        ordered.sort_by_key(|f| {
            (
                f.en.is_none(),
                f.always,
                bsl_prim::fold_name(&f.ru).replace('ё', "е"),
            )
        });
    }
    let (ref_chars, via_chars): (
        Vec<&super::dlist::CharColumn>,
        Vec<&super::dlist::CharColumn>,
    ) = chars.iter().partition(|c| c.via.is_none());
    if !ref_chars.is_empty() && o.kind != MdKind::Catalog {
        return Err(unobserved(
            "a characteristic column in a list other than of a catalog",
        ));
    }
    if !via_chars.is_empty() && o.kind == MdKind::InformationRegister {
        return Err(unobserved(
            "a characteristic of a column in a list of an information register",
        ));
    }
    let char_field = |c: &super::dlist::CharColumn| -> Result<RowField, QueryError> {
        let (pattern, value) = match (&c.via, &c.td) {
            (Some(_), Some(td)) if !c.multiple => (
                pattern_of_type(cfg, td)?,
                Some(Box::new(cell_of_type(cfg, td)?)),
            ),
            (Some(_), None) => {
                return Err(unobserved(format!(
                    "the type of the values of the characteristic {}",
                    c.kind
                )));
            }
            _ => (Vec::new(), None),
        };
        Ok(RowField {
            id: c.id,
            en: c.en(),
            ru: c.ru(),
            pattern,
            service: false,
            column: None,
            cell: Cell::Characteristic {
                multiple: c.multiple,
                kind: c.kind.to_lowercase(),
                clsids: c
                    .types
                    .iter()
                    .filter_map(|t| ref_clsid(cfg, t.strip_prefix("cfg:").unwrap_or(t)))
                    .collect(),
                value,
            },
        })
    };
    let mut via_fields: Vec<(String, RowField)> = Vec::new();
    for c in &via_chars {
        via_fields.push((
            bsl_prim::fold_name(&c.en()).replace('ё', "е"),
            char_field(c)?,
        ));
    }
    via_fields.sort_by(|a, b| a.0.cmp(&b.0));
    let mut ref_fields = Vec::new();
    for c in &ref_chars {
        ref_fields.push(char_field(c)?);
    }
    let char_fields = |fields: &mut Vec<RowField>| {
        fields.extend(ref_fields.iter().cloned());
    };
    let rest = |fields: &mut Vec<RowField>, skip: &[&str]| -> Result<(), QueryError> {
        let mut pending = via_fields.iter().peekable();
        for f in ordered.iter().copied() {
            if f.en.is_some_and(|e| skip.contains(&e) || e == "Ref") {
                continue;
            }
            if fields.iter().any(|x| {
                x.column
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&f.ru) || c == f.ru)
            }) {
                continue;
            }
            if f.en.is_some() {
                return Err(unobserved(format!(
                    "the rows of a list showing the field {}",
                    f.ru
                )));
            }
            let key = bsl_prim::fold_name(&f.ru).replace('ё', "е");
            while let Some((k, c)) = pending.peek() {
                if f.always || *k < key {
                    fields.push(c.clone());
                    pending.next();
                } else {
                    break;
                }
            }
            fields.push(own_field(cfg, t, f)?);
        }
        fields.extend(pending.map(|(_, c)| c.clone()));
        Ok(())
    };
    let pic = || {
        service(
            "StandardRowPicture",
            "СтандартнаяКартинкаСтроки",
            simple(CODE_NUM),
            None,
            Cell::Picture,
        )
    };
    let (part_attrs, key_column, catalog, from_end, pictures, normalize, main_field, order);
    let mut period_col_name: Option<String> = None;
    let mut by_page = false;
    let mut extra_select: Vec<(String, String)> = Vec::new();
    let mut journal_doc_clsids: Vec<String> = Vec::new();
    let mut journal_unpostable_clsids: Vec<String> = Vec::new();
    let mut info_subordinate = false;
    let mut accum_balance = false;
    let mut accnt_corr = false;
    let mut accnt_has_rt = false;
    let mut posted_col = "Проведен".to_string();
    let mut marked_col = "ПометкаУдаления".to_string();
    let mut active_col = "Активность".to_string();
    let executed_col = "Выполнена".to_string();
    let state_cols = (t.own.as_ref())
        .and_then(|m| m.state_cols.clone())
        .unwrap_or_else(process_state);
    let expense_col = "ВидДвиженияРасход".to_string();
    let mut accum_rt_col = "ВидДвижения".to_string();
    let own = t.own.as_ref();
    let is_role_used =
        |std_en: &str, role: Option<&super::dlist::OwnRoleField>| -> Option<&ListField> {
            if let Some(r) = role {
                used.iter().find(|f| f.ru == r.col || f.en == Some(std_en))
            } else {
                is_used(std_en)
            }
        };
    let owners = owner_clsids(cfg, o)?;
    if matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCharacteristicTypes) {
        fields.push(service(
            "Ref",
            "Ссылка",
            ref_pattern(&key_clsid)?,
            Some("Ссылка"),
            Cell::Ref {
                clsid: key_clsid.clone(),
            },
        ));
        fields.push(service(
            "DeletionMark",
            "ПометкаУдаления",
            simple(CODE_BOOL),
            Some("ПометкаУдаления"),
            Cell::Bool,
        ));
        if !owners.is_empty() {
            fields.push(service(
                "Owner",
                "Владелец",
                owners
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?,
                Some("Владелец"),
                Cell::AnyRef {
                    clsids: owners.clone(),
                },
            ));
        }
    }
    match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes if !t.hierarchical => {
            if let Some(f) = is_used("Description") {
                fields.push(shown(
                    "Description",
                    "Наименование",
                    f,
                    string_pattern(num_prop(o, "DescriptionLength")),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("Code") {
                let (pattern, cell) = code_field(o);
                fields.push(shown("Code", "Код", f, pattern, cell));
                let n = fields.len();
                if text_prop(o, "DefaultPresentation") == Some("AsCode")
                    && is_used("Description").is_some()
                {
                    fields.swap(n - 2, n - 1);
                }
            }
            if o.kind == MdKind::ChartOfCharacteristicTypes
                && let Some(f) = is_used("ValueType")
            {
                fields.push(shown(
                    "ValueType",
                    "ТипЗначения",
                    f,
                    ref_pattern(TYPE_DESCRIPTION)?,
                    Cell::TypeDesc,
                ));
            }
            if o.kind == MdKind::Catalog {
                if let Some(f) = is_used("Predefined") {
                    fields.push(shown(
                        "Predefined",
                        "Предопределенный",
                        f,
                        simple(CODE_BOOL),
                        Cell::Bool,
                    ));
                }
                if let Some(f) = is_used("PredefinedDataName") {
                    fields.push(shown(
                        "PredefinedDataName",
                        "ИмяПредопределенныхДанных",
                        f,
                        string_pattern(256),
                        Cell::Str,
                    ));
                }
            }
            let skip: &[&str] = if owners.is_empty() {
                &[
                    "Description",
                    "Code",
                    "ValueType",
                    "DeletionMark",
                    "Predefined",
                    "PredefinedDataName",
                ]
            } else {
                &[
                    "Description",
                    "Code",
                    "Owner",
                    "ValueType",
                    "DeletionMark",
                    "Predefined",
                    "PredefinedDataName",
                ]
            };
            char_fields(&mut fields);
            rest(&mut fields, skip)?;
            let first_order = t.order;
            main_field = if !first_order.is_empty() && num_prop(o, "DescriptionLength") > 0 {
                first_order.to_string()
            } else {
                String::new()
            };
            let mut a = vec![("key", "Ссылка".to_string())];
            if !owners.is_empty() {
                a.push(("owner", "Владелец".to_string()));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = true;
            from_end = false;
            pictures = pictures_catalog_items();
            normalize = false;
            order = if first_order.is_empty() {
                "Т.Ссылка".to_string()
            } else {
                format!("Т.{first_order}, Т.Ссылка")
            };
        }
        MdKind::Catalog => {
            let items_hierarchy = text_prop(o, "HierarchyType") == Some("HierarchyOfItems");
            if with_parent {
                fields.push(service(
                    "Parent",
                    "Родитель",
                    ref_pattern(&key_clsid)?,
                    Some("Родитель"),
                    Cell::Ref {
                        clsid: key_clsid.clone(),
                    },
                ));
            }
            if !items_hierarchy {
                fields.push(service(
                    "IsFolder",
                    "ЭтоГруппа",
                    simple(CODE_BOOL),
                    Some("ЭтоГруппа"),
                    Cell::Bool,
                ));
            }
            if let Some(f) = is_used("Description") {
                fields.push(shown(
                    "Description",
                    "Наименование",
                    f,
                    string_pattern(num_prop(o, "DescriptionLength")),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("Code") {
                let (pattern, cell) = code_field(o);
                fields.push(shown("Code", "Код", f, pattern, cell));
                let n = fields.len();
                if text_prop(o, "DefaultPresentation") == Some("AsCode")
                    && is_used("Description").is_some()
                {
                    fields.swap(n - 2, n - 1);
                }
            }
            if let Some(f) = is_used("Predefined") {
                fields.push(shown(
                    "Predefined",
                    "Предопределенный",
                    f,
                    simple(CODE_BOOL),
                    Cell::Bool,
                ));
            }
            if let Some(f) = is_used("PredefinedDataName") {
                fields.push(shown(
                    "PredefinedDataName",
                    "ИмяПредопределенныхДанных",
                    f,
                    string_pattern(256),
                    Cell::Str,
                ));
            }
            if !with_parent && let Some(f) = is_used("Parent") {
                fields.push(shown(
                    "Parent",
                    "Родитель",
                    f,
                    ref_pattern(&key_clsid)?,
                    Cell::Ref {
                        clsid: key_clsid.clone(),
                    },
                ));
            }
            char_fields(&mut fields);
            rest(
                &mut fields,
                &[
                    "Description",
                    "Code",
                    "Owner",
                    "DeletionMark",
                    "Parent",
                    "Predefined",
                    "PredefinedDataName",
                ],
            )?;
            let first_order = t.order;
            main_field = first_order.to_string();
            let mut a = vec![("key", "Ссылка".to_string())];
            if !items_hierarchy {
                a.push(("folder", "ЭтоГруппа".to_string()));
            }
            if with_parent {
                a.push(("parent", "Родитель".to_string()));
            }
            if !owners.is_empty() {
                a.push(("owner", "Владелец".to_string()));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = true;
            from_end = false;
            pictures = if items_hierarchy {
                pictures_catalog_items()
            } else {
                pictures_catalog()
            };
            normalize = false;
            let folders_on_top = !matches!(o.prop("FoldersOnTop"), Some(MdValue::Bool(false)));
            order = if with_parent && !items_hierarchy && folders_on_top {
                if first_order.is_empty() {
                    "Т.ЭтоГруппа УБЫВ, Т.Ссылка УБЫВ".to_string()
                } else {
                    format!("Т.ЭтоГруппа УБЫВ, Т.{first_order}, Т.Ссылка")
                }
            } else if first_order.is_empty() {
                "Т.Ссылка".to_string()
            } else {
                format!("Т.{first_order}, Т.Ссылка")
            };
        }
        MdKind::ChartOfAccounts => {
            let len_or = |prop: &str, default: u32| {
                text_prop(o, prop)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(default)
            };
            let code_len = len_or("CodeLength", 9);
            let descr_len = len_or("DescriptionLength", 25);
            let order_len = num_prop(o, "OrderLength");
            let as_desc = matches!(
                o.prop("DefaultPresentation"),
                Some(MdValue::Text(v)) if v == "AsDescription"
            );
            fields.push(service(
                "Ref",
                "Ссылка",
                ref_pattern(&key_clsid)?,
                Some("Ссылка"),
                Cell::Ref {
                    clsid: key_clsid.clone(),
                },
            ));
            fields.push(service(
                "DeletionMark",
                "ПометкаУдаления",
                simple(CODE_BOOL),
                Some("ПометкаУдаления"),
                Cell::Bool,
            ));
            if with_parent {
                fields.push(service(
                    "Parent",
                    "Родитель",
                    ref_pattern(&key_clsid)?,
                    Some("Родитель"),
                    Cell::Ref {
                        clsid: key_clsid.clone(),
                    },
                ));
            }
            if picture {
                extra_select.push((
                    "Т.Предопределенный".to_string(),
                    "Предопределенный".to_string(),
                ));
            }
            if let Some(f) = is_used("Code") {
                fields.push(shown("Code", "Код", f, string_pattern(code_len), Cell::Str));
            }
            if let Some(f) = is_used("Description") {
                fields.push(shown(
                    "Description",
                    "Наименование",
                    f,
                    string_pattern(descr_len),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("OffBalance") {
                fields.push(shown(
                    "OffBalance",
                    "Забалансовый",
                    f,
                    simple(CODE_BOOL),
                    Cell::Bool,
                ));
            }
            if let Some(f) = is_used("Order") {
                fields.push(shown(
                    "Order",
                    "Порядок",
                    f,
                    string_pattern(order_len),
                    Cell::Str,
                ));
            }
            if !with_parent && let Some(f) = is_used("Parent") {
                fields.push(shown(
                    "Parent",
                    "Родитель",
                    f,
                    ref_pattern(&key_clsid)?,
                    Cell::Ref {
                        clsid: key_clsid.clone(),
                    },
                ));
            }
            if let Some(f) = is_used("Predefined") {
                fields.push(shown(
                    "Predefined",
                    "Предопределенный",
                    f,
                    simple(CODE_BOOL),
                    Cell::Bool,
                ));
            }
            if let Some(f) = is_used("PredefinedDataName") {
                fields.push(shown(
                    "PredefinedDataName",
                    "ИмяПредопределенныхДанных",
                    f,
                    string_pattern(256),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("Type") {
                fields.push(shown(
                    "Type",
                    "Вид",
                    f,
                    ref_pattern(CLSID_ACCOUNT_TYPE)?,
                    Cell::AccountType,
                ));
            }
            rest(
                &mut fields,
                &[
                    "Code",
                    "Description",
                    "DeletionMark",
                    "OffBalance",
                    "Order",
                    "Parent",
                    "Predefined",
                    "PredefinedDataName",
                    "Type",
                ],
            )?;
            main_field = if as_desc && descr_len > 0 {
                "Наименование".to_string()
            } else {
                String::new()
            };
            let mut a = vec![("key", "Ссылка".to_string())];
            if with_parent {
                a.push(("parent", "Родитель".to_string()));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = false;
            from_end = false;
            pictures = "";
            normalize = false;
            let mut ord_cols: Vec<String> = Vec::new();
            for col_name in t.order_fields {
                let part = format!("Т.{col_name}");
                if !ord_cols.contains(&part) {
                    ord_cols.push(part);
                }
            }
            ord_cols.push("Т.Ссылка".to_string());
            order = ord_cols.join(", ");
        }
        MdKind::Task => {
            let key_r = own.and_then(|m| m.key.as_ref());
            let mark_r = own.and_then(|m| m.marked.as_ref());
            let period_r = own.and_then(|m| m.period.as_ref());
            let descr_r = own.and_then(|m| m.main_field.as_ref());
            let key_col = key_r.map_or("Ссылка", |r| r.col.as_str());
            let mark_col = mark_r.map_or("ПометкаУдаления", |r| r.col.as_str());
            let period_col = period_r.map_or("Дата", |r| r.col.as_str());
            marked_col = mark_col.to_string();
            extra_select.push((format!("Т.{key_col}"), key_col.to_string()));
            extra_select.push((format!("Т.{mark_col}"), mark_col.to_string()));
            extra_select.push((format!("Т.{period_col}"), period_col.to_string()));
            if picture {
                extra_select.push((format!("Т.{executed_col}"), executed_col.clone()));
            }
            if key_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) =
                    key_r.map_or(("Ref", "Ссылка"), |r| (r.en.as_str(), r.ru.as_str()));
                let rf = if let Some(u) = is_role_used("Ref", key_r) {
                    RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: ref_pattern(&key_clsid)?,
                        service: false,
                        column: Some(key_col.to_string()),
                        cell: Cell::Ref {
                            clsid: key_clsid.clone(),
                        },
                    }
                } else {
                    service(
                        en,
                        ru,
                        ref_pattern(&key_clsid)?,
                        Some(key_col),
                        Cell::Ref {
                            clsid: key_clsid.clone(),
                        },
                    )
                };
                fields.push(rf);
            }
            if mark_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = mark_r
                    .map_or(("DeletionMark", "ПометкаУдаления"), |r| {
                        (r.en.as_str(), r.ru.as_str())
                    });
                let mf = if let Some(u) = is_role_used("DeletionMark", mark_r) {
                    RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_BOOL),
                        service: false,
                        column: Some(mark_col.to_string()),
                        cell: Cell::Bool,
                    }
                } else {
                    service(en, ru, simple(CODE_BOOL), Some(mark_col), Cell::Bool)
                };
                fields.push(mf);
            }
            if period_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) =
                    period_r.map_or(("Date", "Дата"), |r| (r.en.as_str(), r.ru.as_str()));
                if let Some(date) = is_role_used("Date", period_r) {
                    fields.push(RowField {
                        id: date.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_DATE),
                        service: false,
                        column: Some(period_col.to_string()),
                        cell: Cell::Date,
                    });
                } else {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_DATE),
                        Some(period_col),
                        Cell::Date,
                    ));
                }
            }
            let len_or = |prop: &str, default: u32| {
                text_prop(o, prop)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(default)
            };
            let num_len = len_or("NumberLength", 9);
            let descr_len = len_or("DescriptionLength", 25);
            if num_len > 0
                && let Some(f) = is_used("Number")
            {
                let (pat, cell) = if matches!(
                    o.prop("NumberType"),
                    Some(MdValue::Text(v)) if v == "Number"
                ) {
                    (
                        vec![BinNode::List(vec![
                            int(CODE_NUM),
                            int(i128::from(num_len)),
                            int(0),
                            int(0),
                        ])],
                        Cell::Num,
                    )
                } else {
                    (string_pattern(num_len), Cell::Str)
                };
                fields.push(shown("Number", "Номер", f, pat, cell));
            }
            let descr_used = is_role_used("Description", descr_r);
            if descr_len > 0
                && let Some(f) = descr_used
            {
                let (en, ru, col) = descr_r.map_or(
                    ("Description", "Наименование", "Наименование"),
                    |r| (r.en.as_str(), r.ru.as_str(), r.col.as_str()),
                );
                fields.push(RowField {
                    id: f.id,
                    en: en.into(),
                    ru: ru.into(),
                    pattern: string_pattern(descr_len),
                    service: false,
                    column: Some(col.to_string()),
                    cell: Cell::Str,
                });
            }
            if let Some(f) = is_used("Executed") {
                fields.push(shown(
                    "Executed",
                    "Выполнена",
                    f,
                    simple(CODE_BOOL),
                    Cell::Bool,
                ));
            }
            let bps = super::generated::task_business_processes(cfg, o);
            if !bps.is_empty() {
                if let Some(f) = is_used("BusinessProcess") {
                    let clsids: Vec<String> =
                        bps.iter().filter_map(|bp| generated(bp, "Ref")).collect();
                    let pat: Vec<BinNode> = clsids
                        .iter()
                        .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                        .collect::<Result<_, QueryError>>()?;
                    let cell = if clsids.len() == 1 {
                        Cell::Ref {
                            clsid: clsids[0].clone(),
                        }
                    } else {
                        Cell::AnyRef { clsids }
                    };
                    fields.push(shown("BusinessProcess", "БизнесПроцесс", f, pat, cell));
                }
                if let Some(f) = is_used("RoutePoint") {
                    let clsids: Vec<String> = bps
                        .iter()
                        .filter_map(|bp| generated(bp, "RoutePointRef"))
                        .collect();
                    let pat: Vec<BinNode> = clsids
                        .iter()
                        .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                        .collect::<Result<_, QueryError>>()?;
                    let cell = if clsids.len() == 1 {
                        Cell::Ref {
                            clsid: clsids[0].clone(),
                        }
                    } else {
                        Cell::AnyRef { clsids }
                    };
                    fields.push(shown("RoutePoint", "ТочкаМаршрута", f, pat, cell));
                }
            }
            rest(
                &mut fields,
                &[
                    "Date",
                    "Number",
                    "Description",
                    "DeletionMark",
                    "Executed",
                    "BusinessProcess",
                    "RoutePoint",
                ],
            )?;
            main_field = if descr_len > 0 && descr_used.is_some() {
                descr_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                    if own.is_some() {
                        String::new()
                    } else {
                        "Наименование".to_string()
                    }
                })
            } else {
                String::new()
            };
            let mut a = Vec::new();
            if let Some(v) = key_r.map_or(Some("Ссылка".to_string()), |r| r.attr.clone()) {
                a.push(("key", v));
            }
            if let Some(v) = mark_r.map_or(Some("ПометкаУдаления".to_string()), |r| r.attr.clone())
            {
                a.push(("marked", v));
            }
            if let Some(v) = period_r.map_or(Some("Дата".to_string()), |r| r.attr.clone()) {
                a.push(("period", v));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            part_attrs = a;
            period_col_name = Some(period_col.to_string());
            key_column = Some(key_col.to_string());
            catalog = false;
            from_end = true;
            pictures = picture_task_open();
            normalize = false;
            order = format!("Т.{period_col}, Т.{key_col}");
        }
        MdKind::Document | MdKind::BusinessProcess => {
            let posts = o.kind == MdKind::Document;
            let key_r = own.and_then(|m| m.key.as_ref());
            let mark_r = own.and_then(|m| m.marked.as_ref());
            let period_r = own.and_then(|m| m.period.as_ref());
            let posted_r = own.and_then(|m| m.posted.as_ref());
            let num_r = own.and_then(|m| m.main_field.as_ref());
            let key_col = key_r.map_or("Ссылка", |r| r.col.as_str());
            let mark_col = mark_r.map_or("ПометкаУдаления", |r| r.col.as_str());
            let period_col = period_r.map_or("Дата", |r| r.col.as_str());
            let post_col = posted_r.map_or("Проведен", |r| r.col.as_str());
            posted_col = post_col.to_string();
            marked_col = mark_col.to_string();
            extra_select.push((format!("Т.{key_col}"), key_col.to_string()));
            extra_select.push((format!("Т.{mark_col}"), mark_col.to_string()));
            if posts {
                extra_select.push((format!("Т.{post_col}"), post_col.to_string()));
            } else if picture {
                for c in [&state_cols.0, &state_cols.1] {
                    extra_select.push((format!("Т.{c}"), c.clone()));
                }
            }
            extra_select.push((format!("Т.{period_col}"), period_col.to_string()));

            let key_visible = key_r.is_none_or(|r| r.attr.is_some());
            if key_visible {
                let (en, ru) =
                    key_r.map_or(("Ref", "Ссылка"), |r| (r.en.as_str(), r.ru.as_str()));
                let rf = if let Some(u) = is_role_used("Ref", key_r) {
                    RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: ref_pattern(&key_clsid)?,
                        service: false,
                        column: Some(key_col.to_string()),
                        cell: Cell::Ref {
                            clsid: key_clsid.clone(),
                        },
                    }
                } else {
                    service(
                        en,
                        ru,
                        ref_pattern(&key_clsid)?,
                        Some(key_col),
                        Cell::Ref {
                            clsid: key_clsid.clone(),
                        },
                    )
                };
                fields.push(rf);
            }
            if mark_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = mark_r
                    .map_or(("DeletionMark", "ПометкаУдаления"), |r| {
                        (r.en.as_str(), r.ru.as_str())
                    });
                let mf = if let Some(u) = is_role_used("DeletionMark", mark_r) {
                    RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_BOOL),
                        service: false,
                        column: Some(mark_col.to_string()),
                        cell: Cell::Bool,
                    }
                } else {
                    service(en, ru, simple(CODE_BOOL), Some(mark_col), Cell::Bool)
                };
                fields.push(mf);
            }
            if period_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) =
                    period_r.map_or(("Date", "Дата"), |r| (r.en.as_str(), r.ru.as_str()));
                if let Some(date) = is_role_used("Date", period_r) {
                    fields.push(RowField {
                        id: date.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_DATE),
                        service: false,
                        column: Some(period_col.to_string()),
                        cell: Cell::Date,
                    });
                } else if own.is_some() {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_DATE),
                        Some(period_col),
                        Cell::Date,
                    ));
                } else {
                    return Err(unobserved(
                        "the rows of a list of documents that does not show Дата",
                    ));
                }
            }
            if posts && posted_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = posted_r.map_or(("Posted", "Проведен"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                let pf = if let Some(u) = is_role_used("Posted", posted_r) {
                    RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_BOOL),
                        service: false,
                        column: Some(post_col.to_string()),
                        cell: Cell::Bool,
                    }
                } else {
                    service(en, ru, simple(CODE_BOOL), Some(post_col), Cell::Bool)
                };
                fields.push(pf);
            }
            let num_spec = doc_number_field(cfg, o);
            let num_used = is_role_used("Number", num_r);
            if let Some(f) = num_used
                && num_r.is_none_or(|r| r.attr.is_some())
                && let Some((pattern, cell)) = num_spec.as_ref()
            {
                let (en, ru, col) = num_r.map_or(("Number", "Номер", "Номер"), |r| {
                    (r.en.as_str(), r.ru.as_str(), r.col.as_str())
                });
                fields.push(RowField {
                    id: f.id,
                    en: en.into(),
                    ru: ru.into(),
                    pattern: pattern.clone(),
                    service: false,
                    column: Some(col.to_string()),
                    cell: cell.clone(),
                });
            }
            if !posts {
                for (en, ru) in [
                    ("Completed", "Завершен"),
                    ("HeadTask", "ВедущаяЗадача"),
                    ("Started", "Стартован"),
                ] {
                    let Some(f) = is_used(en) else {
                        continue;
                    };
                    let (pattern, cell) = if en == "HeadTask" {
                        let clsid = (cfg.objects.iter())
                            .find(|x| {
                                x.kind == MdKind::Task
                                    && super::generated::task_business_processes(cfg, x)
                                        .iter()
                                        .any(|b| b.id == o.id)
                            })
                            .and_then(|x| generated(x, "Ref"))
                            .ok_or_else(|| unobserved("the task of a business process"))?;
                        (ref_pattern(&clsid)?, Cell::Ref { clsid })
                    } else {
                        (simple(CODE_BOOL), Cell::Bool)
                    };
                    fields.push(shown(en, ru, f, pattern, cell));
                }
            }
            rest(
                &mut fields,
                &[
                    "Date",
                    "Number",
                    "DeletionMark",
                    "Posted",
                    "Completed",
                    "HeadTask",
                    "Started",
                ],
            )?;
            main_field = if num_spec.is_some() {
                if num_used.is_some() {
                    num_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                        if own.is_some() {
                            String::new()
                        } else {
                            "Номер".to_string()
                        }
                    })
                } else {
                    String::new()
                }
            } else if is_role_used("Date", period_r).is_some() {
                period_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                    if own.is_some() {
                        String::new()
                    } else {
                        "Дата".to_string()
                    }
                })
            } else {
                String::new()
            };
            let mut a = Vec::new();
            if let Some(v) = key_r.map_or(Some("Ссылка".to_string()), |r| r.attr.clone()) {
                a.push(("key", v));
            }
            if let Some(v) = period_r.map_or(Some("Дата".to_string()), |r| r.attr.clone()) {
                a.push(("period", v));
            }
            if posts
                && let Some(v) =
                    posted_r.map_or(Some("Проведен".to_string()), |r| r.attr.clone())
            {
                a.push(("posted", v));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            if let Some(v) = mark_r.map_or(Some("ПометкаУдаления".to_string()), |r| r.attr.clone())
            {
                a.push(("marked", v));
            }
            part_attrs = a;
            period_col_name = Some(period_col.to_string());
            key_column = Some(key_col.to_string());
            catalog = false;
            from_end = true;
            pictures = if posts {
                pictures_document()
            } else {
                picture_process_grey()
            };
            normalize = false;
            order = format!("Т.{period_col}, Т.{key_col}");
        }
        MdKind::FilterCriterion => {
            let docs = super::dlist::criterion_documents(cfg, o);
            if docs.is_empty() {
                return Err(unobserved(
                    "a filter criterion with no documents in its content",
                ));
            }
            let mut ref_clsids: Vec<String> = docs
                .iter()
                .map(|d| {
                    generated(d, "Ref")
                        .ok_or_else(|| unobserved(format!("the ref type of document {}", d.name)))
                })
                .collect::<Result<_, _>>()?;
            ref_clsids.sort();
            fields.push(service(
                "Ref",
                "Ссылка",
                ref_clsids
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?,
                Some("Ссылка"),
                Cell::AnyRef {
                    clsids: ref_clsids.clone(),
                },
            ));
            rest(&mut fields, &[])?;
            part_attrs = vec![("key", "Ссылка".to_string())];
            key_column = Some("Ссылка".to_string());
            catalog = false;
            from_end = false;
            pictures = pictures_document();
            normalize = false;
            main_field = String::new();
            order = String::new();
        }
        MdKind::DocumentJournal => {
            let docs = super::dlist::journal_documents(cfg, o);
            if docs.is_empty() {
                return Err(unobserved(
                    "a document journal with no registered documents",
                ));
            }
            let doc_clsids: Vec<String> = docs
                .iter()
                .map(|d| {
                    generated(d, "Ref")
                        .ok_or_else(|| unobserved(format!("the ref type of document {}", d.name)))
                })
                .collect::<Result<_, _>>()?;
            journal_doc_clsids = doc_clsids.clone();
            journal_unpostable_clsids = docs
                .iter()
                .zip(doc_clsids.iter())
                .filter(|(d, _)| matches!(d.prop("Posting"), Some(MdValue::Text(p)) if p == "Deny"))
                .map(|(_, c)| c.clone())
                .collect();

            let key_r = own.and_then(|m| m.key.as_ref());
            let mark_r = own.and_then(|m| m.marked.as_ref());
            let period_r = own.and_then(|m| m.period.as_ref());
            let posted_r = own.and_then(|m| m.posted.as_ref());
            let num_r = own.and_then(|m| m.main_field.as_ref());
            let key_col = key_r.map_or("Ссылка", |r| r.col.as_str());
            let mark_col = mark_r.map_or("ПометкаУдаления", |r| r.col.as_str());
            let period_col = period_r.map_or("Дата", |r| r.col.as_str());
            let post_col = posted_r.map_or("Проведен", |r| r.col.as_str());
            posted_col = post_col.to_string();
            marked_col = mark_col.to_string();
            extra_select.push((format!("Т.{key_col}"), key_col.to_string()));
            extra_select.push((format!("Т.{mark_col}"), mark_col.to_string()));
            extra_select.push((format!("Т.{post_col}"), post_col.to_string()));
            extra_select.push((format!("Т.{period_col}"), period_col.to_string()));

            let mut ref_clsids = doc_clsids.clone();
            ref_clsids.sort();
            if key_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) =
                    key_r.map_or(("Ref", "Ссылка"), |r| (r.en.as_str(), r.ru.as_str()));
                let pat: Vec<BinNode> = ref_clsids
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?;
                let cell = Cell::AnyRef {
                    clsids: ref_clsids.clone(),
                };
                if let Some(u) = is_role_used("Ref", key_r) {
                    fields.push(RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: pat,
                        service: false,
                        column: Some(key_col.to_string()),
                        cell,
                    });
                } else {
                    fields.push(service(en, ru, pat, Some(key_col), cell));
                }
            }
            if mark_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = mark_r
                    .map_or(("DeletionMark", "ПометкаУдаления"), |r| {
                        (r.en.as_str(), r.ru.as_str())
                    });
                if let Some(u) = is_role_used("DeletionMark", mark_r) {
                    fields.push(RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_BOOL),
                        service: false,
                        column: Some(mark_col.to_string()),
                        cell: Cell::Bool,
                    });
                } else {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_BOOL),
                        Some(mark_col),
                        Cell::Bool,
                    ));
                }
            }
            if period_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) =
                    period_r.map_or(("Date", "Дата"), |r| (r.en.as_str(), r.ru.as_str()));
                if let Some(date) = is_role_used("Date", period_r) {
                    fields.push(RowField {
                        id: date.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_DATE),
                        service: false,
                        column: Some(period_col.to_string()),
                        cell: Cell::Date,
                    });
                } else if own.is_some() {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_DATE),
                        Some(period_col),
                        Cell::Date,
                    ));
                } else {
                    return Err(unobserved(
                        "the rows of a document journal that does not show Дата",
                    ));
                }
            }
            if posted_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = posted_r.map_or(("Posted", "Проведен"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                if let Some(u) = is_role_used("Posted", posted_r) {
                    fields.push(RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_BOOL),
                        service: false,
                        column: Some(post_col.to_string()),
                        cell: Cell::Bool,
                    });
                } else {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_BOOL),
                        Some(post_col),
                        Cell::Bool,
                    ));
                }
            }
            let journal_num = journal_number_field(cfg, &docs);
            let num_used = is_role_used("Number", num_r);
            if let Some(f) = num_used
                && num_r.is_none_or(|r| r.attr.is_some())
                && let Some((pattern, cell)) = journal_num.as_ref()
            {
                let (en, ru, col) = num_r.map_or(("Number", "Номер", "Номер"), |r| {
                    (r.en.as_str(), r.ru.as_str(), r.col.as_str())
                });
                fields.push(RowField {
                    id: f.id,
                    en: en.into(),
                    ru: ru.into(),
                    pattern: pattern.clone(),
                    service: false,
                    column: Some(col.to_string()),
                    cell: cell.clone(),
                });
            }
            let type_used =
                is_used("Type").or_else(|| own.and_then(|_| used.iter().find(|f| f.ru == "Тип")));
            if let Some(f) = type_used {
                let (en, ru) = if f.en.is_some() {
                    ("Type".to_string(), "Тип".to_string())
                } else {
                    (f.ru.clone(), f.ru.clone())
                };
                fields.push(RowField {
                    id: f.id,
                    en,
                    ru,
                    pattern: simple(CODE_TYPE),
                    service: false,
                    column: None,
                    cell: Cell::DocType { clsids: doc_clsids },
                });
            }
            rest(
                &mut fields,
                &["Date", "Number", "Type", "DeletionMark", "Posted"],
            )?;
            if type_used.is_some_and(|f| f.en.is_none()) {
                let mut seen_type = false;
                fields.retain(|f| {
                    if f.ru == "Тип" {
                        let keep = !seen_type;
                        seen_type = true;
                        keep
                    } else {
                        true
                    }
                });
            }
            main_field = if journal_num.is_some() && num_used.is_some() {
                num_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                    if own.is_some() {
                        String::new()
                    } else {
                        "Номер".to_string()
                    }
                })
            } else {
                String::new()
            };
            let mut a = Vec::new();
            let key_attr = key_r.map_or(Some("Ссылка".to_string()), |r| r.attr.clone());
            if let Some(v) = &key_attr {
                a.push(("key", v.clone()));
            }
            if let Some(v) = period_r.map_or(Some("Дата".to_string()), |r| r.attr.clone()) {
                a.push(("period", v));
            }
            if let Some(v) =
                posted_r.map_or(Some("Проведен".to_string()), |r| r.attr.clone())
            {
                a.push(("posted", v));
            }
            if let Some(v) = key_attr {
                a.push(("owner", v));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            if let Some(v) = mark_r.map_or(Some("ПометкаУдаления".to_string()), |r| r.attr.clone())
            {
                a.push(("marked", v));
            }
            part_attrs = a;
            period_col_name = Some(period_col.to_string());
            key_column = Some(key_col.to_string());
            catalog = false;
            from_end = true;
            pictures = pictures_document();
            normalize = false;
            order = format!("Т.{period_col}, Т.{key_col}");
        }
        MdKind::InformationRegister => {
            let key = generated(o, "RecordKey")
                .ok_or_else(|| unobserved("the record key type of a register"))?;
            let dims: Vec<String> = o
                .children
                .iter()
                .filter(|c| c.tag == ChildTag::Dimension)
                .map(|c| c.name.clone())
                .collect();
            let date_only =
                text_prop(o, "InformationRegisterPeriodicity").is_some_and(|p| p != "Second");
            let nonperiodic = text_prop(o, "InformationRegisterPeriodicity")
                .is_some_and(|p| p == "Nonperiodical");
            let subordinate = text_prop(o, "WriteMode").is_some_and(|m| m == "RecorderSubordinate");
            info_subordinate = subordinate;
            let by_position = text_prop(o, "InformationRegisterPeriodicity")
                .is_some_and(|p| p == "RecorderPosition");

            let period_r = own.and_then(|m| m.period.as_ref());
            let rec_r = own.and_then(|m| m.registrator.as_ref());
            let owner_r = own.and_then(|m| m.owner.as_ref());
            let period_col = period_r.map_or("Период", |r| r.col.as_str());
            let rec_col = rec_r.map_or("Регистратор", |r| r.col.as_str());
            let line_col = own
                .and_then(|m| m.line_number_col.as_deref())
                .unwrap_or("НомерСтроки");
            if let Some(ac) = own.and_then(|m| m.active_col.as_deref()) {
                active_col = ac.to_string();
            }

            let mut recorders: Vec<String> = Vec::new();
            if subordinate {
                recorders = cfg
                    .objects
                    .iter()
                    .filter(|d| d.kind == MdKind::Document)
                    .filter(|d| match d.prop("RegisterRecords") {
                        Some(MdValue::RefList(l)) => l.iter().any(|r| {
                            r.id == Some(o.id)
                                || r.name == format!("InformationRegister.{}", o.name)
                        }),
                        _ => false,
                    })
                    .filter_map(|d| generated(d, "Ref"))
                    .collect();
                recorders.sort();
                extra_select.push((format!("Т.{rec_col}"), rec_col.to_string()));
                extra_select.push((format!("Т.{line_col}"), line_col.to_string()));
                if picture {
                    extra_select.push((format!("Т.{active_col}"), active_col.clone()));
                }
            }
            if !nonperiodic {
                extra_select.push((format!("Т.{period_col}"), period_col.to_string()));
            }
            let mut key_dims: Vec<(String, Cell)> = Vec::with_capacity(dims.len());
            for d in &dims {
                let qcol = own
                    .and_then(|m| {
                        m.dim_cols
                            .iter()
                            .find(|(dn, _)| dn == d)
                            .map(|(_, c)| c.as_str())
                    })
                    .unwrap_or(d.as_str());
                let td = child_type(o, d).ok_or_else(|| {
                    unobserved(format!("the type of the dimension {d} of {}", o.name))
                })?;
                key_dims.push((qcol.to_string(), cell_of_type(cfg, td)?));
                extra_select.push((format!("Т.{qcol}"), qcol.to_string()));
            }

            let key_name = "СтрокаДинамическогоСписка.ГруппировкаСтроки";
            fields.push(service(
                key_name,
                key_name,
                ref_pattern(&key)?,
                None,
                Cell::InfoKey {
                    clsid: key,
                    dims: key_dims,
                    period_col: period_col.to_string(),
                    recorder: by_position.then(|| (recorders.clone(), rec_col.to_string())),
                },
            ));
            let pp = if date_only {
                vec![BinNode::List(vec![int(CODE_DATE), int(CODE_DATE)])]
            } else {
                simple(CODE_DATE)
            };
            let period_used = is_role_used("Period", period_r);
            if nonperiodic {
            } else if t.slice_last {
                fields.push(service("Period", "Период", pp, Some("Период"), Cell::Date));
            } else if period_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = period_r.map_or(("Period", "Период"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                if let Some(period) = period_used {
                    fields.push(RowField {
                        id: period.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: pp,
                        service: false,
                        column: Some(period_col.to_string()),
                        cell: Cell::Date,
                    });
                } else if own.is_some() {
                    fields.push(service(en, ru, pp, Some(period_col), Cell::Date));
                } else {
                    return Err(unobserved(
                        "the rows of a list of a register that does not show Период",
                    ));
                }
            }
            if subordinate && rec_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = rec_r.map_or(("Recorder", "Регистратор"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                let rec_pat: Vec<BinNode> = recorders
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?;
                let rec_cell = Cell::AnyRef {
                    clsids: recorders.clone(),
                };
                if let Some(u) = is_role_used("Recorder", rec_r) {
                    fields.push(RowField {
                        id: u.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: rec_pat,
                        service: false,
                        column: Some(rec_col.to_string()),
                        cell: rec_cell,
                    });
                } else {
                    fields.push(service(en, ru, rec_pat, Some(rec_col), rec_cell));
                }
                if let Some(u) = used
                    .iter()
                    .find(|f| f.ru == line_col || f.en == Some("LineNumber"))
                {
                    let (len, lru) = if u.en.is_some() {
                        ("LineNumber", "НомерСтроки")
                    } else {
                        (line_col, line_col)
                    };
                    fields.push(RowField {
                        id: u.id,
                        en: len.into(),
                        ru: lru.into(),
                        pattern: vec![BinNode::List(vec![int(CODE_NUM), int(9), int(0), int(1)])],
                        service: false,
                        column: Some(line_col.to_string()),
                        cell: Cell::Num,
                    });
                }
            }
            rest(&mut fields, &["Period", "Recorder", "LineNumber"])?;
            if own.is_none() && !subordinate {
                for d in &dims {
                    if !fields
                        .iter()
                        .any(|f| f.column.as_deref() == Some(d.as_str()))
                    {
                        refuse_closed_key(t)?;
                        return Err(unobserved(
                            "the rows of a list of a register that does not show each dimension",
                        ));
                    }
                }
            }
            let masters: Vec<&str> = o
                .children
                .iter()
                .filter(|c| {
                    c.tag == ChildTag::Dimension
                        && matches!(c.prop("Master"), Some(MdValue::Bool(true)))
                })
                .map(|c| c.name.as_str())
                .collect();
            let first_master_col: Option<&str> = if subordinate {
                None
            } else if let Some(r) = owner_r {
                r.attr.as_deref()
            } else {
                masters.first().copied()
            };
            if let Some(mcol) = first_master_col
                && !t.slice_last
                && let Some(i) = fields
                    .iter()
                    .position(|f| !f.service && f.column.as_deref() == Some(mcol))
            {
                let f = fields.remove(i);
                let at = fields
                    .iter()
                    .position(|f| !(f.service || f.column.as_deref() == Some(period_col)))
                    .unwrap_or(fields.len());
                fields.insert(at, f);
            }
            main_field = if t.slice_last || nonperiodic || period_used.is_none() {
                String::new()
            } else {
                period_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                    if own.is_some() {
                        String::new()
                    } else {
                        "Период".to_string()
                    }
                })
            };
            let mut a = vec![("key", key_name.to_string())];
            if !nonperiodic
                && let Some(v) =
                    period_r.map_or(Some("Период".to_string()), |r| r.attr.clone())
            {
                a.push(("period", v));
            }
            if subordinate {
                if let Some(v) = rec_r.map_or(Some("Регистратор".to_string()), |r| {
                    r.attr.clone()
                }) {
                    a.push(("owner", v));
                }
            } else if let Some(mcol) = first_master_col
                && !t.slice_last
            {
                a.push(("owner", mcol.to_string()));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            if subordinate
                && let Some(v) = rec_r.map_or(Some("Регистратор".to_string()), |r| {
                    r.attr.clone()
                })
            {
                a.push(("registrator", v));
            }
            part_attrs = a;
            if !nonperiodic {
                period_col_name = Some(period_col.to_string());
            }
            key_column = None;
            catalog = false;
            pictures = pictures_info_register();
            if subordinate && (nonperiodic || by_position || t.slice_last) {
                from_end = true;
                normalize = false;
                order = if nonperiodic {
                    format!("Т.{rec_col}, Т.{line_col}")
                } else {
                    format!("Т.{period_col}, Т.{rec_col}, Т.{line_col}")
                };
            } else if nonperiodic {
                by_page = own.is_none();
                from_end = false;
                normalize = false;
                order = dims
                    .iter()
                    .map(|d| {
                        let qcol = own
                            .and_then(|m| {
                                m.dim_cols
                                    .iter()
                                    .find(|(dn, _)| dn == d)
                                    .map(|(_, c)| c.as_str())
                            })
                            .unwrap_or(d.as_str());
                        format!("Т.{qcol}")
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
            } else if t.slice_last {
                let [dim] = dims.as_slice() else {
                    return Err(unobserved(
                        "the rows of a list of the last records of a register of several dimensions",
                    ));
                };
                let by_ref = o
                    .children
                    .iter()
                    .find(|c| c.tag == ChildTag::Dimension && c.name == *dim)
                    .and_then(|c| c.type_desc())
                    .is_some_and(|td| {
                        td.types.len() == 1
                            && td.types[0].name.to_string().starts_with("cfg:CatalogRef.")
                    });
                if !by_ref {
                    return Err(unobserved(
                        "the rows of a list of the last records of a register whose dimension is not a reference \
                         to a catalog",
                    ));
                }
                from_end = false;
                normalize = false;
                order = format!("Т.{dim} АВТОУПОРЯДОЧИВАНИЕ");
            } else {
                by_page = own.is_none() && !subordinate;
                from_end = true;
                normalize = false;
                let mut o = vec![format!("Т.{period_col}")];
                o.extend(dims.iter().map(|d| {
                    let qcol = own
                        .and_then(|m| {
                            m.dim_cols
                                .iter()
                                .find(|(dn, _)| dn == d)
                                .map(|(_, c)| c.as_str())
                        })
                        .unwrap_or(d.as_str());
                    format!("Т.{qcol}")
                }));
                order = o.join(", ");
            }
        }
        MdKind::AccumulationRegister => {
            let key = generated(o, "RecordKey")
                .ok_or_else(|| unobserved("the record key type of a register"))?;
            let mut recorders: Vec<String> = cfg
                .objects
                .iter()
                .filter(|d| d.kind == MdKind::Document)
                .filter(|d| match d.prop("RegisterRecords") {
                    Some(MdValue::RefList(l)) => l.iter().any(|r| {
                        r.id == Some(o.id) || r.name == format!("AccumulationRegister.{}", o.name)
                    }),
                    _ => false,
                })
                .filter_map(|d| generated(d, "Ref"))
                .collect();
            recorders.sort();
            if recorders.is_empty() {
                return Err(unobserved("an accumulation register without recorders"));
            }
            accum_balance = balance_register(o);
            let period_r = own.and_then(|m| m.period.as_ref());
            let rec_r = own.and_then(|m| m.registrator.as_ref());
            let period_col = period_r.map_or("Период", |r| r.col.as_str());
            let rec_col = rec_r.map_or("Регистратор", |r| r.col.as_str());
            let line_col = own
                .and_then(|m| m.line_number_col.as_deref())
                .unwrap_or("НомерСтроки");
            if let Some(ac) = own.and_then(|m| m.active_col.as_deref()) {
                active_col = ac.to_string();
            }
            if let Some(rt) = own.and_then(|m| m.record_type_col.as_deref()) {
                accum_rt_col = rt.to_string();
            }
            extra_select.push((format!("Т.{period_col}"), period_col.to_string()));
            extra_select.push((format!("Т.{rec_col}"), rec_col.to_string()));
            extra_select.push((format!("Т.{line_col}"), line_col.to_string()));
            if picture {
                extra_select.push((format!("Т.{active_col}"), active_col.clone()));
            }

            let key_name = "СтрокаДинамическогоСписка.ГруппировкаСтроки";
            fields.push(service(
                key_name,
                key_name,
                ref_pattern(&key)?,
                None,
                Cell::AccumKey {
                    clsid: key,
                    recorders: recorders.clone(),
                    recorder_col: rec_col.to_string(),
                    line_col: line_col.to_string(),
                },
            ));
            let period_used = is_role_used("Period", period_r);
            let rec_used = is_role_used("Recorder", rec_r);
            let line_used = used
                .iter()
                .find(|f| f.ru == line_col || f.en == Some("LineNumber"));
            if own.is_none() && (period_used.is_none() || rec_used.is_none() || line_used.is_none())
            {
                return Err(unobserved(
                    "the rows of a list of an accumulation register that does not show Период, Регистратор and \
                     НомерСтроки",
                ));
            }
            if period_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = period_r.map_or(("Period", "Период"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                if let Some(period) = period_used {
                    fields.push(RowField {
                        id: period.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_DATE),
                        service: false,
                        column: Some(period_col.to_string()),
                        cell: Cell::Date,
                    });
                } else {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_DATE),
                        Some(period_col),
                        Cell::Date,
                    ));
                }
            }
            if rec_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = rec_r.map_or(("Recorder", "Регистратор"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                let rec_pat: Vec<BinNode> = recorders
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?;
                let rec_cell = Cell::AnyRef {
                    clsids: recorders.clone(),
                };
                if let Some(recorder) = rec_used {
                    fields.push(RowField {
                        id: recorder.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: rec_pat,
                        service: false,
                        column: Some(rec_col.to_string()),
                        cell: rec_cell,
                    });
                } else {
                    fields.push(service(en, ru, rec_pat, Some(rec_col), rec_cell));
                }
            }
            if let Some(line) = line_used {
                let (en, ru) = if line.en.is_some() {
                    ("LineNumber", "НомерСтроки")
                } else {
                    (line_col, line_col)
                };
                fields.push(RowField {
                    id: line.id,
                    en: en.into(),
                    ru: ru.into(),
                    pattern: vec![BinNode::List(vec![int(CODE_NUM), int(9), int(0), int(1)])],
                    service: false,
                    column: Some(line_col.to_string()),
                    cell: Cell::Num,
                });
            }
            rest(&mut fields, &["Period", "Recorder", "LineNumber"])?;
            main_field = if rec_used.is_some() {
                rec_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                    if own.is_some() {
                        String::new()
                    } else {
                        "Регистратор".to_string()
                    }
                })
            } else {
                String::new()
            };
            let mut a = vec![("key", key_name.to_string())];
            if let Some(v) = period_r.map_or(Some("Период".to_string()), |r| r.attr.clone()) {
                a.push(("period", v));
            }
            if let Some(v) = rec_r.map_or(Some("Регистратор".to_string()), |r| {
                r.attr.clone()
            }) {
                a.push(("owner", v));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            if let Some(v) = rec_r.map_or(Some("Регистратор".to_string()), |r| {
                r.attr.clone()
            }) {
                a.push(("registrator", v));
            }
            part_attrs = a;
            period_col_name = Some(period_col.to_string());
            key_column = None;
            catalog = false;
            from_end = true;
            pictures = if accum_balance {
                pictures_accumulation_register()
            } else {
                pictures_accumulation_turnovers()
            };
            normalize = false;
            order = format!("Т.{period_col}, Т.{rec_col}, Т.{line_col}");
        }
        MdKind::AccountingRegister => {
            let key = generated(o, "RecordKey")
                .ok_or_else(|| unobserved("the record key type of an accounting register"))?;
            let mut recorders: Vec<String> = cfg
                .objects
                .iter()
                .filter(|d| d.kind == MdKind::Document)
                .filter(|d| match d.prop("RegisterRecords") {
                    Some(MdValue::RefList(l)) => l.iter().any(|r| {
                        r.id == Some(o.id) || r.name == format!("AccountingRegister.{}", o.name)
                    }),
                    _ => false,
                })
                .filter_map(|d| generated(d, "Ref"))
                .collect();
            recorders.sort();
            let coa = super::generated::accnt_chart_of_accounts(cfg, o);
            let coct = super::generated::accnt_ext_dim_types_coct(cfg, o);
            accnt_corr = matches!(o.prop("Correspondence"), Some(MdValue::Bool(true)));
            accnt_has_rt = coa.is_none() || !accnt_corr;
            let has_adj = num_prop(o, "PeriodAdjustmentLength") > 0;
            let period_r = own.and_then(|m| m.period.as_ref());
            let rec_r = own.and_then(|m| m.registrator.as_ref());
            let period_col = period_r.map_or("Период", |r| r.col.as_str());
            let rec_col = rec_r.map_or("Регистратор", |r| r.col.as_str());
            let line_col = own
                .and_then(|m| m.line_number_col.as_deref())
                .unwrap_or("НомерСтроки");
            if let Some(ac) = own.and_then(|m| m.active_col.as_deref()) {
                active_col = ac.to_string();
            }
            if let Some(rt) = own.and_then(|m| m.record_type_col.as_deref()) {
                accum_rt_col = rt.to_string();
            }
            extra_select.push((format!("Т.{period_col}"), period_col.to_string()));
            if has_adj {
                extra_select.push((
                    "Т.УточнениеПериода".to_string(),
                    "УточнениеПериода".to_string(),
                ));
            }
            extra_select.push((format!("Т.{rec_col}"), rec_col.to_string()));
            extra_select.push((format!("Т.{line_col}"), line_col.to_string()));
            if picture {
                extra_select.push((format!("Т.{active_col}"), active_col.clone()));
            }
            let key_name = "СтрокаДинамическогоСписка.ГруппировкаСтроки";
            fields.push(service(
                key_name,
                key_name,
                ref_pattern(&key)?,
                None,
                Cell::AccumKey {
                    clsid: key,
                    recorders: recorders.clone(),
                    recorder_col: rec_col.to_string(),
                    line_col: line_col.to_string(),
                },
            ));
            let period_used = is_role_used("Period", period_r);
            let rec_used = is_role_used("Recorder", rec_r);
            let line_used = used
                .iter()
                .find(|f| f.ru == line_col || f.en == Some("LineNumber"));
            if period_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = period_r.map_or(("Period", "Период"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                if let Some(period) = period_used {
                    fields.push(RowField {
                        id: period.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: simple(CODE_DATE),
                        service: false,
                        column: Some(period_col.to_string()),
                        cell: Cell::Date,
                    });
                } else if !t.records_with_ext_dims {
                    fields.push(service(
                        en,
                        ru,
                        simple(CODE_DATE),
                        Some(period_col),
                        Cell::Date,
                    ));
                }
            }
            if has_adj && let Some(f) = is_used("PeriodAdjustment") {
                let digits = num_prop(o, "PeriodAdjustmentLength").max(1);
                fields.push(shown(
                    "PeriodAdjustment",
                    "УточнениеПериода",
                    f,
                    vec![BinNode::List(vec![
                        int(CODE_NUM),
                        int(i128::from(digits)),
                        int(0),
                        int(0),
                    ])],
                    Cell::Num,
                ));
            }
            if rec_r.is_none_or(|r| r.attr.is_some()) {
                let (en, ru) = rec_r.map_or(("Recorder", "Регистратор"), |r| {
                    (r.en.as_str(), r.ru.as_str())
                });
                let rec_pat: Vec<BinNode> = recorders
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?;
                let rec_cell = Cell::AnyRef {
                    clsids: recorders.clone(),
                };
                if let Some(recorder) = rec_used {
                    fields.push(RowField {
                        id: recorder.id,
                        en: en.into(),
                        ru: ru.into(),
                        pattern: rec_pat,
                        service: false,
                        column: Some(rec_col.to_string()),
                        cell: rec_cell,
                    });
                } else if !t.records_with_ext_dims {
                    fields.push(service(en, ru, rec_pat, Some(rec_col), rec_cell));
                }
            }
            if let Some(line) = line_used {
                let (en, ru) = if line.en.is_some() {
                    ("LineNumber", "НомерСтроки")
                } else {
                    (line_col, line_col)
                };
                fields.push(RowField {
                    id: line.id,
                    en: en.into(),
                    ru: ru.into(),
                    pattern: vec![BinNode::List(vec![int(CODE_NUM), int(9), int(0), int(1)])],
                    service: false,
                    column: Some(line_col.to_string()),
                    cell: Cell::Num,
                });
            }
            if let Some(f) = is_used("Active") {
                fields.push(shown(
                    "Active",
                    "Активность",
                    f,
                    simple(CODE_BOOL),
                    Cell::Bool,
                ));
            }
            if let Some(f) = is_used("RecordType") {
                fields.push(shown(
                    "RecordType",
                    "ВидДвижения",
                    f,
                    ref_pattern(CLSID_ACCOUNTING_RECORD_TYPE)?,
                    Cell::AccountingRecordType,
                ));
            }
            let mut handled_std: Vec<&str> = vec![
                "Period",
                "PeriodAdjustment",
                "Recorder",
                "LineNumber",
                "Active",
                "RecordType",
            ];
            if let Some(coa) = coa
                && let Some(coa_clsid) = generated(coa, "Ref")
            {
                for (en, ru) in [
                    ("Account", "Счет"),
                    ("AccountDr", "СчетДт"),
                    ("AccountCr", "СчетКт"),
                ] {
                    if let Some(f) = is_used(en) {
                        fields.push(shown(
                            en,
                            ru,
                            f,
                            ref_pattern(&coa_clsid)?,
                            Cell::Ref {
                                clsid: coa_clsid.clone(),
                            },
                        ));
                        handled_std.push(en);
                    }
                }
            }
            if let Some(coct) = coct {
                let coct_ref = generated(coct, "Ref");
                let coct_char = generated(coct, "Characteristic");
                let ext_cell = match coct.prop("Type") {
                    Some(MdValue::Type(td)) => Some(composite_cell(cfg, td)?),
                    _ => Some(Cell::Composite { clsids: Vec::new() }),
                };
                for f in used {
                    let Some(en) = f.en else { continue };
                    if en.starts_with("ExtDimensionType") {
                        if let Some(ref c) = coct_ref {
                            fields.push(shown(
                                en,
                                &f.ru,
                                f,
                                ref_pattern(c)?,
                                Cell::Ref { clsid: c.clone() },
                            ));
                            handled_std.push(en);
                        }
                    } else if en.starts_with("ExtDimension")
                        && let (Some(c), Some(cell)) = (coct_char.as_ref(), ext_cell.as_ref())
                    {
                        fields.push(shown(en, &f.ru, f, ref_pattern(c)?, cell.clone()));
                        handled_std.push(en);
                    }
                }
            }
            rest(&mut fields, &handled_std)?;
            if t.records_with_ext_dims {
                main_field = String::new();
                let mut a = vec![("key", key_name.to_string())];
                if picture {
                    a.push(("image", "StandardRowPicture".to_string()));
                }
                part_attrs = a;
            } else {
                main_field = if rec_used.is_some() {
                    rec_r.and_then(|r| r.attr.clone()).unwrap_or_else(|| {
                        if own.is_some() {
                            String::new()
                        } else {
                            "Регистратор".to_string()
                        }
                    })
                } else {
                    String::new()
                };
                let mut a = vec![("key", key_name.to_string())];
                if let Some(v) =
                    period_r.map_or(Some("Период".to_string()), |r| r.attr.clone())
                {
                    a.push(("period", v));
                }
                if let Some(v) = rec_r.map_or(Some("Регистратор".to_string()), |r| {
                    r.attr.clone()
                }) {
                    a.push(("owner", v));
                }
                if picture {
                    a.push(("image", "StandardRowPicture".to_string()));
                }
                if let Some(v) = rec_r.map_or(Some("Регистратор".to_string()), |r| {
                    r.attr.clone()
                }) {
                    a.push(("registrator", v));
                }
                part_attrs = a;
            }
            period_col_name = Some(period_col.to_string());
            key_column = None;
            catalog = false;
            from_end = true;
            pictures = if accnt_corr {
                picture_accnt_dt_ct_blue_red()
            } else {
                picture_accnt_dt_blue()
            };
            normalize = false;
            order = if has_adj {
                format!("Т.{period_col}, Т.УточнениеПериода, Т.{rec_col}, Т.{line_col}")
            } else {
                format!("Т.{period_col}, Т.{rec_col}, Т.{line_col}")
            };
        }
        _ => return Err(unobserved("the rows of a list of this kind")),
    }
    let appearance: Vec<super::dlist::CellAppearance> =
        if matches!(o.kind, MdKind::Document | MdKind::BusinessProcess)
            && appearance.iter().all(|a| {
                a.right == super::dlist::AppearanceRight::Any
                    || fields
                        .iter()
                        .any(|f| f.column.as_deref() == Some(a.left.as_str()))
            })
        {
            appearance.to_vec()
        } else {
            Vec::new()
        };
    if !appearance.is_empty() {
        let mut with = Vec::new();
        for f in fields.drain(..) {
            let cell = (!f.service).then(|| f.column.clone()).flatten();
            let (en, ru) = (f.en.clone(), f.ru.clone());
            with.push(f);
            if let Some(column) = cell {
                with.push(service(
                    &format!("{en}CellAppearance"),
                    &format!("{ru}ОформлениеЯчейки"),
                    simple(CODE_NUM),
                    None,
                    Cell::Appearance { column },
                ));
            }
        }
        fields = with;
    }
    if chars.iter().any(|c| c.multiple) {
        let mut with = Vec::new();
        for f in fields.drain(..) {
            let appearance = (!f.service).then(|| {
                service(
                    &format!("{}CellAppearance", f.en),
                    &format!("{}ОформлениеЯчейки", f.ru),
                    simple(CODE_NUM),
                    None,
                    Cell::CharAppearance {
                        kind: match &f.cell {
                            Cell::Characteristic { kind, .. } => Some(kind.clone()),
                            _ => None,
                        },
                    },
                )
            });
            with.push(f);
            with.extend(appearance);
        }
        fields = with;
    }
    if picture {
        fields.push(pic());
    }
    if let Some(r) = is_used("Ref")
        && let Some(f) = fields.iter_mut().find(|f| f.en == "Ref" && f.service)
    {
        f.service = false;
        f.id = r.id;
    }
    let in_all = |en: &str| all_used.iter().find(|f| f.en == Some(en));
    let hidden_ref = in_all("Ref")
        .filter(|_| is_used("Ref").is_none())
        .map(|r| r.id);
    for std_en in ["Owner", "DeletionMark", "Parent"] {
        if let Some(r) = is_used(std_en)
            && let Some(f) = fields.iter_mut().find(|f| f.en == std_en && f.service)
        {
            f.service = false;
            f.id = r.id;
        }
    }
    let first = all_used
        .iter()
        .map(|f| f.id)
        .chain(chars.iter().map(|c| c.id))
        .filter(|id| *id != super::dlist::REF_FIELD)
        .max()
        .unwrap_or(0)
        + 1;
    for (id, f) in (first..).zip(
        fields
            .iter_mut()
            .filter(|f| f.service && !(f.en == "Ref" && hidden_ref.is_some())),
    ) {
        f.id = id;
    }
    if let Some(id) = hidden_ref
        && let Some(f) = fields.iter_mut().find(|f| f.en == "Ref" && f.service)
    {
        f.id = id;
    }
    for f in fields
        .iter_mut()
        .filter(|f| f.service && t.cond.iter().any(|c| *c == f.ru || *c == f.en))
    {
        f.service = false;
    }
    let mut select: Vec<(String, String)> = Vec::new();
    for f in &fields {
        if let Some(c) = &f.column
            && !select.iter().any(|(_, a)| a == c)
        {
            select.push((format!("Т.{c}"), c.clone()));
        }
    }
    for (expr, alias) in extra_select {
        if !select.iter().any(|(_, a)| a == &alias) {
            select.push((expr, alias));
        }
    }
    if o.kind == MdKind::AccumulationRegister && picture && accum_balance {
        select.push((
            format!(
                "ВЫБОР КОГДА Т.{accum_rt_col} = ЗНАЧЕНИЕ(ВидДвиженияНакопления.Расход) ТОГДА ИСТИНА ИНАЧЕ ЛОЖЬ КОНЕЦ"
            ),
            expense_col.clone(),
        ));
    }
    if o.kind == MdKind::AccountingRegister && picture && accnt_has_rt {
        select.push((
            format!(
                "ВЫБОР КОГДА Т.{accum_rt_col} = ЗНАЧЕНИЕ(ВидДвиженияБухгалтерии.Кредит) ТОГДА ИСТИНА ИНАЧЕ ЛОЖЬ КОНЕЦ"
            ),
            expense_col.clone(),
        ));
    }
    let kind_word = kind_word(o.kind);
    Ok(Shape {
        user_filter: Vec::new(),
        compared: String::new(),
        data_params: Vec::new(),
        tables: Vec::new(),
        fields,
        part_attrs,
        period: None,
        period_col: period_col_name,
        request_namespaces: Vec::new(),
        key_column,
        hierarchical: t.hierarchical,
        with_parent,
        catalog,
        select,
        source: format!("{kind_word}.{}", o.name),
        from: source_of(t),
        order,
        from_end,
        by_page,
        picture,
        pictures,
        normalize_keys: normalize,
        main_field,
        manual: false,
        own_columns: Vec::new(),
        unseen: Vec::new(),
        appearance,
        cas: Default::default(),
        doc_pictures: Default::default(),
        doc_picture_base: 0,
        accum_pictures: Default::default(),
        accum_balance,
        info_subordinate,
        info_pictures: Default::default(),
        coa_pictures: Default::default(),
        accnt_pictures: Default::default(),
        accnt_corr,
        task_pictures: Default::default(),
        process_pictures: Default::default(),
        executed_col,
        state_cols,
        journal_doc_clsids,
        journal_unpostable_clsids,
        posted_col,
        marked_col,
        active_col,
        expense_col,
        own_allowed: own.is_some_and(|m| m.allowed),
        predefined_picture: false,
        group_parent: None,
        unpostable: o.kind == MdKind::Document
            && matches!(o.prop("Posting"), Some(MdValue::Text(p)) if p == "Deny"),

        on_get: None,
        char_appearance: chars.iter().any(|c| c.multiple),
        chars: chars
            .iter()
            .filter(|c| {
                c.values.is_some()
                    && (c.via.is_some()
                        || c.types
                            .iter()
                            .all(|t| ref_clsid(cfg, t.strip_prefix("cfg:").unwrap_or(t)).is_some()))
            })
            .cloned()
            .collect(),
        char_values: Default::default(),
        char_read: Default::default(),
        char_cas: Default::default(),
    })
}

#[derive(Clone)]
pub(crate) struct Row {
    cells: Vec<(String, Value)>,
    key: Option<String>,
    parent: Option<String>,
}

type PeriodBounds = (Option<BslDate>, Option<BslDate>);

fn period_bounds(
    ex: &mut Execution,
    p: &(String, String, String),
) -> Result<Option<PeriodBounds>, QueryError> {
    let (variant, start, end) = p;
    let date = |t: &str, end_of_day: bool| -> Option<BslDate> {
        let (d, tm) = t.split_once('T')?;
        let mut dp = d.split('-').map(|x| x.parse::<u32>().ok());
        let mut tp = tm.split(':').map(|x| x.parse::<u32>().ok());
        let date = BslDate::from_parts(
            dp.next()??,
            dp.next()??,
            dp.next()??,
            tp.next()??,
            tp.next()??,
            tp.next()??,
        )?;
        if date.ticks() == 0 {
            return None;
        }
        let parts = date.parts();
        let (h, m, s) = if end_of_day { (23, 59, 59) } else { (0, 0, 0) };
        BslDate::from_parts(parts.year, parts.month, parts.day, h, m, s)
    };
    let bounds = if variant.is_empty() || variant == "Custom" {
        (date(start, false), date(end, true))
    } else {
        let types = ex.runtime().types();
        let enum_type = types
            .by_name("ВариантСтандартногоПериода")
            .and_then(|t| types.catalog_type(t))
            .ok_or_else(|| unobserved("the variants of a standard period"))?;
        let manager = ex
            .system_enum(enum_type)
            .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
        let v = ex
            .get_member(&manager, variant)
            .map_err(|_| unobserved(format!("the standard period {variant} of a list")))?;
        let period = ex
            .construct_by_name("СтандартныйПериод", &mut [Arg::Val(v)])
            .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
        let mut bound = |name: &str| -> Result<Option<BslDate>, QueryError> {
            match ex
                .get_member(&period, name)
                .map_err(|e| QueryError::Code(super::exc_text(&e)))?
            {
                Value::Date(d) => Ok((d.ticks() != 0).then_some(d)),
                _ => Err(unobserved(format!(
                    "the {name} of the standard period {variant}"
                ))),
            }
        };
        (bound("ДатаНачала")?, bound("ДатаОкончания")?)
    };
    Ok((bounds.0.is_some() || bounds.1.is_some()).then_some(bounds))
}

fn fast_ref_uuid(app: &Application, v: &Value) -> Option<(bool, String)> {
    let rv = as_ref(v)?;
    if app.model().obj(rv.obj).kind == ObjKind::Enum {
        return None;
    }
    Some((rv.is_empty(), rv.id.to_uuid().to_string()))
}

fn parse_uuid_ref_id(s: &str) -> Option<ibschema::values::RefId> {
    brace::Guid::parse(s).map(ibschema::values::RefId::from_uuid)
}

fn reverse_unique_order(order: &str) -> Option<String> {
    let parts: Vec<&str> = order
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() || !parts.iter().any(|p| p.starts_with("Т.Ссылка")) {
        return None;
    }
    let rev: Vec<String> = parts
        .into_iter()
        .map(|p| {
            if let Some(base) = p.strip_suffix(" УБЫВ") {
                base.to_string()
            } else if let Some(base) = p.strip_suffix(" ВОЗР") {
                format!("{base} УБЫВ")
            } else {
                format!("{p} УБЫВ")
            }
        })
        .collect();
    Some(rev.join(", "))
}

struct ResultTable {
    sel: Value,
    len: usize,
    cols: Option<Vec<(String, Value)>>,
    key_col: Option<Value>,
}

impl ResultTable {
    fn open(ex: &mut Execution, s: &Shape, result: &Value) -> Result<Self, QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        let sel = ex
            .call_method(result, "Выбрать", &mut [], true)
            .map_err(code)?;
        let len = match ex
            .call_method(&sel, "Количество", &mut [], true)
            .map_err(code)?
        {
            Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
            _ => 0,
        };
        let mut cols = None;
        let mut key_col = None;
        if let Ok(columns) = ex.get_member(result, "Колонки") {
            let ncols = match ex
                .call_method(&columns, "Количество", &mut [], true)
                .map_err(code)?
            {
                Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
                _ => 0,
            };
            let mut by_name: HashMap<String, usize> = HashMap::with_capacity(ncols);
            for j in 0..ncols {
                let c = ex
                    .index_get(&columns, &Value::from(j as i64))
                    .map_err(code)?;
                if let Value::String(name) = ex.get_member(&c, "Имя").map_err(code)? {
                    by_name
                        .entry(bsl_prim::fold_name(&name.to_string_lossy()))
                        .or_insert(j);
                }
            }
            let mut resolved = Vec::with_capacity(s.select.len());
            let mut all_found = true;
            for (_, a) in &s.select {
                if let Some(&idx) = by_name.get(&bsl_prim::fold_name(a)) {
                    resolved.push((a.clone(), Value::from(idx as i64)));
                } else {
                    all_found = false;
                    break;
                }
            }
            if all_found {
                key_col = s
                    .key_column
                    .as_deref()
                    .and_then(|k| by_name.get(&bsl_prim::fold_name(k)).copied())
                    .map(|idx| Value::from(idx as i64));
                cols = Some(resolved);
            }
        }
        Ok(Self {
            sel,
            len,
            cols,
            key_col,
        })
    }

    fn reset(&self, ex: &mut Execution) -> Result<(), QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        ex.call_method(&self.sel, "Сбросить", &mut [], false)
            .map_err(code)?;
        Ok(())
    }

    fn next(&self, ex: &mut Execution) -> Result<bool, QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        Ok(matches!(
            ex.call_method(&self.sel, "Следующий", &mut [], true)
                .map_err(code)?,
            Value::Bool(true)
        ))
    }

    fn col_index(&self, col_name: &str) -> Option<Value> {
        let folded = bsl_prim::fold_name(col_name);
        self.cols
            .as_ref()?
            .iter()
            .find_map(|(a, idx)| (bsl_prim::fold_name(a) == folded).then(|| idx.clone()))
    }

    fn read_current_row(
        &self,
        ex: &mut Execution,
        app: &Application,
        cfg: &Configuration,
        s: &Shape,
    ) -> Result<Row, QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        let mut cells = Vec::with_capacity(s.select.len());
        if let Some(cols) = &self.cols {
            for (a, col_idx) in cols {
                let v = ex.index_get(&self.sel, col_idx).map_err(code)?;
                cells.push((a.clone(), v));
            }
        } else {
            for (_, a) in &s.select {
                let v = ex.get_member(&self.sel, a).map_err(code)?;
                cells.push((a.clone(), v));
            }
        }
        let key = match s.key_column.as_deref().and_then(|c| col(&cells, c)) {
            Some(k) => {
                if let Some((_, id)) = fast_ref_uuid(app, k) {
                    Some(id)
                } else {
                    let k = k.clone();
                    Some(xml_text(ex, &k)?)
                }
            }
            None => None,
        };
        let parent = match col(&cells, "Родитель").filter(|_| s.with_parent) {
            Some(p) => {
                if let Some((is_empty, id)) = fast_ref_uuid(app, p) {
                    if is_empty { None } else { Some(id) }
                } else {
                    let p = p.clone();
                    ref_uuid(ex, cfg, "", &p)?
                }
            }
            None => None,
        };
        Ok(Row { cells, key, parent })
    }

    fn read_all_rows(
        &self,
        ex: &mut Execution,
        app: &Application,
        cfg: &Configuration,
        s: &Shape,
    ) -> Result<Vec<Row>, QueryError> {
        self.reset(ex)?;
        let mut out = Vec::with_capacity(self.len);
        while self.next(ex)? {
            out.push(self.read_current_row(ex, app, cfg, s)?);
        }
        Ok(out)
    }

    fn read_indices(
        &self,
        ex: &mut Execution,
        app: &Application,
        cfg: &Configuration,
        s: &Shape,
        indices: impl IntoIterator<Item = usize>,
    ) -> Result<Vec<Row>, QueryError> {
        let wanted: Vec<usize> = indices.into_iter().collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut needed: Vec<usize> = wanted.clone();
        needed.sort_unstable();
        needed.dedup();
        let mut fetched: HashMap<usize, Row> = HashMap::with_capacity(needed.len());
        self.reset(ex)?;
        let mut need_pos = 0usize;
        let mut row_idx = 0usize;
        while need_pos < needed.len() && self.next(ex)? {
            if needed.get(need_pos) == Some(&row_idx) {
                fetched.insert(row_idx, self.read_current_row(ex, app, cfg, s)?);
                need_pos += 1;
            }
            row_idx += 1;
        }
        let mut out = Vec::with_capacity(wanted.len());
        for idx in wanted {
            if let Some(r) = fetched.remove(&idx) {
                out.push(r);
            }
        }
        Ok(out)
    }

    fn key_matches_current(
        &self,
        ex: &mut Execution,
        app: &Application,
        key_col: &Value,
        target: &str,
        target_ref: Option<ibschema::values::RefId>,
    ) -> Result<bool, QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        let v = ex.index_get(&self.sel, key_col).map_err(code)?;
        if let Some(rv) = as_ref(&v)
            && app.model().obj(rv.obj).kind != ObjKind::Enum
        {
            return Ok(match target_ref {
                Some(t) => rv.id == t,
                None => rv.id.to_uuid().to_string() == target,
            });
        }
        Ok(xml_text(ex, &v)? == target)
    }

    fn find_key_in(
        &self,
        ex: &mut Execution,
        app: &Application,
        target: &str,
        indices: Option<&[usize]>,
    ) -> Result<Option<usize>, QueryError> {
        let key_col = self
            .key_col
            .as_ref()
            .ok_or_else(|| QueryError::Code("key column missing".into()))?;
        let target_ref = parse_uuid_ref_id(target);
        self.reset(ex)?;
        match indices {
            Some(list) => {
                let mut pos = 0usize;
                let mut row_idx = 0usize;
                while pos < list.len() && self.next(ex)? {
                    if list.get(pos) == Some(&row_idx) {
                        if self.key_matches_current(ex, app, key_col, target, target_ref)? {
                            return Ok(Some(pos));
                        }
                        pos += 1;
                    }
                    row_idx += 1;
                }
            }
            None => {
                let mut i = 0usize;
                while self.next(ex)? {
                    if self.key_matches_current(ex, app, key_col, target, target_ref)? {
                        return Ok(Some(i));
                    }
                    i += 1;
                }
            }
        }
        Ok(None)
    }

    fn filter_search(
        &self,
        ex: &mut Execution,
        col_idx: &Value,
        matcher: &SearchMatcher,
    ) -> Result<Vec<usize>, QueryError> {
        let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
        let mut ref_cache: HashMap<RefValue, String> = HashMap::new();
        let mut matched = Vec::new();
        self.reset(ex)?;
        let mut i = 0usize;
        while self.next(ex)? {
            let v = ex.index_get(&self.sel, col_idx).map_err(code)?;
            if matches_search(ex, matcher, &v, &mut ref_cache)? {
                matched.push(i);
            }
            i += 1;
        }
        Ok(matched)
    }
}

fn simple_order_col(order: &str) -> Option<&str> {
    let (a, b) = order.split_once(',')?;
    if b.trim() != "Т.Ссылка" {
        return None;
    }
    let col = a.trim().strip_prefix("Т.")?;
    if col.is_empty() || col.contains(|c: char| c.is_whitespace() || c == '.' || c == ',') {
        return None;
    }
    Some(col)
}

fn sorted_col<'a>(t: &MainTable, col: &'a str) -> &'a str {
    let o = &t.object;
    let chart = o.kind == MdKind::ChartOfAccounts
        && matches!(o.prop("AutoOrderByCode"), Some(MdValue::Bool(true)))
        && t.standard.iter().any(|(en, _)| *en == "Order");
    match chart && bsl_prim::fold_name(col) == bsl_prim::fold_name("Код") {
        true => "Порядок",
        false => col,
    }
}

fn ref_type_ru(t: &MainTable) -> Option<String> {
    let prefix = match t.object.kind {
        MdKind::Document => "ДокументСсылка",
        MdKind::Catalog => "СправочникСсылка",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристикСсылка",
        MdKind::ChartOfAccounts => "ПланСчетовСсылка",
        MdKind::Task => "ЗадачаСсылка",
        MdKind::BusinessProcess => "БизнесПроцессСсылка",
        _ => return None,
    };
    Some(format!("{prefix}.{}", t.object.name))
}

struct SearchPushdown {
    conds: Vec<String>,
    params: Vec<(String, Value)>,
    exact: bool,
    empty: bool,
}

fn escape_like_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_' | '[') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn build_search_pushdown(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    col_name: &str,
    matcher: &SearchMatcher,
) -> Result<Option<SearchPushdown>, QueryError> {
    match matcher {
        SearchMatcher::Empty => Ok(None),
        SearchMatcher::DateDay(y, mo, d) => {
            let (Some(start), Some(end)) = (
                BslDate::from_parts(*y, *mo, *d, 0, 0, 0),
                BslDate::from_parts(*y, *mo, *d, 23, 59, 59),
            ) else {
                return Ok(None);
            };
            Ok(Some(SearchPushdown {
                conds: vec![
                    format!("Т.{col_name} >= &ПоискДНач"),
                    format!("Т.{col_name} <= &ПоискДКон"),
                ],
                params: vec![
                    ("ПоискДНач".to_string(), Value::Date(start)),
                    ("ПоискДКон".to_string(), Value::Date(end)),
                ],
                exact: true,
                empty: false,
            }))
        }
        SearchMatcher::Exact(val) => Ok(Some(SearchPushdown {
            conds: vec![format!("Т.{col_name} = &ПоискЗнач")],
            params: vec![("ПоискЗнач".to_string(), val.clone())],
            exact: true,
            empty: false,
        })),
        SearchMatcher::Str { raw, needle, comp } => {
            let cell = s
                .fields
                .iter()
                .find(|f| f.column.as_deref() == Some(col_name))
                .map(|f| f.cell.clone())
                .or_else(|| {
                    child_type(t.object, col_name).and_then(|td| cell_of_type(cfg, td).ok())
                });
            match cell {
                Some(Cell::Str) => {
                    if needle.chars().any(|c| matches!(c, 'ß' | 'İ' | 'ı')) {
                        return Ok(None);
                    }
                    let caseless = !raw.chars().any(|c| c.to_lowercase().ne(c.to_uppercase()));
                    match comp {
                        SearchComp::Exact if caseless => {
                            if raw.chars().any(|c| matches!(c, '\t' | '\n' | '\r')) {
                                return Ok(None);
                            }
                            Ok(Some(SearchPushdown {
                                conds: vec![format!("Т.{col_name} = &ПоискЗнач")],
                                params: vec![("ПоискЗнач".to_string(), Value::from(raw.as_str()))],
                                exact: false,
                                empty: false,
                            }))
                        }
                        SearchComp::Exact => {
                            let trimmed = raw.trim_end();
                            if trimmed.is_empty() {
                                return Ok(None);
                            }
                            let esc = escape_like_literal(trimmed);
                            let pat = format!("{esc}%");
                            Ok(Some(SearchPushdown {
                                conds: vec![format!(
                                    "Т.{col_name} ПОДОБНО &ПоискШаблон СПЕЦСИМВОЛ \"\\\""
                                )],
                                params: vec![(
                                    "ПоискШаблон".to_string(),
                                    Value::from(pat.as_str()),
                                )],
                                exact: false,
                                empty: false,
                            }))
                        }
                        SearchComp::StartsWith | SearchComp::Contains => {
                            if needle.is_empty() || needle.ends_with(' ') {
                                return Ok(None);
                            }
                            let esc = escape_like_literal(raw);
                            let pat = if *comp == SearchComp::StartsWith {
                                format!("{esc}%")
                            } else {
                                format!("%{esc}%")
                            };
                            Ok(Some(SearchPushdown {
                                conds: vec![format!(
                                    "Т.{col_name} ПОДОБНО &ПоискШаблон СПЕЦСИМВОЛ \"\\\""
                                )],
                                params: vec![(
                                    "ПоискШаблон".to_string(),
                                    Value::from(pat.as_str()),
                                )],
                                exact: false,
                                empty: false,
                            }))
                        }
                    }
                }
                Some(Cell::Ref { clsid }) => {
                    let Some(target) = cfg.objects.iter().find(|o| {
                        matches!(
                            o.kind,
                            MdKind::Catalog
                                | MdKind::ChartOfCharacteristicTypes
                                | MdKind::ChartOfAccounts
                        ) && generated(o, "Ref").as_deref() == Some(clsid.as_str())
                    }) else {
                        return Ok(None);
                    };
                    let (kind_kw, ref_prefix) = match target.kind {
                        MdKind::Catalog => ("Справочник", "СправочникСсылка"),
                        MdKind::ChartOfCharacteristicTypes => {
                            ("ПланВидовХарактеристик", "ПланВидовХарактеристикСсылка")
                        }
                        MdKind::ChartOfAccounts => ("ПланСчетов", "ПланСчетовСсылка"),
                        _ => return Ok(None),
                    };
                    const MAX_REF_SCAN: usize = 1000;
                    const MAX_REF_IN_LIST: usize = 256;
                    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
                    let text = format!(
                        "ВЫБРАТЬ ПЕРВЫЕ {} Т.Ссылка КАК Ссылка ИЗ {kind_kw}.{} КАК Т",
                        MAX_REF_SCAN + 1,
                        target.name,
                    );
                    let text = super::dlist::only_allowed(ex, &text);
                    let q = ex
                        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_ref()))])
                        .map_err(code)?;
                    let res = ex
                        .call_method(&q, "Выполнить", &mut [], true)
                        .map_err(code)?;
                    let sel = ex
                        .call_method(&res, "Выбрать", &mut [], true)
                        .map_err(code)?;
                    let len = match ex
                        .call_method(&sel, "Количество", &mut [], true)
                        .map_err(code)?
                    {
                        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
                        _ => 0,
                    };
                    if len > MAX_REF_SCAN {
                        return Ok(None);
                    }
                    let mut ref_cache: HashMap<RefValue, String> = HashMap::new();
                    let mut matched_refs: Vec<Value> = Vec::new();
                    let zero = Value::from(0i64);
                    while matches!(
                        ex.call_method(&sel, "Следующий", &mut [], true)
                            .map_err(code)?,
                        Value::Bool(true)
                    ) {
                        let v = ex.index_get(&sel, &zero).map_err(code)?;
                        if matches_search(ex, matcher, &v, &mut ref_cache)? {
                            matched_refs.push(v);
                            if matched_refs.len() > MAX_REF_IN_LIST {
                                return Ok(None);
                            }
                        }
                    }
                    if matches_search(ex, matcher, &Value::from(""), &mut ref_cache)?
                        && let Ok(empty_ref) = super::call::xml_value(
                            ex,
                            &format!("{ref_prefix}.{}", target.name),
                            EMPTY_UUID,
                        )
                    {
                        matched_refs.push(empty_ref);
                        if matched_refs.len() > MAX_REF_IN_LIST {
                            return Ok(None);
                        }
                    }
                    if matched_refs.is_empty() {
                        return Ok(Some(SearchPushdown {
                            conds: Vec::new(),
                            params: Vec::new(),
                            exact: true,
                            empty: true,
                        }));
                    }
                    let arr = ex.construct_by_name("Массив", &mut []).map_err(code)?;
                    for rv in matched_refs {
                        ex.call_method(&arr, "Добавить", &mut [Arg::Val(rv)], false)
                            .map_err(code)?;
                    }
                    Ok(Some(SearchPushdown {
                        conds: vec![format!("Т.{col_name} В (&ПоискСсылки)")],
                        params: vec![("ПоискСсылки".to_string(), arr)],
                        exact: true,
                        empty: false,
                    }))
                }
                _ => Ok(None),
            }
        }
    }
}

fn unique_query_param(existing: &[(String, Value)], base: &str) -> String {
    let collides = |cand: &str| {
        let cf = bsl_prim::fold_name(cand);
        existing.iter().any(|(n, _)| bsl_prim::fold_name(n) == cf)
    };
    if !collides(base) {
        return base.to_string();
    }
    let first = format!("_yc_{base}");
    if !collides(&first) {
        return first;
    }
    let mut k = 1usize;
    loop {
        let cand = format!("_yc_{base}_{k}");
        if !collides(&cand) {
            return cand;
        }
        k += 1;
    }
}

fn build_list_where(
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
    extra_conds: &[String],
    extra_params: &[(String, Value)],
) -> Result<(String, Vec<(String, Value)>), QueryError> {
    let mut filter: Vec<(String, bool)> = Vec::new();
    let mut params: Vec<(String, Value)> = s.data_params.clone();
    let owner_col = s
        .part_attrs
        .iter()
        .find(|(a, _)| *a == "owner")
        .map(|(_, c)| format!("Т.{c}"));
    let of_owner = |col: &str| owner_col.as_deref() == Some(col);
    for (i, (field, ty, val)) in open_filter.iter().enumerate() {
        if super::closed_columns::closes(ex, t, field)? {
            continue;
        }
        let col = t
            .fields
            .iter()
            .find(|f| f.en == Some(field.as_str()) || f.ru == *field)
            .map(|f| f.ru.as_str())
            .or_else(|| {
                t.standard
                    .iter()
                    .find(|(en, ru)| *en == field.as_str() || *ru == field.as_str())
                    .map(|(_, ru)| *ru)
            })
            .ok_or_else(|| unobserved(format!("the filter field {field} of {}", t.object.name)))?;
        let pname = unique_query_param(&params, &format!("Ф{i}"));
        let v = super::query::param_value(ex, ty, val)?;
        let col = format!("Т.{col}");
        filter.push((format!("{col} = &{pname}"), of_owner(&col)));
        params.push((pname, v));
    }
    let mut top = Vec::new();
    let open = super::closed_columns::open_filter(ex, t, &s.user_filter, &|_| None)?;
    top_filter_nodes(&open, &mut top);
    for n in top {
        let owner = match n {
            FilterNode::Item {
                field, comparison, ..
            } => {
                matches!(
                    comparison.as_str(),
                    "Equal"
                        | "NotEqual"
                        | "InList"
                        | "NotInList"
                        | "InListByHierarchy"
                        | "NotInListByHierarchy"
                ) && of_owner(&filter_column(t, field)?)
            }
            _ => false,
        };
        for c in user_filter_where(ex, t, std::slice::from_ref(n), &mut params)? {
            filter.push((c, owner));
        }
    }
    let folders = s.with_parent && s.part_attrs.iter().any(|(a, _)| *a == "folder");
    let mut conds = with_folders(filter, folders);
    conds.extend(extra_conds.iter().cloned());
    params.extend(extra_params.iter().cloned());
    if let Some((start, end)) = s.period {
        let col = s.period_col.as_deref().or_else(|| {
            s.part_attrs
                .iter()
                .find(|(a, _)| *a == "period")
                .map(|(_, c)| c.as_str())
        });
        if let Some(col) = col {
            for (bound, op, base_name) in
                [(start, ">=", "НачалоПериода"), (end, "<=", "КонецПериода")]
            {
                if let Some(d) = bound {
                    let pname = unique_query_param(&params, base_name);
                    conds.push(format!("Т.{col} {op} &{pname}"));
                    params.push((pname, Value::Date(d)));
                }
            }
        }
    }
    let where_clause = if conds.is_empty() {
        String::new()
    } else {
        format!(" ГДЕ {}", conds.join(" И "))
    };
    Ok((where_clause, params))
}

fn refuse_closed_key(t: &MainTable) -> Result<(), QueryError> {
    if t.closed.is_empty() {
        return Ok(());
    }
    let standard = |names: &[&str]| -> Vec<(Option<&'static str>, String)> {
        (t.standard.iter())
            .filter(|(en, _)| names.contains(en))
            .map(|(en, ru)| (Some(*en), ru.to_string()))
            .collect()
    };
    let key: Vec<(Option<&str>, String)> = match t.object.kind {
        MdKind::InformationRegister => {
            let dimensions = (t.object.children.iter())
                .filter(|c| c.tag == ChildTag::Dimension)
                .map(|c| (None, c.name.clone()));
            let subordinate = text_prop(t.object, "WriteMode") == Some("RecorderSubordinate");
            let of_recorder: &[&str] = if subordinate {
                &["Recorder", "LineNumber"]
            } else {
                &[]
            };
            standard(&["Period"])
                .into_iter()
                .chain(standard(of_recorder))
                .chain(dimensions)
                .collect()
        }
        MdKind::AccumulationRegister | MdKind::AccountingRegister | MdKind::CalculationRegister => {
            standard(&["Recorder", "LineNumber"])
        }
        _ => standard(&["Ref"]),
    };
    let closed: Vec<String> = (key.into_iter())
        .filter(|(en, ru)| t.closed.has(*en, ru))
        .map(|(_, ru)| ru)
        .collect();
    if closed.is_empty() {
        return Ok(());
    }
    Err(QueryError::Rows(format!(
        "Недостаточно прав доступа к полям: {}",
        closed.join(", ")
    )))
}

fn exec_list_table_with(
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
    extra_conds: &[String],
    extra_params: &[(String, Value)],
    top_limit: Option<(usize, Option<&str>)>,
) -> Result<ResultTable, QueryError> {
    let cols: Vec<String> = s
        .select
        .iter()
        .map(|(e, a)| format!("{e} КАК {a}"))
        .collect();
    refuse_closed_key(t)?;
    let (where_clause, params) =
        build_list_where(ex, s, t, open_filter, extra_conds, extra_params)?;
    let (top_clause, effective_order) = match top_limit {
        Some((limit, custom_order)) => (
            format!("ПЕРВЫЕ {limit} "),
            custom_order.unwrap_or(s.order.as_str()),
        ),
        None => (String::new(), s.order.as_str()),
    };
    let order = if effective_order.is_empty() {
        String::new()
    } else {
        format!(" УПОРЯДОЧИТЬ ПО {effective_order}")
    };
    let allowed = if s.own_allowed {
        "РАЗРЕШЕННЫЕ "
    } else {
        ""
    };
    let prelude = t.own.as_ref().map_or("", |o| o.prelude.as_str());
    let cols = cols.join(", ");
    let from = super::dlist::optional::source(
        ex,
        t,
        &s.from,
        &[&cols, &where_clause, &order, &s.compared],
    );
    let text = format!(
        "{prelude}ВЫБРАТЬ {allowed}{top_clause}{cols} ИЗ {from} КАК Т{where_clause}{order}"
    );
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let text = super::dlist::only_allowed(ex, &text);
    let q = ex
        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_ref()))])
        .map_err(code)?;
    for (pname, v) in params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(pname.as_str())), Arg::Val(v)],
            false,
        )
        .map_err(code)?;
    }
    let result = match super::dlist::execute(ex, &q) {
        Ok(r) => r,
        Err(QueryError::Code(msg))
            if s.own_allowed && msg.contains("P6-RecordLevelRestriction") =>
        {
            return Err(unobserved(
                "a dynamic list whose query has РАЗРЕШЕННЫЕ under record-level restrictions",
            ));
        }
        Err(e) => return Err(e),
    };
    ResultTable::open(ex, s, &result)
}

#[allow(clippy::too_many_arguments)]
fn lookup_anchor_key(
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
    extra_conds: &[String],
    extra_params: &[(String, Value)],
    ord_col: &str,
    ref_ty: &str,
    key_uuid: &str,
) -> Result<Option<(Value, Value)>, QueryError> {
    let key_col = s.key_column.as_deref().unwrap_or("Ссылка");
    let ref_val = super::call::xml_value(ex, ref_ty, key_uuid)?;
    let key_param = unique_query_param(&s.data_params, "Ключ");
    let mut conds = Vec::with_capacity(extra_conds.len() + 1);
    conds.push(format!("Т.{key_col} = &{key_param}"));
    conds.extend(extra_conds.iter().cloned());
    let mut params = Vec::with_capacity(extra_params.len() + 1);
    params.push((key_param, ref_val));
    params.extend(extra_params.iter().cloned());
    let (where_clause, all_params) = build_list_where(ex, s, t, open_filter, &conds, &params)?;
    let allowed = if s.own_allowed {
        "РАЗРЕШЕННЫЕ "
    } else {
        ""
    };
    let prelude = t.own.as_ref().map_or("", |o| o.prelude.as_str());
    let cols = format!("Т.{ord_col} КАК К0, Т.{key_col} КАК К1");
    let from = super::dlist::optional::source(ex, t, &s.from, &[&cols, &where_clause, &s.compared]);
    let text = format!(
        "{prelude}ВЫБРАТЬ {allowed}ПЕРВЫЕ 1 {cols} ИЗ {from} КАК Т{where_clause} УПОРЯДОЧИТЬ ПО К0, К1"
    );
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let text = super::dlist::only_allowed(ex, &text);
    let q = ex
        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_ref()))])
        .map_err(code)?;
    for (pname, v) in all_params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(pname.as_str())), Arg::Val(v)],
            false,
        )
        .map_err(code)?;
    }
    let result = ex
        .call_method(&q, "Выполнить", &mut [], true)
        .map_err(code)?;
    let sel = ex
        .call_method(&result, "Выбрать", &mut [], true)
        .map_err(code)?;
    if !matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        return Ok(None);
    }
    let k0 = ex.index_get(&sel, &Value::from(0i64)).map_err(code)?;
    let k1 = ex.index_get(&sel, &Value::from(1i64)).map_err(code)?;
    Ok(Some((k0, k1)))
}

fn exec_list_table_limited(
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
    top_limit: Option<(usize, Option<&str>)>,
) -> Result<ResultTable, QueryError> {
    exec_list_table_with(ex, s, t, open_filter, &[], &[], top_limit)
}

fn exec_list_table(
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
) -> Result<ResultTable, QueryError> {
    exec_list_table_limited(ex, s, t, open_filter, None)
}

fn read_all(
    ex: &mut Execution,
    app: &Application,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
) -> Result<Vec<Row>, QueryError> {
    if t.object.kind == MdKind::FilterCriterion {
        let cols: Vec<String> = s
            .select
            .iter()
            .map(|(e, a)| format!("{e} КАК {a}"))
            .collect();
        let mut params: Vec<(String, Value)> = Vec::new();
        for (field, ty, val) in open_filter {
            if field != "Значение" && field != "Value" {
                return Err(unobserved(format!(
                    "the filter {field} of the list of the filter criterion {}",
                    t.object.name
                )));
            }
            params.push((
                "Значение".to_string(),
                super::query::param_value(ex, ty, val)?,
            ));
        }
        if params.is_empty() {
            return Err(unobserved(format!(
                "the list of the filter criterion {} without its value",
                t.object.name
            )));
        }
        return read_criterion(ex, app, cfg, s, t, &cols, params);
    }
    let rt = exec_list_table(ex, s, t, open_filter)?;
    rt.read_all_rows(ex, app, cfg, s)
}

fn read_criterion(
    ex: &mut Execution,
    app: &Application,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    cols: &[String],
    params: Vec<(String, Value)>,
) -> Result<Vec<Row>, QueryError> {
    let mut groups: Vec<(&MdObject, Vec<String>)> = Vec::new();
    for (d, attr) in super::dlist::criterion_content(cfg, t.object) {
        match groups.iter_mut().find(|(x, _)| std::ptr::eq(*x, d)) {
            Some((_, attrs)) => attrs.push(attr),
            None => groups.push((d, vec![attr])),
        }
    }
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let stored = |k: &Option<String>| {
        let h: String = k
            .as_deref()
            .unwrap_or_default()
            .chars()
            .filter(|c| *c != '-')
            .collect();
        match (h.get(16..32), h.get(12..16), h.get(8..12), h.get(0..8)) {
            (Some(a), Some(b), Some(c), Some(d)) => format!("{a}{b}{c}{d}"),
            _ => h,
        }
    };
    let mut out = Vec::new();
    for (d, attrs) in groups {
        let cond: Vec<String> = attrs.iter().map(|a| format!("Т.{a} = &Значение")).collect();
        let text = format!(
            "ВЫБРАТЬ {} ИЗ Документ.{} КАК Т ГДЕ {}",
            cols.join(", "),
            d.name,
            cond.join(" ИЛИ ")
        );
        let text = super::dlist::only_allowed(ex, &text);
        let q = ex
            .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_ref()))])
            .map_err(code)?;
        for (pname, v) in &params {
            ex.call_method(
                &q,
                "УстановитьПараметр",
                &mut [Arg::Val(Value::from(pname.as_str())), Arg::Val(v.clone())],
                false,
            )
            .map_err(code)?;
        }
        let result = ex
            .call_method(&q, "Выполнить", &mut [], true)
            .map_err(code)?;
        let mut rows = read_result(ex, app, cfg, s, &result)?;
        rows.sort_by_key(|r| stored(&r.key));
        out.extend(rows);
    }
    Ok(out)
}

fn read_result(
    ex: &mut Execution,
    app: &Application,
    cfg: &Configuration,
    s: &Shape,
    result: &Value,
) -> Result<Vec<Row>, QueryError> {
    let rt = ResultTable::open(ex, s, result)?;
    rt.read_all_rows(ex, app, cfg, s)
}

fn col<'a>(row: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    row.iter().find(|(a, _)| a == name).map(|(_, v)| v)
}

fn xml_text(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    match ex.call_global("XMLСтрока", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(s)) => Ok(s.to_string_lossy()),
        Ok(_) => Ok(String::new()),
        Err(e) => Err(QueryError::Code(super::exc_text(&e))),
    }
}

fn group_id(
    ex: &mut Execution,
    cfg: &Configuration,
    clsid: &str,
    v: &Value,
) -> Result<String, QueryError> {
    Ok(ref_uuid(ex, cfg, clsid, v)?.unwrap_or_else(|| EMPTY_UUID.to_string()))
}

fn ref_uuid(
    ex: &mut Execution,
    cfg: &Configuration,
    clsid: &str,
    v: &Value,
) -> Result<Option<String>, QueryError> {
    let empty = ex
        .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
        .map(|b| matches!(b, Value::Bool(false)))
        .unwrap_or(true);
    if empty {
        return Ok(None);
    }
    let t = xml_text(ex, v)?;
    let owner = cfg
        .objects
        .iter()
        .find(|o| generated(o, "Ref").as_deref() == Some(clsid));
    if let Some(o) = owner.filter(|o| o.kind == MdKind::Enum) {
        let c = o
            .children
            .iter()
            .find(|c| c.tag == ChildTag::EnumValue && c.name == t)
            .ok_or_else(|| unobserved(format!("the value {t} of an enumeration")))?;
        return Ok(Some(c.id.to_string()));
    }
    Ok(Some(t))
}

fn ref_tables(app: &Application) -> Vec<(String, i128)> {
    let storage = app.store().storage();
    app.model()
        .config
        .objects
        .iter()
        .filter_map(|o| {
            let clsid = generated(o, "Ref")?;
            let n = storage
                .object(o.id)
                .and_then(|x| storage.ref_number(x.main))?;
            Some((clsid, i128::from(n)))
        })
        .collect()
}

fn table_of_clsid(s: &Shape, clsid: &str) -> Result<i128, QueryError> {
    s.tables
        .iter()
        .find(|(c, _)| c == clsid)
        .map(|(_, n)| *n)
        .ok_or_else(|| {
            unobserved(format!(
                "the table in the base of the reference type {clsid}"
            ))
        })
}

fn number_atom(v: &Value) -> BinNode {
    let t = match v {
        Value::Number(n) => n.to_string(),
        _ => "0".into(),
    };
    atom(Atom::numeric_text(&t).unwrap_or_else(|| Atom::int(0)))
}

fn date_ticks(v: &Value) -> i128 {
    match v {
        Value::Date(d) => i128::from(d.ticks()),
        _ => 0,
    }
}

fn account_type_index(v: &Value) -> Result<i128, QueryError> {
    if matches!(v, Value::Undefined | Value::Null) {
        return Ok(2);
    }
    bsl_stdlib::enums::as_enum_value(v)
        .filter(|e| platform_catalog::catalog().find_type("AccountType") == Some(e.type_idx()))
        .map(|e| i128::from(e.ordinal()))
        .ok_or_else(|| unobserved("a value of another type in the column of AccountType"))
}

fn value_clsid(
    ex: &mut Execution,
    cfg: &Configuration,
    clsids: &[String],
    v: &Value,
) -> Result<String, QueryError> {
    let named = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .and_then(|t| ex.get_member(&t, "ИмяТипа"))
        .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
    match named {
        Value::String(n) => ref_clsid(cfg, &n.to_string_lossy()),
        _ => None,
    }
    .filter(|c| clsids.contains(c))
    .ok_or_else(|| unobserved("a value of a type the field does not take in a list"))
}

fn uuid_text(ex: &mut Execution, v: &Value) -> Result<Option<String>, QueryError> {
    if !matches!(v, Value::Object(_)) {
        return Ok(None);
    }
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let x = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .map_err(code)?;
    if !matches!(ex.get_member(&x, "ИмяТипа").map_err(code)?, Value::String(n) if n.to_string_lossy() == "UUID")
    {
        return Ok(None);
    }
    match ex
        .call_global("Строка", &mut [Arg::Val(v.clone())])
        .map_err(code)?
    {
        Value::String(s) => Ok(Some(s.to_string_lossy())),
        _ => Ok(None),
    }
}

fn type_value_clsid(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> Result<String, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let x = ex
        .call_global("XMLТип", &mut [Arg::Val(v.clone())])
        .map_err(code)?;
    let (local, uri) = match (
        ex.get_member(&x, "ИмяТипа").map_err(code)?,
        ex.get_member(&x, "URIПространстваИмен").map_err(code)?,
    ) {
        (Value::String(n), Value::String(u)) => (n.to_string_lossy(), u.to_string_lossy()),
        _ => return Err(unobserved("a Type cell value without an XML type")),
    };
    if let Some(clsid) = match (uri.as_str(), local.as_str()) {
        ("http://www.w3.org/2001/XMLSchema", "boolean") => Some(CLSID_BOOL),
        ("http://www.w3.org/2001/XMLSchema", "decimal") => Some(CLSID_NUMBER),
        ("http://www.w3.org/2001/XMLSchema", "string") => Some(CLSID_STRING),
        ("http://www.w3.org/2001/XMLSchema", "dateTime") => Some(CLSID_DATE),
        ("http://www.w3.org/2001/XMLSchema", "base64Binary") => Some(CLSID_BINARY),
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "Null") => Some(CLSID_NULL),
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "Type") => Some(CLSID_TYPE),
        ("http://v8.1c.ru/data" | "http://v8.1c.ru/8.1/data/core", "TypeDescription") => {
            Some(TYPE_DESCRIPTION)
        }
        (ns, name) => platform_type_clsid(ns, name),
    } {
        return Ok(clsid.to_string());
    }
    if (uri.is_empty() || uri == "http://v8.1c.ru/8.1/data/enterprise/current-config")
        && let Some(clsid) = ref_clsid(cfg, &local)
    {
        return Ok(clsid);
    }
    Err(unobserved(format!(
        "a Type cell value {{{uri}}}{local} in a list"
    )))
}

fn plain_cell(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    cell: &Cell,
    v: &Value,
) -> Result<RowNode, QueryError> {
    Ok(RowNode::Node(BinNode::List(match cell {
        Cell::Bool => vec![
            int(CODE_BOOL),
            int(i128::from(matches!(v, Value::Bool(true)))),
        ],
        Cell::Str => {
            let s = match v {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            vec![int(CODE_STR), text(&s)]
        }
        Cell::Num => vec![int(CODE_NUM), number_atom(v)],
        Cell::Date => vec![int(CODE_DATE), int(date_ticks(v))],
        Cell::AccountType => {
            let idx = account_type_index(v)?;
            vec![int(CODE_REF), guid(CLSID_ACCOUNT_TYPE)?, int(idx)]
        }
        Cell::AccountingRecordType => {
            let name = match ex.call_global("Строка", &mut [Arg::Val(v.clone())]) {
                Ok(Value::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            };
            let idx = if name.eq_ignore_ascii_case("Credit") || name.eq_ignore_ascii_case("Кредит")
            {
                1
            } else {
                0
            };
            vec![int(CODE_REF), guid(CLSID_ACCOUNTING_RECORD_TYPE)?, int(idx)]
        }
        Cell::Type => match v {
            Value::Null => vec![int(CODE_NULL)],
            Value::Undefined => vec![int(CODE_UNDEF)],
            Value::Type(_) => {
                let clsid = type_value_clsid(ex, cfg, v)?;
                vec![int(CODE_TYPE), guid(&clsid)?]
            }
            _ => return Err(unobserved("a non-Type value in a Type cell of a list")),
        },
        Cell::Uuid => {
            let u = uuid_text(ex, v)?
                .ok_or_else(|| unobserved("a value other than a uuid in a uuid field of a list"))?;
            vec![int(CODE_REF), guid(CLSID_UUID)?, guid(&u)?]
        }
        Cell::TypeDesc => {
            let mut p = vec![text("Pattern")];
            p.extend(type_patterns(ex, cfg, v)?);
            vec![int(CODE_REF), guid(TYPE_DESCRIPTION)?, BinNode::List(p)]
        }
        Cell::Ref { clsid } => {
            let u = ref_uuid(ex, cfg, clsid, v)?;
            let value = match u {
                Some(u) => Atom::guid(
                    brace::Guid::parse(&u)
                        .ok_or_else(|| unobserved(format!("a uuid of a row: {u}")))?,
                ),
                None => Atom::int(0),
            };
            return Ok(RowNode::List(vec![
                RowNode::Node(int(CODE_REF)),
                RowNode::Node(guid(clsid)?),
                RowNode::Node(int(table_of_clsid(s, clsid)?)),
                RowNode::Glued(value),
            ]));
        }
        Cell::AnyRef { clsids } => {
            if matches!(v, Value::Undefined | Value::Null) {
                return Ok(RowNode::Node(BinNode::List(vec![int(CODE_UNDEF)])));
            }
            let clsid = value_clsid(ex, cfg, clsids, v)?;
            return plain_cell(ex, cfg, s, &Cell::Ref { clsid }, v);
        }
        Cell::Composite { clsids } => {
            return match v {
                Value::Null => Ok(RowNode::Node(BinNode::List(vec![int(CODE_NULL)]))),
                Value::Undefined => Ok(RowNode::Node(BinNode::List(vec![int(CODE_UNDEF)]))),
                Value::Bool(_) => plain_cell(ex, cfg, s, &Cell::Bool, v),
                Value::String(_) => plain_cell(ex, cfg, s, &Cell::Str, v),
                Value::Number(_) => plain_cell(ex, cfg, s, &Cell::Num, v),
                Value::Date(_) => plain_cell(ex, cfg, s, &Cell::Date, v),
                Value::Type(_) => plain_cell(ex, cfg, s, &Cell::Type, v),
                _ if uuid_text(ex, v)?.is_some() => plain_cell(ex, cfg, s, &Cell::Uuid, v),
                _ => {
                    let clsid = value_clsid(ex, cfg, clsids, v)?;
                    plain_cell(ex, cfg, s, &Cell::Ref { clsid }, v)
                }
            };
        }
        Cell::Picture
        | Cell::DocType { .. }
        | Cell::InfoKey { .. }
        | Cell::AccumKey { .. }
        | Cell::Appearance { .. }
        | Cell::Characteristic { .. }
        | Cell::CharAppearance { .. }
        | Cell::GroupKey { .. } => {
            return Err(unobserved("a computed cell as a value"));
        }
    })))
}

fn characteristic_cell(multiple: bool) -> Result<RowNode, QueryError> {
    let null = BinNode::List(vec![int(CODE_NULL)]);
    Ok(RowNode::Node(if multiple {
        BinNode::List(vec![
            int(CODE_REF),
            guid(CLSID_ARRAY)?,
            BinNode::List(vec![int(1), null]),
        ])
    } else {
        null
    }))
}

fn array_cell(items: Vec<RowNode>) -> Result<RowNode, QueryError> {
    let mut list = vec![RowNode::Node(int(items.len() as i128))];
    list.extend(items);
    Ok(RowNode::List(vec![
        RowNode::Node(int(CODE_REF)),
        RowNode::Node(guid(CLSID_ARRAY)?),
        RowNode::List(list),
    ]))
}

fn char_cas_number(cas: &std::cell::RefCell<Vec<String>>, text: String) -> i128 {
    let mut cas = cas.borrow_mut();
    let at = match cas.iter().position(|t| *t == text) {
        Some(at) => at,
        None => {
            cas.push(text);
            cas.len() - 1
        }
    };
    at as i128 + 1
}

fn push_ref(
    items: &mut Vec<(String, Vec<(String, String)>)>,
    clsid: String,
    id: String,
    pr: String,
) {
    match items.iter_mut().find(|(k, _)| *k == clsid) {
        Some((_, list)) => {
            if !list.iter().any(|(i, _)| *i == id) {
                list.push((id, pr));
            }
        }
        None => items.push((clsid, vec![(id, pr)])),
    }
}

fn presentations(ex: &mut Execution, values: &[Value]) -> Result<Vec<String>, QueryError> {
    values
        .iter()
        .map(|v| super::query::row_presentation(ex, v))
        .collect()
}

fn char_object<'r>(
    s: &Shape,
    c: &super::dlist::CharColumn,
    row: &'r [(String, Value)],
) -> Option<&'r Value> {
    match &c.via {
        Some(v) => col(row, v),
        None => s.key_column.as_deref().and_then(|k| col(row, k)),
    }
}

fn char_values_of(
    ex: &mut Execution,
    s: &Shape,
    row: &[(String, Value)],
    kind: &str,
) -> Result<Option<Vec<Value>>, QueryError> {
    let Some(c) = s.chars.iter().find(|c| c.kind.eq_ignore_ascii_case(kind)) else {
        return Ok(None);
    };
    let Some(r) = char_object(s, c, row).cloned() else {
        return Ok(None);
    };
    if matches!(r, Value::Null | Value::Undefined) {
        return Ok(Some(Vec::new()));
    }
    let id = xml_text(ex, &r)?.to_lowercase();
    if !s.char_read.borrow().contains(&id) {
        return Ok(None);
    }
    Ok(Some(
        s.char_values
            .borrow()
            .get(&(id, kind.to_string()))
            .cloned()
            .unwrap_or_default(),
    ))
}

fn read_char_values(ex: &mut Execution, s: &Shape, rows: &[&Row]) -> Result<(), QueryError> {
    if s.chars.is_empty() {
        return Ok(());
    }
    let mut refs = Vec::new();
    for r in rows {
        for c in &s.chars {
            let Some(v) = char_object(s, c, &r.cells) else {
                if c.via.is_some() {
                    return Err(unobserved(format!(
                        "the characteristic {} of a column the rows do not read",
                        c.kind
                    )));
                }
                continue;
            };
            if matches!(v, Value::Null | Value::Undefined) {
                continue;
            }
            let id = match (&c.via, &r.key) {
                (None, Some(k)) => k.to_lowercase(),
                (None, None) => continue,
                (Some(_), _) => xml_text(ex, v)?.to_lowercase(),
            };
            if s.char_read.borrow_mut().insert(id) {
                refs.push(v.clone());
            }
        }
    }
    if refs.is_empty() {
        return Ok(());
    }
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let mut tables: Vec<&super::dlist::CharValues> = Vec::new();
    for c in &s.chars {
        if let Some(v) = &c.values
            && !tables.contains(&v)
        {
            tables.push(v);
        }
    }
    for t in tables {
        let objects = ex.construct_by_name("Массив", &mut []).map_err(code)?;
        for r in &refs {
            ex.call_method(&objects, "Добавить", &mut [Arg::Val(r.clone())], false)
                .map_err(code)?;
        }
        let kinds = ex.construct_by_name("Массив", &mut []).map_err(code)?;
        for c in s.chars.iter().filter(|c| c.values.as_ref() == Some(t)) {
            let k = super::call::xml_value(
                ex,
                &format!("ПланВидовХарактеристикСсылка.{}", t.chart),
                &c.kind,
            )?;
            ex.call_method(&kinds, "Добавить", &mut [Arg::Val(k)], false)
                .map_err(code)?;
        }
        let order = t
            .order
            .as_ref()
            .map_or(String::new(), |o| format!(" УПОРЯДОЧИТЬ ПО Т.{o}"));
        let query = format!(
            "ВЫБРАТЬ Т.{} КАК Объект, Т.{} КАК Вид, Т.{} КАК Значение ИЗ {} КАК Т \
ГДЕ Т.{} В (&Объекты) И Т.{} В (&Виды){order}",
            t.object, t.kind, t.value, t.table, t.object, t.kind
        );
        let query = super::dlist::only_allowed(ex, &query);
        let q = ex
            .construct_by_name("Запрос", &mut [Arg::Val(Value::from(query.as_ref()))])
            .map_err(code)?;
        for (name, v) in [("Объекты", objects), ("Виды", kinds)] {
            ex.call_method(
                &q,
                "УстановитьПараметр",
                &mut [Arg::Val(Value::from(name)), Arg::Val(v)],
                false,
            )
            .map_err(code)?;
        }
        let result = ex
            .call_method(&q, "Выполнить", &mut [], true)
            .map_err(code)?;
        let sel = ex
            .call_method(&result, "Выбрать", &mut [], true)
            .map_err(code)?;
        while matches!(
            ex.call_method(&sel, "Следующий", &mut [], true)
                .map_err(code)?,
            Value::Bool(true)
        ) {
            let object = ex.get_member(&sel, "Объект").map_err(code)?;
            let kind = ex.get_member(&sel, "Вид").map_err(code)?;
            let value = ex.get_member(&sel, "Значение").map_err(code)?;
            let k = (
                xml_text(ex, &object)?.to_lowercase(),
                xml_text(ex, &kind)?.to_lowercase(),
            );
            s.char_values.borrow_mut().entry(k).or_default().push(value);
        }
    }
    Ok(())
}

fn picture_kind(s: &Shape, row: &[(String, Value)]) -> Result<PictureKind, QueryError> {
    let folder = col(row, "ЭтоГруппа").is_some_and(|v| matches!(v, Value::Bool(true)));
    let marked = col(row, "ПометкаУдаления").is_some_and(|v| matches!(v, Value::Bool(true)));
    let predefined = s.predefined_picture
        && col(row, "Предопределенный").is_some_and(|v| matches!(v, Value::Bool(true)));
    Ok(match (folder, marked, predefined) {
        (true, false, false) => PictureKind::Folder,
        (false, true, false) => PictureKind::MarkedItem,
        (false, false, false) => PictureKind::Item,
        (false, false, true) => PictureKind::PredefinedItem,
        (true, true, false) => PictureKind::MarkedFolder,
        _ => {
            return Err(unobserved(
                "the picture of a predefined folder or a predefined item marked for deletion",
            ));
        }
    })
}

fn portion_pictures(s: &Shape, p: &Portion) -> Result<Vec<PictureKind>, QueryError> {
    if !(s.catalog && s.picture) {
        return Ok(Vec::new());
    }
    if !s.hierarchical {
        let mut kinds: Vec<PictureKind> = Vec::new();
        for r in p.forward.iter().chain(p.backward.iter()) {
            let marked =
                col(&r.cells, "ПометкаУдаления").is_some_and(|v| matches!(v, Value::Bool(true)));
            let k = if marked {
                PictureKind::MarkedItem
            } else {
                PictureKind::Item
            };
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
        if !kinds.contains(&PictureKind::MarkedItem) {
            return Ok(Vec::new());
        }
        return Ok(kinds);
    }
    let mut kinds: Vec<PictureKind> = Vec::new();
    for r in p
        .forward
        .iter()
        .chain(p.chain.iter().map(|(_, r, _)| r))
        .chain(p.backward.iter())
        .chain(p.opened.iter().flat_map(|o| o.rows.iter()))
    {
        let k = picture_kind(s, &r.cells)?;
        if !kinds.contains(&k) {
            kinds.push(k);
        }
    }
    Ok(kinds)
}

fn row_doc_unpostable(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    row: &[(String, Value)],
) -> Result<bool, QueryError> {
    if s.journal_unpostable_clsids.is_empty() {
        return Ok(s.unpostable);
    }
    let key_col = s.key_column.as_deref().unwrap_or("Ссылка");
    let Some(r) = col(row, key_col) else {
        return Ok(false);
    };
    let clsid = value_clsid(ex, cfg, &s.journal_doc_clsids, r)?;
    Ok(s.journal_unpostable_clsids
        .iter()
        .any(|c| c.eq_ignore_ascii_case(&clsid)))
}

fn row_cells(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    row: &[(String, Value)],
    pictures: &[PictureKind],
) -> Result<RowNode, QueryError> {
    let mut cells = Vec::new();
    for f in &s.fields {
        let c = match &f.cell {
            Cell::Picture => {
                let marked =
                    col(row, &s.marked_col).is_some_and(|v| matches!(v, Value::Bool(true)));
                let is_doc = s.key_column.is_some()
                    && (s.source.starts_with("Документ.")
                        || s.source.starts_with("ЖурналДокументов."));
                let is_coa = s.source.starts_with("ПланСчетов.");
                let is_task = s.source.starts_with("Задача.");
                let is_process = s.source.starts_with("БизнесПроцесс.");
                if marked && !is_doc && !s.catalog && !is_coa && !is_task && !is_process {
                    return Err(unobserved("the picture of a row marked for deletion"));
                }
                let n = match s.key_column.as_deref() {
                    _ if is_task => {
                        match TaskPicture::of_row(row, &s.marked_col, &s.executed_col) {
                            Some(kind) => {
                                s.task_pictures
                                    .borrow()
                                    .iter()
                                    .position(|k| *k == kind)
                                    .map_or(0, |i| i as i128)
                                    + s.doc_picture_base
                            }
                            None => -1,
                        }
                    }
                    _ if is_process => {
                        let kind = ProcessPicture::of_row(row, &s.state_cols, &s.marked_col);
                        s.process_pictures
                            .borrow()
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    _ if is_coa => {
                        let kind = CoaPicture::of_row(row, &s.marked_col);
                        s.coa_pictures
                            .borrow()
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    _ if s.catalog && s.hierarchical => {
                        let kind = picture_kind(s, row)?;
                        pictures
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    _ if s.catalog && !pictures.is_empty() => {
                        let kind = if marked {
                            PictureKind::MarkedItem
                        } else {
                            PictureKind::Item
                        };
                        pictures
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    _ if s.catalog => s.doc_picture_base,
                    _ if s.info_subordinate => {
                        let inactive = matches!(col(row, &s.active_col), Some(Value::Bool(false)));
                        s.info_pictures
                            .borrow()
                            .iter()
                            .position(|k| *k == inactive)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    _ if s.source.starts_with("РегистрНакопления.") => {
                        match AccumPicture::of(row, s.accum_balance, &s.active_col, &s.expense_col)
                        {
                            Some(kind) => {
                                s.accum_pictures
                                    .borrow()
                                    .iter()
                                    .position(|k| *k == kind)
                                    .map_or(0, |i| i as i128)
                                    + s.doc_picture_base
                            }
                            None => -1,
                        }
                    }
                    _ if s.source.starts_with("РегистрБухгалтерии.") => {
                        let kind =
                            AccntPicture::of_row(row, s.accnt_corr, &s.active_col, &s.expense_col);
                        s.accnt_pictures
                            .borrow()
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    Some(_) if is_doc => {
                        let unpostable = row_doc_unpostable(ex, cfg, s, row)?;
                        let kind =
                            DocPicture::of_cols(row, unpostable, &s.posted_col, &s.marked_col);
                        s.doc_pictures
                            .borrow()
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                            + s.doc_picture_base
                    }
                    _ => 0,
                };
                RowNode::Node(BinNode::List(vec![int(CODE_NUM), int(n)]))
            }
            Cell::DocType { clsids } => {
                let key_col = s.key_column.as_deref().unwrap_or("Ссылка");
                let r = col(row, key_col).cloned().unwrap_or(Value::Undefined);
                let clsid = value_clsid(ex, cfg, clsids, &r)?;
                RowNode::Node(BinNode::List(vec![int(CODE_TYPE), guid(&clsid)?]))
            }
            Cell::AccumKey {
                clsid,
                recorders,
                recorder_col,
                line_col,
            } => {
                let recorder = col(row, recorder_col).cloned().unwrap_or(Value::Undefined);
                let line = col(row, line_col).cloned().unwrap_or(Value::Undefined);
                RowNode::List(vec![
                    RowNode::Node(int(CODE_REF)),
                    RowNode::Node(guid(clsid)?),
                    RowNode::List(vec![
                        RowNode::Node(int(0)),
                        plain_cell(
                            ex,
                            cfg,
                            s,
                            &Cell::AnyRef {
                                clsids: recorders.clone(),
                            },
                            &recorder,
                        )?,
                        RowNode::Node(number_atom(&line)),
                    ]),
                ])
            }
            Cell::InfoKey {
                clsid,
                dims,
                period_col,
                recorder,
            } => {
                let period = col(row, period_col).cloned().unwrap_or(Value::Undefined);
                let recorder = match recorder {
                    Some((clsids, column)) => {
                        let v = col(row, column).cloned().unwrap_or(Value::Undefined);
                        let clsids = clsids.clone();
                        match plain_cell(ex, cfg, s, &Cell::AnyRef { clsids }, &v)? {
                            RowNode::List(mut l) if l.len() == 4 => l.split_off(2),
                            _ => {
                                return Err(unobserved("the key of a record without its recorder"));
                            }
                        }
                    }
                    None => vec![RowNode::Node(int(0)), RowNode::Glued(Atom::int(0))],
                };
                let mut k: Vec<RowNode> = vec![
                    RowNode::Node(int(2)),
                    RowNode::Node(BinNode::List(vec![
                        int(CODE_DATE),
                        int(date_ticks(&period)),
                    ])),
                ];
                k.extend(recorder);
                k.push(RowNode::Node(int(dims.len() as i128)));
                for (qcol, cell) in dims {
                    let v = col(row, qcol).cloned().unwrap_or(Value::Undefined);
                    k.push(plain_cell(ex, cfg, s, cell, &v)?);
                }
                k.push(RowNode::Node(int(0)));
                k.push(RowNode::Node(int(0)));
                RowNode::List(vec![
                    RowNode::Node(int(CODE_REF)),
                    RowNode::Node(guid(clsid)?),
                    RowNode::List(k),
                ])
            }
            Cell::GroupKey {
                group,
                name0,
                name1,
                cell,
            } => {
                let v = col(row, group).cloned().unwrap_or(Value::Undefined);
                RowNode::List(vec![
                    RowNode::Node(int(1)),
                    RowNode::Node(guid(CLSID_GROUP_KEY)?),
                    RowNode::List(vec![
                        RowNode::Node(int(0)),
                        plain_cell(ex, cfg, s, cell, &v)?,
                        RowNode::Node(text(name0)),
                        RowNode::Node(text(name1)),
                        RowNode::Node(BinNode::List(vec![int(CODE_UNDEF)])),
                        RowNode::Node(int(0)),
                    ]),
                ])
            }
            Cell::Characteristic {
                multiple: false,
                kind,
                value: Some(cell),
                ..
            } => match char_values_of(ex, s, row, kind)?.and_then(|v| v.into_iter().next()) {
                Some(v) if !matches!(v, Value::Null | Value::Undefined) => {
                    plain_cell(ex, cfg, s, cell, &v)?
                }
                _ => characteristic_cell(false)?,
            },
            Cell::Characteristic {
                multiple,
                kind,
                clsids,
                ..
            } => match char_values_of(ex, s, row, kind)? {
                Some(values) if !values.is_empty() => {
                    let mut items = Vec::with_capacity(values.len());
                    for v in &values {
                        items.push(plain_cell(
                            ex,
                            cfg,
                            s,
                            &Cell::AnyRef {
                                clsids: clsids.clone(),
                            },
                            v,
                        )?);
                    }
                    array_cell(items)?
                }
                _ => characteristic_cell(*multiple)?,
            },
            Cell::CharAppearance { kind } => {
                let n = match kind {
                    Some(kind) => {
                        let values = char_values_of(ex, s, row, kind)?.unwrap_or_default();
                        let text = presentations(ex, &values)?.join(", ");
                        char_cas_number(&s.char_cas, text)
                    }
                    None => 0,
                };
                RowNode::Node(BinNode::List(vec![int(CODE_NUM), int(n)]))
            }
            Cell::Appearance { column } => {
                let k = cell_appearance(ex, s, row, column)?.unwrap_or(NO_APPEARANCE);
                let n = s
                    .cas
                    .borrow()
                    .iter()
                    .position(|i| *i == k)
                    .map_or(0, |p| p as i128);
                RowNode::Node(BinNode::List(vec![int(CODE_NUM), int(n)]))
            }
            other => {
                let v = f
                    .column
                    .as_deref()
                    .and_then(|c| col(row, c))
                    .cloned()
                    .unwrap_or(Value::Undefined);
                plain_cell(ex, cfg, s, other, &v)?
            }
        };
        let c = if s.group_parent.is_some() && !matches!(f.cell, Cell::GroupKey { .. }) {
            RowNode::List(vec![RowNode::Node(int(0)), c])
        } else {
            c
        };
        cells.push(c);
    }
    Ok(RowNode::List(cells))
}

enum RowNode {
    Node(BinNode),
    Glued(Atom),
    List(Vec<RowNode>),
}

fn write_rows(w: &mut Writer<Vec<u8>>, n: &RowNode) -> std::io::Result<()> {
    match n {
        RowNode::Node(b) => w.node(b),
        RowNode::Glued(a) => w.atom_joined(a),
        RowNode::List(items) => {
            w.open()?;
            for i in items {
                write_rows(w, i)?;
            }
            w.close()
        }
    }
}

fn encode_rows(n: &RowNode) -> Result<Vec<u8>, QueryError> {
    let mut w = Writer::new(Vec::new());
    write_rows(&mut w, n)
        .and_then(|()| w.finish())
        .map_err(|e| QueryError::Request(format!("the stream of the rows: {e}")))
}

fn descr_data(s: &Shape) -> Vec<u8> {
    if s.on_get.is_some()
        && let Some(k) = s.key_column.as_deref()
    {
        return descr_data_flags(&s.fields, |f| {
            if f.column.as_deref() == Some(k) && !f.service {
                1
            } else if f.service {
                2
            } else {
                0
            }
        });
    }
    descr_data_of(&s.fields)
}

fn descr_data_of(of: &[RowField]) -> Vec<u8> {
    descr_data_flags(of, |f| if f.service { 2 } else { 0 })
}

fn descr_data_flags(of: &[RowField], flag: impl Fn(&RowField) -> i128) -> Vec<u8> {
    let mut fields = vec![int(0), int(of.len() as i128)];
    for f in of {
        let mut pattern = vec![text("Pattern")];
        pattern.extend(f.pattern.iter().cloned());
        fields.push(BinNode::List(vec![
            BinNode::List(vec![int(i128::from(f.id))]),
            text(&f.en),
            text(&f.ru),
            BinNode::List(vec![int(0), int(0), BinNode::List(pattern)]),
            int(flag(f)),
            int(0),
            int(0),
        ]));
    }
    encode_all(&[BinNode::List(vec![
        int(0),
        int(1),
        BinNode::List(vec![int(0), BinNode::List(fields), text("DynamicListRow")]),
        int(0),
        int(0),
        int(0),
        int(0),
    ])])
}

fn descr_asked(s: &Shape, ask: &ListAsk) -> bool {
    ask.need_descr || (ask.digest.as_deref()).is_some_and(|d| d != descr_digest(&descr_data(s)))
}

fn descr_digest(data: &[u8]) -> String {
    use sha2::Digest;
    let d = sha2::Sha256::digest(data);
    base64_lines(&d[..20])
}

#[derive(Debug, Clone)]
pub(crate) struct ListRef {
    pub(crate) table: i32,
    pub(crate) main: String,
    pub(crate) own_query: Option<String>,
    pub(crate) cond: Vec<String>,
    pub(crate) probe_values: Vec<(String, Value)>,
    pub(crate) no_auto_fill: std::cell::Cell<bool>,
    pub(crate) used: std::cell::RefCell<Vec<ListField>>,
    pub(crate) hidden: std::cell::RefCell<Vec<u32>>,
    pub(crate) closed: super::rights::ClosedFields,
    pub(crate) picture: bool,
    pub(crate) manual: Option<ManualRef>,
    pub(crate) appearance: Vec<super::dlist::CellAppearance>,
    pub(crate) open_filter: Vec<(String, String, String)>,
    pub(crate) group_field: Option<String>,
    pub(crate) form: brace::Guid,
    pub(crate) attr: String,
    pub(crate) dlp: String,
    pub(crate) quick: std::cell::RefCell<Option<super::dlist::QuickItems>>,
    pub(crate) restricted: bool,
    pub(crate) user_order: std::cell::RefCell<Vec<(String, bool)>>,
    pub(crate) user_parts: std::cell::RefCell<Option<Vec<UserPart>>>,
    pub(crate) form_order: std::cell::RefCell<super::dlist_order::ListOrder>,
    pub(crate) user_filter: std::cell::RefCell<Vec<FilterNode>>,
    pub(crate) settings_filter: std::cell::RefCell<SettingsFilter>,
    pub(crate) user_given: std::cell::RefCell<Option<UserFilter>>,
    pub(crate) composer_user: std::cell::RefCell<Result<Option<String>, String>>,
    pub(crate) user_settings_xml: std::cell::RefCell<Option<String>>,
    pub(crate) variant_xml: std::cell::RefCell<Option<String>>,
    pub(crate) sent_settings: std::cell::RefCell<Option<String>>,
    pub(crate) not_applied: NotApplied,
    pub(crate) refused_at: std::cell::Cell<Option<std::time::Instant>>,
    pub(crate) written: std::cell::RefCell<Option<Vec<u8>>>,
    pub(crate) sent_version: std::cell::Cell<Option<u32>>,
    pub(crate) from_pool: bool,
    pub(crate) chars: Vec<super::dlist::CharColumn>,
    pub(crate) code_query: std::cell::RefCell<Option<String>>,
    pub(crate) compared: std::cell::RefCell<Vec<super::dlist::Compared>>,
    pub(crate) compared_unknown: std::cell::Cell<bool>,
    pub(crate) described: Vec<super::dlist::Compared>,
    pub(crate) opened_flat: bool,
    pub(crate) opened_tree: bool,
}

impl ListRef {
    pub(crate) fn take_user_filter(&self, user: Option<&UserFilter>) {
        let mut next = self.settings_filter.borrow().nodes(user);
        let mut now = self.user_filter.borrow_mut();
        next.extend(now.drain(..).filter(|n| matches!(n, FilterNode::Fixed(_))));
        *now = next;
        let copy = self.settings_filter.borrow().copy();
        *self.user_given.borrow_mut() = user.map(|u| {
            let mut u = u.clone();
            for (id, own) in copy.own {
                if !u.own.iter().any(|(i, _)| i.eq_ignore_ascii_case(&id)) {
                    u.own.push((id, own));
                }
            }
            u
        });
    }

    fn take_settings_filter(&self, sent: &SettingsFilter) {
        let given = self.user_given.borrow().clone();
        let user = given.unwrap_or_else(|| self.settings_filter.borrow().copy());
        *self.settings_filter.borrow_mut() = sent.clone();
        self.take_user_filter(Some(&user));
        *self.user_given.borrow_mut() = Some(user);
    }

    fn with_settings_filter(
        &self,
        sent: Option<&SettingsFilter>,
        user: impl FnOnce() -> Result<(), QueryError>,
    ) -> Result<(), QueryError> {
        let settings = self.settings_filter.borrow().clone();
        let rows = self.user_filter.borrow().clone();
        let given = self.user_given.borrow().clone();
        if let Some(sent) = sent {
            self.take_settings_filter(sent);
        }
        let done = user();
        if done.is_err() {
            *self.settings_filter.borrow_mut() = settings;
            *self.user_filter.borrow_mut() = rows;
            *self.user_given.borrow_mut() = given;
        }
        done
    }

    fn has_user_order(&self, id: &str) -> bool {
        !id.is_empty()
            && match &*self.user_parts.borrow() {
                Some(parts) => parts.iter().any(|p| p.kind == "Order" && p.id == id),
                None => self.variant_xml.borrow().is_some(),
            }
    }

    pub(crate) fn sync_composer(&self, ex: &mut Execution, v: &Value) {
        let sent = self.sent_settings.borrow().clone();
        let now = sent.or_else(|| self.variant_xml.borrow().clone());
        if matches!(&*self.composer_user.borrow(), Ok(had) if *had == now) {
            return;
        }
        let done = self.give_user_settings(ex, v, now.as_deref());
        *self.composer_user.borrow_mut() = done.map(|()| now);
    }

    pub(crate) fn take_compared(&self, ex: &mut Execution, v: &Value) {
        let own = self.code_query.borrow().clone();
        if !(own.as_ref().or(self.own_query.as_ref())).is_some_and(|q| q.contains('{')) {
            return;
        }
        self.sync_composer(ex, v);
        let read = |ex: &mut Execution| -> Result<_, bsl_vm::Exception> {
            let composer = ex.get_member(v, "КомпоновщикНастроек")?;
            let settings = match ex.call_method(&composer, "ПолучитьНастройки", &mut [], true)
            {
                Ok(s) => s,
                Err(_) => ex.get_member(&composer, "Настройки")?,
            };
            super::dlist::compared_fields(ex, &settings)
        };
        match read(ex) {
            Ok(items) => {
                self.compared_unknown.set(false);
                *self.compared.borrow_mut() = items;
            }
            Err(e) => {
                self.compared_unknown.set(true);
                eprintln!(
                    "yellowcode: the conditional appearance of the list {} is not read, its query stays whole: {}",
                    self.attr,
                    super::exc_text(&e)
                );
            }
        }
    }

    fn compared_text(&self) -> String {
        if self.compared_unknown.get() {
            return super::dlist::optional::WHOLE.to_string();
        }
        let used = self.used.borrow();
        let given = |f: &String| {
            let head = f.split('.').next().unwrap_or(f);
            used.iter()
                .any(|u| u.ru == head || u.en.is_some_and(|en| en == head))
        };
        (self.compared.borrow().iter().chain(&self.described))
            .filter(|(shown, _)| shown.is_empty() || shown.iter().any(given))
            .flat_map(|(_, compared)| compared)
            .map(|f| format!(" Т.{}", f.split('.').next().unwrap_or(f)))
            .collect()
    }

    fn give_user_settings(
        &self,
        ex: &mut Execution,
        v: &Value,
        xml: Option<&str>,
    ) -> Result<(), String> {
        let composer = ex
            .get_member(v, "КомпоновщикНастроек")
            .map_err(|e| super::exc_text(&e))?;
        let Some(xml) = xml else {
            dcs_objects::clear_user_settings(&composer);
            return match ex.get_member(&composer, "ПользовательскиеНастройки")
            {
                Ok(_) => Ok(()),
                Err(e) => Err(super::exc_text(&e)),
            };
        };
        let content = prefixed_user_settings_content(xml).map_err(|e| format!("{e:?}"))?;
        let text = format!(
            "<dcsset:userSettings {}>{content}</dcsset:userSettings>",
            answer_ns()
        );
        let user = dcs_objects::user_settings_from_xml(ex, text.as_bytes())
            .map_err(|e| super::exc_text(&ex.call_error(e)))?;
        ex.call_method(
            &composer,
            "ЗагрузитьПользовательскиеНастройки",
            &mut [Arg::Val(user)],
            false,
        )
        .map_err(|e| super::exc_text(&e))?;
        Ok(())
    }

    pub(crate) fn flat_without_owner(
        &self,
        cfg: &Configuration,
        t: &MainTable,
    ) -> Result<bool, QueryError> {
        if !t.hierarchical || owner_clsids(cfg, t.object)?.is_empty() {
            return Ok(false);
        }
        let own = t.own.as_ref().and_then(|o| o.owner.as_ref());
        let same = super::dlist::same_word;
        let is_owner = |f: &str| {
            same(f, "Владелец") || same(f, "Owner") || own.is_some_and(|o| same(&o.col, f))
        };
        let user = self.user_filter.borrow();
        let mut top = Vec::new();
        top_filter_nodes(&user, &mut top);
        Ok(!self.open_filter.iter().any(|(f, _, _)| is_owner(f))
            && !top
                .iter()
                .any(|n| matches!(n, FilterNode::Item { field, .. } if is_owner(field))))
    }
}

fn top_filter_nodes<'n>(nodes: &'n [FilterNode], out: &mut Vec<&'n FilterNode>) {
    for n in nodes {
        match n {
            FilterNode::Fixed(items) => top_filter_nodes(items, out),
            n => out.push(n),
        }
    }
}

fn with_folders(conds: Vec<(String, bool)>, folders: bool) -> Vec<String> {
    if !folders || conds.is_empty() {
        return conds.into_iter().map(|(c, _)| c).collect();
    }
    let mut owner = None;
    let mut others = Vec::new();
    for (c, of_owner) in conds {
        if of_owner && owner.is_none() {
            owner = Some(c);
        } else {
            others.push(c);
        }
    }
    let mut out = Vec::new();
    if !others.is_empty() {
        out.push(format!("({} ИЛИ Т.ЭтоГруппа)", others.join(" И ")));
    }
    out.extend(owner);
    out
}

fn filter_fields(nodes: &[FilterNode]) -> Vec<String> {
    fn add(path: &str, out: &mut Vec<String>) {
        let first = path.split('.').next().unwrap_or(path);
        if !out.iter().any(|x| x == first) {
            out.push(first.to_string());
        }
    }
    fn walk(nodes: &[FilterNode], out: &mut Vec<String>) {
        for n in nodes {
            match n {
                FilterNode::Item { field, right, .. } => {
                    add(field, out);
                    if let FilterValue::Field(f) = right {
                        add(f, out);
                    }
                }
                FilterNode::Group { items, .. } | FilterNode::Fixed(items) => walk(items, out),
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    out
}

fn list_table<'c>(
    ex: &mut Execution,
    cfg: &'c Configuration,
    l: &ListRef,
) -> Result<MainTable<'c>, QueryError> {
    let mut t = super::dlist::main_table(cfg, &l.main)?;
    t.closed = super::closed_columns::of_object(ex, t.object);
    let code_query = l.code_query.borrow().clone();
    if let Some(q) = code_query.as_ref().or(l.own_query.as_ref()) {
        let attr = super::dlist::ListAttr {
            table_own: true,
            query_text: Some(q.clone()),
            code_values: l.probe_values.clone(),
            no_auto_fill: l.no_auto_fill.get(),
            filter_fields: filter_fields(&l.user_filter.borrow()),
            ..Default::default()
        };
        super::dlist::with_own_query(ex, &mut t, &attr)?;
        t.cond = l.cond.clone();
    }
    Ok(t)
}

#[derive(Debug, Clone)]
pub(crate) struct ManualRef {
    pub(crate) form: brace::Guid,
    pub(crate) attr: String,
    pub(crate) order: String,
}

struct Portion<'r> {
    forward: Vec<&'r Row>,
    backward: Vec<&'r Row>,
    backward_asked: bool,
    fif: bool,
    lil: bool,
    backward_fif: bool,
    backward_lil: bool,
    level: &'static str,
    parent: Option<String>,
    chain: Vec<(Option<String>, &'r Row, bool)>,
    opened: Vec<OpenedPart<'r>>,
}

fn opened_parts<'r>(
    all: &'r [Row],
    expanded: &[String],
    main: Option<&str>,
    page: usize,
) -> Vec<OpenedPart<'r>> {
    let parent_of = |k: &str| -> Option<Option<&str>> {
        all.iter()
            .find(|r| r.key.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(k)))
            .map(|r| r.parent.as_deref())
    };
    let mut excluded: Vec<String> = Vec::new();
    let mut cur = main.map(str::to_string);
    while let Some(k) = cur {
        cur = parent_of(&k).flatten().map(str::to_string);
        excluded.push(k.to_lowercase());
    }
    let limit = portion_limit(page);
    let mut out = Vec::new();
    for v in expanded.iter().rev() {
        if v == EMPTY_UUID || excluded.contains(v) {
            continue;
        }
        let Some(mut up) = parent_of(v) else {
            continue;
        };
        let mut level = 0;
        while let Some(p) = up {
            level += 1;
            up = parent_of(p).flatten();
            if level > all.len() {
                break;
            }
        }
        let key = all
            .iter()
            .find_map(|r| r.key.as_deref().filter(|x| x.eq_ignore_ascii_case(v)))
            .unwrap_or(v)
            .to_string();
        let children: Vec<&Row> = all
            .iter()
            .filter(|r| {
                r.parent
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&key))
            })
            .collect();
        let lil = children.len() < page;
        out.push(OpenedPart {
            level,
            parent: key,
            rows: children.into_iter().take(limit).collect(),
            lil,
        });
    }
    out
}

struct OpenedPart<'r> {
    level: usize,
    parent: String,
    rows: Vec<&'r Row>,
    lil: bool,
}

#[allow(clippy::too_many_arguments)]
fn write_part(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    tag: &str,
    mut attrs: Vec<(&'static str, String)>,
    descr: bool,
    rows: &[&Row],
    parent: Option<&str>,
    pictures: &[PictureKind],
) -> Result<(), QueryError> {
    if descr {
        attrs.extend(s.part_attrs.iter().cloned());
        if !s.main_field.is_empty() {
            attrs.push(("mainField", s.main_field.clone()));
        }
    }
    let a: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(out, tag, &a, false);
    if descr {
        if s.catalog && s.hierarchical && !s.items_hierarchy() {
            let mut fu: Vec<(String, &str)> = Vec::new();
            for f in s.fields.iter().filter(|f| !f.service) {
                if s.manual {
                    if s.unseen.contains(&f.ru) {
                        continue;
                    }
                    if f.en == f.ru {
                        let own = s.own_columns.contains(&f.ru);
                        fu.push((f.ru.clone(), if own { "0" } else { "2" }));
                    } else if f.en != "IsFolder" {
                        fu.push((f.en.clone(), "2"));
                        fu.push((f.ru.clone(), "2"));
                    }
                    continue;
                }
                if f.en == f.ru {
                    fu.push((f.ru.clone(), "0"));
                } else {
                    fu.push((f.en.clone(), "2"));
                    fu.push((f.ru.clone(), "2"));
                }
            }
            fu.sort();
            for (n, u) in &fu {
                leaf(out, "fu", &[("n", n), ("u", u)], "");
            }
        }
        leaf(out, "dataName", &[], "DynamicListRow");
        let dd = descr_data(s);
        leaf(out, "dataDescrData", &[], &base64_lines(&dd));
        leaf(out, "dataDescrDigest", &[], &descr_digest(&dd));
    }
    if let Some(g) = &s.group_parent {
        out.push_str("<rowsParent xsi:type=\"dl:DynamicalListGroupRow\">");
        out.push_str(g);
        out.push_str("</rowsParent>");
    } else if s.with_parent {
        let ty = super::dlist::ref_xml_type(t.object);
        leaf(
            out,
            "rowsParent",
            &[("xsi:type", &ty)],
            parent.unwrap_or(EMPTY_UUID),
        );
    }
    let mut cells = vec![
        RowNode::Node(int(i128::from(s.group_parent.is_some()))),
        RowNode::Node(int(rows.len() as i128)),
    ];
    read_char_values(ex, s, rows)?;
    for r in rows {
        cells.push(row_cells(ex, cfg, s, &r.cells, pictures)?);
    }
    if !(s.manual && !s.hierarchical && rows.is_empty())
        && !(s.catalog && !s.hierarchical && tag == "forward" && rows.is_empty())
        && !(s.source.starts_with("ПланСчетов.") && tag == "forward" && rows.is_empty())
        && !(s.with_parent && tag == "forward" && rows.is_empty())
        && !(s.period.is_some() && tag == "forward" && rows.is_empty())
        && !(s.group_parent.is_some() && rows.is_empty())
    {
        leaf(
            out,
            "rowsData",
            &[],
            &base64_lines(&encode_rows(&RowNode::List(cells))?),
        );
    }
    end(out, tag);
    Ok(())
}

const EMPTY_UUID: &str = "00000000-0000-0000-0000-000000000000";

fn write_portion(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    p: &Portion,
    descr: bool,
) -> Result<(), QueryError> {
    if let Some(h) = &s.on_get {
        if !p.backward.is_empty() || !p.chain.is_empty() {
            return Err(unobserved(
                "the event OnGetDataAtServer on a portion with rows before its position",
            ));
        }
        let mut rows: Vec<Row> = p.forward.iter().map(|r| (*r).clone()).collect();
        if !rows.is_empty() {
            h.run(ex, &mut rows)?;
        }
        let changed = Portion {
            backward_lil: p.backward_lil,
            forward: rows.iter().collect(),
            backward: Vec::new(),
            backward_asked: p.backward_asked,
            fif: p.fif,
            lil: p.lil,
            backward_fif: p.backward_fif,
            level: p.level,
            parent: p.parent.clone(),
            chain: Vec::new(),
            opened: Vec::new(),
        };
        return write_portion_rows(out, ex, cfg, s, t, &changed, descr);
    }
    write_portion_rows(out, ex, cfg, s, t, p, descr)
}

fn write_portion_rows(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    p: &Portion,
    descr: bool,
) -> Result<(), QueryError> {
    let pictures = portion_pictures(s, p)?;
    let all: Vec<&Row> = p
        .forward
        .iter()
        .chain(p.chain.iter().map(|(_, r, _)| r))
        .chain(p.backward.iter())
        .chain(p.opened.iter().flat_map(|o| o.rows.iter()))
        .copied()
        .collect();
    read_char_values(ex, s, &all)?;
    s.char_cas.borrow_mut().clear();
    let mut cas = Vec::new();
    if !s.appearance.is_empty() {
        let columns: Vec<&str> = s
            .fields
            .iter()
            .filter_map(|f| match &f.cell {
                Cell::Appearance { column } => Some(column.as_str()),
                _ => None,
            })
            .collect();
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            for c in &columns {
                let k = cell_appearance(ex, s, &r.cells, c)?.unwrap_or(NO_APPEARANCE);
                if !cas.contains(&k) {
                    cas.push(k);
                }
            }
        }
    }
    *s.cas.borrow_mut() = cas;
    let mut doc_pictures = Vec::new();
    if s.picture
        && s.key_column.is_some()
        && (s.source.starts_with("Документ.") || s.source.starts_with("ЖурналДокументов."))
    {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            let unpostable = row_doc_unpostable(ex, cfg, s, &r.cells)?;
            let k = DocPicture::of_cols(&r.cells, unpostable, &s.posted_col, &s.marked_col);
            if !doc_pictures.contains(&k) {
                doc_pictures.push(k);
            }
        }
    }
    *s.doc_pictures.borrow_mut() = doc_pictures;
    let mut info_pictures = Vec::new();
    if s.picture && s.info_subordinate {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            let inactive = matches!(col(&r.cells, &s.active_col), Some(Value::Bool(false)));
            if !info_pictures.contains(&inactive) {
                info_pictures.push(inactive);
            }
        }
    }
    *s.info_pictures.borrow_mut() = info_pictures;
    let mut accum_pictures = Vec::new();
    if s.picture && s.source.starts_with("РегистрНакопления.") {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            if let Some(k) =
                AccumPicture::of(&r.cells, s.accum_balance, &s.active_col, &s.expense_col)
                && !accum_pictures.contains(&k)
            {
                accum_pictures.push(k);
            }
        }
    }
    *s.accum_pictures.borrow_mut() = accum_pictures;
    let mut coa_pictures = Vec::new();
    if s.picture && s.source.starts_with("ПланСчетов.") {
        for r in p
            .forward
            .iter()
            .chain(p.chain.iter().map(|(_, r, _)| r))
            .chain(p.backward.iter().rev())
            .chain(p.opened.iter().flat_map(|o| o.rows.iter()))
        {
            let k = CoaPicture::of_row(&r.cells, &s.marked_col);
            if !coa_pictures.contains(&k) {
                coa_pictures.push(k);
            }
        }
    }
    *s.coa_pictures.borrow_mut() = coa_pictures;
    let mut accnt_pictures = Vec::new();
    if s.picture && s.source.starts_with("РегистрБухгалтерии.") {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            let k = AccntPicture::of_row(&r.cells, s.accnt_corr, &s.active_col, &s.expense_col);
            if !accnt_pictures.contains(&k) {
                accnt_pictures.push(k);
            }
        }
    }
    *s.accnt_pictures.borrow_mut() = accnt_pictures;
    let mut task_pictures = Vec::new();
    if s.picture && s.source.starts_with("Задача.") {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            if let Some(k) = TaskPicture::of_row(&r.cells, &s.marked_col, &s.executed_col)
                && !task_pictures.contains(&k)
            {
                task_pictures.push(k);
            }
        }
    }
    *s.task_pictures.borrow_mut() = task_pictures;
    let mut process_pictures = Vec::new();
    if s.picture && s.source.starts_with("БизнесПроцесс.") {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            let k = ProcessPicture::of_row(&r.cells, &s.state_cols, &s.marked_col);
            if !process_pictures.contains(&k) {
                process_pictures.push(k);
            }
        }
    }
    *s.process_pictures.borrow_mut() = process_pictures;
    let mut fa: Vec<(&'static str, String)> = Vec::new();
    if p.fif {
        fa.push(("fif", "true".into()));
    }
    if p.lil {
        fa.push(("lil", "true".into()));
    }
    write_part(
        out,
        ex,
        cfg,
        s,
        t,
        "forward",
        fa,
        descr,
        &p.forward,
        p.parent.as_deref(),
        &pictures,
    )?;
    for (parent, row, last) in &p.chain {
        let a = if *last {
            vec![("lil", "true".to_string())]
        } else {
            Vec::new()
        };
        write_part(
            out,
            ex,
            cfg,
            s,
            t,
            "forward",
            a,
            false,
            &[*row],
            parent.as_deref(),
            &pictures,
        )?;
    }
    if p.backward_asked && p.backward.is_empty() && p.backward_fif {
        if s.with_parent {
            open(out, "backward", &[("fif", "true")], false);
            let ty = super::dlist::ref_xml_type(t.object);
            leaf(
                out,
                "rowsParent",
                &[("xsi:type", &ty)],
                p.parent.as_deref().unwrap_or(EMPTY_UUID),
            );
            end(out, "backward");
        } else {
            leaf(out, "backward", &[("fif", "true")], "");
        }
    } else if p.backward_asked && p.backward.is_empty() && p.backward_lil {
        leaf(out, "backward", &[("lil", "true")], "");
    } else if !p.backward_asked || p.backward.is_empty() {
        let a = [("intentionallyEmpty", "true")];
        if let Some(g) = &s.group_parent {
            open(out, "backward", &a, false);
            out.push_str("<rowsParent xsi:type=\"dl:DynamicalListGroupRow\">");
            out.push_str(g);
            out.push_str("</rowsParent>");
            end(out, "backward");
        } else if s.with_parent {
            open(out, "backward", &a, false);
            let ty = super::dlist::ref_xml_type(t.object);
            leaf(
                out,
                "rowsParent",
                &[("xsi:type", &ty)],
                p.parent.as_deref().unwrap_or(EMPTY_UUID),
            );
            end(out, "backward");
        } else {
            leaf(out, "backward", &a, "");
        }
    } else {
        let mut ba: Vec<(&'static str, String)> = Vec::new();
        if p.backward_fif {
            ba.push(("fif", "true".into()));
        }
        if p.backward_lil {
            ba.push(("lil", "true".into()));
        }
        let rows: Vec<&Row> = p.backward.iter().rev().copied().collect();
        write_part(
            out,
            ex,
            cfg,
            s,
            t,
            "backward",
            ba,
            false,
            &rows,
            p.parent.as_deref(),
            &pictures,
        )?;
    }
    let mut levels: Vec<usize> = p.opened.iter().map(|o| o.level).collect();
    levels.sort_unstable();
    levels.dedup();
    for level in levels {
        open(out, "opened", &[("level", &level.to_string())], false);
        for o in p.opened.iter().filter(|o| o.level == level) {
            let mut a = vec![("fif", "true".to_string())];
            if o.lil {
                a.push(("lil", "true".to_string()));
            }
            write_part(
                out,
                ex,
                cfg,
                s,
                t,
                "opened",
                a,
                false,
                &o.rows,
                Some(&o.parent),
                &pictures,
            )?;
        }
        end(out, "opened");
    }
    write_tail(out, ex, cfg, s, t, p, &pictures)
}

fn write_tail(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    p: &Portion,
    pictures: &[PictureKind],
) -> Result<(), QueryError> {
    let is_coa = s.source.starts_with("ПланСчетов.");
    let none = ((s.manual || s.catalog) && !s.hierarchical || is_coa)
        && p.forward.is_empty()
        && p.backward.is_empty();
    if s.picture && !none {
        if s.catalog && !s.hierarchical && !pictures.is_empty() {
            out.push_str("<picmnf>");
            for kind in pictures {
                let m = match kind {
                    PictureKind::MarkedItem => picture_catalog_item_marked(),
                    _ => pictures_catalog_items(),
                };
                let m = m
                    .trim_start_matches("<picmnf>")
                    .trim_end_matches("</picmnf>");
                out.push_str(m);
            }
            out.push_str("</picmnf>");
        } else if s.catalog && s.hierarchical {
            if !pictures.is_empty() {
                let manifests: Vec<&str> = s
                    .pictures
                    .split("</manifest>")
                    .filter(|m| m.contains("<manifest>"))
                    .collect();
                out.push_str("<picmnf>");
                for kind in pictures {
                    let m = match kind {
                        PictureKind::Folder => manifests.first().copied(),
                        PictureKind::Item => manifests.get(1).copied(),
                        PictureKind::MarkedItem => {
                            picture_catalog_item_marked().strip_suffix("</manifest></picmnf>")
                        }
                        PictureKind::MarkedFolder => {
                            picture_catalog_folder_marked().strip_suffix("</manifest></picmnf>")
                        }
                        PictureKind::PredefinedItem => {
                            picture_catalog_item_predefined().strip_suffix("</manifest></picmnf>")
                        }
                    };
                    if let Some(m) = m {
                        out.push_str(m.trim_start_matches("<picmnf>"));
                        out.push_str("</manifest>");
                    }
                }
                out.push_str("</picmnf>");
            }
        } else if !s.info_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for inactive in s.info_pictures.borrow().iter() {
                let m = if *inactive {
                    picture_info_register_inactive()
                } else {
                    pictures_info_register()
                };
                out.push_str(
                    m.trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else if !s.accum_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.accum_pictures.borrow().iter() {
                let m = k.manifest();
                out.push_str(
                    m.trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else if !s.coa_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.coa_pictures.borrow().iter() {
                out.push_str(&k.manifest());
            }
            out.push_str("</picmnf>");
        } else if !s.accnt_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.accnt_pictures.borrow().iter() {
                let m = k.manifest();
                out.push_str(
                    m.trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else if !s.process_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.process_pictures.borrow().iter() {
                out.push_str(
                    k.manifest()
                        .trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else if !s.task_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.task_pictures.borrow().iter() {
                let m = k.manifest();
                out.push_str(
                    m.trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else if !s.doc_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.doc_pictures.borrow().iter() {
                let m = k.manifest();
                out.push_str(
                    m.trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else if !(p.forward.is_empty()
            && p.backward.is_empty()
            && (s.source.starts_with("Документ.") || s.source.starts_with("Задача.")))
        {
            out.push_str(s.pictures);
        }
    }
    let mut refs: Vec<(String, String)> = Vec::new();
    for r in p
        .backward
        .iter()
        .chain(p.forward.iter())
        .chain(p.chain.iter().map(|(_, r, _)| r))
        .chain(p.opened.iter().flat_map(|o| o.rows.iter()))
    {
        if let (Some(id), Some(k)) = (
            &r.key,
            s.key_column.as_deref().and_then(|c| col(&r.cells, c)),
        ) {
            let k = k.clone();
            let pr = super::query::row_presentation(ex, &k)?;
            refs.push((id.clone(), pr));
        }
    }
    if (s.catalog || is_coa)
        && p.level == "0"
        && let Some(parent) = p.parent.as_deref().filter(|x| *x != EMPTY_UUID)
        && !refs.iter().any(|(i, _)| i.eq_ignore_ascii_case(parent))
        && let Some(v) = p
            .backward
            .iter()
            .chain(p.forward.iter())
            .filter(|r| {
                r.parent
                    .as_deref()
                    .is_some_and(|x| x.eq_ignore_ascii_case(parent))
            })
            .find_map(|r| col(&r.cells, "Родитель"))
    {
        let v = v.clone();
        let pr = super::query::row_presentation(ex, &v)?;
        refs.push((parent.to_lowercase(), pr));
    }
    let chart = s.source.starts_with("ПланВидовХарактеристик.");
    if s.manual || chart {
        refs.sort();
    }
    let reg_or_journal = !s.manual
        && (s.source.starts_with("ЖурналДокументов.")
            || s.source.starts_with("РегистрСведений.")
            || s.source.starts_with("РегистрНакопления.")
            || s.source.starts_with("КритерийОтбора."));
    let document = !s.manual && s.group_parent.is_none() && s.source.starts_with("Документ.");
    let mut items: Vec<(String, Vec<(String, String)>)> = if reg_or_journal {
        Vec::new()
    } else {
        vec![(t.key_type.clone(), refs)]
    };
    let manual_owner =
        s.manual && (s.part_attrs.iter().any(|(k, _)| *k == "owner") || owner_closed(t));
    if (s.catalog || is_coa || reg_or_journal || document) && (!s.manual || manual_owner) {
        for r in p
            .backward
            .iter()
            .chain(p.forward.iter())
            .chain(p.chain.iter().map(|(_, r, _)| r))
            .chain(p.opened.iter().flat_map(|o| o.rows.iter()))
        {
            for f in &s.fields {
                if !matches!(
                    f.cell,
                    Cell::Ref { .. } | Cell::AnyRef { .. } | Cell::Composite { .. }
                ) {
                    continue;
                }
                let Some(c) = f.column.as_deref() else {
                    continue;
                };
                if (s.catalog || is_coa) && (Some(c) == s.key_column.as_deref() || c == "Родитель")
                {
                    continue;
                }
                let Some(v) = col(&r.cells, c) else {
                    continue;
                };
                let v = v.clone();
                let clsid = &match &f.cell {
                    Cell::Ref { clsid } => clsid.clone(),
                    Cell::AnyRef { clsids } => {
                        if matches!(&v, Value::Undefined | Value::Null) {
                            continue;
                        }
                        let filled = ex
                            .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
                            .map(|b| matches!(b, Value::Bool(true)))
                            .unwrap_or(false);
                        if !filled {
                            continue;
                        }
                        value_clsid(ex, cfg, clsids, &v)?
                    }
                    Cell::Composite { clsids } => {
                        if appobj::values::refs::as_ref(&v).is_none() {
                            continue;
                        }
                        value_clsid(ex, cfg, clsids, &v)?
                    }
                    _ => continue,
                };
                if cfg.objects.iter().any(|o| {
                    o.kind == MdKind::Enum && generated(o, "Ref").as_deref() == Some(clsid)
                }) {
                    continue;
                }
                let Some(id) = ref_uuid(ex, cfg, clsid, &v)? else {
                    continue;
                };
                let pr = super::query::row_presentation(ex, &v)?;
                match items.iter_mut().find(|(k, _)| k == clsid) {
                    Some((_, list)) => {
                        if !list.iter().any(|(i, _)| *i == id) {
                            list.push((id, pr));
                        }
                    }
                    None => items.push((clsid.clone(), vec![(id, pr)])),
                }
            }
        }
        for r in p
            .backward
            .iter()
            .chain(p.forward.iter())
            .chain(p.chain.iter().map(|(_, r, _)| r))
            .chain(p.opened.iter().flat_map(|o| o.rows.iter()))
        {
            for f in &s.fields {
                let Cell::Characteristic { kind, clsids, .. } = &f.cell else {
                    continue;
                };
                let Some(values) = char_values_of(ex, s, &r.cells, kind)? else {
                    continue;
                };
                for v in values {
                    if matches!(
                        v,
                        Value::String(_)
                            | Value::Number(_)
                            | Value::Date(_)
                            | Value::Bool(_)
                            | Value::Null
                            | Value::Undefined
                    ) {
                        continue;
                    }
                    let clsid = value_clsid(ex, cfg, clsids, &v)?;
                    let Some(id) = ref_uuid(ex, cfg, &clsid, &v)? else {
                        continue;
                    };
                    let pr = super::query::row_presentation(ex, &v)?;
                    push_ref(&mut items, clsid, id, pr);
                }
            }
        }
        if reg_or_journal || document {
            items.sort_by(|a, b| a.0.cmp(&b.0));
            for (_, list) in &mut items {
                list.sort_by(|a, b| a.0.cmp(&b.0));
            }
        } else if !chart {
            order_refs(&mut items);
        }
    }
    items.retain(|(_, list)| !list.is_empty());
    if !items.is_empty() {
        out.push_str("<refs>");
        for (ty, list) in &items {
            open(out, "item", &[("typeId", ty)], false);
            for (id, pr) in list {
                out.push_str("<ref id=\"");
                escape(id, out);
                out.push_str("\" valid=\"true\">");
                escape_text(pr, out);
                out.push_str("</ref>");
            }
            out.push_str("</item>");
        }
        out.push_str("</refs>");
    }
    if s.char_appearance {
        out.push_str("<cas/>");
        let cas = s.char_cas.borrow();
        if cas.is_empty() {
            out.push_str("<cas><vt/></cas>");
        }
        for t in cas.iter() {
            if t.is_empty() {
                out.push_str("<cas><vt/></cas>");
            } else {
                out.push_str("<cas><vt>");
                escape_text(t, out);
                out.push_str("</vt></cas>");
            }
        }
    }
    if !s.appearance.is_empty() {
        write_cas(out, s);
    }
    Ok(())
}

pub(crate) type OutputRows = Vec<Vec<(String, Option<String>)>>;

pub(crate) fn output_rows(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    paths: &[String],
    source: Option<i32>,
) -> Result<OutputRows, QueryError> {
    l.may_give_rows()?;
    if l.manual.is_some() {
        return Err(unobserved("the output of a list with a query of its own"));
    }
    if l.group_field.is_some() {
        return Err(unobserved("the output of a grouped list"));
    }
    appobj::present::forget_texts(ex);
    let cfg: &Configuration = &app.model().config;
    let t = list_table(ex, cfg, l)?;
    let flat = t.hierarchical && (source == Some(0) || l.flat_without_owner(cfg, &t)?);
    let mut s = shape(
        cfg,
        &t,
        &l.used.borrow(),
        &l.hidden.borrow(),
        &l.chars,
        l.picture,
        &l.appearance,
        flat,
    )?;
    s.user_filter = l.user_filter.borrow().clone();
    s.compared = l.compared_text();
    apply_own_query_params_from_stash(cfg, ex, l, &t, &mut s)?;
    s.tables = ref_tables(app);
    let all = read_all(ex, app, cfg, &s, &t, &l.open_filter)?;
    enum OutputCol<'a> {
        Column(String),
        DocType {
            clsids: &'a [String],
            titles: Vec<(&'a str, String)>,
        },
    }
    let columns: Vec<OutputCol<'_>> = paths
        .iter()
        .map(|p| {
            let f = s
                .fields
                .iter()
                .find(|f| f.en == *p && !f.service)
                .ok_or_else(|| unobserved(format!("the output of the column {p} of a list")))?;
            if let Some(c) = &f.column {
                return Ok(OutputCol::Column(c.clone()));
            }
            if let Cell::DocType { clsids } = &f.cell {
                let titles = clsids
                    .iter()
                    .map(|clsid| {
                        let doc = cfg
                            .objects
                            .iter()
                            .find(|o| {
                                o.kind == MdKind::Document
                                    && generated(o, "Ref")
                                        .is_some_and(|g| g.eq_ignore_ascii_case(clsid))
                            })
                            .ok_or_else(|| {
                                unobserved(format!("the document of the reference type {clsid}"))
                            })?;
                        Ok((clsid.as_str(), super::query::object_presentation(doc)))
                    })
                    .collect::<Result<Vec<_>, QueryError>>()?;
                return Ok(OutputCol::DocType { clsids, titles });
            }
            Err(unobserved(format!(
                "the output of the column {p} of a list"
            )))
        })
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for r in all.iter().filter(|r| !s.with_parent || r.parent.is_none()) {
        let mut cells = Vec::with_capacity(columns.len());
        for col_kind in &columns {
            let (text, app_col) = match col_kind {
                OutputCol::Column(c) => {
                    let v = col(&r.cells, c).cloned().unwrap_or(Value::Undefined);
                    let text = super::query::row_presentation(ex, &v)?;
                    (text, c.as_str())
                }
                OutputCol::DocType { clsids, titles } => {
                    let v = col(&r.cells, "Ссылка").cloned().unwrap_or(Value::Undefined);
                    let clsid = value_clsid(ex, cfg, clsids, &v)?;
                    let title = titles
                        .iter()
                        .find(|(id, _)| id.eq_ignore_ascii_case(&clsid))
                        .map(|(_, t)| t.clone())
                        .ok_or_else(|| {
                            unobserved(format!("the document of the reference type {clsid}"))
                        })?;
                    (title, "Тип")
                }
            };
            let color = cell_appearance(ex, &s, &r.cells, app_col)?
                .map(|k| s.appearance[k].color.clone())
                .filter(|c| !c.is_empty());
            cells.push((text, color));
        }
        out.push(cells);
    }
    Ok(out)
}

const NO_APPEARANCE: usize = usize::MAX;

fn write_cas(out: &mut String, s: &Shape) {
    let cas = s.cas.borrow();
    if cas.is_empty() {
        out.push_str("<cas/>");
    }
    for k in cas.iter() {
        if *k == NO_APPEARANCE {
            out.push_str("<cas/>");
        } else {
            out.push_str("<cas>");
            s.appearance[*k].cas_inner(out);
            out.push_str("</cas>");
        }
    }
}

fn cell_appearance(
    ex: &mut Execution,
    s: &Shape,
    row: &[(String, Value)],
    column: &str,
) -> Result<Option<usize>, QueryError> {
    use super::dlist::AppearanceRight;
    let mut found = None;
    for (k, a) in s.appearance.iter().enumerate() {
        if !a.fields.is_empty() && !a.fields.iter().any(|f| f == column) {
            continue;
        }
        let v = col(row, &a.left).cloned().unwrap_or(Value::Undefined);
        let takes = match &a.right {
            AppearanceRight::Any => true,
            AppearanceRight::DesignTime(path) => {
                bsl_vm::ops::equal(&v, &design_time_value(ex, path)?)
            }
            AppearanceRight::Bool(b) => bsl_vm::ops::equal(&v, &Value::Bool(*b)),
            AppearanceRight::Text(t) => bsl_vm::ops::equal(&v, &Value::from(t.as_str())),
            AppearanceRight::Xml(t, x) => {
                super::dlist::enum_ref_xml(ex, &v)?.is_some_and(|(vt, vx)| vt == *t && vx == *x)
            }
            AppearanceRight::List(list) => super::dlist::enum_ref_xml(ex, &v)?
                .is_some_and(|(vt, vx)| list.iter().any(|(t, x)| *t == vt && *x == vx)),
        };
        if takes {
            if found.is_some() {
                return Err(unobserved(
                    "two items of the conditional appearance of one cell",
                ));
            }
            found = Some(k);
        }
    }
    Ok(found)
}

fn design_time_value(ex: &mut Execution, path: &str) -> Result<Value, QueryError> {
    let refuse = || unobserved(format!("the value {path} of the conditional appearance"));
    let mut parts = path.split('.');
    let (Some("Перечисление"), Some(e), Some(v), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(refuse());
    };
    let all = ex.global_property("Перечисления").map_err(|_| refuse())?;
    let en = ex.get_member(&all, e).map_err(|_| refuse())?;
    ex.get_member(&en, v).map_err(|_| refuse())
}

fn order_refs(items: &mut [(String, Vec<(String, String)>)]) {
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, list) in items.iter_mut() {
        list.sort_by_key(|(id, _)| id.to_ascii_lowercase());
    }
}

pub(crate) fn write_dsfd_tree_empty(out: &mut String, table: i32) {
    let id = table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    open(
        out,
        "answer",
        &[
            (
                "xmlns:dl",
                "http://v8.1c.ru/8.2/managed-application/dynamic-list",
            ),
            ("level", "-1"),
        ],
        false,
    );
    leaf(out, "normalizeKeys", &[], "true");
    out.push_str("</answer></dsfd>");
}

pub(crate) fn write_dsfd(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    current: Option<&str>,
    flat: bool,
) -> Result<Option<String>, QueryError> {
    appobj::present::forget_texts(ex);
    let cfg: &Configuration = &app.model().config;
    let t = list_table(ex, cfg, l)?;
    let flat = flat || l.flat_without_owner(cfg, &t)?;
    let mut s = shape(
        cfg,
        &t,
        &l.used.borrow(),
        &l.hidden.borrow(),
        &l.chars,
        l.picture,
        &l.appearance,
        flat,
    )?;
    s.user_filter = l.user_filter.borrow().clone();
    s.compared = l.compared_text();
    apply_own_query_params_from_stash(cfg, ex, l, &t, &mut s)?;
    with_user_order(ex, cfg, &t, l, &mut s)?;
    s.tables = ref_tables(app);
    if l.group_field.is_none()
        && current.is_none()
        && !s.with_parent
        && t.object.kind != MdKind::FilterCriterion
    {
        let (more, window) = if !s.from_end {
            let rt = exec_list_table_limited(
                ex,
                &s,
                &t,
                &l.open_filter,
                Some((FIRST_PORTION + 1, None)),
            )?;
            let more = rt.len > FIRST_PORTION;
            let take = rt.len.min(FIRST_PORTION);
            (more, rt.read_indices(ex, app, cfg, &s, 0..take)?)
        } else if let Some(rev_order) = reverse_unique_order(&s.order) {
            let rt = exec_list_table_limited(
                ex,
                &s,
                &t,
                &l.open_filter,
                Some((FIRST_PORTION + 1, Some(rev_order.as_str()))),
            )?;
            let more = rt.len > FIRST_PORTION;
            let take = rt.len.min(FIRST_PORTION);
            (more, rt.read_indices(ex, app, cfg, &s, 0..take)?)
        } else {
            let rt = exec_list_table(ex, &s, &t, &l.open_filter)?;
            let n = rt.len;
            let more = n > FIRST_PORTION;
            let w =
                rt.read_indices(ex, app, cfg, &s, (n.saturating_sub(FIRST_PORTION)..n).rev())?;
            (more, w)
        };
        let (fif, lil) = first_ends(&s, window.len(), more);
        let p = Portion {
            backward_lil: false,
            forward: window.iter().collect(),
            backward: Vec::new(),
            backward_asked: false,
            fif,
            lil,
            backward_fif: false,
            level: "-1",
            parent: None,
            chain: Vec::new(),
            opened: Vec::new(),
        };
        let first = p.forward.first().and_then(|r| r.key.clone());
        let id = l.table.to_string();
        open(out, "dsfd", &[("id", &id)], false);
        let mut a: Vec<(&str, &str)> = vec![
            (
                "xmlns:dl",
                "http://v8.1c.ru/8.2/managed-application/dynamic-list",
            ),
            ("level", p.level),
        ];
        if t.object.kind == MdKind::ChartOfAccounts || s.items_hierarchy() {
            a.push(("hierarhy", "true"));
        }
        if s.catalog || !(s.from_end || t.slice_last) {
            a.push(("notFound", "true"));
        }
        open(out, "answer", &a, false);
        write_portion(out, ex, cfg, &s, &t, &p, true)?;
        leaf(
            out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</answer></dsfd>");
        return Ok(first);
    }
    if let Some(g) = &l.group_field {
        if current.is_some() || flat {
            return Err(unobserved(
                "a grouped dynamic list opened on a current row or as a flat list",
            ));
        }
        resolve_group_field(ex, cfg, &t, &mut s, g)?;
        let all = read_all(ex, app, cfg, &s, &t, &l.open_filter)?;
        return write_dsfd_main_grouped(out, ex, cfg, l, &s, &all, g);
    }
    let all = read_all(ex, app, cfg, &s, &t, &l.open_filter)?;
    first_portion(out, ex, cfg, &s, &t, &all, l.table, current)
}

fn write_dsfd_main_grouped(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    l: &ListRef,
    s: &Shape,
    all: &[Row],
    group: &str,
) -> Result<Option<String>, QueryError> {
    let mut s_owned = Shape {
        user_filter: s.user_filter.clone(),
        compared: s.compared.clone(),
        data_params: s.data_params.clone(),
        fields: s.fields.clone(),
        tables: s.tables.clone(),
        part_attrs: s.part_attrs.clone(),
        period: s.period,
        period_col: s.period_col.clone(),
        request_namespaces: s.request_namespaces.clone(),
        key_column: s.key_column.clone(),
        hierarchical: s.hierarchical,
        with_parent: s.with_parent,
        catalog: s.catalog,
        select: s.select.clone(),
        from: s.from.clone(),
        source: s.source.clone(),
        order: s.order.clone(),
        from_end: s.from_end,
        by_page: s.by_page,
        pictures: s.pictures,
        normalize_keys: s.normalize_keys,
        picture: s.picture,
        main_field: s.main_field.clone(),
        manual: s.manual,
        own_columns: s.own_columns.clone(),
        unseen: s.unseen.clone(),
        appearance: s.appearance.clone(),
        cas: std::cell::RefCell::new(Vec::new()),
        doc_pictures: std::cell::RefCell::new(Vec::new()),
        doc_picture_base: 0,
        info_subordinate: s.info_subordinate,
        info_pictures: std::cell::RefCell::new(Vec::new()),
        coa_pictures: std::cell::RefCell::new(Vec::new()),
        accnt_pictures: std::cell::RefCell::new(Vec::new()),
        accnt_corr: s.accnt_corr,
        task_pictures: std::cell::RefCell::new(Vec::new()),
        process_pictures: Default::default(),
        executed_col: s.executed_col.clone(),
        state_cols: s.state_cols.clone(),
        accum_balance: s.accum_balance,
        accum_pictures: std::cell::RefCell::new(Vec::new()),
        journal_doc_clsids: s.journal_doc_clsids.clone(),
        journal_unpostable_clsids: s.journal_unpostable_clsids.clone(),
        posted_col: s.posted_col.clone(),
        marked_col: s.marked_col.clone(),
        active_col: s.active_col.clone(),
        expense_col: s.expense_col.clone(),
        own_allowed: s.own_allowed,
        predefined_picture: s.predefined_picture,
        group_parent: None,
        unpostable: s.unpostable,
        on_get: None,
        char_appearance: s.char_appearance,
        chars: s.chars.clone(),
        char_values: std::cell::RefCell::new(HashMap::new()),
        char_read: std::cell::RefCell::new(std::collections::HashSet::new()),
        char_cas: std::cell::RefCell::new(Vec::new()),
    };
    let t = list_table(ex, cfg, l)?;
    let meta = resolve_group_field(ex, cfg, &t, &mut s_owned, group)?;
    let desc = group_desc(cfg, l, group, &meta.name0, &meta.name1);
    let (mut groups, _) = extract_groups(ex, cfg, &meta, all, desc)?;
    if s.from_end {
        groups.reverse();
    }
    let more = groups.len() > FIRST_PORTION;
    let shown: Vec<&GroupEntry> = groups.iter().take(FIRST_PORTION).collect();
    let mut id_alloc = IdAlloc::new(&l.used.borrow());
    let fields = build_group_fields(&meta, &mut id_alloc, l.picture)?;
    let dd = descr_data_of(&fields);
    let id = l.table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    let mut ans_attrs: Vec<(&str, &str)> = vec![
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("level", "-1"),
    ];
    if !s.from_end {
        ans_attrs.push(("notFound", "true"));
    }
    ans_attrs.push(("usedGroupLevels", "1"));
    open(out, "answer", &ans_attrs, false);
    let (fif, lil) = if s.from_end {
        (!more, true)
    } else {
        (true, !more)
    };
    let mut fa: Vec<(&str, &str)> = Vec::new();
    if fif {
        fa.push(("fif", "true"));
    }
    if lil {
        fa.push(("lil", "true"));
    }
    fa.push(("key", "RowGroup"));
    fa.push(("parent", "ParentRowGrouping"));
    if l.picture {
        fa.push(("image", "StandardRowPicture"));
    }
    open(out, "forward", &fa, false);
    leaf(out, "dataName", &[], "DynamicListRow");
    leaf(out, "dataDescrData", &[], &base64_lines(&dd));
    leaf(out, "dataDescrDigest", &[], &descr_digest(&dd));
    if !shown.is_empty() {
        let data = group_rows_data_any(ex, cfg, &s_owned, &meta, &shown, l.picture.then_some(0))?;
        leaf(out, "rowsData", &[], &data);
    }
    end(out, "forward");
    leaf(out, "backward", &[("intentionallyEmpty", "true")], "");
    if l.picture && !shown.is_empty() {
        out.push_str(pictures_grouped());
    }
    let mut ref_items: Vec<(String, Vec<(String, String)>)> = Vec::new();
    collect_group_refs(&shown, &mut ref_items);
    write_sorted_refs(out, ref_items);
    let norm = group_normalize_keys(&s_owned, &meta);
    leaf(
        out,
        "normalizeKeys",
        &[],
        if norm { "true" } else { "false" },
    );
    out.push_str("</answer></dsfd>");
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn first_portion(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    table: i32,
    current: Option<&str>,
) -> Result<Option<String>, QueryError> {
    if let Some(k) = current
        && matches!(
            t.object.kind,
            MdKind::InformationRegister | MdKind::AccumulationRegister | MdKind::AccountingRegister
        )
    {
        let forward: Vec<&Row> = all.iter().take(FIRST_PORTION).collect();
        let p = Portion {
            backward_lil: false,
            lil: forward.len() >= all.len(),
            fif: true,
            backward_fif: true,
            forward,
            backward: Vec::new(),
            backward_asked: true,
            level: "-1",
            parent: None,
            chain: Vec::new(),
            opened: Vec::new(),
        };
        let id = table.to_string();
        open(out, "dsfd", &[("id", &id)], false);
        open(
            out,
            "answer",
            &[
                (
                    "xmlns:dl",
                    "http://v8.1c.ru/8.2/managed-application/dynamic-list",
                ),
                ("level", "-1"),
                ("notFound", "true"),
            ],
            false,
        );
        write_portion(out, ex, cfg, s, t, &p, true)?;
        let ty = record_key_type(t);
        open(out, "checkC", &[("xsi:type", &ty)], false);
        out.push_str(k);
        out.push_str("</checkC>");
        leaf(
            out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</answer></dsfd>");
        return Ok(Some(k.to_string()));
    }
    let around = match current {
        Some(k) => match rows_around(s, all, k) {
            Ok(p) => Some(p),
            Err(QueryError::Unobserved(_)) => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    let positioned = around.is_some();
    let p = around.unwrap_or_else(|| first_rows(s, all));
    let first = if current.is_some() {
        current.filter(|_| positioned).map(str::to_string)
    } else {
        p.forward.first().and_then(|r| r.key.clone())
    };
    let id = table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    let mut a: Vec<(&str, &str)> = vec![
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("level", p.level),
    ];
    if t.object.kind == MdKind::ChartOfAccounts || s.items_hierarchy() {
        a.push(("hierarhy", "true"));
    }
    if s.catalog
        || t.object.kind == MdKind::ChartOfAccounts
        || t.object.kind == MdKind::FilterCriterion
        || (t.object.kind == MdKind::InformationRegister
            && text_prop(t.object, "InformationRegisterPeriodicity")
                .is_some_and(|p| p == "Nonperiodical"))
    {
        a.push(("notFound", "true"));
    }
    open(out, "answer", &a, false);
    write_portion(out, ex, cfg, s, t, &p, true)?;
    if let Some(k) = current.filter(|_| positioned) {
        let ty = super::dlist::ref_xml_type(t.object);
        leaf(out, "checkC", &[("xsi:type", &ty)], k);
    }
    leaf(
        out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</answer></dsfd>");
    Ok(first)
}

pub(crate) fn record_key_type(t: &MainTable) -> String {
    let word = match t.object.kind {
        MdKind::AccumulationRegister => "AccumulationRegisterRecordKey",
        MdKind::AccountingRegister => "AccountingRegisterRecordKey",
        _ => "InformationRegisterRecordKey",
    };
    format!("cfg:{word}.{}", t.object.name)
}

const LEVELS: [&str; 8] = ["0", "1", "2", "3", "4", "5", "6", "7"];

fn rows_around<'r>(s: &Shape, all: &'r [Row], key: &str) -> Result<Portion<'r>, QueryError> {
    if !s.catalog && !s.source.starts_with("ПланСчетов.") {
        return Err(unobserved(
            "the current row of a choice form of a list that is not of a catalog",
        ));
    }
    let row = all
        .iter()
        .find(|r| r.key.as_deref() == Some(key))
        .ok_or_else(|| unobserved("the current row of a choice form that is not in its list"))?;
    let (parent, depth_level) = if s.with_parent {
        let Some(parent) = row.parent.clone() else {
            let rows: Vec<&Row> = all.iter().filter(|r| r.parent.is_none()).collect();
            if rows.len() > FIRST_PORTION {
                return Err(unobserved(
                    "the current row of a choice form in a level longer than the first portion",
                ));
            }
            let at = rows
                .iter()
                .position(|r| r.key.as_deref() == Some(key))
                .ok_or_else(|| {
                    unobserved("the current row of a choice form that is not in its level")
                })?;
            return Ok(Portion {
                backward_lil: false,
                forward: rows[at..].to_vec(),
                backward: rows[..at].to_vec(),
                backward_asked: true,
                fif: at == 0,
                lil: true,
                backward_fif: true,
                level: "-1",
                parent: None,
                chain: Vec::new(),
                opened: Vec::new(),
            });
        };
        let depth_level = parent_level(all, Some(parent.as_str()))?;
        (Some(parent), depth_level)
    } else {
        (None, "-1")
    };
    let rows: Vec<&Row> = all
        .iter()
        .filter(|r| !s.with_parent || r.parent == parent)
        .collect();
    if rows.len() > FIRST_PORTION {
        return Err(unobserved(
            "the current row of a choice form in a level longer than the first portion",
        ));
    }
    let at = rows
        .iter()
        .position(|r| r.key.as_deref() == Some(key))
        .ok_or_else(|| unobserved("the current row of a choice form that is not in its level"))?;
    Ok(Portion {
        backward_lil: false,
        forward: rows[at..].to_vec(),
        backward: rows[..at].to_vec(),
        backward_asked: true,
        fif: at == 0,
        lil: true,
        backward_fif: true,
        level: depth_level,
        parent,
        chain: Vec::new(),
        opened: Vec::new(),
    })
}

fn parent_level(all: &[Row], parent: Option<&str>) -> Result<&'static str, QueryError> {
    let Some(parent) = parent else {
        return Ok("-1");
    };
    let mut depth = 0usize;
    let mut up = all
        .iter()
        .find(|r| r.key.as_deref() == Some(parent))
        .and_then(|r| r.parent.clone());
    while let Some(p) = up {
        depth += 1;
        if depth >= LEVELS.len() {
            return Err(unobserved("a hierarchical list nested too deep"));
        }
        up = all
            .iter()
            .find(|r| r.key.as_deref() == Some(p.as_str()))
            .and_then(|r| r.parent.clone());
    }
    Ok(LEVELS[depth])
}

fn first_ends(s: &Shape, rows: usize, more: bool) -> (bool, bool) {
    let whole = !more && (!s.by_page || rows < PAGE);
    if s.from_end {
        (whole && !s.source.starts_with("ЖурналДокументов."), true)
    } else {
        (true, whole)
    }
}

fn first_rows<'r>(s: &Shape, all: &'r [Row]) -> Portion<'r> {
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.with_parent || r.parent.is_none())
        .collect();
    let more = level.len() > FIRST_PORTION;
    let forward: Vec<&Row> = if s.from_end {
        level.iter().rev().take(FIRST_PORTION).copied().collect()
    } else {
        level.iter().take(FIRST_PORTION).copied().collect()
    };
    let (fif, lil) = first_ends(s, forward.len(), more);
    Portion {
        backward_lil: false,
        forward,
        backward: Vec::new(),
        backward_asked: false,
        fif,
        lil,
        backward_fif: false,
        level: "-1",
        parent: None,
        chain: Vec::new(),
        opened: Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchComp {
    Exact,
    StartsWith,
    Contains,
}

#[derive(Debug, Clone)]
pub(crate) struct ListSearch {
    pub(crate) path: String,
    pub(crate) comp: SearchComp,
    pub(crate) ty: Option<String>,
    pub(crate) value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupRowXml {
    pub(crate) ty: Option<String>,
    pub(crate) value: String,
    pub(crate) name: String,
    pub(crate) parent: Option<Box<GroupRowXml>>,
}

#[derive(Debug, Default)]
pub(crate) struct ListAsk {
    pub(crate) period: Option<(String, String, String)>,
    pub(crate) namespaces: Vec<(String, String)>,
    pub(crate) table: i32,
    pub(crate) fid: String,
    pub(crate) forward: bool,
    pub(crate) backward: bool,
    pub(crate) page: usize,
    pub(crate) level: i32,
    pub(crate) source: Option<i32>,
    pub(crate) parent: Option<String>,
    pub(crate) group_parent_xml: Option<GroupRowXml>,
    pub(crate) group_c_xml: Option<GroupRowXml>,
    pub(crate) group_cp_xml: Option<GroupRowXml>,
    pub(crate) group_tp_xml: Option<GroupRowXml>,
    pub(crate) group_fv_xml: Option<GroupRowXml>,
    pub(crate) group_lv_xml: Option<GroupRowXml>,
    pub(crate) group_sl_xml: Vec<GroupRowXml>,
    pub(crate) group_on_xml: Vec<GroupRowXml>,
    pub(crate) group_current_xml: Option<GroupRowXml>,
    pub(crate) group_after_xml: Option<GroupRowXml>,
    pub(crate) check_on: Vec<String>,
    pub(crate) check_c: Option<(String, String)>,
    pub(crate) check_sl: Option<(String, String)>,
    pub(crate) check_cp: bool,
    pub(crate) check_cp_value: Option<String>,
    pub(crate) check_tp: Option<(String, String)>,
    pub(crate) check_fv: Option<(String, String)>,
    pub(crate) check_lv: Option<(String, String)>,
    pub(crate) auto_parent: bool,
    pub(crate) include_current: bool,
    pub(crate) auto_level: bool,
    pub(crate) autopos: bool,
    pub(crate) need_descr: bool,
    pub(crate) after: Option<String>,
    pub(crate) has_digest: bool,
    pub(crate) digest: Option<String>,
    pub(crate) settings_changed: bool,
    pub(crate) has_user_settings: bool,
    pub(crate) empty_user_settings: bool,
    pub(crate) fixed_filter: Option<Vec<FilterNode>>,
    pub(crate) settings_filter: Option<SettingsFilter>,
    pub(crate) fixed_data_params: Option<Vec<super::dlist::XmlDataParam>>,
    pub(crate) settings_data_params: Option<Vec<super::dlist::XmlDataParam>>,
    pub(crate) user_data_params: Vec<super::dlist::XmlDataParam>,
    pub(crate) user_settings: Vec<UserPart>,
    pub(crate) user_settings_xml: Option<String>,
    pub(crate) unread_settings: Vec<String>,
    pub(crate) current: Option<(String, String)>,
    pub(crate) show_tree: bool,
    pub(crate) refresh: bool,
    pub(crate) search: Option<ListSearch>,
    pub(crate) ftext: Option<String>,
    pub(crate) checks: Vec<(String, String, String)>,
    pub(crate) compare_bookmarks: bool,
    pub(crate) sort_tuples: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserPart {
    pub(crate) kind: String,
    pub(crate) items: usize,
    pub(crate) order: Vec<(String, String)>,
    pub(crate) used: bool,
    pub(crate) id: String,
    pub(crate) plain: bool,
    pub(crate) filter: Vec<FilterNode>,
    pub(crate) own: Option<OwnItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnItem {
    used: bool,
    comparison: Option<(String, FilterValue)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct UserFilter {
    whole: Option<(String, Vec<FilterNode>)>,
    own: Vec<(String, OwnItem)>,
}

impl UserFilter {
    pub(crate) fn of(parts: &[UserPart]) -> UserFilter {
        UserFilter {
            whole: (parts.iter().find(|p| p.kind == "Filter"))
                .map(|p| (p.id.clone(), p.filter.clone())),
            own: (parts.iter())
                .filter_map(|p| Some((p.id.clone(), p.own.clone()?)))
                .collect(),
        }
    }

    pub(crate) fn of_answer(xml: &str) -> Result<UserFilter, QueryError> {
        let text = format!("<r {ANSWER_NS}>{xml}</r>", ANSWER_NS = answer_ns());
        let doc = xml_tree::parse(&text)
            .map_err(|e| unobserved(format!("the user settings of a list: {e}")))?;
        Ok(UserFilter::of(&read_user_settings(doc.root_element())))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SettingsFilter {
    id: String,
    items: Vec<SettingsItem>,
    sent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SettingsItem {
    id: String,
    used: bool,
    hidden: bool,
    what: SettingsWhat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SettingsWhat {
    Comparison(String, String, FilterValue),
    Group(String, Vec<SettingsItem>),
}

impl SettingsItem {
    fn holds_id(&self) -> bool {
        !self.id.is_empty()
            || matches!(&self.what, SettingsWhat::Group(_, items) if items.iter().any(SettingsItem::holds_id))
    }

    fn node(&self, user: &UserFilter) -> Option<FilterNode> {
        let own = (user.own.iter())
            .find(|(id, _)| !self.id.is_empty() && id.eq_ignore_ascii_case(&self.id))
            .map(|(_, o)| o);
        if !own.map_or(self.used, |o| o.used) {
            return None;
        }
        Some(match &self.what {
            SettingsWhat::Comparison(field, comparison, right) => {
                let given = own.and_then(|o| o.comparison.as_ref());
                FilterNode::Item {
                    field: field.clone(),
                    comparison: given.map_or(comparison, |g| &g.0).clone(),
                    right: given.map_or(right, |g| &g.1).clone(),
                }
            }
            SettingsWhat::Group(kind, items) => {
                let items: Vec<_> = items.iter().filter_map(|i| i.node(user)).collect();
                if items.is_empty() {
                    return None;
                }
                FilterNode::Group {
                    kind: kind.clone(),
                    items,
                }
            }
        })
    }
}

impl SettingsFilter {
    fn of_node(f: roxmltree::Node) -> SettingsFilter {
        fn items(n: roxmltree::Node) -> Vec<SettingsItem> {
            let text = |n: roxmltree::Node, tag: &str| child_text(n, tag);
            n.children()
                .filter(|c| c.is_element() && c.tag_name().name() == "item")
                .map(|it| SettingsItem {
                    id: text(it, "userSettingID"),
                    used: text(it, "use") != "false",
                    hidden: text(it, "viewMode") == "Inaccessible",
                    what: if item_kind(it) == "FilterItemGroup" {
                        SettingsWhat::Group(text(it, "groupType"), items(it))
                    } else {
                        SettingsWhat::Comparison(
                            text(it, "left"),
                            text(it, "comparisonType"),
                            right_of_item(it),
                        )
                    },
                })
                .collect()
        }
        SettingsFilter {
            id: child_text(f, "userSettingID"),
            items: items(f),
            sent: false,
        }
    }

    pub(crate) fn of_answer(xml: &str) -> Result<SettingsFilter, QueryError> {
        if xml.is_empty() {
            return Ok(SettingsFilter::default());
        }
        let text = format!("<r {ANSWER_NS}>{xml}</r>", ANSWER_NS = answer_ns());
        let doc = xml_tree::parse(&text)
            .map_err(|e| unobserved(format!("the filter of the settings of a list: {e}")))?;
        Ok((doc.root_element().first_element_child())
            .map(SettingsFilter::of_node)
            .unwrap_or_default())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn copy(&self) -> UserFilter {
        fn own(items: &[SettingsItem], out: &mut Vec<(String, OwnItem)>) {
            for i in items.iter().filter(|i| !i.hidden) {
                if !i.id.is_empty() {
                    let comparison = match &i.what {
                        SettingsWhat::Comparison(_, kind, right) => {
                            Some((kind.clone(), right.clone()))
                        }
                        SettingsWhat::Group(..) => None,
                    };
                    out.push((
                        i.id.clone(),
                        OwnItem {
                            used: i.used,
                            comparison,
                        },
                    ));
                }
                if let SettingsWhat::Group(_, items) = &i.what {
                    own(items, out);
                }
            }
        }
        let none = UserFilter::default();
        let whole = (self.items.iter())
            .filter(|i| !i.hidden && !i.holds_id())
            .filter_map(|i| i.node(&none))
            .collect();
        let mut apart = Vec::new();
        own(&self.items, &mut apart);
        UserFilter {
            whole: Some((self.id.clone(), whole)),
            own: apart,
        }
    }

    pub(crate) fn nodes(&self, user: Option<&UserFilter>) -> Vec<FilterNode> {
        let none = UserFilter::default();
        let user = user.unwrap_or(&none);
        let whole = (user.whole.as_ref()).filter(|(id, _)| {
            id.eq_ignore_ascii_case(&self.id) || (self.items.is_empty() && !self.sent)
        });
        let mut out: Vec<FilterNode> = (self.items.iter())
            .filter(|i| whole.is_none() || i.hidden || i.holds_id())
            .filter_map(|i| i.node(user))
            .collect();
        out.extend(
            whole
                .into_iter()
                .flat_map(|(_, items)| items.iter().cloned()),
        );
        out
    }
}

pub(super) fn answer_ns() -> String {
    format!(
        "{} xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\"",
        super::call::REQUEST_NS
    )
}

fn child_text(n: roxmltree::Node, tag: &str) -> String {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)
        .and_then(|c| c.text())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn item_kind<'a>(it: roxmltree::Node<'a, '_>) -> &'a str {
    it.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .and_then(|t| t.rsplit(':').next())
        .unwrap_or("")
}

fn kind_word(kind: MdKind) -> &'static str {
    match kind {
        MdKind::Catalog => "Справочник",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристик",
        MdKind::ChartOfAccounts => "ПланСчетов",
        MdKind::Document => "Документ",
        MdKind::DocumentJournal => "ЖурналДокументов",
        MdKind::FilterCriterion => "КритерийОтбора",
        MdKind::AccumulationRegister => "РегистрНакопления",
        MdKind::AccountingRegister => "РегистрБухгалтерии",
        MdKind::Task => "Задача",
        MdKind::BusinessProcess => "БизнесПроцесс",
        _ => "РегистрСведений",
    }
}

pub(crate) fn source_of(t: &MainTable) -> String {
    let (o, kind_word) = (t.object, kind_word(t.object.kind));
    if let Some(q) = (t.own.as_ref())
        .map(|o| &o.exec_query)
        .or(t.own_query.as_ref())
    {
        format!("({q})")
    } else if t.slice_last {
        format!("{kind_word}.{}.СрезПоследних()", o.name)
    } else if t.records_with_ext_dims {
        format!("{kind_word}.{}.ДвиженияССубконто()", o.name)
    } else if o.kind == MdKind::FilterCriterion {
        format!("{kind_word}.{}(&Значение)", o.name)
    } else {
        format!("{kind_word}.{}", o.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FilterNode {
    Item {
        field: String,
        comparison: String,
        right: FilterValue,
    },
    Group {
        kind: String,
        items: Vec<FilterNode>,
    },
    Fixed(Vec<FilterNode>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FilterValue {
    None,
    One(String, String),
    List(Vec<(String, String)>),
    Field(String),
    Nested(String, String),
}

fn user_settings_text(n: roxmltree::Node) -> Option<String> {
    n.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
        .map(|n| n.document().input_text()[n.range()].to_string())
}

fn read_user_settings(list: roxmltree::Node) -> Vec<UserPart> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let Some(user) = list
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    else {
        return Vec::new();
    };
    user.children()
        .filter(|c| c.is_element())
        .map(|part| {
            let kind = part
                .attribute((XSI, "type"))
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("")
                .to_string();
            let items: Vec<roxmltree::Node> = part
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "item")
                .collect();
            let text = |n: roxmltree::Node, tag: &str| {
                n.children()
                    .find(|c| c.tag_name().name() == tag)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            let order = items
                .iter()
                .filter(|i| text(**i, "use") != "false")
                .map(|i| (text(*i, "field"), text(*i, "orderType")))
                .collect();
            let elements = |n: roxmltree::Node| -> Vec<String> {
                n.children()
                    .filter(|c| c.is_element())
                    .map(|c| c.tag_name().name().to_string())
                    .collect()
            };
            let plain =
                part.children()
                    .filter(|c| c.is_element())
                    .all(|c| match c.tag_name().name() {
                        "userSettingID" => true,
                        "item" => {
                            kind == "Order"
                                && c.attribute((XSI, "type"))
                                    .is_some_and(|ty| ty.ends_with("OrderItemField"))
                                && c.attributes()
                                    .all(|a| a.name() == "type" || a.name() == "iID")
                                && elements(c) == ["field", "orderType"]
                        }
                        _ => false,
                    });
            let filter = if kind == "Filter" {
                filter_nodes(part)
            } else {
                Vec::new()
            };
            let own = match kind.as_str() {
                "FilterItemComparison" => Some(OwnItem {
                    used: text(part, "use") != "false",
                    comparison: Some((text(part, "comparisonType"), right_of_item(part))),
                }),
                "FilterItemGroup" => Some(OwnItem {
                    used: text(part, "use") != "false",
                    comparison: None,
                }),
                _ => None,
            };
            UserPart {
                own,
                used: text(part, "use") == "true",
                id: text(part, "userSettingID"),
                plain,
                kind,
                items: items.len(),
                order,
                filter,
            }
        })
        .collect()
}

fn known_qname(n: roxmltree::Node, name: &str) -> String {
    let Some((prefix, local)) = name.split_once(':') else {
        return name.to_string();
    };
    let known = match n.lookup_namespace_uri(Some(prefix)) {
        Some("http://v8.1c.ru/8.1/data/enterprise/current-config") => "cfg",
        Some("http://www.w3.org/2001/XMLSchema") => "xs",
        Some("http://v8.1c.ru/8.1/data/core") => "v8",
        Some("http://v8.1c.ru/8.1/data/enterprise") => "ent",
        _ => prefix,
    };
    format!("{known}:{local}")
}

pub(crate) fn filter_nodes_of(xml: &str) -> Result<Vec<FilterNode>, QueryError> {
    let text = format!(
        "<r {} xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">{xml}</r>",
        super::call::REQUEST_NS
    );
    let doc =
        xml_tree::parse(&text).map_err(|e| unobserved(format!("the filter of a list: {e}")))?;
    Ok(doc
        .root_element()
        .first_element_child()
        .map(filter_nodes)
        .unwrap_or_default())
}

pub(crate) fn take_code_filter(
    l: &ListRef,
    f: super::query::CodeFilter,
    loaded: Option<&UserFilter>,
) {
    *l.settings_filter.borrow_mut() = f.base;
    l.take_user_filter(loaded.or(f.user_filter.as_ref()));
    if !f.fixed_nodes.is_empty() {
        l.user_filter
            .borrow_mut()
            .push(FilterNode::Fixed(f.fixed_nodes));
    }
}

const STANDARD_DATE: &str = "v8:StandardBeginningDate";

fn typed_value(v: roxmltree::Node) -> (String, String) {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let ty = known_qname(v, v.attribute((XSI, "type")).unwrap_or(""));
    let text = v.text().unwrap_or("");
    let text = if ty == "v8:Type" {
        known_qname(v, text.trim())
    } else if ty == STANDARD_DATE {
        let of = |tag: &str| {
            v.children()
                .find(|c| c.tag_name().name() == tag)
                .and_then(|c| c.text())
                .map_or("", str::trim)
        };
        match of("variant") {
            "Custom" => format!("Custom {}", of("date")),
            variant => variant.to_string(),
        }
    } else {
        text.to_string()
    };
    (ty, text)
}

fn nested_value(ty: &str, rights: &[roxmltree::Node]) -> Option<FilterValue> {
    let elements = |n: roxmltree::Node| {
        typed_value(n).0 != STANDARD_DATE && n.children().any(|c| c.is_element())
    };
    let local = |n: roxmltree::Node| typed_value(n).0.rsplit(':').next().map(str::to_string);
    let is_list = |n: roxmltree::Node| {
        matches!(
            local(n).as_deref(),
            Some("Array" | "FixedArray" | "ValueListType")
        )
    };
    let nested = |n: roxmltree::Node| {
        if !is_list(n) {
            return elements(n);
        }
        (n.descendants())
            .any(|v| matches!(v.tag_name().name(), "Value" | "value") && v != n && elements(v))
    };
    fn whole(n: roxmltree::Node, out: &mut String) {
        let (ty, text) = typed_value(n);
        out.push_str(&format!("({} {ty} {:?}", n.tag_name().name(), text.trim()));
        for c in n.children().filter(|c| c.is_element()) {
            whole(c, out);
        }
        out.push(')');
    }
    rights.iter().any(|n| nested(*n)).then(|| {
        let mut out = String::new();
        rights.iter().for_each(|n| whole(*n, &mut out));
        FilterValue::Nested(ty.to_string(), out)
    })
}

fn same_filter(a: &[FilterNode], b: &[FilterNode]) -> bool {
    fn unknown(n: &FilterNode) -> bool {
        match n {
            FilterNode::Item { right, .. } => matches!(right, FilterValue::Nested(ty, _)
                if ty != "v8:StandardPeriod"),
            FilterNode::Group { items, .. } | FilterNode::Fixed(items) => items.iter().any(unknown),
        }
    }
    a == b && !a.iter().any(unknown)
}

fn right_value(r: roxmltree::Node) -> FilterValue {
    let (ty, text) = typed_value(r);
    if let Some(nested) = nested_value(&ty, &[r]) {
        return nested;
    }
    let kids = |tag: &'static str| {
        r.children()
            .filter(move |c| c.is_element() && c.tag_name().name() == tag)
    };
    match ty.rsplit(':').next().unwrap_or("") {
        "Field" => FilterValue::Field(text.trim().to_string()),
        "Array" | "FixedArray" => FilterValue::List(kids("Value").map(typed_value).collect()),
        "ValueListType" => FilterValue::List(
            kids("item")
                .filter_map(|i| {
                    i.children()
                        .find(|c| c.is_element() && c.tag_name().name() == "value")
                })
                .map(typed_value)
                .collect(),
        ),
        _ => FilterValue::One(ty, text),
    }
}

fn filter_nodes(n: roxmltree::Node) -> Vec<FilterNode> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &str) -> Option<roxmltree::Node<'a, 'i>> {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
    }
    let text =
        |n: Option<roxmltree::Node>| n.and_then(|c| c.text()).unwrap_or("").trim().to_string();
    let mut out = Vec::new();
    for it in n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        if text(child(it, "use")) == "false" {
            continue;
        }
        let ty = it
            .attribute((XSI, "type"))
            .unwrap_or("")
            .rsplit(':')
            .next()
            .unwrap_or("");
        if ty == "FilterItemGroup" {
            let items = filter_nodes(it);
            if !items.is_empty() {
                out.push(FilterNode::Group {
                    kind: text(child(it, "groupType")),
                    items,
                });
            }
            continue;
        }
        out.push(FilterNode::Item {
            field: text(child(it, "left")),
            comparison: text(child(it, "comparisonType")),
            right: right_of_item(it),
        });
    }
    out
}

fn right_of_item(it: roxmltree::Node) -> FilterValue {
    let rights: Vec<_> = it
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "right")
        .collect();
    match rights.as_slice() {
        [] => FilterValue::None,
        [one] => right_value(*one),
        many if nested_value("", many).is_some() => {
            nested_value("", many).unwrap_or(FilterValue::None)
        }
        many => FilterValue::List(many.iter().map(|r| typed_value(*r)).collect()),
    }
}

pub(crate) fn user_filter_where(
    ex: &mut Execution,
    t: &MainTable,
    nodes: &[FilterNode],
    params: &mut Vec<(String, Value)>,
) -> Result<Vec<String>, QueryError> {
    filter_conditions(ex, t, nodes, params, &|path| {
        Ok((path.to_string(), filter_column(t, path)?))
    })
}

fn filter_column(t: &MainTable, path: &str) -> Result<String, QueryError> {
    if t.closes_path(path) {
        return Err(super::dlist::closed_setting("отбора", path));
    }
    let (first, rest) = match path.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (path, None),
    };
    let same = |n: &str| super::dlist::same_word(n, first);
    let col = t
        .fields
        .iter()
        .find(|f| f.en.is_some_and(&same) || same(&f.ru))
        .map(|f| f.ru.to_string())
        .or_else(|| {
            t.standard
                .iter()
                .find(|(en, ru)| same(en) || same(ru))
                .map(|(_, ru)| ru.to_string())
        })
        .or_else(|| {
            let own = t.own.as_ref()?;
            let c = own.columns.iter().find(|c| same(&c.name))?;
            Some(c.name.clone())
        })
        .or_else(|| {
            let own = t.own.as_ref()?;
            let (_, column) = own.filter_only.iter().find(|(f, _)| same(f))?;
            Some(column.clone())
        })
        .ok_or_else(|| {
            unobserved(format!(
                "the field {path} of a filter of the user settings of {}",
                t.object.name
            ))
        })?;
    Ok(match rest {
        Some(r) => format!("Т.{col}.{r}"),
        None => format!("Т.{col}"),
    })
}

fn field_types(t: &MainTable, field: &str) -> Option<Vec<String>> {
    let names = |d: &md_model::TypeDescription| {
        d.types
            .iter()
            .map(|r| r.name.legacy_qname())
            .collect::<Option<Vec<String>>>()
    };
    let own = t
        .own_types
        .iter()
        .chain(t.computed.iter())
        .find(|(n, _)| n == field)
        .map(|(_, d)| d);
    if let Some(types) = own.and_then(names).filter(|l| !l.is_empty()) {
        return Some(types);
    }
    let o = t.object;
    let attribute = o
        .children
        .iter()
        .find(|c| {
            c.name == field
                && matches!(
                    c.tag,
                    ChildTag::Attribute
                        | ChildTag::Dimension
                        | ChildTag::Resource
                        | ChildTag::AddressingAttribute
                )
        })
        .and_then(|c| c.type_desc());
    if let Some(d) = attribute {
        return names(d);
    }
    let (en, _) = t
        .standard
        .iter()
        .find(|(en, ru)| *en == field || *ru == field)?;
    let one = |s: String| Some(vec![s]);
    let coded = |prop: &str| {
        let number = matches!(o.prop(prop), Some(MdValue::Text(v)) if v == "Number");
        one(if number { "xs:decimal" } else { "xs:string" }.to_string())
    };
    match *en {
        "Date" | "Period" => one("xs:dateTime".to_string()),
        "Number" if o.kind == MdKind::DocumentJournal => one("xs:string".to_string()),
        "Number" => coded("NumberType"),
        "Code" => coded("CodeType"),
        "Description" => one("xs:string".to_string()),
        "DeletionMark" | "Posted" | "Predefined" | "IsFolder" | "Active" | "Executed" => {
            one("xs:boolean".to_string())
        }
        "Type" if o.kind == MdKind::DocumentJournal => one("v8:Type".to_string()),
        "Ref" if o.kind == MdKind::DocumentJournal => match o.prop("RegisteredDocuments") {
            Some(MdValue::RefList(list)) => list
                .iter()
                .map(|r| {
                    let (_, name) = r.name.split_once('.')?;
                    Some(format!("cfg:DocumentRef.{name}"))
                })
                .collect(),
            _ => None,
        },
        "Ref" if o.kind == MdKind::Document => one(format!("cfg:DocumentRef.{}", o.name)),
        "Ref" | "Parent" if o.kind == MdKind::Catalog => one(format!("cfg:CatalogRef.{}", o.name)),
        _ => None,
    }
}

fn is_set_of_types(ty: &str) -> bool {
    ty.strip_prefix("cfg:")
        .is_some_and(|l| !l.contains("Ref.") || l.starts_with("DefinedType."))
}

fn types_of_sets(ex: &mut Execution, t: &MainTable, field: &str) -> Option<Vec<String>> {
    let app = appobj::application(ex)?;
    let cfg = &app.model().config;
    let desc = (t.object.children.iter())
        .find(|c| c.name == field)?
        .type_desc()?;
    let desc = cfg.expand_type(desc);
    let mut refs = Vec::new();
    super::report_fields::collect_ref_names(cfg, &desc, &mut refs);
    let mut out = Vec::new();
    for r in &desc.types {
        let ty = r.name.legacy_qname()?;
        if !ty.starts_with("cfg:") {
            out.push(ty);
        }
    }
    out.extend(refs.into_iter().map(|r| format!("cfg:{r}")));
    (!out.is_empty()).then_some(out)
}

fn any_length(t: &MainTable, field: &str) -> bool {
    let own = (t.own_types.iter().chain(t.computed.iter()))
        .find(|(n, _)| n == field)
        .map(|(_, d)| d);
    let of_object = || {
        (t.object.children.iter())
            .find(|c| c.name == field)?
            .type_desc()
    };
    own.or_else(of_object).is_some_and(|d| {
        matches!(d.types.as_slice(), [one] if one.name.to_string() == "xs:string")
            && d.string.as_ref().is_some_and(|s| s.length == 0)
    })
}

fn filled_condition(
    ex: &mut Execution,
    t: &MainTable,
    field: &str,
    col: &str,
    filled: bool,
    value: &mut dyn FnMut(&mut Execution, Value) -> Result<String, QueryError>,
) -> Result<String, QueryError> {
    let refused = || {
        unobserved(format!(
            "the comparison {} of the field {field} of a filter of a list",
            if filled { "Filled" } else { "NotFilled" }
        ))
    };
    let types = field_types(t, field)
        .filter(|l| !l.is_empty())
        .ok_or_else(refused)?;
    let types = if types.iter().any(|ty| is_set_of_types(ty)) {
        types_of_sets(ex, t, field).ok_or_else(refused)?
    } else {
        types
    };
    let begins = format!("ПОДСТРОКА({col}, 1, 1000)");
    let col = if any_length(t, field) { &begins } else { col };
    let mut empties = Vec::with_capacity(types.len());
    for ty in &types {
        empties.push(match ty.as_str() {
            "xs:decimal" => "0".to_string(),
            "xs:string" => "\"\"".to_string(),
            "xs:dateTime" => "ДАТАВРЕМЯ(1, 1, 1)".to_string(),
            "xs:boolean" | "v8:Type" => continue,
            ty if ty.starts_with("cfg:EnumRef.") => format!(
                "ЗНАЧЕНИЕ(Перечисление.{}.ПустаяСсылка)",
                &ty["cfg:EnumRef.".len()..]
            ),
            ty if ty.starts_with("cfg:") && ty.contains("Ref.") => {
                let v = super::query::param_value(ex, ty, "00000000-0000-0000-0000-000000000000")?;
                value(ex, v)?
            }
            _ => return Err(refused()),
        });
    }
    if types.len() > 1 {
        empties.insert(0, "НЕОПРЕДЕЛЕНО".to_string());
        let all = empties.join(", ");
        return Ok(if filled {
            format!("НЕ {col} В ({all})")
        } else {
            format!("({col} В ({all}) ИЛИ {col} ЕСТЬ NULL)")
        });
    }
    Ok(match (empties.as_slice(), filled) {
        ([one], true) if types[0] == "xs:decimal" => format!("{col} <> {one} И {col} ЕСТЬ НЕ NULL"),
        ([one], true) => format!("{col} <> {one}"),
        ([one], false) => format!("({col} = {one} ИЛИ {col} ЕСТЬ NULL)"),
        (_, true) => format!("{col} ЕСТЬ НЕ NULL"),
        (_, false) => format!("{col} ЕСТЬ NULL"),
    })
}

fn filter_param_value(ex: &mut Execution, ty: &str, text: &str) -> Result<Value, QueryError> {
    if ty == "v8:Type" {
        let refused = || unobserved(format!("the type {text} in a filter of a list"));
        let (prefix, local) = text.split_once(':').ok_or_else(refused)?;
        let uri = match prefix {
            "cfg" => "",
            "xs" => "http://www.w3.org/2001/XMLSchema",
            "v8" => "http://v8.1c.ru/8.1/data/core",
            "ent" => "http://v8.1c.ru/8.1/data/enterprise",
            _ => return Err(refused()),
        };
        let found = ex
            .call_global(
                "ИзXMLТипа",
                &mut [Arg::Val(Value::from(local)), Arg::Val(Value::from(uri))],
            )
            .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
        return if matches!(found, Value::Undefined) {
            Err(refused())
        } else {
            Ok(found)
        };
    }
    if ty == STANDARD_DATE {
        let (variant, date) = text.split_once(' ').unwrap_or((text, ""));
        let v = super::dlist::xml_param_val_to_bsl(
            ex,
            &super::dlist::XmlParamVal::StandardBeginningDate {
                variant: variant.to_string(),
                date: date.to_string(),
            },
        )?;
        return super::dlist::eval_dynamic_param_value(ex, &v);
    }
    super::query::param_value(ex, ty, text)
}

type ColumnOf<'a> = dyn Fn(&str) -> Result<(String, String), QueryError> + 'a;

pub(crate) fn filter_conditions(
    ex: &mut Execution,
    t: &MainTable,
    nodes: &[FilterNode],
    params: &mut Vec<(String, Value)>,
    column: &ColumnOf,
) -> Result<Vec<String>, QueryError> {
    let mut conds = Vec::new();
    for n in nodes {
        if let Some(c) = filter_condition(ex, t, n, params, column)? {
            conds.push(c);
        }
    }
    Ok(conds)
}

fn unread_design_value(ty: &str, text: &str) -> bool {
    unread_design_name(ty, text) == Some(3)
}

fn unread_design_name(ty: &str, text: &str) -> Option<usize> {
    const KINDS: &[&str] = &[
        "Справочник",
        "Документ",
        "Перечисление",
        "ПланВидовХарактеристик",
        "ПланСчетов",
        "ПланВидовРасчета",
        "ПланОбмена",
        "БизнесПроцесс",
        "Задача",
        "Catalog",
        "Document",
        "Enum",
        "ChartOfCharacteristicTypes",
        "ChartOfAccounts",
        "ChartOfCalculationTypes",
        "ExchangePlan",
        "BusinessProcess",
        "Task",
    ];
    let parts: Vec<&str> = text.split('.').collect();
    let word = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_');
    let [kind, names @ ..] = parts.as_slice() else {
        return None;
    };
    let named = ty.ends_with(":string")
        && KINDS.contains(kind)
        && !names.is_empty()
        && names.iter().take(2).all(|n| word(n));
    named.then_some(parts.len().min(3))
}

fn may_hold_string(t: &MainTable, field: &str) -> bool {
    const STRINGS: &[&str] = &[
        "Наименование",
        "Description",
        "Код",
        "Code",
        "Номер",
        "Number",
        "ИмяПредопределенныхДанных",
        "PredefinedDataName",
    ];
    let folded = bsl_prim::fold_name(field);
    if STRINGS.iter().any(|n| bsl_prim::fold_name(n) == folded) {
        return true;
    }
    (t.object.children.iter())
        .find(|c| bsl_prim::fold_name(&c.name) == folded)
        .and_then(|c| c.type_desc())
        .is_some_and(|td| (td.types.iter()).any(|x| x.name.to_string().contains("string")))
}

fn filter_condition(
    ex: &mut Execution,
    t: &MainTable,
    n: &FilterNode,
    params: &mut Vec<(String, Value)>,
    column: &ColumnOf,
) -> Result<Option<String>, QueryError> {
    match n {
        FilterNode::Fixed(items) => {
            let mut parts = Vec::new();
            for i in items {
                if let Some(c) = filter_condition(ex, t, i, params, column)? {
                    parts.push(c);
                }
            }
            if parts.is_empty() {
                return Ok(None);
            }
            Ok(Some(parts.join(" И ")))
        }
        FilterNode::Group { kind, items } => {
            let mut parts = Vec::new();
            for i in items {
                if let Some(c) = filter_condition(ex, t, i, params, column)? {
                    parts.push(c);
                }
            }
            if parts.is_empty() {
                return Ok(None);
            }
            Ok(Some(match kind.as_str() {
                "OrGroup" => format!("({})", parts.join(" ИЛИ ")),
                "NotGroup" => format!("НЕ({})", parts.join(" И ")),
                _ => parts.join(" И "),
            }))
        }
        FilterNode::Item {
            field,
            comparison,
            right,
        } => {
            let path = field;
            let (field, col) = column(field)?;
            let field = field.as_str();
            let given: &[(String, String)] = match right {
                FilterValue::List(items) => items,
                _ => &[],
            };
            let one = match right {
                FilterValue::One(ty, text) => Some((ty, text)),
                _ => None,
            };
            if field_types(t, field).is_some_and(|x| matches!(x.as_slice(), [x] if x == "v8:Type"))
            {
                let mut absent = |(ty, text): (&str, &str)| {
                    unread_design_name(ty, text) == Some(2)
                        || ty == "v8:Type"
                            && text.starts_with("cfg:")
                            && filter_param_value(ex, ty, text).is_err()
                };
                let (gone, left): (Vec<_>, Vec<_>) = (given.iter().cloned())
                    .chain(one.map(|(ty, text)| (ty.clone(), text.clone())))
                    .partition(|(ty, text)| absent((ty, text)));
                if let Some((_, text)) = gone.first() {
                    eprintln!(
                        "yellowcode: the filter of a list of {} by {field} names a type not found, it is left out: {text}",
                        t.object.name
                    );
                    if left.is_empty() {
                        return Ok(None);
                    }
                    let known = FilterNode::Item {
                        field: path.clone(),
                        comparison: comparison.clone(),
                        right: FilterValue::List(left),
                    };
                    return filter_condition(ex, t, &known, params, column);
                }
            }
            if let Some((_, text)) = (given.iter().map(|(t, v)| (t, v)))
                .chain(one)
                .find(|(ty, text)| unread_design_value(ty, text))
                && !may_hold_string(t, field)
            {
                return Err(unobserved(format!(
                    "the value {text} of the filter of a list by {field}"
                )));
            }
            let mut value = |_: &mut Execution, v: Value| {
                let name = format!("ПФ{}", params.len());
                params.push((name.clone(), v));
                Ok::<_, QueryError>(format!("&{name}"))
            };
            let one = |ex: &mut Execution| -> Result<Value, QueryError> {
                match right {
                    FilterValue::One(ty, text) => filter_param_value(ex, ty, text),
                    FilterValue::None if matches!(comparison.as_str(), "Equal" | "NotEqual") => {
                        Ok(Value::Undefined)
                    }
                    _ => Err(unobserved(format!(
                        "the right value of the comparison {comparison} of a filter of a list"
                    ))),
                }
            };
            let list = |ex: &mut Execution| -> Result<Value, QueryError> {
                let mut vals = Vec::new();
                match right {
                    FilterValue::List(items) => {
                        for (ty, text) in items {
                            vals.push(filter_param_value(ex, ty, text)?);
                        }
                    }
                    FilterValue::One(ty, text) => vals.push(filter_param_value(ex, ty, text)?),
                    FilterValue::None => {}
                    FilterValue::Field(_) | FilterValue::Nested(..) => {
                        return Err(unobserved(format!(
                            "the right value of the comparison {comparison} of a filter of a list"
                        )));
                    }
                }
                Ok(bsl_stdlib::new_array(vals))
            };
            let escaped = |ex: &mut Execution,
                           prefix: &str,
                           suffix: &str|
             -> Result<Value, QueryError> {
                let Value::String(s) = one(ex)? else {
                    return Err(unobserved(format!(
                        "the comparison {comparison} of a filter of a list with a value not a string"
                    )));
                };
                let mut e = String::new();
                for ch in s.to_string_lossy().chars() {
                    if matches!(ch, '%' | '_' | '[' | '/') {
                        e.push('/');
                    }
                    e.push(ch);
                }
                Ok(Value::from(format!("{prefix}{e}{suffix}").as_str()))
            };
            if let FilterValue::Field(other) = right {
                let op = match comparison.as_str() {
                    "Equal" => "=",
                    "NotEqual" => "<>",
                    "Greater" => ">",
                    "GreaterOrEqual" => ">=",
                    "Less" => "<",
                    "LessOrEqual" => "<=",
                    c => {
                        return Err(unobserved(format!(
                            "the comparison {c} of a field with a field in a filter of a list"
                        )));
                    }
                };
                return Ok(Some(format!("{col} {op} {}", column(other)?.1)));
            }
            let c = match comparison.as_str() {
                "Equal" | "NotEqual" | "Greater" | "GreaterOrEqual" | "Less" | "LessOrEqual" => {
                    let op = match comparison.as_str() {
                        "Equal" => "=",
                        "NotEqual" => "<>",
                        "Greater" => ">",
                        "GreaterOrEqual" => ">=",
                        "Less" => "<",
                        _ => "<=",
                    };
                    let v = one(ex)?;
                    format!("{col} {op} {}", value(ex, v)?)
                }
                "InList" | "NotInList" => {
                    let v = list(ex)?;
                    let p = value(ex, v)?;
                    let c = format!("{col} В ({p})");
                    if comparison == "NotInList" {
                        format!("НЕ {c}")
                    } else {
                        c
                    }
                }
                "InHierarchy" | "NotInHierarchy" => {
                    let v = list(ex)?;
                    let p = value(ex, v)?;
                    let c = format!("{col} В ИЕРАРХИИ ({p})");
                    if comparison == "NotInHierarchy" {
                        format!("НЕ {c}")
                    } else {
                        c
                    }
                }
                "InListByHierarchy" | "NotInListByHierarchy" => {
                    let v = list(ex)?;
                    let p = value(ex, v)?;
                    let c = format!("{col} В ИЕРАРХИИ ({p})");
                    if comparison == "NotInListByHierarchy" {
                        format!("НЕ {c}")
                    } else {
                        c
                    }
                }
                "Contains" | "NotContains" | "BeginsWith" | "NotBeginsWith" | "Like"
                | "NotLike" => {
                    let v = match comparison.as_str() {
                        "Contains" | "NotContains" => escaped(ex, "%", "%")?,
                        "BeginsWith" | "NotBeginsWith" => escaped(ex, "", "%")?,
                        _ => one(ex)?,
                    };
                    let p = value(ex, v)?;
                    let c = format!("{col} ПОДОБНО {p} СПЕЦСИМВОЛ \"/\"");
                    if comparison.starts_with("Not") {
                        format!("НЕ {c}")
                    } else {
                        c
                    }
                }
                "Filled" | "NotFilled" => {
                    filled_condition(ex, t, field, &col, comparison == "Filled", &mut value)?
                }
                other => {
                    return Err(unobserved(format!(
                        "the comparison {other} of a filter of the user settings of a list"
                    )));
                }
            };
            Ok(Some(c))
        }
    }
}

const STORED_SETTINGS_NS: &str = " xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

const STORED_PREFIXES: &[(&str, &str)] = &[
    ("", "http://v8.1c.ru/8.1/data-composition-system/settings"),
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
];

pub(crate) const WIRE_ROOT_NS: &str = " xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

pub(crate) fn stored_user_settings_of(wire: &str) -> Result<Vec<u8>, QueryError> {
    let text = format!("<w{WIRE_ROOT_NS}>{wire}</w>");
    let doc = xml_tree::parse(&text)
        .map_err(|e| QueryError::Request(format!("the user settings of a list: {e}")))?;
    let Some(root) = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    else {
        return Err(unobserved(
            "the user settings of a list without userSettings",
        ));
    };
    let mut s = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<UserSettings");
    s.push_str(STORED_SETTINGS_NS);
    s.push('>');
    for c in root.children().filter(|c| c.is_element()) {
        stored_element(c, 1, &mut s)?;
    }
    s.push_str("\r\n</UserSettings>");
    Ok(s.into_bytes())
}

fn stored_prefix(ns: Option<&str>) -> Option<&'static str> {
    STORED_PREFIXES
        .iter()
        .find(|(_, n)| Some(*n) == ns)
        .map(|(p, _)| *p)
}

fn named_value<'a>(n: roxmltree::Node<'a, '_>) -> Option<(&'a str, &'a str)> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let ty = known_qname(n, n.attribute((XSI, "type"))?);
    if ty != "v8:Type" && !ty.ends_with(":Color") {
        return None;
    }
    let (prefix, local) = n.text()?.trim().split_once(':')?;
    Some((n.lookup_namespace_uri(Some(prefix))?, local))
}

fn undeclared(prefix: &str) -> QueryError {
    unobserved(format!(
        "the prefix {prefix:?} of a type of the user settings of a list not declared"
    ))
}

fn stored_element(n: roxmltree::Node, depth: usize, s: &mut String) -> Result<(), QueryError> {
    use super::xml::escape;
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let tag = match stored_prefix(n.tag_name().namespace()) {
        Some("") => n.tag_name().name().to_string(),
        Some(p) => format!("{p}:{}", n.tag_name().name()),
        None => {
            return Err(unobserved(format!(
                "an element {} of the user settings of a list in another namespace",
                n.tag_name().name()
            )));
        }
    };
    s.push_str("\r\n");
    s.push_str(&"\t".repeat(depth));
    s.push('<');
    s.push_str(&tag);
    for a in n.attributes() {
        if a.namespace() == Some(XSI) && a.name() == "type" {
            let (prefix, local) = a.value().split_once(':').unwrap_or(("", a.value()));
            let ns = n.lookup_namespace_uri((!prefix.is_empty()).then_some(prefix));
            match stored_prefix(ns) {
                Some("") => s.push_str(&format!(" xsi:type=\"{local}\"")),
                Some(p) => s.push_str(&format!(" xsi:type=\"{p}:{local}\"")),
                None => {
                    let ns = ns.ok_or_else(|| undeclared(prefix))?;
                    s.push_str(" xmlns:d6p1=\"");
                    escape(ns, s);
                    s.push_str(&format!("\" xsi:type=\"d6p1:{local}\""));
                }
            }
        } else if a.name() == "iID" && a.namespace().is_none() {
            continue;
        } else {
            return Err(unobserved(format!(
                "the attribute {} of an element of the user settings of a list",
                a.name()
            )));
        }
    }
    let children: Vec<_> = n.children().filter(|c| c.is_element()).collect();
    if children.is_empty() {
        let mut text = n.text().unwrap_or_default().to_string();
        let ty = n.attribute((XSI, "type")).map(|t| known_qname(n, t));
        if ty.as_deref() == Some("v8:Type")
            && let Some((prefix, _)) = text.trim().split_once(':')
            && n.lookup_namespace_uri(Some(prefix)).is_none()
        {
            return Err(undeclared(prefix));
        }
        if let Some((ns, local)) = named_value(n) {
            text = match stored_prefix(Some(ns)) {
                Some("") => local.to_string(),
                Some(p) => format!("{p}:{local}"),
                None => {
                    s.push_str(" xmlns:d5p1=\"");
                    escape(ns, s);
                    s.push('"');
                    format!("d5p1:{local}")
                }
            };
        }
        if text.is_empty() {
            s.push_str("/>");
        } else {
            s.push('>');
            super::xml::escape_text(&text, s);
            s.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    s.push('>');
    for c in children {
        stored_element(c, depth + 1, s)?;
    }
    s.push_str("\r\n");
    s.push_str(&"\t".repeat(depth));
    s.push_str(&format!("</{tag}>"));
    Ok(())
}

pub(crate) fn wire_user_settings_of(file: &[u8]) -> Result<String, QueryError> {
    let text = std::str::from_utf8(file)
        .map_err(|_| unobserved("stored user settings of a list not in UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = xml_tree::parse(text)
        .map_err(|e| unobserved(format!("stored user settings of a list: {e}")))?;
    let root = doc.root_element();
    if root.tag_name().name() != "UserSettings"
        || stored_prefix(root.tag_name().namespace()) != Some("")
    {
        return Err(unobserved(
            "stored user settings of a list without UserSettings",
        ));
    }
    let mut s = format!("<userSettings{SETTINGS_COMPOSER_NS}>");
    for c in root.children().filter(|c| c.is_element()) {
        wire_element(c, false, 0, &mut s)?;
    }
    s.push_str("</userSettings>");
    Ok(s)
}

pub(crate) const SETTINGS_COMPOSER_NS: &str = " xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

fn wire_element(
    n: roxmltree::Node,
    numbered: bool,
    iid: usize,
    s: &mut String,
) -> Result<(), QueryError> {
    use super::xml::escape;
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    const CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
    let tag = match stored_prefix(n.tag_name().namespace()) {
        Some("") => n.tag_name().name().to_string(),
        Some(p) => format!("{p}:{}", n.tag_name().name()),
        None => {
            return Err(unobserved(format!(
                "an element {} of stored user settings of a list in another namespace",
                n.tag_name().name()
            )));
        }
    };
    s.push('<');
    s.push_str(&tag);
    for a in n.attributes() {
        if a.namespace() == Some(XSI) && a.name() == "type" {
            let (prefix, local) = a.value().split_once(':').unwrap_or(("", a.value()));
            let ns = n.lookup_namespace_uri((!prefix.is_empty()).then_some(prefix));
            let p = match stored_prefix(ns) {
                Some(p) => p,
                None if ns == Some(CONFIG) => "cfg",
                None => {
                    return Err(unobserved(format!(
                        "a type of stored user settings of a list in the namespace {}",
                        ns.unwrap_or_default()
                    )));
                }
            };
            s.push_str(" xsi:type=\"");
            if !p.is_empty() {
                s.push_str(p);
                s.push(':');
            }
            escape(local, s);
            s.push('"');
        } else {
            return Err(unobserved(format!(
                "the attribute {} of an element of stored user settings of a list",
                a.name()
            )));
        }
    }
    if numbered && is_settings_item(n) {
        s.push_str(&format!(" iID=\"{iid}\""));
    }
    let children: Vec<_> = n.children().filter(|c| c.is_element()).collect();
    if children.is_empty() {
        let mut text = n.text().unwrap_or_default().to_string();
        if let Some((ns, local)) = named_value(n) {
            text = match stored_prefix(Some(ns)) {
                Some("") => local.to_string(),
                Some(p) => format!("{p}:{local}"),
                None if ns == CONFIG => format!("cfg:{local}"),
                None => {
                    return Err(unobserved(format!(
                        "a value of stored user settings of a list in the namespace {ns}"
                    )));
                }
            };
        }
        if text.is_empty() {
            s.push_str("/>");
        } else {
            s.push('>');
            super::xml::escape_text(&text, s);
            s.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    s.push('>');
    let mut k = 0;
    for c in children {
        if is_settings_item(c) {
            k += 1;
        }
        wire_element(c, true, k, s)?;
    }
    s.push_str(&format!("</{tag}>"));
    Ok(())
}

pub(crate) fn variant_parts(wire: &str) -> Result<(Vec<UserPart>, String), QueryError> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let text = format!("<w{WIRE_ROOT_NS}>{wire}</w>");
    let doc = xml_tree::parse(&text)
        .map_err(|e| unobserved(format!("the user settings of a variant: {e}")))?;
    let list = doc.root_element();
    let parts = read_user_settings(list);
    let Some(user) = list
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    else {
        return Err(unobserved(
            "the user settings of a variant without userSettings",
        ));
    };
    let mut reduced = String::new();
    let mut at = 0;
    for part in user.children().filter(|c| {
        c.is_element()
            && c.attribute((XSI, "type"))
                .is_some_and(|t| matches!(t.rsplit(':').next(), Some("Filter" | "Order")))
    }) {
        let r = part.range();
        reduced.push_str(&text[at..r.start]);
        let id = part
            .children()
            .find(|c| c.tag_name().name() == "userSettingID")
            .and_then(|c| c.text())
            .unwrap_or_default();
        let kind = part.attribute((XSI, "type")).unwrap_or_default();
        reduced.push_str(&format!(
            "<item xsi:type=\"{kind}\"><userSettingID>{id}</userSettingID></item>"
        ));
        at = r.end;
    }
    reduced.push_str(&text[at..]);
    Ok((parts, reduced))
}

pub(crate) fn prefixed_user_settings_content(xml: &str) -> Result<String, QueryError> {
    let text = format!("<w{WIRE_ROOT_NS}>{xml}</w>");
    let doc = xml_tree::parse(&text)
        .map_err(|e| unobserved(format!("the user settings of a list: {e}")))?;
    let Some(user) = doc
        .root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    else {
        return Err(unobserved(
            "the user settings of a list without userSettings",
        ));
    };
    let mut s = String::new();
    for c in user.children().filter(|c| c.is_element()) {
        prefixed_element(c, &mut s)?;
    }
    Ok(s)
}

fn answer_prefix(ns: Option<&str>) -> Option<&'static str> {
    match stored_prefix(ns) {
        Some("") => Some("dcsset"),
        Some(p) => Some(p),
        None if ns == Some("http://v8.1c.ru/8.1/data/enterprise/current-config") => Some("cfg"),
        None => None,
    }
}

fn prefixed_element(n: roxmltree::Node, s: &mut String) -> Result<(), QueryError> {
    use super::xml::escape;
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let Some(prefix) = answer_prefix(n.tag_name().namespace()) else {
        return Err(unobserved(format!(
            "an element {} of the user settings of a list in another namespace",
            n.tag_name().name()
        )));
    };
    let tag = format!("{prefix}:{}", n.tag_name().name());
    s.push('<');
    s.push_str(&tag);
    for a in n.attributes() {
        if a.namespace() == Some(XSI) && a.name() == "type" {
            let (p, local) = a.value().split_once(':').unwrap_or(("", a.value()));
            let ns = n.lookup_namespace_uri((!p.is_empty()).then_some(p));
            let Some(p) = answer_prefix(ns) else {
                return Err(unobserved(format!(
                    "a type of the user settings of a list in the namespace {}",
                    ns.unwrap_or_default()
                )));
            };
            s.push_str(&format!(" xsi:type=\"{p}:"));
            escape(local, s);
            s.push('"');
        } else if a.name() == "iID" && a.namespace().is_none() {
            s.push_str(" iID=\"");
            escape(a.value(), s);
            s.push('"');
        } else {
            return Err(unobserved(format!(
                "the attribute {} of an element of the user settings of a list",
                a.name()
            )));
        }
    }
    let children: Vec<_> = n.children().filter(|c| c.is_element()).collect();
    if children.is_empty() {
        let text = n.text().unwrap_or_default();
        if text.is_empty() {
            s.push_str("/>");
        } else {
            s.push('>');
            super::xml::escape_text(text, s);
            s.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    s.push('>');
    for c in children {
        prefixed_element(c, s)?;
    }
    s.push_str(&format!("</{tag}>"));
    Ok(())
}

fn is_settings_item(n: roxmltree::Node) -> bool {
    n.tag_name().name() == "item" && stored_prefix(n.tag_name().namespace()) == Some("")
}

pub(crate) fn stored_user_order(file: &[u8]) -> Option<Vec<(String, String)>> {
    let items = stored_order_items(file)?;
    items
        .into_iter()
        .map(|(field, kind, used)| used.then_some((field, kind)))
        .collect()
}

pub(crate) fn stored_order_items(file: &[u8]) -> Option<Vec<(String, String, bool)>> {
    let text = std::str::from_utf8(file).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let doc = xml_tree::parse(text).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "UserSettings" {
        return None;
    }
    let mut order = Vec::new();
    for part in root.children().filter(|c| c.is_element()) {
        if part.tag_name().name() != "item" {
            return None;
        }
        for c in part.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "userSettingID" => {}
                "item"
                    if part.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        == Some("Order") =>
                {
                    let kids: Vec<roxmltree::Node> =
                        c.children().filter(|k| k.is_element()).collect();
                    let names: Vec<&str> = kids.iter().map(|k| k.tag_name().name()).collect();
                    let (kids, names, used) = match names.as_slice() {
                        ["use", rest @ ..] => (
                            &kids[1..],
                            rest,
                            kids[0].text().map(str::trim) != Some("false"),
                        ),
                        all => (&kids[..], all, true),
                    };
                    if c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        != Some("OrderItemField")
                        || *names != ["field", "orderType"]
                    {
                        return None;
                    }
                    order.push((
                        kids[0].text().unwrap_or("").trim().to_string(),
                        kids[1].text().unwrap_or("").trim().to_string(),
                        used,
                    ));
                }
                _ => return None,
            }
        }
    }
    Some(order)
}

fn parse_group_row_node(p: roxmltree::Node) -> Option<GroupRowXml> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    if !p
        .attribute((XSI, "type"))?
        .ends_with(":DynamicalListGroupRow")
    {
        return None;
    }
    let kid = |n: &str| {
        p.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
    };
    let val_node = kid("GroupValue")?;
    let name = kid("GroupName")?.text().unwrap_or("").trim().to_string();
    let parent_node = kid("Parent")?;
    let parent = if parent_node.attribute((XSI, "nil")) == Some("true") {
        None
    } else {
        Some(Box::new(parse_group_row_node(parent_node)?))
    };
    let (ty, value) = if val_node.attribute((XSI, "nil")) == Some("true") {
        (None, String::new())
    } else {
        let ty = val_node.attribute((XSI, "type"))?.to_string();
        let raw = val_node.text().unwrap_or("");
        let v = if ty == "xs:string" {
            raw.to_string()
        } else {
            raw.trim().to_string()
        };
        (Some(ty), v)
    };
    Some(GroupRowXml {
        ty,
        value,
        name,
        parent,
    })
}

fn read_group_row_xml(r: &roxmltree::Node, tag: &str) -> Option<GroupRowXml> {
    r.children()
        .filter(|c| c.is_element() && c.tag_name().name() == tag)
        .find_map(parse_group_row_node)
}

fn read_group_rows_xml(r: &roxmltree::Node, tag: &str) -> Vec<GroupRowXml> {
    r.children()
        .filter(|c| c.is_element() && c.tag_name().name() == tag)
        .filter_map(parse_group_row_node)
        .collect()
}

fn read_fixed_filter(list: roxmltree::Node) -> Option<Vec<FilterNode>> {
    let composer = list
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "SettingsComposer")?;
    let mut result: Option<Vec<FilterNode>> = None;
    for child in composer.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "fixedSettings" => {
                let nodes = child
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "filter")
                    .map(filter_nodes)
                    .unwrap_or_default();
                result = Some(nodes);
            }
            "emptyFixedSettings" if child.text().is_some_and(|t| t.trim() == "true") => {
                result = Some(Vec::new());
            }
            _ => {}
        }
    }
    result
}

fn read_settings_filter(list: roxmltree::Node) -> Option<SettingsFilter> {
    let child = |n: roxmltree::Node<'_, '_>, tag: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .map(|c| c.id())
    };
    let doc = list.document();
    let composer = doc.get_node(child(list, "SettingsComposer")?)?;
    let settings = doc.get_node(child(composer, "settings")?)?;
    let filter = child(settings, "filter").and_then(|id| doc.get_node(id));
    Some(SettingsFilter {
        sent: true,
        ..filter.map(SettingsFilter::of_node).unwrap_or_default()
    })
}

#[allow(clippy::type_complexity)]
fn read_composer_data_params(
    list: roxmltree::Node,
) -> (
    Option<Vec<super::dlist::XmlDataParam>>,
    Option<Vec<super::dlist::XmlDataParam>>,
    Vec<super::dlist::XmlDataParam>,
) {
    let Some(composer) = list
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "SettingsComposer")
    else {
        return (None, None, Vec::new());
    };
    let mut fixed = None;
    let mut settings = None;
    let mut user = Vec::new();
    for child in composer.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "fixedSettings" => {
                let items = child
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "dataParameters")
                    .map(super::dlist::parse_xml_data_params)
                    .unwrap_or_default();
                fixed = Some(items);
            }
            "emptyFixedSettings" if child.text().is_some_and(|t| t.trim() == "true") => {
                fixed = Some(Vec::new());
            }
            "settings" => {
                let items = child
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "dataParameters")
                    .map(super::dlist::parse_xml_data_params)
                    .unwrap_or_default();
                settings = Some(items);
            }
            "userSettings" => {
                for it in child
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "item")
                {
                    let ty = it
                        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        .unwrap_or("");
                    let local = ty.rsplit(':').next().unwrap_or(ty);
                    if matches!(local, "DataParameterValue" | "SettingsParameterValue")
                        && let Some(p) = super::dlist::parse_xml_data_param_item(it)
                    {
                        user.push(p);
                    } else if local == "DataParameters" {
                        user.extend(super::dlist::parse_xml_data_params(it));
                    }
                }
            }
            _ => {}
        }
    }
    (fixed, settings, user)
}

fn read_search(node: roxmltree::Node) -> Result<ListSearch, QueryError> {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let mut path = None;
    let mut comp = SearchComp::Exact;
    let mut val: Option<(Option<String>, String)> = None;
    for c in node.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "path" => path = Some(c.text().unwrap_or("").trim().to_string()),
            "comp" => {
                comp = match c.text().unwrap_or("").trim() {
                    "0" => SearchComp::StartsWith,
                    "1" => SearchComp::Contains,
                    other => {
                        return Err(unobserved(format!("dlist search comparison mode {other}")));
                    }
                };
            }
            "value" => {
                if c.attribute((XSI, "nil")) == Some("true") {
                    val = Some((None, String::new()));
                } else {
                    let ty = c
                        .attribute((XSI, "type"))
                        .map(str::to_string)
                        .ok_or_else(|| unobserved("dlist search value without xsi:type"))?;
                    val = Some((Some(ty), c.text().unwrap_or("").to_string()));
                }
            }
            other => {
                return Err(unobserved(format!("dlist search child element <{other}>")));
            }
        }
    }
    let path = path
        .filter(|p| !p.is_empty())
        .ok_or_else(|| QueryError::Request("dlist: <search> without <path>".into()))?;
    let (ty, value) =
        val.ok_or_else(|| QueryError::Request("dlist: <search> without <value>".into()))?;
    Ok(ListSearch {
        path,
        comp,
        ty,
        value,
    })
}

pub(crate) fn read_ask(body: &[u8]) -> Result<ListAsk, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("dlist: the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| QueryError::Request(format!("dlist: {e}")))?;
    let r = doc.root_element();
    let b = |n: &str| r.attribute(n) == Some("true");
    let typed = |n: &str| {
        r.children().find(|c| c.tag_name().name() == n).map(|c| {
            (
                c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or("")
                    .to_string(),
                match (c.first_element_child(), c.last_element_child()) {
                    (Some(a), Some(b)) => {
                        c.document().input_text()[a.range().start..b.range().end].to_string()
                    }
                    _ => c.text().unwrap_or("").trim().to_string(),
                },
            )
        })
    };
    let list = r.children().find(|c| c.tag_name().name() == "list");
    let state = list.and_then(|c| c.attribute("ChangeState")).unwrap_or("0");
    let composer = list.and_then(|l| {
        l.children()
            .find(|c| c.is_element() && c.tag_name().name() == "SettingsComposer")
    });
    let has_user_settings = composer.is_some_and(|sc| {
        sc.children()
            .any(|c| c.is_element() && c.tag_name().name() == "userSettings")
    });
    let empty_user_settings = composer.is_some_and(|sc| {
        sc.children().any(|c| {
            c.is_element()
                && c.tag_name().name() == "emptyUserSettings"
                && c.text().is_some_and(|t| t.trim() == "true")
        })
    });
    let fixed_filter = list.and_then(read_fixed_filter);
    let settings_filter = list.and_then(read_settings_filter);
    let (fixed_data_params, settings_data_params, user_data_params) = list
        .map(read_composer_data_params)
        .unwrap_or((None, None, Vec::new()));
    let user_settings = match list {
        Some(l) if has_user_settings => read_user_settings(l),
        _ => Vec::new(),
    };
    let user_settings_xml = list
        .filter(|_| has_user_settings)
        .and_then(user_settings_text);
    let search = match r.children().find(|c| c.tag_name().name() == "search") {
        Some(n) => Some(read_search(n)?),
        None => None,
    };
    let period = r
        .children()
        .find(|c| c.tag_name().name() == "period")
        .map(|p| {
            let text = |n: &str| {
                p.children()
                    .find(|c| c.tag_name().name() == n)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            (text("variant"), text("startDate"), text("endDate"))
        });
    let namespaces = r
        .namespaces()
        .filter_map(|n| Some((n.name()?.to_string(), n.uri().to_string())))
        .collect();
    Ok(ListAsk {
        period,
        namespaces,
        table: r
            .attribute("tableId")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        fid: r.attribute("formUUID").unwrap_or("").to_lowercase(),
        forward: b("forward"),
        backward: b("backward"),
        page: r
            .attribute("page")
            .and_then(|v| v.parse().ok())
            .unwrap_or(22),
        level: r
            .attribute("level")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1),
        source: r.attribute("source").and_then(|v| v.parse().ok()),
        parent: typed("parent").map(|(_, v)| v),
        group_parent_xml: read_group_row_xml(&r, "parent"),
        group_c_xml: read_group_row_xml(&r, "checkC"),
        group_cp_xml: read_group_row_xml(&r, "checkCP"),
        group_tp_xml: read_group_row_xml(&r, "checkTP"),
        group_fv_xml: read_group_row_xml(&r, "checkFV"),
        group_lv_xml: read_group_row_xml(&r, "checkLV"),
        group_sl_xml: read_group_rows_xml(&r, "checkSL"),
        group_on_xml: read_group_rows_xml(&r, "checkON"),
        group_current_xml: read_group_row_xml(&r, "current").filter(|_| b("autoParent")),
        group_after_xml: read_group_row_xml(&r, "current").filter(|_| !b("autoParent")),
        check_on: {
            let mut v: Vec<String> = Vec::new();
            for c in r.children().filter(|c| c.tag_name().name() == "checkON") {
                let ty = c
                    .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or("");
                if ty.is_empty() || ty.ends_with(":DynamicalListGroupRow") {
                    continue;
                }
                let k = c.text().unwrap_or("").trim().to_lowercase();
                if !k.is_empty() && !v.contains(&k) {
                    v.push(k);
                }
            }
            v
        },
        check_c: typed("checkC"),
        check_sl: typed("checkSL"),
        check_cp: typed("checkCP").is_some(),
        check_cp_value: typed("checkCP").map(|(_, v)| v),
        check_tp: typed("checkTP"),
        check_fv: typed("checkFV"),
        check_lv: typed("checkLV"),
        auto_parent: b("autoParent"),
        include_current: b("includeCurrent"),
        auto_level: b("autoLevel"),
        autopos: b("autopos"),
        need_descr: b("needDataDescr"),
        after: typed("current")
            .filter(|_| !b("autoParent"))
            .map(|(_, v)| v),
        has_digest: r.attribute("dataDescrDigest").is_some(),
        digest: r.attribute("dataDescrDigest").map(str::to_string),
        settings_changed: state
            .parse::<u32>()
            .map_or(state != "0", |bits| bits & 1 != 0),
        has_user_settings,
        empty_user_settings,
        fixed_filter,
        settings_filter,
        fixed_data_params,
        settings_data_params,
        user_data_params,
        user_settings,
        user_settings_xml,
        unread_settings: list.map(unread_settings).unwrap_or_default(),
        current: typed("current").filter(|_| b("autoParent")),
        show_tree: b("showTree"),
        refresh: b("refresh"),
        search,
        ftext: r
            .children()
            .find(|c| c.tag_name().name() == "ftext")
            .map(|c| c.text().unwrap_or("").to_string())
            .filter(|t| !t.split(ftext_separator).all(str::is_empty)),
        checks: r
            .children()
            .filter(|c| {
                matches!(
                    c.tag_name().name(),
                    "checkSL" | "checkC" | "checkFV" | "checkLV"
                )
            })
            .map(|c| {
                (
                    c.tag_name().name().to_string(),
                    c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        .unwrap_or("")
                        .to_string(),
                    match (c.first_element_child(), c.last_element_child()) {
                        (Some(a), Some(b)) => {
                            c.document().input_text()[a.range().start..b.range().end].to_string()
                        }
                        _ => c.text().unwrap_or("").trim().to_string(),
                    },
                )
            })
            .collect(),
        compare_bookmarks: b("compareBookmarksToCheck"),
        sort_tuples: r
            .children()
            .filter(|c| c.tag_name().name() == "requestedSortTuples")
            .map(|c| {
                (
                    c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        .unwrap_or("")
                        .to_string(),
                    c.text().unwrap_or("").trim().to_string(),
                )
            })
            .filter(|(_, v)| !v.is_empty())
            .collect(),
    })
}

fn cfg_ref_type_name(xml_ty: &str) -> Option<String> {
    let rest = xml_ty.strip_prefix("cfg:")?;
    let (kind, name) = rest.split_once('.')?;
    let ru = match kind {
        "CatalogRef" => "СправочникСсылка",
        "DocumentRef" => "ДокументСсылка",
        "EnumRef" => "ПеречислениеСсылка",
        "ChartOfCharacteristicTypesRef" => "ПланВидовХарактеристикСсылка",
        "ChartOfAccountsRef" => "ПланСчетовСсылка",
        "ChartOfCalculationTypesRef" => "ПланВидовРасчетаСсылка",
        "ExchangePlanRef" => "ПланОбменаСсылка",
        "BusinessProcessRef" => "БизнесПроцессСсылка",
        "TaskRef" => "ЗадачаСсылка",
        _ => return None,
    };
    Some(format!("{ru}.{name}"))
}

fn ensure_search_column(t: &MainTable, s: &mut Shape, path: &str) -> Result<String, QueryError> {
    if t.closes_path(path) {
        return Err(super::dlist::closed_setting("поиска", path));
    }
    let folded = bsl_prim::fold_name(path);
    let col_name = s
        .fields
        .iter()
        .find(|f| f.en.eq_ignore_ascii_case(path) || bsl_prim::fold_name(&f.ru) == folded)
        .and_then(|f| f.column.clone())
        .or_else(|| {
            t.fields
                .iter()
                .find(|f| {
                    f.en.is_some_and(|e| e.eq_ignore_ascii_case(path))
                        || bsl_prim::fold_name(&f.ru) == folded
                })
                .map(|f| f.ru.clone())
        })
        .or_else(|| {
            t.object
                .children
                .iter()
                .find(|c| {
                    matches!(
                        c.tag,
                        ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
                    ) && bsl_prim::fold_name(&c.name) == folded
                })
                .map(|c| c.name.clone())
        })
        .ok_or_else(|| unobserved(format!("dlist search on unknown field {path}")))?;
    if !s.select.iter().any(|(_, a)| a == &col_name) {
        s.select.push((format!("Т.{col_name}"), col_name.clone()));
    }
    Ok(col_name)
}

fn doc_type_search(
    cfg: &Configuration,
    s: &Shape,
    search: &ListSearch,
) -> Result<(Vec<String>, String), QueryError> {
    let clsids = s
        .fields
        .iter()
        .find_map(|f| match &f.cell {
            Cell::DocType { clsids } => Some(clsids.clone()),
            _ => None,
        })
        .filter(|_| search.path == "Type" && search.comp == SearchComp::Exact)
        .ok_or_else(|| unobserved(format!("dlist search by a type on {}", search.path)))?;
    let name = search
        .value
        .trim()
        .strip_prefix("{http://v8.1c.ru/8.1/data/enterprise/current-config}")
        .and_then(|n| n.strip_prefix("DocumentRef."))
        .ok_or_else(|| unobserved(format!("dlist search by the type {}", search.value)))?;
    let target = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Document && o.name == name)
        .and_then(|o| generated(o, "Ref"))
        .filter(|c| clsids.contains(c))
        .ok_or_else(|| unobserved(format!("dlist search by a type {name} not of the journal")))?;
    Ok((clsids, target))
}

enum SearchMatcher {
    Empty,
    Str {
        raw: String,
        needle: String,
        comp: SearchComp,
    },
    DateDay(u32, u32, u32),
    Exact(Value),
}

fn compile_search(ex: &mut Execution, search: &ListSearch) -> Result<SearchMatcher, QueryError> {
    let Some(ty) = search.ty.as_deref() else {
        return Ok(SearchMatcher::Empty);
    };
    match ty {
        "xs:string" => Ok(SearchMatcher::Str {
            raw: search.value.clone(),
            needle: search.value.to_lowercase(),
            comp: search.comp,
        }),
        "xs:boolean" => {
            if search.comp != SearchComp::Exact {
                return Err(unobserved("non-exact dlist search on boolean"));
            }
            Ok(SearchMatcher::Exact(Value::Bool(search.value == "true")))
        }
        "xs:decimal" | "xs:int" | "xs:integer" | "xs:double" => {
            if search.comp != SearchComp::Exact {
                return Err(unobserved("non-exact dlist search on number"));
            }
            let text = if search.value.is_empty() {
                "0"
            } else {
                &search.value
            };
            Ok(SearchMatcher::Exact(super::call::xml_value(
                ex,
                "Число",
                text,
            )?))
        }
        "xs:dateTime" => {
            if search.comp != SearchComp::Exact {
                return Err(unobserved("non-exact dlist search on dateTime"));
            }
            let text = if search.value.is_empty() {
                "0001-01-01T00:00:00"
            } else {
                &search.value
            };
            let v = super::call::xml_value(ex, "Дата", text)?;
            if let Value::Date(d) = v {
                let p = d.parts();
                return Ok(SearchMatcher::DateDay(p.year, p.month, p.day));
            }
            Ok(SearchMatcher::Exact(v))
        }
        other if other.starts_with("cfg:") => {
            if search.comp != SearchComp::Exact {
                return Err(unobserved(format!("non-exact dlist search on {other}")));
            }
            let ru_ty = cfg_ref_type_name(other)
                .ok_or_else(|| unobserved(format!("dlist search value of type {other}")))?;
            Ok(SearchMatcher::Exact(super::call::xml_value(
                ex,
                &ru_ty,
                &search.value,
            )?))
        }
        other => Err(unobserved(format!("dlist search value of type {other}"))),
    }
}

fn matches_search(
    ex: &mut Execution,
    m: &SearchMatcher,
    v: &Value,
    ref_cache: &mut HashMap<RefValue, String>,
) -> Result<bool, QueryError> {
    Ok(match m {
        SearchMatcher::Empty => match v {
            Value::Undefined | Value::Null => true,
            Value::String(s) => s.to_string_lossy().trim().is_empty(),
            _ => {
                if let Some(rv) = as_ref(v) {
                    return Ok(rv.is_empty());
                }
                ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
                    .is_ok_and(|b| matches!(b, Value::Bool(false)))
            }
        },
        SearchMatcher::Str { needle, comp, .. } => {
            let text = match v {
                Value::String(s) => s.to_string_lossy(),
                Value::Undefined | Value::Null => String::new(),
                other => {
                    if let Some(rv) = as_ref(other) {
                        if let Some(cached) = ref_cache.get(&rv) {
                            cached.clone()
                        } else {
                            let s = super::query::row_presentation(ex, other)?;
                            ref_cache.insert(rv, s.clone());
                            s
                        }
                    } else {
                        super::query::row_presentation(ex, other)?
                    }
                }
            };
            let hay = text.to_lowercase();
            match comp {
                SearchComp::Exact => hay.trim_end() == needle.trim_end(),
                SearchComp::StartsWith => hay.starts_with(needle.as_str()),
                SearchComp::Contains => hay.contains(needle.as_str()),
            }
        }
        SearchMatcher::DateDay(y, mo, d) => match v {
            Value::Date(got) => {
                let p = got.parts();
                (p.year, p.month, p.day) == (*y, *mo, *d)
            }
            _ => false,
        },
        SearchMatcher::Exact(want) => bsl_vm::ops::equal(v, want),
    })
}

fn is_default_order(order: &[(String, String)], auto_order: &[&str]) -> bool {
    order.is_empty()
        || (order.len() == auto_order.len()
            && order
                .iter()
                .zip(auto_order.iter())
                .all(|((f, d), a)| f == a && d == "Asc"))
}

fn default_user_settings(
    parts: &[UserPart],
    auto_order: &[&str],
    appearance: usize,
) -> Result<(), QueryError> {
    const ORDER: [&str; 5] = [
        "FilterItemComparison",
        "Filter",
        "Order",
        "ConditionalAppearance",
        "SettingStructure",
    ];
    let kinds: Vec<&str> = parts.iter().map(|p| p.kind.as_str()).collect();
    let positions: Option<Vec<usize>> = kinds
        .iter()
        .map(|k| {
            let k = if *k == "FilterItemGroup" {
                ORDER[0]
            } else {
                *k
            };
            ORDER.iter().position(|o| *o == k)
        })
        .collect();
    let in_order = |w: &[usize]| w[0] < w[1] || (w[0], w[1]) == (0, 0);
    if !positions.is_some_and(|p| p.windows(2).all(in_order)) {
        return Err(unobserved(format!(
            "dlist with the user settings {kinds:?} of the list"
        )));
    }
    for p in parts {
        let default = match p.kind.as_str() {
            "FilterItemComparison" | "FilterItemGroup" => true,
            "Order" => is_default_order(&p.order, auto_order),
            "ConditionalAppearance" => p.items == appearance,
            "Filter" => true,
            _ => p.items == 0,
        };
        if !default {
            return Err(unobserved(format!(
                "dlist with a changed {} of the list (user settings)",
                p.kind
            )));
        }
    }
    Ok(())
}

fn apply_user_settings(
    l: &ListRef,
    t: &super::dlist::MainTable,
    parts: &[UserPart],
    xml: Option<&str>,
    appearance: usize,
) -> Result<(), QueryError> {
    let (order, rest) = split_user_order(parts);
    default_user_settings(&rest, t.order_fields, appearance)?;
    set_user_order(l, t, order)?;
    *l.user_parts.borrow_mut() = Some(parts.to_vec());
    *l.variant_xml.borrow_mut() = None;
    let filter = parts.iter().find(|p| p.kind == "Filter");
    let has_user_filter =
        filter.is_some_and(|p| p.items > 0) || !l.settings_filter.borrow().items.is_empty();
    *l.sent_settings.borrow_mut() = xml.map(str::to_string);
    l.take_user_filter(Some(&UserFilter::of(parts)));
    *l.user_settings_xml.borrow_mut() = xml.filter(|_| has_user_filter).map(str::to_string);
    Ok(())
}

fn split_user_order(parts: &[UserPart]) -> (Vec<(String, String)>, Vec<UserPart>) {
    let mut order = Vec::new();
    let rest = parts
        .iter()
        .map(|p| {
            if p.kind == "Order" {
                order = p.order.clone();
                UserPart {
                    own: None,
                    filter: Vec::new(),
                    kind: p.kind.clone(),
                    items: 0,
                    order: Vec::new(),
                    used: p.used,
                    id: p.id.clone(),
                    plain: p.plain,
                }
            } else {
                p.clone()
            }
        })
        .collect();
    (order, rest)
}

fn set_user_order(
    l: &ListRef,
    t: &super::dlist::MainTable,
    order: Vec<(String, String)>,
) -> Result<(), QueryError> {
    if is_default_order(&order, t.order_fields) {
        l.user_order.borrow_mut().clear();
        return Ok(());
    }
    let mut chosen = Vec::with_capacity(order.len());
    for (field, kind) in order {
        let desc = match kind.as_str() {
            "Asc" => false,
            "Desc" => true,
            other => return Err(unobserved(format!("the order type {other} of a list"))),
        };
        if field.is_empty() || field.contains('.') || t.missing(&field) {
            return Err(unobserved(format!(
                "the order of a list by the field {field}"
            )));
        }
        chosen.push((field, desc));
    }
    *l.user_order.borrow_mut() = chosen;
    Ok(())
}

fn apply_composer_changes(
    l: &ListRef,
    t: &super::dlist::MainTable,
    ask: &ListAsk,
) -> Result<(), QueryError> {
    l.with_settings_filter(ask.settings_filter.as_ref(), || {
        if ask.empty_user_settings {
            l.take_user_filter(None);
            l.user_order.borrow_mut().clear();
            *l.user_parts.borrow_mut() = None;
            *l.user_settings_xml.borrow_mut() = None;
            *l.variant_xml.borrow_mut() = None;
            *l.sent_settings.borrow_mut() = None;
        } else if ask.has_user_settings {
            apply_user_settings(
                l,
                t,
                &ask.user_settings,
                ask.user_settings_xml.as_deref(),
                l.appearance.len(),
            )?;
        }
        Ok(())
    })?;
    if let Some(fixed) = &ask.fixed_filter {
        let mut uf = l.user_filter.borrow_mut();
        uf.retain(|n| !matches!(n, FilterNode::Fixed(_)));
        if !fixed.is_empty() {
            uf.push(FilterNode::Fixed(fixed.clone()));
        }
    }
    Ok(())
}

std::thread_local! {
    static USER_DATA_PARAMS: std::cell::RefCell<
        std::collections::HashMap<(String, i32), Vec<super::dlist::XmlDataParam>>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
    static SETTINGS_PARAMS_OVERRIDDEN: std::cell::RefCell<
        std::collections::HashSet<(String, i32)>,
    > = std::cell::RefCell::new(std::collections::HashSet::new());
}

fn clear_user_data_params(fid: &str, table: i32) {
    let key = (fid.to_lowercase(), table);
    USER_DATA_PARAMS.with(|m| {
        m.borrow_mut().remove(&key);
    });
    SETTINGS_PARAMS_OVERRIDDEN.with(|s| {
        s.borrow_mut().remove(&key);
    });
}

fn patch_list_data_params_slot(
    ex: &mut Execution,
    list: &Value,
    slot: super::dlist::DataParamSlot,
    incoming: &[super::dlist::XmlDataParam],
) -> Result<(), QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let params = match slot {
        super::dlist::DataParamSlot::Fixed => ex.get_member(list, "Параметры").map_err(code)?,
        super::dlist::DataParamSlot::Settings => {
            let composer = ex.get_member(list, "КомпоновщикНастроек").map_err(code)?;
            let settings = ex.get_member(&composer, "Настройки").map_err(code)?;
            ex.get_member(&settings, "ПараметрыДанных").map_err(code)?
        }
    };
    let items = ex.get_member(&params, "Элементы").map_err(code)?;
    ex.call_method(&items, "Очистить", &mut [], false)
        .map_err(code)?;
    for p in incoming {
        if p.name.is_empty() {
            continue;
        }
        let lp = super::dlist::xml_data_param_to_list_param(ex, p)?;
        let it = ex
            .call_method(&items, "Добавить", &mut [], true)
            .map_err(code)?;
        ex.set_member(&it, "Параметр", dcs_objects::new_parameter(&lp.name))
            .map_err(code)?;
        ex.set_member(&it, "Значение", lp.value).map_err(code)?;
        ex.set_member(&it, "Использование", Value::Bool(lp.used))
            .map_err(code)?;
        if let Some(uid) = &lp.user_setting_id {
            let _ = ex.set_member(
                &it,
                "ИдентификаторПользовательскойНастройки",
                Value::from(uid.as_str()),
            );
        }
    }
    Ok(())
}

fn form_xml_data_params(cfg: &Configuration, l: &ListRef) -> Vec<super::dlist::XmlDataParam> {
    super::descr::form_xml_text(cfg, l.form)
        .map(|text| super::dlist::list_attr(&text, &l.attr).data_params)
        .unwrap_or_default()
}

fn stash_form_own_params(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    form: &crate::open::ServerForm,
) -> Result<(), QueryError> {
    let (runtime_settings, fixed) = match form.form.attribute(&l.attr) {
        Some(v) => (
            super::dlist::read_list_data_params(ex, &v, super::dlist::DataParamSlot::Settings)?,
            super::dlist::read_list_data_params(ex, &v, super::dlist::DataParamSlot::Fixed)?,
        ),
        None => (Vec::new(), Vec::new()),
    };
    let form_settings = form_xml_data_params(cfg, l);
    super::dlist::stash_open_list_params(
        l.form,
        &l.attr,
        super::dlist::StashedOwnParams {
            form_settings,
            runtime_settings,
            fixed,
        },
    );
    Ok(())
}

fn apply_resolved_own_params(s: &mut Shape, resolved: super::dlist::ResolvedOwnParams) {
    s.data_params = resolved.query_params;
    if resolved.vt_period.is_some() || resolved.vt_beg.is_some() || resolved.vt_end.is_some() {
        s.from = super::dlist::inject_vt_params(
            &s.from,
            resolved.vt_period.as_deref(),
            resolved.vt_beg.as_deref(),
            resolved.vt_end.as_deref(),
        );
    }
}

fn apply_own_query_params_from_stash(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    t: &MainTable,
    s: &mut Shape,
) -> Result<(), QueryError> {
    let Some(own) = &t.own else {
        return Ok(());
    };
    let stashed = super::dlist::get_open_list_params(l.form, &l.attr).unwrap_or_else(|| {
        super::dlist::StashedOwnParams {
            form_settings: form_xml_data_params(cfg, l),
            runtime_settings: Vec::new(),
            fixed: Vec::new(),
        }
    });
    let resolved = super::dlist::merge_own_query_params(
        ex,
        own,
        &stashed.form_settings,
        &stashed.runtime_settings,
        &[],
        &stashed.fixed,
    )?;
    apply_resolved_own_params(s, resolved);
    Ok(())
}

fn apply_own_query_params_from_form(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    form: &crate::open::ServerForm,
    ask: Option<&ListAsk>,
    t: &MainTable,
    s: &mut Shape,
) -> Result<(), QueryError> {
    let Some(own) = &t.own else {
        return Ok(());
    };
    let list_val = form.form.attribute(&l.attr);
    let key = ask.map(|a| (a.fid.to_lowercase(), l.table));
    if let Some(a) = ask {
        if let Some(fps) = &a.fixed_data_params
            && let Some(lv) = &list_val
        {
            patch_list_data_params_slot(ex, lv, super::dlist::DataParamSlot::Fixed, fps)?;
        }
        if let Some(sps) = &a.settings_data_params {
            if let Some(lv) = &list_val {
                patch_list_data_params_slot(ex, lv, super::dlist::DataParamSlot::Settings, sps)?;
            }
            if let Some(k) = &key {
                SETTINGS_PARAMS_OVERRIDDEN.with(|set| {
                    set.borrow_mut().insert(k.clone());
                });
            }
        }
        if let Some(k) = &key {
            if a.empty_user_settings {
                USER_DATA_PARAMS.with(|m| {
                    m.borrow_mut().remove(k);
                });
            } else if a.has_user_settings {
                USER_DATA_PARAMS.with(|m| {
                    m.borrow_mut().insert(k.clone(), a.user_data_params.clone());
                });
            }
        }
    }
    let (runtime_settings, fixed) = match &list_val {
        Some(v) => (
            super::dlist::read_list_data_params(ex, v, super::dlist::DataParamSlot::Settings)?,
            super::dlist::read_list_data_params(ex, v, super::dlist::DataParamSlot::Fixed)?,
        ),
        None => (Vec::new(), Vec::new()),
    };
    let settings_overridden = key
        .as_ref()
        .is_some_and(|k| SETTINGS_PARAMS_OVERRIDDEN.with(|set| set.borrow().contains(k)));
    let form_settings = if settings_overridden {
        Vec::new()
    } else {
        form_xml_data_params(cfg, l)
    };
    let user_params = key
        .as_ref()
        .and_then(|k| USER_DATA_PARAMS.with(|m| m.borrow().get(k).cloned()))
        .unwrap_or_default();
    super::dlist::stash_open_list_params(
        l.form,
        &l.attr,
        super::dlist::StashedOwnParams {
            form_settings: form_settings.clone(),
            runtime_settings: runtime_settings.clone(),
            fixed: fixed.clone(),
        },
    );
    let resolved = super::dlist::merge_own_query_params(
        ex,
        own,
        &form_settings,
        &runtime_settings,
        &user_params,
        &fixed,
    )?;
    apply_resolved_own_params(s, resolved);
    Ok(())
}

fn field_type(
    cfg: &Configuration,
    t: &super::dlist::MainTable,
    field: &str,
) -> Option<md_model::TypeDescription> {
    if t.object.kind == MdKind::DocumentJournal {
        return super::dlist::journal_column_type(cfg, t.object, field);
    }
    t.object
        .children
        .iter()
        .find(|c| {
            c.name == field
                && matches!(
                    c.tag,
                    ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
                )
        })
        .and_then(|c| c.type_desc())
        .cloned()
}

fn with_user_order(
    ex: &mut Execution,
    cfg: &Configuration,
    t: &super::dlist::MainTable,
    l: &ListRef,
    s: &mut Shape,
) -> Result<(), QueryError> {
    let items = rows_order(cfg, t, l);
    if items.is_empty() {
        return Ok(());
    }
    let mut open = Vec::new();
    for item in items {
        if !super::closed_columns::closes(ex, t, &item.0)? {
            open.push(item);
        }
    }
    let items = open;
    if items.is_empty() {
        return Ok(());
    }
    let app = appobj::application(ex).filter(|a| a.session_has_role_restrictions(ex));
    let clause = user_order_clause(cfg, t, &items, &s.order, &mut |o| {
        app.as_ref().is_none_or(|app| {
            md_model::parts::Right::from_name("Read").is_none_or(|read| {
                app.session_md_right(ex, appobj::RightTarget::Object(o.id), appobj::Right(read))
            })
        })
    });
    let has_folders = s.with_parent
        && t.object.kind != MdKind::ChartOfAccounts
        && text_prop(t.object, "HierarchyType") != Some("HierarchyOfItems");
    s.order = if has_folders {
        format!("Т.ЭтоГруппа УБЫВ, {clause}")
    } else {
        clause
    };
    Ok(())
}

fn rows_order(
    cfg: &Configuration,
    t: &super::dlist::MainTable,
    l: &ListRef,
) -> Vec<(String, bool)> {
    let user = l.user_order.borrow();
    if l.manual.is_some() {
        return user.clone();
    }
    let form = l.form_order.borrow();
    let mut order = Vec::new();
    if !user.is_empty() {
        order.clone_from(&user);
    } else if !l.has_user_order(&form.id) {
        order.clone_from(&form.shown);
    }
    let chosen = order.len();
    order.extend(form.hidden.iter().cloned());
    let known = |(f, _): &(String, bool)| {
        filter_column(t, f).is_ok()
            && field_type(cfg, t, f).is_none_or(|d| {
                !matches!(d.types.as_slice(), [one] if one.name.to_string() == "xs:string")
                    || d.string.as_ref().is_none_or(|s| s.length > 0)
            })
    };
    let mut k = 0;
    order.retain(|i| {
        k += 1;
        (!user.is_empty() && k <= chosen) || known(i)
    });
    let of_form = if user.is_empty() { 0 } else { chosen };
    for (f, _) in order.iter_mut().skip(of_form) {
        if let Ok(c) = filter_column(t, f) {
            *f = c.strip_prefix("Т.").unwrap_or(&c).to_string();
        }
    }
    let written: Vec<(String, String)> = (order.iter())
        .map(|(f, desc)| (f.clone(), if *desc { "Desc" } else { "Asc" }.to_string()))
        .collect();
    if user.is_empty() && is_default_order(&written, t.order_fields) {
        return Vec::new();
    }
    order
}

fn user_order_clause(
    cfg: &Configuration,
    t: &super::dlist::MainTable,
    items: &[(String, bool)],
    key_order: &str,
    reads: &mut dyn FnMut(&MdObject) -> bool,
) -> String {
    let dir = |desc: bool| if desc { " УБЫВ" } else { "" };
    let mut parts = Vec::new();
    for (field, desc) in items {
        let d = dir(*desc);
        let mut refs: Vec<String> = field_type(cfg, t, field)
            .map(|td| td.types.iter().map(|x| x.name.to_string()).collect())
            .unwrap_or_default();
        if let [one] = refs.as_slice()
            && let Some(chart) = one.strip_prefix("cfg:Characteristic.")
            && let Some(MdValue::Type(ct)) = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.name == chart)
                .and_then(|o| o.prop("Type"))
        {
            refs = ct.types.iter().map(|x| x.name.to_string()).collect();
        }
        if refs.is_empty()
            && t.object.kind == MdKind::Catalog
            && matches!(field.as_str(), "Владелец" | "Owner")
            && let Some(MdValue::RefList(l)) = t.object.prop("Owners")
        {
            refs = l
                .iter()
                .map(|r| {
                    r.name
                        .replacen(
                            "ChartOfCharacteristicTypes.",
                            "ChartOfCharacteristicTypesRef.",
                            1,
                        )
                        .replacen("Catalog.", "CatalogRef.", 1)
                })
                .collect();
        }
        if refs.is_empty()
            && matches!(field.as_str(), "Регистратор" | "Recorder")
            && matches!(
                t.object.kind,
                MdKind::AccumulationRegister
                    | MdKind::InformationRegister
                    | MdKind::AccountingRegister
                    | MdKind::CalculationRegister
            )
        {
            parts.push(format!("Т.{field}.Дата{d}"));
            parts.push(format!("Т.{field}{d}"));
            continue;
        }
        match auto_order(cfg, field, &refs, reads) {
            Some(first) => {
                parts.push(format!("{first}{d}"));
                parts.push(format!("Т.{field}{d}"));
            }
            None => parts.push(format!("Т.{field}{d}")),
        }
    }
    let last = items.last().is_some_and(|(_, desc)| *desc);
    if key_order
        .split(',')
        .any(|p| p.trim().starts_with("Т.Ссылка"))
        || key_order.is_empty()
    {
        parts.push(format!("Т.Ссылка{}", dir(last)));
    } else {
        let accumulation = matches!(
            t.object.kind,
            MdKind::AccumulationRegister | MdKind::AccountingRegister
        );
        for p in key_order
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .filter(|p| {
                !(accumulation
                    && (p.starts_with("Т.Период") || p.starts_with("Т.УточнениеПериода")))
            })
        {
            let base = p
                .strip_suffix(" УБЫВ")
                .or_else(|| p.strip_suffix(" ВОЗР"))
                .unwrap_or(p);
            parts.push(format!("{base}{}", dir(last)));
        }
    }
    parts.join(", ")
}

fn auto_order(
    cfg: &Configuration,
    field: &str,
    types: &[String],
    reads: &mut dyn FnMut(&MdObject) -> bool,
) -> Option<String> {
    let mut arms = Vec::new();
    let mut any_ref = false;
    let mut left_out = false;
    for ty in types {
        let Some((kind, name)) = ty.split_once("Ref.") else {
            continue;
        };
        any_ref = true;
        let kind = kind.rsplit(':').next().unwrap_or(kind);
        let (table, by) = match kind {
            "Catalog" | "ChartOfCharacteristicTypes" => {
                let md = if kind == "Catalog" {
                    MdKind::Catalog
                } else {
                    MdKind::ChartOfCharacteristicTypes
                };
                let object = (cfg.objects.iter()).find(|o| o.kind == md && o.name == name);
                if object.is_some_and(|o| !reads(o)) {
                    left_out = true;
                    continue;
                }
                let as_code = object.is_some_and(|o| {
                    matches!(o.prop("DefaultPresentation"), Some(MdValue::Text(p)) if p == "AsCode")
                });
                let table = if kind == "Catalog" {
                    "Справочник"
                } else {
                    "ПланВидовХарактеристик"
                };
                (
                    table,
                    if as_code {
                        "Код"
                    } else {
                        "Наименование"
                    },
                )
            }
            "Document" => {
                let object =
                    (cfg.objects.iter()).find(|o| o.kind == MdKind::Document && o.name == name);
                if object.is_some_and(|o| !reads(o)) {
                    left_out = true;
                    continue;
                }
                ("Документ", "Дата")
            }
            _ => return None,
        };
        arms.push((format!("{table}.{name}"), by));
    }
    if !any_ref || arms.is_empty() {
        return None;
    }
    if let ([(_, by)], 1) = (arms.as_slice(), types.len()) {
        return Some(format!("Т.{field}.{by}"));
    }
    let mut case = String::from("ВЫБОР");
    for (table, by) in &arms {
        let from = if left_out {
            format!("ВЫРАЗИТЬ(Т.{field} КАК {table})")
        } else {
            format!("Т.{field}")
        };
        case.push_str(&format!(
            " КОГДА Т.{field} ССЫЛКА {table} ТОГДА {from}.{by}"
        ));
    }
    case.push_str(&format!(" ИНАЧЕ Т.{field} КОНЕЦ"));
    Some(case)
}

fn unread_settings(element: roxmltree::Node) -> Vec<String> {
    let filled = |n: roxmltree::Node| (n.descendants()).any(|d| d.tag_name().name() == "item");
    let mut out = Vec::new();
    for composer in element
        .children()
        .filter(|c| c.tag_name().name() == "SettingsComposer")
    {
        for slot in composer.children().filter(|c| c.is_element()) {
            match slot.tag_name().name() {
                "userSettings" | "emptyUserSettings" | "emptyFixedSettings" => {}
                part @ ("fixedSettings" | "settings") => out.extend(
                    slot.children()
                        .filter(|c| c.is_element() && filled(*c))
                        .map(|c| c.tag_name().name())
                        .filter(|n| {
                            *n != "filter" && (part, *n) != ("fixedSettings", "dataParameters")
                        })
                        .map(|n| format!("{part}/{n}")),
                ),
                name if filled(slot) => out.push(name.to_string()),
                _ => {}
            }
        }
    }
    out
}

pub(crate) fn refreshed_by_itself(cfg: &Configuration, l: &ListRef, ask: &ListAsk) -> bool {
    let now = std::time::Instant::now();
    let before = l.refused_at.replace(Some(now));
    if l.may_give_rows().is_ok()
        || ask.settings_changed
        || !ask.refresh
        || ask.search.is_some()
        || ask.ftext.is_some()
    {
        return false;
    }
    let text = super::descr::form_xml_text(cfg, l.form).unwrap_or_default();
    let id = l.table.to_string();
    let period = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .ok()
        .and_then(|doc| {
            let table = doc.descendants().find(|n| {
                n.tag_name().name() == "Table" && n.attribute("id") == Some(id.as_str())
            })?;
            let of = |name: &str| {
                table
                    .children()
                    .find(|c| c.tag_name().name() == name)
                    .and_then(|c| c.text())
                    .map(str::trim)
            };
            (of("AutoRefresh") == Some("true")).then(|| {
                of("AutoRefreshPeriod")
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(60u64)
            })
        });
    let late = |p: u64| {
        before.is_some_and(|b| now - b >= std::time::Duration::from_millis(p * 1000 * 9 / 10))
    };
    period.is_some_and(late)
}

#[derive(Debug, Clone, Default)]
pub(crate) struct NotApplied(std::sync::Arc<std::sync::OnceLock<String>>);

impl ListRef {
    pub(crate) fn refuse_rows(&self, why: impl Into<String>) {
        let _ = self.not_applied.0.set(why.into());
    }

    pub(crate) fn may_give_rows(&self) -> Result<(), QueryError> {
        if let Some(why) = self.not_applied.0.get() {
            return Err(unobserved(why));
        }
        Ok(())
    }
}

fn not_read_of_own_query(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    list: Option<&Value>,
    c: &OwnQueryChanges,
) -> Option<String> {
    if c.settings.is_some() || c.fixed.is_some() || c.user.is_some() {
        let now = list.and_then(|list| super::query::list_code_filter(ex, list, &[]).ok());
        let Some(now) = now else {
            return Some(NOT_APPLIED.into());
        };
        if let Some(parts) = c.user {
            let given = now.base.nodes(Some(&UserFilter::of(parts)));
            if !same_filter(&given, &now.base.nodes(now.user_filter.as_ref())) {
                return Some(NOT_APPLIED.into());
            }
        }
        let none = UserFilter::default();
        for (given, now) in [
            (
                c.settings.map(|s| s.nodes(None)),
                now.base.nodes(Some(&none)),
            ),
            (c.fixed.cloned(), now.fixed_nodes),
        ] {
            let Some(given) = given.filter(|g| !same_filter(g, &now)) else {
                continue;
            };
            let mut fields = Vec::new();
            for n in given.iter().filter(|n| !now.contains(n)) {
                fields_of_filter(n, &mut fields);
            }
            return Some(if fields.is_empty() {
                format!("изменение отбора списка не применено{ROWS_NOT_SHOWN}")
            } else {
                format!(
                    "отбор списка по полю {} не применён{ROWS_NOT_SHOWN}",
                    fields.join(", ")
                )
            });
        }
    }
    if !c.unread.is_empty() || own_user_settings(cfg, l, c.user.unwrap_or_default()).is_err() {
        return Some(NOT_APPLIED.into());
    }
    (c.params.into_iter().flatten())
        .find(|p| super::dlist::xml_data_param_to_list_param(ex, p).is_err())
        .map(|p| value_not_applied(&p.name))
}

fn value_not_applied(name: &str) -> String {
    format!("значение параметра списка «{name}» не применено{ROWS_NOT_SHOWN}")
}

fn refuse_rows_by_value_list(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    list: &Value,
    params: &[super::dlist::XmlDataParam],
) {
    let several = |p: &&super::dlist::XmlDataParam| p.used && p.values.len() > 1;
    if !params.iter().any(|p| several(&p)) {
        return;
    }
    let text = match ex.get_member(list, "ТекстЗапроса") {
        Ok(Value::String(s)) if !s.to_string_lossy().trim().is_empty() => s.to_string_lossy(),
        _ => super::descr::form_xml_text(cfg, l.form)
            .and_then(|text| super::dlist::list_attr(&text, &l.attr).query_text)
            .unwrap_or_default(),
    };
    if let Some(p) = (params.iter().filter(several))
        .find(|p| super::dlist::query_names_parameter(&text, &p.name))
    {
        l.refuse_rows(value_not_applied(&p.name));
    }
}

struct OwnQueryChanges<'a> {
    settings: Option<&'a SettingsFilter>,
    fixed: Option<&'a Vec<FilterNode>>,
    params: Option<&'a Vec<super::dlist::XmlDataParam>>,
    user: Option<&'a [UserPart]>,
    unread: &'a [String],
}

fn fields_of_filter(n: &FilterNode, out: &mut Vec<String>) {
    match n {
        FilterNode::Item { field, .. } => {
            let name = format!("«{field}»");
            if !out.contains(&name) {
                out.push(name);
            }
        }
        FilterNode::Group { items, .. } | FilterNode::Fixed(items) => {
            items.iter().for_each(|i| fields_of_filter(i, out));
        }
    }
}

fn take_settings_of_own_query(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
) -> Result<(), QueryError> {
    let list = form.form.attribute(&l.attr);
    let changes = OwnQueryChanges {
        settings: ask.settings_filter.as_ref(),
        fixed: ask.fixed_filter.as_ref(),
        params: ask.fixed_data_params.as_ref(),
        user: (ask.has_user_settings || ask.empty_user_settings).then_some(&ask.user_settings[..]),
        unread: &ask.unread_settings,
    };
    if let Some(why) = not_read_of_own_query(cfg, ex, l, list.as_ref(), &changes) {
        l.refuse_rows(why);
        return Ok(());
    }
    if let (Some(fixed), Some(list)) = (&ask.fixed_data_params, &list) {
        patch_list_data_params_slot(ex, list, super::dlist::DataParamSlot::Fixed, fixed)
            .inspect_err(|_| l.refuse_rows(NOT_APPLIED))?;
        refuse_rows_by_value_list(cfg, ex, l, list, fixed);
    }
    Ok(())
}

fn own_user_settings(
    cfg: &Configuration,
    l: &ListRef,
    parts: &[UserPart],
) -> Result<(), QueryError> {
    let attr = super::descr::form_xml_text(cfg, l.form)
        .map(|text| super::dlist::list_attr(&text, &l.attr))
        .unwrap_or_default();
    let t = (attr.main_table.as_deref())
        .map(|main| super::dlist::main_table(cfg, main))
        .transpose()?;
    let fields = t.as_ref().map_or(&[][..], |t| t.order_fields);
    let (order, rest) = split_user_order(parts);
    default_user_settings(&rest, fields, l.appearance.len())?;
    let of_form: Vec<(&str, &str)> = (attr.order_items.iter().enumerate())
        .filter(|(k, _)| !attr.order_unused.contains(k))
        .map(|(_, (_, field, dir))| (field.as_str(), dir.as_str()))
        .collect();
    let same = if of_form.is_empty() {
        is_default_order(&order, fields)
    } else {
        order.is_empty() || (order.iter().map(|(f, d)| (f.as_str(), d.as_str()))).eq(of_form)
    };
    if !same {
        return Err(unobserved(NOT_APPLIED));
    }
    Ok(())
}

pub(crate) fn changed_settings(
    cfg: &Configuration,
    ex: &mut Execution,
    l: &ListRef,
    list: &Value,
    value: roxmltree::Node,
) -> Result<(), QueryError> {
    let element = value
        .descendants()
        .find(|n| n.tag_name().name() == "DynamicList")
        .unwrap_or(value);
    let given = |tag: &str| element.descendants().any(|n| n.tag_name().name() == tag);
    let of_user = given("userSettings")
        || !["fixedSettings", "emptyFixedSettings", "settings"]
            .into_iter()
            .any(given);
    let parts = read_user_settings(value);
    let main = if l.manual.is_some() {
        super::descr::form_xml_text(cfg, l.form)
            .and_then(|text| super::dlist::list_attr(&text, &l.attr).main_table)
    } else {
        Some(l.main.clone())
    };
    let t = (main.as_deref().filter(|_| of_user))
        .map(|main| super::dlist::main_table(cfg, main))
        .transpose()?;
    let unread = unread_settings(element);
    if l.manual.is_some() {
        let (settings, fixed) = (read_settings_filter(element), read_fixed_filter(element));
        let (params, ..) = read_composer_data_params(element);
        let changes = OwnQueryChanges {
            settings: settings.as_ref(),
            fixed: fixed.as_ref(),
            params: params.as_ref(),
            user: (given("userSettings") || given("emptyUserSettings")).then_some(&parts[..]),
            unread: &unread,
        };
        if let Some(why) = not_read_of_own_query(cfg, ex, l, Some(list), &changes) {
            l.refuse_rows(why.as_str());
            return Err(unobserved(why));
        }
    } else {
        if !unread.is_empty() {
            eprintln!(
                "yellowcode: the settings of the list {} a call gives are not read: {}",
                l.attr,
                unread.join(", ")
            );
        }
        l.with_settings_filter(read_settings_filter(element).as_ref(), || match &t {
            Some(t) => {
                let xml = user_settings_text(value);
                apply_user_settings(l, t, &parts, xml.as_deref(), l.appearance.len())
            }
            None => Ok(()),
        })?;
    }
    if let (Some(fixed), ..) = read_composer_data_params(element) {
        patch_list_data_params_slot(ex, list, super::dlist::DataParamSlot::Fixed, &fixed)?;
        if l.manual.is_some() {
            refuse_rows_by_value_list(cfg, ex, l, list, &fixed);
        }
    }
    if let Some(fixed) = read_fixed_filter(element).filter(|_| l.manual.is_none()) {
        let mut now = l.user_filter.borrow_mut();
        now.retain(|n| !matches!(n, FilterNode::Fixed(_)));
        if !fixed.is_empty() {
            now.push(FilterNode::Fixed(fixed));
        }
    }
    Ok(())
}

struct IdAlloc {
    known: Vec<(String, String, u32)>,
    next: u32,
}

impl IdAlloc {
    fn new(used: &[ListField]) -> Self {
        let mut max_id = 0u32;
        let mut known = Vec::with_capacity(used.len() + 8);
        for f in used {
            max_id = max_id.max(f.id);
            let en = f.en.map(bsl_prim::fold_name).unwrap_or_default();
            let ru = bsl_prim::fold_name(&f.ru);
            known.push((en, ru, f.id));
        }
        Self {
            known,
            next: max_id + 1,
        }
    }

    fn get_or_alloc(&mut self, en: &str, ru: &str) -> u32 {
        let en_f = bsl_prim::fold_name(en);
        let ru_f = bsl_prim::fold_name(ru);
        for (ke, kr, id) in &self.known {
            if (!en_f.is_empty() && (*ke == en_f || *kr == en_f))
                || (!ru_f.is_empty() && (*ke == ru_f || *kr == ru_f))
            {
                return *id;
            }
        }
        let id = self.next;
        self.next += 1;
        self.known.push((en_f, ru_f, id));
        id
    }
}

#[derive(Debug, Clone)]
struct GroupFieldMeta {
    col: String,
    name0: String,
    name1: String,
    field: RowField,
    single_ref: Option<(String, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GroupKeyVal {
    Null,
    Undefined,
    Bool(bool),
    Num(CanonicalNum),
    Date(i64),
    Str(String),
    Type(String),
    Ref(String, String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CanonicalNum {
    neg: bool,
    int_digits: String,
    frac_digits: String,
}

impl CanonicalNum {
    fn parse(raw: &str) -> Self {
        let s = raw.trim();
        let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        let (i, f) = rest.split_once('.').unwrap_or((rest, ""));
        let int_digits = i.trim_start_matches('0').to_string();
        let frac_digits = f.trim_end_matches('0').to_string();
        let is_zero = int_digits.is_empty() && frac_digits.is_empty();
        Self {
            neg: neg && !is_zero,
            int_digits,
            frac_digits,
        }
    }
}

impl Ord for CanonicalNum {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self.neg, other.neg) {
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        let mag = self
            .int_digits
            .len()
            .cmp(&other.int_digits.len())
            .then_with(|| self.int_digits.cmp(&other.int_digits))
            .then_with(|| self.frac_digits.cmp(&other.frac_digits));
        if self.neg { mag.reverse() } else { mag }
    }
}

impl PartialOrd for CanonicalNum {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum GroupSortKey {
    Null,
    Undefined,
    Bool(bool),
    Num(CanonicalNum),
    Date(i64),
    Str(String),
    Type(String),
    Ref(bool, String, String),
}

#[derive(Debug, Clone)]
struct GroupEntry {
    key: GroupKeyVal,
    sort: GroupSortKey,
    val: Value,
    xml_ty: Option<String>,
    xml_text: String,
    ref_entry: Option<(String, String, String)>,
}

fn format_bsl_date_xml(d: BslDate) -> String {
    if d.ticks() == 0 {
        return "0001-01-01T00:00:00".to_string();
    }
    let p = d.parts();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        p.year, p.month, p.day, p.hour, p.minute, p.second
    )
}

fn parse_iso_date_ticks(raw: &str) -> Option<i64> {
    let (d, tm) = raw.trim().split_once('T')?;
    let mut dp = d.split('-').map(|x| x.parse::<u32>().ok());
    let mut tp = tm.split(':').map(|x| x.parse::<u32>().ok());
    let y = dp.next()??;
    let m = dp.next()??;
    let day = dp.next()??;
    let h = tp.next()??;
    let min = tp.next()??;
    let sec = tp.next()??;
    if y == 1 && m == 1 && day == 1 && h == 0 && min == 0 && sec == 0 {
        return Some(0);
    }
    BslDate::from_parts(y, m, day, h, min, sec).map(|dt| dt.ticks())
}

fn resolve_group_field(
    ex: &mut Execution,
    cfg: &Configuration,
    t: &MainTable,
    s: &mut Shape,
    group: &str,
) -> Result<GroupFieldMeta, QueryError> {
    if super::closed_columns::closes(ex, t, group)? {
        return Err(super::dlist::closed_setting("группировки", group));
    }
    let folded = bsl_prim::fold_name(group);
    let found = s
        .fields
        .iter()
        .find(|f| {
            !f.service
                && (f
                    .column
                    .as_deref()
                    .is_some_and(|c| bsl_prim::fold_name(c) == folded)
                    || bsl_prim::fold_name(&f.ru) == folded
                    || bsl_prim::fold_name(&f.en) == folded)
        })
        .cloned();
    let gf = match found {
        Some(f) => f,
        None => {
            let col_info = t
                .fields
                .iter()
                .find(|f| {
                    bsl_prim::fold_name(&f.ru) == folded
                        || f.en.is_some_and(|e| bsl_prim::fold_name(e) == folded)
                })
                .map(|f| (f.en, f.ru.clone()));
            let (en_opt, ru) = col_info
                .or_else(|| {
                    t.standard
                        .iter()
                        .find(|(en, ru)| {
                            bsl_prim::fold_name(en) == folded || bsl_prim::fold_name(ru) == folded
                        })
                        .map(|(en, ru)| (Some(*en), (*ru).to_string()))
                })
                .ok_or_else(|| {
                    unobserved(format!(
                        "a dynamic list grouped by unknown field {group} of {}",
                        t.object.name
                    ))
                })?;
            if !s
                .select
                .iter()
                .any(|(_, a)| bsl_prim::fold_name(a) == bsl_prim::fold_name(&ru))
            {
                s.select.push((format!("Т.{ru}"), ru.clone()));
            }
            let lf = ListField {
                id: 0,
                en: en_opt,
                ru: ru.clone(),
                always: false,
            };
            if let Some(en) = en_opt {
                match en {
                    "Date" | "Period" => RowField {
                        id: 0,
                        en: en.to_string(),
                        ru: ru.clone(),
                        pattern: simple(CODE_DATE),
                        service: false,
                        column: Some(ru),
                        cell: Cell::Date,
                    },
                    "Number" | "Code" | "Description" => RowField {
                        id: 0,
                        en: en.to_string(),
                        ru: ru.clone(),
                        pattern: string_pattern(0),
                        service: false,
                        column: Some(ru),
                        cell: Cell::Str,
                    },
                    "Posted" | "DeletionMark" | "IsFolder" | "Active" | "Predefined" => RowField {
                        id: 0,
                        en: en.to_string(),
                        ru: ru.clone(),
                        pattern: simple(CODE_BOOL),
                        service: false,
                        column: Some(ru),
                        cell: Cell::Bool,
                    },
                    _ => own_field(cfg, t, &lf)?,
                }
            } else {
                own_field(cfg, t, &lf)?
            }
        }
    };
    let col = gf.column.clone().unwrap_or_else(|| gf.ru.clone());
    let single_ref = match &gf.cell {
        Cell::Ref { clsid } => {
            let is_enum = cfg
                .objects
                .iter()
                .any(|o| o.kind == MdKind::Enum && generated(o, "Ref").as_deref() == Some(clsid));
            Some((clsid.clone(), is_enum))
        }
        _ => None,
    };
    let name0 = gf.en.clone();
    let name1 = gf.ru.clone();
    Ok(GroupFieldMeta {
        col,
        name0,
        name1,
        field: gf,
        single_ref,
    })
}

fn make_group_entry(
    ex: &mut Execution,
    cfg: &Configuration,
    meta: &GroupFieldMeta,
    v: &Value,
) -> Result<GroupEntry, QueryError> {
    match v {
        Value::Null => Ok(GroupEntry {
            key: GroupKeyVal::Null,
            sort: GroupSortKey::Null,
            val: Value::Null,
            xml_ty: Some("v8:Null".to_string()),
            xml_text: String::new(),
            ref_entry: None,
        }),
        Value::Undefined => Ok(GroupEntry {
            key: GroupKeyVal::Undefined,
            sort: GroupSortKey::Undefined,
            val: Value::Undefined,
            xml_ty: None,
            xml_text: String::new(),
            ref_entry: None,
        }),
        Value::Bool(b) => Ok(GroupEntry {
            key: GroupKeyVal::Bool(*b),
            sort: GroupSortKey::Bool(*b),
            val: Value::Bool(*b),
            xml_ty: Some("xs:boolean".to_string()),
            xml_text: if *b { "true" } else { "false" }.to_string(),
            ref_entry: None,
        }),
        Value::Number(n) => {
            let text = n.to_string();
            let canon = CanonicalNum::parse(&text);
            Ok(GroupEntry {
                key: GroupKeyVal::Num(canon.clone()),
                sort: GroupSortKey::Num(canon),
                val: v.clone(),
                xml_ty: Some("xs:decimal".to_string()),
                xml_text: text,
                ref_entry: None,
            })
        }
        Value::Date(d) => Ok(GroupEntry {
            key: GroupKeyVal::Date(d.ticks()),
            sort: GroupSortKey::Date(d.ticks()),
            val: Value::Date(*d),
            xml_ty: Some("xs:dateTime".to_string()),
            xml_text: format_bsl_date_xml(*d),
            ref_entry: None,
        }),
        Value::String(st) => {
            let raw = st.to_string_lossy();
            let folded = bsl_prim::fold_name(&raw);
            let sort_str = folded.replace('ё', "е");
            Ok(GroupEntry {
                key: GroupKeyVal::Str(folded),
                sort: GroupSortKey::Str(sort_str),
                val: v.clone(),
                xml_ty: Some("xs:string".to_string()),
                xml_text: raw,
                ref_entry: None,
            })
        }
        Value::Type(_) => {
            let tx = xml_text(ex, v)?;
            Ok(GroupEntry {
                key: GroupKeyVal::Type(tx.clone()),
                sort: GroupSortKey::Type(tx.clone()),
                val: v.clone(),
                xml_ty: Some("v8:Type".to_string()),
                xml_text: tx,
                ref_entry: None,
            })
        }
        _ => {
            let (clsid, is_enum) = match &meta.single_ref {
                Some((c, e)) => (c.clone(), *e),
                None => match &meta.field.cell {
                    Cell::AnyRef { clsids } | Cell::Composite { clsids } => {
                        let c = value_clsid(ex, cfg, clsids, v)?;
                        let is_enum = cfg.objects.iter().any(|o| {
                            o.kind == MdKind::Enum && generated(o, "Ref").as_deref() == Some(&c)
                        });
                        (c, is_enum)
                    }
                    other => {
                        return Err(unobserved(format!(
                            "grouping by column {} of cell kind {other:?}",
                            meta.col
                        )));
                    }
                },
            };
            let vty = format!("cfg:{}", ref_type_name(cfg, &clsid)?);
            if is_enum {
                let empty = ex
                    .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
                    .map(|b| matches!(b, Value::Bool(false)))
                    .unwrap_or(true);
                let name = if empty {
                    String::new()
                } else {
                    xml_text(ex, v)?
                };
                let pr = if empty {
                    String::new()
                } else {
                    super::query::row_presentation(ex, v)?
                };
                Ok(GroupEntry {
                    key: GroupKeyVal::Ref(vty.to_lowercase(), name.to_lowercase()),
                    sort: GroupSortKey::Ref(
                        !empty,
                        bsl_prim::fold_name(&pr).replace('ё', "е"),
                        name.clone(),
                    ),
                    val: v.clone(),
                    xml_ty: Some(vty),
                    xml_text: name,
                    ref_entry: None,
                })
            } else {
                let id = group_id(ex, cfg, &clsid, v)?;
                let is_non_empty = id != EMPTY_UUID;
                let pr = if is_non_empty {
                    super::query::row_presentation(ex, v)?
                } else {
                    String::new()
                };
                Ok(GroupEntry {
                    key: GroupKeyVal::Ref(vty.to_lowercase(), id.to_lowercase()),
                    sort: GroupSortKey::Ref(
                        is_non_empty,
                        bsl_prim::fold_name(&pr).replace('ё', "е"),
                        id.clone(),
                    ),
                    val: v.clone(),
                    xml_ty: Some(vty),
                    xml_text: id.clone(),
                    ref_entry: is_non_empty.then_some((clsid, id, pr)),
                })
            }
        }
    }
}

fn extract_groups(
    ex: &mut Execution,
    cfg: &Configuration,
    meta: &GroupFieldMeta,
    all: &[Row],
    desc: bool,
) -> Result<(Vec<GroupEntry>, Vec<usize>), QueryError> {
    let mut groups: Vec<GroupEntry> = Vec::new();
    let mut raw_idx: Vec<usize> = Vec::with_capacity(all.len());
    for r in all {
        let v = col(&r.cells, &meta.col)
            .cloned()
            .unwrap_or(Value::Undefined);
        let entry = make_group_entry(ex, cfg, meta, &v)?;
        let pos = match groups.iter().position(|g| g.key == entry.key) {
            Some(p) => p,
            None => {
                groups.push(entry);
                groups.len() - 1
            }
        };
        raw_idx.push(pos);
    }
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|&a, &b| groups[a].sort.cmp(&groups[b].sort));
    if desc {
        order.reverse();
    }
    let mut remap = vec![0usize; groups.len()];
    let mut sorted = Vec::with_capacity(groups.len());
    for (new_pos, &old_pos) in order.iter().enumerate() {
        remap[old_pos] = new_pos;
        sorted.push(groups[old_pos].clone());
    }
    let row_group_idx: Vec<usize> = raw_idx.into_iter().map(|old| remap[old]).collect();
    Ok((sorted, row_group_idx))
}

fn match_group_xml(g: &GroupRowXml, meta: &GroupFieldMeta, groups: &[GroupEntry]) -> Option<usize> {
    if g.parent.is_some() {
        return None;
    }
    let gf = bsl_prim::fold_name(&g.name);
    if gf != bsl_prim::fold_name(&meta.name0)
        && gf != bsl_prim::fold_name(&meta.name1)
        && gf != bsl_prim::fold_name(&meta.col)
    {
        return None;
    }
    let wanted = match g.ty.as_deref() {
        None => GroupKeyVal::Undefined,
        Some("v8:Null") => GroupKeyVal::Null,
        Some("xs:boolean") => GroupKeyVal::Bool(g.value == "true"),
        Some("xs:decimal") => GroupKeyVal::Num(CanonicalNum::parse(&g.value)),
        Some("xs:dateTime") => GroupKeyVal::Date(parse_iso_date_ticks(&g.value)?),
        Some("xs:string") => GroupKeyVal::Str(bsl_prim::fold_name(&g.value)),
        Some("v8:Type") => GroupKeyVal::Type(g.value.clone()),
        Some(ty) => GroupKeyVal::Ref(ty.to_lowercase(), g.value.to_lowercase()),
    };
    groups.iter().position(|e| e.key == wanted)
}

fn group_desc(cfg: &Configuration, l: &ListRef, group: &str, name0: &str, name1: &str) -> bool {
    let matches_field = |f: &str| {
        let ff = bsl_prim::fold_name(f);
        ff == bsl_prim::fold_name(group)
            || ff == bsl_prim::fold_name(name0)
            || ff == bsl_prim::fold_name(name1)
    };
    let user = l.user_order.borrow();
    if !user.is_empty() {
        return user
            .iter()
            .find(|(f, _)| matches_field(f))
            .is_some_and(|(_, desc)| *desc);
    }
    drop(user);
    if let Some(form_text) = super::descr::form_xml_text(cfg, l.form) {
        let attr = super::dlist::list_attr(&form_text, &l.attr);
        return attr
            .order_items
            .iter()
            .find(|(ty, f, _)| ty == "OrderItemField" && matches_field(f))
            .is_some_and(|(_, _, dir)| dir == "Desc");
    }
    false
}

fn build_group_fields(
    meta: &GroupFieldMeta,
    id_alloc: &mut IdAlloc,
    picture: bool,
) -> Result<Vec<RowField>, QueryError> {
    let rg_id = id_alloc.get_or_alloc("RowGroup", "ГруппировкаСтроки");
    let prg_id = id_alloc.get_or_alloc("ParentRowGrouping", "РодительскаяГруппировкаСтроки");
    let gf_id = if meta.field.id != 0 {
        meta.field.id
    } else {
        id_alloc.get_or_alloc(&meta.field.en, &meta.field.ru)
    };
    let mut fields = vec![
        RowField {
            id: rg_id,
            en: "RowGroup".into(),
            ru: "ГруппировкаСтроки".into(),
            pattern: ref_pattern(CLSID_ROW_GROUP)?,
            service: false,
            column: None,
            cell: Cell::Str,
        },
        RowField {
            id: prg_id,
            en: "ParentRowGrouping".into(),
            ru: "РодительскаяГруппировкаСтроки".into(),
            pattern: Vec::new(),
            service: false,
            column: None,
            cell: Cell::Str,
        },
        RowField {
            id: gf_id,
            en: meta.field.en.clone(),
            ru: meta.field.ru.clone(),
            pattern: meta.field.pattern.clone(),
            service: false,
            column: Some(meta.col.clone()),
            cell: meta.field.cell.clone(),
        },
    ];
    if picture {
        let pic_id = id_alloc.get_or_alloc("StandardRowPicture", "СтандартнаяКартинкаСтроки");
        fields.push(RowField {
            id: pic_id,
            en: "StandardRowPicture".into(),
            ru: "СтандартнаяКартинкаСтроки".into(),
            pattern: simple(CODE_NUM),
            service: true,
            column: None,
            cell: Cell::Picture,
        });
    }
    Ok(fields)
}

fn group_rows_data_any(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    meta: &GroupFieldMeta,
    groups: &[&GroupEntry],
    picture: Option<i128>,
) -> Result<String, QueryError> {
    let mut rows_list = vec![
        RowNode::Node(int(1)),
        RowNode::Node(int(groups.len() as i128)),
    ];
    let key_guid = guid(CLSID_GROUP_KEY)?;
    let undef = || BinNode::List(vec![int(CODE_UNDEF)]);
    for g in groups {
        let val_node = plain_cell(ex, cfg, s, &meta.field.cell, &g.val)?;
        let mut cells = vec![
            RowNode::List(vec![
                RowNode::Node(int(1)),
                RowNode::Node(key_guid.clone()),
                RowNode::List(vec![
                    RowNode::Node(int(0)),
                    plain_cell(ex, cfg, s, &meta.field.cell, &g.val)?,
                    RowNode::Node(text(&meta.name0)),
                    RowNode::Node(text(&meta.name1)),
                    RowNode::Node(undef()),
                    RowNode::Node(int(0)),
                ]),
            ]),
            RowNode::Node(BinNode::List(vec![int(0), undef()])),
            RowNode::List(vec![RowNode::Node(int(0)), val_node]),
        ];
        if let Some(n) = picture {
            cells.push(RowNode::Node(BinNode::List(vec![
                int(0),
                BinNode::List(vec![int(CODE_NUM), int(n)]),
            ])));
        }
        rows_list.push(RowNode::List(cells));
    }
    Ok(base64_lines(&encode_rows(&RowNode::List(rows_list))?))
}

fn group_value_xml_content(g: &GroupEntry, meta: &GroupFieldMeta) -> String {
    let mut gp = String::new();
    match &g.xml_ty {
        None => gp.push_str("<dl:GroupValue xsi:nil=\"true\"/>"),
        Some(ty) if g.xml_text.is_empty() => {
            gp.push_str("<dl:GroupValue xsi:type=\"");
            escape(ty, &mut gp);
            gp.push_str("\"/>");
        }
        Some(ty) => {
            gp.push_str("<dl:GroupValue xsi:type=\"");
            escape(ty, &mut gp);
            gp.push_str("\">");
            escape(&g.xml_text, &mut gp);
            gp.push_str("</dl:GroupValue>");
        }
    }
    gp.push_str("<dl:GroupName>");
    escape(&meta.name0, &mut gp);
    gp.push_str("</dl:GroupName>");
    if meta.name1 != meta.name0 {
        gp.push_str("<dl:GroupName>");
        escape(&meta.name1, &mut gp);
        gp.push_str("</dl:GroupName>");
    }
    gp.push_str("<dl:Parent xsi:nil=\"true\"/>");
    gp
}

fn collect_group_refs(groups: &[&GroupEntry], items: &mut Vec<(String, Vec<(String, String)>)>) {
    for g in groups {
        let Some((clsid, id, pr)) = &g.ref_entry else {
            continue;
        };
        match items.iter_mut().find(|(k, _)| k == clsid) {
            Some((_, list)) => list.push((id.clone(), pr.clone())),
            None => items.push((clsid.clone(), vec![(id.clone(), pr.clone())])),
        }
    }
}

fn pattern_has_string(pattern: &[BinNode]) -> bool {
    pattern.iter().any(|n| {
        matches!(
            n,
            BinNode::List(items)
                if matches!(
                    items.first(),
                    Some(BinNode::Atom(a))
                        if matches!(a.value(), brace::binary::AtomValue::Int(v) if *v == CODE_STR)
                )
        )
    })
}

fn group_normalize_keys(s: &Shape, meta: &GroupFieldMeta) -> bool {
    s.normalize_keys
        || matches!(meta.field.cell, Cell::Str)
        || pattern_has_string(&meta.field.pattern)
}

fn prepare_leaf_shape(s: &mut Shape, meta: &GroupFieldMeta, id_alloc: &mut IdAlloc) {
    if !s
        .fields
        .iter()
        .any(|f| matches!(f.cell, Cell::GroupKey { .. }))
    {
        let at = s
            .fields
            .iter()
            .position(|f| !f.service && f.en == f.ru)
            .unwrap_or(s.fields.len());
        s.fields.insert(
            at,
            RowField {
                id: 0,
                en: "ParentRowGrouping".into(),
                ru: "РодительскаяГруппировкаСтроки".into(),
                pattern: Vec::new(),
                service: false,
                column: None,
                cell: Cell::GroupKey {
                    group: meta.col.clone(),
                    name0: meta.name0.clone(),
                    name1: meta.name1.clone(),
                    cell: Box::new(meta.field.cell.clone()),
                },
            },
        );
    }
    if !s.part_attrs.iter().any(|(k, _)| *k == "parent") {
        let key = s
            .part_attrs
            .iter()
            .position(|(k, _)| *k == "key")
            .map_or(0, |i| i + 1);
        s.part_attrs
            .insert(key, ("parent", "ParentRowGrouping".to_string()));
    }
    for f in &mut s.fields {
        f.id = id_alloc.get_or_alloc(&f.en, &f.ru);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GroupedKey {
    Group(usize),
    Row(usize, usize, String, String),
}

struct SlicedLevel {
    fwd: Vec<usize>,
    fwd_fif: bool,
    fwd_lil: bool,
    bwd: Vec<usize>,
    bwd_asked: bool,
    bwd_fif: bool,
    bwd_lil: bool,
}

fn slice_level(
    len: usize,
    pos: Option<usize>,
    dir_back: bool,
    incl: bool,
    bwd: bool,
    limit: usize,
    raw_page: usize,
) -> SlicedLevel {
    let fwd: Vec<usize> = match (pos, dir_back) {
        (Some(at), false) => {
            let start = if incl { at } else { at.saturating_add(1) };
            (start.min(len)..len).take(limit).collect()
        }
        (Some(at), true) => {
            let end = if incl { at.saturating_add(1) } else { at }.min(len);
            let start = end.saturating_sub(limit);
            (start..end).rev().collect()
        }
        (None, false) => (0..len).take(limit).collect(),
        (None, true) => {
            let start = len.saturating_sub(limit);
            (start..len).rev().collect()
        }
    };
    let (mut fwd_fif, mut fwd_lil) = if !dir_back {
        (pos.is_none(), fwd.len() < raw_page)
    } else {
        (fwd.len() < raw_page, pos.is_none())
    };
    let bwd_asked = bwd && pos.is_some();
    let (bwd_rows, bwd_fif, bwd_lil) = if let Some(at) = pos.filter(|_| bwd) {
        let d_bwd = !dir_back;
        let rows: Vec<usize> = if !d_bwd {
            let start = at.saturating_add(1).min(len);
            (start..len).take(limit).collect()
        } else {
            let end = at.min(len);
            let start = end.saturating_sub(limit);
            (start..end).rev().collect()
        };
        let (bf, bl) = if !d_bwd {
            (false, rows.len() < raw_page)
        } else {
            (rows.len() < raw_page, false)
        };
        if rows.is_empty() && incl {
            if !dir_back {
                fwd_fif = true;
            } else {
                fwd_lil = true;
            }
        }
        (rows, bf, bl)
    } else {
        (Vec::new(), false, false)
    };
    SlicedLevel {
        fwd,
        fwd_fif,
        fwd_lil,
        bwd: bwd_rows,
        bwd_asked,
        bwd_fif,
        bwd_lil,
    }
}

fn open_grouped_response(out: &mut String, s: &Shape, level: &str, dir_forward: bool) {
    let mut a: Vec<(&str, &str)> = vec![
        ("xmlns", "http://v8.1c.ru/8.2/mngsrv/ws"),
        (
            "xmlns:cfg",
            "http://v8.1c.ru/8.1/data/enterprise/current-config",
        ),
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core",
        ),
        (
            "xmlns:dcsset",
            "http://v8.1c.ru/8.1/data-composition-system/settings",
        ),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("xmlns:ent", "http://v8.1c.ru/8.1/data/enterprise"),
        ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
        ("xmlns:v8", "http://v8.1c.ru/8.1/data/core"),
        ("xmlns:xs", "http://www.w3.org/2001/XMLSchema"),
        ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
    ];
    let extra: Vec<(String, String)> = s
        .request_namespaces
        .iter()
        .filter(|(p, _)| {
            !a.iter()
                .any(|(n, _)| n.strip_prefix("xmlns:") == Some(p.as_str()))
        })
        .map(|(p, u)| (format!("xmlns:{p}"), u.clone()))
        .collect();
    for (n, u) in &extra {
        a.push((n.as_str(), u.as_str()));
    }
    a.sort_by(|x, y| x.0.cmp(y.0));
    a.push(("level", level));
    if dir_forward {
        a.push(("notFound", "true"));
    }
    a.push(("usedGroupLevels", "1"));
    open(out, "response", &a, false);
}

fn dlist_group_rows(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
    group: &str,
) -> Result<String, QueryError> {
    if ask.group_parent_xml.is_some() && ask.level < 0 {
        return Err(unobserved("dlist of the rows of a group with level -1"));
    }
    let cfg: &Configuration = &app.model().config;
    let t = list_table(ex, cfg, l)?;
    if ask.settings_changed
        || ask.has_user_settings
        || ask.empty_user_settings
        || ask.fixed_filter.is_some()
        || ask.settings_filter.is_some()
    {
        apply_composer_changes(l, &t, ask)?;
    }
    let mut s = shape(
        cfg,
        &t,
        &l.used.borrow(),
        &l.hidden.borrow(),
        &l.chars,
        l.picture,
        &l.appearance,
        false,
    )?;
    if let Some(v) = form.form.attribute(&l.attr) {
        l.take_compared(ex, &v);
    }
    s.user_filter = l.user_filter.borrow().clone();
    s.compared = l.compared_text();
    apply_own_query_params_from_form(cfg, ex, l, form, Some(ask), &t, &mut s)?;
    with_user_order(ex, cfg, &t, l, &mut s)?;
    s.tables = ref_tables(app);
    if let Some(p) = &ask.period {
        s.period = period_bounds(ex, p)?;
    }
    s.request_namespaces = ask.namespaces.clone();
    let meta = resolve_group_field(ex, cfg, &t, &mut s, group)?;
    let all = read_all(ex, app, cfg, &s, &t, &l.open_filter)?;
    let desc = group_desc(cfg, l, group, &meta.name0, &meta.name1);
    let (groups, row_group_idx) = extract_groups(ex, cfg, &meta, &all, desc)?;

    let resolve_row = |ty: &str, key: &str| -> Option<GroupedKey> {
        if ty.ends_with(":DynamicalListGroupRow") || key.is_empty() {
            return None;
        }
        all.iter()
            .position(|r| r.key.as_deref() == Some(key))
            .map(|ri| GroupedKey::Row(ri, row_group_idx[ri], ty.to_string(), key.to_string()))
    };

    let has_checks = !ask.checks.is_empty()
        || ask.check_cp
        || !ask.check_on.is_empty()
        || !ask.group_on_xml.is_empty()
        || ask.group_c_xml.is_some()
        || ask.group_cp_xml.is_some()
        || ask.group_tp_xml.is_some()
        || ask.group_fv_xml.is_some()
        || ask.group_lv_xml.is_some()
        || !ask.group_sl_xml.is_empty()
        || ask.check_tp.is_some()
        || ask.check_fv.is_some()
        || ask.check_lv.is_some()
        || ask.compare_bookmarks;

    let mut cur: Option<GroupedKey> = None;
    let mut req_parent: Option<usize> = None;
    let mut ancestors: Vec<usize> = Vec::new();
    let mut opened_groups: Vec<usize> = Vec::new();
    let mut echo_sl: Vec<GroupedKey> = Vec::new();
    let mut echo_c: Option<GroupedKey> = None;
    let mut echo_cp: Option<usize> = None;
    let mut echo_tp: Option<usize> = None;
    let mut echo_fv: Option<GroupedKey> = None;
    let mut echo_lv: Option<GroupedKey> = None;

    let (dir_back, req_bwd, req_incl);
    if !has_checks {
        cur = ask
            .group_current_xml
            .as_ref()
            .or(ask.group_after_xml.as_ref())
            .and_then(|g| match_group_xml(g, &meta, &groups))
            .map(GroupedKey::Group)
            .or_else(|| {
                ask.current
                    .as_ref()
                    .and_then(|(ty, k)| resolve_row(ty, k))
                    .or_else(|| ask.after.as_deref().and_then(|k| resolve_row("", k)))
            });
        req_parent = ask
            .group_parent_xml
            .as_ref()
            .and_then(|g| match_group_xml(g, &meta, &groups));
        if req_parent.is_none()
            && let Some(GroupedKey::Row(_, gi, _, _)) = &cur
        {
            req_parent = Some(*gi);
        }
        let has_pos = cur.is_some();
        dir_back = !ask.forward;
        req_incl = has_pos && ask.include_current;
        req_bwd = has_pos && ask.backward;
    } else {
        let requested_c = ask.group_c_xml.is_some()
            || ask.check_c.is_some()
            || ask.group_current_xml.is_some()
            || ask.current.is_some();
        echo_c = ask
            .group_c_xml
            .as_ref()
            .or(ask.group_current_xml.as_ref())
            .and_then(|g| match_group_xml(g, &meta, &groups))
            .map(GroupedKey::Group)
            .or_else(|| {
                ask.check_c
                    .as_ref()
                    .or(ask.current.as_ref())
                    .and_then(|(ty, k)| resolve_row(ty, k))
            });
        echo_cp = ask
            .group_cp_xml
            .as_ref()
            .or(ask.group_parent_xml.as_ref())
            .and_then(|g| match_group_xml(g, &meta, &groups));
        echo_tp = ask
            .group_tp_xml
            .as_ref()
            .and_then(|g| match_group_xml(g, &meta, &groups));
        echo_fv = ask
            .group_fv_xml
            .as_ref()
            .and_then(|g| match_group_xml(g, &meta, &groups))
            .map(GroupedKey::Group)
            .or_else(|| ask.check_fv.as_ref().and_then(|(ty, k)| resolve_row(ty, k)));
        echo_lv = ask
            .group_lv_xml
            .as_ref()
            .and_then(|g| match_group_xml(g, &meta, &groups))
            .map(GroupedKey::Group)
            .or_else(|| ask.check_lv.as_ref().and_then(|(ty, k)| resolve_row(ty, k)));

        let mut g_sl_iter = ask.group_sl_xml.iter();
        for (tag, ty, val) in &ask.checks {
            if tag != "checkSL" {
                continue;
            }
            if ty.ends_with(":DynamicalListGroupRow") {
                if let Some(g) = g_sl_iter.next()
                    && let Some(gi) = match_group_xml(g, &meta, &groups)
                {
                    let k = GroupedKey::Group(gi);
                    if !echo_sl.contains(&k) {
                        echo_sl.push(k);
                    }
                }
            } else if let Some(k) = resolve_row(ty, val)
                && !echo_sl.contains(&k)
            {
                echo_sl.push(k);
            }
        }
        if ask.compare_bookmarks {
            echo_sl.sort_by_key(|k| match k {
                GroupedKey::Group(gi) => (0u8, *gi, 0usize),
                GroupedKey::Row(ri, gi, _, _) => (1u8, *gi, *ri),
            });
        }

        if let Some(k) = &echo_c {
            cur = Some(k.clone());
        } else if let Some(gi) = echo_cp {
            req_parent = Some(gi);
        } else if let Some(k) = &echo_fv {
            cur = Some(k.clone());
        } else if let Some(k) = &echo_lv {
            cur = Some(k.clone());
        } else if let Some(k) = echo_sl.first() {
            cur = Some(k.clone());
        } else if let Some(gi) = echo_tp {
            req_parent = Some(gi);
        }

        if req_parent.is_none()
            && let Some(GroupedKey::Row(_, gi, _, _)) = &cur
        {
            req_parent = Some(*gi);
        }

        if cur.is_some() {
            dir_back = !ask.forward;
            req_bwd = true;
            req_incl = true;
        } else {
            req_bwd = false;
            req_incl = false;
            dir_back = if requested_c {
                !ask.autopos
            } else {
                !ask.forward
            };
        }

        if ask.auto_parent
            && let Some(gi) = req_parent
        {
            ancestors.push(gi);
        }
        for g in &ask.group_on_xml {
            if let Some(gi) = match_group_xml(g, &meta, &groups)
                && Some(gi) != req_parent
                && !opened_groups.contains(&gi)
            {
                opened_groups.push(gi);
            }
        }
    }

    let limit = portion_limit(ask.page);
    let rows_of_group = |gi: usize| -> Vec<&Row> {
        all.iter()
            .enumerate()
            .filter(|(ri, _)| row_group_idx[*ri] == gi)
            .map(|(_, r)| r)
            .collect()
    };

    let mut main_group_slice: Option<SlicedLevel> = None;
    let mut main_leaf_rows: Vec<&Row> = Vec::new();
    let mut main_leaf_slice: Option<SlicedLevel> = None;
    if let Some(gi) = req_parent {
        main_leaf_rows = rows_of_group(gi);
        let pos = match &cur {
            Some(GroupedKey::Row(ri, rgi, _, _)) if *rgi == gi => {
                let target_ptr = &all[*ri] as *const Row;
                main_leaf_rows
                    .iter()
                    .position(|r| std::ptr::eq(*r, target_ptr))
            }
            _ => None,
        };
        main_leaf_slice = Some(slice_level(
            main_leaf_rows.len(),
            pos,
            dir_back,
            req_incl,
            req_bwd,
            limit,
            ask.page,
        ));
    } else {
        let pos = match &cur {
            Some(GroupedKey::Group(gi)) => Some(*gi),
            _ => None,
        };
        main_group_slice = Some(slice_level(
            groups.len(),
            pos,
            dir_back,
            req_incl,
            req_bwd,
            limit,
            ask.page,
        ));
    }

    let ancestor_slices: Vec<(usize, SlicedLevel)> = ancestors
        .iter()
        .map(|&gi| {
            (
                gi,
                slice_level(groups.len(), Some(gi), false, true, false, limit, ask.page),
            )
        })
        .collect();

    let opened_data: Vec<(usize, Vec<&Row>, SlicedLevel)> = opened_groups
        .iter()
        .map(|&gi| {
            let rows = rows_of_group(gi);
            let sl = slice_level(rows.len(), None, false, false, false, limit, ask.page);
            (gi, rows, sl)
        })
        .collect();

    let mut id_alloc = IdAlloc::new(&l.used.borrow());
    let mut group_fields_opt: Option<Vec<RowField>> = None;
    let mut leaf_prepared = false;
    if req_parent.is_some() {
        prepare_leaf_shape(&mut s, &meta, &mut id_alloc);
        leaf_prepared = true;
        if !ancestor_slices.is_empty() {
            group_fields_opt = Some(build_group_fields(&meta, &mut id_alloc, l.picture)?);
        }
    } else {
        group_fields_opt = Some(build_group_fields(&meta, &mut id_alloc, l.picture)?);
        if !opened_data.is_empty() {
            prepare_leaf_shape(&mut s, &meta, &mut id_alloc);
            leaf_prepared = true;
        }
    }

    let has_main_group_rows = main_group_slice
        .as_ref()
        .is_some_and(|sl| !sl.fwd.is_empty() || !sl.bwd.is_empty());
    let has_anc_group_rows = ancestor_slices.iter().any(|(_, sl)| !sl.fwd.is_empty());
    let mut all_leaf_rows_in_order: Vec<&Row> = Vec::new();
    if let Some(sl) = &main_leaf_slice {
        all_leaf_rows_in_order.extend(sl.fwd.iter().map(|&i| main_leaf_rows[i]));
        all_leaf_rows_in_order.extend(sl.bwd.iter().map(|&i| main_leaf_rows[i]));
    }
    for (_, rows, sl) in &opened_data {
        all_leaf_rows_in_order.extend(sl.fwd.iter().map(|&i| rows[i]));
    }

    let mut picmnf_parts: Vec<String> = Vec::new();
    let mut group_pic_idx: Option<i128> = None;
    let mut cat_pictures: Vec<PictureKind> = Vec::new();
    let strip_picmnf = |xml: &str| -> String {
        xml.trim_start_matches("<picmnf>")
            .trim_end_matches("</picmnf>")
            .to_string()
    };

    if l.picture {
        let mut reg_group_pic = |picmnf_parts: &mut Vec<String>| -> i128 {
            if let Some(idx) = group_pic_idx {
                return idx;
            }
            let idx = picmnf_parts.len() as i128;
            picmnf_parts.push(strip_picmnf(pictures_grouped()));
            group_pic_idx = Some(idx);
            idx
        };
        let is_doc = s.key_column.is_some()
            && (s.source.starts_with("Документ.") || s.source.starts_with("ЖурналДокументов."));
        let reg_leaf_pics = |s: &Shape,
                             ex: &mut Execution,
                             picmnf_parts: &mut Vec<String>,
                             cat_pictures: &mut Vec<PictureKind>|
         -> Result<(), QueryError> {
            if all_leaf_rows_in_order.is_empty() {
                return Ok(());
            }
            if is_doc {
                let kinds = doc_pictures_of(ex, cfg, s, &all_leaf_rows_in_order)?;
                *s.doc_pictures.borrow_mut() = kinds.clone();
                for k in &kinds {
                    picmnf_parts.push(strip_picmnf(k.manifest()));
                }
            } else if s.catalog {
                let manifests: Vec<&str> = s
                    .pictures
                    .split("</manifest>")
                    .filter(|m| m.contains("<manifest>"))
                    .collect();
                for r in &all_leaf_rows_in_order {
                    let k = if s.hierarchical {
                        picture_kind(s, &r.cells)?
                    } else if col(&r.cells, &s.marked_col)
                        .is_some_and(|v| matches!(v, Value::Bool(true)))
                    {
                        PictureKind::MarkedItem
                    } else {
                        PictureKind::Item
                    };
                    if !cat_pictures.contains(&k) {
                        cat_pictures.push(k);
                        if s.hierarchical {
                            let m = match k {
                                PictureKind::Folder => manifests.first().copied(),
                                PictureKind::Item => manifests.get(1).copied(),
                                PictureKind::MarkedItem => picture_catalog_item_marked()
                                    .strip_suffix("</manifest></picmnf>"),
                                PictureKind::MarkedFolder => picture_catalog_folder_marked()
                                    .strip_suffix("</manifest></picmnf>"),
                                PictureKind::PredefinedItem => picture_catalog_item_predefined()
                                    .strip_suffix("</manifest></picmnf>"),
                            };
                            if let Some(m) = m {
                                picmnf_parts.push(format!(
                                    "{}</manifest>",
                                    m.trim_start_matches("<picmnf>")
                                ));
                            }
                        } else {
                            let m = match k {
                                PictureKind::MarkedItem => picture_catalog_item_marked(),
                                _ => pictures_catalog_items(),
                            };
                            picmnf_parts.push(strip_picmnf(m));
                        }
                    }
                }
            } else if s.info_subordinate {
                let mut info_pics = Vec::new();
                for r in &all_leaf_rows_in_order {
                    let inactive = matches!(col(&r.cells, &s.active_col), Some(Value::Bool(false)));
                    if !info_pics.contains(&inactive) {
                        info_pics.push(inactive);
                        picmnf_parts.push(strip_picmnf(if inactive {
                            picture_info_register_inactive()
                        } else {
                            pictures_info_register()
                        }));
                    }
                }
                *s.info_pictures.borrow_mut() = info_pics;
            } else if s.source.starts_with("РегистрНакопления.") {
                let mut accum_pics = Vec::new();
                for r in &all_leaf_rows_in_order {
                    if let Some(k) =
                        AccumPicture::of(&r.cells, s.accum_balance, &s.active_col, &s.expense_col)
                        && !accum_pics.contains(&k)
                    {
                        accum_pics.push(k);
                        picmnf_parts.push(strip_picmnf(k.manifest()));
                    }
                }
                *s.accum_pictures.borrow_mut() = accum_pics;
            } else if s.source.starts_with("РегистрБухгалтерии.") {
                let mut accnt_pics = Vec::new();
                for r in &all_leaf_rows_in_order {
                    let k =
                        AccntPicture::of_row(&r.cells, s.accnt_corr, &s.active_col, &s.expense_col);
                    if !accnt_pics.contains(&k) {
                        accnt_pics.push(k);
                        picmnf_parts.push(strip_picmnf(k.manifest()));
                    }
                }
                *s.accnt_pictures.borrow_mut() = accnt_pics;
            } else if s.source.starts_with("Задача.") {
                let mut task_pics = Vec::new();
                for r in &all_leaf_rows_in_order {
                    if let Some(k) = TaskPicture::of_row(&r.cells, &s.marked_col, &s.executed_col)
                        && !task_pics.contains(&k)
                    {
                        task_pics.push(k);
                        picmnf_parts.push(strip_picmnf(k.manifest()));
                    }
                }
                *s.task_pictures.borrow_mut() = task_pics;
            } else if s.source.starts_with("БизнесПроцесс.") {
                let mut process_pics = Vec::new();
                for r in &all_leaf_rows_in_order {
                    let k = ProcessPicture::of_row(&r.cells, &s.state_cols, &s.marked_col);
                    if !process_pics.contains(&k) {
                        process_pics.push(k);
                        picmnf_parts.push(strip_picmnf(k.manifest()));
                    }
                }
                *s.process_pictures.borrow_mut() = process_pics;
            } else {
                picmnf_parts.push(strip_picmnf(s.pictures));
            }
            Ok(())
        };

        if req_parent.is_some() {
            s.doc_picture_base = 0;
            reg_leaf_pics(&s, ex, &mut picmnf_parts, &mut cat_pictures)?;
            if has_anc_group_rows {
                reg_group_pic(&mut picmnf_parts);
            }
        } else {
            if has_main_group_rows {
                reg_group_pic(&mut picmnf_parts);
            }
            s.doc_picture_base = picmnf_parts.len() as i128;
            reg_leaf_pics(&s, ex, &mut picmnf_parts, &mut cat_pictures)?;
        }
    }

    if leaf_prepared && !s.appearance.is_empty() && !all_leaf_rows_in_order.is_empty() {
        let columns: Vec<&str> = s
            .fields
            .iter()
            .filter_map(|f| match &f.cell {
                Cell::Appearance { column } => Some(column.as_str()),
                _ => None,
            })
            .collect();
        let mut cas = Vec::new();
        for r in &all_leaf_rows_in_order {
            for c in &columns {
                let k = cell_appearance(ex, &s, &r.cells, c)?.unwrap_or(NO_APPEARANCE);
                if !cas.contains(&k) {
                    cas.push(k);
                }
            }
        }
        *s.cas.borrow_mut() = cas;
    }

    let response_level: i32 = if req_parent.is_some() { 0 } else { -1 };
    let level_str = if req_parent.is_some() { "0" } else { "-1" };
    let mut emitted_levels: Vec<i32> = Vec::new();
    let should_emit_descr = |lv: i32, dd: &[u8], emitted: &mut Vec<i32>, record: bool| -> bool {
        if emitted.contains(&lv) {
            return false;
        }
        if record {
            emitted.push(lv);
        }
        ask.need_descr
            || !ask.has_digest
            || ask.digest.as_deref() != Some(descr_digest(dd).as_str())
    };

    let mut out = String::from(super::xml::PROLOG);
    open_grouped_response(&mut out, &s, level_str, !dir_back);

    let mut shown_group_refs: Vec<&GroupEntry> = Vec::new();

    if let (Some(gi), Some(sl)) = (req_parent, &main_leaf_slice) {
        let leaf_dd = descr_data(&s);
        let emit_descr = should_emit_descr(response_level + 1, &leaf_dd, &mut emitted_levels, true);
        s.group_parent = Some(group_value_xml_content(&groups[gi], &meta));
        let fwd_rows: Vec<&Row> = sl.fwd.iter().map(|&i| main_leaf_rows[i]).collect();
        let mut fa: Vec<(&'static str, String)> = Vec::new();
        if sl.fwd_fif {
            fa.push(("fif", "true".to_string()));
        }
        if sl.fwd_lil {
            fa.push(("lil", "true".to_string()));
        }
        write_part(
            &mut out,
            ex,
            cfg,
            &s,
            &t,
            "forward",
            fa,
            emit_descr,
            &fwd_rows,
            None,
            &cat_pictures,
        )?;
    } else if let Some(sl) = &main_group_slice {
        let gfields = group_fields_opt.as_deref().unwrap_or(&[]);
        let dd = descr_data_of(gfields);
        let emit_descr = should_emit_descr(response_level + 1, &dd, &mut emitted_levels, true);
        let mut fa: Vec<(&str, &str)> = Vec::new();
        if sl.fwd_fif {
            fa.push(("fif", "true"));
        }
        if sl.fwd_lil {
            fa.push(("lil", "true"));
        }
        if emit_descr {
            fa.extend([("key", "RowGroup"), ("parent", "ParentRowGrouping")]);
            if l.picture {
                fa.push(("image", "StandardRowPicture"));
            }
        }
        open(&mut out, "forward", &fa, false);
        if emit_descr {
            leaf(&mut out, "dataName", &[], "DynamicListRow");
            leaf(&mut out, "dataDescrData", &[], &base64_lines(&dd));
            leaf(&mut out, "dataDescrDigest", &[], &descr_digest(&dd));
        }
        let shown: Vec<&GroupEntry> = sl.fwd.iter().map(|&i| &groups[i]).collect();
        if !shown.is_empty() {
            let data = group_rows_data_any(ex, cfg, &s, &meta, &shown, group_pic_idx)?;
            leaf(&mut out, "rowsData", &[], &data);
            shown_group_refs.extend(shown);
        }
        end(&mut out, "forward");
    }

    for (_, sl) in &ancestor_slices {
        let gfields = group_fields_opt.as_deref().unwrap_or(&[]);
        let dd = descr_data_of(gfields);
        let emit_descr = should_emit_descr(0, &dd, &mut emitted_levels, true);
        let mut fa: Vec<(&str, &str)> = Vec::new();
        if sl.fwd_fif {
            fa.push(("fif", "true"));
        }
        if sl.fwd_lil {
            fa.push(("lil", "true"));
        }
        if emit_descr {
            fa.extend([("key", "RowGroup"), ("parent", "ParentRowGrouping")]);
            if l.picture {
                fa.push(("image", "StandardRowPicture"));
            }
        }
        open(&mut out, "forward", &fa, false);
        if emit_descr {
            leaf(&mut out, "dataName", &[], "DynamicListRow");
            leaf(&mut out, "dataDescrData", &[], &base64_lines(&dd));
            leaf(&mut out, "dataDescrDigest", &[], &descr_digest(&dd));
        }
        let shown: Vec<&GroupEntry> = sl.fwd.iter().map(|&i| &groups[i]).collect();
        if !shown.is_empty() {
            let data = group_rows_data_any(ex, cfg, &s, &meta, &shown, group_pic_idx)?;
            leaf(&mut out, "rowsData", &[], &data);
            shown_group_refs.extend(shown);
        }
        end(&mut out, "forward");
    }

    if let (Some(gi), Some(sl)) = (req_parent, &main_leaf_slice) {
        s.group_parent = Some(group_value_xml_content(&groups[gi], &meta));
        if !sl.bwd_asked {
            open(
                &mut out,
                "backward",
                &[("intentionallyEmpty", "true")],
                false,
            );
            out.push_str("<rowsParent xsi:type=\"dl:DynamicalListGroupRow\">");
            out.push_str(&group_value_xml_content(&groups[gi], &meta));
            out.push_str("</rowsParent>");
            end(&mut out, "backward");
        } else {
            let bwd_rows: Vec<&Row> = sl.bwd.iter().map(|&i| main_leaf_rows[i]).collect();
            let mut ba: Vec<(&'static str, String)> = Vec::new();
            if sl.bwd_fif {
                ba.push(("fif", "true".to_string()));
            }
            if sl.bwd_lil {
                ba.push(("lil", "true".to_string()));
            }
            write_part(
                &mut out,
                ex,
                cfg,
                &s,
                &t,
                "backward",
                ba,
                false,
                &bwd_rows,
                None,
                &cat_pictures,
            )?;
        }
    } else if let Some(sl) = &main_group_slice {
        if !sl.bwd_asked {
            leaf(&mut out, "backward", &[("intentionallyEmpty", "true")], "");
        } else {
            let mut ba: Vec<(&str, &str)> = Vec::new();
            if sl.bwd_fif {
                ba.push(("fif", "true"));
            }
            if sl.bwd_lil {
                ba.push(("lil", "true"));
            }
            let shown: Vec<&GroupEntry> = sl.bwd.iter().map(|&i| &groups[i]).collect();
            if shown.is_empty() {
                leaf(&mut out, "backward", &ba, "");
            } else {
                open(&mut out, "backward", &ba, false);
                let data = group_rows_data_any(ex, cfg, &s, &meta, &shown, group_pic_idx)?;
                leaf(&mut out, "rowsData", &[], &data);
                end(&mut out, "backward");
                shown_group_refs.extend(shown);
            }
        }
    }

    if !opened_data.is_empty() {
        let leaf_dd = descr_data(&s);
        let emit_descr = should_emit_descr(1, &leaf_dd, &mut emitted_levels, false);
        open(&mut out, "opened", &[("level", "0")], false);
        for (gi, rows, sl) in &opened_data {
            s.group_parent = Some(group_value_xml_content(&groups[*gi], &meta));
            let part_rows: Vec<&Row> = sl.fwd.iter().map(|&i| rows[i]).collect();
            let mut oa: Vec<(&'static str, String)> = Vec::new();
            if sl.fwd_fif {
                oa.push(("fif", "true".to_string()));
            }
            if sl.fwd_lil {
                oa.push(("lil", "true".to_string()));
            }
            write_part(
                &mut out,
                ex,
                cfg,
                &s,
                &t,
                "opened",
                oa,
                emit_descr,
                &part_rows,
                None,
                &cat_pictures,
            )?;
        }
        end(&mut out, "opened");
    }

    if !picmnf_parts.is_empty() {
        out.push_str("<picmnf>");
        for p in &picmnf_parts {
            out.push_str(p);
        }
        out.push_str("</picmnf>");
    }

    let mut ref_items: Vec<(String, Vec<(String, String)>)> = Vec::new();
    if req_parent.is_some() && !has_checks && s.source.starts_with("Документ.") && !s.manual
    {
        let mut keys = Vec::new();
        for r in &all_leaf_rows_in_order {
            if let (Some(id), Some(k)) = (
                &r.key,
                s.key_column.as_deref().and_then(|c| col(&r.cells, c)),
            ) {
                let k = k.clone();
                let pr = super::query::row_presentation(ex, &k)?;
                keys.push((id.clone(), pr));
            }
        }
        ref_items.push((t.key_type.clone(), keys));
    } else {
        column_refs(ex, cfg, &s, &all_leaf_rows_in_order, &mut ref_items)?;
    }
    collect_group_refs(&shown_group_refs, &mut ref_items);
    write_sorted_refs(&mut out, ref_items);

    if s.char_appearance {
        out.push_str("<cas/>");
        let cas = s.char_cas.borrow();
        if cas.is_empty() {
            out.push_str("<cas><vt/></cas>");
        }
        for t in cas.iter() {
            if t.is_empty() {
                out.push_str("<cas><vt/></cas>");
            } else {
                out.push_str("<cas><vt>");
                escape_text(t, &mut out);
                out.push_str("</vt></cas>");
            }
        }
    }
    if !s.appearance.is_empty() {
        write_cas(&mut out, &s);
    }

    let write_echo = |out: &mut String, tag: &str, k: &GroupedKey| match k {
        GroupedKey::Group(gi) => {
            out.push('<');
            out.push_str(tag);
            out.push_str(" xsi:type=\"dl:DynamicalListGroupRow\">");
            out.push_str(&group_value_xml_content(&groups[*gi], &meta));
            out.push_str("</");
            out.push_str(tag);
            out.push('>');
        }
        GroupedKey::Row(_, _, ty, val) => {
            leaf(out, tag, &[("xsi:type", ty)], val);
        }
    };
    for k in &echo_sl {
        write_echo(&mut out, "checkSL", k);
    }
    if let Some(k) = &echo_c {
        write_echo(&mut out, "checkC", k);
    }
    if let Some(gi) = echo_cp {
        write_echo(&mut out, "checkCP", &GroupedKey::Group(gi));
    }
    if let Some(gi) = echo_tp {
        write_echo(&mut out, "checkTP", &GroupedKey::Group(gi));
    }
    if let Some(k) = &echo_fv {
        write_echo(&mut out, "checkFV", k);
    }
    if let Some(k) = &echo_lv {
        write_echo(&mut out, "checkLV", k);
    }

    let norm = group_normalize_keys(&s, &meta);
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if norm { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn write_sorted_refs(out: &mut String, mut items: Vec<(String, Vec<(String, String)>)>) {
    items.retain(|(_, l)| !l.is_empty());
    if items.is_empty() {
        return;
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    out.push_str("<refs>");
    for (ty, list) in &mut items {
        list.sort();
        list.dedup();
        open(out, "item", &[("typeId", ty)], false);
        for (id, pr) in list.iter() {
            out.push_str("<ref id=\"");
            escape(id, out);
            out.push_str("\" valid=\"true\">");
            escape_text(pr, out);
            out.push_str("</ref>");
        }
        out.push_str("</item>");
    }
    out.push_str("</refs>");
}

fn doc_pictures_of(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    rows: &[&Row],
) -> Result<Vec<DocPicture>, QueryError> {
    let mut kinds = Vec::new();
    for r in rows {
        let unpostable = row_doc_unpostable(ex, cfg, s, &r.cells)?;
        let k = DocPicture::of_cols(&r.cells, unpostable, &s.posted_col, &s.marked_col);
        if !kinds.contains(&k) {
            kinds.push(k);
        }
    }
    Ok(kinds)
}

fn column_refs(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    rows: &[&Row],
    items: &mut Vec<(String, Vec<(String, String)>)>,
) -> Result<(), QueryError> {
    for r in rows {
        for f in &s.fields {
            let Some(c) = f.column.as_deref() else {
                continue;
            };
            let Some(v) = col(&r.cells, c).cloned() else {
                continue;
            };
            let clsid = match &f.cell {
                Cell::Ref { clsid } => clsid.clone(),
                Cell::AnyRef { clsids } => {
                    if matches!(&v, Value::Undefined | Value::Null) {
                        continue;
                    }
                    let filled = ex
                        .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
                        .map(|b| matches!(b, Value::Bool(true)))
                        .unwrap_or(false);
                    if !filled {
                        continue;
                    }
                    value_clsid(ex, cfg, clsids, &v)?
                }
                Cell::Composite { clsids } => {
                    if appobj::values::refs::as_ref(&v).is_none() {
                        continue;
                    }
                    value_clsid(ex, cfg, clsids, &v)?
                }
                _ => continue,
            };
            if cfg
                .objects
                .iter()
                .any(|o| o.kind == MdKind::Enum && generated(o, "Ref").as_deref() == Some(&clsid))
            {
                continue;
            }
            let Some(id) = ref_uuid(ex, cfg, &clsid, &v)? else {
                continue;
            };
            let pr = super::query::row_presentation(ex, &v)?;
            match items.iter_mut().find(|(k, _)| *k == clsid) {
                Some((_, list)) => list.push((id, pr)),
                None => items.push((clsid, vec![(id, pr)])),
            }
        }
    }
    Ok(())
}

fn ref_type_name(cfg: &Configuration, clsid: &str) -> Result<String, QueryError> {
    let o = cfg
        .objects
        .iter()
        .find(|o| generated(o, "Ref").as_deref() == Some(clsid))
        .ok_or_else(|| unobserved(format!("the reference type {clsid}")))?;
    let kind = match o.kind {
        MdKind::Catalog => "CatalogRef",
        MdKind::Document => "DocumentRef",
        MdKind::Enum => "EnumRef",
        MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
        MdKind::ChartOfAccounts => "ChartOfAccountsRef",
        MdKind::Task => "TaskRef",
        MdKind::BusinessProcess => "BusinessProcessRef",
        k => return Err(unobserved(format!("a group of a reference of {k:?}"))),
    };
    Ok(format!("{kind}.{}", o.name))
}

fn from_end_ask(ask: &ListAsk) -> bool {
    let nowhere =
        |c: &Option<(String, String)>| c.as_ref().is_none_or(|(_, key)| key == EMPTY_UUID);
    !ask.forward
        && ask.after.is_none()
        && ask.current.is_none()
        && nowhere(&ask.check_c)
        && nowhere(&ask.check_sl)
}

fn around_checked(ask: &ListAsk) -> bool {
    !ask.forward
        && ask.after.is_none()
        && ask.current.is_none()
        && ask.search.is_none()
        && !from_end_ask(ask)
}

fn unread_direction() -> QueryError {
    unobserved("dlist not forward around a checked row")
}

fn scroll_up(ask: &ListAsk) -> bool {
    ask.after.is_some()
        && !ask.forward
        && !ask.backward
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && ask.search.is_none()
}

fn portion_limit(page: usize) -> usize {
    if (6..=999).contains(&page) {
        page.div_ceil(5) * 5
    } else {
        page
    }
}

fn rows_before_answer(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    rows: &[Row],
    found: bool,
    ask: &ListAsk,
) -> Result<String, QueryError> {
    rows_before_in(ex, cfg, s, t, rows, found, ask, ("-1", None))
}

#[allow(clippy::too_many_arguments)]
fn rows_before_in(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    rows: &[Row],
    found: bool,
    ask: &ListAsk,
    (level, parent): (&'static str, Option<String>),
) -> Result<String, QueryError> {
    let p = Portion {
        backward_lil: false,
        forward: rows.iter().collect(),
        backward: Vec::new(),
        backward_asked: false,
        fif: rows.len() < ask.page,
        lil: !found,
        backward_fif: false,
        level,
        parent,
        chain: Vec::new(),
        opened: Vec::new(),
    };
    let mut out = String::from(super::xml::PROLOG);
    let mut root = String::new();
    open_response(&mut root, s, p.level, false);
    out.push_str(&root.replace(" notFound=\"true\"", ""));
    write_portion(
        &mut out,
        ex,
        cfg,
        s,
        t,
        &p,
        ask.need_descr || !ask.has_digest,
    )?;
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn dlist_rows_before(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    ask: &ListAsk,
) -> Result<String, QueryError> {
    let key = ask.after.as_deref().unwrap_or_default();
    let parent = ask.parent.clone().filter(|p| p != EMPTY_UUID);
    let level: Vec<&Row> = all.iter().filter(|r| r.parent == parent).collect();
    let at = level
        .iter()
        .position(|r| r.key.as_deref() == Some(key))
        .ok_or_else(|| unobserved("dlist backward from a row that is not in its level"))?;
    let size = ask
        .page
        .checked_add(3)
        .ok_or_else(|| QueryError::Request(format!("dlist: page {}", ask.page)))?;
    if at > size {
        return Err(unobserved(
            "dlist backward from a row further than a portion",
        ));
    }
    let rows: Vec<&Row> = level[..at].iter().rev().copied().collect();
    let after: Vec<&Row> = level[at + 1..].to_vec();
    if after.len() >= ask.page {
        return Err(unobserved(
            "dlist backward from a row with a page of rows after it",
        ));
    }
    let p = Portion {
        backward_lil: false,
        forward: rows,
        backward: after,
        backward_asked: false,
        fif: true,
        lil: false,
        backward_fif: false,
        level: parent_level(all, parent.as_deref())?,
        parent: parent.clone(),
        chain: Vec::new(),
        opened: Vec::new(),
    };
    let pictures = portion_pictures(s, &p)?;
    let mut out = String::from(super::xml::PROLOG);
    let mut root = String::new();
    open_response(&mut root, s, p.level, false);
    out.push_str(&root.replace(" notFound=\"true\"", ""));
    write_part(
        &mut out,
        ex,
        cfg,
        s,
        t,
        "forward",
        vec![("fif", "true".to_string())],
        ask.need_descr || !ask.has_digest,
        &p.forward,
        p.parent.as_deref(),
        &pictures,
    )?;
    if p.backward.is_empty() {
        open(&mut out, "backward", &[("lil", "true")], false);
        let ty = super::dlist::ref_xml_type(t.object);
        leaf(
            &mut out,
            "rowsParent",
            &[("xsi:type", &ty)],
            p.parent.as_deref().unwrap_or(EMPTY_UUID),
        );
        end(&mut out, "backward");
    } else {
        write_part(
            &mut out,
            ex,
            cfg,
            s,
            t,
            "backward",
            vec![("lil", "true".to_string())],
            false,
            &p.backward,
            p.parent.as_deref(),
            &pictures,
        )?;
    }
    write_tail(&mut out, ex, cfg, s, t, &p, &pictures)?;
    leaf(&mut out, "normalizeKeys", &[], "false");
    out.push_str("</response>");
    Ok(out)
}

pub(crate) fn standard_settings_dsfd(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    fid: &str,
    current: Option<(&str, &str)>,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    if l.manual.is_some() {
        return Err(unobserved(
            "the standard settings of a list with a query of its own",
        ));
    }
    if current.is_none() {
        let cfg: &Configuration = &app.model().config;
        clear_user_data_params(fid, l.table);
        stash_form_own_params(cfg, ex, l, form)?;
        let mut part = String::new();
        write_dsfd(&mut part, app, ex, l, None, false)?;
        let dl = "xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\"";
        return Ok(part.replacen(
            dl,
            &format!("{dl} xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\""),
            1,
        ));
    }
    rows_again(app, ex, l, fid, current, form, items)
}

pub(crate) fn with_ent(part: &str) -> String {
    let dl = "xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\"";
    let ent = "xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\"";
    if part.contains(ent) {
        return part.to_string();
    }
    part.replacen(dl, &format!("{dl} {ent}"), 1)
}

pub(crate) fn call_dsfd(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    fid: &str,
    current: Option<(&str, &str)>,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    if current.is_some() {
        let part = rows_again(app, ex, l, fid, current, form, items)?;
        if !no_rows(&part) {
            return Ok(part);
        }
    }
    let cfg: &Configuration = &app.model().config;
    stash_form_own_params(cfg, ex, l, form)?;
    let mut part = String::new();
    write_dsfd(&mut part, app, ex, l, None, l.opened_flat)?;
    if no_rows(&part) {
        part = without_rows(&part, opens_from_start(cfg, l)?);
    }
    Ok(with_ent(&part))
}

fn no_rows(part: &str) -> bool {
    part.split("<rowsData>")
        .skip(1)
        .all(|r| r.find('<').is_some_and(|n| n <= 4))
}

fn without_rows(part: &str, from_start: bool) -> String {
    let mut out = part.to_string();
    while let Some(a) = out.find("<rowsData>") {
        let Some(b) = out[a..].find("</rowsData>") else {
            break;
        };
        out.replace_range(a..a + b + "</rowsData>".len(), "");
    }
    for old in ["<forward lil=\"true\"", "<forward fif=\"true\""] {
        if !out.contains("<forward fif=\"true\" lil=\"true\"") {
            out = out.replacen(old, "<forward fif=\"true\" lil=\"true\"", 1);
        }
    }
    if from_start && !out.contains(" notFound=\"true\"") {
        out = out.replacen(" level=\"-1\"", " level=\"-1\" notFound=\"true\"", 1);
    }
    out
}

fn opens_from_start(cfg: &Configuration, l: &ListRef) -> Result<bool, QueryError> {
    let view = super::descr::form_xml_text(cfg, l.form)
        .and_then(|text| initial_list_view(&text, &l.attr))
        .unwrap_or_default();
    match view.as_str() {
        "Beginning" => return Ok(true),
        "End" => return Ok(false),
        _ => {}
    }
    let object = super::dlist::main_table(cfg, &l.main)?.object;
    Ok(match object.kind {
        MdKind::Document
        | MdKind::DocumentJournal
        | MdKind::BusinessProcess
        | MdKind::Task
        | MdKind::AccumulationRegister
        | MdKind::AccountingRegister
        | MdKind::CalculationRegister => false,
        MdKind::InformationRegister => {
            text_prop(object, "InformationRegisterPeriodicity") == Some("Nonperiodical")
        }
        _ => true,
    })
}

fn initial_list_view(form_text: &str, attr: &str) -> Option<String> {
    let doc = xml_tree::parse(form_text.trim_start_matches('\u{feff}')).ok()?;
    let text = |n: roxmltree::Node, tag: &str| {
        n.children()
            .find(|c| c.tag_name().name() == tag)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Table")
        .find(|n| text(*n, "DataPath").is_some_and(|p| p.eq_ignore_ascii_case(attr)))
        .and_then(|n| text(n, "InitialListView"))
}

pub(crate) fn take_fixed_filter(l: &ListRef, value: &str) -> Result<(), QueryError> {
    let text = format!("<r {}>{value}</r>", super::call::REQUEST_NS);
    let doc = xml_tree::parse(&text)
        .map_err(|e| unobserved(format!("the fixed settings of a list: {e}")))?;
    let composer = doc
        .root_element()
        .first_element_child()
        .and_then(read_fixed_filter);
    if let Some(fixed) = composer {
        let mut uf = l.user_filter.borrow_mut();
        uf.retain(|n| !matches!(n, FilterNode::Fixed(_)));
        if !fixed.is_empty() {
            uf.push(FilterNode::Fixed(fixed));
        }
    }
    Ok(())
}

pub(crate) fn rows_again(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    fid: &str,
    current: Option<(&str, &str)>,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let t = list_table(ex, cfg, l)?;
    let grouped = l.group_field.is_some();
    let source = if t.hierarchical || grouped { "1" } else { "0" };
    let tree = if grouped { " showTree=\"true\"" } else { "" };
    let page = if matches!(
        t.object.kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister | MdKind::AccountingRegister
    ) {
        FIRST_PORTION - 3
    } else {
        FIRST_PORTION
    };
    let mut req = format!(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" remoteKey=\"{}\" tableId=\"{}\" formUUID=\"{fid}\" \
refresh=\"true\" forward=\"true\" backward=\"true\" autopos=\"true\" page=\"{page}\" source=\"{source}\"{tree} \
autoParent=\"true\" level=\"-1\" autoLevel=\"true\" presents=\"true\" needDataDescr=\"true\">\
<dataPath><dl:id>1</dl:id></dataPath>",
        fid.to_uppercase(),
        l.table
    );
    if let Some((ty, content)) = current {
        for tag in ["checkSL", "checkC"] {
            req.push_str(&format!("<{tag} xsi:type=\""));
            escape(ty, &mut req);
            req.push_str("\">");
            req.push_str(content);
            req.push_str(&format!("</{tag}>"));
        }
    }
    req.push_str("</request>");
    let ask = read_ask(req.as_bytes())?;
    let body = dlist_answer(app, ex, l, &ask, form, items)?;
    let start = body
        .find("<response ")
        .ok_or_else(|| unobserved("a refresh of a list without its root"))?;
    let gt = start
        + body[start..]
            .find('>')
            .ok_or_else(|| unobserved("a refresh of a list without its root"))?;
    let root = &body[start..gt];
    let attr = |name: &str| {
        let k = format!(" {name}=\"");
        root.find(&k).and_then(|a| {
            let from = a + k.len();
            root[from..]
                .find('"')
                .map(|b| root[from..from + b].to_string())
        })
    };
    let id = l.table.to_string();
    let mut out = String::new();
    open(&mut out, "dsfd", &[("id", &id)], false);
    let level = attr("level").unwrap_or_else(|| "-1".to_string());
    let mut a: Vec<(&str, &str)> = vec![
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("xmlns:ent", "http://v8.1c.ru/8.1/data/enterprise"),
        ("level", &level),
    ];
    let not_found = attr("notFound");
    if let Some(v) = &not_found {
        a.push(("notFound", v));
    }
    let levels = attr("usedGroupLevels");
    if let Some(v) = &levels {
        a.push(("usedGroupLevels", v));
    }
    open(&mut out, "answer", &a, false);
    let inner = body[gt + 1..]
        .strip_suffix("</response>")
        .ok_or_else(|| unobserved("a refresh of a list without its end"))?;
    let inner = match (inner.find("<checkSL "), inner.find("</checkSL>")) {
        (Some(a), Some(b)) if a < b => {
            format!("{}{}", &inner[..a], &inner[b + "</checkSL>".len()..])
        }
        _ => inner.to_string(),
    };
    out.push_str(&inner);
    out.push_str("</answer></dsfd>");
    Ok(out)
}

pub(crate) fn dlist_answer(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    let Some(text) = &ask.ftext else {
        return dlist_answer_of(app, ex, l, ask, form, items);
    };
    if l.manual.is_some() {
        return Err(unobserved(NO_SEARCH));
    }
    if l.group_field.is_some() {
        return Err(unobserved("the search string of a grouped list"));
    }
    let out = dlist_answer_of(app, ex, l, ask, form, items)?;
    let cfg: &Configuration = &app.model().config;
    let t = list_table(ex, cfg, l)?;
    let mut tail = String::new();
    let mut fields = ftext_fields(cfg, &t, &l.used.borrow());
    if text.split(ftext_separator).any(|w| ftext_day(w).is_some())
        && let Some(f) = l.used.borrow().iter().find(|f| f.en == Some("Date"))
    {
        fields.insert(0, (f.ru.clone(), Some("Date")));
    }
    for (ru, en) in fields {
        leaf(&mut tail, "fTextUsedFields", &[], &ru);
        if let Some(en) = en {
            leaf(&mut tail, "fTextUsedFields", &[], en);
        }
    }
    open(&mut tail, "findTokens", &[], false);
    leaf(&mut tail, "sourceString", &[], text);
    if let Some((y, m, d)) = ftext_day(text.trim()) {
        let v = format!("{y:04}-{m:02}-{d:02}T00:00:00");
        leaf(&mut tail, "parsedValue", &[("xsi:type", "xs:dateTime")], &v);
    }
    end(&mut tail, "findTokens");
    let at = out
        .rfind("<normalizeKeys>")
        .ok_or_else(|| unobserved("the search string on an answer without normalizeKeys"))?;
    Ok(format!("{}{tail}{}", &out[..at], &out[at..]))
}

fn ftext_separator(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{a0}')
}

fn ftext_fields(
    cfg: &Configuration,
    t: &super::dlist::MainTable,
    used: &[ListField],
) -> Vec<(String, Option<&'static str>)> {
    let mut out = Vec::new();
    let mut own = Vec::new();
    for f in used {
        match f.en {
            Some(en @ ("Number" | "Code" | "Description")) => out.push((f.ru.clone(), Some(en))),
            Some(_) => {}
            None => {
                let searched = field_type(cfg, t, &f.ru).is_some_and(|td| {
                    td.types.iter().all(|x| {
                        let n = x.name.to_string();
                        n.contains("Ref.") || n.ends_with("string")
                    }) && !td.types.is_empty()
                });
                if searched {
                    let at = t.object.children.iter().position(|c| c.name == f.ru);
                    own.push((at.unwrap_or(usize::MAX), f.ru.clone()));
                }
            }
        }
    }
    own.sort_by_key(|(at, _)| *at);
    out.extend(own.into_iter().map(|(_, ru)| (ru, None)));
    out
}

fn ftext_filter(
    ex: &mut Execution,
    all: Vec<Row>,
    fields: &[(String, Option<&'static str>)],
    text: &str,
) -> Result<Vec<Row>, QueryError> {
    let words: Vec<String> = text
        .split(ftext_separator)
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.len() > 32 || text.chars().count() > 1000 {
        return Err(unobserved(
            "a search string of more than 32 words or 1000 characters",
        ));
    }
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let days: Vec<Option<(u32, u32, u32)>> = words.iter().map(|w| ftext_day(w)).collect();
    let mut kept = Vec::new();
    for r in all {
        let row_days: Vec<(u32, u32, u32)> = r
            .cells
            .iter()
            .filter(|(n, _)| n == "Дата")
            .filter_map(|(_, v)| match v {
                Value::Date(d) if d.ticks() != 0 => {
                    let p = d.parts();
                    Some((p.year, p.month, p.day))
                }
                _ => None,
            })
            .collect();
        let mut texts = Vec::with_capacity(fields.len());
        for (name, _) in fields {
            let Some(v) = col(&r.cells, name) else {
                continue;
            };
            let t = match v {
                Value::String(s) => s.to_string_lossy(),
                Value::Undefined | Value::Null => continue,
                other => ex.present(other).map_err(code)?.to_string_lossy(),
            };
            texts.push(t.to_lowercase());
        }
        if words.iter().zip(&days).all(|(w, day)| {
            texts.iter().any(|t| t.contains(w.as_str()))
                || day.is_some_and(|d| row_days.contains(&d))
        }) {
            kept.push(r);
        }
    }
    Ok(kept)
}

fn ftext_day(word: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = word.split('.').collect();
    let [d, m, y] = parts.as_slice() else {
        return None;
    };
    let num = |s: &str| {
        (!s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            .then(|| s.parse::<u32>().ok())
            .flatten()
    };
    let (d, m, y) = (num(d)?, num(m)?, num(y)?);
    let year = match parts[2].len() {
        4 => y,
        2 => 2000 + y,
        _ => return None,
    };
    BslDate::from_parts(year, m, d, 0, 0, 0)?;
    Some((year, m, d))
}

fn compare_bookmarks_ask(ask: &ListAsk) -> bool {
    ask.compare_bookmarks
        && ask.forward
        && ask.check_c.is_none()
        && ask.current.is_none()
        && ask.after.is_none()
        && ask.search.is_none()
        && ask.ftext.is_none()
        && ask.group_sl_xml.is_empty()
        && !ask.checks.is_empty()
        && ask.checks.iter().all(|(tag, _, _)| tag == "checkSL")
}

fn dlist_compare_bookmarks(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
    ask: &ListAsk,
) -> Result<String, QueryError> {
    if s.with_parent || s.key_column.is_none() {
        return Err(unobserved(
            "compareBookmarksToCheck of a hierarchical list or of a list without a key",
        ));
    }
    let size = ask
        .page
        .checked_add(3)
        .ok_or_else(|| QueryError::Request(format!("dlist: page {}", ask.page)))?;
    let all = read_all(ex, app, cfg, s, t, open_filter)?;
    let mut found: Vec<(usize, &str, &str)> = ask
        .checks
        .iter()
        .filter_map(|(_, ty, v)| {
            all.iter()
                .position(|r| r.key.as_deref() == Some(v.as_str()))
                .map(|at| (at, ty.as_str(), v.as_str()))
        })
        .collect();
    found.sort_by_key(|f| f.0);
    found.dedup_by_key(|f| f.0);
    let at = found.first().map_or(0, |f| f.0);
    let forward: Vec<&Row> = all[at..].iter().take(size).collect();
    let back_from = at.saturating_sub(size);
    let positioned = !found.is_empty();
    let p = Portion {
        backward_lil: false,
        lil: at + forward.len() >= all.len(),
        fif: at == 0,
        backward_fif: positioned && back_from == 0,
        forward,
        backward: if positioned {
            all[back_from..at].iter().collect()
        } else {
            Vec::new()
        },
        backward_asked: positioned,
        level: "-1",
        parent: None,
        chain: Vec::new(),
        opened: Vec::new(),
    };
    let mut out = String::from(super::xml::PROLOG);
    open_response(&mut out, s, p.level, true);
    write_portion(
        &mut out,
        ex,
        cfg,
        s,
        t,
        &p,
        ask.need_descr || !ask.has_digest,
    )?;
    for (_, ty, v) in &found {
        leaf(&mut out, "checkSL", &[("xsi:type", ty)], v);
    }
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn write_sort_tuples(
    out: &mut String,
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    open_filter: &[(String, String, String)],
    ask: &ListAsk,
) -> Result<(), QueryError> {
    if ask.sort_tuples.is_empty() {
        return Ok(());
    }
    let (Some(ord_col), Some(ref_ty)) = (simple_order_col(&s.order), ref_type_ru(t)) else {
        return Ok(());
    };
    for (ty, key) in &ask.sort_tuples {
        if parse_uuid_ref_id(key).is_none() {
            continue;
        }
        let Some((k0, _)) =
            lookup_anchor_key(ex, s, t, open_filter, &[], &[], ord_col, &ref_ty, key)?
        else {
            continue;
        };
        let vty = match k0 {
            Value::Date(_) => "xs:dateTime",
            Value::String(_) => "xs:string",
            Value::Number(_) => "xs:decimal",
            Value::Bool(_) => "xs:boolean",
            _ => continue,
        };
        let Some(v0) = super::query::value_text(ex, &k0)? else {
            continue;
        };
        open(out, "sortTuplesData", &[], false);
        leaf(out, "key", &[("xsi:type", ty)], key);
        leaf(out, "values", &[("xsi:type", vty)], &v0);
        leaf(out, "values", &[("xsi:type", ty)], key);
        end(out, "sortTuplesData");
    }
    Ok(())
}

fn dlist_answer_of(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    appobj::present::forget_texts(ex);
    if let Some(m) = &l.manual {
        if ask.settings_changed {
            take_settings_of_own_query(&app.model().config, ex, l, ask, form)?;
        }
        l.may_give_rows()?;
        return dlist_manual(app, ex, m, ask, form, items);
    }
    if let Some(g) = &l.group_field
        && ask.search.is_none()
        && ask.ftext.is_none()
    {
        return dlist_group_rows(app, ex, l, ask, form, g);
    }
    let cfg: &Configuration = &app.model().config;
    let t = list_table(ex, cfg, l)?;
    if ask.settings_changed
        || ask.has_user_settings
        || ask.empty_user_settings
        || ask.fixed_filter.is_some()
        || ask.settings_filter.is_some()
    {
        apply_composer_changes(l, &t, ask)?;
    }
    let flat = t.hierarchical
        && (ask.source == Some(0)
            || ask.search.is_some()
            || ask.ftext.is_some()
            || l.flat_without_owner(cfg, &t)?);
    let mut s = shape(
        cfg,
        &t,
        &l.used.borrow(),
        &l.hidden.borrow(),
        &l.chars,
        l.picture,
        &l.appearance,
        flat,
    )?;
    if let Some(v) = form.form.attribute(&l.attr) {
        l.take_compared(ex, &v);
    }
    s.user_filter = l.user_filter.borrow().clone();
    s.compared = l.compared_text();
    apply_own_query_params_from_form(cfg, ex, l, form, Some(ask), &t, &mut s)?;
    with_user_order(ex, cfg, &t, l, &mut s)?;
    let type_search = match &ask.search {
        Some(search) if search.ty.as_deref() == Some("v8:Type") => {
            Some(doc_type_search(cfg, &s, search)?)
        }
        _ => None,
    };
    let search_spec = match &ask.search {
        Some(_) if type_search.is_some() => None,
        Some(search) if super::closed_columns::closes(ex, &t, &search.path)? => None,
        Some(search) => {
            let col = ensure_search_column(&t, &mut s, &search.path)?;
            let matcher = compile_search(ex, search)?;
            Some((col, matcher))
        }
        None => None,
    };
    s.tables = ref_tables(app);
    if let Some(p) = &ask.period {
        s.period = period_bounds(ex, p)?;
    }
    s.request_namespaces = ask.namespaces.clone();
    if compare_bookmarks_ask(ask) && search_spec.is_none() && type_search.is_none() {
        return dlist_compare_bookmarks(app, ex, cfg, &s, &t, &l.open_filter, ask);
    }
    let settings_end_refresh = ask.settings_changed
        && ask.refresh
        && !ask.forward
        && !ask.backward
        && s.from_end
        && ask.level == -1
        && ask.search.is_none()
        && ask.after.is_none()
        && ask.current.is_none()
        && ask.check_c.is_none()
        && ask.check_sl.is_none();
    let fast_flat = ask.ftext.is_none()
        && !s.with_parent
        && type_search.is_none()
        && t.object.kind != MdKind::FilterCriterion
        && (settings_end_refresh || s.key_column.is_some())
        && (ask.forward
            || settings_end_refresh
            || (from_end_ask(ask) && ask.search.is_none())
            || scroll_up(ask));
    if fast_flat {
        let size = ask
            .page
            .checked_add(3)
            .ok_or_else(|| QueryError::Request(format!("dlist: page {}", ask.page)))?;
        if settings_end_refresh {
            let (from_start, fwd_owned) = if let Some(rev_order) = reverse_unique_order(&s.order) {
                let rt = exec_list_table_limited(
                    ex,
                    &s,
                    &t,
                    &l.open_filter,
                    Some((size + 1, Some(rev_order.as_str()))),
                )?;
                let take = rt.len.min(size);
                (rt.len <= size, rt.read_indices(ex, app, cfg, &s, 0..take)?)
            } else {
                let rt = exec_list_table(ex, &s, &t, &l.open_filter)?;
                let from = rt.len.saturating_sub(size);
                (
                    from == 0,
                    rt.read_indices(ex, app, cfg, &s, (from..rt.len).rev())?,
                )
            };
            let p = Portion {
                backward_lil: false,
                lil: true,
                fif: from_start && !s.source.starts_with("ЖурналДокументов."),
                backward_fif: false,
                forward: fwd_owned.iter().collect(),
                backward: Vec::new(),
                backward_asked: false,
                level: "-1",
                parent: None,
                chain: Vec::new(),
                opened: Vec::new(),
            };
            let mut out = String::from(super::xml::PROLOG);
            open_response(&mut out, &s, p.level, false);
            write_portion(&mut out, ex, cfg, &s, &t, &p, true)?;
            leaf(
                &mut out,
                "normalizeKeys",
                &[],
                if s.normalize_keys { "true" } else { "false" },
            );
            out.push_str("</response>");
            return Ok(out);
        }
        let by_current = ask.check_c.is_none() && ask.check_sl.is_none() && ask.current.is_some();
        let scroll = ask.after.is_some()
            && ask.forward
            && !ask.backward
            && ask.check_c.is_none()
            && ask.check_sl.is_none()
            && ask.search.is_none();
        let up = scroll_up(ask);
        if from_end_ask(ask) {
            let limit = portion_limit(ask.page);
            if let Some(rev_order) = reverse_unique_order(&s.order) {
                let rt = exec_list_table_limited(
                    ex,
                    &s,
                    &t,
                    &l.open_filter,
                    Some((limit, Some(rev_order.as_str()))),
                )?;
                let rows = rt.read_indices(ex, app, cfg, &s, 0..rt.len.min(limit))?;
                return rows_before_answer(ex, cfg, &s, &t, &rows, false, ask);
            }
            let rt = exec_list_table_with(ex, &s, &t, &l.open_filter, &[], &[], None)?;
            let from = rt.len.saturating_sub(limit);
            let rows = rt.read_indices(ex, app, cfg, &s, (from..rt.len).rev())?;
            return rows_before_answer(ex, cfg, &s, &t, &rows, false, ask);
        }
        if ask.after.is_some() && !scroll && !up {
            return Err(unobserved(
                "dlist with <current> without autoParent other than forward alone",
            ));
        }
        if up {
            let key = ask.after.as_deref().unwrap_or_default();
            let limit = portion_limit(ask.page);
            if let Some(ord_col) = simple_order_col(&s.order).map(|c| sorted_col(&t, c))
                && let Some(ref_ty) = ref_type_ru(&t)
                && let Some(rev_order) = reverse_unique_order(&s.order)
                && parse_uuid_ref_id(key).is_some()
                && let Some((k0, k1)) =
                    lookup_anchor_key(ex, &s, &t, &l.open_filter, &[], &[], ord_col, &ref_ty, key)?
                && matches!(
                    k0,
                    Value::Date(_) | Value::String(_) | Value::Number(_) | Value::Bool(_)
                )
            {
                let c = [format!(
                    "(Т.{ord_col} < &А0 ИЛИ (Т.{ord_col} = &А0 И Т.Ссылка < &А1))"
                )];
                let p = [("А0".to_string(), k0), ("А1".to_string(), k1)];
                let rt = exec_list_table_with(
                    ex,
                    &s,
                    &t,
                    &l.open_filter,
                    &c,
                    &p,
                    Some((limit, Some(rev_order.as_str()))),
                )?;
                let rows = rt.read_indices(ex, app, cfg, &s, 0..rt.len.min(limit))?;
                return rows_before_answer(ex, cfg, &s, &t, &rows, true, ask);
            }
            let rt = exec_list_table_with(ex, &s, &t, &l.open_filter, &[], &[], None)?;
            if rt.key_col.is_some() {
                let (at, found) = match rt.find_key_in(ex, app, key, None)? {
                    Some(at) => (at, true),
                    None => (rt.len, false),
                };
                let from = at.saturating_sub(limit);
                let rows = rt.read_indices(ex, app, cfg, &s, (from..at).rev())?;
                return rows_before_answer(ex, cfg, &s, &t, &rows, found, ask);
            }
            return Err(unobserved(
                "dlist backward from a row of a list read without its key",
            ));
        }
        let empty = |c: &Option<(String, String)>| c.as_ref().is_some_and(|(_, v)| v == EMPTY_UUID);
        let no_position = (ask.check_c.is_some() || ask.check_sl.is_some())
            && (ask.check_c.is_none() || empty(&ask.check_c))
            && (ask.check_sl.is_none() || empty(&ask.check_sl))
            && ask.current.is_none()
            && ask.search.is_none();
        let miss_from_end = ask.period.is_some() || !s.user_filter.is_empty();
        let pos_key = ask
            .check_c
            .as_ref()
            .or(ask.check_sl.as_ref())
            .filter(|_| !no_position)
            .or(ask.current.as_ref())
            .map(|(_, v)| v.clone())
            .or_else(|| ask.after.clone().filter(|_| scroll));

        let search_push = match &search_spec {
            Some((col_name, matcher)) => build_search_pushdown(ex, cfg, &s, &t, col_name, matcher)?,
            None => None,
        };

        let emit_flat = |ex: &mut Execution,
                         fwd_owned: Vec<Row>,
                         back_owned: Vec<Row>,
                         at_is_zero: bool,
                         back_from_is_zero: bool,
                         lil: bool,
                         fill_back: bool,
                         pos_found: bool|
         -> Result<String, QueryError> {
            let doc_current = by_current && s.source.starts_with("Документ.");
            let doc_refresh = ask.refresh && !by_current && s.source.starts_with("Документ.");
            let period_miss = miss_from_end && pos_key.is_some() && !pos_found;
            let search_miss = (ask.search.is_some() && !pos_found) || period_miss;
            let empty_back_fif = !search_miss
                && ask.backward
                && at_is_zero
                && (pos_found || doc_current || doc_refresh);
            let lil = lil && !(doc_current && fwd_owned.len() > ask.page);
            let p = Portion {
                backward_lil: false,
                lil,
                fif: ask.forward && at_is_zero && (!by_current || doc_current || ask.backward),
                backward_fif: ((ask.backward || fill_back)
                    && back_from_is_zero
                    && !back_owned.is_empty())
                    || empty_back_fif
                    || (doc_refresh && !search_miss && at_is_zero),
                forward: fwd_owned.iter().collect(),
                backward: back_owned.iter().collect(),
                backward_asked: !search_miss
                    && (ask.backward || fill_back || (doc_refresh && at_is_zero)),
                level: "-1",
                parent: None,
                chain: Vec::new(),
                opened: Vec::new(),
            };
            let mut out = String::from(super::xml::PROLOG);
            open_response(&mut out, &s, p.level, !period_miss);
            write_portion(
                &mut out,
                ex,
                cfg,
                &s,
                &t,
                &p,
                ask.need_descr || fill_back || by_current || ask.show_tree || !ask.has_digest,
            )?;
            if !search_miss {
                if doc_refresh {
                    for (tag, ty, val) in &ask.checks {
                        leaf(&mut out, tag, &[("xsi:type", ty)], val);
                    }
                } else {
                    for (tag, v) in [("checkSL", &ask.check_sl), ("checkC", &ask.check_c)] {
                        if let Some((ty, val)) = v.as_ref().filter(|_| !no_position) {
                            leaf(&mut out, tag, &[("xsi:type", ty)], val);
                        }
                    }
                }
            }
            leaf(
                &mut out,
                "normalizeKeys",
                &[],
                if s.normalize_keys { "true" } else { "false" },
            );
            write_sort_tuples(&mut out, ex, &s, &t, &l.open_filter, ask)?;
            out.push_str("</response>");
            Ok(out)
        };

        if search_push.as_ref().is_some_and(|p| p.empty) {
            return emit_flat(
                ex,
                Vec::new(),
                Vec::new(),
                true,
                true,
                ask.forward,
                false,
                false,
            );
        }

        let base_conds: &[String] = search_push.as_ref().map_or(&[], |p| p.conds.as_slice());
        let base_params: &[(String, Value)] =
            search_push.as_ref().map_or(&[], |p| p.params.as_slice());
        let search_is_exact =
            search_spec.is_none() || search_push.as_ref().is_some_and(|p| p.exact);

        if search_is_exact
            && let Some(ord_col) = simple_order_col(&s.order).map(|c| sorted_col(&t, c))
            && let Some(ref_ty) = ref_type_ru(&t)
            && let Some(rev_order) = reverse_unique_order(&s.order)
            && pos_key
                .as_deref()
                .is_none_or(|k| parse_uuid_ref_id(k).is_some())
        {
            match pos_key.as_deref() {
                None => {
                    let (fwd_owned, lil) = if ask.forward {
                        let rt = exec_list_table_with(
                            ex,
                            &s,
                            &t,
                            &l.open_filter,
                            base_conds,
                            base_params,
                            Some((size + 1, None)),
                        )?;
                        let lil = rt.len <= size;
                        let rows = rt.read_indices(ex, app, cfg, &s, 0..rt.len.min(size))?;
                        (rows, lil)
                    } else {
                        (Vec::new(), false)
                    };
                    return emit_flat(ex, fwd_owned, Vec::new(), true, true, lil, false, false);
                }
                Some(k) => {
                    let anchor = lookup_anchor_key(
                        ex,
                        &s,
                        &t,
                        &l.open_filter,
                        base_conds,
                        base_params,
                        ord_col,
                        &ref_ty,
                        k,
                    )?;
                    match anchor {
                        Some((k0, k1))
                            if matches!(
                                k0,
                                Value::Date(_)
                                    | Value::String(_)
                                    | Value::Number(_)
                                    | Value::Bool(_)
                            ) =>
                        {
                            let (fwd_owned, lil) = if ask.forward {
                                let op1 = if scroll { ">" } else { ">=" };
                                let mut c = base_conds.to_vec();
                                c.push(format!(
                                    "(Т.{ord_col} > &А0 ИЛИ (Т.{ord_col} = &А0 И Т.Ссылка {op1} &А1))"
                                ));
                                let mut p = base_params.to_vec();
                                p.push(("А0".to_string(), k0.clone()));
                                p.push(("А1".to_string(), k1.clone()));
                                let rt = exec_list_table_with(
                                    ex,
                                    &s,
                                    &t,
                                    &l.open_filter,
                                    &c,
                                    &p,
                                    Some((size + 1, None)),
                                )?;
                                let lil = rt.len <= size;
                                let rows =
                                    rt.read_indices(ex, app, cfg, &s, 0..rt.len.min(size))?;
                                (rows, lil)
                            } else {
                                (Vec::new(), false)
                            };
                            let (at_is_zero, fill_back, back_from_is_zero, back_owned) = if scroll {
                                (false, false, false, Vec::new())
                            } else {
                                let want_back = ask.backward
                                    || (ask.forward && !ask.backward && ask.autopos && lil);
                                let mut c = base_conds.to_vec();
                                c.push(format!(
                                    "(Т.{ord_col} < &А0 ИЛИ (Т.{ord_col} = &А0 И Т.Ссылка < &А1))"
                                ));
                                let mut p = base_params.to_vec();
                                p.push(("А0".to_string(), k0));
                                p.push(("А1".to_string(), k1));
                                let lim = if want_back { size + 1 } else { 1 };
                                let rt = exec_list_table_with(
                                    ex,
                                    &s,
                                    &t,
                                    &l.open_filter,
                                    &c,
                                    &p,
                                    Some((lim, Some(rev_order.as_str()))),
                                )?;
                                let at_zero = rt.len == 0;
                                let fb =
                                    ask.forward && !ask.backward && ask.autopos && lil && !at_zero;
                                if ask.backward || fb {
                                    let bf_zero = rt.len <= size;
                                    let take = rt.len.min(size);
                                    let rows =
                                        rt.read_indices(ex, app, cfg, &s, (0..take).rev())?;
                                    (at_zero, fb, bf_zero, rows)
                                } else {
                                    (at_zero, false, false, Vec::new())
                                }
                            };
                            return emit_flat(
                                ex,
                                fwd_owned,
                                back_owned,
                                at_is_zero,
                                back_from_is_zero,
                                lil,
                                fill_back,
                                true,
                            );
                        }
                        None if ask.search.is_some() => {
                            let (fwd_owned, lil) = if ask.forward {
                                let rt = exec_list_table_with(
                                    ex,
                                    &s,
                                    &t,
                                    &l.open_filter,
                                    base_conds,
                                    base_params,
                                    Some((size + 1, None)),
                                )?;
                                let lil = rt.len <= size;
                                let rows =
                                    rt.read_indices(ex, app, cfg, &s, 0..rt.len.min(size))?;
                                (rows, lil)
                            } else {
                                (Vec::new(), false)
                            };
                            return emit_flat(
                                ex,
                                fwd_owned,
                                Vec::new(),
                                true,
                                true,
                                lil,
                                false,
                                false,
                            );
                        }
                        None if miss_from_end && ask.forward => {
                            let rt_last = exec_list_table_with(
                                ex,
                                &s,
                                &t,
                                &l.open_filter,
                                base_conds,
                                base_params,
                                Some((size + 1, Some(rev_order.as_str()))),
                            )?;
                            let at_zero = rt_last.len <= size;
                            let take = rt_last.len.min(size);
                            let fwd_owned = rt_last.read_indices(ex, app, cfg, &s, 0..take)?;
                            let lil = true;
                            let fill_back = !ask.backward && ask.autopos && !at_zero && !scroll;
                            let (back_from_is_zero, back_owned) = if (ask.backward || fill_back)
                                && !at_zero
                                && let Some(edge) = fwd_owned.last()
                                && let (Some(k0), Some(k1)) =
                                    (col(&edge.cells, ord_col), col(&edge.cells, "Ссылка"))
                            {
                                let mut c = base_conds.to_vec();
                                c.push(format!(
                                    "(Т.{ord_col} < &А0 ИЛИ (Т.{ord_col} = &А0 И Т.Ссылка < &А1))"
                                ));
                                let mut p = base_params.to_vec();
                                p.push(("А0".to_string(), k0.clone()));
                                p.push(("А1".to_string(), k1.clone()));
                                let rt_back = exec_list_table_with(
                                    ex,
                                    &s,
                                    &t,
                                    &l.open_filter,
                                    &c,
                                    &p,
                                    Some((size + 1, Some(rev_order.as_str()))),
                                )?;
                                let bf_zero = rt_back.len <= size;
                                let btake = rt_back.len.min(size);
                                let rows =
                                    rt_back.read_indices(ex, app, cfg, &s, (0..btake).rev())?;
                                (bf_zero, rows)
                            } else {
                                (at_zero, Vec::new())
                            };
                            return emit_flat(
                                ex,
                                fwd_owned,
                                back_owned,
                                at_zero,
                                back_from_is_zero,
                                lil,
                                fill_back,
                                false,
                            );
                        }
                        None if !miss_from_end => {
                            return Err(unobserved(
                                "dlist positioned on a row that is not in the list",
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }

        let rt = exec_list_table_with(ex, &s, &t, &l.open_filter, base_conds, base_params, None)?;
        let search_col = match &search_spec {
            None => Some(None),
            Some(_) if search_is_exact => Some(None),
            Some((col_name, _)) => rt.col_index(col_name).map(Some),
        };
        if rt.key_col.is_some()
            && let Some(search_col_idx) = search_col
        {
            let matched: Option<Vec<usize>> = match (&search_spec, &search_col_idx) {
                (Some((_, matcher)), Some(col_idx)) => {
                    Some(rt.filter_search(ex, col_idx, matcher)?)
                }
                _ => None,
            };
            let level_len = matched.as_ref().map_or(rt.len, Vec::len);
            let (at, pos_found) = match &pos_key {
                Some(k) => match rt.find_key_in(ex, app, k, matched.as_deref())? {
                    Some(idx) if scroll => (idx + 1, true),
                    Some(idx) => (idx, true),
                    None if ask.search.is_some() => (0, false),
                    None if miss_from_end => (level_len.saturating_sub(size), false),
                    None => {
                        return Err(unobserved(
                            "dlist positioned on a row that is not in the list",
                        ));
                    }
                },
                None => (0, false),
            };
            let from_last = miss_from_end && pos_key.is_some() && !pos_found;
            let map_idx = |pos: usize| {
                matched
                    .as_ref()
                    .and_then(|m| m.get(pos).copied())
                    .unwrap_or(pos)
            };
            let fwd_owned = if from_last && ask.forward {
                let start = level_len.saturating_sub(size);
                rt.read_indices(ex, app, cfg, &s, (start..level_len).rev().map(map_idx))?
            } else if ask.forward && at < level_len {
                let end = (at + size).min(level_len);
                rt.read_indices(ex, app, cfg, &s, (at..end).map(map_idx))?
            } else {
                Vec::new()
            };
            let back_from = at.saturating_sub(size);
            let lil = ask.forward && at + fwd_owned.len() >= level_len;
            let fill_back = ask.forward && !ask.backward && ask.autopos && lil && at > 0 && !scroll;
            let back_owned = if ask.backward || fill_back {
                rt.read_indices(ex, app, cfg, &s, (back_from..at).map(map_idx))?
            } else {
                Vec::new()
            };
            return emit_flat(
                ex,
                fwd_owned,
                back_owned,
                at == 0,
                back_from == 0,
                lil,
                fill_back,
                pos_found,
            );
        }
    }
    let mut all = read_all(ex, app, cfg, &s, &t, &l.open_filter)?;
    if let Some(text) = &ask.ftext {
        let fields = ftext_fields(cfg, &t, &l.used.borrow());
        all = ftext_filter(ex, all, &fields, text)?;
    }
    if settings_end_refresh {
        let size = ask
            .page
            .checked_add(3)
            .ok_or_else(|| QueryError::Request(format!("dlist: page {}", ask.page)))?;
        let from = all.len().saturating_sub(size);
        let p = Portion {
            backward_lil: false,
            lil: true,
            fif: from == 0 && !s.source.starts_with("ЖурналДокументов."),
            backward_fif: false,
            forward: all[from..].iter().rev().collect(),
            backward: Vec::new(),
            backward_asked: false,
            level: "-1",
            parent: None,
            chain: Vec::new(),
            opened: Vec::new(),
        };
        let mut out = String::from(super::xml::PROLOG);
        open_response(&mut out, &s, p.level, false);
        write_portion(&mut out, ex, cfg, &s, &t, &p, true)?;
        leaf(
            &mut out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</response>");
        return Ok(out);
    }
    if let Some((col_name, matcher)) = &search_spec {
        let mut ref_cache: HashMap<RefValue, String> = HashMap::new();
        let mut found = Vec::with_capacity(all.len());
        for r in all {
            let v = col(&r.cells, col_name).unwrap_or(&Value::Undefined);
            if matches_search(ex, matcher, v, &mut ref_cache)? {
                found.push(r);
            }
        }
        all = found;
    }
    if let Some((clsids, target)) = &type_search {
        let mut kept = Vec::with_capacity(all.len());
        for r in all {
            let v = col(&r.cells, "Ссылка").cloned().unwrap_or(Value::Undefined);
            if value_clsid(ex, cfg, clsids, &v)? == *target {
                kept.push(r);
            }
        }
        all = kept;
    }
    let size = ask
        .page
        .checked_add(3)
        .ok_or_else(|| QueryError::Request(format!("dlist: page {}", ask.page)))?;
    let by_current = ask.check_c.is_none() && ask.check_sl.is_none() && ask.current.is_some();
    let scroll = ask.after.is_some()
        && ask.forward
        && !ask.backward
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && ask.search.is_none();
    let scroll_back = ask.after.is_some()
        && ask.backward
        && !ask.forward
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && ask.search.is_none()
        && s.with_parent;
    if scroll_back {
        return dlist_rows_before(ex, cfg, &s, &t, &all, ask);
    }
    if ask.after.is_some() && s.key_column.is_none() && (scroll || scroll_up(ask)) {
        return dlist_register_scrolled(ex, cfg, &s, &t, &all, ask);
    }
    if from_end_ask(ask) {
        let group = (ask.check_cp_value.as_deref()).is_some_and(|p| p != EMPTY_UUID);
        if s.with_parent && ask.refresh && (group || !ask.check_on.is_empty()) {
            return Err(unobserved(
                "dlist of a tree refreshed not forward with its group or its expanded groups checked",
            ));
        }
        let parent = ask
            .parent
            .clone()
            .filter(|p| s.with_parent && p != EMPTY_UUID);
        let level: Vec<&Row> = all
            .iter()
            .filter(|r| !s.with_parent || r.parent == parent)
            .collect();
        let from = level.len().saturating_sub(portion_limit(ask.page));
        let rows: Vec<Row> = level[from..].iter().rev().map(|r| (*r).clone()).collect();
        let depth = parent_level(&all, parent.as_deref())?;
        return rows_before_in(ex, cfg, &s, &t, &rows, false, ask, (depth, parent));
    }
    if around_checked(ask) && !s.with_parent && s.key_column.is_some() {
        return manual_portion(ex, cfg, &s, &t, &all, ask);
    }
    if scroll_up(ask) && !s.with_parent {
        let key = ask.after.as_deref().unwrap_or_default();
        let (at, found) = match all.iter().position(|r| r.key.as_deref() == Some(key)) {
            Some(at) => (at, true),
            None => (all.len(), false),
        };
        let from = at.saturating_sub(portion_limit(ask.page));
        let rows: Vec<Row> = all[from..at].iter().rev().cloned().collect();
        return rows_before_answer(ex, cfg, &s, &t, &rows, found, ask);
    }
    if ask.after.is_some() && !scroll {
        return Err(unobserved(
            "dlist with <current> without autoParent other than forward alone",
        ));
    }
    let empty = |c: &Option<(String, String)>| c.as_ref().is_some_and(|(_, v)| v == EMPTY_UUID);
    let ft = ask.ftext.is_some();
    let miss_from_end = ask.period.is_some() || !s.user_filter.is_empty();
    let no_position = ((ask.check_c.is_some() || ask.check_sl.is_some())
        && (ask.check_c.is_none() || empty(&ask.check_c))
        && (ask.check_sl.is_none() || empty(&ask.check_sl))
        && ask.current.is_none()
        && ask.search.is_none())
        || (ft && ask.check_c.is_none() && ask.current.is_none() && ask.check_sl.is_some());
    let pos_key = ask
        .check_c
        .as_ref()
        .or(ask.check_sl.as_ref())
        .filter(|_| !no_position)
        .or(ask.current.as_ref())
        .map(|(_, v)| v.clone())
        .or_else(|| ask.after.clone().filter(|_| scroll));
    if pos_key.is_some() && s.key_column.is_none() {
        return dlist_register_positioned(ex, cfg, &s, &t, &all, ask, size);
    }
    let cp_group = ask
        .check_cp_value
        .clone()
        .filter(|p| p != EMPTY_UUID)
        .filter(|_| s.with_parent);
    let parent: Option<String> = if !s.with_parent {
        None
    } else if ask.check_cp {
        cp_group.clone()
    } else if let Some(p) = &ask.parent {
        Some(p.clone()).filter(|p| p != EMPTY_UUID)
    } else if let Some(k) = &pos_key {
        all.iter()
            .find(|r| r.key.as_deref() == Some(k))
            .and_then(|r| r.parent.clone())
    } else {
        None
    };
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.with_parent || r.parent == parent)
        .collect();
    let (at, pos_found) = match &pos_key {
        Some(k) => match level.iter().position(|r| r.key.as_deref() == Some(k)) {
            Some(idx) if scroll => (idx + 1, true),
            Some(idx) => (idx, true),
            None if ask.search.is_some() || ft => (0, false),
            None if miss_from_end => (level.len().saturating_sub(size), false),
            None => {
                return Err(unobserved(
                    "dlist positioned on a row that is not in the list",
                ));
            }
        },
        None => (0, false),
    };
    let from_last = miss_from_end && pos_key.is_some() && !pos_found && !ft;
    if !ask.forward && !(ask.backward && pos_found) && !level.is_empty() {
        return Err(unread_direction());
    }
    let forward: Vec<&Row> = if from_last && ask.forward {
        level.iter().rev().take(size).copied().collect()
    } else if ask.forward && at < level.len() {
        level[at..].iter().take(size).copied().collect()
    } else {
        Vec::new()
    };
    let back_from = at.saturating_sub(size);
    let lil = ask.forward && at + forward.len() >= level.len();
    let fill_back = ask.forward && !ask.backward && ask.autopos && lil && at > 0 && !scroll;
    let backward: Vec<&Row> = if (ask.backward || fill_back) && !(ft && by_current) {
        level[back_from..at].to_vec()
    } else {
        Vec::new()
    };
    let doc_current = by_current && s.source.starts_with("Документ.");
    let doc_refresh =
        ask.refresh && !by_current && (s.source.starts_with("Документ.") || (ft && pos_found));
    let period_miss = miss_from_end && pos_key.is_some() && !pos_found && !ft;
    let search_miss = (ask.search.is_some() && !pos_found)
        || (ft && !pos_found && pos_key.is_some())
        || period_miss;
    let empty_back_fif =
        !search_miss && ask.backward && at == 0 && (pos_found || doc_current || doc_refresh);
    let in_group = pos_found
        && !no_position
        && !by_current
        && ask.auto_level
        && s.with_parent
        && parent.is_some()
        && ask.search.is_none()
        && (ask.check_c.is_some() || ask.check_sl.is_some());
    let mut chain: Vec<(Option<String>, &Row, bool)> = Vec::new();
    if in_group {
        let mut g = parent.clone();
        while let Some(k) = g {
            let row = all
                .iter()
                .find(|r| r.key.as_deref() == Some(k.as_str()))
                .ok_or_else(|| unobserved("an ancestor of the current row not in the list"))?;
            let last = ask.show_tree
                && all
                    .iter()
                    .rfind(|r| r.parent == row.parent)
                    .is_some_and(|r| r.key == row.key);
            chain.push((row.parent.clone(), row, last));
            g = row.parent.clone();
        }
    }
    let resp_level = if !s.with_parent {
        "-1"
    } else if ((by_current || in_group || (cp_group.is_some() && ask.auto_level))
        && parent.is_some())
        || (!by_current && ask.level >= 0)
    {
        parent_level(&all, parent.as_deref())?
    } else {
        "-1"
    };
    let lil = lil && !(doc_current && forward.len() > ask.page);
    let opened = if s.with_parent {
        opened_parts(&all, &ask.check_on, parent.as_deref(), ask.page)
    } else {
        Vec::new()
    };
    let p = Portion {
        backward_lil: false,
        lil,
        fif: ask.forward && at == 0 && (!by_current || doc_current || ask.backward),
        backward_fif: ((ask.backward || fill_back) && back_from == 0 && !backward.is_empty())
            || empty_back_fif
            || (doc_refresh && !search_miss && at == 0),
        forward,
        backward,
        backward_asked: !search_miss
            && ((ask.backward && !(ft && by_current)) || fill_back || (doc_refresh && at == 0)),
        level: resp_level,
        parent: parent.clone(),
        chain,
        opened,
    };
    let mut out = String::from(super::xml::PROLOG);
    open_response(&mut out, &s, p.level, !period_miss);
    write_portion(
        &mut out,
        ex,
        cfg,
        &s,
        &t,
        &p,
        ask.need_descr || fill_back || by_current || ask.show_tree || !ask.has_digest,
    )?;
    if !search_miss {
        if doc_refresh {
            for (tag, ty, val) in &ask.checks {
                if ft && !level.iter().any(|r| r.key.as_deref() == Some(val.as_str())) {
                    continue;
                }
                leaf(&mut out, tag, &[("xsi:type", ty)], val);
            }
        } else {
            for (tag, v) in [("checkSL", &ask.check_sl), ("checkC", &ask.check_c)] {
                if let Some((ty, val)) = v.as_ref().filter(|_| !no_position) {
                    leaf(&mut out, tag, &[("xsi:type", ty)], val);
                }
            }
        }
    }
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    write_sort_tuples(&mut out, ex, &s, &t, &l.open_filter, ask)?;
    out.push_str("</response>");
    Ok(out)
}

fn register_record_position(
    ex: &mut Execution,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    key_xml: &str,
) -> Result<Option<usize>, QueryError> {
    let doc_text = format!(
        "<k xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{key_xml}</k>"
    );
    let doc = xml_tree::parse(&doc_text)
        .map_err(|e| QueryError::Request(format!("dlist: the record key: {e}")))?;
    let dimensions = (t.object.children.iter())
        .filter(|c| c.tag == ChildTag::Dimension)
        .map(|c| c.name.as_str());
    let columns: Vec<(&str, &str)> = (s.fields.iter())
        .find_map(|f| match &f.cell {
            Cell::InfoKey { dims, .. } => Some(dims),
            _ => None,
        })
        .map(|dims| {
            dimensions
                .zip(dims.iter().map(|(c, _)| c.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let fields: Vec<(String, String)> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element())
        .map(|c| {
            let name = match c.tag_name().name() {
                "Period" => "Период",
                "Recorder" => "Регистратор",
                "LineNumber" => "НомерСтроки",
                other => (columns.iter())
                    .find(|(d, _)| *d == other)
                    .map_or(other, |(_, c)| *c),
            };
            (name.to_string(), c.text().unwrap_or("").trim().to_string())
        })
        .collect();
    if fields.is_empty() {
        let o = &t.object;
        let is =
            |prop: &str, value: &str| matches!(o.prop(prop), Some(MdValue::Text(t)) if t == value);
        let single = o.kind == MdKind::InformationRegister
            && !o.children.iter().any(|c| c.tag == ChildTag::Dimension)
            && is("InformationRegisterPeriodicity", "Nonperiodical")
            && !is("WriteMode", "RecorderSubordinate");
        if single && all.len() <= 1 {
            return Ok((!all.is_empty()).then_some(0));
        }
        return Err(unobserved(
            "dlist positioned on a record key without fields",
        ));
    }
    'rows: for (i, r) in all.iter().enumerate() {
        for (name, text) in &fields {
            let Some(v) = col(&r.cells, name) else {
                return Err(unobserved(format!(
                    "dlist positioned on a record key field {name} the list does not read"
                )));
            };
            if xml_text(ex, v)? != *text {
                continue 'rows;
            }
        }
        return Ok(Some(i));
    }
    Ok(None)
}

fn dlist_register_scrolled(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    ask: &ListAsk,
) -> Result<String, QueryError> {
    if !matches!(
        t.object.kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister | MdKind::AccountingRegister
    ) {
        return Err(unobserved(
            "dlist scrolled from a row of a list without its key",
        ));
    }
    let key = ask.after.as_deref().unwrap_or_default();
    let at = register_record_position(ex, s, t, all, key)?;
    if !ask.forward {
        let (at, found) = match at {
            Some(at) => (at, true),
            None => (all.len(), false),
        };
        let from = at.saturating_sub(portion_limit(ask.page));
        let rows: Vec<Row> = all[from..at].iter().rev().cloned().collect();
        return rows_before_answer(ex, cfg, s, t, &rows, found, ask);
    }
    let from = at.map_or(0, |i| i + 1);
    let forward: Vec<&Row> = all
        .iter()
        .skip(from)
        .take(portion_limit(ask.page))
        .collect();
    let p = Portion {
        backward_lil: false,
        lil: forward.len() < ask.page,
        fif: at.is_none(),
        backward_fif: false,
        forward,
        backward: Vec::new(),
        backward_asked: false,
        level: "-1",
        parent: None,
        chain: Vec::new(),
        opened: Vec::new(),
    };
    let mut out = String::from(super::xml::PROLOG);
    open_response(&mut out, s, p.level, true);
    write_portion(
        &mut out,
        ex,
        cfg,
        s,
        t,
        &p,
        ask.need_descr || !ask.has_digest,
    )?;
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn dlist_register_positioned(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    ask: &ListAsk,
    size: usize,
) -> Result<String, QueryError> {
    if !matches!(
        t.object.kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister | MdKind::AccountingRegister
    ) || !ask.forward
        || ask.after.is_some()
    {
        return Err(unobserved("dlist positioned on a record of a register"));
    }
    if ask.ftext.is_some() {
        let forward: Vec<&Row> = all.iter().take(portion_limit(ask.page)).collect();
        let p = Portion {
            backward_lil: false,
            lil: forward.len() < ask.page,
            fif: true,
            backward_fif: true,
            forward,
            backward: Vec::new(),
            backward_asked: true,
            level: "-1",
            parent: None,
            chain: Vec::new(),
            opened: Vec::new(),
        };
        let mut out = String::from(super::xml::PROLOG);
        open_response(&mut out, s, p.level, true);
        write_portion(
            &mut out,
            ex,
            cfg,
            s,
            t,
            &p,
            ask.need_descr || !ask.has_digest,
        )?;
        for (tag, ty, val) in &ask.checks {
            if register_record_position(ex, s, t, all, val)?.is_some() {
                open(&mut out, tag, &[("xsi:type", ty)], false);
                out.push_str(val);
                out.push_str(&format!("</{tag}>"));
            }
        }
        leaf(
            &mut out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</response>");
        return Ok(out);
    }
    let check = |tag: &str| {
        ask.checks
            .iter()
            .find(|(t, _, _)| t == tag)
            .map(|(_, _, v)| v)
    };
    let candidates = [
        check("checkC"),
        ask.current.as_ref().map(|(_, v)| v),
        check("checkFV"),
        check("checkLV"),
        check("checkSL"),
    ];
    let mut at = None;
    for key in candidates.into_iter().flatten() {
        if let Some(i) = register_record_position(ex, s, t, all, key)? {
            at = Some(i);
            break;
        }
    }
    let found = at.is_some();
    let period = !found && !ask.autopos;
    let from = if period {
        all.len().saturating_sub(size)
    } else {
        at.unwrap_or(0)
    };
    let forward: Vec<&Row> = if period {
        all.iter().rev().take(size).collect()
    } else {
        all.iter().skip(from).take(size).collect()
    };
    let backward: Vec<&Row> = if found && ask.backward {
        all[from.saturating_sub(size)..from].iter().collect()
    } else {
        Vec::new()
    };
    let p = Portion {
        backward_lil: false,
        lil: from + forward.len() >= all.len(),
        fif: from == 0,
        backward_fif: ask.backward && found && backward.len() == from,
        forward,
        backward,
        backward_asked: ask.backward && found,
        level: "-1",
        parent: None,
        chain: Vec::new(),
        opened: Vec::new(),
    };
    let mut out = String::from(super::xml::PROLOG);
    open_response(&mut out, s, p.level, !period);
    write_portion(
        &mut out,
        ex,
        cfg,
        s,
        t,
        &p,
        ask.need_descr || !ask.has_digest,
    )?;
    for (tag, v) in [("checkSL", &ask.check_sl), ("checkC", &ask.check_c)] {
        if let Some((ty, fields)) = v.as_ref().filter(|_| found) {
            open(&mut out, tag, &[("xsi:type", ty)], false);
            out.push_str(fields);
            out.push_str(&format!("</{tag}>"));
        }
    }
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn open_response(out: &mut String, s: &Shape, level: &str, not_found: bool) {
    let mut a: Vec<(&str, &str)> = vec![
        ("xmlns", "http://v8.1c.ru/8.2/mngsrv/ws"),
        (
            "xmlns:cfg",
            "http://v8.1c.ru/8.1/data/enterprise/current-config",
        ),
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core",
        ),
        (
            "xmlns:dcsset",
            "http://v8.1c.ru/8.1/data-composition-system/settings",
        ),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("xmlns:ent", "http://v8.1c.ru/8.1/data/enterprise"),
        ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
        ("xmlns:v8", "http://v8.1c.ru/8.1/data/core"),
        ("xmlns:xs", "http://www.w3.org/2001/XMLSchema"),
        ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
    ];
    let extra: Vec<(String, String)> = s
        .request_namespaces
        .iter()
        .filter(|(p, _)| {
            !a.iter()
                .any(|(n, _)| n.strip_prefix("xmlns:") == Some(p.as_str()))
        })
        .map(|(p, u)| (format!("xmlns:{p}"), u.clone()))
        .collect();
    for (n, u) in &extra {
        a.push((n.as_str(), u.as_str()));
    }
    a.sort_by(|x, y| x.0.cmp(y.0));
    a.push(("level", level));
    if s.source.starts_with("ПланСчетов.") || s.items_hierarchy() {
        a.push(("hierarhy", "true"));
    }
    if s.catalog || not_found {
        a.push(("notFound", "true"));
    }
    if s.group_parent.is_some() {
        a.push(("usedGroupLevels", "1"));
    }
    open(out, "response", &a, false);
}

fn manual_portion(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    ask: &ListAsk,
) -> Result<String, QueryError> {
    use keyless::Position;
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.with_parent || r.parent.as_deref().is_none_or(|p| p == EMPTY_UUID))
        .collect();
    let is = |r: &Row, key: &str| (r.key.as_deref()).is_some_and(|k| k.eq_ignore_ascii_case(key));
    let place = |key: &str| match level.iter().position(|r| is(r, key)) {
        Some(at) => Ok(Position::At(at)),
        None if all.iter().any(|r| is(r, key)) => Err(unobserved(
            "dlist of a list with a query of its own around a row in a folder of its tree",
        )),
        None => Ok(Position::Missing),
    };
    let current = (ask.after.as_deref()).or(ask.current.as_ref().map(|(_, v)| v.as_str()));
    let key = |c: &'_ Option<(String, String)>| {
        (c.as_ref().map(|(_, v)| v.clone())).filter(|v| v != EMPTY_UUID)
    };
    let checked = key(&ask.check_c).or_else(|| key(&ask.check_sl).filter(|_| !ask.forward));
    let checked = checked.as_deref();
    let at = (current.or(checked))
        .map(place)
        .transpose()?
        .unwrap_or(Position::None);
    let p = keyless::portion(
        level.len(),
        at,
        keyless::Reading {
            page: ask.page,
            size: portion_limit(ask.page),
            forward: ask.forward,
            backward: ask.backward || (current.is_none() && checked.is_some()),
            with: ask.include_current || current.is_none(),
            auto: ask.autopos || (ask.forward && current.is_none()),
        },
    );
    let rows = |places: &[usize]| places.iter().map(|i| level[*i]).collect::<Vec<&Row>>();
    let portion = Portion {
        backward_lil: p.backward_ends.1,
        forward: rows(&p.forward),
        backward: {
            let mut before = rows(p.backward.as_deref().unwrap_or_default());
            before.reverse();
            before
        },
        backward_asked: p.backward.is_some(),
        fif: p.forward_ends.0,
        lil: p.forward_ends.1,
        backward_fif: p.backward_ends.0,
        level: "-1",
        parent: None,
        chain: Vec::new(),
        opened: Vec::new(),
    };
    let mut out = String::from(super::xml::PROLOG);
    let mut root = String::new();
    open_response(&mut root, s, portion.level, p.not_found);
    if p.not_found {
        out.push_str(&root);
    } else {
        out.push_str(&root.replace(" notFound=\"true\"", ""));
    }
    let descr = descr_asked(s, ask) || !ask.has_digest;
    write_portion(&mut out, ex, cfg, s, t, &portion, descr)?;
    for (tag, ty, v) in &ask.checks {
        if all.iter().any(|r| is(r, v)) {
            leaf(&mut out, tag, &[("xsi:type", ty)], v);
        }
    }
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn dlist_manual(
    app: &Application,
    ex: &mut Execution,
    m: &ManualRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let form_text = super::descr::form_xml_text(cfg, m.form).unwrap_or_default();
    let attr = super::dlist::list_attr(&form_text, &m.attr);
    if super::dlist::keyless::is_keyless(&attr) {
        if super::dlist::keyless::nothing_open(ex, &attr)? {
            return Err(QueryError::Raised(keyless::no_table()));
        }
        let value = form
            .form
            .attribute(&m.attr)
            .ok_or_else(|| unobserved("dlist of a list without a main table without its value"))?;
        let stored = super::descr::stored_field_map(cfg, m.form, &m.attr)?;
        let source = super::dlist::keyless::source(ex, items, &form_text, &m.attr, stored, &value)?;
        return keyless::answer(app, ex, &source, &value, ask);
    }
    let group_from_start = ask.forward
        && !ask.backward
        && ask.level >= 0
        && ask.parent.as_deref().is_some_and(|p| p != EMPTY_UUID)
        && ask.after.is_none()
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && !ask.check_cp;
    let group_scroll = ask.forward
        && !ask.backward
        && ask.level >= 0
        && ask.parent.as_deref().is_some_and(|p| p != EMPTY_UUID)
        && ask.after.is_some()
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && !ask.check_cp
        && ask.search.is_none();
    let root_refresh = ask.forward
        && !ask.backward
        && ask.level == -1
        && ask.parent.is_none()
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && ask.check_cp_value.as_deref() == Some(EMPTY_UUID);
    let root_rows = ask.level == -1
        && ask.parent.as_deref().is_none_or(|p| p == EMPTY_UUID)
        && ask.check_on.is_empty()
        && !ask.check_cp
        && ask.sort_tuples.is_empty();
    if !group_from_start && !group_scroll && !root_refresh && !root_rows {
        return Err(unobserved(
            "dlist of a list with a query of its own (the opened folders, the rows of a group with rows to check)",
        ));
    }
    if ask.search.is_some() || ask.ftext.is_some() {
        return Err(unobserved(NO_SEARCH));
    }
    let value = form
        .form
        .attribute(&m.attr)
        .ok_or_else(|| unobserved("dlist of a list with a query of its own without its value"))?;
    let with_added = super::created::with_added_columns(form, items);
    let mut l = super::dlist::manual_list(ex, cfg, &with_added, &form_text, &m.attr, Some(&value))?;
    l.set_map(
        super::descr::stored_field_map(cfg, m.form, &m.attr)?,
        || Ok(super::dlist::manual_list(ex, cfg, items, &form_text, &m.attr, None)?.ids()),
    )?;
    if l.group_field.is_some() {
        return Err(unobserved(
            "dlist of a grouped dynamic list with a query of its own",
        ));
    }
    if group_scroll {
        if !l.table.hierarchical {
            return Err(unobserved(
                "dlist of a list with a query of its own over a catalog without folders with a group asked",
            ));
        }
        let (s, all) = manual_rows(app, ex, &l)?;
        let level: Vec<&Row> = all.iter().filter(|r| r.parent == ask.parent).collect();
        let key = ask.after.as_deref().unwrap_or_default();
        let at = level
            .iter()
            .position(|r| r.key.as_deref() == Some(key))
            .ok_or_else(|| {
                unobserved("dlist of a list with a query of its own after a row not in its group")
            })?;
        let size = ask.page.saturating_add(3);
        let forward: Vec<&Row> = level[at + 1..].iter().take(size).copied().collect();
        let p = Portion {
            backward_lil: false,
            lil: at + 1 + forward.len() >= level.len(),
            fif: false,
            backward_fif: false,
            forward,
            backward: Vec::new(),
            backward_asked: false,
            level: parent_level(&all, ask.parent.as_deref())?,
            parent: ask.parent.clone(),
            chain: Vec::new(),
            opened: Vec::new(),
        };
        let mut out = String::from(super::xml::PROLOG);
        open_response(&mut out, &s, p.level, false);
        write_portion(&mut out, ex, cfg, &s, &l.table, &p, descr_asked(&s, ask))?;
        leaf(
            &mut out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</response>");
        return Ok(out);
    }
    if group_from_start {
        if !l.table.hierarchical {
            return Err(unobserved(
                "dlist of a list with a query of its own over a catalog without folders with a group asked",
            ));
        }
        let (s, all) = manual_rows(app, ex, &l)?;
        let mut p = group_rows(&s, &all, ask.parent.clone(), ask.page.saturating_add(3));
        p.level = parent_level(&all, ask.parent.as_deref())?;
        let mut out = String::from(super::xml::PROLOG);
        open_response(&mut out, &s, p.level, false);
        write_portion(&mut out, ex, cfg, &s, &l.table, &p, descr_asked(&s, ask))?;
        leaf(
            &mut out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</response>");
        return Ok(out);
    }
    if root_refresh {
        if !l.table.hierarchical {
            return Err(unobserved(
                "dlist of a list with a query of its own over a catalog without folders refreshed at the root",
            ));
        }
        let (s, all) = manual_rows(app, ex, &l)?;
        let mut p = group_rows(&s, &all, None, ask.page.saturating_add(3));
        p.level = "-1";
        let mut out = String::from(super::xml::PROLOG);
        open_response(&mut out, &s, p.level, false);
        write_portion(&mut out, ex, cfg, &s, &l.table, &p, descr_asked(&s, ask))?;
        leaf(
            &mut out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</response>");
        return Ok(out);
    }
    if l.on_get.is_some() {
        return Err(unobserved(
            "dlist of a list with a query of its own and ПриПолученииДанныхНаСервере",
        ));
    }
    let (s, all) = manual_rows(app, ex, &l)?;
    if l.table.hierarchical && ask.source.is_some_and(|v| (v != 0) != s.with_parent) {
        return Err(unobserved(
            "dlist of a list with a query of its own in another view than that of its form",
        ));
    }
    manual_portion(ex, cfg, &s, &l.table, &all, ask)
}

fn group_rows<'r>(s: &Shape, all: &'r [Row], parent: Option<String>, size: usize) -> Portion<'r> {
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.hierarchical || r.parent == parent)
        .collect();
    let forward: Vec<&Row> = level.iter().take(size).copied().collect();
    Portion {
        backward_lil: false,
        lil: forward.len() >= level.len(),
        fif: true,
        backward_fif: false,
        forward,
        backward: Vec::new(),
        backward_asked: false,
        level: "0",
        parent,
        chain: Vec::new(),
        opened: Vec::new(),
    }
}

fn shape_manual(cfg: &Configuration, l: &super::dlist::ManualList) -> Result<Shape, QueryError> {
    let mut shape = shape_manual_whole(cfg, l)?;
    if !l.closed.is_empty() {
        let open = |f: &RowField| {
            f.service
                || !l
                    .closed
                    .has(Some(&f.en), f.column.as_deref().unwrap_or(&f.ru))
        };
        shape.fields.retain(open);
    }
    if owner_closed(&l.table)
        && let Some(at) = shape.part_attrs.iter().position(|(r, _)| *r == "owner")
    {
        let (_, column) = shape.part_attrs.remove(at);
        let of = |f: &RowField| f.ru == column || f.column.as_ref() == Some(&column);
        shape.fields.retain(|f| !of(f));
    }
    Ok(shape)
}

fn owner_closed(t: &MainTable) -> bool {
    t.closed.has(Some("Owner"), "Владелец")
}

fn shape_manual_whole(
    cfg: &Configuration,
    l: &super::dlist::ManualList,
) -> Result<Shape, QueryError> {
    let key = l.table.key_type.clone();
    let col_type = |c: &str| {
        l.columns
            .iter()
            .find(|(n, _)| n == c)
            .map(|(_, t)| t)
            .ok_or_else(|| unobserved(format!("the type of the column {c} of a dynamic list")))
    };
    let ids: Vec<u32> = l.ids().into_iter().map(|(_, id)| id).collect();
    let id_of = |c: &str| -> u32 {
        l.shown
            .iter()
            .position(|x| x == c)
            .and_then(|i| ids.get(i).copied())
            .unwrap_or(0)
    };
    let always_id = |k: usize| ids.get(l.shown.len() + k).copied().unwrap_or(0);
    let after_used = l
        .used_fields()
        .iter()
        .map(|(_, id)| *id)
        .chain(ids.iter().copied())
        .max()
        .unwrap_or(0)
        + 1;
    let ref_cell = || Cell::Ref { clsid: key.clone() };
    if l.by_column.is_some() {
        return shape_by_column(cfg, l, &id_of, after_used);
    }
    if l.aliased && !l.table.hierarchical {
        let ref_shown = l.shown.iter().any(|c| c == "Ссылка");
        let mut fields = vec![
            RowField {
                id: if ref_shown { id_of("Ссылка") } else { 0 },
                en: "Ссылка".to_string(),
                ru: "Ссылка".to_string(),
                pattern: ref_pattern(&key)?,
                service: !ref_shown,
                column: Some("Ссылка".to_string()),
                cell: ref_cell(),
            },
            service(
                "ПометкаУдаления",
                "ПометкаУдаления",
                simple(CODE_BOOL),
                Some("ПометкаУдаления"),
                Cell::Bool,
            ),
        ];
        let mut rest: Vec<(&str, u32)> = vec![(l.description.as_str(), id_of(&l.description))];
        let mut others: Vec<&str> = l
            .shown
            .iter()
            .map(String::as_str)
            .filter(|c| *c != "Ссылка" && *c != l.description && !l.hidden.iter().any(|h| h == c))
            .collect();
        others.sort_by_key(|n| bsl_prim::fold_name(n).replace('ё', "е"));
        rest.extend(others.into_iter().map(|c| (c, id_of(c))));
        let mut always: Vec<(&str, u32)> = l
            .always
            .iter()
            .enumerate()
            .map(|(k, c)| (c.as_str(), always_id(k)))
            .filter(|(c, _)| *c != "Ссылка" && *c != l.description)
            .collect();
        always.sort_by_key(|(_, id)| *id);
        rest.extend(always);
        for (c, id) in rest {
            let td = col_type(c)?;
            fields.push(RowField {
                id,
                en: c.to_string(),
                ru: c.to_string(),
                pattern: pattern_of_type(cfg, td)?,
                service: false,
                column: Some(c.to_string()),
                cell: cell_of_type(cfg, td)?,
            });
        }
        if l.picture {
            fields.push(service(
                "StandardRowPicture",
                "СтандартнаяКартинкаСтроки",
                simple(CODE_NUM),
                None,
                Cell::Picture,
            ));
        }
        for (id, f) in (after_used..).zip(fields.iter_mut().filter(|f| f.service)) {
            f.id = id;
        }
        let select = fields
            .iter()
            .filter_map(|f| f.column.clone().map(|c| (c.clone(), c)))
            .collect();
        let mut part_attrs = vec![("key", "Ссылка".to_string())];
        if l.picture {
            part_attrs.push(("image", "StandardRowPicture".to_string()));
        }
        part_attrs.push(("marked", "ПометкаУдаления".to_string()));
        return Ok(Shape {
            user_filter: Vec::new(),
            compared: String::new(),
            data_params: Vec::new(),
            tables: Vec::new(),
            fields,
            part_attrs,
            period: None,
            period_col: None,
            request_namespaces: Vec::new(),
            key_column: Some("Ссылка".to_string()),
            hierarchical: false,
            with_parent: false,
            catalog: true,
            select,
            from: String::new(),
            source: String::new(),
            order: String::new(),
            from_end: false,
            by_page: false,
            picture: l.picture,
            pictures: pictures_catalog_items(),
            normalize_keys: false,
            main_field: if l.main_field_selected {
                l.order.clone()
            } else {
                String::new()
            },
            manual: true,
            own_columns: l.own.clone(),
            unseen: Vec::new(),
            appearance: Vec::new(),
            cas: Default::default(),
            doc_pictures: Default::default(),
            doc_picture_base: 0,
            accum_pictures: Default::default(),
            accum_balance: false,
            info_subordinate: false,
            info_pictures: Default::default(),
            coa_pictures: Default::default(),
            accnt_pictures: Default::default(),
            accnt_corr: false,
            task_pictures: Default::default(),
            process_pictures: Default::default(),
            executed_col: "Выполнена".to_string(),
            state_cols: process_state(),
            journal_doc_clsids: Vec::new(),
            journal_unpostable_clsids: Vec::new(),
            posted_col: "Проведен".to_string(),
            marked_col: "ПометкаУдаления".to_string(),
            active_col: "Активность".to_string(),
            expense_col: "ВидДвижения".to_string(),
            own_allowed: false,
            predefined_picture: false,
            group_parent: None,
            unpostable: false,
            on_get: None,
            char_appearance: false,
            chars: Vec::new(),
            char_values: Default::default(),
            char_read: Default::default(),
            char_cas: Default::default(),
        });
    }
    if !l.table.hierarchical {
        let ref_shown = l.std_shown.iter().any(|(c, _, _)| c == "Ссылка");
        let ref_field = if ref_shown {
            RowField {
                id: id_of("Ссылка"),
                en: "Ref".to_string(),
                ru: "Ссылка".to_string(),
                pattern: ref_pattern(&key)?,
                service: false,
                column: Some("Ссылка".to_string()),
                cell: ref_cell(),
            }
        } else {
            service(
                "Ref",
                "Ссылка",
                ref_pattern(&key)?,
                Some("Ссылка"),
                ref_cell(),
            )
        };
        let mut fields = vec![
            ref_field,
            service(
                "DeletionMark",
                "ПометкаУдаления",
                simple(CODE_BOOL),
                Some("ПометкаУдаления"),
                Cell::Bool,
            ),
        ];
        if let (Some(col), true, true) = (&l.owner, l.owner_column, l.implicit_named) {
            if !l.shown.iter().any(|c| c == col) {
                return Err(unobserved(format!(
                    "the rows of a list whose column of the owner {col} no item shows"
                )));
            }
            let td = col_type(col)?;
            fields.push(RowField {
                id: id_of(col),
                en: col.clone(),
                ru: col.clone(),
                pattern: pattern_of_type(cfg, td)?,
                service: false,
                column: Some(col.clone()),
                cell: cell_of_type(cfg, td)?,
            });
        } else if l.owner.is_some() {
            let owners = owner_clsids(cfg, l.table.object)?;
            let mut owner = service(
                "Owner",
                "Владелец",
                owners
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?,
                Some("Владелец"),
                Cell::AnyRef { clsids: owners },
            );
            if l.shown.iter().any(|c| c == "Владелец") {
                owner.id = id_of("Владелец");
                owner.service = false;
            }
            fields.push(owner);
        }
        let td = col_type(&l.description)?;
        let (desc_en, desc_ru) = if l.implicit_named {
            (l.description.clone(), l.description.clone())
        } else {
            ("Description".to_string(), "Наименование".to_string())
        };
        fields.push(RowField {
            id: id_of(&l.description),
            en: desc_en,
            ru: desc_ru,
            pattern: pattern_of_type(cfg, td)?,
            service: false,
            column: Some(l.description.clone()),
            cell: cell_of_type(cfg, td)?,
        });
        let mut rest: Vec<(&str, u32)> = l
            .shown
            .iter()
            .filter(|c| {
                **c != l.description
                    && !(ref_shown && *c == "Ссылка")
                    && l.owner.as_ref() != Some(*c)
            })
            .map(|c| (c.as_str(), id_of(c)))
            .collect();
        for (k, c) in l.always.iter().enumerate() {
            rest.push((c, always_id(k)));
        }
        let name_of = |c: &str| {
            let std = l.std_shown.iter().find(|(x, _, _)| x == c);
            std.map_or_else(|| c.to_string(), |(_, en, _)| en.to_string())
        };
        rest.sort_by_key(|(n, _)| bsl_prim::fold_name(&name_of(n)).replace('ё', "е"));
        for (c, id) in rest {
            let td = col_type(c)?;
            let en = l
                .std_shown
                .iter()
                .find(|(x, _, _)| x == c)
                .map_or(c, |(_, en, _)| en);
            fields.push(RowField {
                id,
                en: en.to_string(),
                ru: c.to_string(),
                pattern: pattern_of_type(cfg, td)?,
                service: false,
                column: Some(c.to_string()),
                cell: cell_of_type(cfg, td)?,
            });
        }
        if l.picture {
            fields.push(service(
                "StandardRowPicture",
                "СтандартнаяКартинкаСтроки",
                simple(CODE_NUM),
                None,
                Cell::Picture,
            ));
        }
        for (id, f) in (after_used..).zip(fields.iter_mut().filter(|f| f.service)) {
            f.id = id;
        }
        let select = fields
            .iter()
            .filter_map(|f| f.column.clone().map(|c| (c.clone(), c)))
            .collect();
        let mut part_attrs = vec![("key", "Ссылка".to_string())];
        if let Some(col) = &l.owner {
            part_attrs.push(("owner", col.clone()));
        }
        if l.picture {
            part_attrs.push(("image", "StandardRowPicture".to_string()));
        }
        part_attrs.push(("marked", "ПометкаУдаления".to_string()));
        return Ok(Shape {
            user_filter: Vec::new(),
            compared: String::new(),
            data_params: Vec::new(),
            tables: Vec::new(),
            fields,
            part_attrs,
            period: None,
            period_col: None,
            request_namespaces: Vec::new(),
            key_column: Some("Ссылка".to_string()),
            hierarchical: false,
            with_parent: false,
            catalog: true,
            select,
            from: String::new(),
            source: String::new(),
            order: String::new(),
            from_end: false,
            by_page: false,
            picture: l.picture,
            pictures: pictures_catalog_items(),
            normalize_keys: false,
            main_field: if l.main_field_selected {
                l.order.clone()
            } else {
                String::new()
            },
            manual: true,
            own_columns: l.own.clone(),
            unseen: Vec::new(),
            appearance: Vec::new(),
            cas: Default::default(),
            doc_pictures: Default::default(),
            doc_picture_base: 0,
            accum_pictures: Default::default(),
            accum_balance: false,
            info_subordinate: false,
            info_pictures: Default::default(),
            coa_pictures: Default::default(),
            accnt_pictures: Default::default(),
            accnt_corr: false,
            task_pictures: Default::default(),
            process_pictures: Default::default(),
            executed_col: "Выполнена".to_string(),
            state_cols: process_state(),
            journal_doc_clsids: Vec::new(),
            journal_unpostable_clsids: Vec::new(),
            posted_col: "Проведен".to_string(),
            marked_col: "ПометкаУдаления".to_string(),
            active_col: "Активность".to_string(),
            expense_col: "ВидДвижения".to_string(),
            own_allowed: false,
            predefined_picture: false,
            group_parent: None,
            unpostable: false,
            on_get: None,
            char_appearance: false,
            chars: Vec::new(),
            char_values: Default::default(),
            char_read: Default::default(),
            char_cas: Default::default(),
        });
    }
    let mut fields = Vec::new();
    let std_of = |c: &str| {
        l.std_shown
            .iter()
            .find(|(x, _, _)| x == c)
            .map(|(_, en, ru)| (*en, *ru))
            .or_else(|| l.std_selected.iter().find(|(_, ru)| *ru == c).copied())
    };
    if l.ref_selected {
        let shown = l.shown.iter().any(|x| x == "Ссылка");
        let (ref_en, ref_ru) = std_of("Ссылка").unwrap_or(
            if !l.aliased && l.service_selected.contains(&"Ссылка") {
                ("Ref", "Ссылка")
            } else {
                ("Ссылка", "Ссылка")
            },
        );
        let mut f = service(
            ref_en,
            ref_ru,
            ref_pattern(&key)?,
            Some("Ссылка"),
            ref_cell(),
        );
        if shown {
            f.service = false;
            f.id = id_of("Ссылка");
        } else if !l.aliased
            && let Some(k) = l.always.iter().position(|c| c == "Ref")
        {
            f.service = false;
            f.id = always_id(k);
        }
        fields.push(f);
    } else {
        fields.push(service(
            "Ref",
            "Ссылка",
            ref_pattern(&key)?,
            Some("Ссылка"),
            ref_cell(),
        ));
    }
    let std_name = |en: &'static str, ru: &'static str| if l.aliased { ru } else { en };
    let mut mark = service(
        std_name("DeletionMark", "ПометкаУдаления"),
        "ПометкаУдаления",
        simple(CODE_BOOL),
        Some("ПометкаУдаления"),
        Cell::Bool,
    );
    if let Some(k) = l.always.iter().position(|f| f == "DeletionMark") {
        mark.service = false;
        mark.id = always_id(k);
    }
    fields.push(mark);
    let mut parent = service(
        std_name("Parent", "Родитель"),
        "Родитель",
        ref_pattern(&key)?,
        Some("Родитель"),
        ref_cell(),
    );
    if !l.aliased
        && let Some(k) = l.always.iter().position(|f| f == "Parent")
    {
        parent.service = false;
        parent.id = always_id(k);
    }
    if !l.list_view || !parent.service {
        fields.push(parent);
    }
    let mut folder = service(
        std_name("IsFolder", "ЭтоГруппа"),
        "ЭтоГруппа",
        simple(CODE_BOOL),
        Some("ЭтоГруппа"),
        Cell::Bool,
    );
    if let Some(k) = l.always.iter().position(|f| f == "IsFolder") {
        folder.service = false;
        folder.id = always_id(k);
    }
    if l.aliased
        && let Some((_, id)) = l.used_fields().iter().find(|(n, _)| n == "ЭтоГруппа")
    {
        folder.service = false;
        folder.id = *id;
    }
    if !l.items_hierarchy {
        fields.push(folder);
    }
    let mut rest: Vec<&str> = l
        .shown
        .iter()
        .map(String::as_str)
        .filter(|c| *c != "Ссылка" && *c != l.description)
        .filter(|c| !(l.folder_selected && !l.items_hierarchy && *c == "ЭтоГруппа"))
        .filter(|c| !l.hidden.iter().any(|h| h == c))
        .collect();
    if let Some(pf) = l.picture_field.as_deref()
        && l.aliased
        && !rest.contains(&pf)
        && l.names.iter().any(|n| n == pf)
    {
        rest.push(pf);
    }
    rest.sort_by_key(|n| bsl_prim::fold_name(n).replace('ё', "е"));
    let description_always = (!l.aliased && !l.shown.contains(&l.description))
        .then(|| l.always.iter().position(|f| f == "Description"))
        .flatten();
    let mut ids_of: Vec<(&str, u32)> = Vec::new();
    if l.shown.contains(&l.description) {
        ids_of.push((&l.description, id_of(&l.description)));
    } else if let Some(k) = description_always {
        ids_of.push((&l.description, always_id(k)));
    }
    let used_ids = l.ids();
    let id_any = |c: &str| -> u32 {
        let own = id_of(c);
        if own != 0 {
            return own;
        }
        used_ids
            .iter()
            .find(|(n, _)| n == c)
            .map_or(0, |(_, id)| *id)
    };
    ids_of.extend(rest.into_iter().map(|c| (c, id_any(c))));
    let mut always: Vec<(&str, u32)> = Vec::new();
    for (k, c) in l.always.iter().enumerate() {
        let column = l.aliased
            || (!matches!(
                c.as_str(),
                "Ref"
                    | "DeletionMark"
                    | "IsFolder"
                    | "Parent"
                    | "Predefined"
                    | "Description"
                    | "Code"
            ) && !l.shown.contains(c));
        let role =
            *c == l.description || super::dlist::MANUAL_SERVICE.iter().any(|(_, ru)| ru == c);
        let hidden = l.shown.contains(c) && l.hidden.contains(c) && !role;
        if hidden && !l.aliased {
            always.push((c.as_str(), id_of(c)));
        } else if column {
            always.push((c.as_str(), always_id(k)));
        }
    }
    always.extend(l.always_hidden.iter().map(|c| (c.as_str(), id_of(c))));
    always.sort_by_key(|(n, _)| bsl_prim::fold_name(n).replace('ё', "е"));
    ids_of.extend(always);
    for (c, id) in ids_of {
        let td = col_type(c)?;
        let (en, ru) = std_of(c).unwrap_or((c, c));
        fields.push(RowField {
            id,
            en: en.to_string(),
            ru: ru.to_string(),
            pattern: pattern_of_type(cfg, td)?,
            service: false,
            column: Some(c.to_string()),
            cell: cell_of_type(cfg, td)?,
        });
    }
    if !l.aliased
        && let Some(k) = l.always.iter().position(|f| f == "Predefined")
    {
        fields.push(RowField {
            id: always_id(k),
            en: "Predefined".to_string(),
            ru: "Предопределенный".to_string(),
            pattern: simple(CODE_BOOL),
            service: false,
            column: Some("Предопределенный".to_string()),
            cell: Cell::Bool,
        });
    }
    if l.picture {
        fields.push(service(
            "StandardRowPicture",
            "СтандартнаяКартинкаСтроки",
            simple(CODE_NUM),
            None,
            Cell::Picture,
        ));
    }
    for (id, f) in (after_used..).zip(fields.iter_mut().filter(|f| f.service)) {
        f.id = id;
    }
    if !l.code_appearance.is_empty() {
        let mut next = fields.iter().map(|f| f.id).max().unwrap_or(0) + 1;
        let mut with = Vec::with_capacity(fields.len() * 2);
        for f in fields.drain(..) {
            let column = f
                .column
                .clone()
                .filter(|c| !f.service && c != "Ссылка")
                .filter(|c| {
                    (l.shown.contains(c) && !l.hidden.contains(c))
                        || l.picture_field.as_deref() == Some(c.as_str())
                });
            let (en, ru) = (f.en.clone(), f.ru.clone());
            with.push(f);
            if let Some(column) = column {
                let mut a = service(
                    &format!("{en}CellAppearance"),
                    &format!("{ru}ОформлениеЯчейки"),
                    simple(CODE_NUM),
                    None,
                    Cell::Appearance { column },
                );
                a.id = next;
                next += 1;
                with.push(a);
            }
        }
        fields = with;
    }
    let mut select: Vec<(String, String)> = Vec::new();
    for f in &fields {
        if let Some(c) = &f.column {
            select.push((c.clone(), c.clone()));
        }
    }
    let mut part_attrs = vec![("key", "Ссылка".to_string())];
    if !l.items_hierarchy {
        part_attrs.push(("folder", "ЭтоГруппа".to_string()));
    }
    if !l.list_view {
        part_attrs.push(("parent", "Родитель".to_string()));
    }
    if l.picture {
        part_attrs.push(("image", "StandardRowPicture".to_string()));
    }
    part_attrs.push(("marked", "ПометкаУдаления".to_string()));
    Ok(Shape {
        user_filter: Vec::new(),
        compared: String::new(),
        data_params: Vec::new(),
        tables: Vec::new(),
        fields,
        part_attrs,
        period: None,
        period_col: None,
        request_namespaces: Vec::new(),
        key_column: Some("Ссылка".to_string()),
        hierarchical: true,
        with_parent: !l.list_view,
        catalog: true,
        select,
        from: String::new(),
        source: String::new(),
        order: String::new(),
        from_end: false,
        by_page: false,
        picture: l.picture,
        pictures: pictures_catalog(),
        normalize_keys: false,
        main_field: if l.main_field_selected {
            l.order.clone()
        } else {
            String::new()
        },
        manual: true,
        own_columns: l.own.clone(),
        unseen: l
            .always
            .iter()
            .filter(|c| !l.shown.contains(c))
            .chain(&l.hidden)
            .cloned()
            .chain(["ЭтоГруппа".to_string()])
            .collect(),
        appearance: l.code_appearance.clone(),
        cas: Default::default(),
        doc_pictures: Default::default(),
        doc_picture_base: 0,
        accum_pictures: Default::default(),
        accum_balance: false,
        info_subordinate: false,
        info_pictures: Default::default(),
        coa_pictures: Default::default(),
        accnt_pictures: Default::default(),
        accnt_corr: false,
        task_pictures: Default::default(),
        process_pictures: Default::default(),
        executed_col: "Выполнена".to_string(),
        state_cols: process_state(),
        journal_doc_clsids: Vec::new(),
        journal_unpostable_clsids: Vec::new(),
        posted_col: "Проведен".to_string(),
        marked_col: "ПометкаУдаления".to_string(),
        active_col: "Активность".to_string(),
        expense_col: "ВидДвижения".to_string(),
        own_allowed: false,
        predefined_picture: !l.aliased && l.service_selected.contains(&"Предопределенный"),
        group_parent: None,
        unpostable: false,
        on_get: None,
        char_appearance: false,
        chars: Vec::new(),
        char_values: Default::default(),
        char_read: Default::default(),
        char_cas: Default::default(),
    })
}

fn shape_by_column(
    cfg: &Configuration,
    l: &super::dlist::ManualList,
    id_of: &dyn Fn(&str) -> u32,
    after_used: u32,
) -> Result<Shape, QueryError> {
    let key = l.table.key_type.clone();
    let seen = |c: &str| l.shown.iter().any(|x| x == c) && !l.hidden.iter().any(|h| h == c);
    let pair = |c: &str| {
        (l.by_column.iter().flatten())
            .find(|(column, ..)| column == c)
            .map(|(_, en, ru)| (*en, *ru))
    };
    if !l.always.is_empty() || !l.code_appearance.is_empty() {
        return Err(unobserved(
            "a dynamic list whose query does not select the description of its catalog with fields used always or with \
             a conditional appearance",
        ));
    }
    let ref_cell = || Cell::Ref { clsid: key.clone() };
    let folders = l.table.hierarchical;
    let owners = if l.owned() {
        owner_clsids(cfg, l.table.object)?
    } else {
        Vec::new()
    };
    let mut fields = Vec::new();
    let mut part_attrs = Vec::new();
    let mut taken = Vec::new();
    for (role, en, ru, pattern, cell, has) in [
        ("key", "Ref", "Ссылка", ref_pattern(&key)?, ref_cell(), true),
        (
            "marked",
            "DeletionMark",
            "ПометкаУдаления",
            simple(CODE_BOOL),
            Cell::Bool,
            true,
        ),
        (
            "owner",
            "Owner",
            "Владелец",
            owners
                .iter()
                .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                .collect::<Result<_, QueryError>>()?,
            Cell::AnyRef {
                clsids: owners.clone(),
            },
            l.owned(),
        ),
        (
            "parent",
            "Parent",
            "Родитель",
            ref_pattern(&key)?,
            ref_cell(),
            folders && !l.list_view,
        ),
        (
            "folder",
            "IsFolder",
            "ЭтоГруппа",
            simple(CODE_BOOL),
            Cell::Bool,
            folders && !l.items_hierarchy,
        ),
    ] {
        if !has {
            continue;
        }
        let (column, named) = l.service_column(ru);
        let (en, ru) = if named {
            (column.clone(), column.clone())
        } else {
            (en.to_string(), ru.to_string())
        };
        part_attrs.push((role, ru.clone()));
        let mut f = service(&en, &ru, pattern, Some(&column), cell);
        if seen(&column) {
            f.service = false;
            f.id = id_of(&column);
        }
        taken.push(column);
        fields.push(f);
    }
    if l.picture {
        part_attrs.push(("image", "StandardRowPicture".to_string()));
    }
    let place = |role: &str| {
        ["key", "owner", "folder", "parent", "image", "marked"]
            .iter()
            .position(|r| *r == role)
    };
    part_attrs.sort_by_key(|(role, _)| place(role));
    let described = !l.description.is_empty() && seen(&l.description);
    let mut rest: Vec<&str> = (l.shown.iter().map(String::as_str))
        .filter(|c| seen(c) && !taken.iter().any(|t| t == c) && !(described && *c == l.description))
        .collect();
    rest.sort_by_key(|n| bsl_prim::fold_name(n).replace('ё', "е"));
    if described {
        rest.insert(0, &l.description);
    }
    for c in rest {
        let td = (l.columns.iter().find(|(n, _)| n == c))
            .map(|(_, t)| t)
            .ok_or_else(|| unobserved(format!("the type of the column {c} of a dynamic list")))?;
        let (en, ru) = pair(c).unwrap_or((c, c));
        fields.push(RowField {
            id: id_of(c),
            en: en.to_string(),
            ru: ru.to_string(),
            pattern: pattern_of_type(cfg, td)?,
            service: false,
            column: Some(c.to_string()),
            cell: cell_of_type(cfg, td)?,
        });
    }
    if l.picture {
        fields.push(service(
            "StandardRowPicture",
            "СтандартнаяКартинкаСтроки",
            simple(CODE_NUM),
            None,
            Cell::Picture,
        ));
    }
    for (id, f) in (after_used..).zip(fields.iter_mut().filter(|f| f.service)) {
        f.id = id;
    }
    let select = (fields.iter())
        .filter_map(|f| f.column.clone().map(|c| (c.clone(), c)))
        .collect();
    let (key_column, _) = l.service_column("Ссылка");
    let (marked_col, _) = l.service_column("ПометкаУдаления");
    Ok(Shape {
        user_filter: Vec::new(),
        compared: String::new(),
        data_params: Vec::new(),
        tables: Vec::new(),
        fields,
        part_attrs,
        period: None,
        period_col: None,
        request_namespaces: Vec::new(),
        key_column: Some(key_column),
        hierarchical: folders,
        with_parent: folders && !l.list_view,
        catalog: true,
        select,
        from: String::new(),
        source: String::new(),
        order: String::new(),
        from_end: false,
        by_page: false,
        picture: l.picture,
        pictures: if folders {
            pictures_catalog()
        } else {
            pictures_catalog_items()
        },
        normalize_keys: false,
        main_field: if described {
            l.description.clone()
        } else {
            String::new()
        },
        manual: true,
        own_columns: l.own.clone(),
        unseen: Vec::new(),
        appearance: Vec::new(),
        cas: Default::default(),
        doc_pictures: Default::default(),
        doc_picture_base: 0,
        accum_pictures: Default::default(),
        accum_balance: false,
        info_subordinate: false,
        info_pictures: Default::default(),
        coa_pictures: Default::default(),
        accnt_pictures: Default::default(),
        accnt_corr: false,
        task_pictures: Default::default(),
        process_pictures: Default::default(),
        executed_col: "Выполнена".to_string(),
        state_cols: process_state(),
        journal_doc_clsids: Vec::new(),
        journal_unpostable_clsids: Vec::new(),
        posted_col: "Проведен".to_string(),
        marked_col,
        active_col: "Активность".to_string(),
        expense_col: "ВидДвижения".to_string(),
        own_allowed: false,
        predefined_picture: false,
        group_parent: None,
        unpostable: false,
        on_get: None,
        char_appearance: false,
        chars: Vec::new(),
        char_values: Default::default(),
        char_read: Default::default(),
        char_cas: Default::default(),
    })
}

pub(crate) fn write_dsfd_manual(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &super::dlist::ManualList,
    table: i32,
    current: Option<&str>,
    on_get: Option<Rc<OnGet>>,
) -> Result<Option<String>, QueryError> {
    appobj::present::forget_texts(ex);
    if let Some(group_col) = &l.group_field {
        if l.on_get.is_some() {
            return Err(unobserved(
                "the event OnGetDataAtServer of a table of a grouped dynamic list",
            ));
        }
        if current.is_some() {
            return Err(unobserved("a grouped dynamic list opened on a current row"));
        }
        return write_dsfd_manual_grouped(out, app, ex, l, group_col, table);
    }
    if l.tree_no_expand {
        write_dsfd_tree_empty(out, table);
        return Ok(None);
    }
    let cfg: &Configuration = &app.model().config;
    let (mut s, all) = manual_rows(app, ex, l)?;
    if l.on_get.is_some() && on_get.is_none() {
        return Err(unobserved(
            "the event OnGetDataAtServer of a table of a dynamic list outside the opening of its form",
        ));
    }
    s.on_get = on_get;
    first_portion(out, ex, cfg, &s, &l.table, &all, table, current)
}

fn write_dsfd_manual_grouped(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &super::dlist::ManualList,
    group_col: &str,
    table: i32,
) -> Result<Option<String>, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let td = l
        .columns
        .iter()
        .find(|(n, _)| n == group_col)
        .map(|(_, t)| t)
        .ok_or_else(|| {
            unobserved(format!(
                "the type of the grouping column {group_col} of a dynamic list"
            ))
        })?;
    if !matches!(cell_of_type(cfg, td)?, Cell::Str) {
        return Err(unobserved(format!(
            "a grouped dynamic list grouped by a non-string field {group_col}"
        )));
    }
    let pattern = pattern_of_type(cfg, td)?;
    let used_ids: Vec<u32> = l.ids().into_iter().map(|(_, id)| id).collect();
    let mut next_id = l
        .used_fields()
        .iter()
        .map(|(_, id)| *id)
        .chain(used_ids.iter().copied())
        .max()
        .unwrap_or(0)
        + 1;
    let mut alloc = || {
        let id = next_id;
        next_id += 1;
        id
    };
    let group_id = l
        .shown
        .iter()
        .position(|x| x == group_col)
        .and_then(|i| used_ids.get(i).copied())
        .unwrap_or_else(&mut alloc);
    let mut fields = vec![
        RowField {
            id: alloc(),
            en: "RowGroup".into(),
            ru: "ГруппировкаСтроки".into(),
            pattern: ref_pattern(CLSID_ROW_GROUP)?,
            service: false,
            column: None,
            cell: Cell::Str,
        },
        RowField {
            id: alloc(),
            en: "ParentRowGrouping".into(),
            ru: "РодительскаяГруппировкаСтроки".into(),
            pattern: Vec::new(),
            service: false,
            column: None,
            cell: Cell::Str,
        },
        RowField {
            id: group_id,
            en: group_col.into(),
            ru: group_col.into(),
            pattern,
            service: false,
            column: Some(group_col.into()),
            cell: Cell::Str,
        },
    ];
    if l.picture {
        fields.push(RowField {
            id: alloc(),
            en: "StandardRowPicture".into(),
            ru: "СтандартнаяКартинкаСтроки".into(),
            pattern: simple(CODE_NUM),
            service: true,
            column: None,
            cell: Cell::Picture,
        });
    }
    let result = super::dlist::run_list_query(ex, &super::dlist::rows_query(l), &l.values)?;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let tbl = ex
        .call_method(&result, "Выгрузить", &mut [], true)
        .map_err(code)?;
    let n = match ex
        .call_method(&tbl, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut groups: Vec<String> = Vec::new();
    for i in 0..n {
        let row = ex
            .call_method(
                &tbl,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let val = match ex.get_member(&row, group_col).map_err(code)? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        if !groups.contains(&val) {
            groups.push(val);
        }
    }
    groups.sort_by_key(|s| bsl_prim::fold_name(s).replace('ё', "е"));
    let lil = groups.len() <= FIRST_PORTION;
    let shown_groups: Vec<&str> = groups
        .iter()
        .take(FIRST_PORTION)
        .map(String::as_str)
        .collect();
    let shape = Shape {
        user_filter: Vec::new(),
        compared: String::new(),
        data_params: Vec::new(),
        tables: Vec::new(),
        fields,
        part_attrs: Vec::new(),
        period: None,
        period_col: None,
        request_namespaces: Vec::new(),
        key_column: None,
        hierarchical: false,
        with_parent: false,
        catalog: true,
        select: Vec::new(),
        from: String::new(),
        source: String::new(),
        order: String::new(),
        from_end: false,
        by_page: false,
        picture: l.picture,
        pictures: pictures_grouped(),
        normalize_keys: true,
        main_field: String::new(),
        manual: true,
        own_columns: Vec::new(),
        unseen: Vec::new(),
        appearance: Vec::new(),
        cas: Default::default(),
        doc_pictures: Default::default(),
        doc_picture_base: 0,
        accum_pictures: Default::default(),
        accum_balance: false,
        info_subordinate: false,
        info_pictures: Default::default(),
        coa_pictures: Default::default(),
        accnt_pictures: Default::default(),
        accnt_corr: false,
        task_pictures: Default::default(),
        process_pictures: Default::default(),
        executed_col: "Выполнена".to_string(),
        state_cols: process_state(),
        journal_doc_clsids: Vec::new(),
        journal_unpostable_clsids: Vec::new(),
        posted_col: "Проведен".to_string(),
        marked_col: "ПометкаУдаления".to_string(),
        active_col: "Активность".to_string(),
        expense_col: "ВидДвижения".to_string(),
        own_allowed: false,
        predefined_picture: false,
        group_parent: None,
        unpostable: false,
        on_get: None,
        char_appearance: false,
        chars: Vec::new(),
        char_values: Default::default(),
        char_read: Default::default(),
        char_cas: Default::default(),
    };
    let id = table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    open(
        out,
        "answer",
        &[
            (
                "xmlns:dl",
                "http://v8.1c.ru/8.2/managed-application/dynamic-list",
            ),
            ("level", "-1"),
            ("notFound", "true"),
            ("usedGroupLevels", "1"),
        ],
        false,
    );
    let mut fa: Vec<(&str, &str)> = vec![("fif", "true")];
    if lil {
        fa.push(("lil", "true"));
    }
    fa.push(("key", "RowGroup"));
    fa.push(("parent", "ParentRowGrouping"));
    if l.picture {
        fa.push(("image", "StandardRowPicture"));
    }
    open(out, "forward", &fa, false);
    leaf(out, "dataName", &[], "DynamicListRow");
    let dd = descr_data(&shape);
    leaf(out, "dataDescrData", &[], &base64_lines(&dd));
    leaf(out, "dataDescrDigest", &[], &descr_digest(&dd));
    if !shown_groups.is_empty() {
        let mut rows_list = vec![
            RowNode::Node(int(1)),
            RowNode::Node(int(shown_groups.len() as i128)),
        ];
        let key_guid = guid(CLSID_GROUP_KEY)?;
        for g in &shown_groups {
            let val = BinNode::List(vec![int(CODE_STR), text(g)]);
            let undef = BinNode::List(vec![int(CODE_UNDEF)]);
            let mut cells = vec![
                RowNode::Node(BinNode::List(vec![
                    int(1),
                    key_guid.clone(),
                    BinNode::List(vec![
                        int(0),
                        val.clone(),
                        text(group_col),
                        text(group_col),
                        undef.clone(),
                        int(0),
                    ]),
                ])),
                RowNode::Node(BinNode::List(vec![int(0), undef])),
                RowNode::Node(BinNode::List(vec![int(0), val])),
            ];
            if l.picture {
                cells.push(RowNode::Node(BinNode::List(vec![
                    int(0),
                    BinNode::List(vec![int(CODE_NUM), int(0)]),
                ])));
            }
            rows_list.push(RowNode::List(cells));
        }
        leaf(
            out,
            "rowsData",
            &[],
            &base64_lines(&encode_rows(&RowNode::List(rows_list))?),
        );
    }
    end(out, "forward");
    leaf(out, "backward", &[("intentionallyEmpty", "true")], "");
    if l.picture && !shown_groups.is_empty() {
        out.push_str(pictures_grouped());
    }
    leaf(out, "normalizeKeys", &[], "true");
    out.push_str("</answer></dsfd>");
    Ok(None)
}

fn manual_rows(
    app: &Application,
    ex: &mut Execution,
    l: &super::dlist::ManualList,
) -> Result<(Shape, Vec<Row>), QueryError> {
    if let Some((name, _)) = l.unset.first() {
        return Err(QueryError::Code(format!(
            "Ошибка при выполнении запроса. Ошибка получения данных. Ошибка создания набора данных \
             \"НаборДанныхДинамическогоСписка\". Не задано значение параметра \"{name}\""
        )));
    }
    let cfg: &Configuration = &app.model().config;
    let mut s = shape_manual(cfg, l)?;
    s.tables = ref_tables(app);
    let filter_col = l.settings_filter.as_ref().map(|f| f.column.clone());
    let added_col = filter_col
        .as_ref()
        .filter(|c| !s.select.iter().any(|(a, _)| a == *c))
        .cloned();
    if let Some(c) = &added_col {
        s.select.push((c.clone(), c.clone()));
    }
    let mut appearance_cols = Vec::new();
    for a in &l.code_appearance {
        if a.right == super::dlist::AppearanceRight::Any {
            continue;
        }
        if !l.names.contains(&a.left) {
            return Err(unobserved(format!(
                "the conditional appearance the code set by {}, not a column of the query of the list",
                a.left
            )));
        }
        if !s.select.iter().any(|(c, _)| *c == a.left) && !appearance_cols.contains(&a.left) {
            appearance_cols.push(a.left.clone());
        }
    }
    for c in &appearance_cols {
        s.select.push((c.clone(), c.clone()));
    }
    let asked: Vec<&str> = (s.select.iter().map(|(_, a)| a.as_str()))
        .chain(s.key_column.as_deref())
        .collect();
    let query = super::dlist::rows_query_of(ex, l, &asked);
    let result = super::dlist::run_list_query(ex, &query, &l.values)?;
    let mut all = read_result(ex, app, cfg, &s, &result)?;
    if let Some(c) = &filter_col {
        let mut kept = Vec::with_capacity(all.len());
        for r in all {
            let v = col(&r.cells, c).cloned().unwrap_or_default();
            let filled = ex
                .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v)])
                .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
            if !matches!(filled, Value::Bool(true)) {
                kept.push(r);
            }
        }
        all = kept;
    }
    if let Some(c) = &added_col {
        s.select.retain(|(a, _)| a != c);
        for r in &mut all {
            r.cells.retain(|(a, _)| a != c);
        }
    }
    s.select.retain(|(a, _)| !appearance_cols.contains(a));
    if !l.table.hierarchical && l.rows_order.is_empty() && !all.is_empty() {
        return Err(unobserved(
            "the rows of a dynamic list of a catalog without folders without an order of its rows",
        ));
    }
    Ok((s, all))
}

fn type_patterns(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> Result<Vec<BinNode>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    if matches!(v, Value::Undefined | Value::Null) {
        return Ok(Vec::new());
    }
    let num = |ex: &mut Execution, o: &Value, name: &str| -> Result<i128, QueryError> {
        match ex.get_member(o, name).map_err(code)? {
            Value::Number(n) => Ok(n.to_string().parse::<i128>().unwrap_or(0)),
            _ => Ok(0),
        }
    };
    let present = |ex: &mut Execution, o: &Value, name: &str| -> Result<String, QueryError> {
        let x = ex.get_member(o, name).map_err(code)?;
        Ok(ex.present(&x).map_err(code)?.to_string_lossy())
    };
    let types = ex.call_method(v, "Типы", &mut [], true).map_err(code)?;
    let n = match ex
        .call_method(&types, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = ex
            .call_method(
                &types,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let x = ex.call_global("XMLТип", &mut [Arg::Val(t)]).map_err(code)?;
        let (name, uri) = match (
            ex.get_member(&x, "ИмяТипа").map_err(code)?,
            ex.get_member(&x, "URIПространстваИмен").map_err(code)?,
        ) {
            (Value::String(n), Value::String(u)) => (n.to_string_lossy(), u.to_string_lossy()),
            _ => return Err(unobserved("a type of a type description in a list")),
        };
        let p = match (uri.as_str(), name.as_str()) {
            ("http://www.w3.org/2001/XMLSchema", "string") => {
                let q = ex.get_member(v, "КвалификаторыСтроки").map_err(code)?;
                if matches!(
                    present(ex, &q, "ДопустимаяДлина")?.as_str(),
                    "Фиксированная" | "Fixed"
                ) {
                    return Err(unobserved(
                        "a string of a fixed length in a type description in a list",
                    ));
                }
                match num(ex, &q, "Длина")? {
                    0 => vec![int(CODE_STR)],
                    l => vec![int(CODE_STR), int(l), int(1)],
                }
            }
            ("http://www.w3.org/2001/XMLSchema", "decimal") => {
                let q = ex.get_member(v, "КвалификаторыЧисла").map_err(code)?;
                let nonnegative = matches!(
                    present(ex, &q, "ДопустимыйЗнак")?.as_str(),
                    "Неотрицательный" | "Nonnegative"
                );
                let (digits, fraction) = (
                    num(ex, &q, "Разрядность")?,
                    num(ex, &q, "РазрядностьДробнойЧасти")?,
                );
                if digits == 0 && fraction == 0 && !nonnegative {
                    vec![int(CODE_NUM)]
                } else {
                    vec![
                        int(CODE_NUM),
                        int(digits),
                        int(fraction),
                        int(i128::from(nonnegative)),
                    ]
                }
            }
            ("http://www.w3.org/2001/XMLSchema", "boolean") => vec![int(CODE_BOOL)],
            ("http://www.w3.org/2001/XMLSchema", "dateTime") => {
                let q = ex.get_member(v, "КвалификаторыДаты").map_err(code)?;
                match present(ex, &q, "ЧастиДаты")?.as_str() {
                    "Дата" | "Date" => vec![int(CODE_DATE), int(CODE_DATE)],
                    "Время" | "Time" => {
                        return Err(unobserved("a time in a type description in a list"));
                    }
                    _ => vec![int(CODE_DATE)],
                }
            }
            ("", n) => {
                let clsid = ref_clsid(cfg, n).ok_or_else(|| {
                    unobserved(format!("the type {n} in a type description in a list"))
                })?;
                vec![int(CODE_REF), guid(&clsid)?]
            }
            (u, n) => {
                return Err(unobserved(format!(
                    "the type {{{u}}}{n} in a type description in a list"
                )));
            }
        };
        out.push(BinNode::List(p));
    }
    Ok(out)
}
