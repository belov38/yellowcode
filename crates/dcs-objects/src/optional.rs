use crate::compose::fold;
use query_builder::{Join, Operator, Schema, Source, Stmt, Table};
use query_syntax::ast::{self, Expr, ExprKind, FuncArgs, InRhs, ItemKind, Lit};
use query_syntax::{Func, ScriptVariant, Span};

pub fn for_columns(
    text: &str,
    used: &[String],
    auto_fill: bool,
    transitive: bool,
) -> Option<String> {
    let mut schema = query_builder::parse(text, query_syntax::ParseMode::Dcs).ok()?;
    let op = one_operator(&mut schema)?;
    if !op.sources.iter().any(has_optional) {
        return None;
    }
    let mut names = Vec::with_capacity(op.fields.len());
    for f in &op.fields {
        names.push(column_name(f)?);
    }
    let (available, renamed) = available(op)?;
    if !available.iter().all(|a| names.contains(a)) {
        return None;
    }
    if used.iter().any(|u| {
        let u = fold(u);
        !names.contains(&u) && renamed.contains(&u)
    }) {
        return None;
    }
    let mut keep = names
        .iter()
        .map(|n| used.iter().any(|u| fold(u) == *n) || !(auto_fill || available.contains(n)));
    op.fields.retain(|_| keep.next().unwrap_or(true));
    if op.fields.is_empty() {
        return None;
    }
    let mut all = Vec::new();
    for s in &op.sources {
        aliases(s, &mut all);
    }
    let mut wanted = Vec::new();
    for f in &op.fields {
        let ItemKind::Expr(e) = &f.kind else {
            return None;
        };
        heads(e, &all, &mut wanted)?;
    }
    for e in &op.filter {
        heads(e, &all, &mut wanted)?;
    }
    if transitive {
        loop {
            let before = wanted.len();
            for s in &op.sources {
                named_by_blocks(s, &all, &mut wanted)?;
            }
            if wanted.len() == before {
                break;
            }
        }
    }
    for s in &mut op.sources {
        drop_unused(s, &wanted);
    }
    op.dcs.clear();
    Some(printed(&schema))
}

pub fn without_conditions_of(text: &str, unset: &[String]) -> Option<String> {
    let mut schema = query_builder::parse(text, query_syntax::ParseMode::Dcs).ok()?;
    let op = one_operator(&mut schema)?;
    let mut changed = false;
    for s in &mut op.sources {
        clear_conditions(s, unset, &mut changed);
    }
    changed.then(|| printed(&schema))
}

fn clear_conditions(s: &mut Source, unset: &[String], changed: &mut bool) {
    for j in &mut s.joins {
        if j.optional {
            let before = j.on.len();
            j.on.retain(|c| {
                let mut hit = false;
                let seen = walk(&c.expr, &mut |e| {
                    if let ExprKind::Param(p) = &e.kind {
                        hit |= unset.iter().any(|u| fold(u) == fold(&p.name.text));
                    }
                });
                !(hit && seen.is_some())
            });
            *changed |= j.on.len() != before;
            if j.on.is_empty() && before != 0 {
                j.on.push(query_builder::JoinCond {
                    expr: Expr {
                        kind: ExprKind::Lit(Lit::Bool(true)),
                        span: Span { start: 0, end: 0 },
                    },
                    api: false,
                });
            }
        }
        clear_conditions(&mut j.right, unset, changed);
    }
}

pub(crate) fn printed(schema: &Schema) -> String {
    query_builder::pretty(
        &query_builder::to_ast(schema, query_builder::Conventions::AsWritten),
        ScriptVariant::Russian,
    )
}

fn one_operator(schema: &mut Schema) -> Option<&mut Operator> {
    let [Stmt::Select(q)] = schema.batch.as_mut_slice() else {
        return None;
    };
    if !q.order.is_empty() || q.totals.is_some() || q.into.is_some() || !q.dcs.is_empty() {
        return None;
    }
    let [op] = q.operators.as_mut_slice() else {
        return None;
    };
    (op.group.is_none() && op.having.is_empty()).then_some(op)
}

fn has_optional(s: &Source) -> bool {
    s.joins.iter().any(|j| j.optional || has_optional(&j.right))
}

fn column_name(f: &ast::SelectItem) -> Option<String> {
    if let Some(a) = &f.alias {
        return Some(fold(&a.name.text));
    }
    match &f.kind {
        ItemKind::Expr(Expr {
            kind: ExprKind::Path(p),
            ..
        }) if p.parts.len() == 2 => p.parts.last().map(|i| fold(&i.text)),
        _ => None,
    }
}

fn available(op: &Operator) -> Option<(Vec<String>, Vec<String>)> {
    let (mut columns, mut aliases) = (Vec::new(), Vec::new());
    for b in &op.dcs {
        let ast::DcsKind::Select(l) = &b.kind else {
            continue;
        };
        for i in &l.items {
            let ExprKind::Path(p) = &i.expr.kind else {
                return None;
            };
            let [name] = p.parts.as_slice() else {
                return None;
            };
            columns.push(fold(&name.text));
            aliases.extend(i.alias.as_ref().map(|a| fold(&a.name.text)));
        }
    }
    Some((columns, aliases))
}

