use std::collections::{HashMap, HashSet};

use crate::{
    bak_bytes::{u8_at, u16_at, u64_at},
    bak_catalog::UnitOwner,
    bak_footprint::Units,
    bak_logrec::{CountAction, LogRecord, Payload, TransactionKind},
    bak_logscan::{Context, Operation, TransactionId},
    bak_redo,
    bak_table::UnitKind,
};

const ROWS_AT: usize = 31;
const ROWS_END: usize = ROWS_AT + 8;
const ROWSET_AT: usize = 4;
const LEAST_ROWSET_ROW: usize = ROWS_END;

#[derive(Debug, Clone, Copy, Default)]
struct Unit {
    after: i64,
    stated: bool,
    began_before: bool,
    lost: bool,
}

#[derive(Debug, Default)]
struct Open {
    kind: Option<TransactionKind>,
    rows: HashMap<u64, i64>,
    rowsets: HashSet<u64>,
}

#[derive(Debug, Default)]
pub(crate) struct RowCounts {
    units: HashMap<u64, u64>,
    counts: HashMap<u64, Unit>,
    open: HashMap<TransactionId, Open>,
    lost: bool,
}

fn unsigned(id: i64) -> u64 {
    u64::from_le_bytes(id.to_le_bytes())
}

impl RowCounts {
    pub(crate) fn new(owners: &[UnitOwner]) -> RowCounts {
        let units: HashMap<u64, u64> = owners
            .iter()
            .filter(|owner| matches!(owner.index, 0 | 1) && owner.unit.kind == UnitKind::InRow)
            .map(|owner| (unsigned(owner.unit.owner), unsigned(owner.unit.identity())))
            .collect();
        RowCounts {
            counts: units
                .values()
                .map(|unit| (*unit, Unit::default()))
                .collect(),
            units,
            ..RowCounts::default()
        }
    }

    pub(crate) fn record(&mut self, record: &LogRecord<'_>) {
        match &record.payload {
            Payload::BeginXact(begin) => {
                self.open.insert(
                    record.transaction,
                    Open {
                        kind: Some(begin.kind),
                        ..Open::default()
                    },
                );
            }
            Payload::EndXact(_) => {
                self.open.remove(&record.transaction);
            }
            Payload::CountDelta(count) if count.action == CountAction::RowsetCount => {
                self.stated(count.rowset);
            }
            _ => {
                let Some(target) = record.page else {
                    return;
                };
                if Units::is_rowsets(target.allocation_unit) {
                    self.catalog(record);
                }
                self.rows(record, target.allocation_unit & !0xFFFF);
            }
        }
    }

    fn stated(&mut self, rowset: u64) {
        if let Some(unit) = self.unit_of(rowset) {
            unit.after = 0;
            unit.stated = true;
        }
    }

    fn unit_of(&mut self, rowset: u64) -> Option<&mut Unit> {
        self.counts.get_mut(self.units.get(&rowset)?)
    }

    fn catalog(&mut self, record: &LogRecord<'_>) {
        if !matches!(record.context, Context::Clustered | Context::MarkAsGhost) {
            return;
        }
        let kind = self
            .open
            .get(&record.transaction)
            .and_then(|open| open.kind);
        if kind == Some(TransactionKind::System) {
            return;
        }
        let of_row = |row: &[u8]| {
            (row.len() >= LEAST_ROWSET_ROW)
                .then(|| u64_at(row, ROWSET_AT))
                .flatten()
        };
        let changed: Vec<Option<u64>> = match (record.operation, &record.payload) {
            (Operation::InsertRows | Operation::DeleteRows, _) if record.is_compensation() => {
                vec![None]
            }
            (Operation::InsertRows, _) => record
                .elements
                .iter()
                .take(record.elements.len().saturating_sub(2))
                .map(|row| of_row(row))
                .collect(),
            (Operation::DeleteRows, _) => vec![record.element(0).and_then(of_row)],
            (Operation::ModifyRow, Payload::Row(change)) => {
                let length = record
                    .elements
                    .iter()
                    .take(2)
                    .map(|image| image.len())
                    .max()
                    .unwrap_or(0);
                let start = usize::from(change.offset);
                if start >= ROWS_END || start + length <= ROWS_AT {
                    return;
                }
                vec![record.element(2).and_then(|key| u64_at(key, 1))]
            }
            (Operation::ModifyColumns, _) => vec![None],
            _ => return,
        };
        if record.is_compensation() {
            self.taken_back(record.transaction);
            return;
        }
        for rowset in changed {
            let Some(rowset) = rowset else {
                self.lost = true;
                return;
            };
            self.stated(rowset);
            if kind.is_none()
                && record.operation == Operation::InsertRows
                && let Some(unit) = self.unit_of(rowset)
            {
                unit.lost = true;
            }
            if !record.transaction.is_none() {
                let transaction = self.open.entry(record.transaction).or_default();
                transaction.rowsets.insert(rowset);
            }
        }
    }

    fn taken_back(&mut self, transaction: TransactionId) {
        let rowsets: Vec<u64> = self
            .open
            .get(&transaction)
            .map(|open| open.rowsets.iter().copied().collect())
            .unwrap_or_default();
        self.lost |= rowsets.is_empty();
        for rowset in rowsets {
            if let Some(unit) = self.unit_of(rowset) {
                unit.lost = true;
            }
        }
    }

    fn rows(&mut self, record: &LogRecord<'_>, unit: u64) {
        let Some(count) = self.counts.get_mut(&unit) else {
            return;
        };
        if record.operation == Operation::FormatPage {
            count.lost |= record.element(0).is_some_and(|image| {
                u8_at(image, 3) == Some(0) && u16_at(image, 22).is_some_and(|rows| rows > 0)
            });
            return;
        }
        let transaction = self.open.get(&record.transaction);
        let kind = transaction.and_then(|open| open.kind);
        if kind == Some(TransactionKind::System) {
            return;
        }
        if record.operation == Operation::DeleteSplit {
            count.lost = true;
            return;
        }
        let change = bak_redo::rows_put(record);
        if change == 0 {
            return;
        }
        count.after += change;
        if record.transaction.is_none() {
            return;
        }
        count.began_before |= kind.is_none();
        let open = self.open.entry(record.transaction).or_default();
        *open.rows.entry(unit).or_insert(0) += change;
    }

    pub(crate) fn finish(mut self) -> HashMap<u64, i64> {
        if self.lost {
            return HashMap::new();
        }
        for open in std::mem::take(&mut self.open).into_values() {
            for rowset in open.rowsets {
                if let Some(unit) = self.unit_of(rowset) {
                    unit.lost = true;
                }
            }
            for (unit, rows) in open.rows {
                if let Some(count) = self.counts.get_mut(&unit) {
                    count.after -= rows;
                }
            }
        }
        self.counts
            .into_iter()
            .filter(|(_, count)| !count.lost && (count.stated || !count.began_before))
            .map(|(unit, count)| (unit, count.after))
            .collect()
    }
}
