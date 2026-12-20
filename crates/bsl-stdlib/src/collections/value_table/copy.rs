use super::*;
use crate::collections::{array::Array, structure::Structure};

struct CopySource {
    record: Rc<RowRecord>,
    foreign: bool,
}

impl TableState {
    pub(super) fn selected_records(
        &self,
        ex: &mut Execution,
        selector: &Value,
        live: u64,
        revision: u64,
        schema: u64,
    ) -> CallResult<(Vec<Rc<RowRecord>>, u64)> {
        if Structure::of(selector).is_some() {
            return self.matching_records(ex, selector, live, revision, schema);
        }
        if matches!(selector, Value::Undefined) {
            let count = self.len();
            ex.charge(count as u64)?;
            let live = live.saturating_add(
                (count as u64).saturating_mul(std::mem::size_of::<Rc<RowRecord>>() as u64),
            );
            ex.reserve(live)?;
            let mut records = vec_with_capacity(ex, count as u64)?;
            records.extend(self.rows.borrow().iter().cloned());
            return Ok((records, live));
        }
        let array = Array::of(selector)
            .filter(|a| !a.is_fixed())
            .ok_or_else(|| type_mismatch(1))?;
        let (items, live) = array.guarded_items(ex, live)?;
        let live = live.saturating_add(
            (items.len() as u64).saturating_mul(std::mem::size_of::<Rc<RowRecord>>() as u64),
        );
        ex.reserve(live)?;
        ex.charge(items.len() as u64)?;
        let mut records = vec_with_capacity(ex, items.len() as u64)?;
        for item in &items {
            let row = item
                .as_object()
                .and_then(|o| o.as_any().downcast_ref::<TableRow>())
                .filter(|r| std::ptr::eq(self, &*r.state) && r.record.member.get())
                .ok_or_else(|| value_mismatch(1))?;
            records.push(row.record.clone());
        }
        self.check_revision(revision, schema)?;
        Ok((records, live))
    }

    fn array_sources(
        &self,
        ex: &mut Execution,
        selector: &Value,
        live: u64,
        revision: u64,
        schema: u64,
    ) -> CallResult<(Vec<CopySource>, u64)> {
        let array = Array::of(selector)
            .filter(|a| !a.is_fixed())
            .ok_or_else(|| type_mismatch(1))?;
        let (items, live) = array.guarded_items(ex, live)?;
        let live = live.saturating_add(
            (items.len() as u64).saturating_mul(std::mem::size_of::<CopySource>() as u64),
        );
        ex.reserve(live)?;
        ex.charge(items.len() as u64)?;
        let mut sources = vec_with_capacity(ex, items.len() as u64)?;
        for item in &items {
            let row = item
                .as_object()
                .and_then(|o| o.as_any().downcast_ref::<TableRow>())
                .ok_or_else(|| value_mismatch(1))?;
            sources.push(CopySource {
                record: row.record.clone(),
                foreign: !std::ptr::eq(self, &*row.state),
            });
        }
        self.check_revision(revision, schema)?;
        Ok((sources, live))
    }

