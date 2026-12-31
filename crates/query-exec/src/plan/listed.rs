use std::collections::HashSet;

use ibschema::columns::ColType;
use ibschema::names::StdField;
use ibschema::storage::{FieldId, IndexId, IndexInfo, TableId, TableInfo};
use query_ir::{ExecError, PExpr, RelL};
use query_syntax::ast::JoinKind;

use super::access::{
    constraints, field_order_exact, index_range_bounds, tuple_bounds, unique_id_key,
};
use super::{Plan, Planner, cols_end, conjuncts, width, wrap};
use crate::source::{DataSource, SKIP_MAX_AREAS};

const CHECKED: u64 = 1000;

enum Layer<'r> {
    Filter(Vec<PExpr>),
    Project(&'r Vec<PExpr>),
    Join {
        kind: JoinKind,
        lw: usize,
        r: &'r RelL,
        on: &'r PExpr,
        eq: &'r Vec<(PExpr, PExpr)>,
        by_id: bool,
    },
}

pub(super) fn single_areas(
    rel: &RelL,
    src: &dyn DataSource,
) -> Result<HashSet<TableId>, ExecError> {
    let mut out = HashSet::new();
    let mut cur = rel;
    let mut top = false;
    loop {
        let table = match cur {
            RelL::Top { input, .. } => {
                top |= matches!(**input, RelL::Sort { .. });
                cur = input;
                continue;
            }
            RelL::Project { input, .. } | RelL::Filter { input, .. } | RelL::Sort { input, .. } => {
                cur = input;
                continue;
            }
            RelL::Join { l, r, .. } if top => {
                cur = l;
                match &**r {
                    RelL::Scan { table, .. } => *table,
                    _ => continue,
                }
            }
            RelL::Scan { table, .. } if top => {
                cur = &RelL::Empty;
                *table
            }
            _ => return Ok(out),
        };
        if let Some((index, prefix)) = src.map().try_table(table).and_then(separated)
            && !out.contains(&table)
            && src
                .index_prefixes(table, index, prefix, SKIP_MAX_AREAS)?
                .is_some_and(|areas| areas.tuples.len() <= 1)
        {
            out.insert(table);
        }
    }
}

fn separated(info: &TableInfo) -> Option<(IndexId, usize)> {
    indexes(info)
        .find(|(_, ix)| ix.prefix > 0)
        .map(|(i, ix)| (i, ix.prefix))
}

fn indexes(info: &TableInfo) -> impl Iterator<Item = (IndexId, &IndexInfo)> {
    let named = (info.indexes.iter().enumerate())
        .filter(|(_, ix)| !ix.absent)
        .filter_map(|(k, ix)| Some((IndexId::Named(u16::try_from(k).ok()?), ix)));
    named.chain(info.key_index.as_ref().map(|key| (IndexId::Id, key)))
}

fn through(e: &PExpr, exprs: &[PExpr]) -> Option<PExpr> {
    moved(e, &mut |c| match exprs.get(usize::from(c))? {
        PExpr::Col(inner) => Some(*inner),
        _ => None,
    })
}

fn moved(e: &PExpr, to: &mut dyn FnMut(u16) -> Option<u16>) -> Option<PExpr> {
    let mut all =
        |xs: &[PExpr]| -> Option<Vec<PExpr>> { xs.iter().map(|x| moved(x, to)).collect() };
    Some(match e {
        PExpr::Col(c) => PExpr::Col(to(*c)?),
        PExpr::Lit(_) | PExpr::Set(_) => e.clone(),
        PExpr::Not(x) => PExpr::Not(Box::new(moved(x, to)?)),
        PExpr::And(xs) => PExpr::And(all(xs)?),
        PExpr::Or(xs) => PExpr::Or(all(xs)?),
        PExpr::Compare(op, a, b) => {
            PExpr::Compare(*op, Box::new(moved(a, to)?), Box::new(moved(b, to)?))
        }
        PExpr::InList { l, not, rhs } => PExpr::InList {
            l: all(l)?,
            not: *not,
            rhs: all(rhs)?,
        },
        PExpr::IsNull { l, not } => PExpr::IsNull {
            l: Box::new(moved(l, to)?),
            not: *not,
        },
        _ => return None,
    })
}

struct Lifted<'r> {
    layer: usize,
    at: u16,
    r: &'r RelL,
    on: PExpr,
    eq: Vec<(PExpr, PExpr)>,
    by_id: bool,
}

struct Early<'p, 'l, 'r> {
    planner: &'p Planner<'p>,
    layers: &'l [(Layer<'r>, Vec<u16>)],
    joins: Vec<Lifted<'r>>,
    width: usize,
}

