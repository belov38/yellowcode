use crate::error::{LibError, msg};
use crate::format::{FmtValue, FormatEnv, format};
use crate::locale::Locale;
use crate::words::russian_cardinal;
use bsl_prim::Number;

const MAX_INT_DIGITS: usize = 15;
const DEFAULT_DIGITS: usize = 2;
const UNITS_PARAM: &str = "СклоняемыеЕдиницыИзмерения";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Nominative,
    Genitive,
    Dative,
    Accusative,
    Instrumental,
    Prepositional,
}

impl Case {
    fn index(self) -> usize {
        self as usize
    }

    fn plural_index(self) -> Option<usize> {
        match self {
            Case::Genitive => Some(0),
            Case::Dative => Some(1),
            Case::Instrumental => Some(2),
            Case::Prepositional => Some(3),
            Case::Nominative | Case::Accusative => None,
        }
    }

    fn direct(self) -> bool {
        matches!(self, Case::Nominative | Case::Accusative)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Count,
    Invariant,
    Mass,
}

const MASCULINE: u8 = 0;
const FEMININE: u8 = 1;

struct Word {
    lemma: &'static str,
    gender: u8,
    kind: Kind,
    sg: [&'static str; 6],
    paucal: &'static str,
    pl: [&'static str; 4],
}

const fn count(
    lemma: &'static str,
    gender: u8,
    sg: [&'static str; 6],
    paucal: &'static str,
    pl: [&'static str; 4],
) -> Word {
    Word {
        lemma,
        gender,
        kind: Kind::Count,
        sg,
        paucal,
        pl,
    }
}

const fn invariant(lemma: &'static str) -> Word {
    Word {
        lemma,
        gender: MASCULINE,
        kind: Kind::Invariant,
        sg: [lemma; 6],
        paucal: lemma,
        pl: [lemma; 4],
    }
}

const WORDS: &[Word] = &[
    count(
        "рубль",
        MASCULINE,
        ["рубль", "рубля", "рублю", "рубль", "рублём", "рубле"],
        "рубля",
        ["рублей", "рублям", "рублями", "рублях"],
    ),
    count(
        "копейка",
        FEMININE,
        [
            "копейка",
            "копейки",
            "копейке",
            "копейку",
            "копейкой",
            "копейке",
        ],
        "копейки",
        ["копеек", "копейкам", "копейками", "копейках"],
    ),
    count(
        "доллар",
        MASCULINE,
        [
            "доллар",
            "доллара",
            "доллару",
            "доллар",
            "долларом",
            "долларе",
        ],
        "доллара",
        ["долларов", "долларам", "долларами", "долларах"],
    ),
    count(
        "цент",
        MASCULINE,
        ["цент", "цента", "центу", "цент", "центом", "центе"],
        "цента",
        ["центов", "центам", "центами", "центах"],
    ),
    invariant("евро"),
    count(
        "евроцент",
        MASCULINE,
        [
            "евроцент",
            "евроцента",
            "евроценту",
            "евроцент",
            "евроцентом",
            "евроценте",
        ],
        "евроцента",
        ["евроцентов", "евроцентам", "евроцентами", "евроцентах"],
    ),
    invariant("тенге"),
    count(
        "тиын",
        MASCULINE,
        ["тиын", "тиына", "тиыну", "тиын", "тиыном", "тиыне"],
        "тиына",
        ["тиынов", "тиынам", "тиынами", "тиынах"],
    ),
    count(
        "гривна",
        FEMININE,
        ["гривна", "гривны", "гривне", "гривну", "гривной", "гривне"],
        "гривны",
        ["гривен", "гривнам", "гривнами", "гривнах"],
    ),
    count(
        "стул",
        MASCULINE,
        ["стул", "стула", "стулу", "стул", "стулом", "стуле"],
        "стула",
        ["стулов", "стулам", "стулами", "стулах"],
    ),
    count(
        "автомобиль",
        MASCULINE,
        [
            "автомобиль",
            "автомобиля",
            "автомобилю",
            "автомобиль",
            "автомобилем",
            "автомобиле",
        ],
        "автомобиля",
        ["автомобилей", "автомобилям", "автомобилями", "автомобилях"],
    ),
    count(
        "килограмм",
        MASCULINE,
        [
            "килограмм",
            "килограмма",
            "килограмму",
            "килограмм",
            "килограммом",
            "килограмме",
        ],
        "килограмма",
        ["килограммов", "килограммам", "килограммами", "килограммах"],
    ),
    count(
        "грамм",
        MASCULINE,
        ["грамм", "грамма", "грамму", "грамм", "граммом", "грамме"],
        "грамма",
        ["граммов", "граммам", "граммами", "граммах"],
    ),
    count(
        "день",
        MASCULINE,
        ["день", "дня", "дню", "день", "днём", "дне"],
        "дня",
        ["дней", "дням", "днями", "днях"],
    ),
    count(
        "год",
        MASCULINE,
        ["год", "года", "году", "год", "годом", "годе"],
        "года",
        ["лет", "годам", "годами", "годах"],
    ),
    count(
        "час",
        MASCULINE,
        ["час", "часа", "часу", "час", "часом", "часе"],
        "часа",
        ["часов", "часам", "часами", "часах"],
    ),
    count(
        "штука",
        FEMININE,
        ["штука", "штуки", "штуке", "штуку", "штукой", "штуке"],
        "штуки",
        ["штук", "штукам", "штуками", "штуках"],
    ),
    count(
        "новый стул",
        MASCULINE,
        [
            "новый стул",
            "нового стула",
            "новому стулу",
            "новый стул",
            "новым стулом",
            "новом стуле",
        ],
        "новых стула",
        [
            "новых стулов",
            "новым стулам",
            "новыми стулами",
            "новых стулах",
        ],
    ),
    Word {
        lemma: "медный купорос",
        gender: MASCULINE,
        kind: Kind::Mass,
        sg: [
            "медный купорос",
            "медного купороса",
            "медному купоросу",
            "медный купорос",
            "медным купоросом",
            "медном купоросе",
        ],
        paucal: "",
        pl: [""; 4],
    },
];

struct Found {
    word: &'static Word,
    capital: bool,
}

impl Found {
    fn form(&self, f: &str) -> String {
        if self.capital {
            capitalized(f)
        } else {
            f.to_string()
        }
    }
}

fn find(text: &str) -> Result<Found, DeclError> {
    if let Some(word) = WORDS.iter().find(|w| w.lemma == text) {
        return Ok(Found {
            word,
            capital: false,
        });
    }
    let mut chars = text.chars();
    if let Some(first) = chars.next()
        && first.is_uppercase()
    {
        let lowered: String = first.to_lowercase().chain(chars).collect();
        if let Some(word) = WORDS.iter().find(|w| w.lemma == lowered) {
            return Ok(Found {
                word,
                capital: true,
            });
        }
    }
    Err(DeclError::Unobserved(
        "слово вне таблицы форм, полученных от 1С",
    ))
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeclError {
    Platform(LibError),
    Value(&'static str),
    TypeMismatch(usize),
    Unobserved(&'static str),
}

fn unobserved(what: &'static str) -> DeclError {
    DeclError::Unobserved(what)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Numeral {
    Cardinal,
    Ordinal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presentation {
    Auto,
    Digits,
    Words,
    WithEnding,
}

fn param<'a>(text: &'a str, ru: &str, en: &str) -> Option<&'a str> {
    let mut found = None;
    for item in text.split(';') {
        let Some((k, v)) = item.split_once('=') else {
            continue;
        };
        let k = k.trim().to_lowercase();
        if k == ru.to_lowercase() || k == en.to_lowercase() {
            found = Some(v.trim());
        }
    }
    found
}

fn value_of<T: Copy>(
    v: &str,
    name: &'static str,
    values: &[(&str, &str, T)],
) -> Result<T, DeclError> {
    let v = v.to_lowercase();
    values
        .iter()
        .find(|(ru, en, _)| ru.to_lowercase() == v || en.to_lowercase() == v)
        .map(|(_, _, t)| *t)
        .ok_or(DeclError::Value(name))
}

const CASE_NAMES: [(&str, &str, Case); 6] = [
    ("Именительный", "Nominative", Case::Nominative),
    ("Родительный", "Genitive", Case::Genitive),
    ("Дательный", "Dative", Case::Dative),
    ("Винительный", "Accusative", Case::Accusative),
    ("Творительный", "Instrumental", Case::Instrumental),
    ("Предложный", "Prepositional", Case::Prepositional),
];

pub struct Request<'a> {
    pub phrase: &'a [u16],
    pub number: &'a Number,
    pub units: Option<&'a [u16]>,
    pub description: Option<&'a [u16]>,
    pub format: Option<&'a [u16]>,
    pub number_format: Option<&'a [u16]>,
}

struct Spec {
    numeral: Numeral,
    presentation: Presentation,
    case: Case,
}

fn text(u: Option<&[u16]>) -> String {
    u.map(String::from_utf16_lossy).unwrap_or_default()
}

fn parse_spec(description: &str, fmt: &str, session: &Locale) -> Result<Spec, DeclError> {
    match param(description, "Л", "L") {
        Some(l) => {
            let end = l.find(['_', '-']).unwrap_or(l.len());
            if !l[..end].eq_ignore_ascii_case("ru") {
                return Err(DeclError::Value("Л"));
            }
        }
        None if session.language() != "ru" => {
            return Err(unobserved("склонение в сеансе нерусской локали"));
        }
        None => {}
    }
    let numeral = match param(description, "ЧС", "NM") {
        Some(v) => value_of(
            v,
            "ЧС",
            &[
                ("Количественное", "Cardinal", Numeral::Cardinal),
                ("Порядковое", "Ordinal", Numeral::Ordinal),
            ],
        )?,
        None => Numeral::Cardinal,
    };
    let case = match param(fmt, "ПД", "CS") {
        Some(v) => value_of(v, "ПД", &CASE_NAMES)?,
        None => Case::Nominative,
    };
    let presentation = match param(fmt, "ПЧ", "NP") {
        Some(v) => value_of(
            v,
            "ПЧ",
            &[
                ("Число", "Number", Presentation::Digits),
                ("ЧислоПрописью", "NumberInWords", Presentation::Words),
                (
                    "ЧислоСОкончанием",
                    "NumberWithEnding",
                    Presentation::WithEnding,
                ),
                ("Авто", "Auto", Presentation::Auto),
            ],
        )?,
        None => Presentation::Auto,
    };
    Ok(Spec {
        numeral,
        presentation,
        case,
    })
}

struct Units {
    int: String,
    frac: String,
    digits: usize,
}

fn parse_units(s: &str) -> Result<Units, DeclError> {
    let fields: Vec<&str> = s.split(',').map(str::trim).collect();
    if fields.len() > 3 {
        return Err(unobserved("более трёх значений единиц измерения"));
    }
    let int = fields.first().copied().unwrap_or("").to_string();
    let frac = fields.get(1).copied().unwrap_or("").to_string();
    if int.is_empty() || (fields.len() > 1 && frac.is_empty()) {
        return Err(unobserved("пустая единица измерения"));
    }
    let digits = match fields.get(2) {
        None => DEFAULT_DIGITS,
        Some(d) => match d.parse::<usize>() {
            Ok(0) => {
                return Err(DeclError::Platform(
                    LibError::new(msg::DECLENSION_UNITS_ORDER).with_arg(UNITS_PARAM),
                ));
            }
            Ok(d @ 1..=9) => d,
            _ => return Err(unobserved("число разрядов дробной части")),
        },
    };
    Ok(Units { int, frac, digits })
}

struct Parts {
    negative: bool,
    int: u64,
    integral: bool,
    frac: u64,
}

fn parts(n: &Number, digits: usize) -> Result<Parts, DeclError> {
    let int = n.int_digits();
    if int.len() > MAX_INT_DIGITS {
        return Err(DeclError::TypeMismatch(2));
    }
    let int: u64 = int.parse().map_err(|_| DeclError::TypeMismatch(2))?;
    let all = n.frac_digits();
    let mut cut: String = all.chars().take(digits).collect();
    while cut.len() < digits {
        cut.push('0');
    }
    Ok(Parts {
        negative: n.is_negative(),
        int,
        integral: all.is_empty(),
        frac: cut.parse().unwrap_or(0),
    })
}

fn unit_error() -> DeclError {
    DeclError::Platform(LibError::new(msg::DECLENSION_UNIT_WITH_NUMERAL))
}

fn counted(w: &Found, n: u64, case: Case) -> Result<String, DeclError> {
    let word = w.word;
    match word.kind {
        Kind::Invariant => {
            if n >= 20 && (1..=4).contains(&(n % 10)) {
                if case.direct() {
                    return Err(unit_error());
                }
                return Err(unobserved(
                    "число с несклоняемой единицей в косвенном падеже",
                ));
            }
            Ok(w.form(word.lemma))
        }
        Kind::Mass => match n {
            1 => Ok(w.form(word.sg[case.index()])),
            2..=5 => Err(unit_error()),
            _ => Err(unobserved("число с неисчисляемой единицей")),
        },
        Kind::Count => {
            if let Some(f) = dictionary_number(word, n, case)? {
                return Ok(w.form(f));
            }
            let one = n % 10 == 1 && n % 100 != 11;
            let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
            let round = n >= 1000 && n.is_multiple_of(1000);
            let f = if round {
                word.pl[0]
            } else if one {
                word.sg[case.index()]
            } else {
                match case.plural_index() {
                    Some(i) => word.pl[i],
                    None if few => word.paucal,
                    None => word.pl[0],
                }
            };
            Ok(w.form(f))
        }
    }
}

const DICTIONARY_NUMBERS: &[(&str, u64, &str)] = &[("год", 12, "годов")];

fn dictionary_number(word: &Word, n: u64, case: Case) -> Result<Option<&'static str>, DeclError> {
    if !case.direct() || !DICTIONARY_NUMBERS.iter().any(|(w, _, _)| *w == word.lemma) {
        return Ok(None);
    }
    if let Some((_, _, f)) = DICTIONARY_NUMBERS
        .iter()
        .find(|(w, k, _)| *w == word.lemma && *k == n)
    {
        return Ok(Some(f));
    }
    if (12..=19).contains(&(n % 100)) {
        return Err(unobserved("число 12-19 слова с особой формой в словаре"));
    }
    Ok(None)
}

fn words_of(n: u64, w: Option<&Found>, case: Case) -> Result<String, DeclError> {
    if !case.direct() {
        return Err(unobserved("число прописью в косвенном падеже"));
    }
    let gender = w.map_or(MASCULINE, |w| w.word.gender);
    if let Some(w) = w
        && w.word.kind == Kind::Invariant
        && (1..=4).contains(&n)
    {
        return Ok(["одни", "двое", "трое", "четверо"][(n - 1) as usize].to_string());
    }
    let mut words = russian_cardinal(n, gender).ok_or(unobserved("число прописью"))?;
    if case == Case::Accusative && gender == FEMININE && n % 10 == 1 && n % 100 != 11 {
        let Some(stem) = words.strip_suffix("одна") else {
            return Err(unobserved("число прописью"));
        };
        words = format!("{stem}одну");
    }
    Ok(words)
}

fn ordinal_ending(n: u64, gender: u8, case: Case) -> &'static str {
    let third = n % 10 == 3 && n % 100 != 13;
    match (gender == FEMININE, case) {
        (false, Case::Nominative | Case::Accusative) => "й",
        (false, Case::Genitive) => "го",
        (false, Case::Dative) => "му",
        (false, Case::Instrumental | Case::Prepositional) => "м",
        (true, Case::Nominative) if third => "ья",
        (true, Case::Nominative) => "я",
        (true, Case::Accusative) if third => "ью",
        (true, Case::Accusative) => "ю",
        (true, _) => "й",
    }
}

fn check_number_format(f: &str) -> Result<(), DeclError> {
    for item in f.split(';') {
        if item.trim().is_empty() {
            continue;
        }
        let key = item
            .split_once('=')
            .map_or(item, |(k, _)| k)
            .trim()
            .to_uppercase();
        if key != "ЧДЦ" && key != "ЧГ" {
            return Err(unobserved("ключ формата числа, кроме ЧДЦ и ЧГ"));
        }
    }
    Ok(())
}

pub fn declensions_by_number(req: &Request, session: &Locale) -> Result<Vec<String>, DeclError> {
    if req.number.int_digits().len() > MAX_INT_DIGITS {
        return Err(DeclError::TypeMismatch(2));
    }
    let spec = parse_spec(&text(req.description), &text(req.format), session)?;
    if let Some(f) = req.number_format {
        check_number_format(&String::from_utf16_lossy(f))?;
    }
    let phrase = text(Some(req.phrase)).trim().to_string();
    let units_text = text(req.units).trim().to_string();
    let (units, tail) = if units_text.is_empty() {
        (phrase, String::new())
    } else {
        (units_text, phrase)
    };
    let one = match spec.numeral {
        Numeral::Ordinal => ordinal(req, &spec, &units, &tail)?,
        Numeral::Cardinal => cardinal(req, &spec, &units, &tail, session)?,
    };
    Ok(vec![one])
}

const MASS_UNITS: &[&str] = &["грамм", "килограмм"];

fn tail_text(tail: &str, unit: &Found) -> Result<String, DeclError> {
    if tail.is_empty() {
        return Ok(String::new());
    }
    let w = find(tail)?;
    if w.word.kind == Kind::Mass && !MASS_UNITS.contains(&unit.word.lemma) {
        if unit.word.lemma == "штука" {
            return Err(DeclError::Platform(LibError::new(
                msg::DECLENSION_UNIT_WITH_SEQUENCE,
            )));
        }
        return Err(unobserved(
            "единица измерения неисчисляемого словосочетания",
        ));
    }
    if w.word.kind != Kind::Mass {
        return Err(unobserved(
            "исчисляемое словосочетание после единицы измерения",
        ));
    }
    Ok(format!(" {}", w.form(w.word.sg[Case::Genitive.index()])))
}

fn ordinal(req: &Request, spec: &Spec, units: &str, tail: &str) -> Result<String, DeclError> {
    let n = req.number;
    if !n.frac_digits().is_empty() {
        return Err(DeclError::Platform(LibError::new(
            msg::DECLENSION_ORDINAL_FRACTION,
        )));
    }
    let int: u64 = n
        .int_digits()
        .parse()
        .map_err(|_| DeclError::TypeMismatch(2))?;
    if int >= 1000 {
        return Err(unobserved("порядковое числительное от 1000"));
    }
    if req.number_format.is_some() {
        return Err(unobserved("формат числа порядкового числительного"));
    }
    if units.is_empty() || units.contains(',') {
        return Err(unobserved(
            "порядковое числительное без слова или с дробной единицей",
        ));
    }
    let w = find(units)?;
    if w.word.kind != Kind::Count {
        return Err(unobserved("порядковое числительное с несчётным словом"));
    }
    let sign = if n.is_negative() { "-" } else { "" };
    let noun = w.form(w.word.sg[spec.case.index()]);
    let tail = tail_text(tail, &w)?;
    match spec.presentation {
        Presentation::Auto | Presentation::WithEnding => Ok(format!(
            "{sign}{int}-{} {noun}{tail}",
            ordinal_ending(int, w.word.gender, spec.case)
        )),
        Presentation::Digits => Ok(format!("{sign}{int} {noun}{tail}")),
        Presentation::Words => Err(unobserved("порядковое числительное прописью")),
    }
}

fn cardinal(
    req: &Request,
    spec: &Spec,
    units: &str,
    tail: &str,
    session: &Locale,
) -> Result<String, DeclError> {
    let words = match spec.presentation {
        Presentation::WithEnding => {
            return Err(DeclError::Platform(
                LibError::new(msg::DECLENSION_PRESENTATION_WITH_NUMERAL)
                    .with_arg("ПЧ")
                    .with_arg("ЧС"),
            ));
        }
        Presentation::Words => true,
        Presentation::Auto | Presentation::Digits => false,
    };
    let n = req.number;
    let env = FormatEnv { session };
    let fmt = req.number_format.unwrap_or(&[]);
    let digits_of = |v: &Number| {
        let s = format(FmtValue::Num(v), fmt, &env);
        if s.is_empty() { "0".to_string() } else { s }
    };
    if units.is_empty() {
        if !tail.is_empty() {
            return Err(unobserved("словосочетание без единицы измерения"));
        }
        if !words {
            return Ok(digits_of(n));
        }
        let p = parts(n, 0)?;
        if !p.integral || p.negative {
            return Err(unobserved(
                "дробное или отрицательное число прописью без слова",
            ));
        }
        return Ok(capitalized(&words_of(p.int, None, spec.case)?));
    }
    let u = parse_units(units)?;
    let int_word = find(&u.int)?;
    let frac_word = if u.frac.is_empty() {
        None
    } else {
        Some(find(&u.frac)?)
    };
    let p = parts(n, u.digits)?;
    let tail = tail_text(tail, &int_word)?;
    if p.negative && !p.integral {
        return Err(unobserved("отрицательное дробное число"));
    }
    let Some(frac_word) = frac_word else {
        if p.integral {
            let num = if words {
                words_of(p.int, Some(&int_word), spec.case)?
            } else {
                digits_of(n)
            };
            return Ok(finish(
                format!("{num} {}{tail}", counted(&int_word, p.int, spec.case)?),
                words,
                p.negative,
            ));
        }
        if words
            || !spec.case.direct()
            || int_word.word.kind != Kind::Count
            || req.number_format.is_some()
        {
            return Err(unobserved("дробное число без единицы дробной части"));
        }
        return Ok(format!(
            "{} {}{tail}",
            digits_of(n),
            int_word.form(int_word.word.sg[Case::Genitive.index()])
        ));
    };
    if frac_word.word.kind != Kind::Count {
        return Err(unobserved("несчётная единица дробной части"));
    }
    let mut out = Vec::new();
    if p.int != 0 || p.frac == 0 {
        let num = if words {
            words_of(p.int, Some(&int_word), spec.case)?
        } else if p.negative {
            digits_of(&Number::from_u64(p.int).neg())
        } else {
            digits_of(&Number::from_u64(p.int))
        };
        out.push(format!("{num} {}", counted(&int_word, p.int, spec.case)?));
    }
    if p.frac != 0 {
        let num = if words {
            words_of(p.frac, Some(&frac_word), spec.case)?
        } else {
            digits_of(&Number::from_u64(p.frac))
        };
        out.push(format!("{num} {}", counted(&frac_word, p.frac, spec.case)?));
    }
    Ok(finish(
        format!("{}{tail}", out.join(" ")),
        words,
        p.negative,
    ))
}

fn finish(text: String, words: bool, negative: bool) -> String {
    if !words {
        return text;
    }
    if negative {
        return format!("Минус {text}");
    }
    capitalized(&text)
}
