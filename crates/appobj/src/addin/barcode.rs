use super::image;
use bsl_prim::{Number, Str, fold_name};
use bsl_stdlib::bind::{arg_i64, arg_str};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, Value,
};
use std::any::Any;
use std::cell::RefCell;

pub(crate) const BUILTIN_FONT: &str = "Builtin";

pub(crate) const CLASS: &str = "Barcode";

const TYPE_EAN13: i64 = 1;
const TYPE_CODE39: i64 = 3;

fn prop_set_error() -> HostError {
    HostError::text(
        "Ошибка установки свойства внешней компоненты",
        "An error occurred when setting the add-in property",
    )
}

fn refuse(member: &str) -> HostError {
    HostError::not_implemented("AddIn.Barcode", member)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum P {
    CodeType,
    Auto,
    Value,
    HasCheck,
    ShowCheck,
    ShowText,
    Font,
    FontSize,
    TextColor,
    BgColor,
    BarColor,
    Transparent,
    Rotation,
    TextAlign,
    TextPosition,
    BarAlign,
    HOffset,
    VOffset,
    Margin,
    Columns,
    Rows,
    Aspect,
    MinWidth,
    MinHeight,
    Graphics,
    FontCount,
    Width,
    Height,
    CheckChar,
    CodeText,
}

const PROPS: &[(&str, &str, P)] = &[
    ("ТипКода", "CodeType", P::CodeType),
    ("АвтоТип", "CodeAuto", P::Auto),
    ("ЗначениеКода", "CodeValue", P::Value),
    ("СодержитКС", "", P::HasCheck),
    ("ВидимостьКС", "", P::ShowCheck),
    ("ОтображатьТекст", "", P::ShowText),
    ("Шрифт", "", P::Font),
    ("РазмерШрифта", "", P::FontSize),
    ("ЦветТекста", "", P::TextColor),
    ("ЦветФона", "", P::BgColor),
    ("ЦветПолос", "", P::BarColor),
    ("ПрозрачныйФон", "", P::Transparent),
    ("УголПоворота", "", P::Rotation),
    ("ОриентацияТекста", "", P::TextAlign),
    ("ПоложениеТекста", "", P::TextPosition),
    ("ВыравниваниеКода", "", P::BarAlign),
    ("ГорСмещение", "", P::HOffset),
    ("ВертСмещение", "", P::VOffset),
    ("РазмерКрая", "", P::Margin),
    ("КоличествоСтолбцов", "", P::Columns),
    ("КоличествоСтрок", "", P::Rows),
    ("Пропорции", "", P::Aspect),
    ("МинимальнаяШиринаКода", "", P::MinWidth),
    ("МинимальнаяВысотаКода", "", P::MinHeight),
    ("ГрафикаУстановлена", "", P::Graphics),
    ("КоличествоШрифтов", "", P::FontCount),
    ("Ширина", "Width", P::Width),
    ("Высота", "Height", P::Height),
    ("КонтрольныйСимвол", "", P::CheckChar),
    ("ТекстКода", "", P::CodeText),
];

const METHODS: &[(&str, u16)] = &[
    ("ПолучитьШтрихкод", 0),
    ("НайтиШрифт", 1),
    ("ШрифтПоИндексу", 1),
];

fn writable(p: P) -> bool {
    !matches!(
        p,
        P::MinWidth | P::MinHeight | P::Graphics | P::FontCount | P::CheckChar | P::CodeText
    )
}

#[derive(Clone, Debug)]
struct Code {
    kind: i64,
    text: String,
    check: String,
}

struct State {
    code_type: i64,
    auto: bool,
    has_check: bool,
    show_check: bool,
    show_text: bool,
    font: String,
    font_size: Value,
    numbers: Vec<(P, i64)>,
    transparent: bool,
    aspect: String,
    width: Value,
    height: Value,
    code: Code,
    drawn_height: Option<Value>,
}

pub(crate) struct Barcode {
    ty: TypeId,
    state: RefCell<State>,
}

fn num(n: i64) -> Value {
    Value::Number(Number::from_i64(n))
}

fn int_of(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.to_i64().filter(|i| Number::from_i64(*i) == *n),
        _ => None,
    }
}

