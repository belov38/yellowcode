use roxmltree::Node;

use crate::formdescr::{FieldType, NS_UO};
use crate::metadata::MdType;
use crate::tabular::{
    AllowedLength, AllowedSign, DateFractions, DateQualifiers, NumberQualifiers, StringQualifiers,
    TypeDescription,
};
use crate::value::{NS_CONFIG, NS_CORE, NS_XS, TypeName};
use crate::xml::escape_text;

use super::same_name;

const TYPE_DESCRIPTION: &str = "f5c65050-3bbb-11d5-b988-0050bae0a95d";

pub(crate) fn is_type_description(ty: &FieldType) -> bool {
    matches!(ty.ids.as_slice(), [id] if id.eq_ignore_ascii_case(TYPE_DESCRIPTION))
}

const PRIMITIVES: &[(&str, &str, &str)] = &[
    ("Строка", "String", "string"),
    ("Число", "Number", "decimal"),
    ("Дата", "Date", "dateTime"),
    ("Булево", "Boolean", "boolean"),
];

const HELP: &str = "Строка, Строка(50), Строка(50, Фиксированная), Число, Число(15, 2), Число(15, 2, Неотрицательное), \
                    Дата, Дата(Дата|Время|ДатаВремя), Булево or <Вид>Ссылка.<Имя> of the configuration, several \
                    through a comma";

fn items(text: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| format!("{text:?}: a ) without its ("))?;
            }
            ',' if depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("{text:?}: a ( without its )"));
    }
    out.push(text[start..].trim());
    Ok(out)
}

fn call(item: &str) -> Result<(&str, Vec<&str>), String> {
    match item.split_once('(') {
        None => Ok((item, Vec::new())),
        Some((name, rest)) => {
            let args = rest
                .strip_suffix(')')
                .filter(|a| !a.contains(['(', ')']))
                .ok_or_else(|| format!("{item:?}: not a type with qualifiers (Имя(a, b))"))?;
            let args: Vec<&str> = args.split(',').map(str::trim).collect();
            if args.iter().any(|a| a.is_empty()) {
                return Err(format!("{item:?}: an empty qualifier"));
            }
            Ok((name.trim_end(), args))
        }
    }
}

fn number_arg(item: &str, a: &str) -> Result<u32, String> {
    a.parse()
        .map_err(|_| format!("{item:?}: {a:?} is not a number of digits"))
}

fn word<T: Copy>(item: &str, a: &str, words: &[(&str, &str, T)]) -> Result<T, String> {
    words
        .iter()
        .find(|(ru, en, _)| same_name(ru, a) || same_name(en, a))
        .map(|(_, _, v)| *v)
        .ok_or_else(|| {
            let all: Vec<&str> = words.iter().map(|(ru, _, _)| *ru).collect();
            format!("{item:?}: {a:?} is not one of {}", all.join(", "))
        })
}

const SIGNS: &[(&str, &str, AllowedSign)] = &[
    ("Любой", "Any", AllowedSign::Any),
    ("Неотрицательное", "Nonnegative", AllowedSign::Nonnegative),
    ("Неотрицательный", "Nonnegative", AllowedSign::Nonnegative),
];
const LENGTHS: &[(&str, &str, AllowedLength)] = &[
    ("Переменная", "Variable", AllowedLength::Variable),
    ("Фиксированная", "Fixed", AllowedLength::Fixed),
];
const FRACTIONS: &[(&str, &str, DateFractions)] = &[
    ("Дата", "Date", DateFractions::Date),
    ("Время", "Time", DateFractions::Time),
    ("ДатаВремя", "DateTime", DateFractions::DateTime),
];

fn reference(name: &str, types: &[MdType]) -> Option<TypeName> {
    let name = name.strip_prefix("cfg:").unwrap_or(name);
    let (kind, object) = name.split_once('.')?;
    types.iter().find_map(|t| {
        let (en, ru) = t.kind.value_type()?;
        let is_ref = en.ends_with("Ref");
        (is_ref && (same_name(&en, kind) || same_name(&ru, kind)) && same_name(&t.name, object))
            .then(|| TypeName::config(&format!("{en}.{}", t.name)))
    })
}

fn rank(t: &TypeName) -> u8 {
    match (t.ns(), t.local()) {
        (NS_XS, "boolean") => 0,
        (NS_XS, "string") => 1,
        (NS_XS, "dateTime") => 2,
        (NS_XS, "decimal") => 4,
        _ => 3,
    }
}

