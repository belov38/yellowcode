use bsl_prim::{BslDate, Number, RoundMode};
use bsl_vm::{Arg, CallResult, Cause, CmpOp, Execution, HostError, Value};
use query::fold;
use query_syntax::Kw;

use crate::compose::{enum_name, filled, get, is, items_of, no, text};

enum Outcome {
    Value(Value),
    Unapplied,
    Deferred,
}

enum Fail {
    Text(Option<String>),
    Computed(String),
    Missing(String),
    Refused(String),
    Raised(bsl_vm::CallError),
}

impl From<bsl_vm::CallError> for Fail {
    fn from(e: bsl_vm::CallError) -> Self {
        Fail::Raised(e)
    }
}

impl From<bsl_vm::Exception> for Fail {
    fn from(e: bsl_vm::Exception) -> Self {
        Fail::Raised(e.into())
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(String),
    Str(String),
    Word(String),
    Param(String),
    Op(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug)]
enum Ex {
    Lit(Value),
    Param(String),
    Predefined(String),
    Neg(Box<Ex>),
    Plus(Box<Ex>),
    Not(Box<Ex>),
    Bin(Op, Box<Ex>, Box<Ex>),
    In(Box<Ex>, Vec<Ex>, bool),
    Like(Box<Ex>, Box<Ex>, bool),
    IsNull(Box<Ex>, bool),
    Case(Option<Box<Ex>>, Vec<(Ex, Ex)>, Option<Box<Ex>>),
    Call(&'static str, Vec<Ex>),
    External,
    Field,
}

fn upper(s: &str) -> String {
    s.to_uppercase()
}

fn tokens(text: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while let Some(&ch) = c.get(i) {
        let run = |from: usize, f: &dyn Fn(char) -> bool| -> String {
            c.get(from..)
                .unwrap_or_default()
                .iter()
                .take_while(|x| f(**x))
                .collect()
        };
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() {
            let s = run(i, &|x| x.is_ascii_digit() || x == '.');
            i += s.chars().count();
            out.push(Tok::Num(s));
        } else if ch == '"' {
            let mut s = String::new();
            i += 1;
            loop {
                match (c.get(i), c.get(i + 1)) {
                    (Some('"'), Some('"')) => {
                        s.push('"');
                        i += 2;
                    }
                    (Some('"'), _) => {
                        i += 1;
                        break;
                    }
                    (Some(x), _) => {
                        s.push(*x);
                        i += 1;
                    }
                    (None, _) => return None,
                }
            }
            out.push(Tok::Str(s));
        } else if ch == '&' {
            let s = run(i + 1, &|x| word(x) || x == '.');
            if s.is_empty() {
                return None;
            }
            i += 1 + s.chars().count();
            out.push(Tok::Param(s));
        } else if word(ch) {
            let s = run(i, &|x| word(x) || x == '.');
            i += s.chars().count();
            out.push(Tok::Word(s));
        } else {
            let two: String = [Some(ch), c.get(i + 1).copied()].iter().flatten().collect();
            let op = ["<>", "<=", ">="]
                .into_iter()
                .find(|o| *o == two)
                .or_else(|| {
                    ["+", "-", "*", "/", "=", "<", ">", "(", ")", ","]
                        .into_iter()
                        .find(|o| o.starts_with(ch))
                })?;
            i += op.len();
            out.push(Tok::Op(op));
        }
    }
    Some(out)
}

const FUNCTIONS: &[(&str, &str, usize, usize)] = &[
    ("НАЧАЛОПЕРИОДА", "BEGINOFPERIOD", 2, 2),
    ("КОНЕЦПЕРИОДА", "ENDOFPERIOD", 2, 2),
    ("ДОБАВИТЬКДАТЕ", "DATEADD", 3, 3),
    ("РАЗНОСТЬДАТ", "DATEDIFF", 3, 3),
    ("ТЕКУЩАЯДАТА", "CURRENTDATE", 0, 0),
    ("ГОД", "YEAR", 1, 1),
    ("КВАРТАЛ", "QUARTER", 1, 1),
    ("МЕСЯЦ", "MONTH", 1, 1),
    ("ДЕНЬГОДА", "DAYOFYEAR", 1, 1),
    ("ДЕНЬ", "DAY", 1, 1),
    ("НЕДЕЛЯ", "WEEK", 1, 1),
    ("ДЕНЬНЕДЕЛИ", "WEEKDAY", 1, 1),
    ("ЧАС", "HOUR", 1, 1),
    ("ПОДСТРОКА", "SUBSTRING", 3, 3),
    ("ДЛИНАСТРОКИ", "STRINGLENGTH", 1, 1),
    ("ФОРМАТ", "FORMAT", 2, 2),
    ("НСТР", "NSTR", 1, 2),
    ("ЦЕЛ", "INT", 1, 1),
    ("ОКР", "ROUND", 1, 2),
    ("ВРЕГ", "UPPER", 1, 1),
    ("СОКРЛП", "TRIMALL", 1, 1),
    ("ЛЕВ", "LEFT", 2, 2),
    ("СТРЗАМЕНИТЬ", "STRREPLACE", 3, 3),
    ("ТИПЗНАЧЕНИЯ", "VALUETYPE", 1, 1),
    ("ТИП", "TYPE", 1, 1),
    ("ЕСТЬNULL", "ISNULL", 2, 2),
    ("ЗНАЧЕНИЕЗАПОЛНЕНО", "VALUEISFILLED", 1, 1),
    ("СТРОКА", "STRING", 1, 1),
];

const OTHER: &[&str] = &[
    "МИНУТА",
    "СЕКУНДА",
    "ПРАВ",
    "СОКРЛ",
    "СОКРП",
    "НРЕГ",
    "СТРНАЙТИ",
    "ВЫРАЗИТЬ",
    "POW",
    "SQRT",
    "EXP",
    "LOG",
    "LOG10",
    "SIN",
    "COS",
    "TAN",
    "ASIN",
    "ACOS",
    "ATAN",
    "ПРЕДСТАВЛЕНИЕ",
    "УНИКАЛЬНЫЙИДЕНТИФИКАТОР",
    "ПОЛУЧИТЬНАВИГАЦИОННУЮССЫЛКУ",
];
const AGGREGATES: &[&str] = &[
    "СУММА",
    "КОЛИЧЕСТВО",
    "МИНИМУМ",
    "МАКСИМУМ",
    "СРЕДНЕЕ",
    "SUM",
    "COUNT",
    "MIN",
    "MAX",
    "AVG",
    "МАССИВ",
    "УРОВЕНЬ",
    "УРОВЕНЬВГРУППИРОВКЕ",
    "НОМЕРПОПОРЯДКУ",
    "НОМЕРПОПОРЯДКУВГРУППИРОВКЕ",
];

const MAX_EXPRESSION_DEPTH: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Or,
    And,
    Not,
    Comparison,
    Sum,
    Product,
    Unary,
}

impl Level {
    fn tighter(self) -> Self {
        match self {
            Self::Or => Self::And,
            Self::And => Self::Not,
            Self::Not | Self::Comparison => Self::Sum,
            Self::Sum => Self::Product,
            Self::Product | Self::Unary => Self::Unary,
        }
    }
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
    height: usize,
}

type Parsed<T> = Result<T, Fail>;

fn syntax() -> Fail {
    Fail::Text(Some("Синтаксическая ошибка".to_string()))
}

fn too_deep() -> Fail {
    Fail::Refused(format!(
        "вложенность выражения больше {MAX_EXPRESSION_DEPTH}"
    ))
}

fn bad_args(name: &str) -> String {
    format!("Неверные параметры \"{}\"", shown_name(name))
}

fn shown_name(name: &str) -> String {
    for (up, shown) in [
        ("НАЧАЛОПЕРИОДА", "НачалоПериода"),
        ("КОНЕЦПЕРИОДА", "КонецПериода"),
        ("ДОБАВИТЬКДАТЕ", "ДобавитьКДате"),
        ("РАЗНОСТЬДАТ", "ДобавитьКДате"),
        ("ТЕКУЩАЯДАТА", "ТекущаяДата"),
        ("ДАТАВРЕМЯ", "ДатаВремя"),
    ] {
        if name == up {
            return shown.to_string();
        }
    }
    name.to_string()
}

impl Parser {
    fn new(toks: Vec<Tok>) -> Self {
        Self {
            toks,
            at: 0,
            depth: 0,
            height: 0,
        }
    }

