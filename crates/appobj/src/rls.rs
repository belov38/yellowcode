use crate::values::refs::RefValue;
use bsl_prim::{BslDate, Number, fold_name};
use std::cmp::Ordering;

const MAX_TEXT: usize = 8 << 20;
const MAX_REPLACED: usize = 10_000;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refused(pub String);

type Read<T> = Result<T, Refused>;

fn refuse<T>(what: impl Into<String>) -> Read<T> {
    Err(Refused(what.into()))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Scalar {
    Undefined,
    Null,
    Bool(bool),
    Number(Number),
    Date(BslDate),
    Text(String),
    Ref(RefValue),
    Array(Vec<Scalar>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Param {
    Value(Scalar),
    Refused(String),
}

pub(crate) trait Names {
    fn param(&mut self, name: &str) -> Param;
    fn empty_ref(&mut self, path: &str) -> Option<RefValue>;
}

pub(crate) struct Source<'a> {
    pub condition: &'a str,
    pub templates: &'a [(String, String)],
    pub table: Option<&'a str>,
    pub right: &'a str,
}

pub(crate) fn is_free(text: &str) -> bool {
    let mut words = Vec::new();
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or_default();
        words.extend(line.split_whitespace().map(fold_name));
    }
    let is = |w: &str, ru: &str, en: &str| w == fold_name(ru) || w == fold_name(en);
    match words.as_slice() {
        [] => true,
        [a, b] => is(a, "ГДЕ", "WHERE") && is(b, "ИСТИНА", "TRUE"),
        _ => false,
    }
}

pub(crate) struct Found<'t> {
    pub at: usize,
    pub name: &'t str,
    pub in_list: bool,
}

pub(crate) fn next_param(text: &str) -> Option<Found<'_>> {
    let mut last = ["", "", ""];
    let mut at = 0;
    loop {
        let rest = text.get(at..)?;
        let first = rest.chars().next()?;
        if rest.starts_with("//") {
            at += comment(rest);
            continue;
        }
        if first.is_whitespace() {
            at += first.len_utf8();
            continue;
        }
        let token = match first {
            '"' => literal(rest).unwrap_or(rest.len()),
            '&' => match word(rest.get(1..).unwrap_or_default()) {
                "" => 1,
                name => {
                    let in_list = last[2] == "("
                        && ["в", "in"].contains(&fold_name(last[1]).as_str())
                        && last[0] != "."
                        && next_sign(rest.get(1 + name.len()..).unwrap_or_default()) == Some(')');
                    return Some(Found { at, name, in_list });
                }
            },
            _ => match word(rest) {
                "" => first.len_utf8(),
                w => w.len(),
            },
        };
        last = [last[1], last[2], rest.get(..token).unwrap_or_default()];
        at += token;
    }
}

fn next_sign(mut rest: &str) -> Option<char> {
    loop {
        rest = rest.trim_start();
        if !rest.starts_with("//") {
            return rest.chars().next();
        }
        rest = rest.get(comment(rest)..).unwrap_or_default();
    }
}

pub(crate) fn params_of(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(found) = next_param(rest) {
        if !out.contains(&found.name) {
            out.push(found.name);
        }
        let end = found.at + 1 + found.name.len();
        rest = rest.get(end..).unwrap_or_default();
    }
    out
}

