use super::paths::{item_paths_mut, paths_mut};
use super::{OpError, QueryRef, column_name, expr, is_null_filler, null_item, query_mut, unique};
use crate::model::*;
use crate::names;
use crate::open::Ctx;
use bsl_prim::fold_name;
use query_syntax::ast::{self, ExprKind, ItemKind};
use std::collections::HashSet;

pub(super) fn add_field(
    s: &mut Schema,
    q: &QueryRef,
    oi: usize,
    text: &str,
    alias: Option<&str>,
    column: Option<usize>,
    ctx: &Ctx<'_>,
) -> Result<(), OpError> {
    if let Some(n) = column
        && n >= MAX_COLUMNS
        && n >= query_mut(s, q)?.names.len()
    {
        return Err(OpError::Unsupported(
            "ВыбираемыеПоля.Добавить: номер колонки не меньше 5000",
        ));
    }
    let e = expr(s, text)?;
    let item = ast::SelectItem {
        kind: ItemKind::Expr(e),
        alias: None,
        span: super::SP,
    };
    let refs = Referred::new(s, q, ctx);
    let query = query_mut(s, q)?;
    let at = place(query, oi, item, column, &refs)?;
    if let (Some(a), Some(n)) = (alias, query.names.get_mut(at)) {
        *n = Some(a.to_string());
    }
    Ok(())
}

const MAX_COLUMNS: usize = 5000;

fn place(
    query: &mut SelectQuery,
    oi: usize,
    item: ast::SelectItem,
    column: Option<usize>,
    refs: &Referred<'_>,
) -> Result<usize, OpError> {
    keep_names(query);
    let width = query.names.len();
    let op = query.operators.get(oi).ok_or(OpError::NoOperator(oi))?;
    let at = match column {
        Some(n) => n,
        None => matching(query, oi, op, &item, refs)?.unwrap_or(width),
    };
    let mut fresh = query.clone_names();
    while query.names.len() < at {
        let name = unnamed(&fresh);
        fresh.insert(fold_name(&name));
        push_column(query, Some(name));
    }
    if at >= width {
        let name = match query.operators.get(oi) {
            Some(op) if oi > 0 => Some(match own_name(op, &item, refs)? {
                Some(n) => unique(&n, &|c| fresh.contains(&fold_name(c))),
                None => unnamed(&fresh),
            }),
            _ => None,
        };
        push_column(query, name);
    }
    let op = query.operators.get_mut(oi).ok_or(OpError::NoOperator(oi))?;
    let (mut listed, replaced) = (op.listed(), op.sets(at));
    op.loose.retain(|c| *c != at);
    if let Some(f) = op.fields.get_mut(at) {
        let null = is_null_filler(&item);
        let mut old = std::mem::replace(f, item);
        old.alias = None;
        let ordered = listed
            .iter()
            .all(|l| matches!(l, Listed::Column(c) if *c < at));
        if null || replaced || !op.listing.is_empty() || !ordered {
            if let Some(l) = listed.iter_mut().find(|l| **l == Listed::Column(at)) {
                *l = Listed::Displaced(old);
            }
            listed.push(Listed::Column(at));
            op.listing = listed;
        }
    }
    Ok(at)
}

impl Operator {
    pub fn listed(&self) -> Vec<Listed> {
        if !self.listing.is_empty() {
            return self.listing.clone();
        }
        (0..self.fields.len())
            .filter(|i| !self.loose.contains(i))
            .filter(|i| self.fields.get(*i).is_some_and(|f| !is_null_filler(f)))
            .map(Listed::Column)
            .collect()
    }

    pub fn sets(&self, column: usize) -> bool {
        if self.loose.contains(&column) {
            true
        } else if self.listing.is_empty() {
            self.fields.get(column).is_some_and(|f| !is_null_filler(f))
        } else {
            self.listing.contains(&Listed::Column(column))
        }
    }

    pub(super) fn relist(&mut self, to: impl Fn(usize) -> Option<usize>) {
        self.listing = std::mem::take(&mut self.listing)
            .into_iter()
            .filter_map(|l| match l {
                Listed::Column(c) => to(c).map(Listed::Column),
                other => Some(other),
            })
            .collect();
        self.loose = self.loose.iter().filter_map(|c| to(*c)).collect();
    }
}

