use super::super::{fatal, value};
use super::{FirstCursor, Slot, cancel, copy, ext1, slot};
use crate::ops::accounting_balance::owned::{PaidRow, PaidVec, output};
use crate::ops::{Cx, access};
use crate::source::{Row, RowIter};
use bsl_prim::{BslDate, Number};
use ibschema::logical::TypeCode;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, StorageMap, TableId, TableInfo};
use query_ir::ir::raw_layout as raw;
use query_ir::lower::{BalanceAreasL, BalanceRowsL};
use query_ir::{ExecError, QValue};
use std::ops::Bound;

struct Table {
    table: TableId,
    index: IndexId,
    dims: Vec<FieldId>,
    values: Vec<FieldId>,
    resources: Vec<FieldId>,
    read: Vec<FieldId>,
}

pub(crate) fn serves(
    step: &BalanceRowsL,
    register: ibschema::values::Uuid16,
    map: &StorageMap,
) -> bool {
    tables(step, register, map).is_some()
}

fn tables(
    step: &BalanceRowsL,
    register: ibschema::values::Uuid16,
    map: &StorageMap,
) -> Option<Vec<Table>> {
    let ext = step.ext1.as_deref()?;
    let served = step.date.is_none()
        && step.end.is_none()
        && !step.secured
        && step.policy_fields.is_empty()
        && ext.requested_kinds.is_none()
        && ext.value_check.string.is_none()
        && (step.dims.iter()).all(|d| d.main.first() == d.main.last() && !d.nullable)
        && (step.resources.iter())
            .all(|r| r.main.first() == r.main.last() && r.null_zero == [false; 2]);
    if !served {
        return None;
    }
    let object = map.object(register)?;
    let mut tables = Vec::new();
    for k in 0..=u32::from(u8::MAX) {
        let name = role::totals_by_accounts(k);
        let Some((_, table)) = object.service.iter().find(|(p, _)| *p == name) else {
            break;
        };
        tables.push(Table::new(step, *table, map.try_table(*table)?, k)?);
    }
    (!tables.is_empty()).then_some(tables)
}

pub(in crate::ops) struct Totals<'a> {
    period: BslDate,
    tables: Vec<Table>,
    areas: PaidVec<PaidVec<QValue>>,
    kinds: Option<PaidVec<u8>>,
    account: usize,
    rows: Option<RowIter<'a>>,
}

impl<'a> Totals<'a> {
    pub(in crate::ops) fn new(
        step: &BalanceRowsL,
        register: ibschema::values::Uuid16,
        period: BslDate,
        cx: &mut Cx<'a>,
    ) -> Result<Option<Self>, ExecError> {
        let Some(tables) = tables(step, register, cx.src.map()) else {
            return Ok(None);
        };
        let mut areas = PaidVec::new(tables.len(), &cx.mem)?;
        for table in &tables {
            let Some(area) = table.area(step, cx)? else {
                return Ok(None);
            };
            areas.push(area, &cx.mem)?;
        }
        Ok(Some(Self {
            period,
            tables,
            areas,
            kinds: None,
            account: 0,
            rows: None,
        }))
    }

    pub(super) fn serve(
        &mut self,
        step: &BalanceRowsL,
        kinds: PaidVec<u8>,
        slots: &[Slot],
        flags: Option<&[bool]>,
    ) -> bool {
        let count = (step.ext1.as_deref()).map_or(0, |e| e.ext_flag_fields.len());
        let accounted = slots.iter().enumerate().all(|(at, kind)| {
            !matches!(kind, Slot::Balance(_))
                || (step.resources.iter().filter_map(|r| r.ext_flag)).all(|f| {
                    let at = at * count + usize::from(f);
                    flags.and_then(|flags| flags.get(at)) == Some(&true)
                })
        });
        let tables = kinds.iter().all(|k| usize::from(*k) < self.tables.len());
        self.kinds = Some(kinds);
        accounted && tables
    }
}

