use super::*;
use crate::collections::{array::Array, same_value, structure::Structure, value_list::guard_equal};
use bsl_prim::Number;

fn number_work(value: &Value) -> u64 {
    match value {
        Value::Number(n) => n.size_hint_limbs(),
        _ => 0,
    }
}

#[derive(Default)]
struct ScanWork {
    base: u64,
    carry: u64,
}

impl ScanWork {
    const CHUNK: u64 = 64 * 64;

    fn add(&mut self, n: u64) {
        self.base = self.base.saturating_add(n);
    }

    fn due(&self) -> bool {
        self.base >= Self::CHUNK
    }

    fn overflows(&self, n: u64) -> bool {
        self.base > 0 && self.base.saturating_add(n) > Self::CHUNK
    }

    fn charge(&mut self, ex: &mut Execution) -> Result<(), bsl_vm::Exception> {
        let total = self.base.saturating_add(self.carry);
        self.base = 0;
        self.carry = total % 64;
        if total >= 64 {
            ex.charge(total / 64)
        } else {
            Ok(())
        }
    }
}

fn compare_units(value: &Value, needle: &Value) -> u64 {
    let strings = match (value, needle) {
        (Value::String(a), Value::String(b)) => {
            let n = a.len().min(b.len()) as u64;
            if n > 64 { n / 64 } else { 0 }
        }
        _ => 0,
    };
    strings.saturating_add(number_work(value).saturating_add(number_work(needle)) / 64)
}

fn column_not_in_collection() -> HostError {
    super::super::columns::column_not_in_collection_at(1)
}

impl TableState {
    pub(super) fn search_column(
        &self,
        ex: &mut Execution,
        key: &Value,
        live: u64,
    ) -> CallResult<Rc<ColumnRecord>> {
        let units = match key {
            Value::String(s) => s.len() as u64,
            _ => 0,
        };
        ex.reserve(
            live.saturating_add(units.saturating_mul(40))
                .saturating_add(2048),
        )?;
        self.columns.cell_column(ex, key)
    }

    fn total_column(
        &self,
        ex: &mut Execution,
        key: &Value,
        live: u64,
    ) -> CallResult<Rc<ColumnRecord>> {
        match key {
            Value::String(name) => {
                ex.reserve(
                    live.saturating_add((name.len() as u64).saturating_mul(40))
                        .saturating_add(2048),
                )?;
                match self.columns.named_cell_column(ex, name)? {
                    Some(column) => Ok(column),
                    None => Err(column_not_in_collection().into()),
                }
            }
            Value::Number(n)
                if n.is_integer()
                    && !n.is_negative()
                    && position(n).is_none_or(|i| i >= self.columns.len()) =>
            {
                Err(column_not_in_collection().into())
            }
            Value::Bool(_) => Err(type_mismatch(1).into()),
            _ => self.search_column(ex, key, live),
        }
    }

    pub(super) fn single_column(
        &self,
        ex: &mut Execution,
        key: &Value,
        live: u64,
        param: usize,
    ) -> CallResult<Rc<ColumnRecord>> {
        if let Value::String(name) = key {
            ex.reserve(
                live.saturating_add((name.len() as u64).saturating_mul(40))
                    .saturating_add(2048),
            )?;
            return match self.columns.named_cell_column(ex, name)? {
                Some(column) => Ok(column),
                None => Err(super::super::columns::column_not_in_collection_at(param).into()),
            };
        }
        self.search_column(ex, key, live)
    }

