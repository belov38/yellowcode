use query_syntax::Func;
use query_syntax::ast::BinOp;

use super::totals::{has_field, kids};
use crate::schema::{FieldRole, Periodicity, QTableId, TableKind, VtKind};
use crate::temp::KeptBalance;
use crate::tir::{self, ControlPoint, Query, TExpr, TKind};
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
    pair: Option<u16>,
}

impl Balance<'_> {
    fn one_side(&self) -> bool {
        self.side.is_some() && !self.expanded
    }
}

enum Source {
    Table(QTableId, VtKind, bool),
    Columns(Vec<KeptBalance>),
    Other,
}

const MAX_NESTING: usize = 64;

#[derive(Clone, Copy)]
struct Of<'s> {
    schema: &'s QuerySchema,
    adjusted: bool,
}

fn adjusted(schema: &QuerySchema, table: QTableId) -> bool {
    let owner = schema.table(table).owner;
    owner.is_some_and(|t| schema.meta(t).is_some_and(|m| m.adjustment))
}

fn outside(select: &tir::Select) -> Vec<&TExpr> {
    let mut out: Vec<&TExpr> = select.where_.iter().chain(&select.having).collect();
    out.extend(select.group.iter().flatten().flatten());
    let mut joins: Vec<_> = select.sources.iter().flat_map(|s| &s.joins).collect();
    while let Some(join) = joins.pop() {
        out.push(&join.on);
        joins.extend(&join.right.joins);
    }
    out
}

fn reads_period(
    select: &tir::Select,
    others: &[&TExpr],
    source: usize,
    table: QTableId,
    schema: &QuerySchema,
) -> bool {
    let mut stack = outside(select);
    stack.extend(others);
    stack.extend(select.items.iter().map(|item| &item.expr));
    while let Some(x) = stack.pop() {
        match &x.kind {
            TKind::InQuery { .. } => return true,
            TKind::Field {
                level: 0,
                source: of,
                col: tir::Col::Field(field),
                ..
            } if usize::from(*of) == source
                && (schema.field(table, *field)).is_some_and(|f| f.period().is_some()) =>
            {
                return true;
            }
            _ => {}
        }
        stack.extend(kids(x));
    }
    false
}