pub(crate) fn parse(text: &str, types: &[MdType]) -> Result<TypeDescription, String> {
    let mut td = TypeDescription::default();
    if text.trim().is_empty() {
        return Ok(td);
    }
    for item in items(text)? {
        if item.is_empty() {
            return Err(format!("{text:?}: an empty type ({HELP})"));
        }
        let (name, args) = call(item)?;
        let primitive = PRIMITIVES
            .iter()
            .find(|(ru, en, _)| same_name(ru, name) || same_name(en, name))
            .map(|(_, _, xs)| *xs);
        let ty = match primitive {
            Some(xs) => TypeName::xs(xs),
            None => {
                if !args.is_empty() {
                    return Err(format!("{item:?}: a reference type has no qualifiers"));
                }
                reference(name, types).ok_or_else(|| {
                    format!("{name:?} is not a type of the configuration ({HELP})")
                })?
            }
        };
        if td.types.contains(&ty) {
            return Err(format!("{name:?}: the type is given twice"));
        }
        let too_many = |n: usize| -> Result<(), String> {
            if args.len() > n {
                return Err(format!("{item:?}: at most {n} qualifiers"));
            }
            Ok(())
        };
        match primitive {
            Some("string") => {
                too_many(2)?;
                td.string = Some(StringQualifiers {
                    length: args.first().map_or(Ok(0), |a| number_arg(item, a))?,
                    allowed: args
                        .get(1)
                        .map_or(Ok(AllowedLength::Variable), |a| word(item, a, LENGTHS))?,
                });
            }
            Some("decimal") => {
                too_many(3)?;
                let digits = args.first().map_or(Ok(0), |a| number_arg(item, a))?;
                let fraction_digits = args.get(1).map_or(Ok(0), |a| number_arg(item, a))?;
                if fraction_digits > digits {
                    return Err(format!(
                        "{item:?}: {fraction_digits} digits of the fraction of {digits} digits"
                    ));
                }
                td.number = Some(NumberQualifiers {
                    digits,
                    fraction_digits,
                    sign: args
                        .get(2)
                        .map_or(Ok(AllowedSign::Any), |a| word(item, a, SIGNS))?,
                });
            }
            Some("dateTime") => {
                too_many(1)?;
                td.date = Some(DateQualifiers {
                    fractions: args
                        .first()
                        .map_or(Ok(DateFractions::DateTime), |a| word(item, a, FRACTIONS))?,
                });
            }
            _ => too_many(0)?,
        }
        td.types.push(ty);
    }
    td.types.sort_by_key(rank);
    Ok(td)
}

fn sign_name(s: AllowedSign) -> &'static str {
    match s {
        AllowedSign::Any => "Any",
        AllowedSign::Nonnegative => "Nonnegative",
    }
}

fn length_name(l: AllowedLength) -> &'static str {
    match l {
        AllowedLength::Variable => "Variable",
        AllowedLength::Fixed => "Fixed",
    }
}

fn fractions_name(f: DateFractions) -> &'static str {
    match f {
        DateFractions::Date => "Date",
        DateFractions::Time => "Time",
        DateFractions::DateTime => "DateTime",
    }
}

fn elements(td: &TypeDescription, name: impl Fn(&TypeName) -> String) -> String {
    let mut r = String::new();
    for t in &td.types {
        r.push_str(&format!("<v8:Type>{}</v8:Type>", escape_text(&name(t))));
    }
    let has = |local: &str| {
        td.types
            .iter()
            .any(|t| t.ns() == NS_XS && t.local() == local)
    };
    if has("decimal") {
        let q = td.number.unwrap_or(NumberQualifiers {
            digits: 0,
            fraction_digits: 0,
            sign: AllowedSign::Any,
        });
        r.push_str(&format!(
            "<v8:NumberQualifiers><v8:Digits>{}</v8:Digits><v8:FractionDigits>{}</v8:FractionDigits>\
             <v8:AllowedSign>{}</v8:AllowedSign></v8:NumberQualifiers>",
            q.digits,
            q.fraction_digits,
            sign_name(q.sign)
        ));
    }
    if has("string") {
        let q = td.string.unwrap_or(StringQualifiers {
            length: 0,
            allowed: AllowedLength::Variable,
        });
        r.push_str(&format!(
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{}</v8:AllowedLength>\
             </v8:StringQualifiers>",
            q.length,
            length_name(q.allowed)
        ));
    }
    if has("dateTime") {
        let f = td.date.map_or(DateFractions::DateTime, |q| q.fractions);
        r.push_str(&format!(
            "<v8:DateQualifiers><v8:DateFractions>{}</v8:DateFractions></v8:DateQualifiers>",
            fractions_name(f)
        ));
    }
    r
}

pub(crate) fn wire_xml(td: &TypeDescription) -> String {
    let inner = elements(td, |t| format!("{{{}}}{}", t.ns(), t.local()));
    if inner.is_empty() {
        "<uo:v/>".to_string()
    } else {
        format!("<uo:v>{inner}</uo:v>")
    }
}

pub(crate) fn shown(td: &TypeDescription) -> String {
    elements(td, TypeName::to_string)
}

fn is_core(n: Node, local: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(NS_CORE) && n.tag_name().name() == local
}

