use super::enum_of;
use crate::bind::{
    arg_date, arg_number, arg_number_or_mismatch, arg_str, arg_value, global, intl_error, is_given,
    session_locale, type_mismatch,
};
use crate::collections::new_array;
use bsl_intl::declension::{DeclError, Request, declensions_by_number};
use bsl_intl::error::LibError;
use bsl_intl::format::{FmtValue, FormatEnv, format};
use bsl_intl::locale::Locale;
use bsl_intl::msg;
use bsl_intl::nstr::nstr;
use bsl_intl::period::{PeriodError, period_presentation};
use bsl_intl::plural::{NumberKind, string_with_number};
use bsl_intl::words::number_in_words;
use bsl_prim::Number;
use bsl_vm::{Arg, CallResult, Category, CategorySet, Execution, HostError, Registry, Value};
use platform_catalog::messages::{Lang, render_key};

const NUMBER_TEXT: u64 = 1500;
const DATE_LETTER: u64 = 64;

pub(super) fn register(reg: &mut Registry) {
    global(reg, "Формат", "Format", format_fn);
    global(reg, "ЧислоПрописью", "NumberInWords", words_fn);
    global(reg, "ПредставлениеПериода", "PeriodPresentation", period_fn);
    global(reg, "СтрокаСЧислом", "StringWithNumber", numcase_fn);
    global(reg, "НСтр", "NStr", nstr_fn);
    global(
        reg,
        "ПолучитьСклоненияСтрокиПоЧислу",
        "GetStringDeclensionsByNumber",
        declensions_fn,
    );
    global(
        reg,
        "ПолучитьСклоненияСтроки",
        "GetStringDeclensions",
        string_declensions_fn,
    );
    global(
        reg,
        "ТекущийЯзыкСистемы",
        "CurrentSystemLanguage",
        |ex, _| {
            Ok(Value::from(match ex.env().interface_language() {
                bsl_vm::Lang::Ru => "ru",
                bsl_vm::Lang::En => "en",
            }))
        },
    );
    global(
        reg,
        "ТекущийКодЛокализации",
        "CurrentLocaleCode",
        |ex, _| Ok(Value::from(ex.env().locale())),
    );
}

pub(crate) fn locale_or_err(ex: &Execution) -> CallResult<&'static Locale> {
    session_locale(ex).ok_or_else(|| {
        HostError::text("Данные локали недоступны", "Locale data are not available").into()
    })
}

fn opt_str(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<Vec<u16>>> {
    if !is_given(a) || matches!(arg_value(ex, a)?, Value::Undefined) {
        return Ok(None);
    }
    Ok(Some(arg_str(ex, a)?.units().to_vec()))
}

fn number_text_len(n: &Number, formatted: bool) -> u64 {
    if formatted {
        return NUMBER_TEXT;
    }
    n.size_hint_limbs().saturating_mul(9).clamp(32, NUMBER_TEXT)
}

fn bytes(units: usize, factor: u64) -> u64 {
    (units as u64).saturating_mul(factor).saturating_mul(2)
}

fn format_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let v = arg_value(ex, a.first())?;
    let fmt = opt_str(ex, a.get(1))?.unwrap_or_default();
    let loc = locale_or_err(ex)?;
    let env = FormatEnv { session: loc };
    let text = match &v {
        Value::Number(n) => {
            let reps = fmt
                .iter()
                .filter(|&&u| matches!(u, 0x427 | 0x4E | 0x6E))
                .count()
                .max(1);
            let text = number_text_len(n, !fmt.is_empty());
            ex.reserve(
                text.saturating_mul(reps as u64)
                    .saturating_add(fmt.len() as u64)
                    .saturating_mul(2),
            )?;
            format(FmtValue::Num(n), &fmt, &env)
        }
        Value::Date(d) => {
            ex.reserve(bytes(fmt.len(), DATE_LETTER / 2).saturating_add(256))?;
            format(FmtValue::Date(*d), &fmt, &env)
        }
        Value::Bool(b) => format(FmtValue::Bool(*b), &fmt, &env),
        Value::Undefined | Value::Null => return Ok(Value::from("")),
        Value::String(s) => return Ok(Value::String(s.clone())),
        _ => return Ok(Value::String(ex.present(&v)?)),
    };
    Ok(Value::from(text.as_str()))
}