impl Early<'_, '_, '_> {
    fn column(&mut self, at: usize, c: u16) -> Option<u16> {
        let layers = self.layers;
        let mut c = c;
        for (i, (layer, _)) in layers.iter().enumerate().skip(at) {
            match layer {
                Layer::Filter(_) => {}
                Layer::Project(exprs) => match exprs.get(usize::from(c))? {
                    PExpr::Col(inner) => c = *inner,
                    _ => return None,
                },
                Layer::Join { lw, .. } => {
                    if let Some(k) = usize::from(c).checked_sub(*lw) {
                        return u16::try_from(usize::from(self.join(i)?) + k).ok();
                    }
                }
            }
        }
        Some(c)
    }

    fn join(&mut self, i: usize) -> Option<u16> {
        if let Some(known) = self.joins.iter().find(|j| j.layer == i) {
            return Some(known.at);
        }
        let layers = self.layers;
        let (
            Layer::Join {
                kind: JoinKind::Left,
                lw,
                r,
                on,
                eq,
                by_id,
            },
            _,
        ) = layers.get(i)?
        else {
            return None;
        };
        if !self.planner.one_row(r, eq, *by_id) {
            return None;
        }
        let eq = (eq.iter())
            .map(|(a, b)| Some((moved(a, &mut |c| self.column(i + 1, c))?, b.clone())))
            .collect::<Option<Vec<_>>>()?;
        moved(on, &mut |c| match usize::from(c) < *lw {
            true => self.column(i + 1, c),
            false => Some(c),
        })?;
        let at = u16::try_from(self.width).ok()?;
        let on = moved(on, &mut |c| match usize::from(c).checked_sub(*lw) {
            Some(k) => u16::try_from(usize::from(at) + k).ok(),
            None => self.column(i + 1, c),
        })?;
        self.width += width(r);
        self.joins.push(Lifted {
            layer: i,
            at,
            r,
            on,
            eq,
            by_id: *by_id,
        });
        Some(at)
    }
}

