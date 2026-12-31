use crate::QuerySchema;
use crate::managed::{CompileArena, NativeOwned, NativeVec};
use crate::schema::{
    FieldRole, PeriodField, Periodicity, QFieldId, QTableId, Side, StdRole, TableKind, VtKind,
};
use crate::sema::R;
use crate::tir::{self, Col, ControlPoint, From, Item, Query, Select, TExpr, TKind};
use crate::types::QType;
use crate::value::QValue;
use query_syntax::{Func, Kw, Span};

use super::from_tir::kept::{Condition, condition};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BalancePart {
    Opening,
    Closing,
    Only,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnRole {
    Period(u8),
    Balance {
        part: BalancePart,
        side: Option<Side>,
        pair: Option<u16>,
        other: Option<u16>,
    },
    Resource,
    Account,
    AccountKind,
    ExtDimension,
}

fn period_number(p: PeriodField) -> u8 {
    match p {
        PeriodField::Adjustment => 1,
        PeriodField::LineNumber => 2,
        PeriodField::Recorder => 3,
        PeriodField::Period => 4,
        PeriodField::Unit(unit) => match unit {
            Kw::Second => 5,
            Kw::Minute => 6,
            Kw::Hour => 7,
            Kw::Day => 8,
            Kw::Week => 9,
            Kw::TenDays => 10,
            Kw::Month => 11,
            Kw::Quarter => 12,
            Kw::HalfYear => 13,
            _ => 14,
        },
    }
}

fn balance_name(name: &str, parts: bool) -> Option<(BalancePart, Option<Side>, bool, &str)> {
    let (stem, side) = if let Some(s) = name.strip_suffix("ОстатокДт") {
        (s, Some(Side::Dr))
    } else if let Some(s) = name.strip_suffix("ОстатокКт") {
        (s, Some(Side::Cr))
    } else {
        (name.strip_suffix("Остаток")?, None)
    };
    let (stem, detailed) = match stem.strip_suffix("Развернутый") {
        Some(s) => (s, true),
        None => (stem, false),
    };
    let (stem, part) = if let Some(s) = stem.strip_suffix("Начальный").filter(|_| parts) {
        (s, BalancePart::Opening)
    } else if let Some(s) = stem.strip_suffix("Конечный").filter(|_| parts) {
        (s, BalancePart::Closing)
    } else {
        (stem, BalancePart::Only)
    };
    Some((part, side, detailed, stem))
}

fn flagged(
    schema: &QuerySchema,
    table: &crate::schema::QTable,
    field: &crate::schema::QField,
) -> bool {
    let meta = table.owner.and_then(|owner| schema.meta(owner));
    meta.is_some_and(|meta| {
        meta.dims.iter().any(|d| {
            Some(d.id) == field.md
                && matches!(
                    d.accounting_flags.accounting,
                    crate::schema::AccountingFlagBinding::Present { .. }
                )
        })
    })
}

fn table_role(schema: &QuerySchema, id: QTableId, col: Col) -> Option<ColumnRole> {
    let Col::Field(col) = col else { return None };
    let table = schema.table(id);
    let TableKind::Virtual(kind) = table.kind else {
        return None;
    };
    let field = schema.field(id, col)?;
    if let FieldRole::Std(
        StdRole::ExtDimension(_)
        | StdRole::ExtDimensionDr(_)
        | StdRole::ExtDimensionCr(_)
        | StdRole::BalancedExtDimension(_),
    ) = field.role
    {
        return Some(ColumnRole::ExtDimension);
    }
    if !matches!(
        kind,
        VtKind::Balance | VtKind::Turnovers | VtKind::BalanceAndTurnovers
    ) {
        return None;
    }
    if field.role == FieldRole::Dimension && flagged(schema, table, field) {
        return Some(ColumnRole::ExtDimension);
    }
    if let Some(p) = field.period() {
        return Some(ColumnRole::Period(period_number(p)));
    }
    if field.role == FieldRole::Std(StdRole::Account) {
        return Some(ColumnRole::Account);
    }
    if field.role != FieldRole::Virtual {
        return None;
    }
    let parts = kind == VtKind::BalanceAndTurnovers;
    let Some((part, side, detailed, stem)) = (kind != VtKind::Turnovers)
        .then(|| balance_name(&field.name_ru, parts))
        .flatten()
    else {
        return Some(ColumnRole::Resource);
    };
    let find = |want: (BalancePart, Option<Side>)| {
        let at = table.fields.iter().position(|f| {
            f.md == field.md
                && f.role == FieldRole::Virtual
                && balance_name(&f.name_ru, parts)
                    .is_some_and(|(p, s, d, n)| (p, s) == want && d == detailed && n == stem)
        });
        at.and_then(|i| u16::try_from(i).ok())
    };
    let pair = match part {
        BalancePart::Opening => find((BalancePart::Closing, side)),
        BalancePart::Closing => find((BalancePart::Opening, side)),
        BalancePart::Only => None,
    };
    let other = match side {
        _ if detailed => None,
        Some(Side::Dr) => find((part, Some(Side::Cr))),
        Some(Side::Cr) => find((part, Some(Side::Dr))),
        None => None,
    };
    let side = side.filter(|_| !detailed);
    Some(ColumnRole::Balance {
        part,
        side,
        pair,
        other,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Read {
    source: u16,
    col: u16,
    role: ColumnRole,
}

#[derive(Clone, Copy, Debug, Default)]
enum Found {
    #[default]
    None,
    One(Read),
    Many,
}

impl Found {
    fn add(&mut self, read: Read) {
        *self = match self {
            Self::None => Self::One(read),
            Self::One(_) | Self::Many => Self::Many,
        };
    }

    fn get(self) -> Option<Read> {
        match self {
            Self::One(read) => Some(read),
            Self::None | Self::Many => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Reads {
    any: Found,
    balance: Found,
    opening: Found,
    closing: Found,
    debit: Found,
    credit: Found,
    period: Found,
    special: bool,
    lost: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Over {
    function: bool,
    choice: bool,
}

fn index_of(col: Col) -> u16 {
    match col {
        Col::Field(f) => f.0,
        Col::Column(c) => c,
    }
}

fn each_source<'q, E>(
    sources: impl IntoIterator<Item = &'q tir::Source>,
    f: &mut dyn FnMut(&'q From) -> Result<(), E>,
) -> Result<(), E> {
    for source in sources {
        f(&source.from)?;
        for join in &source.joins {
            each_source([&join.right], f)?;
        }
    }
    Ok(())
}

const MAX_NESTING: u8 = 64;

type Roles = Vec<Option<ColumnRole>>;

pub(crate) struct SourceRoles<'q> {
    schema: &'q QuerySchema,
    sources: NativeOwned<'q, Vec<(&'q From, Roles)>>,
}

impl<'q> SourceRoles<'q> {
    pub(crate) fn of(select: &'q Select, schema: &'q QuerySchema) -> Self {
        Self::at(select, schema, 0)
    }

    fn at(select: &'q Select, schema: &'q QuerySchema, depth: u8) -> Self {
        Self::nested(None, select, schema, depth).unwrap_or_else(|_| Self {
            schema,
            sources: NativeOwned::empty(),
        })
    }

    fn nested(
        scope: Option<&'q CompileArena>,
        select: &'q Select,
        schema: &'q QuerySchema,
        depth: u8,
    ) -> R<Self> {
        let mut sources = NativeVec::new(scope, select.sources.len())?;
        each_source(&select.sources, &mut |from: &'q From| {
            let roles = match from {
                From::Temp(temp) | From::Param { schema: temp, .. } => {
                    let mut roles = NativeVec::new(scope, temp.columns.len())?;
                    for column in &temp.columns {
                        roles.push_copy(column.role)?;
                    }
                    roles.finish()
                }
                From::Subquery(query) if depth < MAX_NESTING => {
                    nested_roles(scope, query, schema, depth + 1)?
                }
                From::Table { .. } | From::Subquery(_) => NativeVec::new(scope, 0)?.finish(),
            };
            sources.push_owned(roles.map(|roles| (from, roles)))
        })?;
        Ok(Self {
            schema,
            sources: sources.finish(),
        })
    }

    fn source(&self, source: u16) -> Option<&(&'q From, Roles)> {
        self.sources.trusted_borrow().get(usize::from(source))
    }

    fn ext_dimension(&self, e: &TExpr) -> bool {
        match &e.kind {
            TKind::Field {
                level: 0,
                source,
                col,
                derefs,
            } => derefs.is_empty() && self.role(*source, *col) == Some(ColumnRole::ExtDimension),
            TKind::Func {
                f: Func::IsNull | Func::Presentation | Func::RefPresentation,
                args,
            } => args.iter().any(|x| self.ext_dimension(x)),
            TKind::Cast { e, derefs, .. } => derefs.is_empty() && self.ext_dimension(e),
            TKind::Agg {
                f: Func::Min | Func::Max,
                arg: Some(arg),
                nested: false,
                ..
            } => self.ext_dimension(arg),
            TKind::Case {
                operand: None,
                whens,
                ..
            } => whens.first().is_some_and(|(c, value)| {
                matches!(c.kind, TKind::Const(QValue::Bool(true))) && self.ext_dimension(value)
            }),
            _ => false,
        }
    }

    fn is_account_kind(&self, e: &TExpr) -> bool {
        let TKind::Field {
            level: 0,
            source,
            col,
            derefs,
        } = &e.kind
        else {
            return false;
        };
        let [step] = derefs.as_slice() else {
            return false;
        };
        let kind = |&(table, field): &(QTableId, QFieldId)| {
            (self.schema.field(table, field))
                .is_some_and(|f| f.role == FieldRole::Std(StdRole::Type))
        };
        self.role(*source, *col) == Some(ColumnRole::Account)
            && !step.targets.is_empty()
            && step.targets.iter().all(kind)
    }

    fn role(&self, source: u16, col: Col) -> Option<ColumnRole> {
        let (from, columns) = self.source(source)?;
        match from {
            From::Table { id, .. } => table_role(self.schema, *id, col),
            _ => columns.get(usize::from(index_of(col))).copied().flatten(),
        }
    }

    fn periods(&self, source: u16) -> Vec<(u8, TExpr)> {
        let Some((from, columns)) = self.source(source) else {
            return Vec::new();
        };
        let read = |col, ty: &QType| field(source, col, ty.clone());
        let mut out = Vec::new();
        match from {
            From::Table {
                id, periodicity, ..
            } => {
                let split = |p: PeriodField| {
                    *periodicity != Periodicity::Auto && p.selected_by(*periodicity)
                };
                for (i, f) in self.schema.table(*id).fields.iter().enumerate() {
                    if let (Some(p), Ok(i)) = (f.period(), u16::try_from(i))
                        && split(p)
                    {
                        out.push((period_number(p), read(Col::Field(QFieldId(i)), &f.ty)));
                    }
                }
            }
            From::Temp(_) | From::Param { .. } | From::Subquery(_) => {
                for (i, role) in columns.iter().enumerate() {
                    if let (Some(ColumnRole::Period(n)), Ok(i)) = (role, u16::try_from(i)) {
                        out.push((*n, read(Col::Column(i), &column_type(from, i))));
                    }
                }
            }
        }
        out.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        out
    }

    fn periodicities(&self, sources: &[u16]) -> Vec<Periodicity> {
        (sources.iter())
            .filter_map(|s| match self.source(*s)?.0 {
                From::Table { periodicity, .. } => Some(*periodicity),
                _ => None,
            })
            .collect()
    }

    fn of_ends(&self, select: &Select) -> Vec<Periodicity> {
        let mut sources: Vec<u16> = (select.items.iter())
            .filter(|i| i.nested.is_none())
            .filter_map(|i| self.reads(&i.expr).balance())
            .filter(
                |r| matches!(r.role, ColumnRole::Balance { part, .. } if part != BalancePart::Only),
            )
            .map(|r| r.source)
            .collect();
        sources.sort_unstable();
        sources.dedup();
        self.periodicities(&sources)
    }

    fn reads(&self, e: &TExpr) -> Reads {
        let mut out = Reads::default();
        self.collect(e, Over::default(), &mut out);
        out
    }

    fn of_balances(&self, e: &TExpr) -> bool {
        let mut found = false;
        let mut pending = vec![e];
        while let Some(x) = pending.pop() {
            if let TKind::Field {
                level,
                source,
                col,
                derefs,
            } = &x.kind
            {
                let own = *level == 0 && derefs.is_empty();
                match self.role(*source, *col).filter(|_| own) {
                    Some(
                        ColumnRole::Period(_)
                        | ColumnRole::Balance {
                            part: BalancePart::Opening | BalancePart::Closing,
                            ..
                        },
                    ) => found = true,
                    _ => return false,
                }
            }
            if matches!(x.kind, TKind::InQuery { .. }) {
                return false;
            }
            pending.extend(super::from_tir::totals::kids(x));
        }
        found
    }

    fn collect(&self, e: &TExpr, lost: Over, out: &mut Reads) {
        match &e.kind {
            TKind::Field {
                level: 0,
                source,
                col,
                derefs,
            } => {
                if derefs.is_empty()
                    && let Some(role) = self.role(*source, *col)
                {
                    out.lost |= lost.function && !matches!(role, ColumnRole::Period(_));
                    let read = Read {
                        source: *source,
                        col: index_of(*col),
                        role,
                    };
                    out.add(read, lost.choice);
                }
            }
            TKind::Neg(x) => self.collect(x, lost, out),
            TKind::Cast { e, derefs, .. } if derefs.is_empty() => self.collect(e, lost, out),
            TKind::Agg {
                arg: Some(arg),
                nested: false,
                ..
            } => self.collect(arg, lost, out),
            TKind::Arith { first, steps } => {
                self.collect(first, lost, out);
                for step in steps {
                    self.collect(&step.rhs, lost, out);
                }
            }
            TKind::Func { f, args } => {
                for arg in args {
                    let function = lost.function || *f != Func::IsNull;
                    self.collect(arg, Over { function, ..lost }, out);
                }
            }
            TKind::Case {
                operand,
                whens,
                else_,
            } => match self.branch(operand.as_deref(), whens, else_.as_deref()) {
                Some(value) => self.collect(value, lost, out),
                None => {
                    let values = whens.iter().flat_map(|(a, b)| [a, b]);
                    let ends = operand.iter().chain(else_).map(|x| x.as_ref());
                    for x in values.chain(ends) {
                        let over = Over {
                            function: true,
                            choice: true,
                        };
                        self.collect(x, over, out);
                    }
                }
            },
            _ => {}
        }
    }
}

impl SourceRoles<'_> {
    fn branch<'e>(
        &self,
        operand: Option<&'e TExpr>,
        whens: &'e [(TExpr, TExpr)],
        else_: Option<&'e TExpr>,
    ) -> Option<&'e TExpr> {
        let mut found = None;
        let mut only = |x: &'e TExpr| {
            let nothing = match &x.kind {
                TKind::Const(QValue::Null) => true,
                TKind::Const(QValue::Number(n)) => n.is_zero(),
                _ => false,
            };
            nothing || found.replace(x).is_none()
        };
        for (when, then) in whens {
            match condition(self.schema.compatibility_code(), operand, when) {
                Condition::Computed(Some(false)) => {}
                Condition::Computed(Some(true)) => return only(then).then_some(found?),
                Condition::Computed(None) if only(then) => {}
                Condition::Computed(None) | Condition::Left | Condition::Unknown => return None,
            }
        }
        else_.is_none_or(&mut only).then_some(found?)
    }
}

impl Reads {
    fn add(&mut self, read: Read, choice: bool) {
        self.any.add(read);
        if matches!(read.role, ColumnRole::Period(_)) && !choice {
            self.period.add(read);
        }
        self.special |= read.role != ColumnRole::Resource;
        if let ColumnRole::Balance { part, side, .. } = read.role {
            self.balance.add(read);
            match part {
                BalancePart::Opening => self.opening.add(read),
                BalancePart::Closing => self.closing.add(read),
                BalancePart::Only => {}
            }
            match side {
                Some(Side::Dr) => self.debit.add(read),
                Some(Side::Cr) => self.credit.add(read),
                None => {}
            }
        }
    }

    fn balance(&self) -> Option<Read> {
        self.balance.get().filter(|_| !self.lost)
    }

    fn argument(&self) -> Option<Read> {
        if self.lost {
            return None;
        }
        (self.opening.get())
            .or_else(|| self.closing.get())
            .or_else(|| self.debit.get())
            .or_else(|| self.credit.get())
    }

    fn period(&self) -> Option<u8> {
        match self.period.get()?.role {
            ColumnRole::Period(n) => Some(n),
            _ => None,
        }
    }

    fn mixed(&self) -> bool {
        self.balance().is_some() && self.period().is_some()
    }

    fn resource(&self) -> bool {
        !self.lost && !self.special && !matches!(self.any, Found::None)
    }
}

fn children_mut(e: &mut TExpr) -> Vec<&mut TExpr> {
    match &mut e.kind {
        TKind::Neg(x) | TKind::Cast { e: x, .. } => vec![x],
        TKind::Agg { arg, .. } => arg.iter_mut().map(|x| x.as_mut()).collect(),
        TKind::Arith { first, steps } => std::iter::once(first.as_mut())
            .chain(steps.iter_mut().map(|s| &mut s.rhs))
            .collect(),
        TKind::Func { args, .. } => args.iter_mut().collect(),
        TKind::Case { whens, else_, .. } => (whens.iter_mut().flat_map(|(a, b)| [a, b]))
            .chain(else_.iter_mut().map(|x| x.as_mut()))
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn with_column(e: &TExpr, of: u16, from: u16, to: u16) -> TExpr {
    let mut out = e.clone();
    let mut stack = vec![&mut out];
    while let Some(x) = stack.pop() {
        if let TKind::Field {
            level: 0,
            source,
            col,
            derefs,
        } = &mut x.kind
            && *source == of
            && derefs.is_empty()
            && index_of(*col) == from
        {
            *col = match col {
                Col::Field(_) => Col::Field(QFieldId(to)),
                Col::Column(_) => Col::Column(to),
            };
            continue;
        }
        stack.extend(children_mut(x));
    }
    out
}

fn same(a: &TExpr, b: &TExpr) -> bool {
    same_by(a, b, &|a, b| a.kind == b.kind)
}

fn same_with_column(a: &TExpr, b: &TExpr, of: u16, from: u16, to: u16) -> bool {
    let column = |e: &TExpr| match &e.kind {
        TKind::Field {
            level: 0,
            source,
            col,
            derefs,
        } if *source == of && derefs.is_empty() => Some(index_of(*col)),
        _ => None,
    };
    same_by(a, b, &|a, b| match column(a) {
        Some(col) if col == from => column(b) == Some(to),
        _ => a.kind == b.kind,
    })
}

fn same_by(a: &TExpr, b: &TExpr, leaf: &dyn Fn(&TExpr, &TExpr) -> bool) -> bool {
    let same = |a: &TExpr, b: &TExpr| same_by(a, b, leaf);
    let all =
        |x: &[TExpr], y: &[TExpr]| x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y));
    let maybe = |x: Option<&TExpr>, y: Option<&TExpr>| match (x, y) {
        (Some(x), Some(y)) => same(x, y),
        (None, None) => true,
        _ => false,
    };
    match (&a.kind, &b.kind) {
        (TKind::Neg(x), TKind::Neg(y)) | (TKind::Not(x), TKind::Not(y)) => same(x, y),
        (TKind::And(x), TKind::And(y)) | (TKind::Or(x), TKind::Or(y)) => all(x, y),
        (TKind::Compare(op, x, y), TKind::Compare(other, z, t)) => {
            op == other && same(x, z) && same(y, t)
        }
        (
            TKind::Cast {
                e: x,
                to: t,
                num: n,
                derefs: d,
            },
            TKind::Cast {
                e: y,
                to: u,
                num: m,
                derefs: f,
            },
        ) => t == u && n == m && d == f && same(x, y),
        (
            TKind::Agg {
                f,
                distinct,
                arg,
                nested,
            },
            TKind::Agg {
                f: g,
                distinct: h,
                arg: y,
                nested: n,
            },
        ) => (f, distinct, nested) == (g, h, n) && maybe(arg.as_deref(), y.as_deref()),
        (
            TKind::Arith { first, steps },
            TKind::Arith {
                first: other,
                steps: more,
            },
        ) => {
            same(first, other)
                && steps.len() == more.len()
                && (steps.iter().zip(more)).all(|(x, y)| x.op == y.op && same(&x.rhs, &y.rhs))
        }
        (TKind::Func { f, args }, TKind::Func { f: g, args: other }) => f == g && all(args, other),
        (
            TKind::Case {
                operand,
                whens,
                else_,
            },
            TKind::Case {
                operand: o,
                whens: other,
                else_: e,
            },
        ) => {
            maybe(operand.as_deref(), o.as_deref())
                && maybe(else_.as_deref(), e.as_deref())
                && whens.len() == other.len()
                && (whens.iter().zip(other)).all(|((a, b), (c, d))| same(a, c) && same(b, d))
        }
        (
            TKind::Const(_)
            | TKind::Param(_)
            | TKind::Value(_)
            | TKind::Unit(_)
            | TKind::Field { .. },
            _,
        ) => leaf(a, b),
        _ => false,
    }
}

fn roles_of(select: &Select, sources: &SourceRoles<'_>) -> Roles {
    select_roles(None, select, sources).map_or_else(|_| Vec::new(), NativeOwned::into_native)
}

fn select_roles<'a>(
    scope: Option<&'a CompileArena>,
    select: &Select,
    sources: &SourceRoles<'_>,
) -> R<NativeOwned<'a, Roles>> {
    let mut reads = NativeVec::new(scope, select.items.len())?;
    for item in &select.items {
        reads.push_copy(match item.nested {
            Some(_) => Reads::default(),
            None => sources.reads(&item.expr),
        })?;
    }
    let reads: &[Reads] = reads.items();
    let mut out = NativeVec::new(scope, select.items.len())?;
    for (item, r) in select.items.iter().zip(reads) {
        let column = |read: &Read, want: Option<u16>| {
            let want = want?;
            let at = select.items.iter().zip(reads).position(|(other, r)| {
                (r.balance()).is_some_and(|r| (r.source, r.col) == (read.source, want))
                    && same_with_column(&item.expr, &other.expr, read.source, read.col, want)
            });
            at.and_then(|at| u16::try_from(at).ok())
        };
        let role = if let Some(n) = r.period() {
            Some(ColumnRole::Period(n))
        } else if let Some(read) = r.balance()
            && let ColumnRole::Balance {
                part,
                side,
                pair,
                other,
            } = read.role
        {
            Some(ColumnRole::Balance {
                part,
                side,
                pair: column(&read, pair),
                other: column(&read, other),
            })
        } else if let (TKind::Field { .. }, Some(one)) = (&item.expr.kind, r.any.get())
            && matches!(one.role, ColumnRole::Account | ColumnRole::AccountKind)
        {
            Some(one.role)
        } else if sources.ext_dimension(&item.expr) {
            Some(ColumnRole::ExtDimension)
        } else if sources.is_account_kind(&item.expr) {
            Some(ColumnRole::AccountKind)
        } else {
            r.resource().then_some(ColumnRole::Resource)
        };
        out.push_copy(role)?;
    }
    Ok(out.finish())
}