    pub(super) fn search_columns(
        &self,
        ex: &mut Execution,
        selector: &Value,
        live: u64,
        commas_all: bool,
    ) -> CallResult<Vec<Rc<ColumnRecord>>> {
        let name = match selector {
            Value::Undefined => return self.columns.records(ex, live),
            Value::String(s) if s.is_empty() => return self.columns.records(ex, live),
            Value::String(s) => s,
            _ => return Err(type_mismatch(2).into()),
        };
        ex.charge(name.len() as u64 / 32 + 1)?;
        let n = name
            .units()
            .iter()
            .filter(|u| **u == u16::from(b','))
            .count() as u64
            + 1;
        let live =
            live.saturating_add(n.saturating_mul(std::mem::size_of::<Rc<ColumnRecord>>() as u64));
        ex.reserve(live)?;
        let mut columns = vec_with_capacity(ex, n)?;
        for units in name.units().split(|u| *u == u16::from(b',')) {
            if units.is_empty() {
                continue;
            }
            let blank = |u: &u16| matches!(*u, 9 | 10 | 13 | 32);
            let first = units.iter().position(|u| !blank(u)).unwrap_or(units.len());
            let end = units
                .iter()
                .rposition(|u| !blank(u))
                .map_or(first, |i| i + 1);
            let units = &units[first..end];
            ex.reserve(
                live.saturating_add((units.len() as u64).saturating_mul(42))
                    .saturating_add(2048),
            )?;
            let key = Value::String(Str::from_units(units));
            ex.reserve(live.saturating_add(2048))?;
            columns.push(self.columns.listed_column(ex, &key)?);
        }
        if columns.is_empty() && commas_all {
            drop(columns);
            return self.columns.records(ex, live);
        }
        Ok(columns)
    }

    pub(super) fn search_cell(
        &self,
        ex: &mut Execution,
        row: &RowRecord,
        id: u32,
        live: u64,
    ) -> CallResult<Value> {
        let cells = row.cells.borrow();
        ex.charge(cells.0.len() as u64)?;
        match cells.0.iter().find(|(key, _)| *key == id) {
            Some((_, value)) => clone_cell(ex, value, live),
            None => Ok(Value::Undefined),
        }
    }

    pub(super) fn total(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let rev = self.revision.get();
        let schema = self.columns.revision();
        let live = self.live(ex)?;
        let key = arg_value_cached(ex, args.first(), live)?;
        let live = live.saturating_add(scalar_clone_bytes(&key));
        let column = self.total_column(ex, &key, live)?;
        self.check_revision(rev, schema)?;
        ex.charge(self.len() as u64)?;
        let types: Vec<bsl_vm::TypeId> = column
            .value_type()
            .as_object()
            .and_then(|o| {
                o.as_any()
                    .downcast_ref::<crate::typedesc::TypeDescription>()
            })
            .map(|td| td.types().to_vec())
            .unwrap_or_default();
        let numbers_only = types.is_empty() || types.contains(&bsl_vm::TypeId::NUMBER);
        if !numbers_only && types.len() > 1 && self.len() > 0 {
            return Ok(Value::Undefined);
        }
        let mut sum = Number::from_i64(0);
        for row in self.rows.borrow().iter() {
            let cells = row.cells.borrow();
            ex.charge(cells.0.len() as u64)?;
            let converted;
            let cell = cells
                .0
                .iter()
                .find(|(id, _)| *id == column.id)
                .map(|(_, v)| v);
            let cell = match cell {
                Some(Value::Number(n)) => Some(n),
                Some(v @ (Value::String(_) | Value::Bool(_))) if !numbers_only => {
                    if let Value::String(s) = v {
                        let bytes =
                            super::super::value_list::text_conversion_bytes(ex, s, 1, true)?;
                        ex.reserve(live.saturating_add(bytes))?;
                    }
                    converted = crate::bind::to_number(ex, v).ok();
                    converted.as_ref()
                }
                _ => None,
            };
            if let Some(n) = cell {
                let limbs = sum
                    .size_hint_limbs()
                    .saturating_add(n.size_hint_limbs())
                    .saturating_add(2);
                ex.charge(limbs / 64 + 1)?;
                ex.reserve(live.saturating_add(limbs.saturating_mul(32)))?;
                sum = sum.add(n);
            }
        }
        Ok(Value::Number(sum))
    }