pub(super) fn set_cell(
    s: &mut Schema,
    q: &QueryRef,
    oi: usize,
    column: usize,
    from: Option<usize>,
    text: Option<&str>,
    ctx: &Ctx<'_>,
) -> Result<(), OpError> {
    let new = text.map(|t| expr(s, t)).transpose()?;
    let refs = Referred::new(s, q, ctx);
    let query = query_mut(s, q)?;
    keep_names(query);
    let width = query.names.len();
    let taken = query.clone_names();
    let op = query.operators.get(oi).ok_or(OpError::NoOperator(oi))?;
    if column >= width || from.is_some_and(|f| f >= width) {
        return Err(super::lists::no_item(
            "column",
            column.max(from.unwrap_or(0)),
        ));
    }
    let other = match from {
        Some(f) if f == column => return Ok(()),
        Some(f) => f,
        None if op.sets(column) => {
            let mut old = op
                .fields
                .get(column)
                .cloned()
                .ok_or(OpError::NoOperator(oi))?;
            old.alias = None;
            let name = match own_name(op, &old, &refs)? {
                Some(n) => unique(&n, &|c| taken.contains(&fold_name(c))),
                None => unnamed(&taken),
            };
            push_column(query, Some(name));
            width
        }
        None => column,
    };
    let op = query.operators.get_mut(oi).ok_or(OpError::NoOperator(oi))?;
    if other != column {
        let last = column.max(other);
        if last >= op.fields.len() {
            return Err(super::lists::no_item("column", last));
        }
        op.listing = op.listed();
        op.fields.swap(column, other);
        op.relist(|c| {
            Some(if c == column {
                other
            } else if c == other {
                column
            } else {
                c
            })
        });
        for c in [column, other] {
            if let Some(f) = op.fields.get_mut(c) {
                f.alias = None;
            }
        }
    }
    if let (None, Some(e), Some(f)) = (from, new, op.fields.get_mut(column)) {
        *f = ast::SelectItem {
            kind: ItemKind::Expr(e),
            alias: None,
            span: super::SP,
        };
        op.loose.push(column);
    }
    super::lists::drop_unset(query, &[column, other]);
    Ok(())
}

impl SelectQuery {
    fn clone_names(&self) -> HashSet<String> {
        self.names.iter().flatten().map(|n| fold_name(n)).collect()
    }
}

pub(super) fn keep_names(query: &mut SelectQuery) {
    let width = query.operators.first().map_or(0, |o| o.fields.len());
    query.names.resize(width, None);
    if query.names.iter().all(Option::is_some) {
        return;
    }
    let derived = names::derive(query);
    for (n, d) in query.names.iter_mut().zip(derived) {
        if n.is_none() {
            *n = d;
        }
    }
}

fn push_column(query: &mut SelectQuery, name: Option<String>) {
    for o in &mut query.operators {
        o.fields.push(null_item());
    }
    query.names.push(name);
    if let Some(t) = &mut query.track {
        t.columns.push(None);
    }
}

impl SelectQuery {
    pub(super) fn begin_track(&mut self) {
        keep_names(self);
        let was = (self.names.len(), self.order.len());
        self.track = Some(Box::new(Track {
            was,
            columns: (0..was.0).map(Some).collect(),
            order: (0..was.1).map(Some).collect(),
            cleared: Vec::new(),
        }));
    }

    pub(super) fn retain_order(&mut self, stays: impl Fn(&ast::OrderItem) -> bool) {
        let keep: Vec<bool> = self.order.iter().map(stays).collect();
        let mut at = keep.iter();
        self.order.retain(|_| at.next().is_none_or(|k| *k));
        if let Some(t) = &mut self.track {
            let mut at = keep.iter();
            t.order.retain(|_| at.next().is_none_or(|k| *k));
        }
    }
}

fn unnamed(taken: &HashSet<String>) -> String {
    let mut n = 1u32;
    loop {
        let name = format!("Поле{n}");
        if !taken.contains(&fold_name(&name)) {
            return name;
        }
        n = n.saturating_add(1);
    }
}

