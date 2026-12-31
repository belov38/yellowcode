use std::borrow::Cow;
use std::sync::Arc;

use query_ir::{PExpr, QValue, RelL};
use query_syntax::ast::{CmpOp, JoinKind};

use super::{cols_end, conjuncts, walk, width};

const MOVES: usize = 64;

const STEPS: usize = 256;

enum Step {
    Project(Vec<PExpr>),
    Filter(Vec<PExpr>),
}

struct Split {
    core: RelL,
    steps: Vec<Step>,
}

pub(super) fn late(rel: &RelL) -> Cow<'_, RelL> {
    match has_costly(rel) {
        true => Cow::Owned(
            Mover {
                left: MOVES,
                hold: false,
                portion: false,
            }
            .whole(rel),
        ),
        false => Cow::Borrowed(rel),
    }
}

pub(super) fn costly(e: &PExpr) -> bool {
    let mut found = false;
    walk(e, &mut |x| {
        found |= matches!(
            x,
            PExpr::InQuery {
                correlated: true,
                ..
            }
        );
    });
    found
}

fn ordered(e: &PExpr) -> bool {
    matches!(
        e,
        PExpr::Lit(
            QValue::Number(_)
                | QValue::String(_)
                | QValue::Date(_)
                | QValue::Bool(_)
                | QValue::Null
        )
    )
}

pub(super) fn sure(e: &PExpr) -> bool {
    let mut all = true;
    walk(e, &mut |x| {
        all &= match x {
            PExpr::Compare(CmpOp::Eq | CmpOp::Ne, ..) => true,
            PExpr::Compare(_, a, b) => ordered(a) || ordered(b),
            PExpr::Between { lo, hi, .. } => ordered(lo) && ordered(hi),
            PExpr::InList { rhs, .. } => rhs.iter().all(|v| match v {
                PExpr::Set(s) => !s.values.iter().any(|v| matches!(v, QValue::Storage(_))),
                PExpr::Lit(v) => !matches!(v, QValue::Storage(_)),
                _ => false,
            }),
            PExpr::Col(_)
            | PExpr::Outer { .. }
            | PExpr::Lit(_)
            | PExpr::Set(_)
            | PExpr::Not(_)
            | PExpr::And(_)
            | PExpr::Or(_)
            | PExpr::IsNull { .. }
            | PExpr::Refs { .. } => true,
            _ => false,
        };
    });
    all
}

fn sure_role(e: &PExpr) -> bool {
    match e {
        PExpr::And(v) | PExpr::Or(v) => v.iter().all(sure_role),
        PExpr::Not(x) => sure_role(x),
        PExpr::InQuery { l, q, .. } => l.iter().all(sure) && sure_rows(q),
        PExpr::Case {
            operand: None,
            whens,
            else_,
        } => {
            (whens.iter()).all(|(w, t)| sure_role(w) && sure_role(t))
                && else_.as_deref().is_none_or(sure_role)
        }
        _ => sure(e),
    }
}

fn sure_rows(rel: &RelL) -> bool {
    match rel {
        RelL::Empty | RelL::Scan { .. } | RelL::TempScan { .. } | RelL::Values { .. } => true,
        RelL::Filter { input, pred } => sure_role(pred) && sure_rows(input),
        RelL::Project { input, exprs } => exprs.iter().all(sure_role) && sure_rows(input),
        RelL::Join { l, r, on, .. } => sure(on) && sure_rows(l) && sure_rows(r),
        RelL::SemiJoin { input, l, q, .. } => {
            l.iter().all(sure) && sure_rows(input) && sure_rows(q)
        }
        RelL::Distinct(input) | RelL::Top { input, .. } | RelL::DefaultIfEmpty { input, .. } => {
            sure_rows(input)
        }
        _ => false,
    }
}

fn refuses(e: &PExpr) -> bool {
    let mut found = false;
    walk(e, &mut |x| {
        if let PExpr::InQuery { q, .. } | PExpr::SectionAgg { rel: q, .. } = x {
            found |= checks(q);
        }
    });
    found
}

