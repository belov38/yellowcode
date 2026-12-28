use std::cmp::Ordering;

use crate::{
    bak_bytes::u16_at,
    bak_catalog::KeyColumn,
    bak_logrec::{CountAction, CountDelta, LogRecord, Payload, RowChange},
    bak_logscan::{Context, Operation},
    bak_read::PageBytes,
    bak_record::{RecordKind, Storage},
    bak_redo::{self, Fail, OVER_GHOST},
    records::FixedVarRecord,
};

const RECORD_HEADER: usize = 4;
const HAS_NULL_BITMAP: u8 = 0x10;
const HAS_VARIABLE_COLUMNS: u8 = 0x20;
const ONE_ROW: usize = 3;
const INSERT_FLAGS: u16 = 0x80;
const GHOST_MARK_BITS: u16 = 0x0101;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOrder {
    Bytes,
    Signed,
    Unsigned,
    DateTime2,
    Decimal,
    Unknown,
}

impl KeyOrder {
    pub(crate) fn of_type(xtype: u8) -> KeyOrder {
        match xtype {
            173 => KeyOrder::Bytes,
            52 | 56 | 127 => KeyOrder::Signed,
            48 => KeyOrder::Unsigned,
            42 => KeyOrder::DateTime2,
            106 | 108 => KeyOrder::Decimal,
            _ => KeyOrder::Unknown,
        }
    }

    fn compare(self, a: &[u8], b: &[u8]) -> Option<Ordering> {
        if a.len() != b.len() {
            return None;
        }
        let number = |bytes: &[u8], signed: bool| -> Vec<u8> {
            let mut out: Vec<u8> = bytes.iter().rev().copied().collect();
            if signed && let Some(first) = out.first_mut() {
                *first ^= 0x80;
            }
            out
        };
        match self {
            KeyOrder::Bytes => Some(a.cmp(b)),
            KeyOrder::Signed => Some(number(a, true).cmp(&number(b, true))),
            KeyOrder::Unsigned => Some(number(a, false).cmp(&number(b, false))),
            KeyOrder::DateTime2 => {
                let split = a.len().checked_sub(3)?;
                let ((time, day), (other_time, other_day)) =
                    (a.split_at_checked(split)?, b.split_at_checked(split)?);
                Some(
                    number(day, false)
                        .cmp(&number(other_day, false))
                        .then_with(|| number(time, false).cmp(&number(other_time, false))),
                )
            }
            KeyOrder::Decimal => {
                let ((sign, digits), (other_sign, other_digits)) =
                    (a.split_first()?, b.split_first()?);
                let digits = number(digits, false).cmp(&number(other_digits, false));
                Some(match (*sign != 0, *other_sign != 0) {
                    (true, true) => digits,
                    (false, false) => digits.reverse(),
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                })
            }
            KeyOrder::Unknown => None,
        }
    }
}

fn value<'r>(column: &KeyColumn, record: &FixedVarRecord<'r>) -> Option<Option<&'r [u8]>> {
    let bit = usize::from(column.null_bit);
    if bit == 0 || bit > record.column_count || record.is_null(bit - 1) == Some(true) {
        return Some(None);
    }
    match column.storage {
        Some(Storage::Fixed { offset, width }) => {
            let start = usize::from(offset).checked_sub(RECORD_HEADER)?;
            record
                .fixed
                .get(start..start + usize::from(width))
                .map(Some)
        }
        Some(Storage::Variable { ordinal }) => {
            let index = usize::from(ordinal).checked_sub(1)?;
            Some(Some(
                record
                    .variables
                    .get(index)
                    .map_or(&[][..], |found| found.data),
            ))
        }
        _ => None,
    }
}

fn uniquifier(value: Option<&[u8]>) -> &[u8] {
    match value {
        Some(bytes) if !bytes.is_empty() => bytes,
        _ => &[0; 4],
    }
}

