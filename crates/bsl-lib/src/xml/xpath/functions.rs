use super::eval::{Eval, R};
use super::{Context, EvalError, Meter, Value, XPathError, XPathErrorKind, boolean_of};

fn arity<E>() -> EvalError<E> {
    EvalError::XPath(XPathError::new(XPathErrorKind::InvalidArity))
}

fn invalid_type<E>() -> EvalError<E> {
    EvalError::XPath(XPathError::new(XPathErrorKind::InvalidType))
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn half_up(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

pub(super) fn core<M: Meter>(
    e: &mut Eval<'_, M>,
    name: &str,
    args: Vec<Value>,
    ctx: Context,
) -> R<Value, M::Error> {
    let n = args.len();
    let need = |ok: bool| if ok { Ok(()) } else { Err(arity()) };
    let slots = std::cell::RefCell::new(args.into_iter().map(Some).collect::<Vec<_>>());
    let arg = |_: &mut Eval<'_, M>, i: usize| -> R<Value, M::Error> {
        slots
            .borrow_mut()
            .get_mut(i)
            .and_then(Option::take)
            .ok_or_else(|| EvalError::XPath(XPathError::invalid()))
    };
    let context_value = Value::NodeSet(vec![ctx.node]);
    Ok(match name {
        "last" => {
            need(n == 0)?;
            Value::Number(ctx.size as f64)
        }
        "position" => {
            need(n == 0)?;
            Value::Number(ctx.position as f64)
        }
        "count" => {
            need(n == 1)?;
            match arg(e, 0)? {
                Value::NodeSet(s) => Value::Number(s.len() as f64),
                _ => return Err(invalid_type()),
            }
        }
        "id" => {
            need(n == 1)?;
            let v = arg(e, 0)?;
            let text = match &v {
                Value::NodeSet(s) => {
                    let mut all = String::new();
                    for x in s {
                        all.push_str(&e.node_string(*x)?);
                        all.push(' ');
                    }
                    all
                }
                other => e.string(other)?,
            };
            let ids: Vec<&str> = text.split(is_blank).filter(|s| !s.is_empty()).collect();
            if e.doc.root_of(ctx.node) != 0 {
                let mut work = 0;
                let found = e.doc.by_id_in_tree(ctx.node, &ids, &mut work);
                e.charge(work)?;
                match found {
                    Some(found) => Value::NodeSet(found),
                    None => {
                        return Err(EvalError::XPath(XPathError::Unsupported(
                            "id() в дереве с xml:id не NCName".into(),
                        )));
                    }
                }
            } else {
                Value::NodeSet(e.doc.by_id(&ids))
            }
        }
        "local-name" | "namespace-uri" | "name" => {
            need(n <= 1)?;
            let node = if n == 0 {
                Some(ctx.node)
            } else {
                match arg(e, 0)? {
                    Value::NodeSet(s) => s.first().copied(),
                    _ => return Err(invalid_type()),
                }
            };
            let Some(node) = node else {
                return Ok(Value::String(String::new()));
            };
            let s = match name {
                "local-name" => e.doc.local_name(node).to_string(),
                "namespace-uri" => e.doc.namespace_uri(node).to_string(),
                _ => e.doc.qname(node),
            };
            Value::String(s)
        }
        "string" => {
            need(n <= 1)?;
            let v = if n == 0 { context_value } else { arg(e, 0)? };
            Value::String(e.string(&v)?)
        }
        "concat" => {
            need(n >= 2)?;
            let mut out = String::new();
            for i in 0..n {
                let v = arg(e, i)?;
                out.push_str(&e.string(&v)?);
            }
            Value::String(out)
        }
        "starts-with" | "contains" | "substring-before" | "substring-after" => {
            need(n == 2)?;
            let a = arg(e, 0)?;
            let a = e.string(&a)?;
            let b = arg(e, 1)?;
            let b = e.string(&b)?;
            e.charge((a.len() as u64).saturating_mul(b.len().max(1) as u64) / 64 + 1)?;
            match name {
                "starts-with" => Value::Boolean(a.starts_with(&b)),
                "contains" => Value::Boolean(a.contains(&b)),
                "substring-before" => {
                    Value::String(a.find(&b).map(|i| a[..i].to_string()).unwrap_or_default())
                }
                _ => Value::String(
                    a.find(&b)
                        .map(|i| a[i + b.len()..].to_string())
                        .unwrap_or_default(),
                ),
            }
        }
        "substring" => {
            need(n == 2 || n == 3)?;
            let s = arg(e, 0)?;
            let s = e.string(&s)?;
            let start = arg(e, 1)?;
            let start = e.number(&start)?;
            let len = if n == 3 {
                let l = arg(e, 2)?;
                Some(e.number(&l)?)
            } else {
                None
            };
            let mut i: i64 = 1;
            let mut j: i64 = i64::from(i32::MAX);
            if start.is_nan() || start >= f64::from(i32::MAX) {
                i = i64::from(i32::MAX);
            } else if start >= 1.0 {
                i = start as i64;
                if start - start.floor() >= 0.5 {
                    i += 1;
                }
            }
            if let Some(le) = len {
                let end = half_up(start) + half_up(le);
                if end.is_nan() || end < 1.0 {
                    j = 1;
                } else if end < f64::from(i32::MAX) {
                    j = end as i64;
                }
            }
            let out: String = if i < j {
                s.chars()
                    .skip(usize::try_from(i - 1).unwrap_or(usize::MAX))
                    .take(usize::try_from(j - i).unwrap_or(usize::MAX))
                    .collect()
            } else {
                String::new()
            };
            Value::String(out)
        }
        "string-length" => {
            need(n <= 1)?;
            let v = if n == 0 { context_value } else { arg(e, 0)? };
            let s = e.string(&v)?;
            Value::Number(s.chars().count() as f64)
        }
        "normalize-space" => {
            need(n <= 1)?;
            let v = if n == 0 { context_value } else { arg(e, 0)? };
            let s = e.string(&v)?;
            let words: Vec<&str> = s.split(is_blank).filter(|w| !w.is_empty()).collect();
            Value::String(words.join(" "))
        }
        "translate" => {
            need(n == 3)?;
            let s = arg(e, 0)?;
            let s = e.string(&s)?;
            let from = arg(e, 1)?;
            let from: Vec<char> = e.string(&from)?.chars().collect();
            let to = arg(e, 2)?;
            let to: Vec<char> = e.string(&to)?.chars().collect();
            e.charge((s.len() as u64).saturating_mul(from.len().max(1) as u64) / 64 + 1)?;
            let out: String = s
                .chars()
                .filter_map(|c| match from.iter().position(|f| *f == c) {
                    Some(k) => to.get(k).copied(),
                    None => Some(c),
                })
                .collect();
            Value::String(out)
        }
        "boolean" => {
            need(n == 1)?;
            Value::Boolean(boolean_of(&arg(e, 0)?))
        }
        "not" => {
            need(n == 1)?;
            Value::Boolean(!boolean_of(&arg(e, 0)?))
        }
        "true" | "false" => {
            need(n == 0)?;
            Value::Boolean(name == "true")
        }
        "lang" => {
            need(n == 1)?;
            let v = arg(e, 0)?;
            let lang = e.string(&v)?;
            let the = e
                .doc
                .lang(ctx.node, &mut *e.meter)
                .map_err(EvalError::Meter)?;
            let ok = the.is_some_and(|the| {
                let the = the.as_bytes();
                let l = lang.as_bytes();
                l.iter()
                    .enumerate()
                    .all(|(i, c)| the.get(i).is_some_and(|t| t.eq_ignore_ascii_case(c)))
                    && matches!(the.get(l.len()), None | Some(b'-'))
            });
            Value::Boolean(ok)
        }
        "number" => {
            need(n <= 1)?;
            let v = if n == 0 { context_value } else { arg(e, 0)? };
            Value::Number(e.number(&v)?)
        }
        "sum" => {
            need(n == 1)?;
            let Value::NodeSet(s) = arg(e, 0)? else {
                return Err(invalid_type());
            };
            let mut total = 0.0;
            for x in &s {
                let t = e.node_string(*x)?;
                total += super::number::parse_number(&t);
            }
            Value::Number(total)
        }
        "floor" | "ceiling" | "round" => {
            need(n == 1)?;
            let v = arg(e, 0)?;
            let x = e.number(&v)?;
            Value::Number(match name {
                "floor" => x.floor(),
                "ceiling" => x.ceil(),
                _ if (-0.5..0.5).contains(&x) => x * 0.0,
                _ => half_up(x),
            })
        }
        "escape-uri" => {
            return Err(EvalError::XPath(XPathError::Unsupported(
                "escape-uri".into(),
            )));
        }
        _ => {
            return Err(EvalError::XPath(XPathError::new(
                XPathErrorKind::UnknownFunction,
            )));
        }
    })
}