fn checks(rel: &RelL) -> bool {
    let any = |v: &[PExpr]| v.iter().any(refuses);
    match rel {
        RelL::CheckAccess { .. } => true,
        RelL::Filter { input, pred } => refuses(pred) || checks(input),
        RelL::Project { input, exprs } => any(exprs) || checks(input),
        RelL::Join { l, r, on, .. } => refuses(on) || checks(l) || checks(r),
        RelL::SemiJoin { input, l, q, .. } => any(l) || checks(input) || checks(q),
        RelL::Aggregate {
            input, keys, aggs, ..
        } => any(keys) || aggs.iter().filter_map(|a| a.arg.as_ref()).any(refuses) || checks(input),
        RelL::Sort { input, keys } | RelL::HierarchyOrder { input, keys, .. } => {
            keys.iter().any(|(e, _)| refuses(e)) || checks(input)
        }
        RelL::Top { input, .. }
        | RelL::Distinct(input)
        | RelL::DefaultIfEmpty { input, .. }
        | RelL::RunningBalance { input, .. } => checks(input),
        RelL::Slice { input, totals, .. } => checks(input) || totals.as_deref().is_some_and(checks),
        RelL::Union { parts, .. } => parts.iter().any(checks),
        RelL::RegisterRows(step) => step.chart_input().is_some_and(checks),
        RelL::HierarchyClosure {
            seeds, policies, ..
        } => !policies.is_empty() || matches!(seeds, query_ir::HierSeeds::Rel(r) if checks(r)),
        RelL::Empty | RelL::Scan { .. } | RelL::TempScan { .. } | RelL::Values { .. } => false,
    }
}

pub(super) fn in_order(above: Vec<PExpr>, own: Vec<PExpr>) -> (Vec<PExpr>, Vec<PExpr>) {
    if above.iter().chain(&own).any(refuses) {
        return (above.into_iter().chain(own).collect(), Vec::new());
    }
    let (mut out, mut last): (Vec<_>, Vec<_>) = above.into_iter().partition(sure);
    let after = own.iter().any(costly);
    let mut dear = Vec::new();
    for c in own {
        match (sure(&c), costly(&c) && sure_role(&c)) {
            (true, _) => out.push(c),
            (_, true) => dear.push(c),
            _ => {
                out.append(&mut dear);
                out.push(c);
            }
        }
    }
    out.extend(dear);
    if !after {
        out.append(&mut last);
    }
    (out, last)
}

fn has_costly(rel: &RelL) -> bool {
    match rel {
        RelL::Project { input, exprs } => exprs.iter().any(costly) || has_costly(input),
        RelL::Filter { input, pred } => costly(pred) || has_costly(input),
        RelL::Join { l, r, .. } => has_costly(l) || has_costly(r),
        RelL::SemiJoin { input, q, .. } => has_costly(input) || has_costly(q),
        RelL::Aggregate { input, .. }
        | RelL::Sort { input, .. }
        | RelL::Top { input, .. }
        | RelL::CheckAccess { input, .. }
        | RelL::DefaultIfEmpty { input, .. }
        | RelL::Distinct(input) => has_costly(input),
        RelL::Union { parts, .. } => parts.iter().any(has_costly),
        RelL::Empty
        | RelL::Scan { .. }
        | RelL::TempScan { .. }
        | RelL::Values { .. }
        | RelL::HierarchyClosure { .. }
        | RelL::HierarchyOrder { .. }
        | RelL::RegisterRows(_)
        | RelL::Slice { .. }
        | RelL::RunningBalance { .. } => false,
    }
}

struct Mover {
    left: usize,
    hold: bool,
    portion: bool,
}

impl Mover {
    fn whole(&mut self, rel: &RelL) -> RelL {
        let s = self.split(rel);
        put_back(s)
    }

    fn apart(&mut self, rel: &RelL) -> RelL {
        let portion = std::mem::replace(&mut self.portion, false);
        let out = self.whole(rel);
        self.portion = portion;
        out
    }

    fn boxed(&mut self, rel: &RelL) -> Box<RelL> {
        Box::new(self.whole(rel))
    }

