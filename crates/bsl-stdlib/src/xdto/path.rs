use super::data::{DataObject, Item, XdtoData, value_from_text};
use super::{EProp, headed, plain_error, unsupported};
use crate::bind::{msg, to_number, with_other};
use bsl_lib::xdto::QName;
use bsl_prim::{Number, fold_name};
use bsl_vm::{CallError, CallResult, Cause, Execution, HostError, Value};
use std::rc::Rc;

pub(super) struct Place {
    pub object: Rc<DataObject>,
    pub prop: usize,
    up: Option<Rc<Place>>,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut next = self.up.take();
        while let Some(mut p) = next.and_then(Rc::into_inner) {
            next = p.up.take();
        }
    }
}

#[derive(Clone)]
pub(super) enum Found {
    Empty,
    Object(Rc<DataObject>),
    Value {
        ty: QName,
        lexical: String,
        value: Value,
    },
}

pub(super) enum End {
    Unknown,
    One(Found, Option<Rc<Place>>),
    List(Vec<(Found, Option<Rc<Place>>)>, Option<Rc<Place>>),
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Lexical,
    Syntax,
    Types,
}

const SYMBOL: [&str; 2] = [
    "Недопустимый символ в выражении",
    "Invalid character in expression",
];
const LITERAL: [&str; 2] = [
    "Незаконченный строковый литерал",
    "Incomplete string literal",
];
const INDEX: [&str; 2] = [
    "Ожидается индекс в массиве значений свойства",
    "Index expected in property value array",
];
const INTEGER: [&str; 2] = [
    "Ожидается целочисленная константа",
    "Integer constant expected",
];
const VALUE: [&str; 2] = ["Ожидается значение выражения", "Expression value expected"];
const BRACKET: [&str; 2] = ["Ожидается символ ']'", "Expecting ']'"];
const BOOLEAN: [&str; 2] = [
    "Ожидается значение типа Булево",
    "Boolean type value expected",
];
const PLAIN: [&str; 2] = ["", ""];

fn text(ru: &str, en: &str) -> HostError {
    with_other(HostError::text(ru, en), false)
}

pub(super) fn unknown(name: &str) -> CallError {
    text(
        &format!("Неизвестное свойство:\nСвойство '{name}' не обнаружено"),
        &format!("Unknown property:\nProperty '{name}' not found"),
    )
    .into()
}

pub(super) fn list_mismatch(ep: &EProp, is_list: bool) -> CallError {
    let name = &ep.prop.name;
    let (ru, en) = if is_list {
        ("Свойство является списковым", "It is a list property")
    } else {
        (
            "Свойство не является списковым",
            "It is not a list property",
        )
    };
    text(
        &format!("Несоответствие свойства и элемента данных XDTO:\nСвойство: '{name}'\n{ru}"),
        &format!("Different property and XDTO data item:\nProperty: '{name}'\n{en}"),
    )
    .into()
}

pub(super) fn unfit(path: &str) -> CallError {
    text(
        &format!("Ошибка вычисления выражения XPath:\nXPath выражение: {path}"),
        &format!("XPath expression calculation error:\nXPath expression: {path}"),
    )
    .into()
}

pub(super) fn above(path: &str) -> CallError {
    unsupported(&format!("путь к владельцу объекта XDTO: {path}")).into()
}

pub(super) fn find(o: &DataObject, name: &str) -> Option<usize> {
    o.eps.iter().position(|p| p.prop.name == name).or_else(|| {
        let f = fold_name(name);
        o.eps.iter().position(|p| fold_name(&p.prop.name) == f)
    })
}

fn found(it: &Item) -> Found {
    match it {
        Item::Obj(o) => Found::Object(o.clone()),
        Item::Data(XdtoData::Value {
            ty, lexical, value, ..
        }) => Found::Value {
            ty: ty.clone(),
            lexical: lexical.clone(),
            value: value.clone(),
        },
        Item::Data(_) => Found::Empty,
    }
}

fn held(ex: &mut Execution, o: &DataObject, i: usize) -> CallResult<Vec<Found>> {
    let Some(ep) = o.eps.get(i) else {
        return Ok(Vec::new());
    };
    let n = o.count_of(&ep.prop.name) as u64;
    ex.charge(1 + n)?;
    ex.reserve(n.saturating_mul(std::mem::size_of::<Found>() as u64))?;
    Ok(o.props
        .borrow()
        .iter()
        .find(|(name, _)| name == &ep.prop.name)
        .map(|(_, items)| items.iter().map(found).collect())
        .unwrap_or_default())
}

