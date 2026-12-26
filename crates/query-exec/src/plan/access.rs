use std::collections::{HashSet, VecDeque};
use std::ops::Bound;

use ibschema::columns::{ColRole, ColType, Part};
use ibschema::logical::TypeCode;
use ibschema::names::StdField;
use ibschema::storage::{FieldId, FieldInfo, IndexId, IndexInfo, TableId, TableInfo};
use query_ir::{ExecError, PExpr, QStr, QValue, RelL};
use query_syntax::ast::CmpOp;

use super::{Force, Plan, Planner, conjuncts, fatal, wrap};
use crate::eval::fold::fold;
use crate::key::Key;
use crate::ops::access::{fetch_by_id, project_fields};
use crate::ops::{Cx, Op, eval};
use crate::source::{Row, RowIter};

#[derive(Default)]
pub(super) struct Cons {
    pub(super) eq: Option<PExpr>,
    list: Option<Vec<PExpr>>,
    lo: Option<(PExpr, bool)>,
    hi: Option<(PExpr, bool)>,
}

pub(super) struct TupleBound {
    f0: FieldId,
    f1: FieldId,
    k0: PExpr,
    k1: PExpr,
    inclusive: bool,
    is_lo: bool,
}

pub(super) fn field_order_exact(info: &TableInfo, f: FieldId) -> bool {
    let Some(fi) = info.field(f) else {
        return false;
    };
    if fi.nullable {
        return false;
    }
    let Some(cols) = info.columns.get(fi.columns.clone()) else {
        return false;
    };
    match cols {
        [c] => {
            let [t] = fi.types.as_slice() else {
                return false;
            };
            matches!(
                (t.code, c.ty, c.role),
                (TypeCode::T, ColType::DT, ColRole::DateTime)
                    | (TypeCode::R, ColType::B(16), ColRole::Ref)
                    | (TypeCode::L, ColType::L, ColRole::Bool)
                    | (TypeCode::N, ColType::N(_, _), ColRole::Number)
            )
        }
        [a, b] => {
            (a.part, a.ty, b.part, b.ty) == (Part::TRef, ColType::B(4), Part::RRef, ColType::B(16))
                && !a.nullable
                && !b.nullable
                && !fi.types.is_empty()
                && fi.types.iter().all(|t| t.code == TypeCode::R)
        }
        _ => false,
    }
}

fn split_cmp<'a>(fields: &[FieldId], e: &'a PExpr) -> Option<(FieldId, CmpOp, &'a PExpr)> {
    let PExpr::Compare(op, a, b) = e else {
        return None;
    };
    let field = |x: &PExpr| match x {
        PExpr::Col(c) => fields.get(usize::from(*c)).copied(),
        _ => None,
    };
    match (field(a), field(b)) {
        (Some(f), None) => Some((f, *op, &**b)),
        (None, Some(f)) => Some((f, flip(*op), &**a)),
        _ => None,
    }
}

pub(super) fn tuple_bounds(
    info: &TableInfo,
    fields: &[FieldId],
    conj: &[PExpr],
) -> Vec<TupleBound> {
    let mut out = Vec::new();
    let parse_pair = |strict: &PExpr, tie: &PExpr| -> Option<TupleBound> {
        let (f0, op0, k0) = split_cmp(fields, strict)?;
        let is_lo = match op0 {
            CmpOp::Gt => true,
            CmpOp::Lt => false,
            _ => return None,
        };
        let PExpr::And(items) = tie else {
            return None;
        };
        let [item_a, item_b] = items.as_slice() else {
            return None;
        };
        let c_a = split_cmp(fields, item_a)?;
        let c_b = split_cmp(fields, item_b)?;
        let (eq_part, cmp_part) = if c_a.0 == f0 && c_a.1 == CmpOp::Eq {
            (c_a, c_b)
        } else if c_b.0 == f0 && c_b.1 == CmpOp::Eq {
            (c_b, c_a)
        } else {
            return None;
        };
        if eq_part.2 != k0 {
            return None;
        }
        let (f1, op1, k1) = cmp_part;
        let inclusive = match (is_lo, op1) {
            (true, CmpOp::Gt) | (false, CmpOp::Lt) => false,
            (true, CmpOp::Ge) | (false, CmpOp::Le) => true,
            _ => return None,
        };
        let fi0 = info.field(f0)?;
        let fi1 = info.field(f1)?;
        if !range_const(k0, fi0)
            || !range_const(k1, fi1)
            || !field_order_exact(info, f0)
            || !field_order_exact(info, f1)
        {
            return None;
        }
        Some(TupleBound {
            f0,
            f1,
            k0: k0.clone(),
            k1: k1.clone(),
            inclusive,
            is_lo,
        })
    };
    for c in conj {
        let PExpr::Or(branches) = c else { continue };
        let [b0, b1] = branches.as_slice() else {
            continue;
        };
        if let Some(tb) = parse_pair(b0, b1).or_else(|| parse_pair(b1, b0)) {
            out.push(tb);
        }
    }
    out
}

