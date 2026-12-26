use std::collections::{BTreeSet, HashMap};

use super::implicit_tabular::ImplicitSectionKey;
use super::{
    BuildError, ColSel, Expr, ExprKind, NestedOuter, NestedRows, NestedS, Rel, SortKey, SourceS,
    SrcId, SrcKind, StmtS, visit_expr_in_place,
};
use crate::schema::{QTableId, QuerySchema};
use crate::types::QType;
use crate::value::QValue;
use query_syntax::ast::{CmpOp, JoinKind};

const ONE_ROW: u32 = 80314;

#[derive(Clone)]
struct Section {
    table: QTableId,
    reference: Expr,
    owner: Expr,
}

type Joined = HashMap<SrcId, ImplicitSectionKey>;

struct Pass<'s> {
    sources: &'s mut Vec<SourceS>,
    joined: &'s Joined,
    restriction: bool,
    one_row: bool,
    added: u32,
}

pub(crate) fn reads(e: &Expr, of: impl Fn(SrcId) -> bool) -> bool {
    let mut found = false;
    visit_expr_in_place(e, true, &mut |x| {
        found |= matches!(&x.kind, ExprKind::Col { src, .. } if of(*src));
    });
    found
}

fn later<T>(what: &'static str) -> Result<T, BuildError> {
    Err(BuildError::Later { what, stage: "Q3" })
}

pub(crate) enum Order {
    Section(SortKey),
    Column(usize, SortKey),
}

pub(crate) struct Given<'g> {
    pub joined: &'g Joined,
    pub order: Vec<Order>,
    pub nested_outer: bool,
    pub forwarded: Vec<u16>,
    pub restriction: bool,
}

pub(crate) fn resolve(
    stmt: &mut StmtS,
    given: Given<'_>,
    schema: &QuerySchema,
) -> Result<(), BuildError> {
    let Given {
        joined,
        order,
        nested_outer,
        forwarded,
        restriction,
    } = given;
    if joined.is_empty() && !nested_outer && order.is_empty() {
        return Ok(());
    }
    let mut root = std::mem::replace(&mut stmt.root, Rel::Empty);
    let mut nested = std::mem::take(&mut stmt.nested);
    let mut pass = Pass {
        sources: &mut stmt.sources,
        joined,
        restriction,
        one_row: schema.compatibility_code() >= ONE_ROW,
        added: 0,
    };
    pass.all_subqueries(&mut root)?;
    pass.nested(&mut root, &mut nested, order, &forwarded)?;
    if restriction && let Rel::Project { input, exprs } = &mut root {
        let mut sections = HashMap::new();
        pass.take(input, &mut sections)?;
        for e in exprs {
            pass.subqueries(e)?;
            let own = std::mem::replace(e, boolean(ExprKind::Lit(QValue::Null)));
            *e = pass.condition(own, &sections)?;
        }
    }
    pass.rel(&mut root)?;
    let added = pass.added;
    stmt.root = root;
    stmt.nested = nested;
    stmt.max_depth = stmt.max_depth.saturating_add(added.saturating_mul(4));
    let mut left = false;
    let mut look = |e: &Expr| {
        left |= matches!(&e.kind, ExprKind::Col { src, .. } if joined.contains_key(src));
    };
    super::visit_rel(&stmt.root, &mut look);
    for rows in stmt.nested.iter().filter_map(|n| n.rows.as_ref()) {
        super::visit_rel(&rows.scan, &mut look);
        (rows.exprs.iter()).for_each(|e| visit_expr_in_place(e, true, &mut look));
    }
    if left {
        return later("поле табличной части вне условия ГДЕ");
    }
    for src in joined.keys() {
        if let Some(s) = stmt.sources.get_mut(src.0 as usize) {
            s.kind = SrcKind::Subquery {
                columns: Vec::new(),
            };
        }
    }
    Ok(())
}

fn boolean(kind: ExprKind) -> Expr {
    Expr {
        kind,
        ty: QType::boolean(),
    }
}