impl Table {
    fn new(step: &BalanceRowsL, table: TableId, info: &TableInfo, kinds: u32) -> Option<Self> {
        let account = info.field_by_std(StdField::Account)?;
        let period = info.field_by_std(StdField::Period)?;
        let separators = info.separators.len();
        let index = info.indexes.iter().position(|ix| {
            !ix.absent
                && (ix.fields.iter().zip(&info.separators)).all(|(f, sep)| *f == sep.field)
                && ix.fields.get(separators..separators + 2) == Some(&[account, period][..])
        })?;
        let field_of = |md: ibschema::values::Uuid16| {
            let at = (info.fields.iter())
                .position(|f| f.md == Some(md) && f.std.is_none() && f.side.is_none())?;
            u16::try_from(at).ok().map(FieldId)
        };
        let dims: Vec<FieldId> = (step.dims.iter())
            .map(|d| field_of(d.metadata))
            .collect::<Option<_>>()?;
        let string = |f: &FieldId| {
            (info.field(*f)).is_none_or(|fi| fi.types.iter().any(|t| t.code == TypeCode::S))
        };
        if dims.iter().any(string) {
            return None;
        }
        let resources: Vec<FieldId> = (step.resources.iter())
            .map(|r| field_of(r.metadata))
            .collect::<Option<_>>()?;
        let values: Vec<FieldId> = (1..=kinds)
            .map(|i| info.field_by_name(&StdField::Value.numbered(i)))
            .collect::<Option<_>>()?;
        let read = [account, period]
            .into_iter()
            .chain(info.separators.iter().map(|s| s.field))
            .chain([&dims, &values, &resources].into_iter().flatten().copied())
            .collect();
        Some(Self {
            table,
            index: IndexId::Named(u16::try_from(index).ok()?),
            dims,
            values,
            resources,
            read,
        })
    }

    fn area(
        &self,
        step: &BalanceRowsL,
        cx: &mut Cx<'_>,
    ) -> Result<Option<PaidVec<QValue>>, ExecError> {
        let map = cx.src.map();
        let separators = (map.try_table(self.table)).map_or(&[][..], |i| &i.separators);
        let mut area = PaidVec::new(separators.len(), &cx.mem)?;
        if separators.is_empty() {
            return Ok(Some(area));
        }
        match &step.areas {
            BalanceAreasL::None => return Ok(None),
            BalanceAreasL::Exact(t) => {
                for sep in separators {
                    let entry =
                        (t.main.iter()).find(|e| e.common_attribute == sep.common_attribute);
                    match entry.map(|e| &e.value) {
                        Some(v @ (QValue::Number(_) | QValue::Ref { .. } | QValue::Bool(_))) => {
                            area.push(v.clone(), &cx.mem)?;
                        }
                        _ => return Ok(None),
                    }
                }
            }
            BalanceAreasL::Unseparated(_) => {
                let areas =
                    access::data_areas(cx, self.table, self.index, separators.len(), false)?;
                let one = match &areas {
                    Some(areas) if areas.len() == 1 => areas.front(),
                    Some(areas) if areas.is_empty() => None,
                    _ => return Ok(None),
                };
                for v in one.into_iter().flatten() {
                    area.push(v.clone(), &cx.mem)?;
                }
            }
        }
        Ok(Some(area))
    }

    fn open<'a>(
        &self,
        area: &[QValue],
        account: QValue,
        period: BslDate,
        cx: &Cx<'a>,
    ) -> Result<Option<RowIter<'a>>, ExecError> {
        let separators = (cx.src.map().try_table(self.table)).map_or(0, |i| i.separators.len());
        if area.len() != separators {
            return Ok(None);
        }
        let mut key = PaidVec::new(separators + 2, &cx.mem)?;
        for v in area {
            key.push(v.clone(), &cx.mem)?;
        }
        key.push(account, &cx.mem)?;
        key.push(QValue::Date(period), &cx.mem)?;
        let at = Bound::Included(key.as_slice());
        let rows = (cx.src).range_fields(self.table, self.index, at, at, false, &self.read)?;
        Ok(Some(rows))
    }
}

