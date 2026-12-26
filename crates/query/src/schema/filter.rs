use super::State;
use bsl_prim::fold_name;
use bsl_vm::{CallResult, HostError};
use query_builder::model::{Operator, Schema, SelectQuery, Source, Stmt, Table};
use query_builder::ops::{self, QueryRef};
use query_syntax::ast::{self, DcsBlock, DcsItem, DcsKind, DcsList, Expr, ExprKind, FuncArgs};
use query_syntax::{ParseMode, ScriptVariant, Span, with_deep_stack};
use std::cell::RefCell;
use std::rc::Rc;

const SP: Span = Span { start: 0, end: 0 };

pub(crate) enum Place {
    At(usize),
    Gone(Box<DcsItem>),
}

pub(crate) struct FilterCell {
    at: super::Position,
    pub place: RefCell<Place>,
}

impl std::ops::Deref for FilterCell {
    type Target = super::Position;
    fn deref(&self) -> &super::Position {
        &self.at
    }
}

fn where_list(b: &DcsBlock) -> Option<&DcsList> {
    match &b.kind {
        DcsKind::Where(l) => Some(l),
        _ => None,
    }
}

fn where_list_mut(b: &mut DcsBlock) -> Option<&mut DcsList> {
    match &mut b.kind {
        DcsKind::Where(l) => Some(l),
        _ => None,
    }
}

pub(crate) fn items(op: &Operator) -> impl Iterator<Item = &DcsItem> {
    op.dcs.iter().filter_map(where_list).flat_map(|l| &l.items)
}

fn item_mut(op: &mut Operator, i: usize) -> Option<&mut DcsItem> {
    op.dcs
        .iter_mut()
        .filter_map(where_list_mut)
        .flat_map(|l| &mut l.items)
        .nth(i)
}

fn block(items: Vec<DcsItem>) -> DcsBlock {
    DcsBlock {
        kind: DcsKind::Where(DcsList {
            items,
            unresolved_tail: None,
            span: SP,
        }),
        span: SP,
    }
}

pub(crate) fn push(op: &mut Operator, item: DcsItem) {
    match op.dcs.iter_mut().rev().find_map(where_list_mut) {
        Some(l) => l.items.push(item),
        None => op.dcs.push(block(vec![item])),
    }
}

fn take(op: &mut Operator, i: usize) -> Option<DcsItem> {
    let mut left = i;
    let mut out = None;
    for l in op.dcs.iter_mut().filter_map(where_list_mut) {
        if left < l.items.len() {
            out = Some(l.items.remove(left));
            break;
        }
        left -= l.items.len();
    }
    op.dcs
        .retain(|b| where_list(b).is_none_or(|l| !l.items.is_empty()));
    out
}

fn bare(mut e: &Expr) -> &Expr {
    while let ExprKind::Paren(x) = &e.kind {
        e = x;
    }
    e
}

pub(crate) fn unwrapped(mut e: Expr) -> Expr {
    while let ExprKind::Paren(x) = e.kind {
        e = *x;
    }
    e
}

pub(crate) fn item(e: Expr, star: bool, alias: Option<String>) -> DcsItem {
    let e = unwrapped(e);
    let expr = match e.kind {
        ExprKind::Param(_) => Expr {
            kind: ExprKind::Paren(Box::new(e)),
            span: SP,
        },
        _ => e,
    };
    DcsItem {
        expr,
        star: star.then_some(SP),
        nested: None,
        dcs: Vec::new(),
        dir: None,
        alias: alias.map(alias_of),
    }
}

pub(crate) fn alias_of(name: String) -> ast::Alias {
    ast::Alias {
        name: ast::Ident {
            text: name.as_str().into(),
            span: SP,
        },
        as_kw: Some(SP),
    }
}

fn aggregated(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        ExprKind::Func {
            func,
            args: FuncArgs::List(a),
            ..
        } if func.is_aggregate() && a.len() == 1 => a.first(),
        _ => None,
    }
}

pub(crate) fn without_aggregate(e: Expr) -> Expr {
    let e = unwrapped(e);
    match aggregated(&e) {
        Some(x) => unwrapped(x.clone()),
        None => e,
    }
}

fn own_name(e: &Expr) -> Option<&str> {
    let e = bare(e);
    match (&e.kind, aggregated(e)) {
        (ExprKind::Path(p), _) => p.parts.last().map(|i| &*i.text),
        (ExprKind::Param(p), _) => Some(&p.name.text),
        (_, Some(x)) => own_name(x),
        _ => None,
    }
}

fn word(script: ScriptVariant) -> &'static str {
    match script {
        ScriptVariant::Russian => "Поле",
        ScriptVariant::English => "Field",
    }
}

pub(crate) fn new_name(op: &Operator, e: &Expr, script: ScriptVariant) -> Option<String> {
    if own_name(e).is_some() {
        return None;
    }
    let taken: Vec<String> = items(op)
        .filter_map(|it| match &it.alias {
            Some(a) => Some(&*a.name.text),
            None => own_name(&it.expr),
        })
        .map(fold_name)
        .collect();
    (1..=taken.len() + 1)
        .map(|n| format!("{}{n}", word(script)))
        .find(|n| !taken.contains(&fold_name(n)))
}