pub(super) fn is_null(v: &QValue) -> bool {
    matches!(v, QValue::Null)
}

pub(super) fn eq_const(e: &PExpr) -> bool {
    match e {
        PExpr::Lit(v) => !is_null(v),
        PExpr::Outer { .. } => true,
        _ => false,
    }
}

fn range_const(e: &PExpr, f: &FieldInfo) -> bool {
    let PExpr::Lit(v) = e else { return false };
    let [t] = f.types.as_slice() else {
        return false;
    };
    matches!(
        (t.code, v),
        (TypeCode::N, QValue::Number(_))
            | (TypeCode::S, QValue::String(_))
            | (TypeCode::T, QValue::Date(_))
            | (TypeCode::L, QValue::Bool(_))
            | (TypeCode::R, QValue::Ref { .. })
    )
}

pub(super) fn flip(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Ge => CmpOp::Le,
        o => o,
    }
}

fn list_items(rhs: &[PExpr]) -> Option<Vec<PExpr>> {
    let mut out = Vec::new();
    for e in rhs {
        match e {
            PExpr::Lit(v) if !is_null(v) => out.push(e.clone()),
            PExpr::Lit(_) => {}
            PExpr::Set(_) => out.push(e.clone()),
            _ => return None,
        }
    }
    Some(out)
}

pub(super) fn constraints(
    info: &TableInfo,
    fields: &[FieldId],
    conj: &[PExpr],
) -> Vec<(FieldId, Cons)> {
    let mut out: Vec<(FieldId, Cons)> = Vec::new();
    let field = |e: &PExpr| match e {
        PExpr::Col(c) => fields.get(usize::from(*c)).copied(),
        _ => None,
    };
    fn slot(out: &mut Vec<(FieldId, Cons)>, f: FieldId) -> Option<&mut Cons> {
        if !out.iter().any(|(g, _)| *g == f) {
            out.push((f, Cons::default()));
        }
        out.iter_mut().find(|(g, _)| *g == f).map(|(_, c)| c)
    }
    for c in conj {
        match c {
            PExpr::Compare(op, a, b) => {
                let (f, op, k) = match (field(a), field(b)) {
                    (Some(f), None) => (f, *op, &**b),
                    (None, Some(f)) => (f, flip(*op), &**a),
                    _ => continue,
                };
                let Some(fi) = info.field(f) else { continue };
                let Some(s) = slot(&mut out, f) else { continue };
                match op {
                    CmpOp::Eq if eq_const(k) => {
                        s.eq.get_or_insert_with(|| k.clone());
                    }
                    CmpOp::Gt if range_const(k, fi) => {
                        s.lo.get_or_insert((k.clone(), false));
                    }
                    CmpOp::Ge if range_const(k, fi) => {
                        s.lo.get_or_insert((k.clone(), true));
                    }
                    CmpOp::Lt if range_const(k, fi) => {
                        s.hi.get_or_insert((k.clone(), false));
                    }
                    CmpOp::Le if range_const(k, fi) => {
                        s.hi.get_or_insert((k.clone(), true));
                    }
                    _ => {}
                }
            }
            PExpr::InList { l, not: false, rhs } if l.len() == 1 => {
                if let (Some(f), Some(items)) = (l.first().and_then(field), list_items(rhs))
                    && let Some(s) = slot(&mut out, f)
                {
                    s.list.get_or_insert(items);
                }
            }
            PExpr::Between {
                l,
                not: false,
                lo,
                hi,
            } => {
                if let Some(f) = field(l)
                    && let Some(fi) = info.field(f)
                    && range_const(lo, fi)
                    && range_const(hi, fi)
                {
                    let Some(s) = slot(&mut out, f) else { continue };
                    s.lo.get_or_insert(((**lo).clone(), true));
                    s.hi.get_or_insert(((**hi).clone(), true));
                }
            }
            _ => {}
        }
    }
    out
}