    fn split(&mut self, rel: &RelL) -> Split {
        let core = match rel {
            _ if !has_costly(rel) => rel.clone(),
            RelL::Project { input, exprs } => {
                let mut s = self.split(input);
                if exprs.iter().all(sure_role) {
                    s.steps.push(Step::Project(exprs.clone()));
                    return s;
                }
                RelL::Project {
                    input: Box::new(put_back(s)),
                    exprs: exprs.clone(),
                }
            }
            RelL::Filter { input, pred } => {
                let left = self.left;
                let mut s = self.split(input);
                let mut all = Vec::new();
                conjuncts(pred, &mut all);
                if self.hold {
                    return whole_node(filter(put_back(s), all));
                }
                let plain =
                    s.steps.is_empty() && !(all.iter().any(costly) && all.iter().all(sure_role));
                if plain || all.iter().any(refuses) {
                    return whole_node(filter(put_back(s), all));
                }
                let (mut low, mut over) = (Vec::new(), Vec::new());
                let (mut high, mut rest) = (Vec::new(), Vec::new());
                let beside = beside(&s);
                for c in all.clone() {
                    let down = match sure(&c) || beside && !costly(&c) && first_tables(&s, &c) {
                        true => moved(&c, &mut |i| through(&s.steps, i)),
                        false => None,
                    };
                    match down {
                        Some(c) => match beside {
                            true => low.push(c),
                            false => over.push(c),
                        },
                        None if rest.is_empty() && sure_role(&c) => high.push(c),
                        None => rest.push(c),
                    }
                }
                if !rest.is_empty() && filters(&s.steps) {
                    let hold = std::mem::replace(&mut self.hold, true);
                    self.left = left;
                    let s = self.split(input);
                    self.hold = hold;
                    return whole_node(filter(put_back(s), all));
                }
                s.core = filter(s.core, low);
                if !over.is_empty() {
                    let list = (0..width(&s.core))
                        .map(|c| u16::try_from(c).ok().map(PExpr::Col))
                        .collect::<Option<Vec<_>>>();
                    s.core = match list {
                        Some(exprs) => RelL::Filter {
                            input: Box::new(RelL::Project {
                                input: Box::new(s.core),
                                exprs,
                            }),
                            pred: PExpr::And(over),
                        },
                        None => return whole_node(filter(put_back(s), all)),
                    };
                }
                if !high.is_empty() {
                    s.steps.push(Step::Filter(high));
                }
                if rest.is_empty() {
                    return s;
                }
                RelL::Filter {
                    input: Box::new(put_back(s)),
                    pred: PExpr::And(rest),
                }
            }
            RelL::Join { .. } => return self.join(rel),
            RelL::SemiJoin {
                input,
                l,
                q,
                not,
                correlated,
            } => {
                let s = self.split(input);
                let mut at = |i| through(&s.steps, i);
                let safe = !filters(&s.steps) || l.iter().all(sure) && sure_rows(q);
                let keys: Option<Vec<PExpr>> = l.iter().map(|e| moved(e, &mut at)).collect();
                let mut q = self.apart(q);
                let kept = correlated.then(|| q.clone());
                let read = !correlated || shift_rel(&mut q, 1, &mut at);
                return match keys {
                    Some(l) if safe && read => Split {
                        core: RelL::SemiJoin {
                            input: Box::new(s.core),
                            l,
                            q: Box::new(q),
                            not: *not,
                            correlated: *correlated,
                        },
                        steps: s.steps,
                    },
                    _ => whole_node(RelL::SemiJoin {
                        input: Box::new(put_back(s)),
                        l: l.clone(),
                        q: Box::new(kept.unwrap_or(q)),
                        not: *not,
                        correlated: *correlated,
                    }),
                };
            }
            RelL::Aggregate {
                input,
                keys,
                sets,
                aggs,
            } => RelL::Aggregate {
                input: Box::new(self.apart(input)),
                keys: keys.clone(),
                sets: sets.clone(),
                aggs: aggs.clone(),
            },
            RelL::Sort { input, keys } => RelL::Sort {
                input: self.boxed(input),
                keys: keys.clone(),
            },
            RelL::Top { input, n } => {
                let sorted = matches!(**input, RelL::Sort { .. });
                let portion = std::mem::replace(&mut self.portion, sorted);
                let input = self.boxed(input);
                self.portion = portion;
                RelL::Top { input, n: *n }
            }
            RelL::CheckAccess { input, signal } => RelL::CheckAccess {
                input: self.boxed(input),
                signal: *signal,
            },
            RelL::DefaultIfEmpty { input, row } => RelL::DefaultIfEmpty {
                input: self.boxed(input),
                row: row.clone(),
            },
            RelL::Distinct(input) => RelL::Distinct(Box::new(self.apart(input))),
            RelL::Union { parts, all } => RelL::Union {
                parts: parts.iter().map(|p| self.apart(p)).collect(),
                all: all.clone(),
            },
            other => other.clone(),
        };
        whole_node(core)
    }