    fn inner<T>(&mut self, f: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        if self.depth >= MAX_EXPRESSION_DEPTH {
            return Err(too_deep());
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    fn over(&mut self, height: usize) -> Parsed<()> {
        self.height = self.height.max(height) + 1;
        if self.height > MAX_EXPRESSION_DEPTH {
            return Err(too_deep());
        }
        Ok(())
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn op(&mut self, o: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Op(x)) if *x == o);
        self.at += usize::from(hit);
        hit
    }

    fn need(&mut self, o: &str) -> Parsed<()> {
        self.op(o).then_some(()).ok_or_else(syntax)
    }

    fn word(&mut self, names: &[&str]) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Word(w)) if names.contains(&upper(w).as_str()));
        self.at += usize::from(hit);
        hit
    }

    fn or(&mut self) -> Parsed<Ex> {
        self.level(Level::Or)
    }

    fn level(&mut self, min: Level) -> Parsed<Ex> {
        let (mut l, mut top) = if min <= Level::Not && self.word(&["НЕ", "NOT"]) {
            let e = self.inner(|p| p.level(Level::Not))?;
            self.over(0)?;
            (Ex::Not(Box::new(e)), Level::Not)
        } else {
            (self.unary()?, Level::Unary)
        };
        loop {
            let Some((level, op)) = self.operation().filter(|(k, _)| *k >= min && *k <= top) else {
                return Ok(l);
            };
            if level == Level::Comparison {
                if top == Level::Comparison {
                    return Ok(l);
                }
                l = self.comparison(l)?;
            } else {
                self.at += 1;
                let h = self.height;
                l = Ex::Bin(op, Box::new(l), Box::new(self.level(level.tighter())?));
                self.over(h)?;
            }
            top = level;
        }
    }

    fn operation(&self) -> Option<(Level, Op)> {
        Some(match self.peek()? {
            Tok::Op("*") => (Level::Product, Op::Mul),
            Tok::Op("/") => (Level::Product, Op::Div),
            Tok::Op("+") => (Level::Sum, Op::Add),
            Tok::Op("-") => (Level::Sum, Op::Sub),
            Tok::Op("=" | "<>" | "<=" | ">=" | "<" | ">") => (Level::Comparison, Op::Eq),
            Tok::Word(w) => match upper(w).as_str() {
                "И" | "AND" => (Level::And, Op::And),
                "ИЛИ" | "OR" => (Level::Or, Op::Or),
                "ЕСТЬ" | "IS" | "НЕ" | "NOT" | "В" | "IN" | "ПОДОБНО" | "LIKE" => {
                    (Level::Comparison, Op::Eq)
                }
                _ => return None,
            },
            _ => return None,
        })
    }

    fn comparison(&mut self, l: Ex) -> Parsed<Ex> {
        let h = self.height;
        for (o, k) in [
            ("=", Op::Eq),
            ("<>", Op::Ne),
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<", Op::Lt),
            (">", Op::Gt),
        ] {
            if self.op(o) {
                let right = self.level(Level::Sum)?;
                self.over(h)?;
                return Ok(Ex::Bin(k, Box::new(l), Box::new(right)));
            }
        }
        if self.word(&["ЕСТЬ", "IS"]) {
            let not = self.word(&["НЕ", "NOT"]);
            return if self.word(&["NULL"]) {
                self.over(h)?;
                Ok(Ex::IsNull(Box::new(l), not))
            } else {
                Err(syntax())
            };
        }
        let not = self.word(&["НЕ", "NOT"]);
        if self.word(&["В", "IN"]) {
            self.need("(")?;
            let list = self.list()?;
            self.over(h)?;
            return Ok(Ex::In(Box::new(l), list, not));
        }
        if self.word(&["ПОДОБНО", "LIKE"]) {
            let p = self.level(Level::Sum)?;
            if self.word(&["СПЕЦСИМВОЛ", "ESCAPE"]) {
                return Err(Fail::Refused("СПЕЦСИМВОЛ".to_string()));
            }
            self.over(h)?;
            return Ok(Ex::Like(Box::new(l), Box::new(p), not));
        }
        Err(syntax())
    }

    fn unary(&mut self) -> Parsed<Ex> {
        if self.op("-") {
            let e = self.inner(Self::unary)?;
            self.over(0)?;
            return Ok(Ex::Neg(Box::new(e)));
        }
        if self.op("+") {
            let e = self.inner(Self::unary)?;
            self.over(0)?;
            return Ok(Ex::Plus(Box::new(e)));
        }
        self.primary()
    }

    fn list(&mut self) -> Parsed<Vec<Ex>> {
        let mut out = Vec::new();
        let mut high = 0;
        while !self.op(")") {
            if !out.is_empty() {
                self.need(",")?;
            }
            out.push(self.inner(Self::or)?);
            high = high.max(self.height);
        }
        self.height = high;
        Ok(out)
    }

    fn primary(&mut self) -> Parsed<Ex> {
        self.height = 0;
        match self.next().ok_or_else(syntax)? {
            Tok::Num(s) => fold::number_literal(&s)
                .map(|n| Ex::Lit(Value::Number(n)))
                .ok_or_else(syntax),
            Tok::Str(s) => Ok(Ex::Lit(Value::from(s.as_str()))),
            Tok::Param(p) => Ok(Ex::Param(p)),
            Tok::Op("(") => {
                let e = self.inner(Self::or)?;
                self.need(")")?;
                Ok(e)
            }
            Tok::Op(_) => Err(syntax()),
            Tok::Word(w) => self.name(&w),
        }
    }

    fn case(&mut self) -> Parsed<Ex> {
        let mut high = 0;
        let when: &[&str] = &["КОГДА", "WHEN"];
        let subject = if matches!(self.peek(), Some(Tok::Word(w)) if when.contains(&upper(w).as_str()))
        {
            None
        } else {
            let e = self.or()?;
            high = self.height;
            Some(Box::new(e))
        };
        let mut arms = Vec::new();
        while self.word(when) {
            let c = self.or()?;
            high = high.max(self.height);
            if !self.word(&["ТОГДА", "THEN"]) {
                return Err(syntax());
            }
            arms.push((c, self.or()?));
            high = high.max(self.height);
        }
        let other = if self.word(&["ИНАЧЕ", "ELSE"]) {
            let e = self.or()?;
            high = high.max(self.height);
            Some(Box::new(e))
        } else {
            None
        };
        if arms.is_empty() || !self.word(&["КОНЕЦ", "END"]) {
            return Err(syntax());
        }
        self.over(high)?;
        Ok(Ex::Case(subject, arms, other))
    }

    fn name(&mut self, w: &str) -> Parsed<Ex> {
        let up = upper(w);
        match up.as_str() {
            "ИСТИНА" | "TRUE" => return Ok(Ex::Lit(Value::Bool(true))),
            "ЛОЖЬ" | "FALSE" => return Ok(Ex::Lit(Value::Bool(false))),
            "НЕОПРЕДЕЛЕНО" | "UNDEFINED" => return Ok(Ex::Lit(Value::Undefined)),
            "NULL" => return Ok(Ex::Lit(Value::Null)),
            "ВЫБОР" | "CASE" => return self.inner(Self::case),
            _ => {}
        }
        if !self.op("(") {
            return Ok(Ex::Field);
        }
        if matches!(up.as_str(), "ЗНАЧЕНИЕ" | "VALUE") {
            let Some(Tok::Word(path)) = self.next() else {
                return Err(syntax());
            };
            self.need(")")?;
            return Ok(Ex::Predefined(path));
        }
        let args = self.list()?;
        if matches!(up.as_str(), "ДАТАВРЕМЯ" | "DATETIME") {
            let n: Option<Vec<i64>> = args
                .iter()
                .map(|a| match a {
                    Ex::Lit(Value::Number(n)) => n.to_string().parse().ok(),
                    _ => None,
                })
                .collect();
            return n
                .and_then(|n| fold::datetime(&n).ok())
                .map(|d| Ex::Lit(Value::Date(d)))
                .ok_or_else(|| Fail::Text(Some(bad_args("ДАТАВРЕМЯ"))));
        }
        if let Some((name, _, min, max)) =
            FUNCTIONS.iter().find(|(r, e, _, _)| up == *r || up == *e)
        {
            if !(*min..=*max).contains(&args.len()) {
                return Err(Fail::Text(Some(bad_args(name))));
            }
            self.over(0)?;
            return Ok(Ex::Call(name, args));
        }
        if AGGREGATES.contains(&up.as_str()) {
            return Err(Fail::Computed(String::new()));
        }
        if OTHER.contains(&up.as_str()) {
            return Err(Fail::Refused(format!("функция {w}")));
        }
        Ok(Ex::External)
    }
}

