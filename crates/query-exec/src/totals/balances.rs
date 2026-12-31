use super::builder::{BuilderOrderKeys, BuilderVec, stable_sort_paid};
use super::payload::{PaidValue, PaidVec};
use super::{
    Builder, ExecEnv, ExecError, Group, KeySource, PaidRow, cell_of, compare_keys, fatal, later,
    prepaid_vec, type_rank,
};
use crate::coll::ExecCollation;
use crate::model::VALUE_SIZE;
use crate::ops::MemBudget;
use crate::source::Row;
use bsl_prim::Number;
use query_ir::totals::{ArithOp, BalanceAgg, Balances, Net, NetKind, StoredKind};
use query_ir::{ExecError as Error, QValue};

pub(super) struct Carried<'m, 'a> {
    row: PaidRow<'m, 'a>,
    keys: u32,
    blank: bool,
}

const STABLE_ROWS: usize = 32;
const NO_RANK: u32 = u32::MAX;
const WALK_BYTES: u64 = 1 << 30;
const AMBIGUOUS: &str = "ИТОГИ по остаткам: разные остатки одного периода";

pub(super) struct Ends<'m, 'a> {
    first: BuilderVec<'m, 'a, u32>,
    last: BuilderVec<'m, 'a, u32>,
}

impl Ends<'_, '_> {
    pub(super) fn of(&self, balances: &Balances, agg: usize) -> Option<&[u32]> {
        let of = balances.aggs.iter().find(|a| a.agg == agg)?;
        Some(if of.opening {
            self.first.as_slice()
        } else {
            self.last.as_slice()
        })
    }
}

struct Placed {
    row: u32,
    group: usize,
    keys: u32,
    periods: u32,
}

pub(super) struct Ranks<'m, 'a> {
    keys: BuilderVec<'m, 'a, u32>,
    periods: BuilderVec<'m, 'a, u32>,
}

impl<'b, 'e> Builder<'b, 'e> {
    pub(super) fn at(&self, row: u32, column: usize) -> Option<&QValue> {
        cell(self.rows, &self.carried, row, column)
    }

    pub(super) fn row(&self, row: u32) -> Option<&Row> {
        let i = row as usize;
        self.rows.get(i).or_else(|| {
            let i = i.checked_sub(self.rows.len())?;
            self.carried.get(i).map(|c| &c.row.row)
        })
    }

    pub(super) fn is_carried(&self, row: u32) -> bool {
        row as usize >= self.rows.len()
    }

    fn is_blank(&self, row: u32) -> bool {
        let i = (row as usize).checked_sub(self.rows.len());
        i.is_some_and(|i| self.carried.get(i).is_some_and(|c| c.blank))
    }

    pub(super) fn balance_period(&self, column: usize) -> bool {
        self.spec
            .balances
            .as_ref()
            .is_some_and(|b| b.periods.contains(&column) && !b.aggs.is_empty())
    }

    pub(super) fn drop_carried_groups(
        &mut self,
        groups: &mut BuilderVec<'b, 'e, Group<'b, 'e>>,
        periods: bool,
    ) -> Result<(), ExecError> {
        if self.carried.is_empty() {
            return Ok(());
        }
        let mut kept = BuilderVec::new(groups.len(), self.mem, self.env)?;
        while let Some(group) = groups.pop() {
            let hidden = |r: &u32| match periods {
                true => self.is_carried(*r),
                false => self.is_blank(*r),
            };
            if !group.rows.iter().all(hidden) {
                kept.push(group, self.env)?;
            }
        }
        while let Some(group) = kept.pop() {
            groups.push(group, self.env)?;
        }
        Ok(())
    }

    pub(super) fn split_carried_groups(
        &mut self,
        groups: &mut BuilderVec<'b, 'e, Group<'b, 'e>>,
    ) -> Result<usize, ExecError> {
        if self.carried.is_empty() {
            return Ok(groups.len());
        }
        let mut shown = BuilderVec::new(groups.len(), self.mem, self.env)?;
        let mut blank = BuilderVec::new(0, self.mem, self.env)?;
        while let Some(group) = groups.pop() {
            match group.rows.iter().all(|r| self.is_blank(*r)) {
                true => blank.push(group, self.env)?,
                false => shown.push(group, self.env)?,
            }
        }
        let count = shown.len();
        for part in [&mut shown, &mut blank] {
            while let Some(group) = part.pop() {
                groups.push(group, self.env)?;
            }
        }
        Ok(count)
    }