    fn join(&mut self, rel: &RelL) -> Split {
        let RelL::Join {
            kind,
            l,
            r,
            on,
            eq,
            by_id,
        } = rel
        else {
            return whole_node(rel.clone());
        };
        let mut ls = self.split(l);
        if self.portion && !matches!(**l, RelL::Join { .. }) && filters(&ls.steps) {
            ls = whole_node(put_back(ls));
        }
        let portion = std::mem::replace(&mut self.portion, false);
        let mut rs = self.split(r);
        self.portion = portion;
        let mut own = Vec::new();
        if *kind == JoinKind::Left
            && let Some(Step::Filter(_)) = rs.steps.first()
            && let Step::Filter(c) = rs.steps.remove(0)
        {
            own = c;
        }
        let steps = ls.steps.len() + rs.steps.len();
        let movable = match kind {
            JoinKind::Inner => true,
            JoinKind::Left => !rs.steps.iter().any(|s| matches!(s, Step::Filter(_))),
            JoinKind::Right | JoinKind::Full => false,
        };
        let safe = own.is_empty() && !filters(&ls.steps) && !filters(&rs.steps)
            || sure(on) && sure_rows(&rs.core);
        if (steps > 0 || !own.is_empty())
            && movable
            && safe
            && steps <= STEPS
            && rs.steps.len() <= self.left
            && let Some((on, eq, own, found)) = condition(&ls, &rs, on, eq, &own)
            && (*kind == JoinKind::Inner || rs.steps.is_empty() || found.is_some())
            && let Some(lifted) = lift(&ls, &rs, found.filter(|_| *kind == JoinKind::Left))
        {
            self.left -= rs.steps.len();
            let on = match own.is_empty() {
                true => on,
                false => PExpr::And(std::iter::once(on).chain(own).collect()),
            };
            return Split {
                core: RelL::Join {
                    kind: *kind,
                    l: Box::new(ls.core),
                    r: Box::new(rs.core),
                    on,
                    eq,
                    by_id: *by_id,
                },
                steps: lifted,
            };
        }
        if !own.is_empty() {
            rs.steps.insert(0, Step::Filter(own));
        }
        whole_node(RelL::Join {
            kind: *kind,
            l: Box::new(put_back(std::mem::replace(
                &mut ls,
                whole_node(RelL::Empty),
            ))),
            r: Box::new(put_back(rs)),
            on: on.clone(),
            eq: eq.clone(),
            by_id: *by_id,
        })
    }
}

fn first_tables(s: &Split, c: &PExpr) -> bool {
    if !filters(&s.steps) {
        return false;
    }
    let Some(read) = moved(c, &mut |i| through(&s.steps, i)) else {
        return false;
    };
    let end = cols_end(&read);
    let mut own = width(&s.core);
    let mut base = &s.core;
    loop {
        base = match base {
            RelL::Join {
                kind: JoinKind::Inner | JoinKind::Left,
                l,
                ..
            } => l,
            RelL::Filter { input, .. } => input,
            _ => break,
        };
        if width(base) < end {
            break;
        }
        own = width(base);
    }
    let after = |i: u16| (usize::from(i) >= own).then_some(i);
    (s.steps.iter().enumerate()).all(|(k, step)| match step {
        Step::Project(_) => true,
        Step::Filter(v) => v.iter().all(|e| {
            let below = s.steps.get(..k).unwrap_or_default();
            moved(e, &mut |i| through(below, i).and_then(after)).is_some()
        }),
    })
}

fn beside(s: &Split) -> bool {
    let mut wide = width(&s.core);
    s.steps.iter().all(|step| match step {
        Step::Filter(_) => true,
        Step::Project(exprs) => {
            let same = exprs.len() > wide
                && (exprs.iter().enumerate()).all(|(i, e)| match i < wide {
                    true => matches!(e, PExpr::Col(c) if usize::from(*c) == i),
                    false => matches!(e, PExpr::Case { .. } | PExpr::And(_)),
                });
            wide = exprs.len();
            same
        }
    })
}

fn filters(steps: &[Step]) -> bool {
    steps.iter().any(|s| matches!(s, Step::Filter(_)))
}

fn whole_node(core: RelL) -> Split {
    Split {
        core,
        steps: Vec::new(),
    }
}

fn filter(input: RelL, conds: Vec<PExpr>) -> RelL {
    if conds.is_empty() {
        return input;
    }
    let (input, mut all) = match input {
        RelL::Filter { input, pred } => {
            let mut all = Vec::new();
            conjuncts(&pred, &mut all);
            (input, all)
        }
        other => (Box::new(other), Vec::new()),
    };
    all.extend(conds);
    let pred = match all.len() {
        1 => all.remove(0),
        _ => PExpr::And(all),
    };
    RelL::Filter { input, pred }
}