pub(crate) fn expand(source: &Source<'_>, names: &mut dyn Names) -> Read<String> {
    if source
        .templates
        .iter()
        .any(|(head, _)| directive(head_name(head)).is_some())
    {
        return refuse("шаблон с именем директивы");
    }
    let mut reader = Reader {
        source,
        names,
        buf: source.condition.to_string(),
        pos: 0,
        out: String::new(),
        replaced: 0,
    };
    match reader.run(true, 0)? {
        None => Ok(reader.out),
        Some(_) => refuse("директива вне конструкции"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Directive {
    If,
    Then,
    ElseIf,
    Else,
    EndIf,
}

fn directive(word: &str) -> Option<Directive> {
    const WORDS: [(&str, &str, Directive); 5] = [
        ("Если", "If", Directive::If),
        ("Тогда", "Then", Directive::Then),
        ("ИначеЕсли", "ElseIf", Directive::ElseIf),
        ("Иначе", "Else", Directive::Else),
        ("КонецЕсли", "EndIf", Directive::EndIf),
    ];
    let word = fold_name(word);
    WORDS
        .iter()
        .find(|(ru, en, _)| fold_name(ru) == word || fold_name(en) == word)
        .map(|(_, _, d)| *d)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuiltIn {
    Table,
    Right,
}

fn built_in(word: &str) -> Option<BuiltIn> {
    let word = fold_name(word);
    let is = |ru: &str, en: &str| fold_name(ru) == word || fold_name(en) == word;
    if is("ИмяТекущейТаблицы", "CurrentTableName") {
        Some(BuiltIn::Table)
    } else if is("ИмяТекущегоПраваДоступа", "CurrentAccessRightName") {
        Some(BuiltIn::Right)
    } else {
        None
    }
}

fn is_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn word(text: &str) -> &str {
    if !text.starts_with(is_start) {
        return "";
    }
    let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
    text.get(..end).unwrap_or_default()
}

fn literal(text: &str) -> Option<usize> {
    let mut at = 1;
    loop {
        at += text.get(at..)?.find('"')? + 1;
        if !text.get(at..)?.starts_with('"') {
            return Some(at);
        }
        at += 1;
    }
}

fn comment(text: &str) -> usize {
    text.find('\n').unwrap_or(text.len())
}

fn blank(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

fn head_name(head: &str) -> &str {
    word(head.trim_start())
}

fn head_params(head: &str) -> Option<Vec<&str>> {
    let head = head.trim();
    let rest = head.get(head_name(head).len()..)?.trim_start();
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let inside = rest.strip_prefix('(')?.strip_suffix(')')?.trim();
    if inside.is_empty() {
        return Some(Vec::new());
    }
    let mut out: Vec<&str> = Vec::new();
    for p in inside.split(',') {
        let p = p.trim();
        if p.is_empty() || word(p) != p || out.contains(&p) {
            return None;
        }
        out.push(p);
    }
    Some(out)
}

struct Reader<'a> {
    source: &'a Source<'a>,
    names: &'a mut dyn Names,
    buf: String,
    pos: usize,
    out: String,
    replaced: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        self.buf.get(self.pos..).unwrap_or_default()
    }

    fn pass(&mut self, n: usize, active: bool) {
        let end = self.pos + n;
        if active && let Some(text) = self.buf.get(self.pos..end) {
            self.out.push_str(text);
        }
        self.pos = end;
    }

    fn run(&mut self, active: bool, depth: usize) -> Read<Option<Directive>> {
        loop {
            let rest = self.rest();
            let Some(first) = rest.chars().next() else {
                return Ok(None);
            };
            match first {
                '#' => {
                    let name = word(rest.get(1..).unwrap_or_default()).to_string();
                    if name.is_empty() {
                        return refuse("ожидается имя шаблона");
                    }
                    let len = 1 + name.len();
                    match directive(&name) {
                        Some(Directive::If) => {
                            self.pos += len;
                            self.choice(active, depth + 1)?;
                        }
                        Some(d) if depth > 0 => {
                            self.pos += len;
                            return Ok(Some(d));
                        }
                        Some(_) => self.pass(len, active),
                        None => self.replace(&name, len)?,
                    }
                }
                '/' if rest.starts_with("//") => {
                    let n = comment(rest);
                    self.pass(n, active);
                }
                '"' => match literal(rest) {
                    Some(n) => self.pass(n, active),
                    None => return refuse("незавершенная строка"),
                },
                c => self.pass(c.len_utf8(), active),
            }
        }
    }

    fn choice(&mut self, active: bool, depth: usize) -> Read<()> {
        if depth > MAX_DEPTH {
            return refuse("слишком глубокая вложенность #Если");
        }
        let mut taken = false;
        loop {
            let selected = self.condition(active && !taken)?;
            taken |= selected;
            match self.run(selected, depth)? {
                Some(Directive::ElseIf) => {}
                Some(Directive::EndIf) => return Ok(()),
                Some(Directive::Else) => {
                    return match self.run(active && !taken, depth)? {
                        Some(Directive::EndIf) => Ok(()),
                        _ => refuse("после #Иначе ожидается #КонецЕсли"),
                    };
                }
                Some(Directive::Then) => return refuse("лишнее #Тогда"),
                Some(Directive::If) | None => {
                    return refuse("конструкцию #Если должно завершать #КонецЕсли");
                }
            }
        }
    }

    fn condition(&mut self, asked: bool) -> Read<bool> {
        let (expr, read) = {
            let mut lexer = Lexer {
                text: self.buf.get(self.pos..).unwrap_or_default(),
                pos: 0,
            };
            let expr = lexer.expression()?;
            (expr, lexer.pos)
        };
        self.pos += read;
        let mut params = Vec::new();
        expr.params(&mut params);
        let mut known: Vec<(String, Scalar)> = Vec::with_capacity(params.len());
        for name in params {
            if known.iter().any(|(n, _)| fold_name(n) == fold_name(&name)) {
                continue;
            }
            match self.names.param(&name) {
                Param::Value(v) => known.push((name, v)),
                Param::Refused(why) => return refuse(why),
            }
        }
        let rest = self.rest();
        let name = rest.strip_prefix('#').map(word).unwrap_or_default();
        if directive(name) != Some(Directive::Then) {
            return refuse("после логического выражения ожидается #Тогда");
        }
        self.pos += 1 + name.len();
        if !asked {
            return Ok(false);
        }
        let mut context = Context {
            known: &known,
            source: self.source,
            names: &mut *self.names,
        };
        match expr.value(&mut context)? {
            Scalar::Bool(b) => Ok(b),
            _ => refuse("выражение #Если не является логическим выражением"),
        }
    }

    fn replace(&mut self, name: &str, len: usize) -> Read<()> {
        self.replaced += 1;
        if self.replaced > MAX_REPLACED {
            return refuse("слишком много шаблонов (шаблон вызывает сам себя)");
        }
        let start = self.pos;
        let folded = fold_name(name);
        let source = self.source;
        let mut found = source
            .templates
            .iter()
            .filter(|(head, _)| fold_name(head_name(head)) == folded);
        let (end, text) = match (found.next(), built_in(name)) {
            (Some((head, body)), _) => {
                if found.next().is_some() {
                    return refuse(format!("несколько шаблонов {name}"));
                }
                let Some(params) = head_params(head) else {
                    return refuse(format!("заголовок шаблона {name}"));
                };
                self.pos += len;
                let args = self.arguments()?;
                (self.pos, body_of(name, body, &params, &args)?)
            }
            (None, Some(BuiltIn::Table)) => match source.table {
                Some(table) => (start + len, format!("\"{table}\"")),
                None => return refuse("имя текущей таблицы"),
            },
            (None, Some(BuiltIn::Right)) => (start + len, format!("\"{}\"", source.right)),
            (None, None) => return refuse(format!("шаблон {name} не существует")),
        };
        if self.buf.len() + text.len() > MAX_TEXT {
            return refuse("слишком длинный текст ограничения");
        }
        self.buf.replace_range(start..end, &text);
        self.pos = start;
        Ok(())
    }

    fn arguments(&mut self) -> Read<Vec<String>> {
        let rest = self.rest();
        let mut at = blank(rest);
        if !rest.get(at..).unwrap_or_default().starts_with('(') {
            return Ok(Vec::new());
        }
        at += 1;
        let mut out = Vec::new();
        loop {
            loop {
                let tail = rest.get(at..).unwrap_or_default();
                at += blank(tail);
                let tail = rest.get(at..).unwrap_or_default();
                if out.is_empty() || !tail.starts_with("//") {
                    break;
                }
                at += comment(tail);
            }
            let tail = rest.get(at..).unwrap_or_default();
            if tail.starts_with(')') && out.is_empty() {
                at += 1;
                break;
            }
            if !tail.starts_with('"') {
                return refuse("незавершенный список параметров шаблона");
            }
            let Some(n) = literal(tail) else {
                return refuse("незавершенная строка");
            };
            out.push(tail.get(1..n - 1).unwrap_or_default().replace("\"\"", "\""));
            at += n;
            let tail = rest.get(at..).unwrap_or_default();
            at += blank(tail);
            let tail = rest.get(at..).unwrap_or_default();
            if tail.starts_with(',') {
                at += 1;
            } else if tail.starts_with(')') {
                at += 1;
                break;
            } else {
                return refuse("незавершенный список параметров шаблона");
            }
        }
        self.pos += at;
        Ok(out)
    }
}

fn body_of(name: &str, body: &str, params: &[&str], args: &[String]) -> Read<String> {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    let (mut numbered, mut named) = (0usize, false);
    let mut commented = false;
    while let Some(c) = rest.chars().next() {
        if c == '\n' {
            commented = false;
        } else if rest.starts_with("//") {
            commented = true;
        }
        if c != '#' {
            out.push(c);
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
            continue;
        }
        let tail = rest.get(1..).unwrap_or_default();
        if tail.starts_with('#') {
            out.push_str(if commented { "##" } else { "#" });
            rest = tail.get(1..).unwrap_or_default();
            continue;
        }
        let w = word(tail);
        if w.is_empty() {
            if commented {
                out.push('#');
                rest = tail;
                continue;
            }
            return refuse(format!("# без имени в шаблоне {name}"));
        }
        let after = tail.get(w.len()..).unwrap_or_default();
        let folded = fold_name(w);
        if folded == fold_name("Параметр") || folded == fold_name("Parameter") {
            let inner = after.trim_start();
            let number = inner
                .strip_prefix('(')
                .and_then(|s| s.split_once(')'))
                .and_then(|(n, tail)| Some((n.trim().parse::<usize>().ok()?, tail)));
            let Some((n, tail)) = number.filter(|(n, _)| *n > 0) else {
                return refuse(format!("номер параметра в шаблоне {name}"));
            };
            numbered = numbered.max(n);
            if commented {
                out.push_str(rest.get(..rest.len() - tail.len()).unwrap_or_default());
            } else if let Some(arg) = args.get(n - 1) {
                out.push_str(arg);
            }
            rest = tail;
            continue;
        }
        match params.iter().position(|p| *p == w) {
            Some(i) if !commented => {
                named = true;
                if let Some(arg) = args.get(i) {
                    out.push_str(arg);
                }
            }
            _ => {
                out.push('#');
                out.push_str(w);
            }
        }
        rest = after;
    }
    if named && numbered > 0 {
        return refuse(format!("параметры по имени и по номеру в шаблоне {name}"));
    }
    if params.len().max(numbered) != args.len() {
        return refuse(format!(
            "неверное количество параметров при использовании шаблона {name}"
        ));
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Or,
    And,
    Eq,
    Ne,
    Add,
}

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Constant(Scalar),
    Param(String),
    BuiltIn(BuiltIn),
    EmptyRef(String),
    Contains(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
}

struct Context<'a> {
    known: &'a [(String, Scalar)],
    source: &'a Source<'a>,
    names: &'a mut dyn Names,
}

impl Expr {
    fn params(&self, out: &mut Vec<String>) {
        match self {
            Expr::Param(name) => out.push(name.clone()),
            Expr::Contains(a, b) | Expr::Binary(_, a, b) => {
                a.params(out);
                b.params(out);
            }
            Expr::Not(a) => a.params(out),
            Expr::Constant(_) | Expr::BuiltIn(_) | Expr::EmptyRef(_) => {}
        }
    }

    fn value(&self, cx: &mut Context<'_>) -> Read<Scalar> {
        Ok(match self {
            Expr::Constant(v) => v.clone(),
            Expr::Param(name) => {
                let folded = fold_name(name);
                match cx.known.iter().find(|(n, _)| fold_name(n) == folded) {
                    Some((_, v)) => v.clone(),
                    None => return refuse(format!("параметр {name}")),
                }
            }
            Expr::BuiltIn(BuiltIn::Table) => match cx.source.table {
                Some(table) => Scalar::Text(table.to_string()),
                None => return refuse("имя текущей таблицы"),
            },
            Expr::BuiltIn(BuiltIn::Right) => Scalar::Text(cx.source.right.to_string()),
            Expr::EmptyRef(path) => match cx.names.empty_ref(path) {
                Some(r) => Scalar::Ref(r),
                None => return refuse(format!("значение {path}")),
            },
            Expr::Contains(a, b) => match (a.value(cx)?, b.value(cx)?) {
                (Scalar::Text(a), Scalar::Text(b)) => Scalar::Bool(contains(&a, &b)),
                _ => return refuse("неверные параметры СтрСодержит"),
            },
            Expr::Not(a) => match a.value(cx)? {
                Scalar::Bool(b) => Scalar::Bool(!b),
                _ => return refuse("неверные параметры НЕ"),
            },
            Expr::Binary(op @ (Op::And | Op::Or), a, b) => {
                let decides = *op == Op::Or;
                match a.value(cx)? {
                    Scalar::Bool(v) if v == decides => Scalar::Bool(decides),
                    Scalar::Bool(_) => match b.value(cx)? {
                        Scalar::Bool(v) => Scalar::Bool(v),
                        _ => return refuse("неверные параметры И, ИЛИ"),
                    },
                    _ => return refuse("неверные параметры И, ИЛИ"),
                }
            }
            Expr::Binary(op @ (Op::Eq | Op::Ne), a, b) => {
                let equal = equal(&a.value(cx)?, &b.value(cx)?)?;
                Scalar::Bool(equal == (*op == Op::Eq))
            }
            Expr::Binary(Op::Add, a, b) => match (a.value(cx)?, b.value(cx)?) {
                (Scalar::Text(a), Scalar::Text(b)) => Scalar::Text(a + &b),
                _ => return refuse("неверные параметры +"),
            },
        })
    }
}

fn contains(text: &str, what: &str) -> bool {
    if what.is_empty() {
        return !text.is_empty();
    }
    let fold = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<String>();
    fold(text).contains(&fold(what))
}

fn told_apart(s: &str) -> bool {
    !s.chars().any(|c| {
        (c.is_control() && !c.is_whitespace())
            || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}')
            || matches!(c, '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{1ab0}'..='\u{1aff}'
                | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
    })
}

fn equal(a: &Scalar, b: &Scalar) -> Read<bool> {
    Ok(match (a, b) {
        (Scalar::Null, _) | (_, Scalar::Null) => return refuse("сравнение с Null"),
        (Scalar::Text(a), Scalar::Text(b)) => {
            if a != b && !(told_apart(a) && told_apart(b)) {
                return refuse("сравнение строк с невидимыми или составными символами");
            }
            a == b
        }
        (Scalar::Number(a), Scalar::Number(b)) => a.cmp(b) == Ordering::Equal,
        (Scalar::Array(_), Scalar::Array(_)) => return refuse("сравнение массивов"),
        (a, b) => a == b,
    })
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    fn space(&mut self) -> Read<()> {
        loop {
            self.pos += blank(self.rest());
            let rest = self.rest();
            if rest.starts_with("//") || rest.starts_with("--") {
                self.pos += comment(rest);
            } else if let Some(tail) = rest.strip_prefix("/*") {
                match tail.find("*/") {
                    Some(n) => self.pos += n + 4,
                    None => return refuse("незавершенный комментарий"),
                }
            } else {
                return Ok(());
            }
        }
    }

    fn keyword(&mut self, ru: &str, en: &str) -> Read<bool> {
        self.space()?;
        let w = word(self.rest());
        let folded = fold_name(w);
        if w.is_empty() || (folded != fold_name(ru) && folded != fold_name(en)) {
            return Ok(false);
        }
        self.pos += w.len();
        Ok(true)
    }

    fn sign(&mut self, sign: &str) -> Read<bool> {
        self.space()?;
        let found = self.rest().starts_with(sign);
        if found {
            self.pos += sign.len();
        }
        Ok(found)
    }

    fn expression(&mut self) -> Read<Expr> {
        let e = self.or(0)?;
        self.space()?;
        Ok(e)
    }

    fn or(&mut self, depth: usize) -> Read<Expr> {
        if depth > MAX_DEPTH {
            return refuse("слишком глубокое выражение");
        }
        let mut left = self.and(depth)?;
        while self.keyword("ИЛИ", "OR")? {
            left = Expr::Binary(Op::Or, Box::new(left), Box::new(self.and(depth)?));
        }
        Ok(left)
    }

    fn and(&mut self, depth: usize) -> Read<Expr> {
        let mut left = self.not(depth)?;
        while self.keyword("И", "AND")? {
            left = Expr::Binary(Op::And, Box::new(left), Box::new(self.not(depth)?));
        }
        Ok(left)
    }

    fn not(&mut self, depth: usize) -> Read<Expr> {
        if self.keyword("НЕ", "NOT")? {
            if depth > MAX_DEPTH {
                return refuse("слишком глубокое выражение");
            }
            return Ok(Expr::Not(Box::new(self.not(depth + 1)?)));
        }
        self.comparison(depth)
    }

    fn comparison(&mut self, depth: usize) -> Read<Expr> {
        let mut left = self.sum(depth)?;
        loop {
            let op = if self.sign("<>")? {
                Op::Ne
            } else if self.sign("=")? {
                Op::Eq
            } else {
                break;
            };
            left = Expr::Binary(op, Box::new(left), Box::new(self.sum(depth)?));
        }
        Ok(left)
    }

    fn sum(&mut self, depth: usize) -> Read<Expr> {
        let mut left = self.operand(depth)?;
        while self.sign("+")? {
            left = Expr::Binary(Op::Add, Box::new(left), Box::new(self.operand(depth)?));
        }
        Ok(left)
    }

    fn expect(&mut self, sign: &str) -> Read<()> {
        if self.sign(sign)? {
            Ok(())
        } else {
            refuse(format!("ожидается {sign} в выражении #Если"))
        }
    }

    fn operand(&mut self, depth: usize) -> Read<Expr> {
        self.space()?;
        let rest = self.rest();
        let Some(first) = rest.chars().next() else {
            return refuse("ожидается логическое выражение");
        };
        match first {
            '(' => {
                self.pos += 1;
                let e = self.or(depth + 1)?;
                self.expect(")")?;
                return Ok(e);
            }
            '"' => {
                let Some(n) = literal(rest) else {
                    return refuse("незавершенный литерал строки");
                };
                self.pos += n;
                let text = rest.get(1..n - 1).unwrap_or_default().replace("\"\"", "\"");
                return Ok(Expr::Constant(Scalar::Text(text)));
            }
            '&' => {
                let name = word(rest.get(1..).unwrap_or_default());
                let after = rest.get(1 + name.len()..).unwrap_or_default();
                if name.is_empty() || after.starts_with('.') {
                    return refuse("имя параметра в выражении #Если");
                }
                self.pos += 1 + name.len();
                return Ok(Expr::Param(name.to_string()));
            }
            '#' => {
                let name = word(rest.get(1..).unwrap_or_default());
                let Some(b) = built_in(name) else {
                    return refuse(format!("#{name} в выражении #Если"));
                };
                self.pos += 1 + name.len();
                return Ok(Expr::BuiltIn(b));
            }
            c if c.is_ascii_digit() => {
                let n = rest
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len());
                let digits = rest.get(..n).unwrap_or_default();
                let next = rest.get(n..).unwrap_or_default();
                let Ok(value) = digits.parse::<i64>() else {
                    return refuse("число в выражении #Если");
                };
                if next.starts_with(|c: char| c == '.' || is_word(c)) {
                    return refuse("число в выражении #Если");
                }
                self.pos += n;
                return Ok(Expr::Constant(Scalar::Number(Number::from_i64(value))));
            }
            _ => {}
        }
        for (ru, en, value) in [
            ("ИСТИНА", "TRUE", Scalar::Bool(true)),
            ("ЛОЖЬ", "FALSE", Scalar::Bool(false)),
            ("НЕОПРЕДЕЛЕНО", "UNDEFINED", Scalar::Undefined),
        ] {
            if self.keyword(ru, en)? {
                return Ok(Expr::Constant(value));
            }
        }
        if self.keyword("СтрСодержит", "StrContains")? {
            self.expect("(")?;
            let a = self.or(depth + 1)?;
            self.expect(",")?;
            let b = self.or(depth + 1)?;
            self.expect(")")?;
            return Ok(Expr::Contains(Box::new(a), Box::new(b)));
        }
        if self.keyword("ЗНАЧЕНИЕ", "VALUE")? {
            self.expect("(")?;
            self.space()?;
            let rest = self.rest();
            let n = rest
                .find(|c: char| !is_word(c) && c != '.')
                .unwrap_or(rest.len());
            let path = rest.get(..n).unwrap_or_default().to_string();
            self.pos += n;
            self.expect(")")?;
            return Ok(Expr::EmptyRef(path));
        }
        refuse(format!(
            "операнд {} в выражении #Если",
            word(rest).chars().take(40).collect::<String>()
        ))
    }
}