    fn columns_of(
        &self,
        row: u32,
        columns: impl Iterator<Item = usize>,
        count: usize,
    ) -> Result<BuilderOrderKeys<'b, 'e>, ExecError> {
        let mut keys = BuilderOrderKeys::new(count, self.mem, self.env)?;
        for column in columns {
            let value = self.at(row, column).unwrap_or(&QValue::Null);
            let rank = type_rank(self.spec, value);
            keys.push(rank.as_ref().unwrap_or(value), self.coll, self.env)?;
        }
        Ok(keys)
    }

    pub(super) fn arranged(&self) -> bool {
        self.spec.balances.as_ref().is_some_and(|b| b.arranged)
    }

    pub(super) fn arranged_rows(
        &mut self,
        rows: &[u32],
    ) -> Result<Option<BuilderVec<'b, 'e, u32>>, ExecError> {
        let Some(balances) = self.spec.balances.as_ref().filter(|b| b.arranged) else {
            return Ok(None);
        };
        if rows.len() < 2 {
            return Ok(None);
        }
        let placed = self.placed(balances, rows.iter().map(|r| (*r, 0)), rows.len())?;
        let mut out = BuilderVec::new(placed.len(), self.mem, self.env)?;
        for p in placed.iter() {
            out.push(p.row, self.env)?;
        }
        Ok(Some(out))
    }

    fn rank(&mut self, columns: &[usize]) -> Result<BuilderVec<'b, 'e, u32>, ExecError> {
        let subset = self.subset;
        let mut order: BuilderVec<'b, 'e, (u32, BuilderOrderKeys<'b, 'e>)> =
            BuilderVec::new(subset.len(), self.mem, self.env)?;
        for &row in subset {
            self.tick()?;
            let keys = self.columns_of(row, columns.iter().copied(), columns.len())?;
            order.push((row, keys), self.env)?;
        }
        stable_sort_paid(&mut order, self.mem, self.env, |a, b| {
            compare_keys(&a.1, &b.1, &[])
        })?;
        let mut ranks = BuilderVec::new(self.rows.len(), self.mem, self.env)?;
        for _ in 0..self.rows.len() {
            ranks.push(NO_RANK, self.env)?;
        }
        let mut rank = 0u32;
        let mut before: Option<&BuilderOrderKeys<'_, '_>> = None;
        for (row, keys) in order.iter() {
            if before.is_some_and(|b| compare_keys(b, keys, &[]).is_ne()) {
                rank = rank.saturating_add(1);
            }
            before = Some(keys);
            if let Some(slot) = ranks.get_mut(*row as usize) {
                *slot = rank;
            }
        }
        Ok(ranks)
    }

    fn placed(
        &mut self,
        balances: &Balances,
        rows: impl Iterator<Item = (u32, usize)>,
        count: usize,
    ) -> Result<BuilderVec<'b, 'e, Placed>, ExecError> {
        if self.ranks.is_none() {
            let keys = self.rank(&balances.keys)?;
            let periods = self.rank(&balances.periods)?;
            self.ranks = Some(Ranks { keys, periods });
        }
        let mut placed = BuilderVec::new(count, self.mem, self.env)?;
        for (row, group) in rows {
            self.tick()?;
            let at = row as usize;
            let own = |ranks: &BuilderVec<'_, '_, u32>| {
                ranks.get(at).copied().filter(|rank| *rank != NO_RANK)
            };
            let ranks = self.ranks.as_ref();
            let of = ranks.and_then(|r| own(&r.keys).zip(own(&r.periods)));
            let carried = || {
                let row = self.carried.get(at.checked_sub(self.rows.len())?)?;
                Some((row.keys, NO_RANK))
            };
            let Some((keys, periods)) = of.or_else(carried) else {
                return Err(fatal("a row of balances without its place"));
            };
            placed.push(
                Placed {
                    row,
                    group,
                    keys,
                    periods,
                },
                self.env,
            )?;
        }
        stable_sort_paid(&mut placed, self.mem, self.env, |a, b| {
            (a.keys, a.group, a.periods).cmp(&(b.keys, b.group, b.periods))
        })?;
        Ok(placed)
    }

