use super::dec::{ArithDec, Dec, MAX_DIGITS, dec_of, dec_op_k, opd_of};
use super::deref::{Sf, plan_expr};
use super::layout::{R, Row, fatal, internal, later, p16};
use super::rel::Lower;
use super::{HierSeeds, Kinds, PExpr, RelL, SizeKind};
use crate::bind::{PBound, fold_chain};
use crate::ir::{ColSel, Expr, ExprKind, Rel, SrcId, SrcKind};
use crate::types::QType;
use crate::value::QValue;
use query_syntax::Func;
use query_syntax::ast::{BinOp, CmpOp};
use std::sync::Arc;

fn has_type(e: &Expr) -> bool {
    e.ty.others.contains(&crate::Other::Type)
}

fn hier_null(seeds: &HierSeeds, refs: &[u32]) -> bool {
    let compared = |v: &QValue| !matches!(v, QValue::Ref { table, .. } if !refs.contains(table));
    match seeds {
        HierSeeds::Rel(_) => false,
        HierSeeds::Values(values) => values.iter().any(|x| match x {
            PExpr::Lit(v) => compared(v),
            PExpr::Set(set) => set.values.iter().any(compared),
            _ => false,
        }),
    }
}

fn column_types(q: &Rel) -> Option<Vec<&QType>> {
    let mut types = Vec::new();
    let mut pending = vec![q];
    while let Some(rel) = pending.pop() {
        match rel {
            Rel::Project { exprs, .. } => types.push(&exprs.first()?.ty),
            Rel::Distinct(input)
            | Rel::Sort { input, .. }
            | Rel::Top { input, .. }
            | Rel::Hierarchy { input, .. } => pending.push(input),
            Rel::Union { parts, .. } => pending.extend(parts),
            _ => return None,
        }
    }
    Some(types)
}

fn foreign(l: &[Expr], q: &Rel) -> bool {
    let known = |ty: &QType| (l.iter()).any(|x| x.ty.refs.iter().any(|r| ty.refs.contains(r)));
    l.iter().any(|x| x.ty.null)
        && column_types(q).is_none_or(|types| {
            types.iter().any(|t| !t.refs.is_empty()) && !types.iter().any(|t| known(t))
        })
}

fn moment_date(op: CmpOp, moment: &PExpr, with: &PExpr) -> Option<PExpr> {
    let (PExpr::PointInTime { date, .. }, PExpr::Lit(QValue::PointInTime(m))) = (moment, with)
    else {
        return None;
    };
    let op = match op {
        CmpOp::Lt | CmpOp::Le => CmpOp::Le,
        CmpOp::Gt | CmpOp::Ge => CmpOp::Ge,
        CmpOp::Eq => CmpOp::Eq,
        CmpOp::Ne => return None,
    };
    let bound = PExpr::Lit(QValue::Date(m.date));
    Some(PExpr::Compare(op, date.clone(), Box::new(bound)))
}

fn stored(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::Col { .. }
            | ExprKind::KeyRef(_)
            | ExprKind::LocalKey { .. }
            | ExprKind::OuterKey { .. }
    )
}

fn kinds(op: CmpOp, l: &Expr, r: &Expr) -> R<Kinds> {
    if !(stored(l) && stored(r)) {
        return Ok(Kinds::None);
    }
    let unclear = |e: &Expr| e.ty.nulls.branch && e.ty.nulls.bare;
    if matches!(op, CmpOp::Eq | CmpOp::Ne) && (unclear(l) || unclear(r)) {
        return later(
            "сравнение с моментом времени значения NULL, которое записано в ВЫБОР или получено от ненайденной строки",
            "Q4",
        );
    }
    Ok(Kinds::Stored {
        left_null: l.ty.nulls.branch,
        right_null: r.ty.nulls.branch,
    })
}

fn moment_compare(op: CmpOp, a: PExpr, b: PExpr) -> PExpr {
    let mirrored = match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
        CmpOp::Eq | CmpOp::Ne => op,
    };
    let date = moment_date(op, &a, &b).or_else(|| moment_date(mirrored, &b, &a));
    let whole = PExpr::Compare(op, Box::new(a), Box::new(b));
    match date {
        Some(date) => PExpr::And(vec![date, whole]),
        None => whole,
    }
}