fn pattern_prefix(pat: &QValue, esc: Option<char>) -> Option<String> {
    let QValue::String(s) = pat else {
        return None;
    };
    let head: String = s
        .to_string_lossy()
        .chars()
        .take_while(|c| {
            !matches!(c, '%' | '_' | '[')
                && esc.is_none_or(|e| fold(u32::from(*c)).all(|x| x != u32::from(e)))
        })
        .collect();
    (!head.is_empty()).then_some(head)
}

fn index_bound(head: &str) -> String {
    head.chars()
        .take_while(|c| matches!(c, ' '..='~' | 'А'..='я' | 'Ё' | 'ё'))
        .collect()
}

pub(super) fn may_lead(c: &PExpr) -> bool {
    match c {
        PExpr::Compare(op, ..) => *op != CmpOp::Ne,
        PExpr::Like {
            not: false,
            pat,
            esc,
            ..
        } => match &**pat {
            PExpr::Lit(pat) => pattern_prefix(pat, *esc).is_some(),
            _ => true,
        },
        PExpr::Or(parts) => {
            let mut columns = HashSet::new();
            super::walk(c, &mut |x| {
                if let PExpr::Col(c) = x {
                    columns.insert(*c);
                }
            });
            columns.len() == 1 && parts.iter().all(may_lead)
        }
        PExpr::Like { .. }
        | PExpr::Not(_)
        | PExpr::InList { not: true, .. }
        | PExpr::Between { not: true, .. } => false,
        _ => true,
    }
}

fn by_pattern(
    collated: bool,
    info: &TableInfo,
    conj: &[PExpr],
    table: TableId,
    name: &str,
    fields: &[FieldId],
) -> Option<Plan> {
    conj.iter().find_map(|c| {
        let PExpr::Like {
            l,
            not: false,
            pat,
            esc,
        } = c
        else {
            return None;
        };
        let (PExpr::Col(col), PExpr::Lit(pat)) = (&**l, &**pat) else {
            return None;
        };
        let field = fields.get(usize::from(*col))?;
        let head = pattern_prefix(pat, *esc)?;
        let (k, ix) = info
            .indexes
            .iter()
            .enumerate()
            .find(|(_, ix)| !ix.absent && ix.prefix == 0 && ix.fields.first() == Some(field))?;
        let bound = index_bound(&head);
        if !collated || bound.is_empty() {
            let keys = ix.fields.iter().filter_map(|f| {
                let at = fields.iter().position(|x| x == f)?;
                Some((PExpr::Col(u16::try_from(at).ok()?), false))
            });
            return Some(Plan::Sort {
                input: Box::new(Plan::Scan {
                    table,
                    name: name.to_string(),
                    fields: fields.to_vec(),
                }),
                keys: keys.collect(),
            });
        }
        Some(Plan::IndexRange {
            table,
            name: name.to_string(),
            index: IndexId::Named(u16::try_from(k).ok()?),
            index_name: ix.name.clone(),
            lo: Bound::Included(vec![PExpr::Lit(QValue::String(QStr::from_str(&bound)))]),
            hi: Bound::Unbounded,
            desc: false,
            fields: fields.to_vec(),
            skip: 0,
        })
    })
}

pub(super) fn unique_id_key(info: &TableInfo) -> Option<&IndexInfo> {
    let id = info.field_by_std(StdField::Id)?;
    info.key_index
        .as_ref()
        .filter(|k| k.fields.get(k.prefix..) == Some(&[id][..]))
}

fn with_last(prefix: &[PExpr], last: &PExpr) -> Vec<PExpr> {
    let mut v = prefix.to_vec();
    v.push(last.clone());
    v
}

fn with_two(prefix: &[PExpr], a: &PExpr, b: &PExpr) -> Vec<PExpr> {
    let mut v = Vec::with_capacity(prefix.len() + 2);
    v.extend(prefix.iter().cloned());
    v.push(a.clone());
    v.push(b.clone());
    v
}

