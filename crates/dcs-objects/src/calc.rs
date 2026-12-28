use crate::compose::fold;
use bsl_vm::{CallResult, Execution, Value};
use query_syntax::{ParseMode, ast};

pub(crate) fn untyped(ex: &mut Execution, t: &Value) -> CallResult<bool> {
    if matches!(t, Value::Undefined) {
        return Ok(true);
    }
    let types = ex.call_method(t, "Типы", &mut [], true)?;
    let n = ex.call_method(&types, "Количество", &mut [], true)?;
    Ok(matches!(n, Value::Number(n) if n.is_zero()))
}

pub(crate) fn prepared(ex: &mut Execution, expr: &str) -> CallResult<String> {
    let mut out = String::new();
    let mut now = None;
    let mut rest = expr;
    while let Some(c) = rest.chars().next() {
        if c == '"' {
            let end = string_end(rest);
            let (lit, tail) = rest.split_at(end);
            let word = lit.trim_matches('"');
            let unit = UNITS.iter().any(|u| fold(u) == fold(word))
                && out.trim_end().ends_with(',')
                && innermost_function(&out)
                    .is_some_and(|f| DATES.iter().any(|d| fold(d) == fold(f)));
            out.push_str(if unit { word } else { lit });
            rest = tail;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
                .unwrap_or(rest.len());
            let (word, tail) = rest.split_at(end);
            let call = tail.trim_start().strip_prefix('(').map(str::trim_start);
            let after = call.and_then(|t| t.strip_prefix(')'));
            let today = ["ТекущаяДата", "CurrentDate"]
                .iter()
                .any(|n| fold(n) == fold(word));
            if let (true, Some(after)) = (today, after) {
                let d = match &now {
                    Some(d) => String::clone(d),
                    None => {
                        let v = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
                        let f = Value::from("ДФ='yyyy, M, d, H, m, s'");
                        let args = &mut [bsl_vm::Arg::Val(v), bsl_vm::Arg::Val(f)];
                        let t = ex.call_global("Формат", args)?;
                        format!("ДАТАВРЕМЯ({})", ex.present(&t)?.to_string_lossy())
                    }
                };
                out.push_str(&d);
                now = Some(d);
                rest = after;
                continue;
            }
            out.push_str(word);
            rest = tail;
            continue;
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    Ok(out)
}

const DATES: [&str; 8] = [
    "РазностьДат",
    "DateDiff",
    "ДобавитьКДате",
    "DateAdd",
    "НачалоПериода",
    "BeginOfPeriod",
    "КонецПериода",
    "EndOfPeriod",
];
const UNITS: [&str; 14] = [
    "Секунда",
    "Second",
    "Минута",
    "Minute",
    "Час",
    "Hour",
    "День",
    "Day",
    "Месяц",
    "Month",
    "Квартал",
    "Quarter",
    "Год",
    "Year",
];

fn string_end(s: &str) -> usize {
    let mut chars = s.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c == '"' {
            match chars.peek() {
                Some((_, '"')) => {
                    chars.next();
                }
                _ => return i + 1,
            }
        }
    }
    s.len()
}

fn innermost_function(text: &str) -> Option<&str> {
    let mut depth = 0usize;
    for (i, c) in text.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' if depth == 0 => {
                let head = text.get(..i)?.trim_end();
                let at = head
                    .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .map_or(0, |j| {
                        j + head
                            .get(j..)
                            .and_then(|t| t.chars().next())
                            .map_or(1, char::len_utf8)
                    });
                return head.get(at..);
            }
            '(' => depth -= 1,
            _ => {}
        }
    }
    None
}

pub(crate) fn chosen(expr: &str, equal: &dyn Fn(&str, &str) -> Option<bool>) -> String {
    let whole = || expr.to_string();
    let Ok((text, e)) = parsed(expr) else {
        return whole();
    };
    let ast::ExprKind::Case {
        operand: None,
        whens,
        else_,
        ..
    } = &e.kind
    else {
        return whole();
    };
    let of = |e: &ast::Expr| {
        let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
        text.get(at(e.span.start)..at(e.span.end))
            .map_or_else(whole, str::to_string)
    };
    for w in whens {
        let ast::ExprKind::Compare {
            op: ast::CmpOp::Eq,
            l,
            r,
            ..
        } = &w.cond.kind
        else {
            return whole();
        };
        let told = match (&l.kind, &r.kind) {
            (ast::ExprKind::Param(p), ast::ExprKind::Lit(ast::Lit::Number(n)))
            | (ast::ExprKind::Lit(ast::Lit::Number(n)), ast::ExprKind::Param(p)) => {
                equal(&p.name.text, &n.digits)
            }
            _ => None,
        };
        match told {
            Some(true) => return of(&w.then),
            Some(false) => {}
            None => return whole(),
        }
    }
    else_.as_ref().map_or_else(|| "NULL".to_string(), |e| of(e))
}

pub(crate) fn bare(expr: &str) -> &str {
    expr.trim()
        .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']'))
        .trim()
}

const PREFIX: &str = "ВЫБРАТЬ ";