impl Planner<'_> {
    pub(super) fn listed(
        &self,
        input: &RelL,
        keys: &[(PExpr, bool)],
        n: u64,
    ) -> Result<Option<Plan>, ExecError> {
        if !self.use_index()
            || self.opts.force == Some(super::Force::Written)
            || keys.is_empty()
            || n == 0
        {
            return Ok(None);
        }
        let mut order: Vec<(u16, bool)> = Vec::with_capacity(keys.len());
        for (k, desc) in keys {
            let PExpr::Col(c) = k else {
                return Ok(None);
            };
            order.push((*c, *desc));
        }
        let mut layers: Vec<(Layer<'_>, Vec<u16>)> = Vec::new();
        let mut made: Vec<Option<usize>> = vec![None; keys.len()];
        let columns = |order: &[(u16, bool)]| order.iter().map(|(c, _)| *c).collect::<Vec<u16>>();
        let mut down: Vec<PExpr> = Vec::new();
        let mut single = true;
        let mut cur = input;
        let (table, fields) = loop {
            match cur {
                RelL::Scan { table, fields } => break (*table, fields),
                RelL::Filter { input, pred } => {
                    let mut own = Vec::new();
                    conjuncts(pred, &mut own);
                    let last;
                    (down, last) = super::late::in_order(down, own);
                    if !last.is_empty() {
                        layers.push((Layer::Filter(last), columns(&order)));
                    }
                    cur = input;
                }
                RelL::Project { input, exprs } => {
                    let mut stay = Vec::new();
                    let mut moved = Vec::new();
                    for e in down {
                        match through(&e, exprs) {
                            Some(x) => moved.push(x),
                            None => stay.push(e),
                        }
                    }
                    down = moved;
                    let above = columns(&order);
                    for ((c, _), made) in order.iter_mut().zip(&mut made) {
                        match exprs.get(usize::from(*c)) {
                            Some(PExpr::Col(inner)) => *c = *inner,
                            _ if made.is_none() => *made = Some(layers.len() + 1),
                            _ => {}
                        }
                    }
                    layers.push((Layer::Filter(stay), above.clone()));
                    layers.push((Layer::Project(exprs), above));
                    cur = input;
                }
                RelL::Join {
                    kind,
                    l,
                    r,
                    on,
                    eq,
                    by_id,
                } => {
                    let lw = width(l);
                    if !matches!(kind, JoinKind::Inner | JoinKind::Left) {
                        return Ok(None);
                    }
                    single &= self.one_row(r, eq, *by_id);
                    for ((c, _), made) in order.iter().zip(&mut made) {
                        if made.is_none() && usize::from(*c) >= lw {
                            *made = Some(layers.len() + 1);
                        }
                    }
                    let (moved, stay) = down.into_iter().partition(|e| cols_end(e) <= lw);
                    down = moved;
                    layers.push((Layer::Filter(stay), columns(&order)));
                    let join = Layer::Join {
                        kind: *kind,
                        lw,
                        r,
                        on,
                        eq,
                        by_id: *by_id,
                    };
                    layers.push((join, columns(&order)));
                    cur = l;
                }
                _ => return Ok(None),
            }
        };
        if !single && n > CHECKED {
            return Ok(None);
        }
        let taken = n + u64::from(!single);
        let Some(info) = self.map.try_table(table) else {
            return Ok(None);
        };
        let mut sorted: Vec<(FieldId, bool)> = Vec::with_capacity(order.len());
        for ((c, desc), _) in order.iter().zip(&made).filter(|(_, made)| made.is_none()) {
            let Some(f) = fields.get(usize::from(*c)) else {
                return Ok(None);
            };
            sorted.push((*f, *desc));
        }
        let whole = sorted.len() == order.len();
        let Some((base, ordered)) = self.leading(info, table, fields, &sorted, whole, down)? else {
            return Ok(None);
        };
        let top = |input: Plan, columns: &[u16]| Plan::TopN {
            input: Box::new(input),
            keys: (columns.iter().zip(keys))
                .map(|(c, (_, desc))| (PExpr::Col(*c), *desc))
                .collect(),
            n: taken,
        };
        let drops = |layer: &Layer<'_>| match layer {
            Layer::Filter(pred) => !pred.is_empty(),
            Layer::Project(_) => false,
            Layer::Join { kind, .. } => *kind != JoinKind::Left,
        };
        let dropping = layers.iter().position(|(layer, _)| drops(layer));
        let cut = made.into_iter().flatten().chain(dropping).min();
        let mut plan = base;
        let mut chosen = ordered;
        if !chosen && cut.is_none() {
            plan = top(plan, &columns(&order));
            chosen = true;
        }
        if !chosen && let Some((joins, preds, columns)) = self.early(&layers, fields.len(), keys) {
            for j in joins {
                let lw = usize::from(j.at);
                plan = self.joined(JoinKind::Left, plan, lw, j.r, &j.on, &j.eq, j.by_id, false)?;
            }
            plan = Plan::Project {
                input: Box::new(top(wrap(plan, preds), &columns)),
                exprs: (0..fields.len())
                    .filter_map(|c| u16::try_from(c).ok().map(PExpr::Col))
                    .collect(),
            };
            chosen = true;
        }
        for (i, (layer, above)) in layers.iter().enumerate().rev() {
            plan = match layer {
                Layer::Filter(pred) => wrap(plan, pred.clone()),
                Layer::Project(exprs) => Plan::Project {
                    input: Box::new(plan),
                    exprs: (*exprs).clone(),
                },
                Layer::Join {
                    kind,
                    lw,
                    r,
                    on,
                    eq,
                    by_id,
                } => {
                    let mut joined = self.joined(*kind, plan, *lw, r, on, eq, *by_id, false)?;
                    if !single
                        && let Plan::HashJoin { r, .. } | Plan::NestedLoopJoin { r, .. } =
                            &mut joined
                    {
                        self.in_any_order(r);
                    }
                    joined
                }
            };
            if !chosen && cut == Some(i) {
                plan = top(plan, above);
            }
        }
        let portion = Plan::Limit {
            input: Box::new(plan),
            n: taken,
        };
        if single {
            return Ok(Some(portion));
        }
        Ok(Some(Plan::Portion {
            fast: Box::new(portion),
            slow: Box::new(Plan::TopN {
                input: Box::new(self.rel(input, false, Vec::new())?),
                keys: keys.to_vec(),
                n,
            }),
            keys: keys.to_vec(),
            n,
        }))
    }

    #[allow(clippy::type_complexity)]
    fn early<'r>(
        &self,
        layers: &[(Layer<'r>, Vec<u16>)],
        width: usize,
        keys: &[(PExpr, bool)],
    ) -> Option<(Vec<Lifted<'r>>, Vec<PExpr>, Vec<u16>)> {
        let mut rows = Early {
            planner: self,
            layers,
            joins: Vec::new(),
            width,
        };
        let mut columns = Vec::with_capacity(keys.len());
        for (k, _) in keys {
            let PExpr::Col(c) = k else {
                return None;
            };
            columns.push(rows.column(0, *c)?);
        }
        let mut preds = Vec::new();
        for (i, (layer, _)) in layers.iter().enumerate() {
            match layer {
                Layer::Filter(pred) => {
                    for e in pred {
                        preds.push(moved(e, &mut |c| rows.column(i + 1, c))?);
                    }
                }
                Layer::Project(_) => {}
                Layer::Join { kind, .. } if *kind == JoinKind::Left => {}
                Layer::Join { .. } => return None,
            }
        }
        Some((rows.joins, preds, columns))
    }

    fn one_row(&self, r: &RelL, eq: &[(PExpr, PExpr)], by_id: bool) -> bool {
        let RelL::Scan { table, fields } = r else {
            return false;
        };
        let given = |f: FieldId| {
            eq.iter().any(|(_, b)| {
                matches!(b, PExpr::Col(c) if fields.get(usize::from(*c)).copied() == Some(f))
            })
        };
        let Some(info) = self.map.try_table(*table) else {
            return false;
        };
        let id = info.field_by_std(StdField::Id);
        id.is_some_and(given)
            && unique_id_key(info).is_some_and(|key| {
                let areas = key.fields.get(..key.prefix).unwrap_or(&[]);
                by_id || areas.iter().all(|f| given(*f)) || self.one_area.contains(table)
            })
    }

    fn leading(
        &self,
        info: &TableInfo,
        table: TableId,
        fields: &[FieldId],
        sorted: &[(FieldId, bool)],
        whole: bool,
        conds: Vec<PExpr>,
    ) -> Result<Option<(Plan, bool)>, ExecError> {
        let cons = constraints(info, fields, &conds);
        let bounds = tuple_bounds(info, fields, &conds);
        let one_area = self.one_area.contains(&table);
        let equal = |f: &FieldId| cons.iter().any(|(g, c)| g == f && c.eq.is_some());
        let separator = |f: &FieldId| {
            one_area
                && indexes(info).any(|(_, ix)| ix.fields.iter().take(ix.prefix).any(|g| g == f))
        };
        let fixed = |f: &FieldId| equal(f) || separator(f);
        let compared = |f: &FieldId| {
            self.collated
                || separator(f)
                || (info.field(*f))
                    .and_then(|fi| info.columns.get(fi.columns.clone()))
                    .is_some_and(|cols| {
                        !(cols.iter())
                            .any(|c| matches!(c.ty, ColType::NC(_) | ColType::NVC(_) | ColType::NT))
                    })
        };
        let known = |f: &FieldId| compared(f) && (fixed(f) || sorted.iter().any(|(g, _)| g == f));
        let names_row = |(index, ix): (IndexId, &IndexInfo)| {
            (ix.unique || index == IndexId::Id && unique_id_key(info).is_some())
                && !ix.fields.is_empty()
                && ix.fields.iter().all(known)
        };
        if !indexes(info).any(names_row) {
            return Ok(None);
        }
        let id = info.field_by_std(StdField::Id);
        let mut wanted: Vec<FieldId> = Vec::new();
        let mut directions: Vec<bool> = Vec::new();
        for (f, desc) in sorted {
            if !fixed(f) && !wanted.contains(f) {
                wanted.push(*f);
                directions.push(*desc);
            }
        }
        let one_way = directions.windows(2).all(|d| d.first() == d.last());
        let by_order = whole && one_way && !wanted.is_empty() && !id.is_some_and(|id| equal(&id));
        let covered = self.best_predicate_cover(info, &cons, &bounds);
        let mut best: Option<(usize, Plan)> = None;
        for (index, ix) in indexes(info).filter(|_| by_order) {
            let areas = ix.fields.get(..ix.prefix).unwrap_or(&[]);
            let skip = match areas.iter().all(equal) {
                true => 0,
                false if one_area => ix.prefix,
                false => continue,
            };
            let mut left = wanted.iter().peekable();
            for f in &ix.fields {
                match left.peek() {
                    None => break,
                    Some(want) if *want == f && field_order_exact(info, *f) => {
                        left.next();
                    }
                    Some(want) if *want != f && fixed(f) => {}
                    Some(_) => break,
                }
            }
            if left.peek().is_some() {
                continue;
            }
            let (lo, hi, reach) = index_range_bounds(ix, skip, &cons, &bounds);
            if reach >= covered && best.as_ref().is_none_or(|b| reach > b.0) {
                let range = Plan::IndexRange {
                    table,
                    name: self.table_name(table),
                    index,
                    index_name: ix.name.clone(),
                    lo,
                    hi,
                    desc: directions.first().copied().unwrap_or(false),
                    fields: fields.to_vec(),
                    skip,
                };
                best = Some((reach, range));
            }
        }
        Ok(Some(match best {
            Some((_, range)) => (wrap(range, conds), true),
            None => (self.access(table, fields, false, conds)?, false),
        }))
    }
}
