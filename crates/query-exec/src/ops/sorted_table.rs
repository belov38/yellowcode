use std::collections::{HashMap, VecDeque};
use std::ops::Bound;

use ibschema::columns::{ColRole, Part};
use ibschema::storage::{FieldId, IndexId, TableId};
use query_ir::{ExecError, PExpr, QValue};
use query_syntax::ast::CmpOp;

use super::{BoxOp, Cx, Op};
use crate::source::Row;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FieldPred {
    In(Vec<QValue>),
    Cmp(CmpOp, QValue),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SortedSpec {
    pub table: TableId,
    pub key_field: FieldId,
    pub key_col: usize,
    pub catalog: Option<(TableId, FieldId)>,
    pub pred: FieldPred,
    pub alt: Vec<(usize, FieldId, FieldPred)>,
    pub cond: Vec<PExpr>,
    pub cond_fields: Vec<FieldId>,
    pub scan_fields: Vec<FieldId>,
}

pub(crate) enum Read {
    Sorted(Vec<QValue>),
    ByIndex(IndexId, Vec<QValue>),
}

pub(crate) fn plan(spec: &SortedSpec, cx: &Cx<'_>) -> Result<Option<Read>, ExecError> {
    let map = cx.src.map();
    let Some(t) = map.try_table(spec.table) else {
        return Ok(None);
    };
    if t.indexes.iter().any(|ix| ix.prefix != 0) {
        return Ok(None);
    }
    let leads = |f: FieldId| {
        t.indexes
            .iter()
            .position(|ix| ix.fields.first() == Some(&f))
    };
    let (key_field, pred) = match spec.catalog {
        Some(_) => (spec.key_field, &spec.pred),
        None => std::iter::once((spec.key_field, &spec.pred))
            .chain(spec.alt.iter().map(|(_, f, p)| (*f, p)))
            .find(|(f, _)| leads(*f).is_some())
            .unwrap_or((spec.key_field, &spec.pred)),
    };
    let one_ref = t
        .field(key_field)
        .and_then(|f| t.columns.get(f.columns.clone()))
        .is_some_and(
            |cols| matches!(cols, [col] if col.part == Part::Single && col.role == ColRole::Ref),
        );
    if !one_ref {
        return Ok(None);
    }
    let by_key = leads(key_field);
    let other = t.indexes.iter().enumerate().any(|(k, ix)| {
        Some(k) != by_key
            && ix
                .fields
                .first()
                .is_some_and(|f| spec.cond_fields.contains(f))
    });
    if other {
        return Ok(None);
    }
    match (by_key, spec.catalog) {
        (Some(k), catalog) => {
            if t.indexes.get(k).is_none_or(|ix| ix.absent) {
                return Ok(None);
            }
            let lead = match catalog {
                Some((c, f)) => match catalog_index(cx, c, f, false) {
                    Some(ci) => catalog_order(c, f, pred, ci, cx)?,
                    None => None,
                },
                None => match pred {
                    FieldPred::In(values)
                        if values.iter().all(|v| matches!(v, QValue::Ref { .. })) =>
                    {
                        Some(values.clone())
                    }
                    _ => None,
                },
            };
            let Ok(k) = u16::try_from(k) else {
                return Ok(None);
            };
            Ok(lead.map(|l| Read::ByIndex(IndexId::Named(k), l)))
        }
        (None, Some((c, f))) => {
            if !matches!(spec.pred, FieldPred::In(_)) {
                return Ok(None);
            }
            let Some(ci) = catalog_index(cx, c, f, true) else {
                return Ok(None);
            };
            Ok(catalog_order(c, f, &spec.pred, ci, cx)?.map(Read::Sorted))
        }
        (None, None) => Ok(None),
    }
}

fn catalog_index(cx: &Cx<'_>, c: TableId, field: FieldId, unique: bool) -> Option<IndexId> {
    let info = cx.src.map().try_table(c)?;
    let k = info.indexes.iter().position(|ix| {
        !ix.absent && ix.prefix == 0 && (ix.unique || !unique) && ix.fields.first() == Some(&field)
    })?;
    Some(IndexId::Named(u16::try_from(k).ok()?))
}

fn catalog_order(
    c: TableId,
    field: FieldId,
    pred: &FieldPred,
    index: IndexId,
    cx: &Cx<'_>,
) -> Result<Option<Vec<QValue>>, ExecError> {
    let Some(info) = cx.src.map().try_table(c) else {
        return Ok(None);
    };
    let Some(id) = info
        .fields
        .iter()
        .position(|f| f.name == "ID")
        .and_then(|i| u16::try_from(i).ok())
        .map(FieldId)
    else {
        return Ok(None);
    };
    let test = |op: CmpOp, v: &QValue| {
        PExpr::Compare(op, Box::new(PExpr::Col(0)), Box::new(PExpr::Lit(v.clone())))
    };
    let tests: Vec<PExpr> = match pred {
        FieldPred::In(values) => values.iter().map(|v| test(CmpOp::Eq, v)).collect(),
        FieldPred::Cmp(op @ (CmpOp::Lt | CmpOp::Le | CmpOp::Gt | CmpOp::Ge), v) => {
            vec![test(*op, v)]
        }
        FieldPred::Cmp(..) => return Ok(None),
    };
    let mut out = Vec::new();
    for r in cx.src.range_fields(
        c,
        index,
        Bound::Unbounded,
        Bound::Unbounded,
        false,
        &[id, field],
    )? {
        let r = r?;
        let one = [r.get(usize::from(field.0)).cloned().unwrap_or(QValue::Null)];
        let mut hit = None;
        for (k, t) in tests.iter().enumerate() {
            if crate::eval::truth(&super::eval(t, &one, cx)?) == Some(true) {
                hit = Some(k);
                break;
            }
        }
        let Some(k) = hit else {
            continue;
        };
        match r.get(usize::from(id.0)) {
            Some(v @ QValue::Ref { .. }) => out.push((k, v.clone())),
            _ => return Ok(None),
        }
    }
    out.sort_by_key(|(k, _)| *k);
    Ok(Some(out.into_iter().map(|(_, v)| v).collect()))
}

pub(crate) fn passes(spec: &SortedSpec, row: &[QValue], cx: &Cx<'_>) -> Result<bool, ExecError> {
    for c in &spec.cond {
        if crate::eval::truth(&super::eval(c, row, cx)?) != Some(true) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn sort_runs(
    rows: Vec<Row>,
    spec: &SortedSpec,
    lead: &[QValue],
    cx: &Cx<'_>,
) -> Result<Vec<Row>, ExecError> {
    let mut idx = Vec::with_capacity(rows.len());
    let mut keys: Vec<[u8; 16]> = Vec::with_capacity(rows.len());
    for (i, r) in rows.iter().enumerate() {
        if !passes(spec, r, cx)? {
            continue;
        }
        match r.get(spec.key_col) {
            Some(QValue::Ref { id, .. }) => keys.push(*id),
            _ => return Ok(rows),
        }
        idx.push(i);
    }
    let mut perm: Vec<usize> = (0..idx.len()).collect();
    super::msvc_sort::msvc_sort(&mut perm, &mut |x, y| keys.get(x) < keys.get(y));
    let mut runs: HashMap<[u8; 16], (usize, usize)> = HashMap::new();
    let mut i = 0;
    while i < perm.len() {
        let k = perm
            .get(i)
            .and_then(|p| keys.get(*p))
            .copied()
            .unwrap_or([0; 16]);
        let mut j = i + 1;
        while perm.get(j).and_then(|p| keys.get(*p)) == Some(&k) {
            j += 1;
        }
        runs.insert(k, (i, j));
        i = j;
    }
    let mut taken = vec![false; perm.len()];
    let mut order = Vec::with_capacity(perm.len());
    for v in lead {
        let QValue::Ref { id, .. } = v else {
            continue;
        };
        if let Some(&(a, b)) = runs.get(id) {
            for (t, p) in taken.iter_mut().zip(perm.iter()).take(b).skip(a) {
                if !*t {
                    *t = true;
                    order.push(*p);
                }
            }
        }
    }
    for (t, p) in taken.iter().zip(perm.iter()) {
        if !*t {
            order.push(*p);
        }
    }
    let mut slots: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    Ok(order
        .into_iter()
        .filter_map(|k| {
            idx.get(k)
                .and_then(|i| slots.get_mut(*i))
                .and_then(Option::take)
        })
        .collect())
}

pub(crate) struct SortedTable<'a> {
    input: BoxOp<'a>,
    spec: SortedSpec,
    out: Option<VecDeque<Row>>,
    held: u64,
    filled: bool,
    plain: bool,
}

impl<'a> SortedTable<'a> {
    pub(crate) fn new(input: BoxOp<'a>, spec: SortedSpec) -> Self {
        Self {
            input,
            spec,
            out: None,
            held: 0,
            filled: false,
            plain: false,
        }
    }

    fn release(&mut self, cx: &Cx<'a>) {
        self.out = None;
        let n = std::mem::take(&mut self.held);
        if n > 0 {
            cx.mem.shrink(n);
        }
    }

    fn hold(&mut self, r: &Row, cx: &Cx<'a>) -> Result<(), ExecError> {
        let b = super::row_bytes(r).saturating_add(16);
        cx.mem.grow(b)?;
        self.held = self.held.saturating_add(b);
        Ok(())
    }

    fn fill(&mut self, cx: &mut Cx<'a>) -> Result<(), ExecError> {
        let Some(read) = plan(&self.spec, cx)? else {
            self.plain = true;
            return Ok(());
        };
        let mut rows = Vec::new();
        match read {
            Read::Sorted(lead) => {
                while let Some(r) = self.input.next(cx)? {
                    cx.tick()?;
                    self.hold(&r, cx)?;
                    rows.push(r);
                }
                rows = sort_runs(rows, &self.spec, &lead, cx)?;
            }
            Read::ByIndex(index, lead) => {
                for v in &lead {
                    let key = [v.clone()];
                    for r in cx.src.range_fields(
                        self.spec.table,
                        index,
                        Bound::Included(&key[..]),
                        Bound::Included(&key[..]),
                        false,
                        &self.spec.scan_fields,
                    )? {
                        let r = super::access::project_fields(r?, &self.spec.scan_fields, cx)?;
                        cx.tick()?;
                        if passes(&self.spec, &r, cx)? {
                            self.hold(&r, cx)?;
                            rows.push(r);
                        }
                    }
                }
            }
        }
        self.out = Some(VecDeque::from(rows));
        Ok(())
    }
}

impl<'a> Op<'a> for SortedTable<'a> {
    fn close(&mut self, cx: &mut Cx<'a>) {
        self.release(cx);
        self.input.close(cx);
    }

    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if !self.filled {
            self.filled = true;
            self.fill(cx)?;
        }
        if self.plain {
            return self.input.next(cx);
        }
        match self.out.as_mut().and_then(VecDeque::pop_front) {
            Some(r) => Ok(Some(r)),
            None => {
                self.release(cx);
                Ok(None)
            }
        }
    }
}