    pub(super) fn ends(
        &mut self,
        rows: &[u32],
        ctx: &[(usize, QValue)],
        level: bool,
    ) -> Result<Option<Ends<'b, 'e>>, ExecError> {
        let Some(balances) = self.spec.balances.as_ref() else {
            return Ok(None);
        };
        let free = |p: &usize| ctx.iter().all(|(c, _)| c != p);
        if balances.aggs.is_empty() || !(level || balances.periods.iter().any(free)) {
            return Ok(None);
        }
        if rows.len() < 2 {
            return Ok(None);
        }
        let placed = self.placed(balances, rows.iter().map(|r| (*r, 0)), rows.len())?;
        let mut first = BuilderVec::new(0, self.mem, self.env)?;
        let mut last = BuilderVec::new(0, self.mem, self.env)?;
        for (i, p) in placed.iter().enumerate() {
            let starts = |other: Option<&Placed>| other.is_none_or(|o| o.keys != p.keys);
            let before = i.checked_sub(1).and_then(|i| placed.get(i));
            let after = placed.get(i + 1);
            if starts(before) {
                first.push(p.row, self.env)?;
                self.told(&placed, i, &|a| a.opening.then_some(a.column))?;
            }
            if starts(after) {
                last.push(p.row, self.env)?;
                self.told(&placed, i, &|a| (!a.opening).then_some(a.column))?;
            }
        }
        Ok(Some(Ends { first, last }))
    }

    fn told(
        &self,
        placed: &[Placed],
        at: usize,
        wanted: &dyn Fn(&BalanceAgg) -> Option<usize>,
    ) -> Result<(), ExecError> {
        let (Some(balances), Some(end)) = (self.spec.balances.as_ref(), placed.get(at)) else {
            return Ok(());
        };
        if self.rows.len() <= STABLE_ROWS {
            return Ok(());
        }
        let same = |o: &&Placed| (o.group, o.keys, o.periods) == (end.group, end.keys, end.periods);
        let before = placed.get(..at).unwrap_or_default().iter().rev();
        let after = placed.get(at + 1..).unwrap_or_default().iter();
        for other in before.take_while(same).chain(after.take_while(same)) {
            let differs = |c: usize| self.at(other.row, c) != self.at(end.row, c);
            if balances.aggs.iter().filter_map(wanted).any(differs) {
                return Err(later(AMBIGUOUS));
            }
        }
        Ok(())
    }

    pub(super) fn carry(
        &mut self,
        column: usize,
        groups: &mut BuilderVec<'b, 'e, Group<'b, 'e>>,
        ctx: &[(usize, QValue)],
    ) -> Result<(), ExecError> {
        let Some(balances) = self.spec.balances.as_ref() else {
            return Ok(());
        };
        let mut order: BuilderVec<'b, 'e, (usize, BuilderOrderKeys<'b, 'e>)> =
            BuilderVec::new(groups.len(), self.mem, self.env)?;
        let mut count = 0usize;
        for (i, group) in groups.iter().enumerate() {
            let mut key = BuilderOrderKeys::new(1, self.mem, self.env)?;
            key.push(&group.value, self.coll, self.env)?;
            order.push((i, key), self.env)?;
            count += group.rows.len();
        }
        stable_sort_paid(&mut order, self.mem, self.env, |a, b| {
            compare_keys(&a.1, &b.1, &[])
        })?;
        let mut rows = BuilderVec::new(count, self.mem, self.env)?;
        for (at, (i, _)) in order.iter().enumerate() {
            for &row in groups.get(*i).map_or(&[][..], |g| g.rows.as_slice()) {
                rows.push((row, at), self.env)?;
            }
        }
        let placed = self.placed(balances, rows.iter().copied(), rows.len())?;
        let base = self.rows.len() + self.carried.len();
        let mut places: BuilderVec<'b, 'e, u32> = BuilderVec::new(0, self.mem, self.env)?;
        let mut start = 0;
        while let Some(head) = placed.get(start) {
            let same = |p: &&Placed| p.keys == head.keys;
            let len = placed.iter().skip(start).take_while(same).count();
            let rows = placed.iter().skip(start).take(len).map(|p| p.row);
            let place = rows.min().unwrap_or(u32::MAX);
            let mut source = (head.row, true);
            let mut from = start;
            let mut asked = None;
            let mut next = start;
            for (at, (i, _)) in order.iter().enumerate() {
                let mut own = false;
                while let Some(p) = placed
                    .get(next)
                    .filter(|p| next < start + len && p.group == at)
                {
                    source = (p.row, false);
                    from = next;
                    own = true;
                    next += 1;
                }
                if own {
                    continue;
                }
                self.tick()?;
                if asked != Some(from) {
                    let opens = source.1;
                    self.told(&placed, from, &|a| match a.opening == opens {
                        true => Some(a.column),
                        false => a.pair,
                    })?;
                    asked = Some(from);
                }
                let Some(value) = groups.get(*i).map(|g| &g.value) else {
                    return Err(fatal("a level of periods without its group"));
                };
                let mut row = self.carried_row(balances, source, column, value, ctx)?;
                row.keys = head.keys;
                let id = u32::try_from(self.rows.len() + self.carried.len())
                    .map_err(|_| fatal("too many rows"))?;
                self.carried.push(row, self.env)?;
                places.push(place, self.env)?;
                if let Some(group) = groups.get_mut(*i) {
                    group.rows.push(id, self.env)?;
                }
            }
            start += len;
        }
        if balances.arranged {
            let place = |r: &u32| {
                let at = (*r as usize).checked_sub(base);
                at.and_then(|i| places.get(i)).copied().unwrap_or(*r)
            };
            for group in groups.iter_mut() {
                stable_sort_paid(&mut group.rows, self.mem, self.env, |a, b| {
                    place(a).cmp(&place(b))
                })?;
            }
        }
        Ok(())
    }