pub(crate) fn key_order(
    columns: &[KeyColumn],
    row: &[u8],
    other: &[u8],
) -> Result<Option<Ordering>, &'static str> {
    let uncut = "a row whose key the reader does not cut";
    let row = FixedVarRecord::parse(row).map_err(|_| uncut)?;
    let other = FixedVarRecord::parse(other).map_err(|_| uncut)?;
    for column in columns {
        let (a, b) = (
            value(column, &row).ok_or(uncut)?,
            value(column, &other).ok_or(uncut)?,
        );
        let order = if column.uniquifier {
            let (a, b) = (uniquifier(a), uniquifier(b));
            if a == b {
                continue;
            }
            KeyOrder::Signed.compare(a, b)
        } else {
            match (a, b) {
                (None, None) => continue,
                (None, Some(_)) => Some(Ordering::Less),
                (Some(_), None) => Some(Ordering::Greater),
                (Some(a), Some(b)) if a == b => continue,
                (Some(a), Some(b)) => column.order.compare(a, b),
            }
        };
        match order {
            Some(Ordering::Equal) => {}
            decided => return Ok(decided),
        }
    }
    Ok(Some(Ordering::Equal))
}

pub(crate) fn same_key(columns: &[KeyColumn], row: &[u8], other: &[u8]) -> bool {
    key_order(columns, row, other) == Ok(Some(Ordering::Equal))
}

#[doc(hidden)]
pub fn records(page: &PageBytes) -> Vec<(usize, Vec<u8>)> {
    bak_redo::page_records(page)
        .into_iter()
        .map(|record| (record.slot, record.bytes(page).to_vec()))
        .collect()
}

#[doc(hidden)]
pub fn live_records(page: &PageBytes) -> Vec<(usize, Vec<u8>)> {
    bak_redo::page_records(page)
        .into_iter()
        .filter_map(|record| {
            let bytes = record.bytes(page);
            let ghost = RecordKind::from_status(*bytes.first()?).is_ghost();
            let (status, body) = bak_redo::image_body(bytes)?;
            (!ghost).then(|| (record.slot, [&[status][..], body].concat()))
        })
        .collect()
}

pub fn out_of_order(
    columns: &[KeyColumn],
    page: &PageBytes,
) -> Result<Option<usize>, &'static str> {
    let records = bak_redo::page_records(page);
    if records.len() != usize::from(u16_at(page, bak_redo::SLOT_COUNT_AT).unwrap_or(0)) {
        return Err("a record whose length is not known on a page of a clustered index");
    }
    for (first, second) in records.iter().zip(records.iter().skip(1)) {
        match key_order(columns, first.bytes(page), second.bytes(page))? {
            Some(Ordering::Equal | Ordering::Greater) => return Ok(Some(first.slot)),
            Some(Ordering::Less) | None => {}
        }
    }
    Ok(None)
}

pub(crate) fn key_values<'a>(
    columns: &[KeyColumn],
    key: &'a [u8],
) -> Result<Vec<Option<&'a [u8]>>, &'static str> {
    let form = "a key element of another form than the key columns";
    let status = *key.first().ok_or(form)?;
    if status & 1 != 0 {
        return Err(form);
    }
    let count = columns.len();
    let mut values: Vec<Option<&[u8]>> = vec![Some(&[]); count];
    let mut at = 1_usize;
    let mut variable = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        match column.storage {
            Some(Storage::Fixed { width, .. }) => {
                let width = usize::from(width);
                let value = key.get(at..at + width).ok_or(form)?;
                if let Some(slot) = values.get_mut(index) {
                    *slot = Some(value);
                }
                at += width;
            }
            Some(Storage::Variable { .. }) => variable.push(index),
            Some(Storage::Bit { .. }) => {
                return Err("a bit column in the key of a clustered index");
            }
            None => return Err("a key column of a type the reader does not cut"),
        }
    }
    if usize::from(u16_at(key, at).ok_or(form)?) != count {
        return Err(form);
    }
    at += 2;
    let mut nulls: &[u8] = &[];
    if status & HAS_NULL_BITMAP != 0 {
        nulls = key.get(at..at + count.div_ceil(8)).ok_or(form)?;
        at += count.div_ceil(8);
    }
    if status & HAS_VARIABLE_COLUMNS != 0 {
        let stored = usize::from(u16_at(key, at).ok_or(form)?);
        if stored > variable.len() {
            return Err(form);
        }
        let ends = at + 2;
        let mut previous = ends + 2 * stored;
        for (number, index) in variable.iter().take(stored).enumerate() {
            let end = usize::from(u16_at(key, ends + 2 * number).ok_or(form)? & 0x7FFF);
            let value = key.get(previous..end).ok_or(form)?;
            if let Some(slot) = values.get_mut(*index) {
                *slot = Some(value);
            }
            previous = end;
        }
        at = previous;
    }
    if at != key.len() {
        return Err(form);
    }
    for (index, value) in values.iter_mut().enumerate() {
        if nulls
            .get(index / 8)
            .is_some_and(|byte| byte & (1 << (index % 8)) != 0)
        {
            *value = None;
        }
    }
    Ok(values)
}

