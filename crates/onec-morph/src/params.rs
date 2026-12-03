use crate::{Error, Native};

pub const CASE_NAMES: [&str; 6] = [
    "Именительный",
    "Родительный",
    "Дательный",
    "Винительный",
    "Творительный",
    "Предложный",
];
const CASE_NAMES_EN: [&str; 6] = [
    "Nominative",
    "Genitive",
    "Dative",
    "Accusative",
    "Instrumental",
    "Prepositional",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    Number,
    Words,
    WithEnding,
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cardinal,
    Ordinal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender {
    Masculine,
    Feminine,
}

#[derive(Debug, Default)]
pub struct Params {
    pub case: Option<usize>,
    pub presentation: Option<Presentation>,
    pub kind: Option<Kind>,
    pub gender: Option<Gender>,
    pub locale: bool,
}

fn unsupported(key: &str) -> Error {
    Error::Native(Native::BadParameterValue(key.to_string()))
}

pub fn parse(s: Option<&str>) -> Result<Params, Error> {
    let mut p = Params::default();
    for part in s.unwrap_or("").split(';') {
        if part.trim().is_empty() {
            continue;
        }
        let Some((k, v)) = part.split_once('=') else {
            return Err(Error::Refused(format!("parameter {part:?}")));
        };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "ПД" | "CS" => {
                let i = CASE_NAMES
                    .iter()
                    .position(|c| *c == v)
                    .or_else(|| CASE_NAMES_EN.iter().position(|c| *c == v))
                    .ok_or_else(|| unsupported("ПД"))?;
                p.case = Some(i);
            }
            "ПЧ" | "NP" => {
                p.presentation = Some(match v {
                    "Число" | "Number" => Presentation::Number,
                    "ЧислоПрописью" | "NumberInWords" => Presentation::Words,
                    "ЧислоСОкончанием" | "NumberWithEnding" => {
                        Presentation::WithEnding
                    }
                    "Авто" | "Auto" => Presentation::Auto,
                    _ => return Err(unsupported("ПЧ")),
                });
            }
            "ЧС" | "NM" => {
                p.kind = Some(match v {
                    "Количественное" | "Cardinal" => Kind::Cardinal,
                    "Порядковое" | "Ordinal" => Kind::Ordinal,
                    _ => return Err(unsupported("ЧС")),
                });
            }
            "ПЛ" | "GN" => {
                p.gender = Some(match v {
                    "Мужской" | "Masculine" => Gender::Masculine,
                    "Женский" | "Feminine" => Gender::Feminine,
                    _ => return Err(unsupported("ПЛ")),
                });
            }
            "Л" | "L" => match v {
                "ru_RU" => p.locale = true,
                "" | "en_US" => return Err(unsupported("Л")),
                _ => return Err(Error::Refused(format!("locale {v:?}"))),
            },
            _ => return Err(Error::Refused(format!("parameter {k:?}"))),
        }
    }
    Ok(p)
}