    pub(super) fn find(self: &Rc<Self>, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let rev = self.revision.get();
        let schema = self.columns.revision();
        let base = self.live(ex)?;
        let needle = arg_value_cached(ex, args.first(), base)?;
        let base = base.saturating_add(value_bytes(&needle));
        ex.reserve(base)?;
        let selector = arg_value_cached(ex, args.get(1), base)?;
        let base = base.saturating_add(value_bytes(&selector));
        ex.reserve(base)?;
        let columns = self.search_columns(ex, &selector, base, true)?;
        let live = base.saturating_add(
            (columns.capacity() as u64)
                .saturating_mul(std::mem::size_of::<Rc<ColumnRecord>>() as u64),
        );
        self.check_revision(rev, schema)?;
        let count = self.len();
        ex.charge(count as u64)?;
        for i in 0..count {
            let row = self.rows.borrow()[i].clone();
            for column in &columns {
                let value = self.search_cell(ex, &row, column.id, live)?;
                guard_equal(
                    ex,
                    &value,
                    &needle,
                    live.saturating_add(scalar_clone_bytes(&value)),
                )?;
                ex.charge(number_work(&value).saturating_add(number_work(&needle)) / 64 + 1)?;
                let equal = same_value(&value, &needle) && !is_unread(ex, column, &value);
                self.check_revision(rev, schema)?;
                if equal {
                    ex.reserve(
                        live.saturating_add(scalar_clone_bytes(&value))
                            .saturating_add(
                                std::mem::size_of::<TableRow>() as u64
                                    + 2 * std::mem::size_of::<usize>() as u64,
                            ),
                    )?;
                    return self.handle(ex, row);
                }
            }
        }
        Ok(Value::Undefined)
    }

    pub(super) fn find_rows(
        self: &Rc<Self>,
        ex: &mut Execution,
        args: &mut [Arg],
    ) -> CallResult<Value> {
        let rev = self.revision.get();
        let schema = self.columns.revision();
        let base = self.live(ex)?;
        let filter = arg_value_cached(ex, args.first(), base)?;
        let (rows, live) = self.matching_records(ex, &filter, base, rev, schema)?;
        let result_bytes = (self.len() as u64).saturating_mul(
            (std::mem::size_of::<Value>()
                + std::mem::size_of::<TableRow>()
                + 2 * std::mem::size_of::<usize>()) as u64,
        );
        let live = live.saturating_add(result_bytes).saturating_add(
            (std::mem::size_of::<Array>() + 2 * std::mem::size_of::<usize>()) as u64,
        );
        ex.reserve(live)?;
        ex.charge(rows.len() as u64)?;
        let mut result = vec_with_capacity(ex, rows.len() as u64)?;
        for row in rows {
            result.push(self.handle(ex, row)?);
        }
        Ok(Array::new_value(result, false))
    }