fn put_back(s: Split) -> RelL {
    s.steps.into_iter().fold(s.core, |input, step| match step {
        Step::Project(exprs) => RelL::Project {
            input: Box::new(input),
            exprs,
        },
        Step::Filter(conds) => filter(input, conds),
    })
}

fn through(steps: &[Step], c: u16) -> Option<u16> {
    steps.iter().rev().try_fold(c, |c, s| match s {
        Step::Filter(_) => Some(c),
        Step::Project(exprs) => match exprs.get(usize::from(c)) {
            Some(PExpr::Col(i)) => Some(*i),
            _ => None,
        },
    })
}

fn top_width(s: &Split) -> usize {
    (s.steps.iter().rev())
        .find_map(|s| match s {
            Step::Project(e) => Some(e.len()),
            Step::Filter(_) => None,
        })
        .unwrap_or_else(|| width(&s.core))
}

type Condition = (PExpr, Vec<(PExpr, PExpr)>, Vec<PExpr>, Option<u16>);

fn condition(
    l: &Split,
    r: &Split,
    on: &PExpr,
    eq: &[(PExpr, PExpr)],
    own: &[PExpr],
) -> Option<Condition> {
    let (old, new) = (top_width(l), width(&l.core));
    let right = |c: u16| u16::try_from(usize::from(c) + new).ok();
    let on = moved(on, &mut |c| match usize::from(c).checked_sub(old) {
        None => through(&l.steps, c),
        Some(c) => right(through(&r.steps, u16::try_from(c).ok()?)?),
    })?;
    let eq: Vec<(PExpr, PExpr)> = (eq.iter())
        .map(|(a, b)| {
            Some((
                moved(a, &mut |c| through(&l.steps, c))?,
                moved(b, &mut |c| through(&r.steps, c))?,
            ))
        })
        .collect::<Option<_>>()?;
    let own = (own.iter())
        .map(|c| moved(c, &mut |c| right(c)))
        .collect::<Option<_>>()?;
    let found = eq.iter().find_map(|(_, b)| match b {
        PExpr::Col(c) => right(*c),
        _ => None,
    });
    Some((on, eq, own, found))
}

fn lift(l: &Split, r: &Split, found: Option<u16>) -> Option<Vec<Step>> {
    let mut out = Vec::with_capacity(l.steps.len() + r.steps.len());
    let left = width(&l.core);
    let mut found = found;
    let mut wide = width(&r.core);
    for s in &r.steps {
        let mut at = |c: u16| u16::try_from(usize::from(c) + left).ok();
        out.push(match s {
            Step::Filter(c) => {
                Step::Filter((c.iter().map(|e| moved(e, &mut at))).collect::<Option<Vec<_>>>()?)
            }
            Step::Project(exprs) => {
                let mut row = cols(0, left)?;
                for e in exprs {
                    let e = moved(e, &mut at)?;
                    row.push(match (&e, found) {
                        (PExpr::Col(_), _) | (_, None) => e,
                        (_, Some(key)) => PExpr::Case {
                            operand: None,
                            whens: vec![(
                                PExpr::IsNull {
                                    l: Box::new(PExpr::Col(key)),
                                    not: true,
                                },
                                e,
                            )],
                            else_: Some(Box::new(PExpr::Lit(QValue::Null))),
                        },
                    });
                }
                wide = exprs.len();
                if let Some(key) = found {
                    let next = row.iter().skip(left).position(|e| *e == PExpr::Col(key))?;
                    found = Some(u16::try_from(left + next).ok()?);
                }
                Step::Project(row)
            }
        });
    }
    let mut from = left;
    for s in &l.steps {
        out.push(match s {
            Step::Filter(c) => Step::Filter(c.clone()),
            Step::Project(exprs) => {
                let mut row = exprs.clone();
                row.extend(cols(from, wide)?);
                from = exprs.len();
                Step::Project(row)
            }
        });
    }
    Some(out)
}

fn cols(from: usize, count: usize) -> Option<Vec<PExpr>> {
    (from..from + count)
        .map(|c| u16::try_from(c).ok().map(PExpr::Col))
        .collect()
}

pub(super) fn moved(e: &PExpr, at: &mut dyn FnMut(u16) -> Option<u16>) -> Option<PExpr> {
    let mut e = e.clone();
    shift(&mut e, 0, at).then_some(e)
}