pub(super) fn one_plain_value(l: &[Expr], q: &Rel) -> bool {
    let [left] = l else {
        return false;
    };
    let Some(types) = column_types(q) else {
        return false;
    };
    if left.ty.is_composite() || types.iter().any(|t| t.is_composite()) {
        return false;
    }
    matches!(q, Rel::Union { all, .. } if all.contains(&false)) || one_kind(&types)
}

fn one_kind(types: &[&QType]) -> bool {
    let kind = |t: &QType| {
        (
            t.is_undefined(),
            t.boolean,
            t.number.is_some(),
            t.string.is_some(),
            t.date.is_some(),
            !t.refs.is_empty(),
            !t.others.is_empty(),
        )
    };
    let mut kinds = types
        .iter()
        .filter(|t| !t.null || t.atom_count() > 0)
        .map(|t| kind(t));
    kinds
        .next()
        .is_none_or(|first| kinds.all(|other| other == first))
}

impl Lower<'_> {
    fn boxed(&mut self, e: &Expr, row: &mut Row) -> R<Box<PExpr>> {
        Ok(Box::new(self.expr(e, row)?))
    }

    pub(super) fn exprs(&mut self, v: &[Expr], row: &mut Row) -> R<Vec<PExpr>> {
        let mut out = Vec::with_capacity(v.len());
        for e in v {
            out.push(self.expr(e, row)?);
        }
        Ok(out)
    }

    pub(super) fn rhs_item(&mut self, e: &Expr, single: bool, row: &mut Row) -> R<PExpr> {
        if let ExprKind::Param(i) = &e.kind {
            match self.b.params.get(usize::from(*i)) {
                Some(PBound::Set(s)) => return Ok(PExpr::Set(s.clone())),
                Some(PBound::Rows(r)) if single || r.width == 1 => {
                    let opaque = |x: &Vec<QValue>| matches!(x.first(), Some(QValue::Storage(_)));
                    if r.width > 1 && r.rows.iter().any(opaque) {
                        return later("В (таблица с непростым значением в первой колонке)", "Q3");
                    }
                    let values: Vec<QValue> =
                        r.rows.iter().filter_map(|x| x.first()).cloned().collect();
                    let nulls = !values.is_empty() && values.iter().all(|v| *v == QValue::Null);
                    if r.width > 1 && nulls {
                        return later("В (таблица с одними NULL в первой колонке)", "Q3");
                    }
                    return Ok(PExpr::Set(Arc::new(crate::ValueSet { values })));
                }
                _ => {}
            }
        }
        self.expr(e, row)
    }

    fn ref_numbers(&self, l: &[Expr]) -> Vec<u32> {
        (l.iter().flat_map(|x| x.ty.refs.iter()))
            .filter_map(|atom| self.storage.ref_number(*atom))
            .collect()
    }

    fn of_left(&self, closure: RelL, l: &[Expr]) -> RelL {
        if l.iter().any(|x| x.ty.atom_count() != x.ty.refs.len()) {
            return closure;
        }
        let refs = self.ref_numbers(l).into_iter().map(|number| PExpr::Refs {
            l: Box::new(PExpr::Col(0)),
            number,
        });
        RelL::Filter {
            input: Box::new(closure),
            pred: PExpr::Or(refs.collect()),
        }
    }

    pub(super) fn hier_values(&mut self, rhs: &[Expr], row: &mut Row) -> R<HierSeeds> {
        let mut seeds = Vec::with_capacity(rhs.len());
        for x in rhs {
            let p = self.rhs_item(x, true, row)?;
            if !matches!(p, PExpr::Lit(_) | PExpr::Set(_)) {
                return later("В ИЕРАРХИИ (выражение вместо параметра или значения)", "Q3");
            }
            seeds.push(p);
        }
        Ok(HierSeeds::Values(seeds))
    }

    fn tuple_rows(&self, e: &Expr, k: usize) -> R<Option<Vec<PExpr>>> {
        let ExprKind::Param(i) = &e.kind else {
            return Ok(None);
        };
        let Some(PBound::Rows(r)) = self.b.params.get(usize::from(*i)) else {
            return Ok(None);
        };
        if r.width != k {
            return fatal("таблица значений в В (..) не по ширине кортежа");
        }
        let mut out = Vec::new();
        for x in &r.rows {
            if x.contains(&QValue::Null) {
                continue;
            }
            out.extend(x.iter().cloned().map(PExpr::Lit));
        }
        Ok(Some(out))
    }

    pub(super) fn expr(&mut self, e: &Expr, row: &mut Row) -> R<PExpr> {
        let decides = std::mem::take(&mut self.decides);
        if !matches!(
            e.kind,
            ExprKind::Neg(_) | ExprKind::Not(_) | ExprKind::Compare(..)
        ) {
            return self.expr_node(e, decides, row);
        }
        let mut spine = vec![e];
        let mut cur = e;
        while let ExprKind::Neg(x) | ExprKind::Not(x) | ExprKind::Compare(_, x, _) = &cur.kind {
            spine.push(x);
            cur = x;
        }
        let innermost = spine.pop().unwrap_or(e);
        let mut acc = self.expr_node(innermost, false, row)?;
        for node in spine.iter().rev() {
            acc = match &node.kind {
                ExprKind::Neg(_) => {
                    let x = Box::new(acc);
                    match &*x {
                        PExpr::Lit(v) => match crate::fold::neg(v) {
                            Some(n) => PExpr::Lit(n),
                            None => PExpr::Neg(x),
                        },
                        _ => PExpr::Neg(x),
                    }
                }
                ExprKind::Not(_) => PExpr::Not(Box::new(acc)),
                ExprKind::Compare(op, a, b) => {
                    let b_l = self.boxed(b, row)?;
                    let ordered = !matches!(op, CmpOp::Eq | CmpOp::Ne);
                    if a.ty.kept_moment() && b.ty.kept_moment() {
                        PExpr::CompareKept(*op, kinds(*op, a, b)?, Box::new(acc), b_l)
                    } else if ordered && (has_type(a) || has_type(b)) {
                        PExpr::Compare(
                            *op,
                            Box::new(self.type_order(acc)),
                            Box::new(self.type_order(*b_l)),
                        )
                    } else {
                        moment_compare(*op, acc, *b_l)
                    }
                }
                _ => return internal("a spine node is neither a unary operator nor a comparison"),
            };
        }
        Ok(acc)
    }

    pub(super) fn sort_key(&mut self, e: &Expr, row: &mut Row) -> R<PExpr> {
        let x = self.expr(e, row)?;
        Ok(if has_type(e) { self.type_order(x) } else { x })
    }

    fn type_order(&self, x: PExpr) -> PExpr {
        PExpr::TypeOrder {
            x: Box::new(x),
            numbers: std::sync::Arc::new(self.storage.type_numbers()),
        }
    }

    pub(super) fn condition(&mut self, e: &Expr, row: &mut Row) -> R<PExpr> {
        self.decides = true;
        self.expr(e, row)
    }

    fn conditions(&mut self, v: &[Expr], decides: bool, row: &mut Row) -> R<Vec<PExpr>> {
        let mut out = Vec::with_capacity(v.len());
        for e in v {
            self.decides = decides;
            out.push(self.expr(e, row)?);
        }
        Ok(out)
    }

    fn expr_node(&mut self, e: &Expr, decides: bool, row: &mut Row) -> R<PExpr> {
        Ok(match &e.kind {
            ExprKind::Lit(v) => PExpr::Lit(v.clone()),
            ExprKind::Param(i) => match self.b.params.get(usize::from(*i)) {
                Some(PBound::Value(v)) => PExpr::Lit(v.clone()),
                Some(PBound::Set(_) | PBound::Rows(_)) => {
                    return fatal("параметр-массив вне В (..)");
                }
                None => return internal("a parameter slot is not bound"),
            },
            ExprKind::Value(i) => match self.b.values.get(usize::from(*i)) {
                Some(v) => PExpr::Lit(v.clone()),
                None => return internal("a ЗНАЧЕНИЕ slot is not bound"),
            },
            ExprKind::Col { src, col } => self.col(*src, *col, row)?,
            ExprKind::Deref { base, steps } => self.deref_chain(row, base, steps)?,
            ExprKind::KeyRef(i) | ExprKind::LocalKey { key: i, .. } => {
                if row.keys.is_none() {
                    return internal("a group key outside the rows of an aggregate");
                }
                PExpr::Col(*i)
            }
            ExprKind::AggRef(i) => match row.keys {
                Some(n) => PExpr::Col(p16(n as i64 + i64::from(*i))?),
                None => return internal("an aggregate outside the rows of an aggregate"),
            },
            ExprKind::Out(i) => PExpr::Col(*i),
            ExprKind::Neg(_) | ExprKind::Not(_) | ExprKind::Compare(..) => {
                return internal("a unary operator or a comparison outside the spine walk");
            }
            ExprKind::Arith {
                first: first_ir,
                steps,
            } => {
                let first = self.boxed(first_ir, row)?;
                let mut out = Vec::with_capacity(steps.len());
                for (op, rhs, ty) in steps {
                    out.push((*op, self.expr(rhs, row)?, ty.clone()));
                }
                match fold_lits(&first, &out)? {
                    Some(v) => PExpr::Lit(v),
                    None => {
                        let first_dec = self.dec_of_expr(first_ir, &first);
                        let mut acc = first_dec;
                        let mut lk = opd_of(first_ir);
                        let mut decs = Vec::with_capacity(out.len());
                        for ((op, rhs, _), (_, rhs_ir, _)) in out.iter().zip(steps) {
                            let rhs = self.dec_of_expr(rhs_ir, rhs);
                            let rk = opd_of(rhs_ir);
                            acc = dec_op_k(*op, acc, lk, rhs, rk);
                            decs.push(ArithDec {
                                rhs,
                                out: acc,
                                lk,
                                rk,
                            });
                            lk = lk.join(rk);
                        }
                        PExpr::Arith {
                            first,
                            first_dec,
                            steps: out,
                            decs,
                        }
                    }
                }
            }
            ExprKind::And(v) => PExpr::And(self.conditions(v, decides, row)?),
            ExprKind::Or(v) => PExpr::Or(self.conditions(v, decides, row)?),
            ExprKind::InList {
                l,
                not,
                hierarchy,
                rhs,
            } => {
                if *hierarchy {
                    let tables = self.hier_tables(l);
                    if !tables.is_empty() {
                        let nullable = l.iter().any(|x| x.ty.null);
                        let refs = self.ref_numbers(l);
                        let seeds = self.hier_values(rhs, row)?;
                        let unknown = nullable && hier_null(&seeds, &refs);
                        let closure = self.of_left(self.closure(tables, seeds), l);
                        let l = self.exprs(l, row)?;
                        let null = unknown.then(|| l.first().cloned()).flatten();
                        self.added += 1;
                        let found = PExpr::InQuery {
                            l,
                            not: *not,
                            q: Arc::new(closure),
                            correlated: false,
                        };
                        let Some(l) = null else {
                            return Ok(found);
                        };
                        let is_null = PExpr::IsNull {
                            l: Box::new(l),
                            not: false,
                        };
                        return Ok(PExpr::Case {
                            operand: None,
                            whens: vec![(is_null, PExpr::Lit(QValue::Null))],
                            else_: Some(Box::new(found)),
                        });
                    }
                }
                let k = l.len();
                let number = l.iter().any(|x| x.ty.number.is_some());
                let nullable = l.iter().any(|x| x.ty.null);
                let of = l.iter().find_map(|x| match x.ty.others.as_slice() {
                    [crate::Other::SysEnum(of)] if x.ty.atom_count() == 1 => Some(Some(*of)),
                    others => (others.iter())
                        .any(|o| matches!(o, crate::Other::SysEnum(_)))
                        .then_some(None),
                });
                let l = self.exprs(l, row)?;
                let mut items = Vec::with_capacity(rhs.len());
                if let ([x], true) = (rhs.as_slice(), k > 1)
                    && let Some(rows) = self.tuple_rows(x, k)?
                {
                    let exists = PExpr::Case {
                        operand: None,
                        whens: vec![(
                            PExpr::InList {
                                l,
                                not: false,
                                rhs: rows,
                            },
                            PExpr::Lit(QValue::Bool(true)),
                        )],
                        else_: Some(Box::new(PExpr::Lit(QValue::Bool(false)))),
                    };
                    return Ok(if *not {
                        PExpr::Not(Box::new(exists))
                    } else {
                        exists
                    });
                } else {
                    let any = |x: &PExpr, bad: &dyn Fn(&QValue) -> bool| match x {
                        PExpr::Set(s) => s.values.iter().any(bad),
                        _ => false,
                    };
                    let foreign = |v: &QValue| match v {
                        QValue::Null => false,
                        QValue::SysEnum(t, _) => of.flatten() != Some(*t),
                        _ => true,
                    };
                    for x in rhs {
                        let item = self.rhs_item(x, k == 1, row)?;
                        if number && any(&item, &|v| matches!(v, QValue::SysEnum(..))) {
                            return later(
                                "В (список с перечислением платформы) при числе слева",
                                "Q3",
                            );
                        }
                        let nulls = matches!(&item, PExpr::Set(s)
                            if !s.values.is_empty() && s.values.iter().all(|v| *v == QValue::Null));
                        if of.is_some() && nullable && nulls && (*not || !decides) {
                            return later(
                                "НЕ … В (список из одних NULL) при перечислении платформы слева",
                                "Q3",
                            );
                        }
                        if of.is_some() && any(&item, &foreign) {
                            return later(
                                "В (таблица разных значений) при перечислении платформы слева",
                                "Q3",
                            );
                        }
                        items.push(item);
                    }
                }
                PExpr::InList {
                    l,
                    not: *not,
                    rhs: items,
                }
            }
            ExprKind::InQuery {
                l,
                not,
                hierarchy,
                q,
            } => {
                let tables = match hierarchy {
                    true => self.hier_tables(l),
                    false => Vec::new(),
                };
                if !tables.is_empty() && foreign(l, q) {
                    return later(
                        "В ИЕРАРХИИ (подзапрос ссылок другого вида при NULL слева)",
                        "Q3",
                    );
                }
                let left = l;
                let l = self.exprs(l, row)?;
                self.list_of_values = tables.is_empty() && one_plain_value(left, q);
                let (mut q, correlated) = self.expr_query(q, true)?;
                if !tables.is_empty() {
                    let seeds = HierSeeds::Rel(Box::new(q));
                    q = self.of_left(self.closure(tables, seeds), left);
                }
                self.added += 1;
                PExpr::InQuery {
                    l,
                    not: *not,
                    q: Arc::new(q),
                    correlated,
                }
            }
            ExprKind::SectionAgg { f, owner, rel } => {
                let owner = self.boxed(owner, row)?;
                let (q, _) = self.expr_query(rel, false)?;
                self.added += 1;
                PExpr::SectionAgg {
                    owner,
                    rel: Arc::new(q),
                    empty: if *f == Func::Count {
                        QValue::Number(bsl_prim::Number::from_i64(0))
                    } else {
                        QValue::Null
                    },
                }
            }
            ExprKind::OuterKey { src, key, .. } => self.outer_key(*src, *key)?,
            ExprKind::Between { l, not, lo, hi } if has_type(l) || has_type(lo) || has_type(hi) => {
                let [l, lo, hi] = [self.expr(l, row)?, self.expr(lo, row)?, self.expr(hi, row)?]
                    .map(|x| Box::new(self.type_order(x)));
                PExpr::Between {
                    l,
                    not: *not,
                    lo,
                    hi,
                }
            }
            ExprKind::Between { l, not, lo, hi }
                if l.ty.kept_moment() && (lo.ty.kept_moment() || hi.ty.kept_moment()) =>
            {
                let bound = |op, x: &Expr, value: PExpr, end: PExpr| {
                    let (value, end) = (Box::new(value), Box::new(end));
                    Ok(match x.ty.kept_moment() {
                        true => PExpr::CompareKept(op, kinds(op, l, x)?, value, end),
                        false => PExpr::Compare(op, value, end),
                    })
                };
                let value = self.expr(l, row)?;
                let (from, to) = (self.expr(lo, row)?, self.expr(hi, row)?);
                let both = PExpr::And(vec![
                    bound(CmpOp::Ge, lo, value.clone(), from)?,
                    bound(CmpOp::Le, hi, value, to)?,
                ]);
                match not {
                    true => PExpr::Not(Box::new(both)),
                    false => both,
                }
            }
            ExprKind::Between { l, not, lo, hi } => {
                let between = PExpr::Between {
                    l: self.boxed(l, row)?,
                    not: *not,
                    lo: self.boxed(lo, row)?,
                    hi: self.boxed(hi, row)?,
                };
                match &between {
                    PExpr::Between {
                        l,
                        not: false,
                        lo,
                        hi,
                        ..
                    } => {
                        let dates: Vec<_> = moment_date(CmpOp::Ge, l, lo)
                            .into_iter()
                            .chain(moment_date(CmpOp::Le, l, hi))
                            .collect();
                        match dates.is_empty() {
                            true => between,
                            false => PExpr::And(dates.into_iter().chain([between]).collect()),
                        }
                    }
                    _ => between,
                }
            }
            ExprKind::IsNull { l, not } => PExpr::IsNull {
                l: self.boxed(l, row)?,
                not: *not,
            },
            ExprKind::Refs { l, table } => {
                let number = self
                    .schema
                    .table(*table)
                    .reference
                    .and_then(|r| self.storage.ref_number(r));
                let Some(number) = number else {
                    return fatal(format!(
                        "ССЫЛКА {}: у таблицы нет номера ссылки в хранении",
                        self.schema.table(*table).name_ru
                    ));
                };
                PExpr::Refs {
                    l: self.boxed(l, row)?,
                    number,
                }
            }
            ExprKind::Like { l, not, pat, esc } => PExpr::Like {
                l: self.boxed(l, row)?,
                not: *not,
                pat: self.boxed(pat, row)?,
                esc: *esc,
            },
            ExprKind::Case {
                operand,
                whens,
                else_,
            } => {
                if operand.as_ref().is_some_and(|o| o.ty.kept_moment()) {
                    return super::layout::later(
                        "ВЫБОР … КОГДА по значению даты или момента",
                        "Q4",
                    );
                }
                let operand = match operand {
                    Some(o) => Some(self.boxed(o, row)?),
                    None => None,
                };
                let mut out = Vec::with_capacity(whens.len());
                for (c, r) in whens {
                    self.decides = operand.is_none();
                    out.push((self.expr(c, row)?, self.expr(r, row)?));
                }
                let else_ = match else_ {
                    Some(x) => Some(self.boxed(x, row)?),
                    None => None,
                };
                PExpr::Case {
                    operand,
                    whens: out,
                    else_,
                }
            }
            ExprKind::Cast { x, to, num } => PExpr::Cast {
                load: matches!(&x.kind, ExprKind::Col { src, .. } if self.param_srcs.contains(src)),
                x: self.boxed(x, row)?,
                to: to.clone(),
                num: *num,
                ref_tables: to
                    .refs
                    .iter()
                    .filter_map(|r| self.storage.ref_number(*r))
                    .collect(),
            },
            ExprKind::Func {
                f: Func::ValueType,
                args,
            } if matches!(args.as_slice(), [_]) => {
                let Some(a) = args.first() else {
                    return internal("ТИПЗНАЧЕНИЯ without an argument");
                };
                PExpr::TypeOf {
                    x: self.boxed(a, row)?,
                    refs: self.storage.ref_atoms(),
                    route_points: self.storage.route_point_refs(),
                }
            }
            ExprKind::Func {
                f: Func::StoredDataSize,
                args,
            } if matches!(args.as_slice(), [_]) => {
                let Some(a) = args.first() else {
                    return internal("РАЗМЕРХРАНИМЫХДАННЫХ without an argument");
                };
                let t = &a.ty;
                let atoms = usize::from(t.boolean)
                    + usize::from(t.number.is_some())
                    + usize::from(t.string.is_some())
                    + usize::from(t.date.is_some())
                    + t.refs.len()
                    + t.others.len();
                let kind = if atoms > 1 {
                    SizeKind::Composite
                } else if t.number.is_some() {
                    SizeKind::Fixed(40)
                } else if t.date.is_some() {
                    SizeKind::Fixed(8)
                } else if t.boolean {
                    SizeKind::Fixed(1)
                } else if let Some(q) = t.string {
                    if q.fixed {
                        SizeKind::Fixed(2 * q.len)
                    } else {
                        SizeKind::VarString
                    }
                } else {
                    SizeKind::Fixed(16)
                };
                PExpr::StoredSize {
                    x: self.boxed(a, row)?,
                    kind,
                }
            }
            ExprKind::Func { f, args } => {
                let p = self.exprs(args, row)?;
                let arg_dec = match (args.first(), p.first()) {
                    (Some(a), Some(x)) => self.dec_of_expr(a, x),
                    _ => Dec::UNKNOWN,
                };
                let ty = match (f, args.first()) {
                    (Func::Presentation | Func::RefPresentation, Some(a)) => {
                        let mut ty = a.ty.clone();
                        ty.mixed = !self.schema.references_alone(&ty);
                        ty
                    }
                    _ => e.ty.clone(),
                };
                PExpr::Func {
                    f: *f,
                    args: p,
                    ty,
                    arg_dec,
                }
            }
            ExprKind::Unit(k) => PExpr::Unit(*k),
        })
    }

    fn col(&mut self, src: SrcId, col: ColSel, row: &Row) -> R<PExpr> {
        let lvl = self
            .src_level
            .get(src.0 as usize)
            .copied()
            .unwrap_or(u32::MAX);
        if lvl > self.level {
            return internal("a column of a source that is not lowered yet");
        }
        let depth = self.level - lvl;
        if depth == 0 && row.keys.is_some() {
            return internal("a source column above an aggregate");
        }
        let base = self.offs.offset(src);
        let outer = if depth == 0 {
            None
        } else {
            Some(self.note_outer(lvl)?)
        };
        let mk = |pos: i64| -> R<PExpr> {
            let col = p16(pos)?;
            Ok(match outer {
                None => PExpr::Col(col),
                Some(depth) => PExpr::Outer { depth, col },
            })
        };
        match col {
            ColSel::Column(i) => {
                let extra = self.slice_extra.get(&src).copied().unwrap_or(0) as i64;
                mk(base + extra + i64::from(i))
            }
            ColSel::Field(f)
                if matches!(
                    self.stmt.sources.get(src.0 as usize).map(|s| &s.kind),
                    Some(SrcKind::Virtual { .. })
                ) =>
            {
                let Some(SrcKind::Virtual { cols, .. }) =
                    self.stmt.sources.get(src.0 as usize).map(|s| &s.kind)
                else {
                    return internal("a virtual source");
                };
                let position = match self.vt_raw_cols.get(&src) {
                    Some(fields) => fields.iter().position(|c| *c == Some(f)),
                    None => match self.slice_cols.get(&src) {
                        Some(fields) => fields.iter().position(|c| *c == f),
                        None => cols.iter().position(|c| *c == Some(f)),
                    },
                };
                match position {
                    Some(i) => mk(base + i as i64),
                    None => internal("a field of a virtual table out of its layout"),
                }
            }
            ColSel::Field(f) => {
                let stmt = self.stmt;
                let Some(SrcKind::Table(qt)) = stmt.sources.get(src.0 as usize).map(|s| &s.kind)
                else {
                    return internal("a field of a source that is not a table");
                };
                let plan = self.plan(*qt, f)?;
                let idx = self.scan_idx.get(src.0 as usize);
                let mut at = |sf: Sf| -> R<PExpr> {
                    match idx.and_then(|m| m.get(&sf)) {
                        Some(i) => mk(base + i64::from(*i)),
                        None => internal("a column is not in the scan of its source"),
                    }
                };
                plan_expr(&plan, &mut at)
            }
        }
    }

    pub(super) fn area_of(&mut self, src: SrcId) -> R<Vec<(String, PExpr)>> {
        let seps = self.separators_of(src);
        if seps.is_empty() {
            return Ok(Vec::new());
        }
        let lvl = self
            .src_level
            .get(src.0 as usize)
            .copied()
            .unwrap_or(u32::MAX);
        if lvl > self.level {
            return Ok(Vec::new());
        }
        let depth = self.level - lvl;
        let base = self.offs.offset(src);
        let outer = if depth == 0 {
            None
        } else {
            Some(self.note_outer(lvl)?)
        };
        let mut out = Vec::with_capacity(seps.len());
        for sf in seps {
            let Some(i) = self.scan_idx.get(src.0 as usize).and_then(|m| m.get(&sf)) else {
                return Ok(Vec::new());
            };
            let col = p16(base + i64::from(*i))?;
            let name = self
                .map
                .try_table(sf.0)
                .and_then(|t| t.field(sf.1))
                .map(|f| f.md_name.clone())
                .unwrap_or_default();
            out.push((
                name,
                match outer {
                    None => PExpr::Col(col),
                    Some(depth) => PExpr::Outer { depth, col },
                },
            ));
        }
        Ok(out)
    }

    fn outer_key(&mut self, src: SrcId, key: u16) -> R<PExpr> {
        let lvl = self
            .src_level
            .get(src.0 as usize)
            .copied()
            .unwrap_or(u32::MAX);
        if lvl >= self.level {
            return internal("a key of an aggregate that is not an enclosing one");
        }
        let depth = self.note_outer(lvl)?;
        Ok(PExpr::Outer { depth, col: key })
    }

    fn note_outer(&mut self, target: u32) -> R<u16> {
        let mut lv = self.level;
        while lv > target {
            let Some(m) = self.min_ref.get_mut(lv as usize) else {
                return internal("a level without a record");
            };
            if *m <= target {
                break;
            }
            *m = target;
            lv -= 1;
        }
        match u16::try_from(self.level - target) {
            Ok(d) => Ok(d),
            Err(_) => fatal("слишком глубокая вложенность подзапросов"),
        }
    }
}