fn walk<'a>(e: &'a Ex, out: &mut Vec<&'a Ex>) {
    out.push(e);
    match e {
        Ex::Neg(a) | Ex::Plus(a) | Ex::Not(a) | Ex::IsNull(a, _) => walk(a, out),
        Ex::Bin(_, a, b) | Ex::Like(a, b, _) => {
            walk(a, out);
            walk(b, out);
        }
        Ex::In(a, l, _) => {
            walk(a, out);
            l.iter().for_each(|x| walk(x, out));
        }
        Ex::Case(s, arms, other) => {
            s.iter().for_each(|x| walk(x, out));
            for (c, v) in arms {
                walk(c, out);
                walk(v, out);
            }
            other.iter().for_each(|x| walk(x, out));
        }
        Ex::Call(_, l) => l.iter().for_each(|x| walk(x, out)),
        Ex::Lit(_) | Ex::Param(_) | Ex::Predefined(_) | Ex::External | Ex::Field => {}
    }
}

fn compute(
    ex: &mut Execution,
    source: &str,
    find: &mut dyn FnMut(&mut Execution, &str) -> CallResult<Option<Value>>,
) -> Result<Outcome, Fail> {
    let toks = tokens(source).ok_or_else(syntax)?;
    let mut p = Parser::new(toks);
    let e = p.or()?;
    if p.at != p.toks.len() {
        return Err(syntax());
    }
    let mut nodes = Vec::new();
    walk(&e, &mut nodes);
    if nodes.iter().any(|n| matches!(n, Ex::Field)) {
        return Err(Fail::Text(None));
    }
    let mut values: Vec<(String, Value)> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for n in &nodes {
        if let Ex::Param(name) = n {
            match find(ex, name)? {
                Some(v) => values.push((name.clone(), v)),
                None => missing.push(name.clone()),
            }
        }
    }
    if !missing.is_empty() {
        missing.sort();
        return match missing.first() {
            Some(m) if !values.is_empty() => Err(Fail::Missing(m.clone())),
            _ => Ok(Outcome::Unapplied),
        };
    }
    if nodes.iter().any(|n| matches!(n, Ex::External)) {
        return Ok(Outcome::Deferred);
    }
    eval(ex, &e, &values).map(Outcome::Value)
}

