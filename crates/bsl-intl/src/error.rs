#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibError {
    pub key: &'static str,
    pub args: Vec<String>,
    pub suffix: String,
}

impl LibError {
    pub fn new(key: &'static str) -> LibError {
        LibError {
            key,
            args: Vec::new(),
            suffix: String::new(),
        }
    }

    pub fn with_arg(mut self, a: impl ToString) -> LibError {
        self.args.push(a.to_string());
        self
    }

    pub fn with_suffix(mut self, s: impl Into<String>) -> LibError {
        self.suffix = s.into();
        self
    }
}

pub mod msg {
    pub const CONVERT_2DATE: &str = "bsl:IDS_RTE_CONVERT_2DATE";
    pub const CONVERT_2NUMERIC: &str = "bsl:IDS_RTE_CONVERT_2NUMERIC";
    pub const PARAM_VALUE: &str = "core85:IDS_PARAMETER_N_VALUE_MISMATCH";
    pub const BAD_TZ: &str = "core85:IDS_BADTIMEZONEID";
    pub const FORMAT_STRING: &str = "ext:IDS_ERR_FORMAT_STRING";
    pub const DECLENSION_PARAM: &str = "ext:IDS_EXT_ERR_DECLENSION_PARAM";
    pub const DECLENSION_VALUE: &str = "ext:IDS_EXT_ERR_DECLENSION_VALUE";
    pub const DECLENSION_PRESENTATION_WITH_NUMERAL: &str =
        "ext:IDS_EXT_ERR_DECLENSION_BY_NUMBER_NUMERAL_PRESENTATION_UNACCEPTABLE_WITH_NUMERAL_TYPE";
    pub const DECLENSION_ORDINAL_FRACTION: &str =
        "ext:IDS_EXT_ERR_DECLENSION_BY_NUMBER_NUMERAL_UNACCEPTABLE_WITH_NUMERAL_TYPE";
    pub const DECLENSION_UNIT_WITH_NUMERAL: &str =
        "ext:IDS_EXT_ERR_DECLENSION_BY_NUMBER_UNIT_UNACCEPTABLE_WITH_NUMERAL";
    pub const DECLENSION_UNIT_WITH_SEQUENCE: &str =
        "ext:IDS_EXT_ERR_DECLENSION_BY_NUMBER_UNIT_UNACCEPTABLE_WITH_SEQUENCE";
    pub const DECLENSION_UNITS_ORDER: &str = "ext:IDS_EXT_ERR_DECLENSION_BY_NUMBER_UNITS_ORDER";
}

pub const MESSAGE_KEYS: &[&str] = &[
    msg::CONVERT_2DATE,
    msg::CONVERT_2NUMERIC,
    msg::PARAM_VALUE,
    msg::BAD_TZ,
    msg::FORMAT_STRING,
    msg::DECLENSION_PARAM,
    msg::DECLENSION_VALUE,
    msg::DECLENSION_PRESENTATION_WITH_NUMERAL,
    msg::DECLENSION_ORDINAL_FRACTION,
    msg::DECLENSION_UNIT_WITH_NUMERAL,
    msg::DECLENSION_UNIT_WITH_SEQUENCE,
    msg::DECLENSION_UNITS_ORDER,
];
