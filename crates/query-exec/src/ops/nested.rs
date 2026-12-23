use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bsl_prim::Number;
use query_ir::{
    ColumnInfo, ExecError, NestedL, NestedResult, QValue, RelL, StmtL, ValueRows,
    lower::NestedRowsL,
};

use super::Cx;
use crate::model::{HashModel, columns_model, row_cap_model, vec_block, vec_push_growth};
use crate::plan::{PlanOptions, build, plan_rel, plan_rel_driven};
use crate::source::Row;
use crate::temp::TempTables;

type Owner = (u32, [u8; 16]);
type Place = (Owner, u32);

fn push_growth(len: usize, cap: usize, elem: usize, cx: &Cx<'_>) -> Result<u64, ExecError> {
    let (grow, release) = vec_push_growth(len, cap, elem);
    if grow > 0 {
        cx.mem.grow(grow)?;
    }
    Ok(release)
}

pub fn root_width(stmt: &StmtL) -> usize {
    (stmt.nested.iter())
        .filter_map(|n| n.rows.as_ref())
        .flat_map(|r| &r.outer)
        .map(|c| usize::from(*c) + 1)
        .fold(stmt.columns.len(), usize::max)
}

pub fn stitch<'a>(
    stmt: &StmtL,
    rows: &mut [Row],
    cx: &mut Cx<'a>,
    temps: Option<&TempTables>,
    opts: PlanOptions,
) -> Result<(), ExecError> {
    for (index, n) in stmt.nested.iter().enumerate() {
        stitch_one(stmt, n, rows, cx, temps, opts, index)?;
    }
    if stmt.totals.is_none() && root_width(stmt) > stmt.columns.len() {
        rows.iter_mut().for_each(|r| r.truncate(stmt.columns.len()));
    }
    Ok(())
}