fn conjuncts(e: Expr, of_section: &dyn Fn(&Expr) -> bool, out: &mut Vec<Expr>) {
    match e.kind {
        ExprKind::And(v) => v.into_iter().for_each(|x| conjuncts(x, of_section, out)),
        ExprKind::Between { not: false, .. } if of_section(&e) => {
            conjuncts(meaning(e), of_section, out);
        }
        _ => out.push(e),
    }
}

fn meaning(e: Expr) -> Expr {
    let negated = |kind| boolean(ExprKind::Not(Box::new(boolean(kind))));
    match e.kind {
        ExprKind::Between { l, not, lo, hi } => {
            let low = boolean(ExprKind::Compare(CmpOp::Ge, l.clone(), lo));
            let high = boolean(ExprKind::Compare(CmpOp::Le, l, hi));
            let both = ExprKind::And(vec![low, high]);
            match not {
                true => negated(both),
                false => boolean(both),
            }
        }
        ExprKind::InList {
            l,
            not: true,
            hierarchy,
            rhs,
        } => negated(ExprKind::InList {
            l,
            not: false,
            hierarchy,
            rhs,
        }),
        ExprKind::InQuery {
            l,
            not: true,
            hierarchy,
            q,
        } => negated(ExprKind::InQuery {
            l,
            not: false,
            hierarchy,
            q,
        }),
        ExprKind::Like {
            l,
            not: true,
            pat,
            esc,
        } => negated(ExprKind::Like {
            l,
            not: false,
            pat,
            esc,
        }),
        kind => Expr { kind, ty: e.ty },
    }
}

struct Arm<'r> {
    from: Rel,
    exprs: &'r mut Vec<Expr>,
    owner: Expr,
}

fn project(mut r: &mut Rel) -> &mut Rel {
    while let Rel::Sort { input, .. } | Rel::Top { input, .. } | Rel::Hierarchy { input, .. } = r {
        r = &mut **input;
    }
    r
}

fn subquery(r: &mut Rel, src: SrcId) -> Option<&mut Rel> {
    match r {
        Rel::Subquery { src: s, input } if *s == src => Some(input),
        Rel::Filter { input, .. } => subquery(input, src),
        Rel::Join { l, r, .. } => match subquery(l, src) {
            Some(found) => Some(found),
            None => subquery(r, src),
        },
        _ => None,
    }
}