    fn carried_row(
        &self,
        balances: &Balances,
        (from, opens): (u32, bool),
        column: usize,
        period: &QValue,
        ctx: &[(usize, QValue)],
    ) -> Result<Carried<'b, 'e>, ExecError> {
        let width = self.row(from).map_or(0, Vec::len);
        let mut row = PaidRow::nulls(width, self.mem, self.env)?;
        let mut charges = PaidVec::new(width, self.mem, Some(self.env))?;
        for _ in 0..width {
            charges.push(0u64)?;
        }
        let mut set = |row: &mut PaidRow<'b, 'e>, column, value: &QValue| {
            row.set(
                column,
                PaidValue::copy(value, self.mem, Some(self.env))?,
                &mut charges,
            )
        };
        let value = |column| self.at(from, column).unwrap_or(&QValue::Null);
        for &key in &balances.keys {
            set(&mut row, key, value(key))?;
        }
        for order in &self.spec.order {
            if let KeySource::FirstRow { column, point } | KeySource::Point { column, point } =
                order.source
                && let Some(of) = self.spec.points.get(point).and_then(|p| p.column)
                && balances.keys.contains(&of)
            {
                set(&mut row, column, value(column))?;
            }
        }
        for (fixed, value) in ctx {
            set(&mut row, *fixed, value)?;
        }
        set(&mut row, column, period)?;
        let mut blank = true;
        for agg in &balances.aggs {
            let Some(pair) = agg.pair else {
                return Err(fatal("a balance of a level of periods without its pair"));
            };
            let (opening, closing) = if agg.opening {
                (agg.column, pair)
            } else {
                (pair, agg.column)
            };
            let balance = value(if opens { opening } else { closing });
            blank &= match balance {
                QValue::Null => true,
                QValue::Number(n) => n.is_zero(),
                _ => false,
            };
            set(&mut row, opening, balance)?;
            set(&mut row, closing, balance)?;
        }
        Ok(Carried {
            row,
            keys: 0,
            blank,
        })
    }

    fn stored_side(
        &self,
        balances: &Balances,
        account: &QValue,
    ) -> Result<Option<Side>, ExecError> {
        let (Some(StoredKind::Bound(table, field)), Some(source)) =
            (balances.stored_kind, self.src)
        else {
            return Err(later("ИТОГИ: вид счета-родителя"));
        };
        let row = source.get_by_id_fields(table, account, &[field])?;
        let Some(row) = row else {
            return Ok(Some(Side::Debit));
        };
        Ok(side(row.get(usize::from(field.0))))
    }