pub(super) fn single(ex: &mut Execution, o: &DataObject, i: usize) -> CallResult<Found> {
    if let Some(f) = held(ex, o, i)?.into_iter().next() {
        return Ok(f);
    }
    let Some(ep) = o.eps.get(i) else {
        return Ok(Found::Empty);
    };
    match ep.prop.default.as_deref() {
        Some(d) if !super::is_any(&ep.prop.ty) => {
            let mut data = value_from_text(ex, &o.factory.model, &ep.prop.ty, d, false)?;
            Ok(match data.take_value() {
                Some((ty, lexical, value)) => Found::Value { ty, lexical, value },
                None => Found::Empty,
            })
        }
        _ => Ok(Found::Empty),
    }
}

#[derive(Clone, PartialEq)]
enum Token {
    End,
    Slash,
    Dot,
    Up,
    Open,
    Close,
    Equal,
    Other,
    Name(String),
    Text(String),
    Number(String),
    Space,
}

enum Literal {
    Text(String),
    Number(Number),
    Bool(bool),
}

struct Reader<'a> {
    path: &'a str,
    chars: Vec<char>,
    at: usize,
    start: i64,
    token: Token,
    end: End,
}

pub(super) fn resolve(ex: &mut Execution, o: &Rc<DataObject>, path: &str) -> CallResult<End> {
    ex.charge(1 + path.len() as u64)?;
    ex.reserve((path.len() as u64).saturating_mul(4))?;
    let mut r = Reader {
        path,
        chars: path.chars().collect(),
        at: 0,
        start: 0,
        token: Token::End,
        end: End::One(Found::Object(o.clone()), None),
    };
    r.next()?;
    if r.token == Token::Slash {
        return Err(above(path));
    }
    r.steps(ex)?;
    r.steps(ex)?;
    Ok(r.end)
}