fn leaf<'a>(q: Node<'a, '_>, local: &str) -> Option<&'a str> {
    q.children()
        .find(|c| is_core(*c, local))
        .and_then(|c| c.text())
}

pub(crate) fn of_node(n: Node) -> Result<TypeDescription, String> {
    let mut td = TypeDescription::default();
    let num = |q: Node, local: &str| -> Result<u32, String> {
        leaf(q, local)
            .and_then(|t| t.trim().parse().ok())
            .ok_or_else(|| format!("no {local} in the qualifiers"))
    };
    for c in n.children().filter(Node::is_element) {
        let local = c.tag_name().name();
        if c.tag_name().namespace() != Some(NS_CORE) {
            return Err(format!("an element {local} in a value type"));
        }
        match local {
            "Type" => {
                let text = c.text().unwrap_or("").trim();
                td.types
                    .push(TypeName::parse(text).ok_or_else(|| format!("type {text:?}"))?);
            }
            "NumberQualifiers" => {
                td.number = Some(NumberQualifiers {
                    digits: num(c, "Digits")?,
                    fraction_digits: num(c, "FractionDigits")?,
                    sign: match leaf(c, "AllowedSign") {
                        Some("Nonnegative") => AllowedSign::Nonnegative,
                        _ => AllowedSign::Any,
                    },
                });
            }
            "StringQualifiers" => {
                td.string = Some(StringQualifiers {
                    length: num(c, "Length")?,
                    allowed: match leaf(c, "AllowedLength") {
                        Some("Fixed") => AllowedLength::Fixed,
                        _ => AllowedLength::Variable,
                    },
                });
            }
            "DateQualifiers" => {
                td.date = Some(DateQualifiers {
                    fractions: match leaf(c, "DateFractions") {
                        Some("Date") => DateFractions::Date,
                        Some("Time") => DateFractions::Time,
                        _ => DateFractions::DateTime,
                    },
                });
            }
            other => return Err(format!("an element {other} in a value type")),
        }
    }
    Ok(td)
}

pub(crate) fn answer_value<'a, 'i>(root: Node<'a, 'i>, slot: usize) -> Option<Node<'a, 'i>> {
    let uo = |n: Node<'a, 'i>, local: &str| {
        n.children().find(|c| {
            c.is_element()
                && c.tag_name().namespace() == Some(NS_UO)
                && c.tag_name().name() == local
        })
    };
    let pchs = root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "pchs")?;
    let v = uo(uo(pchs, "structure")?, "v")?;
    let values = v.children().filter(|c| {
        c.is_element() && c.tag_name().namespace() == Some(NS_UO) && c.tag_name().name() == "v"
    });
    match v.attribute("fields") {
        Some(f) => {
            let at = f.split_whitespace().position(|x| x.parse() == Ok(slot))?;
            values.into_iter().nth(at)
        }
        None => values.into_iter().nth(slot),
    }
}

pub(crate) fn same(sent: &TypeDescription, after: &TypeDescription) -> bool {
    let types = |td: &TypeDescription| {
        let mut t: Vec<String> = td.types.iter().map(TypeName::to_string).collect();
        t.sort();
        t
    };
    let quals = |td: &TypeDescription| {
        let all = elements(td, |_| String::new());
        all.replace("<v8:Type></v8:Type>", "")
    };
    types(sent) == types(after) && quals(sent) == quals(after)
}

fn ru<T: PartialEq>(words: &[(&'static str, &'static str, T)], v: T) -> &'static str {
    words
        .iter()
        .find(|(_, _, x)| *x == v)
        .map_or("", |(ru, _, _)| *ru)
}

pub(crate) fn text_of(td: &TypeDescription) -> String {
    if td.types.is_empty() {
        return "(empty)".to_string();
    }
    td.types
        .iter()
        .map(|t| match (t.ns(), t.local()) {
            (NS_XS, "string") => match td.string {
                Some(q) if q.allowed == AllowedLength::Fixed => {
                    format!("Строка({}, {})", q.length, ru(LENGTHS, q.allowed))
                }
                Some(q) if q.length > 0 => format!("Строка({})", q.length),
                _ => "Строка".to_string(),
            },
            (NS_XS, "decimal") => match td.number {
                Some(q) if q.sign == AllowedSign::Nonnegative => format!(
                    "Число({}, {}, {})",
                    q.digits,
                    q.fraction_digits,
                    ru(SIGNS, q.sign)
                ),
                Some(q) if q.digits > 0 => format!("Число({}, {})", q.digits, q.fraction_digits),
                _ => "Число".to_string(),
            },
            (NS_XS, "dateTime") => match td.date.map(|q| q.fractions) {
                Some(f) if f != DateFractions::DateTime => format!("Дата({})", ru(FRACTIONS, f)),
                _ => "Дата".to_string(),
            },
            (NS_XS, "boolean") => "Булево".to_string(),
            (NS_CONFIG, local) => local.to_string(),
            _ => t.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