fn key_bytes(columns: &[KeyColumn], row: &[u8]) -> Result<Vec<u8>, &'static str> {
    let uncut = "a row whose key the reader does not cut";
    let row = FixedVarRecord::parse(row).map_err(|_| uncut)?;
    let mut key = Vec::new();
    for column in columns {
        let value = value(column, &row).ok_or(uncut)?;
        let value = if column.uniquifier {
            Some(uniquifier(value))
        } else {
            value
        };
        let length = value.map_or(u32::MAX, |value| {
            u32::try_from(value.len()).unwrap_or(u32::MAX - 1)
        });
        key.extend_from_slice(&length.to_le_bytes());
        key.extend_from_slice(value.unwrap_or_default());
    }
    Ok(key)
}

pub(crate) fn ends_below(
    columns: &[KeyColumn],
    before: &PageBytes,
    after: &PageBytes,
) -> Result<bool, &'static str> {
    let (last, first) = (
        bak_redo::page_records(before),
        bak_redo::page_records(after),
    );
    let (Some(last), Some(first)) = (last.last(), first.first()) else {
        return Ok(true);
    };
    let order = key_order(columns, last.bytes(before), first.bytes(after))?;
    Ok(!matches!(order, Some(Ordering::Equal | Ordering::Greater)))
}

pub(crate) fn live_keys(
    columns: &[KeyColumn],
    page: &PageBytes,
) -> Result<Vec<Vec<u8>>, &'static str> {
    live_records(page)
        .iter()
        .map(|(_, row)| key_bytes(columns, row))
        .collect()
}

pub(crate) fn has_key(columns: &[KeyColumn], values: &[Option<&[u8]>], row: &[u8]) -> bool {
    let Ok(record) = FixedVarRecord::parse(row) else {
        return false;
    };
    columns.iter().zip(values).all(|(column, wanted)| {
        let bit = usize::from(column.null_bit);
        let null = bit == 0 || bit > record.column_count || record.is_null(bit - 1) == Some(true);
        match column.storage {
            Some(Storage::Fixed { offset, width }) => {
                let Some(wanted) = wanted else {
                    return null;
                };
                let start = usize::from(offset).saturating_sub(RECORD_HEADER);
                !null && record.fixed.get(start..start + usize::from(width)) == Some(*wanted)
            }
            Some(Storage::Variable { ordinal }) => {
                let found = if null {
                    &[][..]
                } else {
                    usize::from(ordinal)
                        .checked_sub(1)
                        .and_then(|index| record.variables.get(index))
                        .map_or(&[][..], |variable| variable.data)
                };
                let wanted = wanted.unwrap_or_default();
                if column.uniquifier {
                    let zero = |value: &[u8]| value.is_empty() || value == [0; 4];
                    found == wanted || (zero(found) && zero(wanted))
                } else {
                    found == wanted
                }
            }
            _ => false,
        }
    })
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Against<'a> {
    pub keys: Option<&'a [KeyColumn]>,
    pub undone: Option<&'a LogRecord<'a>>,
    pub catalog: bool,
}

fn of_clustered(context: Context) -> bool {
    matches!(context, Context::Clustered | Context::MarkAsGhost)
}

fn known_form(record: &LogRecord<'_>, change: RowChange) -> Result<(), Fail> {
    let flags = match record.operation {
        Operation::InsertRows if !record.is_compensation() => change.row_flags & !INSERT_FLAGS,
        _ => change.row_flags,
    };
    if flags != 0 {
        return Err(Fail::Unsupported("a change of a row with unknown flags"));
    }
    if record.context == Context::MarkAsGhost && change.modify_size & !GHOST_MARK_BITS != 0 {
        return Err(Fail::Unsupported("a ghost mark of an unknown size"));
    }
    Ok(())
}