pub(super) fn index_range_bounds(
    ix: &IndexInfo,
    skip: usize,
    cons: &[(FieldId, Cons)],
    tbounds: &[TupleBound],
) -> (Bound<Vec<PExpr>>, Bound<Vec<PExpr>>, usize) {
    let mut eqs: Vec<PExpr> = Vec::new();
    let mut tail_cons: Option<&Cons> = None;
    let mut tail_idx: Option<usize> = None;
    for (offset, f) in ix.fields.iter().skip(skip).enumerate() {
        if let Some((_, c)) = cons.iter().find(|(g, _)| g == f) {
            if let Some(e) = &c.eq {
                eqs.push(e.clone());
                continue;
            }
            if c.lo.is_some() || c.hi.is_some() {
                tail_cons = Some(c);
            }
        }
        tail_idx = Some(skip + offset);
        break;
    }
    let mut tuple_lo: Option<&TupleBound> = None;
    let mut tuple_hi: Option<&TupleBound> = None;
    if let Some(pos) = tail_idx
        && let (Some(&f0), Some(&f1)) = (ix.fields.get(pos), ix.fields.get(pos + 1))
    {
        for tb in tbounds {
            if tb.f0 == f0 && tb.f1 == f1 {
                if tb.is_lo {
                    tuple_lo.get_or_insert(tb);
                } else {
                    tuple_hi.get_or_insert(tb);
                }
            }
        }
    }
    let build_edge =
        |tb: Option<&TupleBound>, single: Option<&(PExpr, bool)>| -> Bound<Vec<PExpr>> {
            if let Some(t) = tb {
                let v = with_two(&eqs, &t.k0, &t.k1);
                if t.inclusive {
                    Bound::Included(v)
                } else {
                    Bound::Excluded(v)
                }
            } else if let Some((e, inc)) = single {
                let v = with_last(&eqs, e);
                if *inc {
                    Bound::Included(v)
                } else {
                    Bound::Excluded(v)
                }
            } else if eqs.is_empty() {
                Bound::Unbounded
            } else {
                Bound::Included(eqs.clone())
            }
        };
    let lo = build_edge(tuple_lo, tail_cons.and_then(|c| c.lo.as_ref()));
    let hi = build_edge(tuple_hi, tail_cons.and_then(|c| c.hi.as_ref()));
    let tail_cover = if tuple_lo.is_some() || tuple_hi.is_some() {
        2
    } else if tail_cons.is_some() {
        1
    } else {
        0
    };
    (lo, hi, eqs.len() + tail_cover)
}

fn determines_unique_row(info: &TableInfo, determined: &[FieldId]) -> bool {
    let has_all = |fs: &[FieldId]| !fs.is_empty() && fs.iter().all(|f| determined.contains(f));
    if let Some(key) = &info.key_index
        && key.prefix == 0
        && (key.unique || unique_id_key(info).is_some())
        && has_all(&key.fields)
    {
        return true;
    }
    info.indexes
        .iter()
        .any(|ix| !ix.absent && ix.unique && ix.prefix == 0 && has_all(&ix.fields))
}