impl Pass<'_> {
    fn nested(
        &mut self,
        root: &mut Rel,
        nested: &mut [NestedS],
        order: Vec<Order>,
        forwarded: &[u16],
    ) -> Result<(), BuildError> {
        let internal = |s: &str| BuildError::Internal(s.into());
        let owner = |exprs: &[Expr], at: u16| {
            (exprs.get(usize::from(at)).cloned())
                .ok_or_else(|| internal("a nested table without its column"))
        };
        let select = project(root);
        for n in nested {
            let Some(rows) = &mut n.rows else {
                continue;
            };
            let keys: Vec<&Order> = (order.iter())
                .filter(|k| !matches!(k, Order::Column(c, _) if *c != usize::from(n.col)))
                .collect();
            match &mut *select {
                Rel::Project { input, exprs } if forwarded.contains(&n.col) => {
                    let ExprKind::Col {
                        src,
                        col: ColSel::Column(at),
                    } = owner(exprs, n.col)?.kind
                    else {
                        return Err(internal("a nested table of no subquery"));
                    };
                    let Some(Rel::Project {
                        input: from,
                        exprs: inner,
                    }) = subquery(input, src).map(project)
                    else {
                        return Err(internal("a nested table without its subquery"));
                    };
                    let arm = Arm {
                        from: (**from).clone(),
                        owner: owner(inner, at)?,
                        exprs: &mut *inner,
                    };
                    self.choose(rows, vec![arm], &keys)?;
                    for column in rows.outer.iter_mut().flat_map(|o| &mut o.columns) {
                        let ty = owner(inner, *column)?.ty;
                        let hidden = Expr {
                            kind: ExprKind::Col {
                                src,
                                col: ColSel::Column(*column),
                            },
                            ty: ty.clone(),
                        };
                        if let Some(SrcKind::Subquery { columns }) =
                            self.sources.get_mut(src.0 as usize).map(|s| &mut s.kind)
                        {
                            columns.resize(columns.len().max(usize::from(*column) + 1), ty);
                        }
                        *column = u16::try_from(exprs.len())
                            .map_err(|_| internal("too many columns of a nested table"))?;
                        exprs.push(hidden);
                    }
                }
                Rel::Project { input, exprs } => {
                    let arm = Arm {
                        from: (**input).clone(),
                        owner: owner(exprs, n.col)?,
                        exprs,
                    };
                    self.choose(rows, vec![arm], &keys)?;
                }
                Rel::Union { parts, .. } => {
                    let mut arms = Vec::with_capacity(parts.len());
                    for part in parts {
                        let Rel::Project { input, exprs } = project(part) else {
                            return later("вложенная таблица с условием в ОБЪЕДИНИТЬ");
                        };
                        arms.push(Arm {
                            from: (**input).clone(),
                            owner: owner(exprs, n.col)?,
                            exprs,
                        });
                    }
                    self.choose(rows, arms, &keys)?;
                }
                _ => return later("вложенная таблица с условием над группировкой"),
            }
        }
        Ok(())
    }

    fn choose(
        &mut self,
        rows: &mut NestedRows,
        mut arms: Vec<Arm<'_>>,
        order: &[&Order],
    ) -> Result<(), BuildError> {
        let internal = |s: &str| BuildError::Internal(s.into());
        let Rel::Scan { src, table } = rows.scan else {
            return Err(internal("a nested table without its section"));
        };
        let many = arms.len() > 1;
        let id =
            SrcId(u32::try_from(self.sources.len()).map_err(|_| internal("too many sources"))?);
        self.sources.push(SourceS {
            all_fields: false,
            id,
            kind: SrcKind::Subquery {
                columns: Vec::new(),
            },
        });
        let number = |k: usize| Expr {
            kind: ExprKind::Lit(QValue::Number(bsl_prim::Number::from_u64(k as u64))),
            ty: QType::num(crate::types::NumQ {
                digits: 5,
                scale: 0,
                nonneg: true,
            }),
        };
        let mut hidden: Vec<(usize, Expr)> = Vec::new();
        let first = usize::from(many) + 1;
        let mut chosen = Vec::with_capacity(arms.len());
        let mut found = false;
        for (k, arm) in arms.iter_mut().enumerate() {
            let mut sections = HashMap::new();
            let pred = match &mut arm.from {
                Rel::Filter { input, pred } => {
                    self.take(input, &mut sections)?;
                    Some(&*pred)
                }
                other => {
                    self.take(other, &mut sections)?;
                    None
                }
            };
            let same = (sections.iter()).find(|(id, s)| {
                s.table == table
                    && s.owner.kind == arm.owner.kind
                    && (self.joined.get(id)).is_some_and(|k| k.through == rows.through)
            });
            let same = same.map(|(id, _)| *id);
            let anchor = |e: &mut Expr| {
                if let Some(from) = same {
                    move_source(e, from, src);
                }
            };
            if !many {
                for k in order {
                    let k = match k {
                        Order::Section(k) if self::reads(&k.expr, |s| Some(s) == same) => k,
                        Order::Column(_, k) => k,
                        Order::Section(_) => continue,
                    };
                    let mut key = k.expr.clone();
                    anchor(&mut key);
                    rows.exprs.push(key);
                    rows.order.push(k.desc);
                }
            }
            let pred = pred.filter(|p| !Self::reads(p, &sections).is_empty());
            let mut pred = match pred {
                Some(pred) => {
                    let mut e = self.row_queries(pred.clone(), &sections)?;
                    anchor(&mut e);
                    if let Some(id) = same {
                        sections.remove(&id);
                    }
                    let one_row = std::mem::replace(&mut self.one_row, false);
                    let e = self.condition(e, &sections);
                    self.one_row = one_row;
                    Some(e?)
                }
                None => None,
            };
            let mut read: Vec<&mut Expr> = pred.iter_mut().collect();
            if k == 0 {
                read.extend(rows.exprs.iter_mut());
            }
            let mut bound = BTreeSet::from([src]);
            read.iter().for_each(|e| bind(e, &mut bound));
            for e in read {
                each(e, &mut |x| {
                    let ExprKind::Col { src: s, .. } = &x.kind else {
                        return;
                    };
                    if bound.contains(s) {
                        return;
                    }
                    found = true;
                    let at = match x.kind == arm.owner.kind {
                        true => 0,
                        false => {
                            let at = (hidden.iter()).position(|(a, h)| *a == k && h.kind == x.kind);
                            first
                                + at.unwrap_or_else(|| {
                                    hidden.push((k, x.clone()));
                                    hidden.len() - 1
                                })
                        }
                    };
                    x.kind = ExprKind::Col {
                        src: id,
                        col: ColSel::Column(u16::try_from(at).unwrap_or(u16::MAX)),
                    };
                });
            }
            chosen.push(pred);
        }
        let outer_items = many && rows.exprs.iter().any(|e| self::reads(e, |s| s == id));
        if outer_items {
            return later("вложенная таблица с условием в ОБЪЕДИНИТЬ");
        }
        let filtered = chosen.iter().any(Option::is_some);
        if filtered {
            let pred = match many {
                false => chosen.pop().flatten(),
                true => {
                    let arm = Expr {
                        kind: ExprKind::Col {
                            src: id,
                            col: ColSel::Column(1),
                        },
                        ty: number(0).ty,
                    };
                    let of = |(k, pred): (usize, Option<Expr>)| {
                        let here = boolean(ExprKind::Compare(
                            CmpOp::Eq,
                            Box::new(arm.clone()),
                            Box::new(number(k)),
                        ));
                        boolean(ExprKind::And(std::iter::once(here).chain(pred).collect()))
                    };
                    let all = chosen.into_iter().enumerate().map(of).collect();
                    Some(boolean(ExprKind::Or(all)))
                }
            };
            if let Some(pred) = pred {
                rows.scan = Rel::Filter {
                    input: Box::new(Rel::Scan { src, table }),
                    pred,
                };
            }
        }
        if !found && !(many && filtered) {
            return Ok(());
        }
        let width = arms.iter().map(|a| a.exprs.len()).max().unwrap_or(0);
        if arms.iter().any(|a| a.exprs.len() != width) {
            return Err(internal("arms of a union with different columns"));
        }
        let mut types: Vec<QType> = arms
            .first()
            .map(|a| a.owner.ty.clone())
            .into_iter()
            .collect();
        types.extend(many.then(|| number(0).ty));
        types.extend(hidden.iter().map(|(_, e)| e.ty.clone()));
        let columns = (width..width + types.len() - 1)
            .map(u16::try_from)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| internal("too many columns of a nested table"))?;
        for (k, arm) in arms.iter_mut().enumerate() {
            arm.exprs.extend(many.then(|| number(k)));
            arm.exprs.extend(hidden.iter().map(|(a, e)| match *a == k {
                true => e.clone(),
                false => Expr {
                    kind: ExprKind::Lit(QValue::Null),
                    ty: e.ty.clone(),
                },
            }));
        }
        if let Some(s) = self.sources.get_mut(id.0 as usize) {
            s.kind = SrcKind::Subquery { columns: types };
        }
        rows.outer = Some(NestedOuter { src: id, columns });
        Ok(())
    }

    fn row_queries(
        &mut self,
        mut e: Expr,
        sections: &HashMap<SrcId, Section>,
    ) -> Result<Expr, BuildError> {
        if let ExprKind::InQuery { q, .. } = &e.kind {
            let mut inside = false;
            super::visit_rel(q, &mut |x| {
                inside |=
                    matches!(&x.kind, ExprKind::Col { src, .. } if sections.contains_key(src));
            });
            if inside {
                let read = Self::reads(&e, sections);
                return self.exists(e, &read, sections);
            }
        }
        for x in children(&mut e) {
            let own = std::mem::replace(x, boolean(ExprKind::Lit(QValue::Null)));
            *x = self.row_queries(own, sections)?;
        }
        Ok(e)
    }

    fn all_subqueries(&mut self, r: &mut Rel) -> Result<(), BuildError> {
        let mut result = Ok(());
        own_exprs(r, &mut |e| {
            if result.is_ok() {
                result = self.subqueries(e);
            }
        });
        result
    }

    fn rel(&mut self, r: &mut Rel) -> Result<(), BuildError> {
        match r {
            Rel::Filter { input, pred } => {
                let mut sections = HashMap::new();
                self.take(input, &mut sections)?;
                self.rel(input)?;
                self.subqueries(pred)?;
                if !sections.is_empty() {
                    let e = std::mem::replace(pred, boolean(ExprKind::Lit(QValue::Null)));
                    *pred = self.condition(e, &sections)?;
                }
                Ok(())
            }
            Rel::Join { .. } => {
                self.take(r, &mut HashMap::new())?;
                self.inner(r)
            }
            _ => self.inner(r),
        }
    }

    fn inner(&mut self, r: &mut Rel) -> Result<(), BuildError> {
        match r {
            Rel::Empty | Rel::Scan { .. } | Rel::TempScan { .. } | Rel::ParamScan { .. } => Ok(()),
            Rel::RegisterVt(_) | Rel::Slice(_) | Rel::RunningBalance(_) => self.all_subqueries(r),
            Rel::Filter { .. } => self.rel(r),
            Rel::Subquery { input, .. } | Rel::Distinct(input) | Rel::Top { input, .. } => {
                self.rel(input)
            }
            Rel::Join { l, r, on, .. } => {
                if self.restriction && self::reads(on, |s| self.joined.contains_key(&s)) {
                    return later("поле табличной части в ПО ограничения доступа");
                }
                self.inner(l)?;
                self.inner(r)?;
                self.subqueries(on)
            }
            Rel::Project { input, exprs } => {
                self.rel(input)?;
                exprs.iter_mut().try_for_each(|e| self.subqueries(e))
            }
            Rel::Aggregate {
                input, keys, aggs, ..
            } => {
                self.rel(input)?;
                keys.iter_mut()
                    .chain(aggs.iter_mut().filter_map(|a| a.arg.as_mut()))
                    .try_for_each(|e| self.subqueries(e))
            }
            Rel::Sort { input, keys } | Rel::Hierarchy { input, keys, .. } => {
                self.rel(input)?;
                keys.iter_mut()
                    .try_for_each(|k| self.subqueries(&mut k.expr))
            }
            Rel::Union { parts, .. } => parts.iter_mut().try_for_each(|p| self.rel(p)),
        }
    }

    fn subqueries(&mut self, e: &mut Expr) -> Result<(), BuildError> {
        if let ExprKind::InQuery { q, .. } = &mut e.kind {
            self.rel(q)?;
        }
        children(e).into_iter().try_for_each(|x| self.subqueries(x))
    }

    fn take(&mut self, r: &mut Rel, out: &mut HashMap<SrcId, Section>) -> Result<(), BuildError> {
        while let Rel::Join { r: right, .. } = r
            && let Rel::Scan { src, table } = **right
            && self.joined.contains_key(&src)
        {
            let Rel::Join { l, on, .. } = std::mem::replace(r, Rel::Empty) else {
                break;
            };
            let ExprKind::Compare(_, reference, owner) = on.kind else {
                return Err(BuildError::Internal(
                    "a section joined without its owner".into(),
                ));
            };
            out.insert(
                src,
                Section {
                    table,
                    reference: *reference,
                    owner: *owner,
                },
            );
            *r = *l;
        }
        if let Rel::Join { l, r, .. } = r {
            self.take(l, out)?;
            self.take(r, out)?;
        }
        Ok(())
    }

    fn reads(e: &Expr, sections: &HashMap<SrcId, Section>) -> BTreeSet<SrcId> {
        let mut out = BTreeSet::new();
        visit_expr_in_place(e, true, &mut |x| {
            if let ExprKind::Col { src, .. } = &x.kind
                && sections.contains_key(src)
            {
                out.insert(*src);
            }
        });
        out
    }

    fn scope(e: &Expr, sections: &HashMap<SrcId, Section>) -> BTreeSet<Option<SrcId>> {
        let mut out = BTreeSet::new();
        visit_expr_in_place(e, false, &mut |x| {
            if let ExprKind::InQuery { q, .. } = &x.kind {
                super::visit_rel(q, &mut |c| {
                    if matches!(&c.kind, ExprKind::Col { src, .. } if sections.contains_key(src)) {
                        out.insert(None);
                    }
                });
            }
        });
        visit_expr_in_place(e, false, &mut |x| {
            if let ExprKind::Col { src, .. } = &x.kind {
                out.insert(Some(*src).filter(|s| sections.contains_key(s)));
            }
        });
        out
    }

    fn condition(
        &mut self,
        e: Expr,
        sections: &HashMap<SrcId, Section>,
    ) -> Result<Expr, BuildError> {
        if Self::reads(&e, sections).is_empty() {
            return Ok(e);
        }
        let e = meaning(e);
        let ty = e.ty.clone();
        let kind = match e.kind {
            ExprKind::And(_) => {
                let mut list = Vec::new();
                conjuncts(e, &|x| !Self::reads(x, sections).is_empty(), &mut list);
                ExprKind::And(self.all(list, sections)?)
            }
            ExprKind::Or(v) => ExprKind::Or(
                v.into_iter()
                    .map(|x| self.condition(x, sections))
                    .collect::<Result<_, _>>()?,
            ),
            ExprKind::Not(x) => ExprKind::Not(Box::new(self.condition(*x, sections)?)),
            kind => {
                let mut e = Expr { kind, ty };
                if !matches!(e.kind, ExprKind::InQuery { .. }) {
                    self.inner_queries(&mut e, sections)?;
                }
                let read = Self::reads(&e, sections);
                return match read.is_empty() {
                    true => Ok(e),
                    false => self.exists(e, &read, sections),
                };
            }
        };
        Ok(Expr { kind, ty })
    }

    fn all(
        &mut self,
        list: Vec<Expr>,
        sections: &HashMap<SrcId, Section>,
    ) -> Result<Vec<Expr>, BuildError> {
        let single = |src: &SrcId| {
            (sections.get(src))
                .is_some_and(|s| s.owner.ty.refs.len() == 1 && s.owner.ty.others.is_empty())
        };
        let one = |s: &BTreeSet<Option<SrcId>>| match s.len() {
            1 => s.first().copied().flatten().filter(single),
            _ => None,
        };
        let mut after = vec![BTreeSet::new(); list.len()];
        let mut rest = BTreeSet::new();
        for (e, slot) in list.iter().zip(&mut after).rev() {
            *slot = rest.clone();
            rest.extend(Self::scope(e, sections));
        }
        let mut out = Vec::new();
        let mut list = list.into_iter().zip(after);
        while let Some((e, after)) = list.next() {
            if self.one_row
                && let (Some(a), Some(b)) = (one(&Self::scope(&e, sections)), one(&after))
            {
                let read = BTreeSet::from([a, b]);
                let mut together = vec![e];
                together.extend(list.by_ref().map(|(x, _)| x));
                out.push(self.exists(boolean(ExprKind::And(together)), &read, sections)?);
                break;
            }
            out.push(self.condition(e, sections)?);
        }
        Ok(out)
    }

    fn inner_queries(
        &mut self,
        e: &mut Expr,
        sections: &HashMap<SrcId, Section>,
    ) -> Result<(), BuildError> {
        for x in children(e) {
            if matches!(x.kind, ExprKind::InQuery { .. }) {
                let read = Self::reads(x, sections);
                if !read.is_empty() {
                    let own = std::mem::replace(x, boolean(ExprKind::Lit(QValue::Null)));
                    *x = self.exists(own, &read, sections)?;
                }
            } else {
                self.inner_queries(x, sections)?;
            }
        }
        Ok(())
    }

    fn exists(
        &mut self,
        mut e: Expr,
        read: &BTreeSet<SrcId>,
        sections: &HashMap<SrcId, Section>,
    ) -> Result<Expr, BuildError> {
        let internal = |s: &str| BuildError::Internal(s.into());
        let mut from: Option<Rel> = None;
        for src in read {
            let s = sections
                .get(src)
                .ok_or_else(|| internal("a section without a join"))?;
            let id =
                SrcId(u32::try_from(self.sources.len()).map_err(|_| internal("too many sources"))?);
            self.sources.push(SourceS {
                all_fields: false,
                id,
                kind: SrcKind::Table(s.table),
            });
            move_source(&mut e, *src, id);
            let mut reference = s.reference.clone();
            move_source(&mut reference, *src, id);
            let rows = Rel::Filter {
                input: Box::new(Rel::Scan {
                    src: id,
                    table: s.table,
                }),
                pred: boolean(ExprKind::Compare(
                    CmpOp::Eq,
                    Box::new(reference),
                    Box::new(s.owner.clone()),
                )),
            };
            from = Some(match from {
                None => rows,
                Some(l) => Rel::Join {
                    kind: JoinKind::Inner,
                    l: Box::new(l),
                    r: Box::new(rows),
                    on: boolean(ExprKind::Lit(QValue::Bool(true))),
                },
            });
        }
        self.added += 1;
        let from = from.ok_or_else(|| internal("a condition without a section"))?;
        let yes = || boolean(ExprKind::Lit(QValue::Bool(true)));
        Ok(boolean(ExprKind::InQuery {
            l: vec![yes()],
            not: false,
            hierarchy: false,
            q: Box::new(Rel::Project {
                input: Box::new(Rel::Filter {
                    input: Box::new(from),
                    pred: e,
                }),
                exprs: vec![yes()],
            }),
        }))
    }
}