fn unit_of(v: &Value) -> Option<Kw> {
    let Value::String(s) = v else {
        return None;
    };
    Some(match upper(&s.to_string_lossy()).as_str() {
        "СЕКУНДА" | "SECOND" => Kw::Second,
        "МИНУТА" | "MINUTE" => Kw::Minute,
        "ЧАС" | "HOUR" => Kw::Hour,
        "ДЕНЬ" | "DAY" => Kw::Day,
        "НЕДЕЛЯ" | "WEEK" => Kw::Week,
        "ДЕКАДА" | "TENDAYS" => Kw::TenDays,
        "МЕСЯЦ" | "MONTH" => Kw::Month,
        "КВАРТАЛ" | "QUARTER" => Kw::Quarter,
        "ПОЛУГОДИЕ" | "HALFYEAR" => Kw::HalfYear,
        "ГОД" | "YEAR" => Kw::Year,
        _ => return None,
    })
}

fn date_diff(a: BslDate, b: BslDate, unit: Kw) -> Option<i64> {
    let ticks = |d: BslDate| fold::begin_of_period(d, unit).ticks();
    let second = BslDate::from_parts(1, 1, 1, 0, 0, 1)?.ticks();
    let months = |d: BslDate| {
        let p = d.parts();
        i64::from(p.year) * 12 + i64::from(p.month) - 1
    };
    let n = match unit {
        Kw::Second => second,
        Kw::Minute => second * 60,
        Kw::Hour => second * 3600,
        Kw::Day => second * 86_400,
        Kw::Month => return Some(months(b) - months(a)),
        Kw::Quarter => return Some(months(b) / 3 - months(a) / 3),
        Kw::Year => return Some(i64::from(b.parts().year) - i64::from(a.parts().year)),
        _ => return None,
    };
    Some((ticks(b) - ticks(a)) / n)
}