    fn told_by_rows(&self, net: &Net, row: &PaidRow<'b, 'e>) -> Result<(), ExecError> {
        let zero = Number::from_u64(0);
        let value = |c: usize| match row.row.get(c) {
            Some(QValue::Number(n)) => n.clone(),
            _ => zero.clone(),
        };
        let (debit, credit) = (value(net.debit), value(net.credit));
        let other = match (debit < zero, credit < zero) {
            (true, false) if credit.is_zero() => net.credit,
            (false, true) if debit.is_zero() => net.debit,
            _ => return Ok(()),
        };
        let told = (0..self.rows.len())
            .filter_map(|r| u32::try_from(r).ok())
            .any(|r| matches!(self.at(r, other), Some(QValue::Number(n)) if !n.is_zero()));
        match told {
            true => Ok(()),
            false => Err(later(
                "ИТОГИ по остаткам Дт и Кт: отрицательный остаток с условием на счет без счета в запросе",
            )),
        }
    }

    fn first_sides(&self, kind: usize) -> [bool; 3] {
        if let Some(sides) = self.first_sides.get() {
            return sides;
        }
        let known = |row: u32| {
            self.spec.order.iter().any(|order| match order.source {
                KeySource::Row(c)
                | KeySource::FirstRow { column: c, .. }
                | KeySource::Point { column: c, .. } => {
                    cell_of(self.rows, 0, c) != cell_of(self.rows, row, c)
                }
                KeySource::Null => false,
            })
        };
        let mut sides = [false; 3];
        for row in (0..self.rows.len()).filter_map(|row| u32::try_from(row).ok()) {
            if known(row) {
                break;
            }
            let of = side(cell_of(self.rows, row, kind));
            for (slot, side) in sides.iter_mut().zip(SIDES) {
                *slot |= side == of;
            }
        }
        self.first_sides.set(Some(sides));
        sides
    }