fn union_role(parts: &[Roles], i: usize) -> Option<ColumnRole> {
    let mut out = None;
    for (part, roles) in parts.iter().enumerate() {
        let role = roles.get(i).copied().flatten();
        let opening = match role {
            Some(ColumnRole::Balance { pair: None, .. }) if part > 0 => continue,
            Some(ColumnRole::Balance {
                part: BalancePart::Closing,
                pair: Some(opening),
                ..
            }) => usize::from(opening),
            _ => i,
        };
        let balance = matches!(role, Some(ColumnRole::Balance { .. }));
        let number = |at: usize| {
            let first = parts.first().and_then(|roles| roles.get(at));
            first == Some(&Some(ColumnRole::Resource))
        };
        if part == 0 || !balance || !number(opening) {
            out = out.or(role);
        }
    }
    out
}

fn union_roles(parts: &[Roles]) -> impl Iterator<Item = Option<ColumnRole>> {
    let width = parts.iter().map(Vec::len).max().unwrap_or(0);
    (0..width).map(|i| union_role(parts, i))
}

fn nested_roles<'a>(
    scope: Option<&'a CompileArena>,
    query: &Query,
    schema: &QuerySchema,
    depth: u8,
) -> R<NativeOwned<'a, Roles>> {
    let mut parts = NativeVec::new(scope, query.parts.len())?;
    for part in &query.parts {
        let sources = SourceRoles::nested(scope, part, schema, depth)?;
        parts.push_owned(select_roles(scope, part, &sources)?)?;
    }
    let roles = union_roles(parts.items());
    let mut out = NativeVec::new(scope, roles.size_hint().0)?;
    for role in roles {
        out.push_copy(match role {
            Some(ColumnRole::Balance {
                part: BalancePart::Opening | BalancePart::Closing,
                side,
                pair: None,
                other,
            }) => other.map(|_| ColumnRole::Balance {
                part: BalancePart::Only,
                side,
                pair: None,
                other,
            }),
            role => role,
        })?;
    }
    Ok(out.finish())
}