fn is_null(v: &Value) -> bool {
    matches!(v, Value::Null)
}

fn equal(a: &Value, b: &Value) -> Option<bool> {
    match (a, b) {
        (Value::Null, _) | (_, Value::Null) => None,
        (Value::String(x), Value::String(y)) => {
            Some(upper(&x.to_string_lossy()) == upper(&y.to_string_lossy()))
        }
        _ => Some(bsl_vm::ops::equal(a, b)),
    }
}

fn truth(v: Option<bool>) -> Value {
    v.map_or(Value::Null, Value::Bool)
}

fn condition(v: &Value) -> Option<bool> {
    match v {
        Value::Null => None,
        Value::Bool(b) => Some(*b),
        _ => Some(false),
    }
}

fn like(s: &str, p: &str) -> Option<bool> {
    fn go(s: &[char], p: &[char]) -> bool {
        let (mut i, mut j) = (0, 0);
        let mut back: Option<(usize, usize)> = None;
        while let Some(h) = s.get(i) {
            match p.get(j) {
                Some('%') => {
                    back = Some((i, j));
                    j += 1;
                }
                Some(c) if *c == '_' || c == h => {
                    i += 1;
                    j += 1;
                }
                _ => {
                    let Some((from, at)) = back else {
                        return false;
                    };
                    back = Some((from + 1, at));
                    i = from + 1;
                    j = at + 1;
                }
            }
        }
        p.get(j..).is_none_or(|rest| rest.iter().all(|c| *c == '%'))
    }
    if p.contains('[') {
        return None;
    }
    let up = |s: &str| upper(s).chars().collect::<Vec<_>>();
    Some(go(&up(s), &up(p)))
}

