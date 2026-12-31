use query_syntax::Func;
use query_syntax::ast::BinOp;

use super::totals::{has_field, kids};
use crate::schema::{FieldRole, Periodicity, QTableId, TableKind, VtKind};
use crate::tir::{self, Query, TExpr, TKind};
use crate::{QValue, QuerySchema};

const CONSTANT_COMPARISONS: u32 = 80315;

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Opening,
    Closing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Debit,
    Credit,
}

#[derive(Clone, Copy)]
struct Balance<'s> {
    source: u16,
    col: tir::Col,
    resource: &'s str,
    expanded: bool,
    end: Option<End>,
    side: Option<Side>,
    periodic: bool,
}

enum Source {
    Table(QTableId, VtKind, bool),
    Columns(Vec<bool>),
    Other,
}

const MAX_NESTING: usize = 64;

fn sources(select: &tir::Select, schema: &QuerySchema, depth: usize) -> Vec<Source> {
    let mut sources = Vec::new();
    let mut pending: Vec<_> = select.sources.iter().rev().collect();
    while let Some(source) = pending.pop() {
        sources.push(match &source.from {
            tir::From::Table {
                id, periodicity, ..
            } => match schema.table(*id).kind {
                TableKind::Virtual(VtKind::Balance) => Source::Table(*id, VtKind::Balance, false),
                TableKind::Virtual(VtKind::BalanceAndTurnovers) => {
                    let periodic = *periodicity != Periodicity::Absent;
                    Source::Table(*id, VtKind::BalanceAndTurnovers, periodic)
                }
                _ => Source::Other,
            },
            tir::From::Subquery(query) if depth < MAX_NESTING => {
                Source::Columns(roles(query, schema, depth + 1))
            }
            tir::From::Subquery(query) => {
                Source::Columns(vec![true; query.parts.first().map_or(0, |p| p.items.len())])
            }
            tir::From::Temp(_) | tir::From::Param { .. } => Source::Other,
        });
        pending.extend(source.joins.iter().rev().map(|join| &join.right));
    }
    sources
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ir) enum Condition {
    Computed(Option<bool>),
    Left,
    Unknown,
}

struct Reader<'q, 's> {
    schema: &'s QuerySchema,
    sources: &'q [Source],
}

#[derive(Default)]
struct Reading<'s> {
    balances: Vec<Balance<'s>>,
    opaque: bool,
    taken: bool,
    numbers: bool,
}