fn code_of(value: &str, auto: bool, code_type: i64, has_check: bool) -> Result<Code, bool> {
    let digits: Option<Vec<u8>> = value
        .bytes()
        .map(|b| b.is_ascii_digit().then(|| b - b'0'))
        .collect();
    let ean = |d: &[u8]| -> Code {
        let c = image::ean13_check(d);
        let mut text: String = d.iter().take(12).map(|x| char::from(b'0' + x)).collect();
        text.push(char::from(b'0' + c));
        Code {
            kind: TYPE_EAN13,
            text,
            check: char::from(b'0' + c).to_string(),
        }
    };
    let code39 = || Code {
        kind: TYPE_CODE39,
        text: value.to_owned(),
        check: String::new(),
    };
    if !auto {
        return match &digits {
            Some(d)
                if code_type == TYPE_EAN13
                    && d.len() == 13
                    && has_check
                    && Some(&image::ean13_check(d)) == d.get(12) =>
            {
                Ok(ean(d))
            }
            _ => Err(false),
        };
    }
    match (&digits, value.len(), has_check) {
        (Some(d), 13, true) if Some(&image::ean13_check(d)) == d.get(12) => Ok(ean(d)),
        (Some(_), 13, true) | (Some(_), 9, false) => Ok(code39()),
        (Some(d), 12, false) => Ok(ean(d)),
        (Some(_), 2, false) => Err(true),
        (None, n, false) if n >= 3 && value.bytes().all(|b| b.is_ascii_uppercase()) => Ok(code39()),
        _ => Err(false),
    }
}

impl Barcode {
    pub(crate) fn new(ty: TypeId) -> Barcode {
        let numbers = [
            (P::TextColor, 0),
            (P::BgColor, 0),
            (P::BarColor, 0),
            (P::Rotation, 0),
            (P::TextAlign, 4),
            (P::TextPosition, 0),
            (P::BarAlign, 2),
            (P::HOffset, 0),
            (P::VOffset, 0),
            (P::Margin, 0),
            (P::Columns, 0),
            (P::Rows, 0),
        ]
        .into_iter()
        .collect();
        Barcode {
            ty,
            state: RefCell::new(State {
                code_type: TYPE_EAN13,
                auto: true,
                has_check: false,
                show_check: true,
                show_text: true,
                font: "Arial".to_owned(),
                font_size: num(10),
                numbers,
                transparent: false,
                aspect: "1:4".to_owned(),
                width: num(150),
                height: num(100),
                code: Code {
                    kind: TYPE_EAN13,
                    text: "1234567890128".to_owned(),
                    check: "8".to_owned(),
                },
                drawn_height: None,
            }),
        }
    }

    fn min_width(code: &Code) -> i64 {
        i64::from(if code.kind == TYPE_EAN13 {
            image::EAN13_WIDTH
        } else {
            image::code39_width(code.text.chars().count())
        })
    }

    fn read(&self, p: P) -> CallResult<Value> {
        let s = self.state.borrow();
        Ok(match p {
            P::CodeType => num(s.code_type),
            P::Auto => Value::Bool(s.auto),
            P::Value => {
                return Err(HostError::key("bsl:IDS_RTE_PROP_NONREADABLE")
                    .with_arg("ЗначениеКода")
                    .into());
            }
            P::HasCheck => Value::Bool(s.has_check),
            P::ShowCheck => Value::Bool(s.show_check),
            P::ShowText => Value::Bool(s.show_text),
            P::Font => Value::from(s.font.as_str()),
            P::FontSize => s.font_size.clone(),
            P::Transparent => Value::Bool(s.transparent),
            P::Aspect => Value::from(s.aspect.as_str()),
            P::MinWidth => num(Self::min_width(&s.code)),
            P::MinHeight => match &s.drawn_height {
                Some(h) => h.clone(),
                None => num(if s.code.kind == TYPE_EAN13 { 2 } else { 1 }),
            },
            P::Graphics => Value::Bool(true),
            P::FontCount => num(1),
            P::Width => s.width.clone(),
            P::Height => s.height.clone(),
            P::CheckChar => Value::from(s.code.check.as_str()),
            P::CodeText => Value::from(s.code.text.as_str()),
            other => s
                .numbers
                .iter()
                .find(|(q, _)| *q == other)
                .map(|(_, v)| num(*v))
                .ok_or_else(|| refuse(name_of(other)))?,
        })
    }