fn stitch_one<'a>(
    stmt: &StmtL,
    n: &NestedL,
    rows: &mut [Row],
    cx: &mut Cx<'a>,
    temps: Option<&TempTables>,
    opts: PlanOptions,
    observation_index: usize,
) -> Result<(), ExecError> {
    let col = usize::from(n.col);
    cx.mem.grow(columns_model(&n.columns) + 48)?;
    let empty = Arc::new(NestedResult {
        columns: n.columns.clone(),
        rows: Vec::new(),
    });
    let Some(second) = &n.rows else {
        set_all(rows, col, &empty);
        return Ok(());
    };
    let mut owners: Vec<Owner> = Vec::new();
    let mut seen: HashSet<Owner> = HashSet::new();
    let mut seen_model = HashModel::new(std::mem::size_of::<Owner>() as u64);
    let mut transient = 0u64;
    let mut places = Places::default();
    if !second.outer.is_empty() {
        places.collect(rows, col, &second.outer, cx)?;
        owners = std::mem::take(&mut places.owners);
    }
    for row in rows.iter().filter(|_| second.outer.is_empty()) {
        crate::probe::hit();
        if let Some(o) = owner_of(row, col)
            && !seen.contains(&o)
        {
            let table = seen_model.growth();
            cx.mem.grow(table)?;
            transient += table;
            seen.insert(o);
            let old = seen_model.inserted();
            cx.mem.shrink(old);
            transient = transient.saturating_sub(old);
            let old = push_growth(
                owners.len(),
                owners.capacity(),
                std::mem::size_of::<Owner>(),
                cx,
            )?;
            let (grew, _) = vec_push_growth(
                owners.len(),
                owners.capacity(),
                std::mem::size_of::<Owner>(),
            );
            transient += grew;
            owners.push(o);
            cx.mem.shrink(old);
            transient = transient.saturating_sub(old);
        }
    }
    drop(seen);
    if owners.is_empty() {
        cx.mem.shrink(transient);
        set_all(rows, col, &empty);
        return Ok(());
    }
    let by_owner = read_section(
        stmt,
        (second, observation_index),
        (&owners, &places.outer),
        &n.columns,
        cx,
        temps,
        opts,
    );
    drop(owners);
    cx.mem.shrink(transient);
    let by_owner = by_owner?;
    for (i, row) in rows.iter_mut().enumerate() {
        let place = places.of_row.get(i).copied().unwrap_or(0);
        let value = match owner_of(row, col).and_then(|o| by_owner.get(&(o, place))) {
            Some(r) => r.clone(),
            None => empty.clone(),
        };
        if let Some(slot) = row.get_mut(col) {
            *slot = QValue::Nested(value.into());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Places {
    owners: Vec<Owner>,
    outer: Vec<Row>,
    of_row: Vec<u32>,
}

impl Places {
    fn collect(
        &mut self,
        rows: &[Row],
        col: usize,
        columns: &[u16],
        cx: &Cx<'_>,
    ) -> Result<(), ExecError> {
        let mut seen: HashMap<(Owner, Vec<crate::key::Key>), u32> = HashMap::new();
        cx.mem
            .grow(vec_block(rows.len(), std::mem::size_of::<u32>()))?;
        self.of_row.reserve_exact(rows.len());
        for row in rows {
            crate::probe::hit();
            let Some(owner) = owner_of(row, col) else {
                self.of_row.push(0);
                continue;
            };
            let values: Row = (columns.iter())
                .map(|c| row.get(usize::from(*c)).cloned().unwrap_or(QValue::Null))
                .collect();
            let keys = (values.iter())
                .map(|v| super::join::key_charged(v, cx))
                .collect::<Result<Vec<_>, _>>()?;
            let next = u32::try_from(self.owners.len())
                .map_err(|_| super::fatal("too many rows with a nested table"))?;
            let place = *seen.entry((owner, keys)).or_insert(next);
            if place == next {
                cx.mem.grow(
                    row_cap_model(&values) + 2 * std::mem::size_of::<(Owner, Row)>() as u64,
                )?;
                self.owners.push(owner);
                self.outer.push(values);
            }
            self.of_row.push(place);
        }
        Ok(())
    }
}

fn owner_of(row: &[QValue], col: usize) -> Option<Owner> {
    match row.get(col) {
        Some(QValue::Ref { table, id }) => Some((*table, *id)),
        _ => None,
    }
}

fn set_all(rows: &mut [Row], col: usize, v: &Arc<NestedResult>) {
    for row in rows.iter_mut() {
        if let Some(slot) = row.get_mut(col) {
            *slot = QValue::Nested(v.clone().into());
        }
    }
}

fn read_section<'a>(
    stmt: &StmtL,
    second: (&NestedRowsL, usize),
    (owners, outer): (&[Owner], &[Row]),
    columns: &[ColumnInfo],
    cx: &mut Cx<'a>,
    temps: Option<&TempTables>,
    opts: PlanOptions,
) -> Result<HashMap<Place, Arc<NestedResult>>, ExecError> {
    let (second, observation_index) = second;
    let seeds = vec_block(owners.len(), std::mem::size_of::<Row>())
        + owners.len() as u64 * vec_block(second.owners.width, crate::model::VALUE_SIZE)
        + 64;
    let _seeds = cx.mem.hold_owned(seeds)?;
    let mut transient = 0;
    let real = Arc::new(ValueRows {
        width: second.owners.width,
        rows: owners
            .iter()
            .enumerate()
            .map(|(i, (table, id))| {
                let mut row = vec![QValue::Ref {
                    table: *table,
                    id: *id,
                }];
                if let Some(values) = outer.get(i) {
                    row.extend(values.iter().cloned());
                    row.push(QValue::Number(Number::from_u64(i as u64)));
                }
                row
            })
            .collect(),
    });
    let rel_bytes = rel_model(&second.rel)?;
    let _logical_copy = cx.mem.hold_owned(rel_bytes)?;
    if let Some(payloads) = &cx.input_payloads {
        payloads.borrow_mut().relation(&second.rel, &cx.mem)?;
    } else if second.requires_calculation_admission
        || crate::accounting_inputs::protected(&second.rel)?
    {
        return Err(super::fatal("unprepared accounting input payloads"));
    }
    let mut rel = second.rel.clone();
    let _plan_copy = crate::accounting_inputs::admit_plan_for_calculation(
        &rel,
        &cx.mem,
        second.requires_calculation_admission,
    )?;
    if !replace_values(&mut rel, &second.owners, &real) {
        return Err(super::fatal(
            "the owners of a nested table are not in its statement",
        ));
    }
    let mut plan = if drive_by_owners(&second.rel, &second.owners, owners.len(), cx)? {
        plan_rel_driven(&rel, stmt.max_depth, cx.src, temps, opts)?
    } else {
        plan_rel(&rel, stmt.max_depth, cx.src, temps, opts)?
    };
    if let Some(obs) = &cx.observation {
        obs.publish_nested(observation_index, &mut plan);
    }
    let mut op = build(&plan);
    let mut groups: HashMap<Place, Vec<(QValue, Row)>> = HashMap::new();
    let mut groups_model = HashModel::new(
        (std::mem::size_of::<Place>() + std::mem::size_of::<Vec<(QValue, Row)>>()) as u64,
    );
    let entry = std::mem::size_of::<(QValue, Row)>();
    while let Some(mut row) = op.next(cx)? {
        crate::probe::hit();
        let Some(owner) = owner_of(&row, 0) else {
            continue;
        };
        let place = match outer.is_empty() {
            true => 0,
            false => match row.pop() {
                Some(QValue::Number(n)) => n
                    .to_i64()
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(u32::MAX),
                _ => return Err(super::fatal("a row of a nested table without its place")),
            },
        };
        let owner = (owner, place);
        cx.mem.grow(row_cap_model(&row))?;
        let tail = row.split_off(2);
        let number = row.pop().unwrap_or(QValue::Null);
        match groups.get_mut(&owner) {
            Some(list) => {
                let old = push_growth(list.len(), list.capacity(), entry, cx)?;
                list.push((number, tail));
                cx.mem.shrink(old);
            }
            None => {
                let (list, _) = vec_push_growth(0, 0, entry);
                let table = groups_model.growth();
                cx.mem.grow(list + table)?;
                transient += table;
                groups.insert(owner, vec![(number, tail)]);
                let old = groups_model.inserted();
                cx.mem.shrink(old);
                transient = transient.saturating_sub(old);
            }
        }
    }
    op.close(cx);
    drop(op);
    drop(plan);
    let out_table = crate::model::hash_table_model(
        crate::model::hash_buckets_for(groups.len()),
        (std::mem::size_of::<Place>() + std::mem::size_of::<Arc<NestedResult>>()) as u64,
    );
    cx.mem.grow(out_table)?;
    transient += out_table;
    let mut out = HashMap::with_capacity(groups.len());
    for (owner, rs) in groups {
        let keyed_entry =
            std::mem::size_of::<((Vec<crate::key::Key>, crate::key::Key), (QValue, Row))>();
        let list = vec_block(rs.capacity(), entry);
        let scratch = vec_block(rs.len(), keyed_entry);
        cx.mem.grow_scratch(scratch)?;
        let order = &second.order;
        let mut keyed = Vec::with_capacity(rs.len());
        for mut e in rs {
            let keys = match order.len() {
                0 => Vec::new(),
                n => {
                    cx.mem
                        .grow_scratch(vec_block(n, std::mem::size_of::<crate::key::Key>()))?;
                    let values = e.1.split_off(e.1.len().saturating_sub(n));
                    (values.iter())
                        .map(|v| super::join::key_charged(v, cx))
                        .collect::<Result<Vec<_>, _>>()?
                }
            };
            keyed.push(((keys, super::join::key_charged(&e.0, cx)?), e));
        }
        keyed.sort_by(|(a, _), (b, _)| {
            let by_order =
                a.0.iter()
                    .zip(&b.0)
                    .zip(order)
                    .map(|((x, y), desc)| match desc {
                        true => y.cmp(x),
                        false => x.cmp(y),
                    });
            by_order
                .fold(std::cmp::Ordering::Equal, |out, next| out.then(next))
                .then_with(|| a.1.cmp(&b.1))
        });
        let rs: Vec<(QValue, Row)> = keyed.into_iter().map(|(_, e)| e).collect();
        cx.mem.release_scratch();
        let rows_vec = vec_block(rs.len(), std::mem::size_of::<Row>());
        cx.mem.grow(columns_model(columns) + 48 + rows_vec)?;
        let nested = Arc::new(NestedResult {
            columns: columns.to_vec(),
            rows: rs.into_iter().map(|(_, r)| r).collect(),
        });
        cx.mem.shrink(list);
        out.insert(owner, nested);
    }
    cx.mem.shrink(transient.saturating_sub(out_table));
    Ok(out)
}

fn rel_model(r: &RelL) -> Result<u64, ExecError> {
    crate::accounting_inputs::structural_model(r)
}

pub const OWNER_SEEK_ROWS: u64 = 32;
pub const MAX_DRIVING_OWNERS: usize = 4096;

fn section_table(r: &RelL, placeholder: &Arc<ValueRows>) -> Option<ibschema::storage::TableId> {
    match r {
        RelL::CheckAccess { input, .. }
        | RelL::Project { input, .. }
        | RelL::SemiJoin { input, .. }
        | RelL::Filter { input, .. } => section_table(input, placeholder),
        RelL::Join { l, r, .. } => match (&**l, &**r) {
            (RelL::Scan { table, .. }, RelL::Values { rows }) if Arc::ptr_eq(rows, placeholder) => {
                Some(*table)
            }
            _ => section_table(l, placeholder).or_else(|| section_table(r, placeholder)),
        },
        _ => None,
    }
}

fn drive_by_owners(
    rel: &RelL,
    placeholder: &Arc<ValueRows>,
    owners: usize,
    cx: &Cx<'_>,
) -> Result<bool, ExecError> {
    if owners == 0 || owners > MAX_DRIVING_OWNERS {
        return Ok(false);
    }
    let Some(table) = section_table(rel, placeholder) else {
        return Ok(false);
    };
    let estimate = cx.src.row_count_estimate(table);
    let prefix = cx
        .src
        .map()
        .try_table(table)
        .and_then(|t| t.key_index.as_ref())
        .map_or(0, |k| k.prefix);
    let areas = if prefix == 0 {
        1
    } else {
        match super::access::data_areas(cx, table, ibschema::storage::IndexId::Id, prefix, false)? {
            Some(areas) => areas.len().max(1),
            None => return Ok(false),
        }
    };
    Ok((owners as u64)
        .saturating_mul(areas as u64)
        .saturating_mul(OWNER_SEEK_ROWS)
        < estimate)
}

fn replace_values(r: &mut RelL, placeholder: &Arc<ValueRows>, real: &Arc<ValueRows>) -> bool {
    match r {
        RelL::Values { rows } if Arc::ptr_eq(rows, placeholder) => {
            *rows = real.clone();
            true
        }
        RelL::CheckAccess { input, .. }
        | RelL::Project { input, .. }
        | RelL::SemiJoin { input, .. }
        | RelL::Filter { input, .. } => replace_values(input, placeholder, real),
        RelL::Join { l, r, .. } => {
            replace_values(l, placeholder, real) || replace_values(r, placeholder, real)
        }
        _ => false,
    }
}