fn own_name(
    op: &Operator,
    item: &ast::SelectItem,
    refs: &Referred<'_>,
) -> Result<Option<String>, OpError> {
    if class(item) == 0
        && let Some((names, p)) = item_names(op, item, refs.ctx).first()
        && names.len() > 1
    {
        let lead = p.parts.len() - names.len();
        let head = ast::Path {
            parts: p.parts.iter().take(lead + 1).cloned().collect(),
        };
        if refs.of(op, &head)?.is_empty() {
            return Err(OpError::Unsupported(
                "a new column named by a path through a field of unknown type",
            ));
        }
    }
    let named = match &item.kind {
        ItemKind::Expr(e) => match &e.kind {
            ExprKind::Path(_) | ExprKind::Param(_) => true,
            ExprKind::Func {
                func,
                args: ast::FuncArgs::List(a),
                ..
            } if func.is_aggregate() => {
                matches!(a.as_slice(), [x] if matches!(x.kind, ExprKind::Path(_)))
            }
            _ => false,
        },
        ItemKind::Nested { .. } => true,
        _ => false,
    };
    Ok(named.then(|| column_name(op, item)).flatten())
}

fn matching(
    query: &SelectQuery,
    oi: usize,
    op: &Operator,
    item: &ast::SelectItem,
    refs: &Referred<'_>,
) -> Result<Option<usize>, OpError> {
    for (j, other) in query.operators.iter().enumerate() {
        if j == oi {
            continue;
        }
        for (k, f) in other.fields.iter().enumerate() {
            if other.sets(k) && !op.sets(k) && same(other, f, op, item, refs)? {
                return Ok(Some(k));
            }
        }
    }
    Ok(None)
}

struct Referred<'a> {
    before: Schema,
    ctx: &'a Ctx<'a>,
}

impl<'a> Referred<'a> {
    fn new(s: &Schema, q: &QueryRef, ctx: &'a Ctx<'a>) -> Self {
        Self {
            before: Schema {
                batch: s.batch.iter().take(q.stmt).cloned().collect(),
                mode: s.mode,
                script: s.script,
                max_depth: s.max_depth,
                unlinked: Default::default(),
            },
            ctx,
        }
    }

    fn of(&self, op: &Operator, p: &ast::Path) -> Result<Vec<query_ir::RefAtom>, OpError> {
        let mut one = self.before.deep_clone();
        let stmt = one.batch.len();
        one.batch.push(Stmt::Select(SelectQuery {
            operators: vec![Operator {
                fields: vec![ast::SelectItem {
                    kind: ItemKind::Expr(ast::Expr {
                        kind: ExprKind::Path(p.clone()),
                        span: super::SP,
                    }),
                    alias: None,
                    span: super::SP,
                }],
                sources: op.sources.clone(),
                ..Operator::empty()
            }],
            names: vec![None],
            ..SelectQuery::empty()
        }));
        let opened = crate::open(&one.to_text(), one.mode, self.ctx).map_err(|_| {
            OpError::Unsupported("the column of a field of a reference in a batch not complete yet")
        })?;
        Ok(crate::available::columns(&opened, stmt)
            .into_iter()
            .next()
            .and_then(|(_, t)| t)
            .map_or_else(Vec::new, |t| t.refs))
    }
}

fn class(i: &ast::SelectItem) -> u8 {
    let path = |e: &ast::Expr| matches!(e.kind, ExprKind::Path(_));
    match &i.kind {
        ItemKind::Expr(e) if path(e) => 0,
        ItemKind::Expr(ast::Expr {
            kind:
                ExprKind::Func {
                    func,
                    args: ast::FuncArgs::List(a),
                    ..
                },
            ..
        }) if func.is_aggregate() && matches!(a.as_slice(), [x] if path(x)) => 1,
        ItemKind::Expr(_) => 2,
        _ => 3,
    }
}

