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
        K::Func { func, .. } => Err(format!("функция {func:?}")),
        K::In { .. } => Err("В".into()),
        K::Between { .. } => Err("МЕЖДУ".into()),
        K::Like { .. } => Err("ПОДОБНО".into()),
        K::Refs { .. } => Err("ССЫЛКА".into()),
        K::Cast { .. } => Err("ВЫРАЗИТЬ".into()),
        K::TypeOf { .. } => Err("ТИП".into()),
        K::DateTime { .. } => Err("ДАТАВРЕМЯ".into()),
        K::Deref { .. } | K::Tuple(_) | K::Dcs(_) => Err("вид выражения".into()),
    }
}