fn balance(row: &Row, field: FieldId) -> Result<Option<&QValue>, ExecError> {
    match value(row, field)? {
        QValue::Null => Ok(None),
        QValue::Number(n) if n.is_zero() => Ok(None),
        v @ QValue::Number(_) => Ok(Some(v)),
        _ => Err(fatal("a balance of the totals is not numeric")),
    }
}

impl<'a> FirstCursor<'a> {
    pub(super) fn next_total(
        &mut self,
        step: &BalanceRowsL,
        cx: &mut Cx<'a>,
    ) -> Result<Option<Row>, ExecError> {
        let closed = || fatal("closed subconto cursor");
        let ext = ext1(step)?;
        let totals = self.totals.as_mut().ok_or_else(closed)?;
        let accounts = self.accounts.as_ref().ok_or_else(closed)?;
        let slots = self.slots.as_ref().ok_or_else(closed)?;
        loop {
            cancel(cx)?;
            cx.tick()?;
            let Some(entry) = accounts.get(totals.account).copied() else {
                return Ok(None);
            };
            let kinds = totals.kinds.as_ref().and_then(|k| k.get(totals.account));
            let k = kinds.map_or(usize::MAX, |k| usize::from(*k));
            let (Some(table), Some(area)) = (totals.tables.get(k), totals.areas.get(k)) else {
                return Err(fatal("no table of the totals"));
            };
            let account = QValue::Ref {
                table: step.inputs.ref_table,
                id: entry.id,
            };
            if totals.rows.is_none() {
                totals.rows = table.open(area, account.clone(), totals.period, cx)?;
            }
            let next = totals.rows.as_mut().and_then(Iterator::next).transpose()?;
            let Some(row) = next else {
                totals.rows = None;
                totals.account += 1;
                continue;
            };
            let paid = PaidRow::import(row, cx)?;
            let mut any = false;
            for f in table.resources.iter() {
                any |= balance(&paid.row, *f)?.is_some();
            }
            if !any {
                continue;
            }
            let (dim_count, slot_count) = (step.dims.len(), ext.slots.len());
            let dims = 2 + dim_count + slot_count;
            let base = raw::width(dims, step.resources.len());
            let signal = step.chart_layout.is_some_and(|l| l.signal.is_some());
            let width = base + usize::from(signal);
            let mut owners = PaidVec::new(0, &cx.mem)?;
            let mut out = PaidVec::new(width, &cx.mem)?;
            for _ in 0..width {
                out.push(QValue::Null, &cx.mem)?;
            }
            *slot(&mut out, raw::DIMS)? = account;
            let kind = if step.account_cond_kind {
                self.uniform_kind
            } else if step.accounts_read.least_ext_key.is_some() {
                2
            } else {
                entry.kind
            };
            *slot(&mut out, raw::DIMS + 1)? = QValue::Number(Number::from(u32::from(kind)));
            for (pos, f) in table.dims.iter().enumerate() {
                *slot(&mut out, raw::DIMS + 2 + pos)? =
                    copy(value(&paid.row, *f)?, false, &mut owners, cx)?;
            }
            let of_account = totals.account * slot_count;
            for (pos, asked) in ext.slots.iter().enumerate() {
                if !matches!(slots.get(of_account + pos), Some(Slot::Balance(_))) {
                    continue;
                }
                let f = (usize::from(asked.ordinal).checked_sub(1))
                    .and_then(|i| table.values.get(i))
                    .ok_or_else(|| fatal("a kind without a value in the totals"))?;
                *slot(&mut out, raw::DIMS + 2 + dim_count + pos)? =
                    copy(value(&paid.row, *f)?, false, &mut owners, cx)?;
            }
            for (i, f) in table.resources.iter().enumerate() {
                *slot(&mut out, raw::component(dims, i, raw::BALANCE))? =
                    match balance(&paid.row, *f)? {
                        Some(v) => copy(v, false, &mut owners, cx)?,
                        None => QValue::Number(Number::zero()),
                    };
            }
            if signal {
                *slot(&mut out, base)? =
                    QValue::Bool(entry.signal.ok_or_else(|| fatal("missing chart signal"))?);
            }
            let row = output(out, cx)?;
            drop(owners);
            return Ok(Some(row));
        }
    }
}