    pub(super) fn copy_table(
        self: &Rc<Self>,
        ex: &mut Execution,
        args: &mut [Arg],
        columns_only: bool,
    ) -> CallResult<Value> {
        let revision = self.revision.get();
        let schema = self.columns.revision();
        let live = self.live(ex)?;
        let selector = if columns_only {
            Value::Undefined
        } else {
            arg_value_cached(ex, args.first(), live)?
        };
        let live = live.saturating_add(value_bytes(&selector));
        ex.reserve(live)?;
        let column_selector = arg_value_cached(ex, args.get(usize::from(!columns_only)), live)?;
        let live = live.saturating_add(value_bytes(&column_selector));
        ex.reserve(live)?;
        let mut columns = self
            .search_columns(ex, &column_selector, live, false)
            .map_err(|error| {
                if columns_only && !matches!(column_selector, Value::Undefined | Value::String(_)) {
                    type_mismatch(1).into()
                } else {
                    error
                }
            })?;
        let live = live.saturating_add(
            (columns.capacity() as u64)
                .saturating_mul(std::mem::size_of::<Rc<ColumnRecord>>() as u64),
        );
        ex.charge((columns.len() as u64).saturating_mul(columns.len() as u64))?;
        let mut unique = 0;
        for i in 0..columns.len() {
            if !columns[..unique].iter().any(|c| c.id == columns[i].id) {
                columns.swap(unique, i);
                unique += 1;
            }
        }
        columns.truncate(unique);
        self.check_revision(revision, schema)?;
        let (rows, live) = if columns_only {
            (Vec::new(), live)
        } else if Array::of(&selector).is_some() {
            self.array_sources(ex, &selector, live, revision, schema)?
        } else {
            let (records, live) = self.selected_records(ex, &selector, live, revision, schema)?;
            let live = live.saturating_add(
                (records.len() as u64).saturating_mul(std::mem::size_of::<CopySource>() as u64),
            );
            ex.reserve(live)?;
            let mut sources = vec_with_capacity(ex, records.len() as u64)?;
            sources.extend(records.into_iter().map(|record| CopySource {
                record,
                foreign: false,
            }));
            (sources, live)
        };
        let next_id = u64::try_from(rows.len()).map_err(|_| ex.out_of_memory())?;
        let (copied_columns, mut live) = self.columns.copy_selected(ex, &columns, live)?;
        live = live
            .saturating_add(
                (std::mem::size_of::<Self>()
                    + std::mem::size_of::<ValueTable>()
                    + 4 * std::mem::size_of::<usize>()) as u64,
            )
            .saturating_add(
                (rows.len() as u64).saturating_mul(std::mem::size_of::<Rc<RowRecord>>() as u64),
            );
        ex.reserve(live)?;
        ex.charge(rows.len() as u64)?;
        let mut copied_rows = vec_with_capacity(ex, rows.len() as u64)?;
        let mut total = 0u64;
        for (id, source) in rows.iter().enumerate() {
            let row = &source.record;
            live = live
                .saturating_add(
                    (std::mem::size_of::<RowRecord>() + 2 * std::mem::size_of::<usize>()) as u64,
                )
                .saturating_add(
                    (columns.len() as u64)
                        .saturating_mul(std::mem::size_of::<(u32, Value)>() as u64),
                );
            ex.reserve(live)?;
            ex.charge(columns.len() as u64)?;
            let mut cells = Cells(vec_with_capacity(ex, columns.len() as u64)?);
            for (new_id, column) in columns.iter().enumerate() {
                let value = if !row.member.get() {
                    Value::Undefined
                } else {
                    self.search_cell(ex, row, column.id, live)?
                };
                let value = if source.foreign || !row.member.get() {
                    adjust_cell(ex, &column.value_type(), value, live)?
                } else {
                    value
                };
                live = live.saturating_add(value_bytes(&value));
                ex.reserve(live)?;
                cells.0.push((new_id as u32, value));
            }
            let record = Rc::new(RowRecord {
                id: id as u64,
                hash: creation_number(),
                member: Cell::new(true),
                cells: bsl_vm::WatchedCell::new(cells),
                bytes: Cell::new(0),
                materialized: Cell::new(row.materialized.get()),
            });
            ex.charge(columns.len() as u64)?;
            record.bytes.set(record.calculate_bytes());
            total = total.saturating_add(record.bytes.get());
            copied_rows.push(record);
        }
        self.check_revision(revision, schema)?;
        let indexes = indexes::Indexes::new(ex, copied_columns.clone(), live)?;
        let full = !columns_only
            && matches!(selector, Value::Undefined)
            && match &column_selector {
                Value::Undefined => true,
                Value::String(s) => s.is_empty(),
                _ => false,
            };
        if full {
            live = live.saturating_add(
                (columns.len() as u64).saturating_mul(std::mem::size_of::<u32>() as u64),
            );
            ex.reserve(live)?;
            let mut source_ids = vec_with_capacity(ex, columns.len() as u64)?;
            source_ids.extend(columns.iter().map(|c| c.id));
            indexes.copy_definitions(ex, &self.indexes, &source_ids, live)?;
        }
        let state = Rc::new(Self {
            columns: copied_columns,
            indexes,
            rows: bsl_vm::WatchedCell::new(copied_rows),
            revision: Cell::new(0),
            next_id: Cell::new(next_id),
            records_bytes: Cell::new(total),
            producer_capacity_extra: Cell::new(None),
            hash: creation_number(),
        });
        let observer: Rc<dyn SchemaRows> = state.clone();
        state.columns.attach_rows(Rc::downgrade(&observer));
        state.table(ex)
    }
}