pub(crate) fn query_roles<'a>(
    scope: Option<&'a CompileArena>,
    query: &tir::Query,
    schema: &QuerySchema,
) -> R<NativeOwned<'a, Roles>> {
    nested_roles(scope, query, schema, 0)
}

fn split(query: &Query, schema: &QuerySchema, depth: u8) -> bool {
    let of = |select: &Select| {
        let sources = SourceRoles::at(select, schema, depth);
        let count = sources.sources.trusted_borrow().len();
        (0..count).filter_map(|i| u16::try_from(i).ok()).any(|i| {
            let Some((from, _)) = sources.source(i) else {
                return false;
            };
            match from {
                From::Table { periodicity, .. } => {
                    !sources.periods(i).is_empty()
                        || (*periodicity == Periodicity::Auto && reads_period(select, &sources, i))
                }
                From::Temp(_) | From::Param { .. } => false,
                From::Subquery(query) => depth < MAX_NESTING && split(query, schema, depth + 1),
            }
        })
    };
    query.parts.iter().any(of)
}

fn reads_period(select: &Select, sources: &SourceRoles<'_>, source: u16) -> bool {
    read_anywhere(select, &[], &|of, col| {
        of == source && matches!(sources.role(of, col), Some(ColumnRole::Period(_)))
    })
}