impl<'s> Reader<'_, 's> {
    fn balance(&self, e: &TExpr) -> Option<Balance<'s>> {
        let TKind::Field {
            level: 0,
            source,
            col: col @ tir::Col::Field(field),
            derefs,
        } = &e.kind
        else {
            return None;
        };
        let Some(&Source::Table(table, kind, periodic)) = self.sources.get(usize::from(*source))
        else {
            return None;
        };
        let field = self.schema.field(table, *field)?;
        if field.role != FieldRole::Virtual || !derefs.is_empty() {
            return None;
        }
        let name = field.name_ru.as_str();
        let (name, side) = match (name.strip_suffix("Дт"), name.strip_suffix("Кт")) {
            (Some(name), _) => (name, Some(Side::Debit)),
            (_, Some(name)) => (name, Some(Side::Credit)),
            _ => (name, None),
        };
        let name = name.strip_suffix("Остаток")?;
        let (name, expanded) = match name.strip_suffix("Развернутый") {
            Some(name) => (name, true),
            None => (name, false),
        };
        let (resource, end) = match kind {
            VtKind::Balance => (name, None),
            _ => match (
                name.strip_suffix("Начальный"),
                name.strip_suffix("Конечный"),
            ) {
                (Some(name), _) => (name, Some(End::Opening)),
                (_, Some(name)) => (name, Some(End::Closing)),
                _ => return None,
            },
        };
        Some(Balance {
            source: *source,
            col: *col,
            resource,
            expanded,
            end,
            side,
            periodic,
        })
    }

    fn number(&self, e: &TExpr) -> bool {
        if let Some(balance) = self.balance(e) {
            return balance.end.is_none() && balance.side.is_none();
        }
        let TKind::Field {
            level: 0,
            source,
            col: tir::Col::Field(field),
            derefs,
        } = &e.kind
        else {
            return false;
        };
        let field = match self.sources.get(usize::from(*source)) {
            Some(Source::Table(table, ..)) => self.schema.field(*table, *field),
            _ => None,
        };
        derefs.is_empty()
            && field.is_some_and(|field| {
                let turnovers = ["Оборот", "Приход", "Расход"];
                field.role == FieldRole::Virtual
                    && turnovers.iter().any(|end| field.name_ru.ends_with(end))
            })
    }

    fn taken(&self, e: &TExpr) -> bool {
        let TKind::Field {
            level: 0,
            source,
            col: tir::Col::Column(column),
            derefs,
        } = &e.kind
        else {
            return false;
        };
        let source = self.sources.get(usize::from(*source));
        derefs.is_empty()
            && matches!(source, Some(Source::Columns(kept)) if kept.get(usize::from(*column)) == Some(&true))
    }

    fn any_balance(&self, e: &TExpr) -> bool {
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            if self.balance(x).is_some() || self.taken(x) || matches!(x.kind, TKind::InQuery { .. })
            {
                return true;
            }
            stack.extend(kids(x));
        }
        false
    }

    fn read(&self, e: &TExpr) -> Reading<'s> {
        let mut out = Reading::default();
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            match &x.kind {
                TKind::Field { .. } => {
                    out.numbers |= self.number(x);
                    out.taken |= self.taken(x);
                    out.balances.extend(self.balance(x));
                }
                TKind::Const(_) | TKind::Value(_) | TKind::Param(_) | TKind::Unit(_) => {}
                TKind::Neg(_)
                | TKind::Arith { .. }
                | TKind::Func {
                    f: Func::IsNull, ..
                }
                | TKind::Agg { nested: false, .. } => stack.extend(kids(x)),
                TKind::Cast { derefs, .. } if derefs.is_empty() => stack.extend(kids(x)),
                TKind::Case {
                    operand,
                    whens,
                    else_,
                } => match self.branches(operand.as_deref(), whens, else_.as_deref()) {
                    Some(branches) => stack.extend(branches),
                    None => out.opaque |= self.any_balance(x),
                },
                _ => out.opaque |= self.any_balance(x),
            }
        }
        out
    }

    fn branches<'e>(
        &self,
        operand: Option<&'e TExpr>,
        whens: &'e [(TExpr, TExpr)],
        else_: Option<&'e TExpr>,
    ) -> Option<Vec<&'e TExpr>> {
        let mut taken: Vec<&TExpr> = Vec::new();
        let mut last = else_;
        for (when, then) in whens {
            match condition(self.schema.compatibility_code(), operand, when) {
                Condition::Computed(Some(false)) => {}
                Condition::Computed(Some(true)) => {
                    last = Some(then);
                    break;
                }
                Condition::Computed(None) => taken.push(then),
                Condition::Left if taken.is_empty() => return Some(Vec::new()),
                Condition::Left | Condition::Unknown => return None,
            }
        }
        taken.extend(last);
        let balances = taken.iter().filter(|e| self.any_balance(e)).count();
        (taken.len() == 1 || balances <= 1).then_some(taken)
    }
}

pub(in crate::ir) fn condition(
    compatibility: u32,
    operand: Option<&TExpr>,
    when: &TExpr,
) -> Condition {
    match operand {
        Some(operand) => comparison(compatibility, &[operand, when]),
        None => logical(compatibility, when),
    }
}