fn fold_lits(first: &PExpr, steps: &[(BinOp, PExpr, QType)]) -> R<Option<QValue>> {
    let PExpr::Lit(f) = first else {
        return Ok(None);
    };
    let mut rest = Vec::with_capacity(steps.len());
    for (op, x, _) in steps {
        let PExpr::Lit(v) = x else {
            return Ok(None);
        };
        rest.push((*op, v.clone()));
    }
    fold_chain(f.clone(), &rest)
}

pub(super) fn true_lit() -> PExpr {
    PExpr::Lit(QValue::Bool(true))
}

impl Lower<'_> {
    pub(super) fn dec_of_expr(&self, ir: &Expr, p: &PExpr) -> Dec {
        match p {
            PExpr::Lit(QValue::Number(n)) => dec_of(&ir.ty, Some(n)),
            PExpr::Lit(_) => Dec::UNKNOWN,
            PExpr::Cast { num: Some(q), .. } if q.digits > 0 => Dec {
                p: q.digits.min(MAX_DIGITS),
                s: q.scale.min(q.digits).min(MAX_DIGITS),
            },
            PExpr::Neg(x) => match &ir.kind {
                ExprKind::Neg(ix) => self.dec_of_expr(ix, x),
                _ => Dec::UNKNOWN,
            },
            PExpr::Arith {
                first_dec, decs, ..
            } => decs.last().map_or(*first_dec, |d| d.out),
            _ => match &ir.kind {
                ExprKind::AggRef(i) => self
                    .agg_decs
                    .get(usize::from(*i))
                    .copied()
                    .unwrap_or(Dec::UNKNOWN),
                ExprKind::Col {
                    src,
                    col: ColSel::Column(i),
                } => self
                    .temp_stored(*src, *i)
                    .unwrap_or_else(|| dec_of(&ir.ty, None)),
                _ => dec_of(&ir.ty, None),
            },
        }
    }

    fn temp_stored(&self, src: SrcId, i: u16) -> Option<Dec> {
        let Some(SrcKind::Temp { stored, .. }) =
            self.stmt.sources.get(src.0 as usize).map(|s| &s.kind)
        else {
            return None;
        };
        let q = stored.get(usize::from(i))?.as_ref()?;
        Some(Dec {
            p: q.digits.min(MAX_DIGITS),
            s: q.scale.min(q.digits).min(MAX_DIGITS),
        })
    }
}