fn words_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let n = arg_number_or_mismatch(ex, a.first(), 1)?;
    let fmt = opt_str(ex, a.get(1))?;
    let subject = opt_str(ex, a.get(2))?;
    let loc = locale_or_err(ex)?;
    let units = fmt.as_ref().map_or(0, Vec::len) + subject.as_ref().map_or(0, Vec::len);
    ex.reserve(bytes(units + 1024, 4))?;
    let text = number_in_words(&n, fmt.as_deref(), subject.as_deref(), loc).map_err(intl_error)?;
    Ok(Value::from(text.as_str()))
}

fn period_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let begin = arg_date(ex, a.first())?;
    let end = arg_date(ex, a.get(1))?;
    let fmt = opt_str(ex, a.get(2))?;
    let loc = locale_or_err(ex)?;
    ex.reserve(4096)?;
    let text = match period_presentation(begin, end, fmt.as_deref(), loc) {
        Ok(text) => text,
        Err(PeriodError::Platform(error)) => return Err(intl_error(error).into()),
        Err(PeriodError::Unobserved) => {
            return Err(HostError::not_implemented(
                "ПредставлениеПериода",
                "форма периода без нативного ответа",
            )
            .into());
        }
    };
    Ok(Value::from(text.as_str()))
}

fn numcase_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let forms = arg_str(ex, a.first())?;
    let n = arg_number(ex, a.get(1), 2)?;
    let kind = if is_given(a.get(2)) {
        let v = arg_value(ex, a.get(2))?;
        enum_of(&v, "ВидЧисловогоЗначения", 3)?
    } else {
        None
    };
    let Some(kind) = kind else {
        return Err(crate::bind::type_mismatch(3).into());
    };
    let kind = if kind == "Порядковое" {
        NumberKind::Ordinal
    } else {
        NumberKind::Cardinal
    };
    let fmt = opt_str(ex, a.get(3))?;
    let loc = locale_or_err(ex)?;
    let marks = forms
        .units()
        .windows(2)
        .filter(|w| *w == [0x25, 0x31])
        .count() as u64;
    let one = number_text_len(&n, fmt.is_some());
    ex.reserve(
        (forms.units().len() as u64)
            .saturating_add(marks.saturating_mul(one))
            .saturating_mul(2),
    )?;
    let text =
        string_with_number(forms.units(), &n, kind, fmt.as_deref(), loc).map_err(intl_error)?;
    Ok(Value::from(text.as_str()))
}

fn nstr_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let s = arg_str(ex, a.first())?;
    let lang = opt_str(ex, a.get(1))?;
    let default = ex.env().config_language().to_string();
    let text = nstr(s.units(), lang.as_deref(), &default);
    Ok(Value::from(text.as_str()))
}

fn other(mut e: HostError) -> HostError {
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::OtherError,
    ]));
    e
}

fn declensions_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let phrase = arg_str(ex, a.first())?;
    let n = arg_number_or_mismatch(ex, a.get(1), 2)?;
    let units = opt_str(ex, a.get(2))?;
    let description = opt_str(ex, a.get(3))?;
    let fmt = opt_str(ex, a.get(4))?;
    let number_format = opt_str(ex, a.get(5))?;
    let loc = locale_or_err(ex)?;
    let given = [&units, &description, &fmt, &number_format]
        .iter()
        .fold(phrase.units().len(), |n, s| {
            n + s.as_ref().map_or(0, Vec::len)
        });
    ex.reserve(
        bytes(given, 4)
            .saturating_add(number_text_len(&n, true).saturating_mul(4))
            .saturating_add(onec_morph::default_resident_bytes()),
    )?;
    let req = Request {
        phrase: phrase.units(),
        number: &n,
        units: units.as_deref(),
        description: description.as_deref(),
        format: fmt.as_deref(),
        number_format: number_format.as_deref(),
    };
    if let Some(r) = by_dictionary(&req) {
        return r;
    }
    match declensions_by_number(&req, loc) {
        Ok(variants) => Ok(new_array(
            variants.iter().map(|s| Value::from(s.as_str())).collect(),
        )),
        Err(DeclError::Platform(e)) => Err(other(intl_error(e)).into()),
        Err(DeclError::Value(name)) => Err(bad_value(name).into()),
        Err(DeclError::TypeMismatch(param)) => Err(type_mismatch(param).into()),
        Err(DeclError::Unobserved(what)) => {
            Err(HostError::not_implemented("ПолучитьСклоненияСтрокиПоЧислу", what).into())
        }
    }
}