fn sources(select: &tir::Select, others: &[&TExpr], of: Of<'_>, depth: usize) -> Vec<Source> {
    let schema = of.schema;
    let mut sources = Vec::new();
    let mut pending: Vec<_> = select.sources.iter().rev().collect();
    while let Some(source) = pending.pop() {
        sources.push(match &source.from {
            tir::From::Table { id, .. } if of.adjusted && !adjusted(schema, *id) => Source::Other,
            tir::From::Table {
                id, periodicity, ..
            } => match schema.table(*id).kind {
                TableKind::Virtual(VtKind::Balance) => Source::Table(*id, VtKind::Balance, false),
                TableKind::Virtual(VtKind::BalanceAndTurnovers) => {
                    let periodic = match periodicity {
                        Periodicity::Absent => false,
                        Periodicity::Auto if of.adjusted => {
                            reads_period(select, others, sources.len(), *id, schema)
                        }
                        _ => true,
                    };
                    Source::Table(*id, VtKind::BalanceAndTurnovers, periodic)
                }
                _ => Source::Other,
            },
            tir::From::Subquery(query) if depth < MAX_NESTING => {
                Source::Columns(roles(query, of, depth + 1, false))
            }
            tir::From::Subquery(query) => {
                let full = KeptBalance {
                    periods: true,
                    debit: None,
                };
                Source::Columns(vec![full; query.parts.first().map_or(0, |p| p.items.len())])
            }
            tir::From::Temp(table) => {
                Source::Columns(table.columns.iter().map(|c| c.balance).collect())
            }
            tir::From::Param { .. } => Source::Other,
        });
        pending.extend(source.joins.iter().rev().map(|join| &join.right));
    }
    sources
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Condition {
    Computed(Option<bool>),
    Left,
    Unknown,
}

struct Reader<'q, 's> {
    schema: &'s QuerySchema,
    adjusted: bool,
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
        self.table_balance(e).or_else(|| self.netted(e))
    }

    fn column(&self, e: &TExpr) -> Option<(u16, u16, KeptBalance)> {
        let TKind::Field {
            level: 0,
            source,
            col: tir::Col::Column(column),
            derefs,
        } = &e.kind
        else {
            return None;
        };
        match self.sources.get(usize::from(*source)) {
            Some(Source::Columns(kept)) if derefs.is_empty() => {
                let kept = kept.get(usize::from(*column))?;
                Some((*source, *column, *kept))
            }
            _ => None,
        }
    }

    fn netted(&self, e: &TExpr) -> Option<Balance<'s>> {
        let (source, column, kept) = self.column(e)?;
        let debit = kept.debit?;
        Some(Balance {
            source,
            col: tir::Col::Column(column),
            resource: "",
            expanded: false,
            end: None,
            side: Some(match debit == column {
                true => Side::Debit,
                false => Side::Credit,
            }),
            periodic: false,
            pair: Some(debit),
        })
    }

    fn table_balance(&self, e: &TExpr) -> Option<Balance<'s>> {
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
            pair: None,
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
        self.column(e).is_some_and(|(_, _, kept)| kept.periods)
    }

    fn any_balance(&self, e: &TExpr) -> bool {
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            let special = |b: &Balance<'_>| !self.adjusted || b.periodic || b.one_side();
            if self.balance(x).as_ref().is_some_and(special)
                || self.taken(x)
                || matches!(x.kind, TKind::InQuery { .. })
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
            let condition = match operand {
                Some(operand) => self.comparison(&[operand, when]),
                None => self.condition(when),
            };
            match condition {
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

    fn condition(&self, e: &TExpr) -> Condition {
        use Condition::{Computed, Left, Unknown};
        match &e.kind {
            TKind::Const(QValue::Bool(value)) => Computed(Some(*value)),
            TKind::Param(_) => Computed(None),
            TKind::Not(x) => match self.condition(x) {
                Computed(value) => Computed(value.map(|v| !v)),
                other => other,
            },
            TKind::Or(v) => {
                let v: Vec<_> = v.iter().map(|x| self.condition(x)).collect();
                if v.contains(&Computed(Some(true))) {
                    return Computed(Some(true));
                }
                Self::together(&v, false)
            }
            TKind::And(v) => {
                let v: Vec<_> = v.iter().map(|x| self.condition(x)).collect();
                Self::together(&v, true)
            }
            TKind::IsNull { l, .. } if matches!(l.kind, TKind::Const(_) | TKind::Param(_)) => {
                Computed(None)
            }
            TKind::Compare(_, l, r) => self.comparison(&[l, r]),
            TKind::Between { l, lo, hi, .. } => self.comparison(&[l, lo, hi]),
            TKind::InList {
                hierarchy: false, ..
            }
            | TKind::Like { .. } => Left,
            _ if has_field(e) => Left,
            _ => Unknown,
        }
    }

    fn together(v: &[Condition], value: bool) -> Condition {
        use Condition::{Computed, Left, Unknown};
        if v.iter().all(|x| matches!(x, Computed(_))) {
            return match v.iter().all(|x| *x == Computed(Some(value))) {
                true => Computed(Some(value)),
                false => Computed(None),
            };
        }
        match v
            .iter()
            .all(|x| matches!(x, Left) || *x == Computed(Some(value)))
        {
            true => Left,
            false => Unknown,
        }
    }

    fn comparison(&self, operands: &[&TExpr]) -> Condition {
        if operands.iter().any(|x| has_field(x)) {
            return Condition::Left;
        }
        match operands
            .iter()
            .all(|x| matches!(x.kind, TKind::Const(_) | TKind::Param(_)))
        {
            true if self.schema.compatibility_code() >= CONSTANT_COMPARISONS => {
                Condition::Computed(None)
            }
            true => Condition::Left,
            false => Condition::Unknown,
        }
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

    fn totalled(&self) -> Option<&Balance<'s>> {
        let only = |end| {
            let mut of = self.balances.iter().filter(move |b| b.end == Some(end));
            of.next().filter(|_| of.next().is_none())
        };
        only(End::Opening).or_else(|| only(End::Closing))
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
    sides: Vec<(usize, Balance<'s>)>,
}

impl<'q, 's> Columns<'q, 's> {
    fn of(select: &'q tir::Select, others: &[&TExpr], of: Of<'s>, depth: usize) -> Self {
        let sources = sources(select, others, of, depth);
        let reader = Reader {
            schema: of.schema,
            adjusted: of.adjusted,
            sources: &sources,
        };
        let mut sides = Vec::new();
        if of.adjusted {
            let items = select.items.iter().map(|x| &x.expr);
            let all = items.chain(outside(select)).chain(others.iter().copied());
            for (at, e) in all.enumerate() {
                let mut stack = vec![e];
                while let Some(x) = stack.pop() {
                    let balance = reader.balance(x);
                    sides.extend(balance.filter(Balance::one_side).map(|b| (at, b)));
                    stack.extend(kids(x));
                }
            }
        }
        Columns {
            select,
            read: select.items.iter().map(|x| reader.read(&x.expr)).collect(),
            sides,
        }
    }

    fn netted(&self, at: Option<usize>, reading: &Reading<'_>) -> bool {
        let sides = reading.balances.iter().filter(|b| b.one_side());
        let mut pairs = sides.flat_map(|b| self.sides.iter().map(move |o| (b, o)));
        pairs.any(|(b, (of, other))| {
            let same = (b.source, b.resource, b.end, b.pair)
                == (other.source, other.resource, other.end, other.pair);
            same && b.side != other.side && at != Some(*of)
        })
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
            && (x.source, x.resource, x.expanded, x.pair)
                == (y.source, y.resource, y.expanded, y.pair)
            && fit(x, y)
            && !different(&a.expr, &b.expr, x, y)
    }
}

fn roles(q: &Query, of: Of<'_>, depth: usize, temp: bool) -> Vec<KeptBalance> {
    let width = q.parts.first().map_or(0, |part| part.items.len());
    let order: Vec<&TExpr> = q.order.iter().map(|key| &key.expr).collect();
    let parts: Vec<_> = q
        .parts
        .iter()
        .map(|x| Columns::of(x, &order, of, depth))
        .collect();
    let any = |fits: &dyn Fn(&Columns<'_, '_>, usize) -> bool| {
        (parts.iter()).any(|part| (0..width).any(|j| fits(part, j)))
    };
    (0..width)
        .map(|i| {
            let unknown = |x: &Reading<'_>| x.taken || x.opaque;
            let single = |x: &Reading<'_>| x.totalled().is_some_and(|b| b.periodic);
            let read = |part: &Columns<'_, '_>, is: &dyn Fn(&Reading<'_>) -> bool| {
                part.read.get(i).is_some_and(is)
            };
            let ends = parts.iter().any(|part| read(part, &unknown))
                || any(&|part, j| part.ends(i, j) || part.ends(j, i));
            if !of.adjusted {
                let sides = any(&|part, j| part.sides(i, j) || part.sides(j, i));
                return KeptBalance {
                    periods: ends || sides,
                    debit: None,
                };
            }
            let first = parts.first().is_some_and(|part| read(part, &single));
            let debit = parts.iter().find_map(|part| {
                (0..width).find_map(|j| {
                    (part.sides(i, j).then_some(i)).or_else(|| part.sides(j, i).then_some(j))
                })
            });
            KeptBalance {
                periods: ends || !temp && first,
                debit: debit.and_then(|at| u16::try_from(at).ok()),
            }
        })
        .collect()
}

pub(super) fn special_balances(q: &Query, schema: &QuerySchema) -> bool {
    let of = Of {
        schema,
        adjusted: false,
    };
    let parts: Vec<_> = (q.parts.iter())
        .map(|x| Columns::of(x, &[], of, 0))
        .collect();
    let Some(first) = parts.first() else {
        return false;
    };
    let totalled = |i: usize| {
        let item = first.select.items.get(i);
        item.is_some_and(|x| matches!(x.expr.kind, TKind::Agg { nested: false, .. }))
    };
    let owned = |i: usize| first.read.get(i).is_some_and(|x| x.numbers);
    let width = first.select.items.len();
    if reads_adjusted(q, schema, 0) {
        let of = Of {
            schema,
            adjusted: true,
        };
        let others = around(q, &[]);
        let mut parts = q.parts.iter().map(|x| Columns::of(x, &others, of, 0));
        if parts.any(|part| {
            let mut read = part.read.iter().enumerate();
            read.any(|(i, x)| totalled(i) && part.netted(Some(i), x))
        }) {
            return true;
        }
    }
    parts.iter().enumerate().any(|(part, columns)| {
        let single = columns.read.iter().enumerate().any(|(i, x)| {
            let kept = part == 0 && x.end().is_some_and(|b| b.periodic);
            totalled(i) && (x.opaque || x.taken || kept)
        });
        let pair = |i: usize, j: usize| {
            (totalled(i) || totalled(j))
                && !(part > 0 && owned(i))
                && (part > 0 && columns.ends(i, j) || columns.sides(i, j))
        };
        single || (0..width).any(|i| (0..width).any(|j| pair(i, j)))
    })
}

fn reads_adjusted(q: &Query, schema: &QuerySchema, depth: usize) -> bool {
    fn reads(source: &tir::Source, schema: &QuerySchema, depth: usize) -> bool {
        let here = match &source.from {
            tir::From::Table { id, .. } => adjusted(schema, *id),
            tir::From::Temp(table) => {
                (table.columns.iter()).any(|c| c.balance != KeptBalance::default())
            }
            tir::From::Subquery(q) => depth >= MAX_NESTING || reads_adjusted(q, schema, depth + 1),
            tir::From::Param { .. } => false,
        };
        here || (source.joins.iter()).any(|join| reads(&join.right, schema, depth))
    }
    let mut all = q.parts.iter().flat_map(|part| &part.sources);
    all.any(|x| reads(x, schema, depth))
}

pub(crate) fn temp_balances(q: &Query, schema: &QuerySchema) -> Vec<KeptBalance> {
    let of = Of {
        schema,
        adjusted: true,
    };
    match reads_adjusted(q, schema, 0) {
        true => roles(q, of, 0, true),
        false => Vec::new(),
    }
}

fn around<'q>(q: &'q Query, totals: &[&'q TExpr]) -> Vec<&'q TExpr> {
    let mut out: Vec<&TExpr> = q.order.iter().map(|key| &key.expr).collect();
    let points = q.totals.iter().flat_map(|t| &t.points);
    out.extend(points.filter_map(|p| match p {
        ControlPoint::Field(f) => Some(&f.expr),
        ControlPoint::Overall => None,
    }));
    out.extend(totals);
    out
}

pub(super) fn adjusted_totals(
    q: &Query,
    t: &tir::Totals,
    schema: &QuerySchema,
    column: impl Fn(&TExpr) -> Option<usize>,
) -> bool {
    let Some(first) = q.parts.first() else {
        return false;
    };
    if t.items.is_empty() || !reads_adjusted(q, schema, 0) {
        return false;
    }
    let of = Of {
        schema,
        adjusted: true,
    };
    let (mut columns, mut own) = (Vec::new(), Vec::new());
    let mut stack: Vec<&TExpr> = t.items.iter().map(|(e, _)| e).collect();
    while let Some(x) = stack.pop() {
        match column(x) {
            Some(i) => columns.push(i),
            None if matches!(x.kind, TKind::Field { .. }) => own.push(x),
            None => stack.extend(kids(x)),
        }
    }
    columns.extend(t.items.iter().map(|(_, i)| *i));
    let others = around(q, &own);
    let sources = sources(first, &others, of, 0);
    let reader = Reader {
        schema,
        adjusted: true,
        sources: &sources,
    };
    let parts: Vec<_> = (q.parts.iter())
        .map(|x| Columns::of(x, &others, of, 0))
        .collect();
    let owned = |i: usize| {
        parts
            .first()
            .and_then(|p| p.read.get(i))
            .is_some_and(|x| x.numbers)
    };
    let later = |i: usize| {
        parts.iter().skip(1).any(|part| {
            let read = part.read.get(i).is_some_and(|x| x.taken || x.opaque);
            read || (0..part.read.len())
                .any(|j| part.ends(i, j) && !owned(i) || part.ends(j, i) && !owned(j))
        })
    };
    if parts.iter().any(|part| {
        let mut read = columns
            .iter()
            .filter_map(|i| part.read.get(*i).map(|x| (*i, x)));
        read.any(|(i, x)| part.netted(Some(i), x))
    }) || parts
        .first()
        .is_some_and(|part| own.iter().any(|x| part.netted(None, &reader.read(x))))
    {
        return true;
    }
    let mut stack: Vec<&TExpr> = t.items.iter().map(|(e, _)| e).collect();
    while let Some(x) = stack.pop() {
        let TKind::Agg { arg, .. } = &x.kind else {
            stack.extend(kids(x));
            continue;
        };
        let Some(arg) = arg.as_deref() else { continue };
        let read = reader.read(arg);
        let kept = read.taken || read.opaque || read.totalled().is_some_and(|b| b.periodic);
        if kept || column(arg).is_some_and(later) {
            return true;
        }
    }
    false
}