fn bind(e: &Expr, bound: &mut BTreeSet<SrcId>) {
    rels(e, &mut |r| match r {
        Rel::Scan { src, .. }
        | Rel::Subquery { src, .. }
        | Rel::TempScan { src, .. }
        | Rel::ParamScan { src, .. } => {
            bound.insert(*src);
        }
        Rel::RegisterVt(v) | Rel::Slice(v) | Rel::RunningBalance(v) => {
            bound.extend([v.src, v.inner]);
        }
        _ => {}
    });
}

fn rels(e: &Expr, f: &mut dyn FnMut(&Rel)) {
    visit_expr_in_place(e, false, &mut |x| {
        if let ExprKind::InQuery { q, .. } | ExprKind::SectionAgg { rel: q, .. } = &x.kind {
            tree(q, f);
        }
    });
}

fn tree(r: &Rel, f: &mut dyn FnMut(&Rel)) {
    f(r);
    match r {
        Rel::Subquery { input, .. }
        | Rel::Distinct(input)
        | Rel::Top { input, .. }
        | Rel::Sort { input, .. }
        | Rel::Hierarchy { input, .. }
        | Rel::Aggregate { input, .. } => tree(input, f),
        Rel::Filter { input, pred } => {
            tree(input, f);
            rels(pred, f);
        }
        Rel::Project { input, exprs } => {
            tree(input, f);
            exprs.iter().for_each(|e| rels(e, f));
        }
        Rel::Join { l, r, on, .. } => {
            tree(l, f);
            tree(r, f);
            rels(on, f);
        }
        Rel::Union { parts, .. } => parts.iter().for_each(|p| tree(p, f)),
        _ => {}
    }
}