fn logical(compatibility: u32, e: &TExpr) -> Condition {
    use Condition::{Computed, Left, Unknown};
    let of = |x: &TExpr| logical(compatibility, x);
    match &e.kind {
        TKind::Const(QValue::Bool(value)) => Computed(Some(*value)),
        TKind::Param(_) => Computed(None),
        TKind::Not(x) => match of(x) {
            Computed(value) => Computed(value.map(|v| !v)),
            other => other,
        },
        TKind::Or(v) if v.iter().any(|x| of(x) == Computed(Some(true))) => Computed(Some(true)),
        TKind::Or(v) => together(v.iter().map(of), false),
        TKind::And(v) => together(v.iter().map(of), true),
        TKind::IsNull { l, .. } if matches!(l.kind, TKind::Const(_) | TKind::Param(_)) => {
            Computed(None)
        }
        TKind::Compare(_, l, r) => comparison(compatibility, &[l, r]),
        TKind::Between { l, lo, hi, .. } => comparison(compatibility, &[l, lo, hi]),
        TKind::InList {
            hierarchy: false, ..
        }
        | TKind::Like { .. } => Left,
        _ if has_field(e) => Left,
        _ => Unknown,
    }
}

fn together(of: impl Iterator<Item = Condition>, value: bool) -> Condition {
    let (mut computed, mut same, mut left) = (true, true, true);
    for x in of {
        let whole = x == Condition::Computed(Some(value));
        computed &= matches!(x, Condition::Computed(_));
        same &= whole;
        left &= whole || x == Condition::Left;
    }
    match (computed, same, left) {
        (true, true, _) => Condition::Computed(Some(value)),
        (true, false, _) => Condition::Computed(None),
        (false, _, true) => Condition::Left,
        (false, _, false) => Condition::Unknown,
    }
}

fn comparison(compatibility: u32, operands: &[&TExpr]) -> Condition {
    if operands.iter().any(|x| has_field(x)) {
        return Condition::Left;
    }
    match operands
        .iter()
        .all(|x| matches!(x.kind, TKind::Const(_) | TKind::Param(_)))
    {
        true if compatibility >= CONSTANT_COMPARISONS => Condition::Computed(None),
        true => Condition::Left,
        false => Condition::Unknown,
    }
}

impl<'s> Reading<'s> {
    fn end(&self) -> Option<&Balance<'s>> {
        let of = |end| self.balances.iter().filter(move |b| b.end == Some(end));
        let (openings, closings) = (of(End::Opening).count(), of(End::Closing).count());
        match (openings, closings) {
            (1, 1) => None,
            (1, _) => of(End::Opening).next(),
            (_, 1) => of(End::Closing).next(),
            _ => None,
        }
    }

    fn side(&self, side: Side) -> Option<&Balance<'s>> {
        let mut of = (self.balances.iter()).filter(|b| b.side == Some(side) && !b.expanded);
        of.next().filter(|_| of.next().is_none())
    }
}

fn different(a: &TExpr, b: &TExpr, x: &Balance<'_>, y: &Balance<'_>) -> bool {
    let mut stack = vec![(a, b)];
    while let Some((a, b)) = stack.pop() {
        let differ = match (&a.kind, &b.kind) {
            (
                TKind::Field { source: s, col, .. },
                TKind::Field {
                    source: t,
                    col: other,
                    ..
                },
            ) => {
                let pair = (*s, *col, *t, *other) == (x.source, x.col, y.source, y.col);
                !pair && (s, col) != (t, other)
            }
            (TKind::Const(a), TKind::Const(b)) => a != b,
            (TKind::Param(a), TKind::Param(b)) => bsl_prim::fold_name(a) != bsl_prim::fold_name(b),
            (TKind::Arith { steps: a, .. }, TKind::Arith { steps: b, .. }) => {
                let ops = |v: &[tir::ArithStep]| v.iter().map(|s| s.op).collect::<Vec<BinOp>>();
                ops(a) != ops(b)
            }
            (TKind::Func { f: a, .. }, TKind::Func { f: b, .. }) => a != b,
            (
                TKind::Agg { f: a, distinct, .. },
                TKind::Agg {
                    f: b,
                    distinct: other,
                    ..
                },
            ) => (a, distinct) != (b, other),
            (TKind::Cast { num: a, .. }, TKind::Cast { num: b, .. }) => a != b,
            (a, b) => std::mem::discriminant(a) != std::mem::discriminant(b),
        };
        let (a, b) = (kids(a), kids(b));
        if differ || a.len() != b.len() {
            return true;
        }
        stack.extend(a.into_iter().zip(b));
    }
    false
}