impl Planner<'_> {
    fn id_field(info: &TableInfo) -> Option<FieldId> {
        info.field_by_std(StdField::Id)
    }

    pub(super) fn access(
        &self,
        table: TableId,
        fields: &[FieldId],
        rep: bool,
        pending: Vec<PExpr>,
    ) -> Result<Plan, ExecError> {
        let info = self
            .map
            .try_table(table)
            .ok_or_else(|| fatal("unknown table"))?;
        let name = self.table_name(table);
        let chosen = if pending.is_empty() || !self.use_index() {
            None
        } else {
            let cons = constraints(info, fields, &pending);
            let tbounds = tuple_bounds(info, fields, &pending);
            self.by_id(info, &cons, table, &name, fields)
                .or_else(|| self.by_index(info, &cons, &tbounds, table, &name, fields))
                .or_else(|| by_pattern(self.collated, info, &pending, table, &name, fields))
        };
        let plan = match chosen {
            Some(p) => p,
            None => self.plain(table, name, fields, rep),
        };
        if let Plan::Sort { input, keys } = plan {
            return Ok(Plan::Sort {
                input: Box::new(wrap(*input, pending)),
                keys,
            });
        }
        Ok(wrap(plan, pending))
    }

    pub(super) fn ordered_access(
        &self,
        input: &RelL,
        keys: &[(PExpr, bool)],
        rep: bool,
    ) -> Result<Option<Plan>, ExecError> {
        if !self.use_index() || keys.is_empty() || rep {
            return Ok(None);
        }
        let mut projects: Vec<&Vec<PExpr>> = Vec::new();
        let mut cur = input;
        while let RelL::Project {
            input: inner,
            exprs,
        } = cur
        {
            projects.push(exprs);
            cur = inner;
        }
        let mut scan_pending: Vec<PExpr> = Vec::new();
        while let RelL::Filter { input: inner, pred } = cur {
            conjuncts(pred, &mut scan_pending);
            cur = inner;
        }
        let RelL::Scan { table, fields } = cur else {
            return Ok(None);
        };
        let info = self
            .map
            .try_table(*table)
            .ok_or_else(|| fatal("unknown table"))?;

        let mut resolved: Vec<(FieldId, bool)> = Vec::with_capacity(keys.len());
        for (k_expr, k_desc) in keys {
            let mut expr = k_expr;
            let mut negated = false;
            while let PExpr::Not(inner) = expr {
                negated = !negated;
                expr = inner;
            }
            for proj in &projects {
                let PExpr::Col(c) = expr else {
                    return Ok(None);
                };
                let Some(next_expr) = proj.get(usize::from(*c)) else {
                    return Ok(None);
                };
                expr = next_expr;
                while let PExpr::Not(inner) = expr {
                    negated = !negated;
                    expr = inner;
                }
            }
            let PExpr::Col(c) = expr else {
                return Ok(None);
            };
            let Some(&fid) = fields.get(usize::from(*c)) else {
                return Ok(None);
            };
            let effective_desc = if negated {
                let Some(fi) = info.field(fid) else {
                    return Ok(None);
                };
                if fi.std != Some(StdField::Folder)
                    || fi.nullable
                    || !matches!(fi.types.as_slice(), [t] if t.code == TypeCode::L)
                {
                    return Ok(None);
                }
                !*k_desc
            } else {
                *k_desc
            };
            resolved.push((fid, effective_desc));
        }

        let cons = constraints(info, fields, &scan_pending);
        let tbounds = tuple_bounds(info, fields, &scan_pending);

        let name = self.table_name(*table);
        if self.by_id(info, &cons, *table, &name, fields).is_some() {
            return Ok(None);
        }

        let eq_const_fields: Vec<FieldId> = cons
            .iter()
            .filter_map(|(f, c)| c.eq.is_some().then_some(*f))
            .collect();

        let mut order_fields: Vec<FieldId> = Vec::new();
        let mut dir: Option<bool> = None;
        for &(fid, d) in &resolved {
            if eq_const_fields.contains(&fid) || order_fields.contains(&fid) {
                continue;
            }
            match dir {
                None => dir = Some(d),
                Some(prev) if prev != d => return Ok(None),
                Some(_) => {}
            }
            order_fields.push(fid);
        }
        let Some(desc) = dir else {
            return Ok(None);
        };

        let mut determined: Vec<FieldId> = eq_const_fields.clone();
        for &(fid, _) in &resolved {
            if !determined.contains(&fid) {
                determined.push(fid);
            }
        }
        if !determines_unique_row(info, &determined) {
            return Ok(None);
        }

        let pred_covered = self.best_predicate_cover(info, &cons, &tbounds);

        let mut candidates: Vec<(IndexId, &IndexInfo)> = Vec::with_capacity(info.indexes.len() + 1);
        for (k, ix) in info.indexes.iter().enumerate().filter(|(_, ix)| !ix.absent) {
            if let Ok(k16) = u16::try_from(k) {
                candidates.push((IndexId::Named(k16), ix));
            }
        }
        if let Some(key) = &info.key_index {
            candidates.push((IndexId::Id, key));
        }

        type BestOrder<'i> = (
            usize,
            IndexId,
            &'i IndexInfo,
            Bound<Vec<PExpr>>,
            Bound<Vec<PExpr>>,
        );
        let mut best: Option<BestOrder<'_>> = None;
        for (index, ix) in candidates {
            let separators = ix.fields.get(..ix.prefix).unwrap_or(&[]);
            if !separators.iter().all(|f| eq_const_fields.contains(f)) {
                continue;
            }
            let mut ki = 0usize;
            for &f in &ix.fields {
                let Some(&want) = order_fields.get(ki) else {
                    break;
                };
                if want == f {
                    if !field_order_exact(info, f) {
                        break;
                    }
                    ki += 1;
                } else if eq_const_fields.contains(&f) {
                    continue;
                } else {
                    break;
                }
            }
            if ki != order_fields.len() {
                continue;
            }
            let (lo, hi, covered) = index_range_bounds(ix, 0, &cons, &tbounds);
            if covered < pred_covered {
                continue;
            }
            if best.as_ref().is_none_or(|b| covered > b.0) {
                best = Some((covered, index, ix, lo, hi));
            }
        }

        let Some((_, index, ix, lo, hi)) = best else {
            return Ok(None);
        };
        let scan_plan = Plan::IndexRange {
            table: *table,
            name,
            index,
            index_name: ix.name.clone(),
            lo,
            hi,
            desc,
            fields: fields.clone(),
            skip: 0,
        };
        let mut plan = wrap(scan_plan, scan_pending);
        for exprs in projects.into_iter().rev() {
            plan = Plan::Project {
                input: Box::new(plan),
                exprs: exprs.clone(),
            };
        }
        Ok(Some(plan))
    }

    pub(super) fn best_predicate_cover(
        &self,
        info: &TableInfo,
        cons: &[(FieldId, Cons)],
        tbounds: &[TupleBound],
    ) -> usize {
        let mut best = 0usize;
        let check = |ix: &IndexInfo| -> usize {
            let separators = ix.fields.get(..ix.prefix).unwrap_or(&[]);
            let given = separators
                .iter()
                .all(|f| cons.iter().any(|(g, c)| g == f && c.eq.is_some()));
            let skip = if given { 0 } else { ix.prefix };
            let mut eqs = 0usize;
            let mut has_list = false;
            for f in ix.fields.iter().skip(skip) {
                let Some((_, c)) = cons.iter().find(|(g, _)| g == f) else {
                    break;
                };
                if c.eq.is_some() {
                    eqs += 1;
                    continue;
                }
                if c.list.is_some() {
                    has_list = true;
                }
                break;
            }
            let list_cov = eqs + usize::from(has_list);
            let (_, _, range_cov) = index_range_bounds(ix, skip, cons, tbounds);
            list_cov.max(range_cov)
        };
        for ix in info.indexes.iter().filter(|ix| !ix.absent) {
            best = best.max(check(ix));
        }
        if let Some(key) = &info.key_index {
            best = best.max(check(key));
        }
        best
    }

    fn by_id(
        &self,
        info: &TableInfo,
        cons: &[(FieldId, Cons)],
        table: TableId,
        name: &str,
        fields: &[FieldId],
    ) -> Option<Plan> {
        unique_id_key(info).filter(|k| k.prefix == 0)?;
        let id = Self::id_field(info)?;
        let (_, c) = cons.iter().find(|(f, _)| *f == id)?;
        let ids = match (&c.eq, &c.list) {
            (Some(e), _) => vec![e.clone()],
            (None, Some(items)) => items.clone(),
            _ => return None,
        };
        Some(Plan::IdLookup {
            table,
            name: name.to_string(),
            ids,
            fields: fields.to_vec(),
        })
    }

    fn by_index(
        &self,
        info: &TableInfo,
        cons: &[(FieldId, Cons)],
        tbounds: &[TupleBound],
        table: TableId,
        name: &str,
        fields: &[FieldId],
    ) -> Option<Plan> {
        enum Tail<'c> {
            List {
                eqs: Vec<PExpr>,
                items: &'c [PExpr],
            },
            Range {
                lo: Bound<Vec<PExpr>>,
                hi: Bound<Vec<PExpr>>,
            },
        }
        let mut candidates: Vec<(IndexId, &IndexInfo)> = Vec::with_capacity(info.indexes.len() + 1);
        for (k, ix) in info.indexes.iter().enumerate().filter(|(_, ix)| !ix.absent) {
            candidates.push((IndexId::Named(u16::try_from(k).ok()?), ix));
        }
        if (unique_id_key(info).is_none() || info.key_index.as_ref().is_some_and(|k| k.prefix > 0))
            && let Some(key) = &info.key_index
        {
            candidates.push((IndexId::Id, key));
        }
        debug_assert!(
            {
                let lead = |ix: &IndexInfo| ix.fields.get(..ix.prefix).map(<[FieldId]>::to_vec);
                let first = candidates.first().map(|(_, ix)| lead(ix));
                candidates.iter().all(|(_, ix)| Some(lead(ix)) == first)
            },
            "the indexes of {} start with different separators",
            info.logical
        );
        type Best<'c, 'i> = (usize, bool, IndexId, &'i IndexInfo, usize, Tail<'c>);
        let mut best: Option<Best<'_, '_>> = None;
        for (index, ix) in candidates {
            let separators = ix.fields.get(..ix.prefix).unwrap_or(&[]);
            let given = separators
                .iter()
                .all(|f| cons.iter().any(|(g, c)| g == f && c.eq.is_some()));
            let skip = if given { 0 } else { ix.prefix };
            let mut eqs: Vec<PExpr> = Vec::new();
            let mut list_items_opt: Option<&[PExpr]> = None;
            for f in ix.fields.iter().skip(skip) {
                let Some((_, c)) = cons.iter().find(|(g, _)| g == f) else {
                    break;
                };
                if let Some(e) = &c.eq {
                    eqs.push(e.clone());
                    continue;
                }
                if let Some(items) = &c.list {
                    list_items_opt = Some(items);
                }
                break;
            }
            let (lo, hi, range_covered) = index_range_bounds(ix, skip, cons, tbounds);
            let list_covered = eqs.len() + usize::from(list_items_opt.is_some());
            let (covered, tail) = if let Some(items) = list_items_opt
                && list_covered >= range_covered
            {
                (list_covered, Tail::List { eqs, items })
            } else {
                (range_covered, Tail::Range { lo, hi })
            };
            let plain = skip == 0;
            if covered > 0 && best.as_ref().is_none_or(|b| (covered, plain) > (b.0, b.1)) {
                best = Some((covered, plain, index, ix, skip, tail));
            }
        }
        let (_, _, index, ix, skip, tail) = best?;
        let index_name = ix.name.clone();
        let name = name.to_string();
        let fields = fields.to_vec();
        Some(match tail {
            Tail::List { eqs, items } => Plan::IndexPoints {
                table,
                name,
                index,
                index_name,
                prefix: eqs,
                values: items.to_vec(),
                fields,
                skip,
            },
            Tail::Range { lo, hi } => Plan::IndexRange {
                table,
                name,
                index,
                index_name,
                lo,
                hi,
                desc: false,
                fields,
                skip,
            },
        })
    }

    pub(super) fn plain(
        &self,
        table: TableId,
        name: String,
        fields: &[FieldId],
        rep: bool,
    ) -> Plan {
        if !rep && self.opts.force == Some(Force::Index) {
            return Plan::IndexRange {
                table,
                name,
                index: IndexId::Id,
                index_name: "ID".to_string(),
                lo: Bound::Unbounded,
                hi: Bound::Unbounded,
                desc: false,
                fields: fields.to_vec(),
                skip: 0,
            };
        }
        Plan::Scan {
            table,
            name,
            fields: fields.to_vec(),
        }
    }
}