fn bad_value(name: &str) -> HostError {
    let text = |lang| {
        let head = render_key(msg::DECLENSION_PARAM, &[], "", lang).unwrap_or_default();
        let value =
            render_key(msg::DECLENSION_VALUE, &[name.to_string()], "", lang).unwrap_or_default();
        format!("{head}: {value}")
    };
    other(HostError::text(&text(Lang::Ru), &text(Lang::En)))
}

const UNIT_WITH_PHRASE: &str =
    "ext:IDS_EXT_ERR_DECLENSION_BY_NUMBER_UNIT_UNACCEPTABLE_WITH_SEQUENCE";

fn morph_error(n: &onec_morph::Native) -> HostError {
    use onec_morph::Native;
    match n {
        Native::BadParameterValue(name) => bad_value(name),
        Native::UnitWithNumber => {
            other(intl_error(LibError::new(msg::DECLENSION_UNIT_WITH_NUMERAL)))
        }
        Native::OrdinalFraction => {
            other(intl_error(LibError::new(msg::DECLENSION_ORDINAL_FRACTION)))
        }
        Native::IncompatibleParameters => other(intl_error(
            LibError::new(msg::DECLENSION_PRESENTATION_WITH_NUMERAL)
                .with_arg("ПЧ")
                .with_arg("ЧС"),
        )),
        Native::FractionDigits => other(intl_error(
            LibError::new(msg::DECLENSION_UNITS_ORDER).with_arg("СклоняемыеЕдиницыИзмерения"),
        )),
        Native::UnitWithPhrase => other(intl_error(LibError::new(UNIT_WITH_PHRASE))),
    }
}

fn utf8(units: Option<&[u16]>) -> Option<String> {
    units.map(String::from_utf16_lossy)
}

fn by_dictionary(req: &Request) -> Option<CallResult<Value>> {
    let dict = onec_morph::default_dict().ok()?;
    let num = onec_morph::Num::parse(&req.number.to_xml_string())?;
    let r = onec_morph::number_declensions(
        &dict,
        &String::from_utf16_lossy(req.phrase),
        &num,
        utf8(req.units).as_deref(),
        utf8(req.description).as_deref(),
        utf8(req.format).as_deref(),
        utf8(req.number_format).as_deref(),
    );
    match r {
        Ok(v) => Some(Ok(new_array(
            v.iter().map(|s| Value::from(s.as_str())).collect(),
        ))),
        Err(onec_morph::Error::Native(n)) => Some(Err(morph_error(&n).into())),
        Err(_) => None,
    }
}

fn string_declensions_fn(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let text = arg_str(ex, a.first())?;
    let description = opt_str(ex, a.get(1))?;
    let fmt = opt_str(ex, a.get(2))?;
    locale_or_err(ex)?;
    let given = [&description, &fmt]
        .iter()
        .fold(text.units().len(), |n, s| {
            n + s.as_ref().map_or(0, Vec::len)
        });
    ex.reserve(bytes(given, 16).saturating_add(onec_morph::default_resident_bytes()))?;
    let dict = onec_morph::default_dict()
        .map_err(|e| HostError::not_implemented("ПолучитьСклоненияСтроки", &e.to_string()))?;
    let r = onec_morph::string_declensions(
        &dict,
        &String::from_utf16_lossy(text.units()),
        utf8(description.as_deref()).as_deref(),
        utf8(fmt.as_deref()).as_deref(),
    );
    match r {
        Ok(v) => Ok(new_array(
            v.iter().map(|s| Value::from(s.as_str())).collect(),
        )),
        Err(onec_morph::Error::Native(n)) => Err(morph_error(&n).into()),
        Err(e) => Err(HostError::not_implemented("ПолучитьСклоненияСтроки", &e.to_string()).into()),
    }
}