fn same(
    oop: &Operator,
    old: &ast::SelectItem,
    nop: &Operator,
    new: &ast::SelectItem,
    refs: &Referred<'_>,
) -> Result<bool, OpError> {
    if class(old) != class(new) {
        return Ok(false);
    }
    if let (2, ItemKind::Expr(a), ItemKind::Expr(b)) = (class(old), &old.kind, &new.kind) {
        let text = |e| fold_name(&query_syntax::print::expr_sexpr(&crate::canon::expr(e)));
        if text(a) == text(b) {
            return Ok(true);
        }
    }
    let (a, b) = (
        item_names(oop, old, refs.ctx),
        item_names(nop, new, refs.ctx),
    );
    if a.len() != b.len() || a.iter().zip(&b).any(|(a, b)| a.0 != b.0) {
        return Ok(false);
    }
    for ((names, pa), (_, pb)) in a.iter().zip(&b) {
        for cut in 1..names.len() {
            let head = |p: &ast::Path| ast::Path {
                parts: p
                    .parts
                    .iter()
                    .take(p.parts.len().saturating_sub(cut))
                    .cloned()
                    .collect(),
            };
            if refs.of(oop, &head(pa))? != refs.of(nop, &head(pb))? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn item_names(
    op: &Operator,
    item: &ast::SelectItem,
    ctx: &Ctx<'_>,
) -> Vec<(Vec<String>, ast::Path)> {
    let aliases = names::alias_set(&op.sources);
    let mut out = Vec::new();
    let mut take = |p: &mut ast::Path, _: bool| {
        let lead = p
            .parts
            .first()
            .filter(|f| p.parts.len() > 1 && aliases.contains(&fold_name(&f.text)));
        let mut names: Vec<String> = p
            .parts
            .iter()
            .skip(usize::from(lead.is_some()))
            .map(|x| fold_name(&x.text))
            .collect();
        if let Some(first) = names.first_mut()
            && let Some(kept) = standard_name(&op.sources, lead.map(|l| &*l.text), first, ctx)
        {
            *first = kept;
        }
        out.push((names, p.clone()));
    };
    match &item.kind {
        ItemKind::Nested { table, .. } => paths_mut(&mut table.clone(), &mut take),
        _ => item_paths_mut(&mut item.clone(), &mut take),
    }
    out
}

fn standard_name(
    sources: &[Source],
    lead: Option<&str>,
    name: &str,
    ctx: &Ctx<'_>,
) -> Option<String> {
    sources.iter().find_map(|s| {
        let mine =
            lead.is_none_or(|l| names::own_alias(s).is_some_and(|a| fold_name(&a) == fold_name(l)));
        let here = match &s.table {
            Table::Named { path, .. } if mine => {
                let parts: Vec<&str> = path.parts.iter().map(|p| &*p.text).collect();
                ctx.schema.find_table(&parts).and_then(|t| {
                    let f = ctx.schema.find_field_folded(t, name)?;
                    Some(fold_name(&ctx.schema.field(t, f)?.name_en))
                })
            }
            _ => None,
        };
        here.or_else(|| {
            s.joins
                .iter()
                .find_map(|j| standard_name(std::slice::from_ref(&j.right), lead, name, ctx))
        })
    })
}

pub(super) fn push_operator(query: &mut SelectQuery, op: Operator) {
    keep_names(query);
    query.operators.push(op);
    if query.operators.len() == 2 {
        let names = query.clone_names();
        query.retain_order(|o| {
            matches!(&o.expr.kind, ExprKind::Path(p)
                if matches!(p.parts.as_slice(), [one] if names.contains(&fold_name(&one.text))))
        });
    }
}

pub(super) fn copy(
    s: &mut Schema,
    q: &QueryRef,
    source: Operator,
    own: bool,
    ctx: &Ctx<'_>,
) -> Result<(), OpError> {
    let refs = Referred::new(s, q, ctx);
    let query = query_mut(s, q)?;
    let width = query.operators.first().map_or(0, |o| o.fields.len());
    let oi = query.operators.len();
    let mut op = source;
    op.union_all = true;
    op.dcs
        .retain(|b| !matches!(b.kind, ast::DcsKind::Select(_)));
    let listed = op.listed();
    op.listing.clear();
    op.loose.clear();
    let mut fields = std::mem::replace(&mut op.fields, (0..width).map(|_| null_item()).collect());
    push_operator(query, op);
    for l in listed {
        let (mut f, column) = match l {
            Listed::Displaced(f) => (f, None),
            Listed::Column(c) => match fields.get_mut(c) {
                Some(f) => (std::mem::replace(f, null_item()), own.then_some(c)),
                None => continue,
            },
        };
        f.alias = None;
        if is_null_filler(&f) {
            continue;
        }
        place(query, oi, f, column, &refs)?;
    }
    Ok(())
}