fn list_values(exprs: &[PExpr], cx: &Cx<'_>) -> Result<Vec<QValue>, ExecError> {
    let mut seen: HashSet<Key> = HashSet::new();
    let mut out = Vec::new();
    let mut add = |v: QValue| -> Result<(), ExecError> {
        if !is_null(&v) && seen.insert(crate::ops::join::key_charged(&v, cx)?) {
            out.push(v);
        }
        Ok(())
    };
    for e in exprs {
        match e {
            PExpr::Set(s) => {
                for v in &s.values {
                    add(v.clone())?;
                }
            }
            other => add(eval(other, &[], cx)?)?,
        }
    }
    Ok(out)
}

pub struct IdLookup {
    table: TableId,
    ids: Vec<PExpr>,
    fields: Vec<FieldId>,
    queue: Option<VecDeque<QValue>>,
}

impl IdLookup {
    pub fn new(table: TableId, ids: Vec<PExpr>, fields: Vec<FieldId>) -> IdLookup {
        IdLookup {
            table,
            ids,
            fields,
            queue: None,
        }
    }
}

impl<'a> Op<'a> for IdLookup {
    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if self.queue.is_none() {
            self.queue = Some(list_values(&self.ids, cx)?.into());
        }
        let Some(q) = self.queue.as_mut() else {
            return Ok(None);
        };
        while let Some(v) = q.pop_front() {
            cx.tick()?;
            if let Some(row) = fetch_by_id(cx, self.table, &v, &self.fields)? {
                return Ok(Some(project_fields(row, &self.fields, cx)?));
            }
        }
        Ok(None)
    }
}

