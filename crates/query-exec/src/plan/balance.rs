use query_ir::lower::RegisterRowsKindL;
use query_ir::{ExecError, PExpr, QValue, RelL};
use query_syntax::ast::CmpOp;

use ibschema::names::StdField;
use ibschema::storage::StorageMap;

use crate::ops::accounting_balance::serves;

use super::{Force, Plan, Planner, conjuncts, width, wrap};

fn plain(e: &PExpr) -> bool {
    matches!(
        e,
        PExpr::Lit(QValue::Ref { .. } | QValue::Bool(_) | QValue::Date(_))
    )
}

fn equalities(conds: &[PExpr], out: &mut Vec<(u16, PExpr)>) {
    for c in conds {
        let PExpr::Compare(CmpOp::Eq, a, b) = c else {
            continue;
        };
        match (&**a, &**b) {
            (PExpr::Col(c), v) | (v, PExpr::Col(c)) if plain(v) => out.push((*c, v.clone())),
            _ => {}
        }
    }
}

fn one_group(rel: &RelL, mut fixed: Vec<(u16, PExpr)>) -> Option<Vec<PExpr>> {
    let mut cur = rel;
    loop {
        if fixed.is_empty() {
            return None;
        }
        match cur {
            RelL::Filter { input, pred } => {
                let mut own = Vec::new();
                conjuncts(pred, &mut own);
                equalities(&own, &mut fixed);
                cur = input;
            }
            RelL::Project { input, exprs } => {
                fixed = (fixed.into_iter())
                    .filter_map(|(c, v)| match exprs.get(usize::from(c)) {
                        Some(PExpr::Col(inner)) => Some((*inner, v)),
                        _ => None,
                    })
                    .collect();
                cur = input;
            }
            RelL::Aggregate {
                input,
                keys,
                sets: None,
                ..
            } => {
                let value = |k: usize| {
                    let (_, v) = fixed.iter().find(|(c, _)| usize::from(*c) == k)?;
                    Some(v.clone())
                };
                let found: Option<Vec<PExpr>> = (0..keys.len()).map(value).collect();
                return found.filter(|k| !k.is_empty() && balance_rows(input));
            }
            _ => return None,
        }
    }
}

fn balance_rows(rel: &RelL) -> bool {
    match rel {
        RelL::Filter { input, .. } => balance_rows(input),
        RelL::RegisterRows(step) => matches!(step.rows, RegisterRowsKindL::AccountingBalance(_)),
        _ => false,
    }
}

fn read_totals(plan: &mut Plan, map: &StorageMap) -> bool {
    match plan {
        Plan::Filter { input, .. }
        | Plan::Project { input, .. }
        | Plan::Aggregate {
            input, sets: None, ..
        } => read_totals(input, map),
        Plan::RegisterRows { step, totals, .. } => {
            *totals = matches!(&step.rows, RegisterRowsKindL::AccountingBalance(rows)
                if serves(rows, step.register, map));
            *totals
        }
        _ => false,
    }
}

impl Planner<'_> {
    pub(super) fn in_any_order(&self, plan: &mut Plan) -> bool {
        let mut fast = plan.clone();
        let served = read_totals(&mut fast, self.map);
        if served {
            *plan = Plan::FromTotals {
                fast: Box::new(fast),
                plain: Box::new(std::mem::replace(plan, Plan::Empty)),
            };
        }
        served
    }

    pub(super) fn one_balance(
        &self,
        input: &RelL,
        conds: &[PExpr],
    ) -> Result<Option<Plan>, ExecError> {
        if !self.use_index()
            || self.opts.force == Some(Force::Written)
            || matches!(input, RelL::Filter { .. })
        {
            return Ok(None);
        }
        let mut fixed = Vec::new();
        equalities(conds, &mut fixed);
        if one_group(input, fixed).is_none() {
            return Ok(None);
        }
        let mut plan = self.rel(input, false, Vec::new())?;
        let served = self.in_any_order(&mut plan);
        Ok(served.then(|| wrap(plan, conds.to_vec())))
    }

    pub(super) fn balance_of_row(
        &self,
        l: &RelL,
        r: &RelL,
        conds: &[PExpr],
        plain: Plan,
    ) -> Result<Plan, ExecError> {
        let lw = width(l);
        let RelL::Scan { table, fields } = r else {
            return Ok(plain);
        };
        let id = (self.map.try_table(*table)).and_then(|t| t.field_by_std(StdField::Id));
        if !self.use_index() || self.opts.force == Some(Force::Written) || id.is_none() {
            return Ok(plain);
        }
        let right = |c: u16| usize::from(c).checked_sub(lw);
        let mut fixed = Vec::new();
        equalities(conds, &mut fixed);
        let row = fixed.iter().find_map(|(c, v)| {
            let at = right(*c).filter(|at| fields.get(*at).copied() == id)?;
            let at = PExpr::Col(u16::try_from(at).ok()?);
            Some(PExpr::Compare(CmpOp::Eq, Box::new(at), Box::new(v.clone())))
        });
        let Some(row) = row else {
            return Ok(plain);
        };
        fixed.retain(|(c, _)| right(*c).is_none());
        for c in conds {
            if let PExpr::Compare(CmpOp::Eq, a, b) = c
                && let (PExpr::Col(a), PExpr::Col(b)) = (&**a, &**b)
            {
                let (a, b) = (*a.min(b), *a.max(b));
                if let (None, Some(at)) = (right(a), right(b))
                    && let Ok(at) = u16::try_from(at)
                {
                    fixed.push((a, PExpr::Col(at)));
                }
            }
        }
        let Some(values) = one_group(l, fixed) else {
            return Ok(plain);
        };
        let mut input = self.rel(l, false, Vec::new())?;
        if !self.in_any_order(&mut input) {
            return Ok(plain);
        }
        Ok(Plan::OneGroup {
            row: Box::new(self.rel(r, false, vec![row])?),
            input: Box::new(input),
            values,
            on: PExpr::And(conds.to_vec()),
            plain: Box::new(plain),
        })
    }
}