fn own_exprs(r: &mut Rel, f: &mut dyn FnMut(&mut Expr)) {
    match r {
        Rel::Empty | Rel::Scan { .. } | Rel::TempScan { .. } | Rel::ParamScan { .. } => {}
        Rel::Subquery { input, .. } | Rel::Distinct(input) | Rel::Top { input, .. } => {
            own_exprs(input, f)
        }
        Rel::Join { l, r, on, .. } => {
            own_exprs(l, f);
            own_exprs(r, f);
            f(on);
        }
        Rel::Filter { input, pred } => {
            own_exprs(input, f);
            f(pred);
        }
        Rel::Project { input, exprs } => {
            own_exprs(input, f);
            exprs.iter_mut().for_each(f);
        }
        Rel::Aggregate {
            input, keys, aggs, ..
        } => {
            own_exprs(input, f);
            let args = aggs.iter_mut().filter_map(|a| a.arg.as_mut());
            keys.iter_mut().chain(args).for_each(f);
        }
        Rel::Sort { input, keys } | Rel::Hierarchy { input, keys, .. } => {
            own_exprs(input, f);
            keys.iter_mut().for_each(|k| f(&mut k.expr));
        }
        Rel::Union { parts, .. } => parts.iter_mut().for_each(|p| own_exprs(p, f)),
        Rel::RegisterVt(v) | Rel::Slice(v) | Rel::RunningBalance(v) => (v.bounds.iter_mut())
            .flatten()
            .chain(&mut v.cond)
            .chain(&mut v.ext_dims_arg)
            .chain(v.area.iter_mut().map(|a| &mut a.pred))
            .chain(&mut v.access)
            .chain(v.order.iter_mut().map(|k| &mut k.expr))
            .for_each(f),
    }
}