impl Reader<'_> {
    fn fault<T>(&self, fault: Fault, at: i64, note: [&str; 2]) -> CallResult<T> {
        let (ru, en) = match fault {
            Fault::Lexical => (
                "Лексическая ошибка в выражении",
                "Lexical error in expression",
            ),
            Fault::Syntax => (
                "Ошибка компиляции выражения",
                "Expression compilation error",
            ),
            Fault::Types => (
                "Несоответствие типов при вычислении выражения",
                "Type mismatch in expression calculation",
            ),
        };
        let path = self.path;
        let cause = text(
            &format!("{ru}:\n\t{path}\n\tПозиция: {at}\n{}", note[0]),
            &format!("{en}:\n\t{path}\n\tPosition: {at}\n{}", note[1]),
        );
        Err(text(
            "Ошибка вычисления выражения XPath",
            "XPath expression calculation error",
        )
        .caused_by(Cause::Host(Box::new(cause)))
        .into())
    }

    fn here<T>(&self, fault: Fault, note: [&str; 2]) -> CallResult<T> {
        self.fault(fault, self.start, note)
    }

    fn run(&mut self, f: impl Fn(char) -> bool) -> String {
        let rest = self.chars.get(self.at..).unwrap_or_default();
        let s: String = rest.iter().copied().take_while(|c| f(*c)).collect();
        self.at += s.chars().count();
        s
    }

    fn next(&mut self) -> CallResult<()> {
        self.start = self.at as i64;
        let Some(c) = self.chars.get(self.at).copied() else {
            self.start = -1;
            self.token = Token::End;
            return Ok(());
        };
        let after = self.chars.get(self.at + 1).copied();
        self.token = match c {
            '.' if after == Some('.') => {
                self.at += 2;
                Token::Up
            }
            '!' if after.is_some() => {
                self.at += 2;
                Token::Other
            }
            '/' | '.' | '[' | ']' | '=' => {
                self.at += 1;
                match c {
                    '/' => Token::Slash,
                    '.' => Token::Dot,
                    '[' => Token::Open,
                    ']' => Token::Close,
                    _ => Token::Equal,
                }
            }
            '\'' | '"' => {
                self.at += 1;
                let mut s = String::new();
                loop {
                    let mut next = self.chars.get(self.at).copied();
                    if next == Some(c) {
                        self.at += 1;
                        break;
                    }
                    if next == Some('\\') {
                        self.at += 1;
                        next = self.chars.get(self.at).copied();
                    }
                    let Some(x) = next else {
                        return self.fault(Fault::Lexical, self.at as i64, LITERAL);
                    };
                    s.push(x);
                    self.at += 1;
                }
                Token::Text(s)
            }
            c if c.is_whitespace() => {
                self.run(char::is_whitespace);
                Token::Space
            }
            c if c.is_alphabetic() || c == '_' => {
                Token::Name(self.run(|c| c.is_alphanumeric() || c == '_'))
            }
            c if c.is_ascii_digit() => {
                let mut s = self.run(|c| c.is_ascii_digit());
                let fraction = self
                    .chars
                    .get(self.at + 1)
                    .is_some_and(char::is_ascii_digit);
                if self.chars.get(self.at) == Some(&'.') && fraction {
                    self.at += 1;
                    s.push('.');
                    s.push_str(&self.run(|c| c.is_ascii_digit()));
                }
                Token::Number(s)
            }
            _ => return self.here(Fault::Lexical, SYMBOL),
        };
        Ok(())
    }

    fn skip(&mut self) -> CallResult<()> {
        while self.token == Token::Space {
            self.next()?;
        }
        Ok(())
    }

    fn steps(&mut self, ex: &mut Execution) -> CallResult<()> {
        loop {
            self.step(ex)?;
            self.skip()?;
            if self.token != Token::Slash {
                return Ok(());
            }
            self.next()?;
        }
    }

    fn step(&mut self, ex: &mut Execution) -> CallResult<()> {
        let name = match &self.token {
            Token::End => return Ok(()),
            Token::Dot => return self.next(),
            Token::Up => {
                self.up()?;
                return self.next();
            }
            Token::Name(n) => n.clone(),
            _ => return self.here(Fault::Syntax, PLAIN),
        };
        self.by_name(ex, &name)?;
        self.next()?;
        match self.token {
            Token::Open => {
                self.next()?;
                self.skip()?;
                match &self.token {
                    Token::Number(n) => {
                        let n = Number::parse(n)
                            .filter(Number::is_integer)
                            .and_then(|n| n.to_i64());
                        let Some(n) = n else {
                            return self.here(Fault::Syntax, INTEGER);
                        };
                        self.index(n - 1)?;
                        self.next()?;
                    }
                    _ => self.condition(ex)?,
                }
                self.skip()?;
                if self.token != Token::Close {
                    return self.here(Fault::Syntax, BRACKET);
                }
                self.next()
            }
            Token::Dot => {
                self.next()?;
                let Token::Number(n) = &self.token else {
                    return self.here(Fault::Syntax, INDEX);
                };
                let Ok(n) = n.parse::<i64>() else {
                    return self.here(Fault::Syntax, INTEGER);
                };
                self.index(n)?;
                self.next()
            }
            _ => Ok(()),
        }
    }

    fn up(&mut self) -> CallResult<()> {
        self.end = match &self.end {
            End::One(Found::Object(_), Some(p)) => {
                End::One(Found::Object(p.object.clone()), p.up.clone())
            }
            End::One(Found::Object(_), None) => return Err(above(self.path)),
            _ => return self.here(Fault::Types, PLAIN),
        };
        Ok(())
    }

    fn by_name(&mut self, ex: &mut Execution, name: &str) -> CallResult<()> {
        let end = match &self.end {
            End::One(Found::Object(o), up) => match find(o, name) {
                None => End::Unknown,
                Some(i) => {
                    let place = Some(Rc::new(Place {
                        object: o.clone(),
                        prop: i,
                        up: up.clone(),
                    }));
                    if o.eps.get(i).is_some_and(EProp::is_list) {
                        let all = held(ex, o, i)?;
                        End::List(all.into_iter().map(|f| (f, place.clone())).collect(), place)
                    } else {
                        End::One(single(ex, o, i)?, place)
                    }
                }
            },
            End::List(all, _) => {
                let mut out = Vec::new();
                for (f, up) in all {
                    let Found::Object(o) = f else { continue };
                    let Some(i) = find(o, name) else { continue };
                    let place = Some(Rc::new(Place {
                        object: o.clone(),
                        prop: i,
                        up: up.clone(),
                    }));
                    if o.eps.get(i).is_some_and(EProp::is_list) {
                        out.extend(held(ex, o, i)?.into_iter().map(|f| (f, place.clone())));
                    } else {
                        out.push((single(ex, o, i)?, place));
                    }
                }
                End::List(out, None)
            }
            _ => return self.here(Fault::Types, PLAIN),
        };
        self.end = end;
        Ok(())
    }

    fn index(&mut self, i: i64) -> CallResult<()> {
        let End::List(all, whole) = &self.end else {
            return self.here(Fault::Types, PLAIN);
        };
        let Some((f, place)) = usize::try_from(i).ok().and_then(|i| all.get(i)) else {
            return Err(plain_error(msg::XDTO_OUT_OF_BOUNDS).into());
        };
        let place = if matches!(f, Found::Empty) {
            whole.clone()
        } else {
            place.clone()
        };
        self.end = End::One(f.clone(), place);
        Ok(())
    }

    fn condition(&mut self, ex: &mut Execution) -> CallResult<()> {
        let Token::Name(name) = self.token.clone() else {
            return self.here(Fault::Syntax, PLAIN);
        };
        self.next()?;
        self.skip()?;
        let equal = match self.token {
            Token::Equal => true,
            Token::Other => false,
            _ => return Ok(()),
        };
        self.next()?;
        self.skip()?;
        let literal = match &self.token {
            Token::Text(s) => Literal::Text(s.clone()),
            Token::Number(n) => match Number::parse(n) {
                Some(n) => Literal::Number(n),
                None => return self.here(Fault::Syntax, VALUE),
            },
            Token::Name(n) if n.eq_ignore_ascii_case("true") => Literal::Bool(true),
            Token::Name(n) if n.eq_ignore_ascii_case("false") => Literal::Bool(false),
            Token::Name(_) => return self.here(Fault::Types, BOOLEAN),
            _ => return self.here(Fault::Syntax, VALUE),
        };
        let end = match &self.end {
            End::One(Found::Object(o), _) => {
                let good = match find(o, &name) {
                    None => false,
                    Some(i) if o.eps.get(i).is_some_and(EProp::is_list) => {
                        let mut all = true;
                        for f in held(ex, o, i)? {
                            all = all && meets(ex, &f, equal, &literal)?;
                        }
                        all
                    }
                    Some(i) => {
                        let f = single(ex, o, i)?;
                        meets(ex, &f, equal, &literal)?
                    }
                };
                (!good).then_some(End::Unknown)
            }
            End::List(all, _) => {
                let mut out = Vec::new();
                for (f, place) in all {
                    let Found::Object(o) = f else { continue };
                    let Some(i) = find(o, &name) else { continue };
                    let Some(value) = held(ex, o, i)?.into_iter().next() else {
                        continue;
                    };
                    if let Some(ep) = o.eps.get(i).filter(|p| p.is_list()) {
                        return Err(list_mismatch(ep, true));
                    }
                    if meets(ex, &value, equal, &literal)? {
                        out.push((f.clone(), place.clone()));
                    }
                }
                (out.len() != all.len()).then_some(End::List(out, None))
            }
            End::Unknown => return self.here(Fault::Types, PLAIN),
            End::One(..) => None,
        };
        if let Some(end) = end {
            self.end = end;
        }
        self.next()
    }
}