pub(crate) fn text(it: &DcsItem, script: ScriptVariant, depth: u32) -> String {
    let printed = with_deep_stack(depth, || {
        let null = Expr {
            kind: ExprKind::Lit(ast::Lit::Null),
            span: SP,
        };
        let mut op = Operator::empty();
        op.fields = vec![ast::SelectItem {
            kind: ast::ItemKind::Expr(null),
            alias: None,
            span: SP,
        }];
        op.dcs = vec![block(vec![item(it.expr.clone(), false, None)])];
        let one = Schema {
            batch: vec![Stmt::Select(SelectQuery {
                operators: vec![op],
                ..SelectQuery::empty()
            })],
            mode: ParseMode::Dcs,
            script,
            max_depth: depth,
            unlinked: Default::default(),
        };
        one.to_text()
    });
    let body = printed
        .split_once('{')
        .and_then(|(_, t)| t.split_once("\n\t"))
        .and_then(|(_, t)| t.rsplit_once('}'))
        .map_or("", |(t, _)| t);
    let field = matches!(bare(&it.expr).kind, ExprKind::Path(_));
    let body = match body.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(t) if !field => t,
        _ => body,
    };
    body.replace("\n\t\t", "\n")
}

fn has_param(text: &str) -> bool {
    let mut quoted = false;
    text.chars().any(|c| {
        quoted ^= c == '"';
        !quoted && c == '&'
    })
}

pub(crate) fn name_loaded(q: &mut SelectQuery, mode: ParseMode, script: ScriptVariant, depth: u32) {
    let dcs = mode == ParseMode::Dcs;
    if let [first, _, ..] = q.operators.as_mut_slice() {
        for f in &mut first.fields {
            if matches!(&f.kind, ast::ItemKind::Expr(e) if matches!(e.kind, ExprKind::Lit(ast::Lit::Null)))
            {
                f.alias = None;
            }
        }
    }
    for op in &mut q.operators {
        for l in op.dcs.iter_mut().filter_map(where_list_mut) {
            let mut n = 0usize;
            for it in &mut l.items {
                if it.nested.is_some() || !it.dcs.is_empty() {
                    continue;
                }
                let mut alias = it.alias.take();
                if alias.is_none() {
                    alias = match own_name(&it.expr) {
                        Some(name) => (dcs && has_param(&text(it, script, depth)))
                            .then(|| alias_of(name.to_string())),
                        None if dcs && has_param(&text(it, script, depth)) => None,
                        None => {
                            n += 2;
                            let shown = match script {
                                ScriptVariant::Russian => n,
                                ScriptVariant::English => n - 1,
                            };
                            Some(alias_of(format!("{}{shown}", word(script))))
                        }
                    };
                }
                let star = it.star;
                *it = item(it.expr.clone(), false, None);
                it.star = star;
                it.alias = alias;
            }
        }
        for s in &mut op.sources {
            name_source(s, mode, script, depth);
        }
    }
}

fn name_source(s: &mut Source, mode: ParseMode, script: ScriptVariant, depth: u32) {
    if let Table::Subquery(q) = &mut s.table {
        name_loaded(q, mode, script, depth);
    }
    for j in &mut s.joins {
        name_source(&mut j.right, mode, script, depth);
    }
}

fn range() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::RANGE)
}

impl State {
    pub(crate) fn filter_cell(&self, q: &QueryRef, op: usize, i: usize) -> Rc<FilterCell> {
        let mut cells = self.filters.borrow_mut();
        cells.retain(|w| w.strong_count() > 0);
        let live = cells
            .iter()
            .filter_map(std::rc::Weak::upgrade)
            .find(|c| c.is(q, op) && matches!(*c.place.borrow(), Place::At(at) if at == i));
        live.unwrap_or_else(|| {
            let c = Rc::new(FilterCell {
                at: super::Position::new(q, op),
                place: RefCell::new(Place::At(i)),
            });
            cells.push(Rc::downgrade(&c));
            c
        })
    }

    pub(crate) fn filter_item<R>(
        &self,
        c: &FilterCell,
        f: impl FnOnce(&DcsItem, ScriptVariant, u32) -> R,
    ) -> CallResult<R> {
        let m = self.model.try_borrow().map_err(|_| super::busy())?;
        let (script, depth) = (m.script, m.max_depth);
        match &*c.place.borrow() {
            Place::Gone(it) => Ok(f(it, script, depth)),
            Place::At(i) => {
                let q = query_builder::view::select_query(&m, &c.q()).map_err(|_| range())?;
                let op = q.operators.get(c.op()).ok_or_else(range)?;
                Ok(f(items(op).nth(*i).ok_or_else(range)?, script, depth))
            }
        }
    }

    pub(crate) fn edit_filter_item(
        &self,
        c: &FilterCell,
        f: impl FnOnce(&mut DcsItem),
    ) -> CallResult<()> {
        match &mut *c.place.borrow_mut() {
            Place::Gone(it) => f(it),
            Place::At(i) => {
                let mut m = self.model.try_borrow_mut().map_err(|_| super::busy())?;
                let op = ops::operator_mut(&mut m, &c.q(), c.op()).map_err(|_| range())?;
                f(item_mut(op, *i).ok_or_else(range)?);
            }
        }
        Ok(())
    }

    pub(crate) fn remove_filter_item(&self, q: &QueryRef, op: usize, i: usize) -> CallResult<()> {
        let gone = {
            let mut m = self.model.try_borrow_mut().map_err(|_| super::busy())?;
            let o = ops::operator_mut(&mut m, q, op).map_err(|_| range())?;
            take(o, i).ok_or_else(range)?
        };
        for c in self
            .filters
            .borrow()
            .iter()
            .filter_map(std::rc::Weak::upgrade)
        {
            if !c.is(q, op) {
                continue;
            }
            let mut place = c.place.borrow_mut();
            let at = match &*place {
                Place::At(at) => *at,
                Place::Gone(_) => continue,
            };
            if at == i {
                *place = Place::Gone(Box::new(gone.clone()));
            } else if at > i {
                *place = Place::At(at - 1);
            }
        }
        Ok(())
    }
}