fn field(source: u16, col: Col, ty: QType) -> TExpr {
    TExpr {
        kind: TKind::Field {
            level: 0,
            source,
            col,
            derefs: Vec::new(),
        },
        ty,
        span: Span::default(),
    }
}

fn column_type(from: &From, i: u16) -> QType {
    let i = usize::from(i);
    match from {
        From::Temp(temp) | From::Param { schema: temp, .. } => {
            temp.columns.get(i).and_then(|c| c.ty.clone())
        }
        From::Subquery(query) => {
            let mut of = query.parts.iter().filter_map(|p| p.items.get(i));
            let first = of.next().map(|x| x.expr.ty.clone());
            first.map(|ty| of.fold(ty, |ty, x| ty.merge(&x.expr.ty)))
        }
        From::Table { .. } => None,
    }
    .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
enum AccountKind {
    Both,
    Column(TExpr),
    Condition,
}

pub(crate) type Refused = &'static str;

const CONDITION: Refused = "ИТОГИ по остаткам Дт и Кт с условием на счет без счета в запросе";
const SETS: Refused = "ИТОГИ по остаткам с несколькими наборами группировки без периода";
const PAIR: Refused = "ИТОГИ по периоду: остаток без парного остатка";
const EXPRESSION: Refused = "ИТОГИ: выражение по остаткам Дт и Кт";
const MIXED: Refused = "ИТОГИ: остаток и период в одном выражении";
const TWICE: Refused = "ИТОГИ: один остаток выбран дважды";
const KEY_TWICE: Refused = "ИТОГИ по остаткам: одна колонка выбрана дважды";
const FUNCTIONS: Refused = "ИТОГИ: разные функции по остаткам Дт и Кт";
const UNTOLD: Refused = "ИТОГИ по остаткам за периоды без колонки периода";
const UNION_PAIR: Refused = "ИТОГИ без списка по объединению без повторов с парой остатков";
const PAIR_EXPRESSION: Refused = "ИТОГИ: выражение по остатку, выбранному вместе с парным";
const PARTS: Refused = "ИТОГИ: разные остатки или периоды в частях объединения";
const PERIODS: Refused = "ИТОГИ ПЕРИОДАМИ по остаткам с иерархией без списка итогов";
const WHOLE: Refused = "ИТОГИ по остаткам Дт и Кт рядом с остатком без стороны";
const LEVELS: Refused = "ИТОГИ: выражение по остаткам в иерархии по периодам";
const CROSSED: Refused =
    "ИТОГИ по периоду: начальный остаток одной стороны счета и конечный другой";
const HIDDEN_SIDE: Refused =
    "ИТОГИ по остатку одной стороны счета с другой стороной в порядке или группировке";
const UNION_KIND: Refused = "ИТОГИ объединения по счету с остатками Дт и Кт";

fn reads_account(select: &Select, roles: &SourceRoles<'_>, others: &[&TExpr], source: u16) -> bool {
    read_anywhere(select, others, &|of, col| {
        of == source && roles.role(of, col) == Some(ColumnRole::Account)
    })
}

fn read_anywhere(select: &Select, others: &[&TExpr], wanted: &dyn Fn(u16, Col) -> bool) -> bool {
    let mut pending: Vec<&TExpr> = select.items.iter().map(|i| &i.expr).collect();
    pending.extend(others);
    pending.extend(select.where_.iter().chain(&select.having));
    pending.extend(select.group.iter().flatten().flatten());
    let mut joined: Vec<_> = select.sources.iter().flat_map(|s| &s.joins).collect();
    while let Some(join) = joined.pop() {
        pending.push(&join.on);
        joined.extend(&join.right.joins);
    }
    while let Some(e) = pending.pop() {
        if let TKind::Field {
            level: 0,
            source: of,
            col,
            ..
        } = &e.kind
            && wanted(*of, *col)
        {
            return true;
        }
        pending.extend(super::from_tir::totals::kids(e));
    }
    false
}

impl SourceRoles<'_> {
    fn account_kind(
        &self,
        select: &Select,
        others: &[&TExpr],
        source: u16,
    ) -> Result<AccountKind, Refused> {
        let Some((from, columns)) = self.source(source) else {
            return Ok(AccountKind::Both);
        };
        let From::Table {
            id,
            accounting_dependencies,
            ..
        } = from
        else {
            let at = columns
                .iter()
                .position(|r| *r == Some(ColumnRole::AccountKind));
            return Ok(match at.and_then(|i| u16::try_from(i).ok()) {
                Some(i) => AccountKind::Column(field(source, Col::Column(i), column_type(from, i))),
                None => AccountKind::Both,
            });
        };
        let table = self.schema.table(*id);
        if !reads_account(select, self, others, source) {
            let slot = match table.kind {
                TableKind::Virtual(VtKind::BalanceAndTurnovers) => 4,
                _ => 1,
            };
            let conditions = accounting_dependencies.as_ref().map(|d| &d.supplied);
            return match conditions.and_then(|s| s.get(slot)) {
                Some(1) => Ok(AccountKind::Condition),
                _ => Ok(AccountKind::Both),
            };
        }
        let account =
            (table.fields.iter()).position(|f| f.role == FieldRole::Std(StdRole::Account));
        let kind = account.and_then(|i| {
            let account = table.fields.get(i)?;
            let chart = (self.schema.tables().iter()).position(|t| {
                t.reference.is_some() && t.reference == account.ty.refs.first().copied()
            })?;
            let fields = &self.schema.tables().get(chart)?.fields;
            let at = (fields.iter()).position(|f| f.role == FieldRole::Std(StdRole::Type))?;
            let mut read = field(
                source,
                Col::Field(QFieldId(u16::try_from(i).ok()?)),
                fields.get(at)?.ty.clone(),
            );
            if let TKind::Field { derefs, .. } = &mut read.kind {
                derefs.push(tir::Deref {
                    name: fields.get(at)?.name_ru.clone(),
                    targets: vec![(
                        QTableId(u32::try_from(chart).ok()?),
                        QFieldId(u16::try_from(at).ok()?),
                    )],
                });
            }
            Some(read)
        });
        Ok(kind.map_or(AccountKind::Both, AccountKind::Column))
    }
}

fn group_by(select: &mut Select, e: &TExpr) -> Result<(), Refused> {
    match select.group.as_deref_mut() {
        None => {
            select.group = Some(vec![vec![e.clone()]]);
            Ok(())
        }
        Some([set]) => {
            if !set.iter().any(|x| same(x, e)) {
                set.push(e.clone());
            }
            Ok(())
        }
        Some(_) => Err(SETS),
    }
}

fn aggregated(select: &Select) -> bool {
    let has = |e: &TExpr| {
        let mut pending = vec![e];
        while let Some(x) = pending.pop() {
            if matches!(x.kind, TKind::Agg { nested: false, .. }) {
                return true;
            }
            pending.extend(super::from_tir::totals::kids(x));
        }
        false
    };
    select.group.is_some() || select.having.is_some() || select.items.iter().any(|i| has(&i.expr))
}

fn nested_queries(select: &mut Select) -> Vec<&mut Query> {
    let mut out = Vec::new();
    let mut pending: Vec<_> = select.sources.iter_mut().collect();
    while let Some(source) = pending.pop() {
        if let From::Subquery(query) = &mut source.from {
            out.push(query.as_mut());
        }
        pending.extend(source.joins.iter_mut().map(|join| &mut join.right));
    }
    out
}