fn eval(ex: &mut Execution, e: &Ex, vals: &[(String, Value)]) -> Result<Value, Fail> {
    Ok(match e {
        Ex::Lit(v) => v.clone(),
        Ex::Param(n) => vals
            .iter()
            .find(|(k, _)| k == n)
            .map(|(_, v)| v.clone())
            .unwrap_or_default(),
        Ex::Predefined(path) => predefined(ex, path)?,
        Ex::Neg(a) => match eval(ex, a, vals)? {
            Value::Null => Value::Null,
            Value::Number(n) => Value::Number(n.neg()),
            _ => return Err(Fail::Computed(bad_args("-"))),
        },
        Ex::Plus(a) => match eval(ex, a, vals)? {
            v @ (Value::Null | Value::Number(_)) => v,
            _ => return Err(Fail::Computed(bad_args("+"))),
        },
        Ex::Not(a) => match eval(ex, a, vals)? {
            Value::Null => Value::Null,
            Value::Bool(b) => Value::Bool(!b),
            _ => return Err(Fail::Refused("НЕ от значения не булева типа".to_string())),
        },
        Ex::IsNull(a, not) => Value::Bool(is_null(&eval(ex, a, vals)?) != *not),
        Ex::Bin(op, a, b) => {
            let (l, r) = (eval(ex, a, vals)?, eval(ex, b, vals)?);
            binary(ex, *op, l, r)?
        }
        Ex::In(a, list, not) => {
            let l = eval(ex, a, vals)?;
            let mut hit = Some(false);
            for i in list {
                let r = eval(ex, i, vals)?;
                match equal(&l, &r) {
                    Some(true) => {
                        hit = Some(true);
                        break;
                    }
                    Some(false) => {}
                    None => hit = None,
                }
            }
            truth(hit.map(|h| h != *not))
        }
        Ex::Like(a, b, not) => match (eval(ex, a, vals)?, eval(ex, b, vals)?) {
            (Value::Null, _) | (_, Value::Null) => Value::Null,
            (Value::String(s), Value::String(p)) => {
                let hit = like(&s.to_string_lossy(), &p.to_string_lossy())
                    .ok_or_else(|| Fail::Refused("ПОДОБНО с набором символов".to_string()))?;
                Value::Bool(hit != *not)
            }
            _ => return Err(Fail::Refused("ПОДОБНО не строк".to_string())),
        },
        Ex::Case(subject, arms, other) => {
            let s = match subject {
                Some(s) => Some(eval(ex, s, vals)?),
                None => None,
            };
            for (c, v) in arms {
                let c = eval(ex, c, vals)?;
                let hit = match &s {
                    Some(s) => equal(s, &c),
                    None => condition(&c),
                };
                if hit == Some(true) {
                    return eval(ex, v, vals);
                }
            }
            match other {
                Some(o) => eval(ex, o, vals)?,
                None => Value::Null,
            }
        }
        Ex::Call(name, args) => {
            let mut a = Vec::new();
            for x in args {
                a.push(eval(ex, x, vals)?);
            }
            call(ex, name, a)?
        }
        Ex::External | Ex::Field => return Err(Fail::Text(None)),
    })
}

fn binary(ex: &mut Execution, op: Op, l: Value, r: Value) -> Result<Value, Fail> {
    if matches!(op, Op::And | Op::Or) {
        let side = |v: &Value| match v {
            Value::Null => Ok(None),
            Value::Bool(b) => Ok(Some(*b)),
            _ => Err(Fail::Refused(
                "И/ИЛИ от значения не булева типа".to_string(),
            )),
        };
        let (a, b) = (side(&l)?, side(&r)?);
        let decides = op == Op::Or;
        return Ok(truth(if a == Some(decides) || b == Some(decides) {
            Some(decides)
        } else if a.is_none() || b.is_none() {
            None
        } else {
            Some(!decides)
        }));
    }
    if is_null(&l) || is_null(&r) {
        return Ok(Value::Null);
    }
    let sign = |s: &str| Fail::Computed(bad_args(s));
    Ok(match op {
        Op::Eq => truth(equal(&l, &r)),
        Op::Ne => truth(equal(&l, &r).map(|b| !b)),
        Op::Lt | Op::Le | Op::Gt | Op::Ge => {
            let k = match op {
                Op::Lt => CmpOp::Lt,
                Op::Le => CmpOp::Le,
                Op::Gt => CmpOp::Gt,
                _ => CmpOp::Ge,
            };
            let (l, r) = match (l, r) {
                (Value::String(a), Value::String(b)) => (
                    Value::from(upper(&a.to_string_lossy()).as_str()),
                    Value::from(upper(&b.to_string_lossy()).as_str()),
                ),
                (a @ Value::Number(_), b @ Value::Number(_))
                | (a @ Value::Date(_), b @ Value::Date(_)) => (a, b),
                _ => {
                    return Err(Fail::Refused(
                        "порядок значений не чисел, дат и строк".to_string(),
                    ));
                }
            };
            Value::Bool(bsl_vm::ops::compare(ex, k, &l, &r)?)
        }
        Op::Add => match (l, r) {
            (Value::Number(a), Value::Number(b)) => Value::Number(a.add(&b)),
            (Value::String(a), Value::String(b)) => {
                Value::from(format!("{}{}", a.to_string_lossy(), b.to_string_lossy()).as_str())
            }
            _ => return Err(sign("+")),
        },
        Op::Sub | Op::Mul | Op::Div => {
            let name = match op {
                Op::Sub => "-",
                Op::Mul => "*",
                _ => "/",
            };
            let (Value::Number(a), Value::Number(b)) = (l, r) else {
                return Err(sign(name));
            };
            Value::Number(match op {
                Op::Sub => a.sub(&b),
                Op::Mul => a.mul(&b),
                _ => a
                    .div(&b)
                    .map_err(|_| Fail::Refused("деление на ноль".to_string()))?,
            })
        }
        Op::And | Op::Or => Value::Null,
    })
}

fn predefined(ex: &mut Execution, path: &str) -> Result<Value, Fail> {
    let text = format!("ВЫБРАТЬ ЗНАЧЕНИЕ({path}) КАК З");
    let q = ex
        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])
        .map_err(|_| Fail::Refused(format!("ЗНАЧЕНИЕ({path}) без запросов приложения")))?;
    let r = ex.call_method(&q, "Выполнить", &mut [], true)?;
    let s = ex.call_method(&r, "Выбрать", &mut [], true)?;
    ex.call_method(&s, "Следующий", &mut [], true)?;
    Ok(ex.get_member(&s, "З")?)
}