    fn write(&self, p: P, v: Value) -> CallResult<()> {
        let name = name_of(p);
        let mut s = self.state.borrow_mut();
        let boolean = |v: &Value| match v {
            Value::Bool(b) => Ok(*b),
            _ => Err(refuse(&format!("{name} (значение не булево)"))),
        };
        match p {
            P::Auto => s.auto = boolean(&v)?,
            P::HasCheck => s.has_check = boolean(&v)?,
            P::ShowCheck => s.show_check = boolean(&v)?,
            P::ShowText => s.show_text = boolean(&v)?,
            P::Transparent => s.transparent = boolean(&v)?,
            P::Font => match &v {
                Value::String(f) => s.font = f.to_string_lossy(),
                _ => return Err(refuse("Шрифт (значение не строка)").into()),
            },
            P::CodeType => match int_of(&v) {
                Some(n @ (1 | 7)) => s.code_type = n,
                _ => return Err(refuse("ТипКода (значение вне наблюдений)").into()),
            },
            P::Value => {
                let Value::String(text) = &v else {
                    return Err(refuse("ЗначениеКода (значение не строка)").into());
                };
                let code = match code_of(&text.to_string_lossy(), s.auto, s.code_type, s.has_check)
                {
                    Ok(code) => code,
                    Err(true) => return Err(prop_set_error().into()),
                    Err(false) => {
                        return Err(refuse("ЗначениеКода (значение вне наблюдений)").into());
                    }
                };
                s.code_type = code.kind;
                s.code = code;
            }
            P::Rotation => match int_of(&v) {
                Some(n @ (0 | 90 | 180 | 270)) => set_number(&mut s, p, n),
                Some(_) => return Err(prop_set_error().into()),
                None => return Err(refuse("УголПоворота (значение не число)").into()),
            },
            P::Aspect => match &v {
                Value::String(a) => {
                    let a = a.to_string_lossy();
                    let ok = a.split_once(':').is_some_and(|(x, y)| {
                        !x.is_empty()
                            && !y.is_empty()
                            && x.bytes().chain(y.bytes()).all(|b| b.is_ascii_digit())
                    });
                    if !ok {
                        return Err(prop_set_error().into());
                    }
                    s.aspect = a;
                }
                _ => return Err(refuse("Пропорции (значение не строка)").into()),
            },
            P::Width | P::Height | P::FontSize => {
                if int_of(&v).is_none() {
                    return Err(refuse(&format!("{name} (значение не целое число)")).into());
                }
                match p {
                    P::Width => s.width = v,
                    P::Height => s.height = v,
                    _ => s.font_size = v,
                }
            }
            _ => match int_of(&v) {
                Some(n) => set_number(&mut s, p, n),
                None => return Err(refuse(&format!("{name} (значение не целое число)")).into()),
            },
        }
        Ok(())
    }