fn extend(query: &mut Query, schema: &QuerySchema, list: bool, depth: u8) -> Result<(), Refused> {
    if depth >= MAX_NESTING {
        return Ok(());
    }
    struct Added {
        pairs: Vec<(usize, TExpr)>,
        periods: Vec<u8>,
        tables: Vec<Periodicity>,
        ends: Vec<Option<(BalancePart, Option<Side>)>>,
        keys: Vec<TExpr>,
    }
    let mut added: Vec<Added> = Vec::with_capacity(query.parts.len());
    for part in &mut query.parts {
        for nested in nested_queries(part) {
            extend(nested, schema, list, depth + 1)?;
        }
        let mut pairs = Vec::new();
        let mut keys = Vec::new();
        let mut periods = Vec::new();
        let mut ends = Vec::new();
        let tables;
        {
            let sources = SourceRoles::at(part, schema, depth);
            let roles = roles_of(part, &sources);
            let mut periodic = Vec::new();
            for (column, (item, role)) in part.items.iter().zip(&roles).enumerate() {
                let Some(ColumnRole::Balance {
                    part: end, pair, ..
                }) = role
                else {
                    continue;
                };
                let Some(read) = sources.reads(&item.expr).balance() else {
                    continue;
                };
                if *end == BalancePart::Only {
                    continue;
                }
                periodic.push(read.source);
                let hidden = pair.is_none() || !added.is_empty();
                if let (true, true, Some(other)) = (list, hidden, pair_of(read.role)) {
                    let other = with_column(&item.expr, read.source, read.col, other);
                    pairs.push((column, other));
                }
            }
            periodic.sort_unstable();
            periodic.dedup();
            tables = sources.periodicities(&periodic);
            for (n, e) in periodic.into_iter().flat_map(|s| sources.periods(s)) {
                if !part.items.iter().any(|i| same(&i.expr, &e)) {
                    keys.push(e);
                    periods.push(n);
                }
            }
            ends.extend(roles.iter().map(|role| match role {
                Some(ColumnRole::Balance { part, side, .. }) => Some((*part, *side)),
                _ => None,
            }));
            if let Some(source) = netted(part, &roles, &sources) {
                match sources.account_kind(part, &[], source)? {
                    AccountKind::Column(kind) => keys.push(kind),
                    AccountKind::Condition => return Err(CONDITION),
                    AccountKind::Both => {}
                }
            }
        }
        if aggregated(part) {
            for key in &keys {
                group_by(part, key)?;
            }
        }
        added.push(Added {
            pairs,
            periods,
            tables,
            ends,
            keys,
        });
    }
    let paired: Vec<usize> = (added.first().iter())
        .flat_map(|a| a.pairs.iter().map(|(c, _)| *c))
        .collect();
    let mut shape: Option<&Added> = None;
    let periodic = |a: &&Added| {
        let of =
            |end: &Option<(BalancePart, _)>| end.is_some_and(|(part, _)| part != BalancePart::Only);
        !a.keys.is_empty() || a.ends.iter().any(of)
    };
    for one in added.iter().filter(periodic) {
        if let Some(first) = shape {
            let crossed = (first.ends.iter().zip(&one.ends))
                .any(|(a, b)| a.is_some() && b.is_some() && a != b);
            if first.periods != one.periods
                || first.tables != one.tables
                || first.keys.len() != one.keys.len()
                || crossed
            {
                return Err(PARTS);
            }
        }
        shape = shape.or(Some(one));
    }
    let width = shape.map_or(0, |a| a.keys.len());
    for (
        part,
        Added {
            mut pairs,
            mut keys,
            ..
        },
    ) in query.parts.iter_mut().zip(added)
    {
        keys.resize_with(width, null);
        let mut new: Vec<TExpr> = (paired.iter())
            .map(|c| match pairs.iter().position(|(of, _)| of == c) {
                Some(at) => pairs.swap_remove(at).1,
                None => null(),
            })
            .collect();
        new.extend(keys);
        part.items.extend(new.into_iter().map(|expr| Item {
            star: false,
            expr,
            name: String::new(),
            nested: None,
            unknown: false,
        }));
    }
    Ok(())
}

fn null() -> TExpr {
    TExpr {
        kind: TKind::Const(QValue::Null),
        ty: QType {
            null: true,
            ..QType::default()
        },
        span: Span::default(),
    }
}

fn pair_of(role: ColumnRole) -> Option<u16> {
    match role {
        ColumnRole::Balance { pair, .. } => pair,
        _ => None,
    }
}

fn netted(select: &Select, roles: &[Option<ColumnRole>], sources: &SourceRoles<'_>) -> Option<u16> {
    let debit = roles.iter().position(|r| {
        matches!(
            r,
            Some(ColumnRole::Balance {
                side: Some(Side::Dr),
                other: Some(_),
                ..
            })
        )
    })?;
    let read = sources.reads(&select.items.get(debit)?.expr).balance()?;
    Some(read.source)
}

