use std::cmp::Ordering;
use std::collections::BTreeMap;

use bsl_prim::BslDate;
use query_ir::lower::{SliceL, SliceOrder};
use query_ir::{ExecError, QValue};

use super::dbeng_hash::{hash_field, list_order};
use super::{BoxOp, Cx, Op, eval};
use crate::key::Key;
use crate::model::{keys_model, row_cap_model, vec_block};
use crate::plan::{self, Plan};
use crate::register::{RegisterKind, read_register_settings_with_observation};
use crate::source::Row;

type Recorder = (u32, [u8; 16]);
type Position = (i64, Option<Recorder>);
type Boundary = (BslDate, Option<Recorder>, bool);
struct Group {
    position: Position,
    rows: Vec<Row>,
    bytes: u64,
    key_bytes: u64,
    period: i64,
    place: u64,
    line: Option<(Recorder, i64)>,
    hash: Option<u32>,
}

pub struct Slice {
    step: SliceL,
    input: Plan,
    totals: Option<Plan>,
    observation: Option<crate::observe::RegisterObservation>,
    out: Option<std::vec::IntoIter<Group>>,
    rows: std::vec::IntoIter<Row>,
    held: u64,
    rows_extra: u64,
}

fn point(v: &QValue) -> Option<Boundary> {
    let p = match v {
        QValue::Date(d) => (*d, None, true),
        QValue::PointInTime(m) => (m.date, m.recorder(), true),
        QValue::Boundary(b) => {
            let (d, r, _) = point(&b.point)?;
            (d, r, b.include)
        }
        _ => return None,
    };
    (p.0 != BslDate::EMPTY).then_some(p)
}
fn recorder(v: Option<&QValue>) -> Option<Recorder> {
    match v {
        Some(QValue::Ref { table, id }) => Some((*table, *id)),
        _ => None,
    }
}
impl Slice {
    pub(crate) fn new(
        step: SliceL,
        input: Plan,
        totals: Option<Plan>,
        observation: Option<crate::observe::RegisterObservation>,
    ) -> Self {
        Self {
            step,
            input,
            totals,
            observation,
            out: None,
            rows: Vec::new().into_iter(),
            held: 0,
            rows_extra: 0,
        }
    }
    fn run<'a>(&mut self, cx: &mut Cx<'a>) -> Result<(), ExecError> {
        let bound = self
            .step
            .bound
            .as_ref()
            .map(|b| eval(b, &[], cx))
            .transpose()?;
        let boundary = bound.as_ref().and_then(point);
        let settings = read_register_settings_with_observation(
            cx.src,
            self.step.register,
            RegisterKind::Information,
            cx.observation.as_ref(),
        )?;
        if settings.slice_using == Some(false) {
            return Err(super::register::totals_off());
        }
        let no_period = bound
            .as_ref()
            .is_none_or(|b| matches!(b, QValue::Undefined));
        let use_totals = no_period && settings.slice_using != Some(false) && self.totals.is_some();
        let mut selected = if use_totals {
            self.totals.take().unwrap_or(Plan::Empty)
        } else {
            std::mem::replace(&mut self.input, Plan::Empty)
        };
        if let (Some(obs), Some(session)) = (&self.observation, &cx.observation) {
            obs.publish_slice(session, &mut selected);
        }
        let mut input: BoxOp<'a> = plan::build(&selected);
        let mut groups: BTreeMap<Vec<Key>, Group> = BTreeMap::new();
        let mut place = 0u64;
        let result =
            (|| -> Result<(), ExecError> {
                while let Some(row) = input.next(cx)? {
                    cx.tick()?;
                    if self.step.active.is_some_and(|i| {
                        !matches!(row.get(usize::from(i)), Some(QValue::Bool(true)))
                    }) {
                        cx.mem.release_scratch();
                        continue;
                    }
                    let Some(QValue::Date(date)) = row.get(usize::from(self.step.period)) else {
                        return Err(ExecError::Fatal("slice period is not a date".into()));
                    };
                    let rec = self
                        .step
                        .recorder
                        .and_then(|i| recorder(row.get(usize::from(i))));
                    let position = (date.ticks(), rec);
                    place = place.saturating_add(1);
                    if let Some((d, r, include)) = boundary {
                        let cmp = if r.is_some() && self.step.recorder.is_some() {
                            position.cmp(&(d.ticks(), r))
                        } else {
                            date.ticks().cmp(&d.ticks())
                        };
                        let fits = if self.step.first {
                            cmp == Ordering::Greater || (include && cmp == Ordering::Equal)
                        } else {
                            cmp == Ordering::Less || (include && cmp == Ordering::Equal)
                        };
                        if !fits {
                            cx.mem.release_scratch();
                            continue;
                        }
                    }
                    cx.mem.grow_scratch(vec_block(
                        self.step.dimensions.len(),
                        std::mem::size_of::<Key>(),
                    ))?;
                    let mut key = Vec::with_capacity(self.step.dimensions.len());
                    for i in &self.step.dimensions {
                        key.push(super::join::key_charged(
                            row.get(usize::from(*i)).unwrap_or(&QValue::Null),
                            cx,
                        )?);
                    }
                    let bytes = row_cap_model(&row).saturating_add(128);
                    let line = line_of(self.step.order.as_ref(), &row);
                    match groups.get_mut(&key) {
                        Some(group) => {
                            group.period = group.period.min(position.0);
                            group.line = group.line.min(line);
                            let cmp = position.cmp(&group.position);
                            let better = if self.step.first {
                                cmp == Ordering::Less
                            } else {
                                cmp == Ordering::Greater
                            };
                            if better || cmp == Ordering::Equal {
                                cx.mem.grow(bytes)?;
                                self.held = self.held.saturating_add(bytes);
                                if better {
                                    drop(std::mem::take(&mut group.rows));
                                    cx.mem.shrink(group.bytes);
                                    self.held = self.held.saturating_sub(group.bytes);
                                    group.bytes = 0;
                                    group.position = position;
                                }
                                group.bytes = group.bytes.saturating_add(bytes);
                                group.rows.push(row);
                            }
                        }
                        None => {
                            let key_bytes = keys_model(&key).saturating_add(512);
                            let growth = key_bytes.saturating_add(bytes);
                            cx.mem.grow(growth)?;
                            self.held = self.held.saturating_add(growth);
                            let hash = self.step.order.as_ref().and_then(|o| hash_of(o, &row, cx));
                            groups.insert(
                                key,
                                Group {
                                    position,
                                    rows: vec![row],
                                    bytes,
                                    key_bytes,
                                    period: position.0,
                                    place,
                                    line,
                                    hash,
                                },
                            );
                        }
                    }
                    cx.mem.release_scratch();
                }
                Ok(())
            })();
        input.close(cx);
        cx.mem.release_scratch();
        if let Err(error) = result {
            drop(groups);
            self.close(cx);
            return Err(error);
        }
        if use_totals
            && let Some(n) = self.step.top_unordered
            && groups.values().map(|g| g.rows.len() as u64).sum::<u64>() > n
        {
            drop(groups);
            self.close(cx);
            return Err(ExecError::Later {
                what: "Q5c-SliceTopUnordered: ПЕРВЫЕ без порядка над срезом без даты по итогам среза: порядок строк 1С зависит от размещения записей",
                stage: "Q5d",
            });
        }
        let count = vec_block(groups.len(), std::mem::size_of::<Group>()).saturating_mul(2);
        cx.mem.grow(count)?;
        self.held = self.held.saturating_add(count);
        let groups: Vec<Group> = groups.into_values().collect();
        let groups = match self.step.order.as_ref() {
            Some(order) if !(no_period && order.kept) => {
                ordered(groups, order, boundary.is_some(), use_totals, cx)?
            }
            _ => groups,
        };
        self.out = Some(groups.into_iter());
        Ok(())
    }
}