    fn scan_scalar(
        &self,
        ex: &mut Execution,
        columns: &[Rc<ColumnRecord>],
        pairs: &[(Str, Value)],
        result: &mut Vec<Rc<RowRecord>>,
        rev: u64,
        schema: u64,
    ) -> CallResult<()> {
        let mut lazy = vec_with_capacity(ex, columns.len() as u64)?;
        for column in columns {
            lazy.push(is_unread(ex, column, &Value::Undefined));
        }
        let mut work = ScanWork::default();
        let (mut row_i, mut field_j, mut row_matches) = (0usize, 0usize, true);
        let (mut counted, mut paid) = (false, 0u64);
        let mut looked: Option<Option<usize>> = None;
        loop {
            let mut advance = 0u64;
            let done = {
                let rows = self.rows.borrow();
                'rows: while let Some(row) = rows.get(row_i) {
                    let cells = row.cells.borrow();
                    while let (Some((column, (_, needle))), Some(unread)) = (
                        columns.get(field_j).zip(pairs.get(field_j)),
                        lazy.get(field_j),
                    ) {
                        if !counted {
                            let lookup = (cells.0.len() as u64).saturating_add(1);
                            if work.overflows(lookup) {
                                break 'rows;
                            }
                            if lookup > ScanWork::CHUNK {
                                advance = lookup.div_ceil(64);
                                break 'rows;
                            }
                            work.add(lookup);
                            counted = true;
                        }
                        let at = match looked {
                            Some(at) => at.filter(|i| {
                                cells.0.get(*i).is_some_and(|(key, _)| *key == column.id)
                            }),
                            None => cells.0.iter().position(|(key, _)| *key == column.id),
                        };
                        looked = Some(at);
                        let value = at
                            .and_then(|i| cells.0.get(i))
                            .map_or(&Value::Undefined, |(_, value)| value);
                        let units = compare_units(value, needle);
                        if units > paid {
                            advance = units;
                            break 'rows;
                        }
                        let equal = same_value(value, needle)
                            && !(*unread && matches!(value, Value::Undefined));
                        field_j += 1;
                        (counted, paid, looked) = (false, 0, None);
                        if !equal {
                            row_matches = false;
                            break;
                        }
                    }
                    if !row_matches || field_j >= columns.len() {
                        if row_matches {
                            result.push(row.clone());
                        }
                        row_i += 1;
                        field_j = 0;
                        row_matches = true;
                        work.add(1);
                    }
                    if work.due() {
                        break;
                    }
                }
                row_i >= rows.len()
            };
            work.charge(ex)?;
            if advance > 0 {
                ex.charge(advance)?;
                if counted {
                    paid = advance;
                } else {
                    counted = true;
                }
            }
            self.check_revision(rev, schema)?;
            if done && advance == 0 {
                return Ok(());
            }
        }
    }

    pub(super) fn matching_records(
        &self,
        ex: &mut Execution,
        filter: &Value,
        base: u64,
        rev: u64,
        schema: u64,
    ) -> CallResult<(Vec<Rc<RowRecord>>, u64)> {
        let structure = Structure::of(filter)
            .filter(|s| !s.is_fixed())
            .ok_or_else(|| type_mismatch(1))?;
        let (pairs, base) = structure.guarded_pairs(ex, base)?;
        let live = base.saturating_add(
            (pairs.len() as u64).saturating_mul(std::mem::size_of::<Rc<ColumnRecord>>() as u64),
        );
        ex.reserve(live)?;
        let mut columns = vec_with_capacity(ex, pairs.len() as u64)?;
        for (name, _) in &pairs {
            ex.reserve(
                live.saturating_add((name.len() as u64).saturating_mul(40))
                    .saturating_add(2048),
            )?;
            columns.push(
                self.columns
                    .listed_column(ex, &Value::String(name.clone()))?,
            );
        }
        self.check_revision(rev, schema)?;
        let count = self.len();
        let live = live.saturating_add(
            (count as u64).saturating_mul(std::mem::size_of::<Rc<RowRecord>>() as u64),
        );
        ex.reserve(live)?;
        let mut result = vec_with_capacity(ex, count as u64)?;
        if pairs
            .iter()
            .all(|(_, needle)| !matches!(needle, Value::Object(_)))
        {
            ex.reserve(live.saturating_add(columns.len() as u64))?;
            self.scan_scalar(ex, &columns, &pairs, &mut result, rev, schema)?;
            return Ok((result, live));
        }
        let mut work = ScanWork::default();
        for i in 0..count {
            let row = self.rows.borrow()[i].clone();
            work.add(1);
            let mut matches = true;
            for (column, (_, needle)) in columns.iter().zip(&pairs) {
                let width = row.cells.borrow().0.len() as u64;
                work.add(width.saturating_add(1));
                work.charge(ex)?;
                self.check_revision(rev, schema)?;
                let (found, bytes) = {
                    let cells = row.cells.borrow();
                    let found = cells.0.iter().position(|(key, _)| *key == column.id);
                    let bytes = found
                        .and_then(|i| cells.0.get(i))
                        .map_or(0, |(_, value)| scalar_clone_bytes(value));
                    (found, bytes)
                };
                let value = match found {
                    None => Value::Undefined,
                    Some(at) => {
                        ex.reserve(live.saturating_add(bytes))?;
                        if bytes >= 256 {
                            ex.charge(bytes / 256)?;
                        }
                        self.check_revision(rev, schema)?;
                        let cells = row.cells.borrow();
                        cells
                            .0
                            .get(at)
                            .filter(|(key, _)| *key == column.id)
                            .or_else(|| cells.0.iter().find(|(key, _)| *key == column.id))
                            .map_or(Value::Undefined, |(_, value)| value.clone())
                    }
                };
                guard_equal(
                    ex,
                    &value,
                    needle,
                    live.saturating_add(scalar_clone_bytes(&value)),
                )?;
                let numbers = number_work(&value).saturating_add(number_work(needle)) / 64;
                if numbers > 0 {
                    ex.charge(numbers)?;
                }
                let equal = same_value(&value, needle) && !is_unread(ex, column, &value);
                self.check_revision(rev, schema)?;
                if !equal {
                    matches = false;
                    break;
                }
            }
            if matches {
                result.push(row);
            }
        }
        work.charge(ex)?;
        self.check_revision(rev, schema)?;
        Ok((result, live))
    }
}