fn parsed(expr: &str) -> Result<(String, ast::Expr), String> {
    let text = format!("{PREFIX}{expr}");
    let mut schema = query_builder::parse(&text, ParseMode::Dcs)
        .map_err(|e| format!("выражение {expr}: {e:?}"))?;
    let [query_builder::Stmt::Select(q)] = schema.batch.as_mut_slice() else {
        return Err(format!("выражение {expr}"));
    };
    let [op] = q.operators.as_mut_slice() else {
        return Err(format!("выражение {expr}"));
    };
    if !op.sources.is_empty() || !op.filter.is_empty() || op.group.is_some() {
        return Err(format!("выражение {expr}"));
    }
    let [item] = op.fields.as_mut_slice() else {
        return Err(format!("выражение {expr}"));
    };
    if item.alias.is_some() {
        return Err(format!("выражение {expr}"));
    }
    match &item.kind {
        ast::ItemKind::Expr(e) => Ok((text, e.clone())),
        _ => Err(format!("выражение {expr}")),
    }
}

pub(crate) fn fields_of(expr: &str, known: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let (_, e) = parsed(expr)?;
    let mut out = Vec::new();
    walk(&e, &mut |p| {
        let [part] = p.parts.as_slice() else {
            let name: Vec<&str> = p.parts.iter().map(|i| &*i.text).collect();
            return Err(format!("поле через точку {}", name.join(".")));
        };
        if !known(&part.text) {
            return Err(format!("поле {} не поле набора", part.text));
        }
        if !out.iter().any(|o: &String| fold(o) == fold(&part.text)) {
            out.push(part.text.to_string());
        }
        Ok(())
    })?;
    Ok(out)
}

pub(crate) fn query_text(
    expr: &str,
    source: &dyn Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let (text, e) = parsed(expr)?;
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    walk(&e, &mut |p| {
        let [part] = p.parts.as_slice() else {
            return Err("поле через точку".to_string());
        };
        let s = source(&part.text).ok_or_else(|| format!("поле {} не в запросе", part.text))?;
        let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
        spans.push((at(part.span.start), at(part.span.end), format!("({s})")));
        Ok(())
    })?;
    spans.sort_by_key(|s| s.0);
    let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    let (start, end) = (at(e.span.start), at(e.span.end));
    let mut out = String::new();
    let mut pos = start;
    for (s, t, r) in spans {
        out.push_str(text.get(pos..s).ok_or("позиция выражения")?);
        out.push_str(&r);
        pos = t;
    }
    out.push_str(text.get(pos..end).ok_or("позиция выражения")?);
    Ok(out)
}

fn walk(e: &ast::Expr, f: &mut dyn FnMut(&ast::Path) -> Result<(), String>) -> Result<(), String> {
    use ast::ExprKind as K;
    match &e.kind {
        K::Lit(ast::Lit::Undefined) => Err("Неопределено".into()),
        K::Lit(_) | K::Value { .. } => Ok(()),
        K::Param(p) => Err(format!("параметр &{}", p.name.text)),
        K::Path(p) => f(p),
        K::Chain { first, rest } => {
            walk(first, f)?;
            for op in rest {
                if op.op == ast::BinOp::Div {
                    return Err("деление".into());
                }
                walk(&op.expr, f)?;
            }
            Ok(())
        }
        K::Unary { expr, .. } | K::Paren(expr) => walk(expr, f),
        K::Compare { l, r, .. } => {
            walk(l, f)?;
            walk(r, f)
        }
        K::IsNull { l, .. } => walk(l, f),
        K::Case {
            operand,
            whens,
            else_,
            ..
        } => {
            if let Some(o) = operand {
                walk(o, f)?;
            }
            for w in whens {
                walk(&w.cond, f)?;
                walk(&w.then, f)?;
            }
            if let Some(x) = else_ {
                walk(x, f)?;
            }
            Ok(())
        }
        K::Func {
            func: query_syntax::kw::Func::IsNull,
            distinct: None,
            args: ast::FuncArgs::List(args),
            ..
        } if args.len() == 2 => {
            for a in args {
                walk(a, f)?;
            }
            Ok(())
        }
        K::Func {
            func:
                query_syntax::kw::Func::DateDiff
                | query_syntax::kw::Func::DateAdd
                | query_syntax::kw::Func::BeginOfPeriod
                | query_syntax::kw::Func::EndOfPeriod,
            distinct: None,
            args: ast::FuncArgs::List(args),
            ..
        } => {
            for a in args.iter().filter(|a| !of_unit(a)) {
                walk(a, f)?;
            }
            Ok(())
        }
        K::Func { func, .. } => Err(format!("функция {func:?}")),
        K::In { .. } => Err("В".into()),
        K::Between { .. } => Err("МЕЖДУ".into()),
        K::Like { .. } => Err("ПОДОБНО".into()),
        K::Refs { .. } => Err("ССЫЛКА".into()),
        K::Cast { .. } => Err("ВЫРАЗИТЬ".into()),
        K::TypeOf { .. } => Err("ТИП".into()),
        K::DateTime { args, .. } => {
            for a in args {
                walk(a, f)?;
            }
            Ok(())
        }
        K::Deref { .. } | K::Tuple(_) | K::Dcs(_) => Err("вид выражения".into()),
    }
}

fn of_unit(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Path(p) => match p.parts.as_slice() {
            [one] => UNITS.iter().any(|u| fold(u) == fold(&one.text)),
            _ => false,
        },
        _ => false,
    }
}