fn alias_of(s: &Source) -> Option<String> {
    match (&s.alias, &s.table) {
        (Some(a), _) => Some(fold(&a.name.text)),
        (None, Table::Named { path, .. }) => path.parts.last().map(|p| fold(&p.text)),
        _ => None,
    }
}

fn aliases(s: &Source, out: &mut Vec<String>) {
    out.extend(alias_of(s));
    for j in &s.joins {
        aliases(&j.right, out);
    }
}

fn heads(e: &Expr, all: &[String], out: &mut Vec<String>) -> Option<()> {
    let mut known = true;
    walk(e, &mut |x| {
        if let ExprKind::Path(p) = &x.kind {
            match p.parts.first().map(|i| fold(&i.text)) {
                Some(h) if p.parts.len() > 1 && all.contains(&h) => {
                    if !out.contains(&h) {
                        out.push(h);
                    }
                }
                _ => known = false,
            }
        }
    })?;
    known.then_some(())
}

fn walk(e: &Expr, f: &mut dyn FnMut(&Expr)) -> Option<()> {
    f(e);
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Param(_)
        | ExprKind::Path(_)
        | ExprKind::TypeOf { .. }
        | ExprKind::Value { .. } => {}
        ExprKind::Dcs(_) => return None,
        ExprKind::Chain { first, rest } => {
            walk(first, f)?;
            for o in rest {
                walk(&o.expr, f)?;
            }
        }
        ExprKind::Unary { expr, .. }
        | ExprKind::Cast { expr, .. }
        | ExprKind::Deref { expr, .. }
        | ExprKind::Paren(expr) => walk(expr, f)?,
        ExprKind::Compare { l, r, .. } => {
            walk(l, f)?;
            walk(r, f)?;
        }
        ExprKind::In { l, rhs, .. } => {
            walk(l, f)?;
            match rhs {
                InRhs::List(v) => {
                    for x in v {
                        walk(x, f)?;
                    }
                }
                InRhs::Query(_) => return None,
            }
        }
        ExprKind::Between { l, lo, hi, .. } => {
            walk(l, f)?;
            walk(lo, f)?;
            walk(hi, f)?;
        }
        ExprKind::IsNull { l, .. } | ExprKind::Refs { l, .. } => walk(l, f)?,
        ExprKind::Like { l, pattern, .. } => {
            walk(l, f)?;
            walk(pattern, f)?;
        }
        ExprKind::Tuple(v) | ExprKind::DateTime { args: v, .. } => {
            for x in v {
                walk(x, f)?;
            }
        }
        ExprKind::Case {
            operand,
            whens,
            else_,
            ..
        } => {
            for x in operand.iter().chain(else_) {
                walk(x, f)?;
            }
            for w in whens {
                walk(&w.cond, f)?;
                walk(&w.then, f)?;
            }
        }
        ExprKind::Func { func, args, .. } => {
            let unit = match func {
                Func::BeginOfPeriod | Func::EndOfPeriod | Func::DateAdd => Some(1),
                Func::DateDiff => Some(2),
                _ => None,
            };
            if let FuncArgs::List(v) = args {
                for (i, x) in v.iter().enumerate() {
                    if unit != Some(i) {
                        walk(x, f)?;
                    }
                }
            }
        }
    }
    Some(())
}

fn blocks(joins: Vec<Join>) -> Vec<Vec<Join>> {
    let mut out: Vec<Vec<Join>> = Vec::new();
    for j in joins {
        match out.last_mut() {
            Some(b) if j.same_block => b.push(j),
            _ => out.push(vec![j]),
        }
    }
    out
}

fn named_by_blocks(s: &Source, all: &[String], wanted: &mut Vec<String>) -> Option<()> {
    for b in blocks(s.joins.clone()) {
        let mut names = Vec::new();
        for j in &b {
            aliases(&j.right, &mut names);
        }
        let optional = b.iter().any(|j| j.optional);
        let stays = !optional || names.iter().any(|n| wanted.contains(n));
        if !stays {
            continue;
        }
        for j in &b {
            if optional {
                for c in &j.on {
                    heads(&c.expr, all, wanted)?;
                }
            }
            named_by_blocks(&j.right, all, wanted)?;
        }
    }
    Some(())
}

fn drop_unused(s: &mut Source, wanted: &[String]) {
    for b in blocks(std::mem::take(&mut s.joins)) {
        let mut names = Vec::new();
        for j in &b {
            aliases(&j.right, &mut names);
        }
        if b.iter().any(|j| j.optional) && !names.iter().any(|n| wanted.contains(n)) {
            continue;
        }
        for mut j in b {
            j.optional = false;
            j.same_block = false;
            drop_unused(&mut j.right, wanted);
            s.joins.push(j);
        }
    }
}