fn call(ex: &mut Execution, name: &str, args: Vec<Value>) -> Result<Value, Fail> {
    let bad = || Fail::Computed(bad_args(name));
    match (name, args.as_slice()) {
        ("ЕСТЬNULL", [a, b]) => return Ok(if is_null(a) { b.clone() } else { a.clone() }),
        ("ТЕКУЩАЯДАТА", []) => return Ok(ex.call_global("ТекущаяДатаСеанса", &mut [])?),
        _ => {}
    }
    if args.iter().any(is_null) {
        return Ok(Value::Null);
    }
    let int = |n: i64| Value::Number(Number::from_i64(n));
    let global = |ex: &mut Execution, f: &str, args: &[Value]| -> Result<Value, Fail> {
        let mut a: Vec<Arg> = args.iter().cloned().map(Arg::Val).collect();
        Ok(ex.call_global(f, &mut a)?)
    };
    Ok(match (name, args.as_slice()) {
        ("НАЧАЛОПЕРИОДА", [Value::Date(d), u]) => {
            Value::Date(fold::begin_of_period(*d, unit_of(u).ok_or_else(bad)?))
        }
        ("КОНЕЦПЕРИОДА", [Value::Date(d), u]) => {
            Value::Date(fold::end_of_period(*d, unit_of(u).ok_or_else(bad)?).map_err(|_| bad())?)
        }
        ("ДОБАВИТЬКДАТЕ", [Value::Date(d), u, Value::Number(n)]) => {
            Value::Date(fold::date_add(*d, unit_of(u).ok_or_else(bad)?, n).map_err(|_| bad())?)
        }
        ("РАЗНОСТЬДАТ", [Value::Date(a), Value::Date(b), u]) => {
            int(date_diff(*a, *b, unit_of(u).ok_or_else(bad)?).ok_or_else(bad)?)
        }
        ("КВАРТАЛ", [Value::Date(d)]) => int(i64::from((d.parts().month - 1) / 3 + 1)),
        ("ГОД", [Value::Date(_)]) => global(ex, "Год", &args)?,
        ("МЕСЯЦ", [Value::Date(_)]) => global(ex, "Месяц", &args)?,
        ("ДЕНЬ", [Value::Date(_)]) => global(ex, "День", &args)?,
        ("ДЕНЬГОДА", [Value::Date(_)]) => global(ex, "ДеньГода", &args)?,
        ("НЕДЕЛЯ", [Value::Date(_)]) => global(ex, "НеделяГода", &args)?,
        ("ДЕНЬНЕДЕЛИ", [Value::Date(_)]) => global(ex, "ДеньНедели", &args)?,
        ("ЧАС", [Value::Date(_)]) => global(ex, "Час", &args)?,
        ("ПОДСТРОКА", [Value::String(_), Value::Number(_), Value::Number(_)]) => {
            global(ex, "Сред", &args)?
        }
        ("ДЛИНАСТРОКИ", [Value::String(_)]) => global(ex, "СтрДлина", &args)?,
        ("ФОРМАТ", [_, Value::String(_)]) => global(ex, "Формат", &args)?,
        ("НСТР", [Value::String(_)] | [Value::String(_), Value::String(_)]) => {
            global(ex, "НСтр", &args)?
        }
        ("ЦЕЛ", [Value::Number(n)]) => Value::Number(n.trunc()),
        ("ОКР", [Value::Number(n)]) => Value::Number(n.round(0, RoundMode::HalfAwayFromZero)),
        ("ОКР", [Value::Number(n), Value::Number(d)]) => {
            Value::Number(n.round(d.trunc_to_i64_saturating(), RoundMode::HalfAwayFromZero))
        }
        ("ВРЕГ", [Value::String(_)]) => global(ex, "ВРег", &args)?,
        ("СОКРЛП", [Value::String(_)]) => global(ex, "СокрЛП", &args)?,
        ("ЛЕВ", [Value::String(_), Value::Number(_)]) => global(ex, "Лев", &args)?,
        ("СТРЗАМЕНИТЬ", [Value::String(_), Value::String(_), Value::String(_)]) => {
            global(ex, "СтрЗаменить", &args)?
        }
        ("ТИПЗНАЧЕНИЯ", [_]) => global(ex, "ТипЗнч", &args)?,
        ("ТИП", [Value::String(_)]) => global(ex, "Тип", &args)?,
        ("ЗНАЧЕНИЕЗАПОЛНЕНО", [_]) => global(ex, "ЗначениеЗаполнено", &args)?,
        ("СТРОКА", [_]) => global(ex, "Строка", &args)?,
        _ => return Err(bad()),
    })
}