fn line_of(order: Option<&SliceOrder>, row: &Row) -> Option<(Recorder, i64)> {
    let (rec, line) = order?.position?;
    let number = match row.get(usize::from(line)) {
        Some(QValue::Number(n)) => n.trunc_to_i64_saturating(),
        _ => return None,
    };
    Some((recorder(row.get(usize::from(rec)))?, number))
}

fn hash_of(order: &SliceOrder, row: &Row, cx: &Cx<'_>) -> Option<u32> {
    let table = cx.src.map().table(order.table);
    order.dimensions.iter().try_fold(0u32, |h, (at, field)| {
        hash_field(h, table, *field, row.get(usize::from(*at))?)
    })
}

fn apart(hashes: &[u32]) -> bool {
    let mut used = [0u64; 16];
    hashes.len() <= 1024
        && hashes.iter().all(|h| {
            let bucket = h & 1023;
            let bit = 1u64 << (bucket & 63);
            used.get_mut((bucket >> 6) as usize).is_some_and(|word| {
                let free = *word & bit == 0;
                *word |= bit;
                free
            })
        })
}

fn ordered(
    mut groups: Vec<Group>,
    order: &SliceOrder,
    bounded: bool,
    totals: bool,
    cx: &Cx<'_>,
) -> Result<Vec<Group>, ExecError> {
    if !order.by_dimensions {
        if totals {
            if !order.separated && !order.sought {
                groups.sort_by_key(|g| g.place);
            }
        } else if bounded || order.by_period || (order.separated && order.position.is_none()) {
            groups.sort_by_key(|g| g.period);
        } else if order.separated {
            groups.sort_by_key(|g| g.line);
        } else {
            groups.sort_by_key(|g| g.place);
        }
    }
    if totals {
        return Ok(groups);
    }
    let Some(hashes) = groups.iter().map(|g| g.hash).collect::<Option<Vec<u32>>>() else {
        return Ok(groups);
    };
    if apart(&hashes) {
        return Ok(groups);
    }
    let list = list_order(&hashes, &cx.mem)?;
    let mut from: Vec<Option<Group>> = groups.into_iter().map(Some).collect();
    Ok(list
        .into_iter()
        .filter_map(|i| from.get_mut(i).and_then(Option::take))
        .collect())
}
impl<'a> Op<'a> for Slice {
    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if self.out.is_none() {
            self.run(cx)?;
        }
        loop {
            if let Some(row) = self.rows.next() {
                let mut release = row_cap_model(&row);
                if self.rows.len() == 0 {
                    self.rows = Vec::new().into_iter();
                    release = release.saturating_add(std::mem::take(&mut self.rows_extra));
                }
                cx.mem.shrink(release);
                self.held = self.held.saturating_sub(release);
                return Ok(Some(row));
            }
            match self.out.as_mut().and_then(Iterator::next) {
                Some(g) => {
                    cx.mem.shrink(g.key_bytes);
                    self.held = self.held.saturating_sub(g.key_bytes);
                    self.rows_extra = (g.rows.len() as u64).saturating_mul(128);
                    self.rows = g.rows.into_iter();
                }
                None => {
                    self.close(cx);
                    return Ok(None);
                }
            }
        }
    }
    fn close(&mut self, cx: &mut Cx<'a>) {
        self.out = None;
        self.rows = Vec::new().into_iter();
        cx.mem.shrink(self.held);
        self.held = 0;
        self.rows_extra = 0;
    }
}
