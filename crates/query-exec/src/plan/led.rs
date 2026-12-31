use std::borrow::Cow;
use std::sync::Arc;

use ibschema::storage::{FieldId, TableId};
use query_ir::{PExpr, QValue, RelL};
use query_syntax::ast::{CmpOp, JoinKind};

use super::late::{moved, sure};
use super::{conjuncts, walk, width};

type Indexed<'a> = dyn Fn(TableId, FieldId) -> bool + 'a;

pub(super) fn led<'r>(rel: &'r RelL, indexed: &Indexed<'_>) -> Cow<'r, RelL> {
    match inner(rel, indexed) {
        Some(r) => Cow::Owned(r),
        None => Cow::Borrowed(rel),
    }
}

fn inner(rel: &RelL, indexed: &Indexed<'_>) -> Option<RelL> {
    let one = |input: &RelL| inner(input, indexed).map(Box::new);
    Some(match rel {
        RelL::Project { input, exprs } => RelL::Project {
            input: one(input)?,
            exprs: exprs.clone(),
        },
        RelL::Top { input, n } if same_rows(input) => RelL::Top {
            input: one(input)?,
            n: *n,
        },
        RelL::Distinct(input) => RelL::Distinct(one(input)?),
        RelL::Filter { input, pred } => RelL::Filter {
            input: match &**input {
                RelL::Join { .. } => Box::new(row_first(input, pred, indexed)?),
                other => one(other)?,
            },
            pred: pred.clone(),
        },
        _ => return None,
    })
}

struct Joined<'a> {
    kind: JoinKind,
    r: &'a RelL,
    on: &'a PExpr,
    eq: &'a [(PExpr, PExpr)],
    by_id: bool,
    at: usize,
}

fn same_rows(rel: &RelL) -> bool {
    matches!(rel, RelL::Project { exprs, .. }
        if (exprs.iter()).all(|e| matches!(e, PExpr::Lit(_) | PExpr::Outer { .. })))
}

fn within(e: &PExpr, from: usize, to: usize) -> bool {
    let mut all = true;
    walk(e, &mut |x| match x {
        PExpr::Col(c) => all &= (from..to).contains(&usize::from(*c)),
        PExpr::InQuery { .. } => all = false,
        _ => {}
    });
    all
}

fn row_first(rel: &RelL, pred: &PExpr, indexed: &Indexed<'_>) -> Option<RelL> {
    let mut spine = Vec::new();
    let mut base = rel;
    while let RelL::Join {
        kind,
        l,
        r,
        on,
        eq,
        by_id,
    } = base
    {
        if !matches!(kind, JoinKind::Inner | JoinKind::Left) {
            return None;
        }
        spine.push(Joined {
            kind: *kind,
            r,
            on,
            eq,
            by_id: *by_id,
            at: width(l),
        });
        base = l;
    }
    spine.reverse();
    let RelL::Scan { table: id, fields } = base else {
        return None;
    };
    let table = width(base);
    let mut conds = Vec::new();
    conjuncts(pred, &mut conds);
    let own_index = |e: &PExpr| {
        let mut found = false;
        walk(e, &mut |x| {
            if let PExpr::Col(c) = x {
                found |= (fields.get(usize::from(*c))).is_some_and(|f| indexed(*id, *f));
            }
        });
        found && within(e, 0, table)
    };
    if conds.iter().any(own_index) {
        return None;
    }
    let (row, own, field) = spine.iter().enumerate().find_map(|(k, j)| {
        let end = j.at + width(j.r);
        if j.kind != JoinKind::Left
            || !matches!(j.r, RelL::Scan { .. })
            || j.eq.is_empty()
            || !(j.eq.iter()).all(|(a, _)| matches!(a, PExpr::Outer { .. }))
            || !within(j.on, j.at, end)
            || !sure(j.on)
        {
            return None;
        }
        conds.iter().find_map(|c| {
            let PExpr::Compare(CmpOp::Eq, a, b) = c else {
                return None;
            };
            let (PExpr::Col(a), PExpr::Col(b)) = (&**a, &**b) else {
                return None;
            };
            let (own, field) = (usize::from(*a.min(b)), usize::from(*a.max(b)));
            let led = (fields.get(own)).is_some_and(|f| indexed(*id, *f));
            (own < table && (j.at..end).contains(&field) && led).then_some((k, own, field))
        })
    })?;
    let lead = spine.get(row)?;
    let wide = width(lead.r);
    let place = |c: usize| match c {
        c if (lead.at..lead.at + wide).contains(&c) => c - lead.at,
        c if c < lead.at => c + wide,
        c => c,
    };
    let mut at = |c: u16| u16::try_from(place(usize::from(c))).ok();
    let col = |c: usize| u16::try_from(c).ok().map(PExpr::Col);
    let found = RelL::DefaultIfEmpty {
        input: Box::new(RelL::Filter {
            input: Box::new(lead.r.clone()),
            pred: moved(lead.on, &mut at)?,
        }),
        row: Arc::from(vec![QValue::Null; wide]),
    };
    let mut out = RelL::Join {
        kind: JoinKind::Inner,
        l: Box::new(found),
        r: Box::new(base.clone()),
        on: PExpr::Compare(
            CmpOp::Eq,
            Box::new(col(place(field))?),
            Box::new(col(place(own))?),
        ),
        eq: vec![(col(place(field))?, col(own)?)],
        by_id: false,
    };
    for (k, j) in spine.iter().enumerate() {
        if k == row {
            continue;
        }
        let eq = (j.eq.iter())
            .map(|(a, b)| Some((moved(a, &mut at)?, b.clone())))
            .collect::<Option<_>>()?;
        out = RelL::Join {
            kind: j.kind,
            l: Box::new(out),
            r: Box::new(j.r.clone()),
            on: moved(j.on, &mut at)?,
            eq,
            by_id: j.by_id,
        };
    }
    Some(RelL::Project {
        input: Box::new(out),
        exprs: (0..width(rel))
            .map(|c| col(place(c)))
            .collect::<Option<_>>()?,
    })
}