struct Columns<'q, 's> {
    select: &'q tir::Select,
    read: Vec<Reading<'s>>,
}

impl<'q, 's> Columns<'q, 's> {
    fn of(select: &'q tir::Select, schema: &'s QuerySchema, depth: usize) -> Self {
        let sources = sources(select, schema, depth);
        let reader = Reader {
            schema,
            sources: &sources,
        };
        Columns {
            select,
            read: select.items.iter().map(|x| reader.read(&x.expr)).collect(),
        }
    }

    fn ends(&self, i: usize, j: usize) -> bool {
        let of = |i: usize| self.read.get(i).and_then(Reading::end);
        self.paired(i, j, of(i), of(j), |x, y| {
            let ends = (x.end, y.end) == (Some(End::Opening), Some(End::Closing));
            ends && x.side == y.side && x.periodic
        })
    }

    fn sides(&self, i: usize, j: usize) -> bool {
        let of = |i: usize, side| self.read.get(i).and_then(|x| x.side(side));
        let (x, y) = (of(i, Side::Debit), of(j, Side::Credit));
        self.paired(i, j, x, y, |x, y| x.end == y.end)
    }

    fn paired(
        &self,
        i: usize,
        j: usize,
        x: Option<&Balance<'_>>,
        y: Option<&Balance<'_>>,
        fit: impl Fn(&Balance<'_>, &Balance<'_>) -> bool,
    ) -> bool {
        let items = &self.select.items;
        let (Some(x), Some(y), Some(a), Some(b)) = (x, y, items.get(i), items.get(j)) else {
            return false;
        };
        i != j
            && (x.source, x.resource, x.expanded) == (y.source, y.resource, y.expanded)
            && fit(x, y)
            && !different(&a.expr, &b.expr, x, y)
    }
}

fn roles(q: &Query, schema: &QuerySchema, depth: usize) -> Vec<bool> {
    let width = q.parts.first().map_or(0, |part| part.items.len());
    let parts: Vec<_> = q
        .parts
        .iter()
        .map(|x| Columns::of(x, schema, depth))
        .collect();
    (0..width)
        .map(|i| {
            parts.iter().any(|part| {
                part.read.get(i).is_some_and(|x| x.taken || x.opaque)
                    || (0..width).any(|j| {
                        part.ends(i, j) || part.ends(j, i) || part.sides(i, j) || part.sides(j, i)
                    })
            })
        })
        .collect()
}

pub(super) fn special_balances(q: &Query, schema: &QuerySchema) -> Vec<usize> {
    let parts: Vec<_> = q.parts.iter().map(|x| Columns::of(x, schema, 0)).collect();
    let Some(first) = parts.first() else {
        return Vec::new();
    };
    let totalled = |i: usize| {
        let item = first.select.items.get(i);
        item.is_some_and(|x| matches!(x.expr.kind, TKind::Agg { nested: false, .. }))
    };
    let owned = |i: usize| first.read.get(i).is_some_and(|x| x.numbers);
    let width = first.select.items.len();
    let special = |i: usize| {
        parts.iter().enumerate().any(|(part, columns)| {
            let single = columns.read.get(i).is_some_and(|x| {
                let kept = part == 0 && x.end().is_some_and(|b| b.periodic);
                totalled(i) && (x.opaque || x.taken || kept)
            });
            let pair = |i: usize, j: usize| {
                (totalled(i) || totalled(j))
                    && !(part > 0 && owned(i))
                    && (part > 0 && columns.ends(i, j) || columns.sides(i, j))
            };
            single || (0..width).any(|j| pair(i, j) || pair(j, i))
        })
    };
    (0..width).filter(|i| special(*i)).collect()
}