fn shift(e: &mut PExpr, depth: u16, at: &mut dyn FnMut(u16) -> Option<u16>) -> bool {
    let set = |c: &mut u16, at: &mut dyn FnMut(u16) -> Option<u16>| match at(*c) {
        Some(n) => {
            *c = n;
            true
        }
        None => false,
    };
    let mut go = |x: &mut PExpr| shift(x, depth, at);
    match e {
        PExpr::Col(c) => depth != 0 || set(c, at),
        PExpr::Outer { depth: d, col } => *d != depth || set(col, at),
        PExpr::Lit(_) | PExpr::Set(_) | PExpr::Unit(_) => true,
        PExpr::Neg(x)
        | PExpr::Not(x)
        | PExpr::IsNull { l: x, .. }
        | PExpr::Refs { l: x, .. }
        | PExpr::Cast { x, .. }
        | PExpr::TypeOf { x, .. }
        | PExpr::TypeOrder { x, .. }
        | PExpr::PredefName { x, .. }
        | PExpr::StoredSize { x, .. }
        | PExpr::SectionAgg { owner: x, .. } => go(x),
        PExpr::Arith { first, steps, .. } => go(first) && steps.iter_mut().all(|(_, x, _)| go(x)),
        PExpr::And(v) | PExpr::Or(v) | PExpr::Func { args: v, .. } => v.iter_mut().all(go),
        PExpr::Compare(_, a, b)
        | PExpr::CompareKept(_, _, a, b)
        | PExpr::Like { l: a, pat: b, .. }
        | PExpr::PointInTime {
            date: a,
            reference: b,
        }
        | PExpr::RecordInInterval {
            period: a,
            recorder: b,
            ..
        } => go(a) && go(b),
        PExpr::InList { l, rhs, .. } => l.iter_mut().chain(rhs).all(go),
        PExpr::Between { l, lo, hi, .. } => go(l) && go(lo) && go(hi),
        PExpr::Case {
            operand,
            whens,
            else_,
        } => {
            operand.as_deref_mut().is_none_or(&mut go)
                && whens.iter_mut().all(|(w, t)| go(w) && go(t))
                && else_.as_deref_mut().is_none_or(go)
        }
        PExpr::InQuery {
            l, q, correlated, ..
        } => {
            if !l.iter_mut().all(go) {
                return false;
            }
            if !*correlated {
                return true;
            }
            let mut inner = RelL::clone(q);
            let done = shift_rel(&mut inner, depth + 1, at);
            *q = Arc::new(inner);
            done
        }
    }
}

fn shift_rel(r: &mut RelL, depth: u16, at: &mut dyn FnMut(u16) -> Option<u16>) -> bool {
    match r {
        RelL::Empty | RelL::Scan { .. } | RelL::TempScan { .. } | RelL::Values { .. } => true,
        RelL::DefaultIfEmpty { input, .. }
        | RelL::CheckAccess { input, .. }
        | RelL::Top { input, .. }
        | RelL::Distinct(input) => shift_rel(input, depth, at),
        RelL::Join { l, r, on, eq, .. } => {
            shift_rel(l, depth, at)
                && shift_rel(r, depth, at)
                && shift(on, depth, at)
                && (eq.iter_mut()).all(|(a, b)| shift(a, depth, at) && shift(b, depth, at))
        }
        RelL::Filter { input, pred } => shift_rel(input, depth, at) && shift(pred, depth, at),
        RelL::Project { input, exprs } => {
            shift_rel(input, depth, at) && exprs.iter_mut().all(|e| shift(e, depth, at))
        }
        RelL::Aggregate {
            input, keys, aggs, ..
        } => {
            shift_rel(input, depth, at)
                && keys.iter_mut().all(|e| shift(e, depth, at))
                && (aggs.iter_mut())
                    .filter_map(|a| a.arg.as_mut())
                    .all(|e| shift(e, depth, at))
        }
        RelL::Sort { input, keys } | RelL::HierarchyOrder { input, keys, .. } => {
            shift_rel(input, depth, at) && keys.iter_mut().all(|(e, _)| shift(e, depth, at))
        }
        RelL::Union { parts, .. } => parts.iter_mut().all(|p| shift_rel(p, depth, at)),
        RelL::SemiJoin { input, l, q, .. } => {
            shift_rel(input, depth, at)
                && l.iter_mut().all(|e| shift(e, depth, at))
                && shift_rel(q, depth + 1, at)
        }
        RelL::HierarchyClosure { .. }
        | RelL::RegisterRows(_)
        | RelL::Slice { .. }
        | RelL::RunningBalance { .. } => false,
    }
}