pub(crate) fn move_source(e: &mut Expr, from: SrcId, to: SrcId) {
    each(e, &mut |x| {
        if let ExprKind::Col { src, .. } = &mut x.kind
            && *src == from
        {
            *src = to;
        }
    });
}

fn each(e: &mut Expr, f: &mut dyn FnMut(&mut Expr)) {
    f(e);
    if let ExprKind::InQuery { q, .. } | ExprKind::SectionAgg { rel: q, .. } = &mut e.kind {
        own_exprs(q, &mut |x| each(x, f));
    }
    children(e).into_iter().for_each(|x| each(x, f));
}

fn children(e: &mut Expr) -> Vec<&mut Expr> {
    use ExprKind as K;
    match &mut e.kind {
        K::Deref { base: x, .. }
        | K::Neg(x)
        | K::Not(x)
        | K::IsNull { l: x, .. }
        | K::Refs { l: x, .. }
        | K::Cast { x, .. }
        | K::LocalKey { orig: x, .. }
        | K::OuterKey { orig: x, .. }
        | K::SectionAgg { owner: x, .. } => vec![x],
        K::Arith { first, steps } => std::iter::once(&mut **first)
            .chain(steps.iter_mut().map(|(_, x, _)| x))
            .collect(),
        K::And(v) | K::Or(v) | K::Func { args: v, .. } | K::InQuery { l: v, .. } => {
            v.iter_mut().collect()
        }
        K::Compare(_, a, b) => vec![a, b],
        K::InList { l, rhs, .. } => l.iter_mut().chain(rhs).collect(),
        K::Between { l, lo, hi, .. } => vec![l, lo, hi],
        K::Like { l, pat, .. } => vec![l, pat],
        K::Case {
            operand,
            whens,
            else_,
        } => (operand.iter_mut().map(|x| &mut **x))
            .chain(whens.iter_mut().flat_map(|(a, b)| [a, b]))
            .chain(else_.iter_mut().map(|x| &mut **x))
            .collect(),
        K::Col { .. }
        | K::Lit(_)
        | K::Param(_)
        | K::Value(_)
        | K::KeyRef(_)
        | K::AggRef(_)
        | K::Out(_)
        | K::Unit(_) => Vec::new(),
    }
}