fn meets(ex: &mut Execution, f: &Found, equal: bool, literal: &Literal) -> CallResult<bool> {
    let Found::Value { lexical, value, .. } = f else {
        return Ok(false);
    };
    ex.charge(1)?;
    let same = match literal {
        Literal::Text(t) => Some(t == lexical),
        Literal::Number(n) => match to_number(ex, value) {
            Ok(v) => Some(&v == n),
            Err(CallError::Host(_)) => None,
            Err(e) => return Err(e),
        },
        Literal::Bool(b) => match value {
            Value::Bool(v) => Some(v == b),
            Value::Number(v) => Some(!v.is_zero() == *b),
            Value::String(_) => {
                return Err(unsupported("условие пути XDTO: строка и true или false").into());
            }
            _ => None,
        },
    };
    Ok(same == Some(equal))
}

pub(super) fn not_settable(ex: &Execution, ep: &EProp, of_objects: bool) -> CallError {
    let ru = matches!(ex.lang(), platform_catalog::messages::Lang::Ru);
    let ty = ep.prop.ty.clark();
    let body = match (of_objects, ru) {
        (true, true) => format!(
            "Тип '{ty}' не найден\nЗначение не может быть установлено свойству, имеющему объектный тип"
        ),
        (true, false) => {
            format!("The '{ty}' type not found\nCannot set value to object type property")
        }
        (false, true) => "Свойство является списковым".to_string(),
        (false, false) => "It is a list property".to_string(),
    };
    headed(msg::XDTO_TYPE_MISMATCH, &body).into()
}