pub(crate) fn before(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    slot: usize,
    against: Against<'_>,
) -> Result<(), Fail> {
    let clustered = of_clustered(record.context);
    if record.operation == Operation::DeleteSplit
        && clustered
        && let Some(keys) = against.keys
        && out_of_order(keys, page)
            .map_err(Fail::Unsupported)?
            .is_some()
    {
        return Err(Fail::Mismatch(
            "a split finds the rows of the page out of the order of their keys",
        ));
    }
    if let Payload::CountDelta(count) = &record.payload {
        return counters_of(page, slot, count);
    }
    let Payload::Row(change) = &record.payload else {
        return Ok(());
    };
    let single = record.context == Context::Iam && record.operation == Operation::ModifyRow;
    if single && !record.is_compensation() {
        return Ok(());
    }
    if !matches!(
        record.operation,
        Operation::InsertRows
            | Operation::DeleteRows
            | Operation::ModifyRow
            | Operation::ModifyColumns
    ) || !(clustered
        || single
        || matches!(
            record.context,
            Context::Heap | Context::TextMix | Context::TextTree
        ))
    {
        return Ok(());
    }
    let keys = if clustered {
        known_form(record, *change)?;
        Some(
            against
                .keys
                .filter(|keys| !keys.is_empty())
                .ok_or(Fail::Unsupported(
                    "a clustered index whose key the catalog does not give",
                ))?,
        )
    } else {
        None
    };
    if record.is_compensation() {
        let Some(undone) = against.undone else {
            return without_its_record(page, record, *change, slot, keys);
        };
        return taken_back(page, record, *change, slot, keys, undone, against.catalog);
    }
    match record.operation {
        Operation::InsertRows => {
            if let Some(keys) = keys
                && change.modify_size & OVER_GHOST != 0
            {
                over_ghost_of_key(page, slot, keys, record.element(0).unwrap_or_default())?;
            }
            Ok(())
        }
        Operation::DeleteRows => {
            if record.element(0).is_none_or(<[u8]>::is_empty) {
                return Err(Fail::Unsupported("a delete without the row it deletes"));
            }
            Ok(())
        }
        Operation::ModifyRow | Operation::ModifyColumns => {
            if let Some(keys) = keys {
                return row_of_key(page, slot, keys, record.element(2).unwrap_or_default());
            }
            if record.context == Context::Heap
                && record.operation == Operation::ModifyRow
                && change.modify_size != 0
                && record.element(0).is_none_or(<[u8]>::is_empty)
            {
                return Err(Fail::Unsupported(
                    "a change of a row of a heap without its before image",
                ));
            }
            if record.context == Context::TextMix
                && record.operation == Operation::ModifyRow
                && record.element(0).is_none_or(<[u8]>::is_empty)
            {
                return appended_at_the_end(page, slot, *change);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(crate) struct KeptSlots {
    changed: std::ops::Range<usize>,
    records: Vec<(usize, Vec<u8>)>,
}

impl KeptSlots {
    pub(crate) fn before(
        page: &PageBytes,
        record: &LogRecord<'_>,
        slot: usize,
    ) -> Option<KeptSlots> {
        if !matches!(
            record.context,
            Context::Heap | Context::TextMix | Context::TextTree
        ) || !matches!(
            record.operation,
            Operation::InsertRows
                | Operation::DeleteRows
                | Operation::ModifyRow
                | Operation::ModifyColumns
        ) {
            return None;
        }
        let rows = if record.operation == Operation::InsertRows {
            record.elements.len().saturating_sub(2).max(1)
        } else {
            1
        };
        let changed = slot..slot + rows;
        Some(KeptSlots {
            records: Self::others(page, &changed),
            changed,
        })
    }

    fn others(page: &PageBytes, changed: &std::ops::Range<usize>) -> Vec<(usize, Vec<u8>)> {
        let mut records = records(page);
        records.retain(|(slot, _)| !changed.contains(slot));
        records
    }

    pub(crate) fn hold(&self, page: &PageBytes) -> Result<(), Fail> {
        if Self::others(page, &self.changed) == self.records {
            Ok(())
        } else {
            Err(Fail::Mismatch(
                "a record of one slot of a page changed another slot",
            ))
        }
    }
}

fn counters_of(page: &mut PageBytes, slot: usize, count: &CountDelta) -> Result<(), Fail> {
    const UNIT_TYPE_AT: usize = 12;
    const UNIT_OWNER_AT: usize = 13;
    const COLUMN_AT: usize = 16;
    let row = bak_redo::record_at(page, slot)?;
    let rowset = |at: usize| crate::bak_bytes::u64_at(row, at) == Some(count.rowset);
    let unit = |kind: u8| {
        rowset(UNIT_OWNER_AT) && crate::bak_bytes::u8_at(row, UNIT_TYPE_AT) == Some(kind)
    };
    let found = match count.action {
        CountAction::HobtCount => unit(1),
        CountAction::RowsetLobCount => unit(2),
        CountAction::SlobCount => unit(3),
        CountAction::RowsetCount => rowset(RECORD_HEADER),
        CountAction::RowsetColumnCount => {
            rowset(RECORD_HEADER)
                && count.column.is_some()
                && crate::bak_bytes::u32_at(row, COLUMN_AT) == count.column
        }
    };
    if found {
        Ok(())
    } else {
        Err(Fail::Mismatch(
            "the row of the catalog at the slot is not the one whose counters change",
        ))
    }
}

fn appended_at_the_end(page: &mut PageBytes, slot: usize, change: RowChange) -> Result<(), Fail> {
    if change.modify_size != 0 {
        return Err(Fail::Unsupported(
            "a change of a fragment of a large value without its before image",
        ));
    }
    let held = bak_redo::record_at(page, slot)?;
    let stated = u16_at(held, 2).ok_or(Fail::Mismatch("a fragment that is cut off"))?;
    if stated == change.offset {
        Ok(())
    } else {
        Err(Fail::Mismatch(
            "bytes added to a fragment that ends elsewhere",
        ))
    }
}

fn over_ghost_of_key(
    page: &mut PageBytes,
    slot: usize,
    keys: &[KeyColumn],
    row: &[u8],
) -> Result<(), Fail> {
    let ghost = bak_redo::record_at(page, slot)?;
    if key_order(keys, ghost, row).map_err(Fail::Unsupported)? == Some(Ordering::Equal) {
        Ok(())
    } else {
        Err(Fail::Mismatch(
            "a row put over a ghost has another key than the ghost",
        ))
    }
}

fn row_of_key(
    page: &mut PageBytes,
    slot: usize,
    keys: &[KeyColumn],
    key: &[u8],
) -> Result<(), Fail> {
    if key.is_empty() {
        return Err(Fail::Unsupported(
            "a change of a row without the key of the row",
        ));
    }
    let values = key_values(keys, key).map_err(Fail::Unsupported)?;
    if has_key(keys, &values, bak_redo::record_at(page, slot)?) {
        Ok(())
    } else {
        Err(Fail::Mismatch(
            "the row at the slot has another key than the change names",
        ))
    }
}

fn without_its_record(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    change: RowChange,
    slot: usize,
    keys: Option<&[KeyColumn]>,
) -> Result<(), Fail> {
    match (keys, record.operation, change.modify_size) {
        (Some(keys), Operation::InsertRows, OVER_GHOST) => {
            over_ghost_of_key(page, slot, keys, record.element(0).unwrap_or_default())
        }
        (Some(_), Operation::InsertRows, 0) => Ok(()),
        _ => Err(Fail::Unsupported(
            "a transaction was rolled back while the backup ran, and the backup does not hold the records it took back, so the rows cannot be checked",
        )),
    }
}

fn taken_back(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    change: RowChange,
    slot: usize,
    keys: Option<&[KeyColumn]>,
    undone: &LogRecord<'_>,
    catalog: bool,
) -> Result<(), Fail> {
    let other = Fail::Mismatch("a compensation of a record of another kind");
    let Payload::Row(done) = &undone.payload else {
        return Err(other);
    };
    let not_there = "the slot does not hold what the record taken back put there";
    match (record.operation, undone.operation) {
        (Operation::InsertRows, Operation::DeleteRows) => {
            let row = record.element(0).unwrap_or_default();
            if !bak_redo::same_image(row, undone.element(0).unwrap_or_default()) {
                return Err(Fail::Mismatch(
                    "a compensation gives back another row than was deleted",
                ));
            }
            let Some(keys) = keys else {
                return Ok(());
            };
            match (undone.context == Context::MarkAsGhost, change.modify_size) {
                (true, OVER_GHOST) => over_ghost_of_key(page, slot, keys, row),
                (_, 0) => Ok(()),
                _ => Err(Fail::Unsupported(
                    "a compensation of a delete of another form",
                )),
            }
        }
        (Operation::DeleteRows, Operation::InsertRows) => {
            if undone.elements.len() != ONE_ROW {
                return Err(Fail::Unsupported(
                    "a compensation of an insert of more than one row",
                ));
            }
            let put = undone.element(0).unwrap_or_default();
            let held = bak_redo::record_at(page, slot)?;
            let same = match keys {
                Some(keys) if catalog => same_key(keys, held, put),
                _ => bak_redo::same_image(held, put),
            };
            if same {
                Ok(())
            } else {
                Err(Fail::Mismatch(not_there))
            }
        }
        (Operation::ModifyRow, Operation::ModifyRow) => {
            let after = undone.element(1).unwrap_or_default();
            let offset = usize::from(done.offset);
            let there = catalog && keys.is_some()
                || bak_redo::bytes_at_slot(page, slot, offset, after.len())? == after;
            if change.offset != done.offset
                || usize::from(change.modify_size) != after.len()
                || record.element(1).unwrap_or_default() != undone.element(0).unwrap_or_default()
                || !there
            {
                return Err(Fail::Mismatch(not_there));
            }
            match keys {
                Some(keys) => row_of_key(page, slot, keys, undone.element(2).unwrap_or_default()),
                None => Ok(()),
            }
        }
        (Operation::ModifyColumns, Operation::ModifyColumns) => {
            let regions = column_regions(undone).map_err(Fail::Unsupported)?;
            let held = bak_redo::record_at(page, slot)?;
            if !catalog
                && regions
                    .iter()
                    .any(|&(_, at, _, after)| held.get(at..at + after.len()) != Some(after))
            {
                return Err(Fail::Mismatch(not_there));
            }
            match keys {
                Some(keys) => row_of_key(page, slot, keys, undone.element(2).unwrap_or_default()),
                None => Ok(()),
            }
        }
        _ => Err(other),
    }
}

pub(crate) fn after(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    slot: usize,
    keys: Option<&[KeyColumn]>,
) -> Result<(), Fail> {
    let (Payload::Row(change), Some(keys)) = (&record.payload, keys) else {
        return Ok(());
    };
    if record.operation != Operation::InsertRows
        || record.context != Context::Clustered
        || change.modify_size & OVER_GHOST != 0
    {
        return Ok(());
    }
    let put = record.elements.len().saturating_sub(2).max(1);
    let count = usize::from(u16_at(page, bak_redo::SLOT_COUNT_AT).unwrap_or(0));
    let last = (slot + put).min(count.saturating_sub(1));
    for first in slot.saturating_sub(1)..last {
        let row = bak_redo::record_at(page, first)?.to_vec();
        let next = bak_redo::record_at(page, first + 1)?;
        if let Some(Ordering::Equal | Ordering::Greater) =
            key_order(keys, &row, next).map_err(Fail::Unsupported)?
        {
            return Err(Fail::Mismatch(
                "an insert put a row where its key does not belong",
            ));
        }
    }
    Ok(())
}

pub(crate) type Regions<'a> = Vec<(usize, usize, &'a [u8], &'a [u8])>;

pub(crate) fn column_regions<'a>(record: &LogRecord<'a>) -> Result<Regions<'a>, &'static str> {
    let form = "a change of columns of another form";
    let words = |element: Option<&[u8]>| -> Option<Vec<usize>> {
        let element = element?;
        if !element.len().is_multiple_of(2) {
            return None;
        }
        Some(
            element
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| usize::from(u16::from_le_bytes(*pair)))
                .collect(),
        )
    };
    let offsets = words(record.elements.first().copied()).ok_or(form)?;
    let lengths = words(record.elements.get(1).copied()).ok_or(form)?;
    let count = lengths.len();
    if count == 0 || offsets.len() != 2 * count || record.elements.len() != 4 + 2 * count {
        return Err(form);
    }
    let mut regions = Vec::with_capacity(count);
    for (index, length) in lengths.iter().enumerate() {
        let (Some(&before_at), Some(&after_at), Some(before), Some(after)) = (
            offsets.get(2 * index),
            offsets.get(2 * index + 1),
            record.elements.get(4 + 2 * index).copied(),
            record.elements.get(5 + 2 * index).copied(),
        ) else {
            return Err(form);
        };
        if before.len() != *length {
            return Err("a change of columns without its before images");
        }
        regions.push((before_at, after_at, before, after));
    }
    Ok(regions)
}