    fn picture(&self) -> CallResult<Value> {
        const MEMBER: &str = "ПолучитьШтрихкод";
        let (width, height, code) = {
            let s = self.state.borrow();
            let size = |v: &Value| {
                int_of(v)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0 && *n <= 4096)
            };
            let (Some(w), Some(h)) = (size(&s.width), size(&s.height)) else {
                return Err(refuse(&format!("{MEMBER} (размер вне наблюдений)")).into());
            };
            (w, h, s.code.clone())
        };
        let canvas = if i64::from(width) < Self::min_width(&code) {
            image::Canvas::new(width, height)
        } else {
            self.check_drawn(&code, height)?;
            let mut d = [0u8; 13];
            for (slot, b) in d.iter_mut().zip(code.text.bytes()) {
                *slot = b - b'0';
            }
            image::draw_ean13(&d, width, height)
        };
        let bytes = image::png(&canvas).map_err(|e| refuse(&format!("{MEMBER} ({e})")))?;
        self.state.borrow_mut().drawn_height = Some(num(i64::from(height)));
        Ok(bsl_stdlib::values::new_binary_data(bytes))
    }

    fn check_drawn(&self, code: &Code, height: u32) -> CallResult<()> {
        let s = self.state.borrow();
        let defaults = Barcode::new(self.ty);
        let d = defaults.state.borrow();
        let why = if code.kind != TYPE_EAN13 {
            Some("код не EAN-13")
        } else if int_of(&s.font_size) != Some(12) {
            Some("размер шрифта не 12")
        } else if !s.show_text || !s.show_check {
            Some("текст или контрольный символ скрыт")
        } else if s.transparent || s.aspect != d.aspect || s.numbers != d.numbers {
            Some("свойства картинки не по умолчанию")
        } else if height < 14 {
            Some("высота меньше 14")
        } else {
            None
        };
        match why {
            Some(why) => Err(refuse(&format!("ПолучитьШтрихкод ({why})")).into()),
            None => Ok(()),
        }
    }
}

fn set_number(s: &mut State, p: P, v: i64) {
    match s.numbers.iter_mut().find(|(q, _)| *q == p) {
        Some(slot) => slot.1 = v,
        None => s.numbers.push((p, v)),
    }
}

fn name_of(p: P) -> &'static str {
    PROPS
        .iter()
        .find(|(_, _, q)| *q == p)
        .map_or("", |(ru, _, _)| ru)
}

fn prop_at(m: MemberId) -> Option<P> {
    PROPS.get(m.0 as usize).map(|(_, _, p)| *p)
}

fn method_at(m: MemberId) -> Option<&'static str> {
    (m.0 as usize)
        .checked_sub(PROPS.len())
        .and_then(|i| METHODS.get(i))
        .map(|(n, _)| *n)
}

impl HostObject for Barcode {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let key = fold_name(name);
        if let Some(i) = PROPS.iter().position(|(ru, en, _)| {
            fold_name(ru) == key || (!en.is_empty() && fold_name(en) == key)
        }) {
            return u32::try_from(i).ok().map(MemberId);
        }
        METHODS
            .iter()
            .position(|(ru, _)| fold_name(ru) == key)
            .and_then(|i| u32::try_from(PROPS.len() + i).ok())
            .map(MemberId)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if let Some(p) = prop_at(m) {
            return Some(MemberKind::Property {
                readable: p != P::Value,
                writable: writable(p),
            });
        }
        let i = (m.0 as usize).checked_sub(PROPS.len())?;
        let (_, n) = METHODS.get(i)?;
        Some(MemberKind::Method {
            is_function: true,
            min_args: *n,
            max_args: Some(*n),
        })
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match prop_at(m) {
            Some(p) => self.read(p),
            None => Err(refuse("Получить").into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match prop_at(m) {
            Some(p) if writable(p) => self.write(p, v),
            Some(p) => Err(refuse(name_of(p)).into()),
            None => Err(refuse("Установить").into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match method_at(m) {
            Some("ПолучитьШтрихкод") => self.picture(),
            Some("НайтиШрифт") => {
                let name = arg_str(ex, args.first())?;
                Ok(Value::Bool(name.to_string_lossy() == BUILTIN_FONT))
            }
            Some("ШрифтПоИндексу") => match arg_i64(ex, args.first(), 1)? {
                0 => Ok(Value::from(BUILTIN_FONT)),
                _ => Err(refuse("ШрифтПоИндексу (индекс вне наблюдений)").into()),
            },
            Some(other) => Err(refuse(other).into()),
            None => Err(refuse("Вызвать").into()),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}