fn raise(source: &str, f: Fail) -> bsl_vm::CallError {
    let shown = |head: String, cause: Option<String>| {
        let mut e = HostError::text(&head, &head);
        if let Some(c) = cause.filter(|c| !c.is_empty()) {
            e = e.caused_by(Cause::Host(Box::new(HostError::text(&c, &c))));
        }
        HostError::text("Ошибка компоновки макета", "Error in template composition")
            .caused_by(Cause::Host(Box::new(e)))
            .into()
    };
    match f {
        Fail::Text(c) => shown(format!("Ошибка в выражении \"{source}\""), c),
        Fail::Computed(c) => shown("Ошибка в выражении".to_string(), Some(c)),
        Fail::Missing(n) => shown(format!("Параметр не найден \"{n}\""), None),
        Fail::Refused(w) => no(&format!("выражение параметра {source} ({w})")),
        Fail::Raised(e) => e,
    }
}

pub(crate) struct SchemaParam {
    pub name: String,
    pub expr: String,
    pub restricted: bool,
    pub always: bool,
    pub value: Value,
    pub list: bool,
    pub unknown: bool,
}

pub(crate) fn schema_params(ex: &mut Execution, schema: &Value) -> CallResult<Vec<SchemaParam>> {
    let mut own = Vec::new();
    for p in items_of(ex, schema, "Параметры")? {
        own.push(SchemaParam {
            name: text(ex, &p, "Имя")?,
            expr: text(ex, &p, "Выражение")?.trim().to_string(),
            restricted: matches!(get(ex, &p, "ОграничениеИспользования")?, Value::Bool(true)),
            always: enum_name(&get(ex, &p, "Использование")?) == Some("Always"),
            value: get(ex, &p, "Значение")?,
            list: matches!(get(ex, &p, "ДоступенСписокЗначений")?, Value::Bool(true)),
            unknown: false,
        });
    }
    Ok(own)
}

pub(crate) fn mark_unknown(own: &mut [SchemaParam], name: &str, item: &Value, live: bool) {
    if crate::node::empty_unknown(item)
        && let Some(p) = own.iter_mut().find(|p| same(&p.name, name))
    {
        p.unknown = live || p.always;
    }
}

pub(crate) fn held(settings: &Value, own: &[SchemaParam], name: &str, value: Value) -> Value {
    if own.iter().any(|p| p.list && same(&p.name, name)) && crate::node::has_source(settings) {
        crate::node::as_list(Some(value.clone())).unwrap_or(value)
    } else {
        value
    }
}

pub(crate) fn no_empty(name: &str) -> bsl_vm::CallError {
    no(&format!(
        "параметр {name} без значения: тип условия не определён"
    ))
}

pub(crate) fn source(
    ex: &mut Execution,
    name: &str,
    own: &[SchemaParam],
    given: &[(String, Value, bool)],
) -> CallResult<Option<Value>> {
    let (name, part) = match name.split_once('.') {
        Some((n, p)) => (n, Some(p)),
        None => (name, None),
    };
    let param = own.iter().find(|p| same(&p.name, name));
    if param.is_some_and(|p| p.unknown) {
        return Err(no_empty(name));
    }
    let always = param.is_some_and(|p| p.always);
    let set = given
        .iter()
        .find(|(n, _, u)| same(n, name) && (*u || always))
        .map(|(_, v, _)| v.clone());
    let Some(part) = part else {
        return Ok(set.or_else(|| {
            param
                .filter(|p| p.restricted && p.expr.is_empty())
                .map(|p| p.value.clone())
        }));
    };
    let member = if ["ДатаНачала", "StartDate"].iter().any(|m| same(m, part)) {
        "ДатаНачала"
    } else if ["ДатаОкончания", "EndDate"].iter().any(|m| same(m, part)) {
        "ДатаОкончания"
    } else {
        return Ok(None);
    };
    let Some(period) = set
        .or_else(|| param.filter(|_| always).map(|p| p.value.clone()))
        .filter(|v| is(v, "StandardPeriod"))
    else {
        return Ok(None);
    };
    let v = get(ex, &period, member)?;
    Ok(filled(&v).then_some(v))
}

fn same(a: &str, b: &str) -> bool {
    upper(a) == upper(b)
}

#[allow(clippy::type_complexity)]
pub(crate) fn value_of(
    ex: &mut Execution,
    expr: &str,
    own: &[SchemaParam],
    given: &[(String, Value, bool)],
) -> CallResult<Result<Option<Value>, bsl_vm::CallError>> {
    match compute(ex, expr, &mut |ex, n| source(ex, n, own, given)) {
        Ok(Outcome::Value(v)) => Ok(Ok(Some(v))),
        Ok(Outcome::Unapplied) => Ok(Ok(None)),
        Ok(Outcome::Deferred) => Ok(Err(no(&format!(
            "выражение параметра {expr} (вычисляет процессор)"
        )))),
        Err(f @ Fail::Refused(_)) => Ok(Err(raise(expr, f))),
        Err(f) => Err(raise(expr, f)),
    }
}