fn reads_balances(query: &Query, schema: &QuerySchema, depth: u8) -> bool {
    let of = |from: &From| match from {
        From::Table { id, .. } => matches!(
            schema.table(*id).kind,
            TableKind::Virtual(VtKind::Balance | VtKind::BalanceAndTurnovers)
        ),
        From::Temp(temp) | From::Param { schema: temp, .. } => {
            (temp.columns.iter()).any(|c| matches!(c.role, Some(ColumnRole::Balance { .. })))
        }
        From::Subquery(query) => depth < MAX_NESTING && reads_balances(query, schema, depth + 1),
    };
    let found = |part: &Select| {
        each_source(&part.sources, &mut |from| match of(from) {
            true => Err(()),
            false => Ok(()),
        })
        .is_err()
    };
    query.parts.iter().any(found)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Item(usize),
    Hidden(usize),
    Point(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Argument {
    pub column: Option<usize>,
    pub span: Span,
    pub part: BalancePart,
    pub pair: Option<Place>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NetKind {
    Both,
    First(Place),
    Point { kind: Place, point: usize },
    Condition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NetPair {
    pub debit: usize,
    pub credit: usize,
    pub kind: NetKind,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub hidden: Vec<TExpr>,
    pub parts: Vec<Vec<TExpr>>,
    pub keys: Vec<Place>,
    pub periods: Vec<Place>,
    pub arguments: Vec<Argument>,
    pub partners: Vec<(usize, usize)>,
    pub nets: Vec<NetPair>,
    pub arranged: bool,
}

pub(crate) fn plan(query: &Query, schema: &QuerySchema) -> Result<Option<(Query, Plan)>, Refused> {
    let Some(totals) = &query.totals else {
        return Ok(None);
    };
    if !reads_balances(query, schema, 0) {
        return Ok(None);
    }
    let list = !totals.items.is_empty();
    let mut query = query.clone();
    for part in &mut query.parts {
        for nested in nested_queries(part) {
            extend(nested, schema, list, 1)?;
        }
    }
    let mut plan = Plan::default();
    let mut grouped = Vec::new();
    let mut kinds = Vec::new();
    {
        let of = |part| roles_of(part, &SourceRoles::of(part, schema));
        let parts: Vec<_> = query.parts.iter().map(of).collect();
        let roles = union_roles(&parts).collect();
        let mut tables = (query.parts.iter())
            .map(|part| SourceRoles::of(part, schema).of_ends(part))
            .filter(|t| !t.is_empty());
        if let Some(first) = tables.next()
            && tables.any(|other| other != first)
        {
            return Err(PARTS);
        }
        let Some(first) = query.parts.first() else {
            return Ok(None);
        };
        Planner {
            query: &query,
            totals,
            first,
            single: query.parts.len() == 1,
            sources: SourceRoles::of(first, schema),
            roles,
            grouped: &mut grouped,
            kinds: &mut kinds,
            plan: &mut plan,
        }
        .run()?;
    }
    if plan.arguments.is_empty()
        && plan.nets.is_empty()
        && plan.partners.is_empty()
        && plan.hidden.is_empty()
    {
        return Ok(None);
    }
    let first = query.parts.iter().all(|p| p.top.is_none());
    plan.arranged =
        first && !query.autoorder && query.order.is_empty() && !plan.arguments.is_empty();
    if let Some(first) = query.parts.first_mut()
        && aggregated(first)
    {
        for key in &grouped {
            group_by(first, key)?;
        }
    }
    if !kinds.is_empty() {
        let mut columns: Vec<usize> = plan.arguments.iter().filter_map(|a| a.column).collect();
        columns.extend(plan.nets.iter().map(|n| n.debit));
        for part in query.parts.iter_mut().skip(1) {
            let (hidden, keys) = hidden_of(part, schema, &kinds, &columns)?;
            if aggregated(part) {
                for key in &keys {
                    group_by(part, key)?;
                }
            }
            plan.parts.push(hidden);
        }
    }
    Ok(Some((query, plan)))
}

fn distinct(query: &Query, depth: u8) -> bool {
    let nested = |part: &Select| {
        each_source(&part.sources, &mut |from| match from {
            From::Subquery(q) if depth < MAX_NESTING && distinct(q, depth + 1) => Err(()),
            _ => Ok(()),
        })
        .is_err()
    };
    query.unions.iter().any(|all| !all) || query.parts.iter().any(|p| p.distinct || nested(p))
}

#[derive(Clone, Copy, Debug)]
enum Hidden {
    Pair(usize),
    Period(u8),
    Kind(usize),
    Single,
}

fn hidden_of(
    part: &Select,
    schema: &QuerySchema,
    kinds: &[Hidden],
    balances: &[usize],
) -> Result<(Vec<TExpr>, Vec<TExpr>), Refused> {
    let sources = SourceRoles::of(part, schema);
    let read = |c: usize| {
        let e = &part.items.get(c)?.expr;
        sources.reads(e).balance().map(|read| (e, read))
    };
    let mut hidden = Vec::with_capacity(kinds.len());
    let mut keys = Vec::new();
    for kind in kinds {
        let found = match *kind {
            Hidden::Pair(c) => read(c).and_then(|(e, r)| {
                pair_of(r.role).map(|other| with_column(e, r.source, r.col, other))
            }),
            Hidden::Period(n) => (balances.iter().filter_map(|c| read(*c)))
                .flat_map(|(_, r)| sources.periods(r.source))
                .find(|(number, _)| *number == n)
                .map(|(_, e)| e),
            Hidden::Kind(c) => match read(c) {
                Some((_, r)) => match sources.account_kind(part, &[], r.source)? {
                    AccountKind::Column(e) => Some(e),
                    AccountKind::Condition | AccountKind::Both => None,
                },
                None => None,
            },
            Hidden::Single => None,
        };
        if let (Some(e), Hidden::Period(_) | Hidden::Kind(_)) = (&found, kind) {
            keys.push(e.clone());
        }
        hidden.push(found.unwrap_or_else(null));
    }
    Ok((hidden, keys))
}

struct Planner<'q, 'p> {
    query: &'q Query,
    totals: &'q tir::Totals,
    first: &'q Select,
    single: bool,
    sources: SourceRoles<'q>,
    roles: Vec<Option<ColumnRole>>,
    grouped: &'p mut Vec<TExpr>,
    kinds: &'p mut Vec<Hidden>,
    plan: &'p mut Plan,
}

impl Planner<'_, '_> {
    fn hide(&mut self, e: TExpr, kind: Hidden) -> Place {
        self.kinds.push(kind);
        self.plan.hidden.push(e);
        Place::Hidden(self.plan.hidden.len() - 1)
    }

    fn role(&self, column: usize) -> Option<ColumnRole> {
        self.roles.get(column).copied().flatten()
    }

    fn arguments(&self) -> Vec<(Option<usize>, &TExpr)> {
        let mut out = Vec::new();
        if self.totals.items.is_empty() {
            for (c, item) in self.first.items.iter().enumerate() {
                if matches!(item.expr.kind, TKind::Agg { nested: false, .. }) {
                    out.push((Some(c), &item.expr));
                }
            }
            return out;
        }
        for (e, _) in &self.totals.items {
            let mut pending = vec![e];
            while let Some(x) = pending.pop() {
                if self.hit(x).is_some() {
                    continue;
                }
                match &x.kind {
                    TKind::Agg { arg, .. } => {
                        out.extend(arg.iter().map(|a| (self.hit(a), a.as_ref())));
                    }
                    _ => pending.extend(super::from_tir::totals::kids(x)),
                }
            }
        }
        for &(_, to) in &self.plan.partners {
            out.extend((self.first.items.get(to)).map(|item| (Some(to), &item.expr)));
        }
        out
    }

    fn hit(&self, e: &TExpr) -> Option<usize> {
        (self.totals.hits.iter())
            .find(|(_, span)| *span == e.span)
            .map(|(c, _)| *c)
    }

    fn argument(
        &self,
        column: Option<usize>,
        e: &TExpr,
    ) -> Option<(BalancePart, Option<Side>, Option<Read>)> {
        let (role, read) = match column {
            Some(c) => {
                let e = &self.first.items.get(c)?.expr;
                (self.role(c)?, self.sources.reads(e).balance())
            }
            None => {
                let read = self.sources.reads(e).argument()?;
                (read.role, Some(read))
            }
        };
        match role {
            ColumnRole::Balance { part, side, .. } => Some((part, side, read)),
            _ => None,
        }
    }

    fn known(&self, targets: &[usize]) -> Result<(), Refused> {
        let items = &self.first.items;
        let listed: Vec<usize> = self.totals.items.iter().map(|(_, c)| *c).collect();
        let balance = |c: usize| match self.role(c) {
            Some(ColumnRole::Balance { part, pair, .. }) if part != BalancePart::Only => Some(pair),
            _ => None,
        };
        for &c in targets {
            let item = items.get(c);
            if item.is_some_and(|i| i.nested.is_none() && self.sources.reads(&i.expr).mixed()) {
                return Err(MIXED);
            }
        }
        for (c, item) in items.iter().enumerate() {
            let Some(pair) = balance(c) else {
                continue;
            };
            for (other, twin) in items.iter().enumerate().skip(c + 1) {
                let apart = pair.is_none() && listed.contains(&c) && listed.contains(&other);
                if !listed.is_empty()
                    && self.sources.reads(&item.expr).balance().is_some()
                    && balance(other).is_some()
                    && !apart
                    && same(&item.expr, &twin.expr)
                {
                    return Err(TWICE);
                }
            }
        }
        let expression = |(e, c): &(TExpr, usize)| {
            let pair = balance(*c).flatten().map(usize::from);
            let mut count = 0usize;
            let mut pending = vec![e];
            while let Some(x) = pending.pop() {
                if matches!(x.kind, TKind::Agg { .. }) {
                    count += 1;
                } else {
                    pending.extend(super::from_tir::totals::kids(x));
                }
            }
            count == 1 && !self.plain(e, *c) && pair.is_some_and(|p| !targets.contains(&p))
        };
        if self.totals.items.iter().any(expression) {
            return Err(PAIR_EXPRESSION);
        }
        let side = |c: usize| match self.role(c) {
            Some(ColumnRole::Balance { part, side, .. }) if part != BalancePart::Only => Some(side),
            _ => None,
        };
        let end = |c: usize| match self.role(c) {
            Some(ColumnRole::Balance { part, .. }) => Some(part),
            _ => None,
        };
        let sided: Vec<_> = (targets.iter())
            .filter(|c| matches!(side(**c), Some(Some(_))))
            .filter_map(|c| end(*c))
            .collect();
        let key = |c: usize| {
            side(c) == Some(None)
                && !targets.contains(&c)
                && end(c).is_some_and(|e| !sided.contains(&e))
        };
        if !sided.is_empty() && (0..items.len()).any(key) {
            return Err(WHOLE);
        }
        let function = |c: usize| {
            let of = |(e, to): &&(TExpr, usize)| *to == c && self.plain(e, c);
            match &self.totals.items.iter().find(of)?.0.kind {
                TKind::Agg { f, .. } => Some(*f),
                _ => None,
            }
        };
        let points = self.points();
        let by_period = points.iter().flatten().any(|p| match p {
            Place::Item(c) => matches!(self.role(*c), Some(ColumnRole::Period(_))),
            Place::Hidden(_) | Place::Point(_) => true,
        });
        for (c, role) in self.roles.iter().enumerate() {
            let Some(ColumnRole::Balance {
                side: Some(Side::Dr),
                pair,
                other: Some(credit),
                ..
            }) = role
            else {
                continue;
            };
            let added = pair.is_some_and(|p| !listed.contains(&usize::from(p)));
            if let (Some(a), Some(b)) = (function(c), function(usize::from(*credit)))
                && a != b
                && added
                && (by_period || a == Func::Count || b == Func::Count)
            {
                return Err(FUNCTIONS);
            }
        }
        Ok(())
    }

    fn known_keys(&self, points: &[Option<Place>]) -> Result<(), Refused> {
        let keys: Vec<usize> = (self.plan.keys.iter())
            .filter_map(|k| match k {
                Place::Item(c) => Some(*c),
                Place::Hidden(_) | Place::Point(_) => None,
            })
            .collect();
        let expr = |c: &usize| self.first.items.get(*c).map(|i| &i.expr);
        for (i, a) in keys.iter().enumerate() {
            for b in keys.iter().skip(i + 1) {
                let fixed = [a, b].map(|c| points.contains(&Some(Place::Item(*c))));
                if fixed == [false; 2]
                    && let (Some(a), Some(b)) = (expr(a), expr(b))
                    && same(a, b)
                {
                    return Err(KEY_TWICE);
                }
            }
        }
        Ok(())
    }

    fn hidden_side(&self) -> Result<(), Refused> {
        let sided = |e: &TExpr| {
            let read = self.sources.reads(e).argument()?;
            match read.role {
                ColumnRole::Balance {
                    side: Some(_),
                    other: Some(other),
                    ..
                } => Some((read.source, read.col, other)),
                _ => None,
            }
        };
        let totalled: Vec<_> = (self.arguments().into_iter())
            .filter_map(|(c, e)| match c {
                Some(c) => sided(&self.first.items.get(c)?.expr),
                None => sided(e),
            })
            .collect();
        let order = (self.query.order.iter())
            .filter(|k| k.col.is_none())
            .map(|k| &k.expr);
        let points = self.totals.points.iter().filter_map(|p| match p {
            ControlPoint::Field(f) => Some(&f.expr),
            ControlPoint::Overall => None,
        });
        for (source, col, _) in order.chain(points).filter_map(sided) {
            if (totalled.iter()).any(|(s, _, other)| (*s, *other) == (source, col)) {
                return Err(HIDDEN_SIDE);
            }
        }
        Ok(())
    }

    fn run(&mut self) -> Result<(), Refused> {
        let targets = self.partners();
        self.known(&targets)?;
        self.hidden_side()?;
        self.nets(&targets)?;
        let arguments: Vec<_> = (self.arguments().into_iter())
            .filter_map(|(c, e)| Some((c, e.clone(), self.argument(c, e)?)))
            .filter(|(_, _, (part, ..))| *part != BalancePart::Only)
            .collect();
        let ends: Vec<_> = (arguments.iter())
            .filter_map(|(_, _, (_, _, read))| *read)
            .collect();
        if !arguments.is_empty() {
            self.periods(&ends)?;
        } else if self.totals.items.is_empty() && distinct(self.query, 0) {
            let pairs: Vec<_> = (self.first.items.iter().enumerate())
                .filter(|(c, _)| {
                    matches!(
                        self.role(*c),
                        Some(ColumnRole::Balance { pair: Some(_), .. })
                    )
                })
                .filter_map(|(_, item)| self.sources.reads(&item.expr).balance())
                .collect();
            if !pairs.is_empty() {
                if !self.single {
                    return Err(UNION_PAIR);
                }
                self.periods(&pairs)?;
            }
        }
        let fields = || {
            (self.totals.points.iter()).filter_map(|p| match p {
                ControlPoint::Field(f) => Some(f),
                ControlPoint::Overall => None,
            })
        };
        if arguments.is_empty()
            && self.totals.items.is_empty()
            && self.query.order.is_empty()
            && fields().any(|f| f.periods.is_some())
            && fields().any(|f| f.hierarchy != tir::TotalsHierarchy::No)
            && self
                .roles
                .iter()
                .any(|r| matches!(r, Some(ColumnRole::Balance { .. })))
        {
            return Err(PERIODS);
        }
        let filtered = |read: &Read| {
            let from = self.sources.source(read.source).map(|(from, _)| *from);
            match from {
                Some(From::Table { periodicity, .. }) => {
                    *periodicity == Periodicity::Auto
                        && reads_period(self.first, &self.sources, read.source)
                }
                _ => false,
            }
        };
        let untold = || match self.single {
            true => ends.iter().any(filtered),
            false => split(self.query, self.sources.schema, 0),
        };
        if self.plan.periods.is_empty() && !arguments.is_empty() && untold() {
            return Err(UNTOLD);
        }
        let points = self.points();
        let carried = (points.iter()).any(|p| p.is_some_and(|p| self.plan.periods.contains(&p)));
        let hierarchy = self.totals.points.iter().any(
            |p| matches!(p, ControlPoint::Field(f) if f.hierarchy != tir::TotalsHierarchy::No),
        );
        let uncounted = |e: &TExpr| match &e.kind {
            TKind::Agg {
                f: Func::Count,
                arg: Some(_),
                ..
            } => true,
            TKind::Agg { .. } => false,
            _ => true,
        };
        if carried
            && hierarchy
            && !arguments.is_empty()
            && (self.totals.items.iter()).any(|(e, _)| uncounted(e))
        {
            return Err(LEVELS);
        }
        let sides = |c: &usize| match self.role(*c) {
            Some(ColumnRole::Balance {
                part, side, other, ..
            }) if part != BalancePart::Only => side.map(|side| (side, other.is_some())),
            _ => None,
        };
        let sides: Vec<_> = targets.iter().filter_map(sides).collect();
        let crossed = |(side, whole): &(Side, bool)| !whole && sides.iter().any(|s| s.0 != *side);
        if !self.plan.periods.is_empty() && !arguments.is_empty() && sides.iter().any(crossed) {
            return Err(CROSSED);
        }
        if !self.plan.periods.is_empty() {
            for (column, e, (part, _, read)) in arguments {
                let pair = match column.and_then(|c| self.role(c)) {
                    Some(ColumnRole::Balance { pair: Some(p), .. }) => {
                        Some(Place::Item(usize::from(p)))
                    }
                    _ if !carried => None,
                    _ => {
                        let read = read.ok_or(PAIR)?;
                        let other = pair_of(read.role).ok_or(PAIR)?;
                        let e = match column.and_then(|c| self.first.items.get(c)) {
                            Some(item) => &item.expr,
                            None => &e,
                        };
                        let hidden = with_column(e, read.source, read.col, other);
                        let kind = column.map_or(Hidden::Single, Hidden::Pair);
                        Some(self.hide(hidden, kind))
                    }
                };
                let known = |a: &Argument| {
                    (a.column, a.span) == (column, e.span)
                        || (column.is_some() && a.column == column)
                };
                if !self.plan.arguments.iter().any(known) {
                    self.plan.arguments.push(Argument {
                        column,
                        span: e.span,
                        part,
                        pair,
                    });
                }
            }
        }
        for (c, item) in self.first.items.iter().enumerate() {
            let key = matches!(
                self.role(c),
                None | Some(
                    ColumnRole::Account | ColumnRole::AccountKind | ColumnRole::ExtDimension
                )
            );
            if !key || item.nested.is_some() || targets.contains(&c) || !comparable(&item.expr) {
                continue;
            }
            let both = {
                let reads = self.sources.reads(&item.expr);
                !reads.lost && matches!(reads.balance, Found::Many)
            };
            if both || !self.sources.of_balances(&item.expr) {
                self.plan.keys.push(Place::Item(c));
            }
        }
        for (i, p) in self.totals.points.iter().enumerate() {
            if let (Some(place @ Place::Point(_)), ControlPoint::Field(_)) =
                (points.get(i).copied().flatten(), p)
                && !self.plan.periods.contains(&place)
            {
                self.plan.keys.push(place);
            }
        }
        if !self.plan.arguments.is_empty() {
            self.known_keys(&points)?;
        }
        let first = self.first;
        let read = |k: &Place| match k {
            Place::Item(c) => match &first.items.get(*c)?.expr.kind {
                TKind::Field {
                    level: 0,
                    source,
                    col,
                    derefs,
                } => Some((*source, *col, derefs.is_empty())),
                _ => None,
            },
            Place::Hidden(_) | Place::Point(_) => None,
        };
        let whole: Vec<_> = (self.plan.keys.iter().filter_map(read))
            .filter(|(.., whole)| *whole)
            .collect();
        self.plan.keys.sort_by_key(|k| {
            read(k).is_some_and(|(source, col, own)| !own && whole.contains(&(source, col, true)))
        });
        let kind = self.plan.nets.first().map(|n| n.kind);
        if let Some(NetKind::First(kind) | NetKind::Point { kind, .. }) = kind {
            self.plan.keys.push(kind);
        }
        Ok(())
    }

    fn points(&self) -> Vec<Option<Place>> {
        (self.totals.points.iter().enumerate())
            .map(|(i, p)| match p {
                ControlPoint::Overall => None,
                ControlPoint::Field(f) => Some(
                    tir::totals_point_column(f, &self.first.items)
                        .map_or(Place::Point(i), Place::Item),
                ),
            })
            .collect()
    }

    fn partners(&mut self) -> Vec<usize> {
        if self.totals.items.is_empty() {
            return self
                .arguments()
                .into_iter()
                .filter_map(|(c, _)| c)
                .collect();
        }
        let mut targets: Vec<usize> = self.totals.items.iter().map(|(_, c)| *c).collect();
        let mut at = 0;
        while let Some(&from) = targets.get(at) {
            at += 1;
            let list = self.totals.items.iter().find(|(_, c)| *c == from);
            if list.is_some_and(|(e, c)| !self.plain(e, *c)) {
                continue;
            }
            if let Some(ColumnRole::Balance { pair, other, .. }) = self.role(from) {
                for to in [pair, other].into_iter().flatten().map(usize::from) {
                    if !targets.contains(&to) {
                        targets.push(to);
                        self.plan.partners.push((from, to));
                    }
                }
            }
        }
        targets
    }

    fn nets(&mut self, targets: &[usize]) -> Result<(), Refused> {
        for (e, target) in &self.totals.items {
            let plain = self.plain(e, *target) || self.difference(e);
            let mut pending = vec![e];
            while let Some(x) = pending.pop() {
                let sided = match self.hit(x) {
                    Some(c) => matches!(
                        self.role(c),
                        Some(ColumnRole::Balance {
                            side: Some(_),
                            other: Some(_),
                            ..
                        })
                    ),
                    None => {
                        pending.extend(super::from_tir::totals::kids(x));
                        false
                    }
                };
                if sided && !plain {
                    return Err(EXPRESSION);
                }
            }
        }
        for (debit, role) in self.roles.iter().enumerate() {
            let Some(ColumnRole::Balance {
                side: Some(Side::Dr),
                other: Some(credit),
                ..
            }) = role
            else {
                continue;
            };
            let credit = usize::from(*credit);
            if targets.contains(&debit) && targets.contains(&credit) {
                self.plan.nets.push(NetPair {
                    debit,
                    credit,
                    kind: NetKind::Both,
                });
            }
        }
        if self.plan.nets.is_empty() {
            return Ok(());
        }
        let kind = self.net_kind()?;
        for net in &mut self.plan.nets {
            net.kind = kind;
        }
        Ok(())
    }

    fn plain(&self, e: &TExpr, target: usize) -> bool {
        matches!(&e.kind, TKind::Agg { arg: Some(a), .. } if self.hit(a) == Some(target))
    }

    fn difference(&self, e: &TExpr) -> bool {
        let TKind::Arith { first, steps } = &e.kind else {
            return false;
        };
        let [step] = steps.as_slice() else {
            return false;
        };
        let sum = |e: &TExpr| match &e.kind {
            TKind::Agg {
                f: Func::Sum,
                distinct: false,
                arg: Some(a),
                nested: false,
            } => self.hit(a),
            _ => None,
        };
        let (Some(a), Some(b)) = (sum(first), sum(&step.rhs)) else {
            return false;
        };
        step.op == query_syntax::ast::BinOp::Sub
            && matches!(self.role(a), Some(ColumnRole::Balance { other: Some(o), .. }) if usize::from(o) == b)
    }

    fn net_kind(&mut self) -> Result<NetKind, Refused> {
        let Some(source) = netted(self.first, &self.roles, &self.sources) else {
            return if self.single {
                Ok(NetKind::Both)
            } else {
                Err(UNION_KIND)
            };
        };
        let points = self.totals.points.iter().filter_map(|p| match p {
            ControlPoint::Field(f) => Some(&f.expr),
            ControlPoint::Overall => None,
        });
        let others: Vec<&TExpr> = (self.query.order.iter().map(|k| &k.expr))
            .chain(points)
            .collect();
        let kind = self.sources.account_kind(self.first, &others, source)?;
        let kind = match kind {
            AccountKind::Column(kind) => kind,
            AccountKind::Condition if self.single => return Ok(NetKind::Condition),
            AccountKind::Condition | AccountKind::Both => return Ok(NetKind::Both),
        };
        let account = |e: &TExpr| {
            matches!(&e.kind, TKind::Field { level: 0, source: s, col, derefs }
            if *s == source && derefs.is_empty() && self.sources.role(*s, *col) == Some(ColumnRole::Account))
        };
        let point = self.account_point(source);
        let selected = self.first.items.iter().any(|i| account(&i.expr));
        if point.is_none() && (selected || !self.single) {
            return Ok(NetKind::Both);
        }
        self.grouped.push(kind.clone());
        let debit = self
            .plan
            .nets
            .first()
            .map_or(Hidden::Single, |n| Hidden::Kind(n.debit));
        let kind = self.hide(kind, debit);
        Ok(match point {
            Some(point) => NetKind::Point { kind, point },
            None => NetKind::First(kind),
        })
    }

    fn account_point(&self, source: u16) -> Option<usize> {
        self.totals.points.iter().position(|p| {
            let ControlPoint::Field(f) = p else {
                return false;
            };
            let e = tir::totals_point_column(f, &self.first.items)
                .and_then(|c| self.first.items.get(c))
                .map_or(&f.expr, |i| &i.expr);
            matches!(&e.kind, TKind::Field { level: 0, source: s, col, derefs }
                if *s == source && derefs.is_empty() && self.sources.role(*s, *col) == Some(ColumnRole::Account))
        })
    }

    fn periods(&mut self, ends: &[Read]) -> Result<(), Refused> {
        let mut found: Vec<(u8, Place)> = Vec::new();
        for (c, role) in self.roles.iter().enumerate() {
            if let Some(ColumnRole::Period(n)) = role {
                found.push((*n, Place::Item(c)));
            }
        }
        let mut seen: Vec<TExpr> = Vec::new();
        if self.single {
            for (i, p) in self.totals.points.iter().enumerate() {
                if let ControlPoint::Field(f) = p
                    && tir::totals_point_column(f, &self.first.items).is_none()
                    && let Some(n) = self.sources.reads(&f.expr).period()
                {
                    seen.push(f.expr.clone());
                    found.push((n, Place::Point(i)));
                }
            }
            for key in &self.query.order {
                if key.col.is_none()
                    && let Some(n) = self.sources.reads(&key.expr).period()
                    && !(self.first.items.iter().map(|i| &i.expr).chain(&seen))
                        .any(|e| same(e, &key.expr))
                {
                    seen.push(key.expr.clone());
                    let place = self.hide(key.expr.clone(), Hidden::Single);
                    found.push((n, place));
                }
            }
        }
        let mut sources: Vec<u16> = ends.iter().map(|r| r.source).collect();
        sources.sort_unstable();
        sources.dedup();
        let split: Vec<_> = (sources.into_iter())
            .flat_map(|s| self.sources.periods(s))
            .collect();
        for (n, e) in split {
            if !(self.first.items.iter().map(|i| &i.expr).chain(&seen)).any(|x| same(x, &e)) {
                self.grouped.push(e.clone());
                let place = self.hide(e, Hidden::Period(n));
                found.push((n, place));
            }
        }
        let raw = |place: &Place| match place {
            Place::Item(c) => (self.first.items.get(*c)).is_none_or(|i| {
                let mut e = &i.expr;
                while let TKind::Agg { arg: Some(x), .. } | TKind::Cast { e: x, .. } = &e.kind {
                    e = x;
                }
                matches!(e.kind, TKind::Field { .. })
            }),
            Place::Hidden(_) | Place::Point(_) => true,
        };
        let mut placed: Vec<_> = (found.into_iter().enumerate())
            .map(|(at, (n, place))| match raw(&place) {
                true => ((std::cmp::Reverse(n), true, at), (n, place)),
                false => ((std::cmp::Reverse(n), false, usize::MAX - at), (n, place)),
            })
            .collect();
        placed.sort_by_key(|(key, _)| *key);
        let found = placed.into_iter().map(|(_, x)| x);
        self.plan.periods.extend(found.map(|(_, p)| p));
        Ok(())
    }
}

fn comparable(e: &TExpr) -> bool {
    let presentation = matches!(
        &e.kind,
        TKind::Func {
            f: Func::Presentation | Func::RefPresentation,
            ..
        }
    );
    presentation || !e.ty.has_unlimited_string()
}

pub(crate) fn skipped_nulls(query: &Query, schema: &QuerySchema) -> Vec<bool> {
    let (Some(totals), Some(first)) = (&query.totals, query.parts.first()) else {
        return Vec::new();
    };
    let sources: Vec<_> = (query.parts.iter())
        .map(|part| (part, SourceRoles::of(part, schema)))
        .collect();
    let column = |c: usize| {
        sources.iter().any(|(part, sources)| {
            let item = part.items.get(c);
            item.is_some_and(|item| item.nested.is_none() && sources.ext_dimension(&item.expr))
        })
    };
    (totals.points.iter())
        .map(|point| match point {
            ControlPoint::Overall => false,
            ControlPoint::Field(f) => match tir::totals_point_column(f, &first.items) {
                Some(c) => column(c),
                None => sources
                    .first()
                    .is_some_and(|(_, s)| s.ext_dimension(&f.expr)),
            },
        })
        .collect()
}