pub struct IndexPoints<'a> {
    table: TableId,
    index: IndexId,
    prefix: Vec<PExpr>,
    values: Vec<PExpr>,
    fields: Vec<FieldId>,
    read: Vec<FieldId>,
    point_fields: Vec<FieldId>,
    points: Option<VecDeque<Vec<QValue>>>,
    checks: Vec<(usize, Key)>,
    cur: Option<RowIter<'a>>,
    skip: usize,
    areas: VecDeque<Vec<QValue>>,
    area: Option<(Vec<QValue>, usize)>,
}

impl<'a> IndexPoints<'a> {
    pub fn new(
        table: TableId,
        index: IndexId,
        prefix: Vec<PExpr>,
        values: Vec<PExpr>,
        fields: Vec<FieldId>,
    ) -> IndexPoints<'a> {
        IndexPoints {
            table,
            index,
            prefix,
            values,
            read: fields.clone(),
            fields,
            point_fields: Vec::new(),
            points: None,
            checks: Vec::new(),
            cur: None,
            skip: 0,
            areas: VecDeque::new(),
            area: None,
        }
    }

    pub fn skipping(mut self, skip: usize) -> Self {
        self.skip = skip;
        self
    }

    fn cover(&mut self, cx: &Cx<'_>) -> Result<(), ExecError> {
        let info = cx
            .src
            .map()
            .try_table(self.table)
            .ok_or_else(|| fatal("unknown table"))?;
        let ix = match self.index {
            IndexId::Id => info.key_index.as_ref(),
            IndexId::Named(k) => info.indexes.get(usize::from(k)),
        }
        .ok_or_else(|| fatal("unknown index"))?;
        let n = self.skip + self.prefix.len() + 1;
        self.point_fields = ix.fields.iter().take(n).copied().collect();
        if self.point_fields.len() != n {
            return Err(fatal("a point is longer than its index"));
        }
        for f in &self.point_fields {
            if !self.read.contains(f) {
                self.read.push(*f);
            }
        }
        Ok(())
    }

    fn next_key(&mut self) -> Option<Vec<QValue>> {
        if self.skip == 0 {
            return self.points.as_mut()?.pop_front();
        }
        let points = self.points.as_ref()?;
        loop {
            match &mut self.area {
                Some((area, at)) if *at < points.len() => {
                    let k = area.iter().chain(points.get(*at)?).cloned().collect();
                    *at += 1;
                    return Some(k);
                }
                _ => self.area = Some((self.areas.pop_front()?, 0)),
            }
        }
    }

    fn holds_point(&self, row: &Row, cx: &Cx<'_>) -> Result<bool, ExecError> {
        for (pos, key) in &self.checks {
            let v = row
                .get(*pos)
                .ok_or_else(|| fatal("field out of range of a stored row"))?;
            if crate::key::try_key_of(v, cx.coll)? != *key {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl<'a> Op<'a> for IndexPoints<'a> {
    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if self.points.is_none() {
            self.cover(cx)?;
            let mut pre = Vec::with_capacity(self.prefix.len());
            for e in &self.prefix {
                pre.push(eval(e, &[], cx)?);
            }
            let mut pts: VecDeque<Vec<QValue>> = if pre.iter().any(is_null) {
                VecDeque::new()
            } else {
                list_values(&self.values, cx)?
                    .into_iter()
                    .map(|v| {
                        let mut k = pre.clone();
                        k.push(v);
                        k
                    })
                    .collect()
            };
            if self.skip > 0 && !pts.is_empty() {
                match crate::ops::access::data_areas(cx, self.table, self.index, self.skip, false)?
                {
                    Some(areas) => self.areas = areas,
                    None => {
                        pts.clear();
                        self.checks.clear();
                        let src = cx.src;
                        self.cur = Some(src.scan_fields(self.table, &self.read)?);
                    }
                }
            }
            self.points = Some(pts);
        }
        loop {
            if let Some(it) = self.cur.as_mut() {
                cx.tick()?;
                match it.next() {
                    Some(r) => {
                        let r = r?;
                        if self.holds_point(&r, cx)? {
                            return Ok(Some(project_fields(r, &self.fields, cx)?));
                        }
                        continue;
                    }
                    None => self.cur = None,
                }
            }
            let Some(k) = self.next_key() else {
                return Ok(None);
            };
            self.checks = k
                .iter()
                .zip(&self.point_fields)
                .filter(|(v, _)| matches!(v, QValue::String(_)))
                .map(|(v, f)| Ok((usize::from(f.0), crate::key::try_key_of(v, cx.coll)?)))
                .collect::<Result<_, ExecError>>()?;
            let src = cx.src;
            self.cur = Some(src.range_fields(
                self.table,
                self.index,
                Bound::Included(&k[..]),
                Bound::Included(&k[..]),
                false,
                &self.read,
            )?);
        }
    }
}