    pub(super) fn net(
        &self,
        row: &mut PaidRow<'b, 'e>,
        rows: &[u32],
        ctx: &[(usize, QValue)],
        charges: &mut [u64],
    ) -> Result<(), ExecError> {
        let Some(balances) = self.spec.balances.as_ref() else {
            return Ok(());
        };
        for net in &balances.nets {
            let kind = match net.kind {
                NetKind::Both => None,
                NetKind::First(kind) => side(cell_of(self.rows, 0, kind)),
                NetKind::Condition => {
                    self.told_by_rows(net, row)?;
                    None
                }
                NetKind::Account { kind, account } => {
                    match ctx.iter().find(|(c, _)| *c == account) {
                        None => None,
                        Some((_, value)) => {
                            let of =
                                |r: &&u32| self.at(**r, account).unwrap_or(&QValue::Null) == value;
                            match rows.iter().find(of) {
                                Some(row) => match self.at(*row, kind) {
                                    None | Some(QValue::Null) => Some(Side::Debit),
                                    kind => side(kind),
                                },
                                None => self.stored_side(balances, value)?,
                            }
                        }
                    }
                }
            };
            let (Some(debit), Some(credit)) = (row.row.get(net.debit), row.row.get(net.credit))
            else {
                continue;
            };
            let zero = QValue::Number(Number::from_u64(0));
            let number = |v: &QValue| match v {
                QValue::Null => zero.clone(),
                v => v.clone(),
            };
            let (debit, credit) = (number(debit), number(credit));
            let less = |a: &QValue, b: &QValue| match (a, b) {
                (QValue::Number(a), QValue::Number(b)) => a < b,
                _ => false,
            };
            let debited = |kind: Option<Side>| {
                kind.map_or_else(|| !less(&debit, &credit), |side| side == Side::Debit)
            };
            let on_debit = debited(kind);
            if let NetKind::First(kind) = net.kind
                && debit != credit
                && (self.first_sides(kind).iter().zip(SIDES))
                    .any(|(may, side)| *may && debited(side) != on_debit)
            {
                return Err(later(
                    "ИТОГИ по остаткам Дт и Кт: порядок не определяет первый счет",
                ));
            }
            let (from, to, a, b) = if on_debit {
                (net.credit, net.debit, &debit, &credit)
            } else {
                (net.debit, net.credit, &credit, &debit)
            };
            let difference = super::payload::binary(
                ArithOp::Sub,
                a,
                b,
                self.env.max_number_limbs,
                &self.div_zero,
                self.mem,
                Some(self.env),
            )?;
            row.set(to, difference, charges)?;
            row.set(
                from,
                PaidValue::copy(&zero, self.mem, Some(self.env))?,
                charges,
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Debit,
    Credit,
}

const SIDES: [Option<Side>; 3] = [None, Some(Side::Debit), Some(Side::Credit)];

fn side(kind: Option<&QValue>) -> Option<Side> {
    let index = match kind? {
        QValue::SysEnum(ty, place) => {
            Some(i64::from(query_ir::value::sys_enum_number(*ty, *place)))
        }
        QValue::Number(n) => n.to_i64(),
        _ => return None,
    };
    match index? {
        0 => Some(Side::Debit),
        1 => Some(Side::Credit),
        _ => None,
    }
}

pub(super) fn cell<'r>(
    rows: &'r [Row],
    carried: &'r [Carried<'_, '_>],
    row: u32,
    column: usize,
) -> Option<&'r QValue> {
    match (row as usize).checked_sub(rows.len()) {
        None => cell_of(rows, row, column),
        Some(i) => carried.get(i).and_then(|c| c.row.row.get(column)),
    }
}

impl<'m, 'a> PaidRow<'m, 'a> {
    pub(super) fn nulls(
        width: usize,
        mem: &'m MemBudget<'a>,
        env: &ExecEnv<'_>,
    ) -> Result<Self, Error> {
        let backing = crate::model::size_vec(width, VALUE_SIZE)?;
        mem.check_value(backing)?;
        let values = prepaid_vec(width, mem, env)?;
        let mut row = PaidRow {
            row: values,
            mem,
            backing,
            payload: 0,
        };
        row.resize(width, QValue::Null);
        Ok(row)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn carried_totals(
    spec: &super::TotalsSpec,
    rows: &[Row],
    subset: &[u32],
    ctx: &[(usize, QValue)],
    point: usize,
    added: &[QValue],
    coll: ExecCollation<'_>,
    limbs: u64,
) -> Result<Vec<Row>, ExecError> {
    super::detached_within(limbs, WALK_BYTES, |env, mem| {
        let Some(column) = spec.points.get(point).and_then(|p| p.column) else {
            return Err(fatal("a level of periods without a column"));
        };
        let mut b = Builder::empty(spec, rows, subset, None, env, mem, coll)?;
        let mut groups = b.group(subset, |b, r| b.cell(r, column))?;
        let known = groups.len();
        for value in added {
            let value = PaidValue::copy(value, mem, Some(env))?;
            let rows = BuilderVec::new(0, mem, env)?;
            groups.push(Group { value, rows }, env)?;
        }
        b.carry(column, &mut groups, ctx)?;
        let mut out = Vec::with_capacity(added.len());
        for group in groups.iter().skip(known) {
            let inner = super::with(ctx, column, &group.value);
            out.push(b.record_row(&group.rows, &inner, true)?.into_row());
        }
        if b.div_zero.get() {
            return Err(fatal("a division by zero in a carried period"));
        }
        Ok(out)
    })
}

pub(crate) fn flat_groups(
    spec: &super::TotalsSpec,
    rows: &[Row],
    subset: &[u32],
    ctx: &[(usize, QValue)],
    point: usize,
    coll: ExecCollation<'_>,
    limbs: u64,
) -> Result<Vec<Row>, ExecError> {
    super::detached_within(limbs, WALK_BYTES, |env, mem| {
        let mut b = Builder::empty(spec, rows, subset, None, env, mem, coll)?;
        let Some(column) = spec.points.get(point).and_then(|p| p.column) else {
            let row = b.record_row(subset, ctx, false)?.into_row();
            return Ok(vec![row]);
        };
        let mut groups = b.group(subset, |b, r| b.cell(r, column))?;
        let periods = b.balance_period(column);
        if periods {
            b.carry(column, &mut groups, ctx)?;
        }
        b.drop_null_group(point, &mut groups);
        let mut out = Vec::with_capacity(groups.len());
        for group in groups.iter() {
            let first = group.rows.first().copied();
            let inner = b.point_context(point, column, &group.value, first, ctx)?;
            out.push(b.record_row(&group.rows, &inner, periods)?.into_row());
        }
        Ok(out)
    })
}
