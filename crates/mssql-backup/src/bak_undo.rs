use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{
    bak_bytes::{u8_at, u16_at, u32_at},
    bak_catalog::{KeyColumn, UnitOwner},
    bak_checksum::PAGE_SIZE,
    bak_footprint::{self, Class, Treatment, Units},
    bak_logrec::{self, LogRecord},
    bak_logscan::{Context, Operation, Record, TransactionId},
    bak_overlay::PageOverlay,
    bak_pagemap::{self, PageOrigin},
    bak_read::{self, PageBytes, PageReader, PageSource},
    bak_record::Storage,
    bak_redo::{self, Fail, Kept, PageRecord},
    bak_table::{AllocUnit, UnitKind, UnitMap},
    bak_txn::Window,
    media::Lsn,
    records::FixedVarRecord,
};

const TYPE_BITS: u8 = 0x0E;
const VERSIONING_TAG: u8 = 0x40;
const VERSIONING_TAG_LEN: usize = 14;
const TYPE_PRIMARY: u8 = 0;
const TYPE_GHOST_DATA: u8 = 6;
const TYPE_BLOB_FRAGMENT: u8 = 4;
const DELETED_FRAGMENT: u8 = VERSIONING_TAG | (7 << 1);
const DELETED_FRAGMENT_LEN: usize = 1 + VERSIONING_TAG_LEN;
const HAS_NULL_BITMAP: u8 = 0x10;
const HAS_VARIABLE_COLUMNS: u8 = 0x20;
const RECORD_HEADER: usize = 4;
const TYPE_DATA: u8 = 1;
const LEVEL_AT: usize = 3;
const INDEX_ID_AT: usize = 6;
const OBJECT_ID_AT: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_kept_bytes: usize,
    pub max_searched_pages: usize,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        max_kept_bytes: 256 << 20,
        max_searched_pages: 1 << 20,
    };
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    pub lsn: Lsn,
    pub operation: Operation,
    pub context: Context,
    pub page: u32,
}

impl std::fmt::Display for At {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "undo of record {} ({} {}) on page {}",
            self.lsn,
            self.operation.name(),
            self.context.name(),
            self.page
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{at}: {what}")]
    Mismatch { at: At, what: &'static str },
    #[error("{at}: not implemented: {what}")]
    Unsupported { at: At, what: &'static str },
    #[error(
        "the transaction {transaction}, open at the end of the window, has records before the log of the backup"
    )]
    Incomplete { transaction: TransactionId },
    #[error("log record {lsn} of an open transaction is one the replay refuses")]
    Refused { lsn: Lsn },
    #[error("the transaction {transaction} was prepared and did not end: it is in doubt")]
    InDoubt { transaction: TransactionId },
    #[error("log record {lsn}: {source}")]
    Record {
        lsn: Lsn,
        #[source]
        source: bak_logrec::Error,
    },
    #[error("the window is larger than the undo keeps: {0}")]
    Limit(&'static str),
    #[error("the allocation map of unit {unit}: {source}")]
    Map {
        unit: i64,
        #[source]
        source: bak_read::Error,
    },
    #[error("page map: {0}")]
    PageMap(#[from] bak_pagemap::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::Mismatch { .. } => "log_undo_mismatch",
            Error::Unsupported { .. } | Error::Incomplete { .. } | Error::Refused { .. } => {
                "log_undo_unsupported"
            }
            Error::InDoubt { .. } => "log_in_doubt_transaction",
            Error::Record { .. } => "log_operation_unknown",
            Error::Limit(_) => "log_window_limit",
            Error::Map { .. } => "page_read",
            Error::PageMap(_) => "page_map",
        }
    }
}

#[derive(Debug, Clone)]
enum Entry {
    Kept(Kept),
    Passed(Class),
    Refused,
}

#[derive(Debug)]
pub struct Collector<'a> {
    units: &'a Units,
    limits: Limits,
    live: HashMap<TransactionId, Vec<(Lsn, Entry)>>,
    bytes: usize,
}

impl<'a> Collector<'a> {
    pub fn new(units: &'a Units, limits: Limits) -> Collector<'a> {
        Collector {
            units,
            limits,
            live: HashMap::new(),
            bytes: 0,
        }
    }

    pub fn record(&mut self, record: &Record<'_>) -> Result<(), Error> {
        let id = record.transaction;
        if id.is_none() {
            return Ok(());
        }
        if matches!(
            record.operation,
            Operation::CommitXact | Operation::AbortXact
        ) {
            if let Some(entries) = self.live.remove(&id) {
                let freed: usize = entries
                    .iter()
                    .map(|(_, entry)| match entry {
                        Entry::Kept(kept) => kept.byte_len(),
                        _ => 0,
                    })
                    .sum();
                self.bytes = self.bytes.saturating_sub(freed);
            }
            return Ok(());
        }
        if !record.operation.carries_page() {
            return Ok(());
        }
        let parsed = bak_logrec::parse(record).map_err(|source| Error::Record {
            lsn: record.lsn,
            source,
        })?;
        let entry = match bak_footprint::treatment(&parsed, self.units) {
            Treatment::Redo(Class::TableRows | Class::LargeValues | Class::Catalog) => {
                let kept = Kept::from_record(record, parsed.length)
                    .ok_or(Error::Limit("a record longer than its bytes"))?;
                self.bytes = self.bytes.saturating_add(kept.byte_len());
                if self.bytes > self.limits.max_kept_bytes {
                    return Err(Error::Limit("bytes of the records of open transactions"));
                }
                Entry::Kept(kept)
            }
            Treatment::Redo(class) | Treatment::Outside(class) => Entry::Passed(class),
            Treatment::Refuse(_) => Entry::Refused,
        };
        self.live.entry(id).or_default().push((record.lsn, entry));
        Ok(())
    }

    pub fn finish(self) -> Collected {
        Collected {
            entries: self.live.into_values().flatten().collect(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Collected {
    entries: HashMap<Lsn, Entry>,
}

impl Collected {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub steps: BTreeMap<&'static str, u64>,
    pub passed: BTreeMap<Class, u64>,
    pub moved: u64,
    pub pages: BTreeSet<u32>,
    pub units: BTreeSet<u64>,
}

struct Target<'k> {
    unit: AllocUnit,
    class: Class,
    clustered: bool,
    key: Option<&'k [KeyColumn]>,
}

#[derive(Debug, Clone, Copy)]
pub struct Schema<'a> {
    pub owners: &'a [UnitOwner],
    pub units: &'a Units,
    pub keys: &'a HashMap<i64, Vec<KeyColumn>>,
}

pub fn undo<S: PageSource>(
    window: &Window,
    collected: &Collected,
    schema: Schema<'_>,
    overlay: &mut PageOverlay<S>,
    limits: Limits,
) -> Result<Report, Error> {
    if let Some(open) = window.in_doubt().next() {
        return Err(Error::InDoubt {
            transaction: open.transaction.id,
        });
    }
    let mut steps: Vec<(Lsn, Operation, TransactionId)> = Vec::new();
    for open in &window.open {
        if !open.undo_complete {
            return Err(Error::Incomplete {
                transaction: open.transaction.id,
            });
        }
        steps.extend(
            open.undo
                .iter()
                .map(|step| (step.lsn, step.operation, open.transaction.id)),
        );
    }
    steps.sort_unstable_by_key(|step| std::cmp::Reverse(step.0));
    let targets: HashMap<u64, Target<'_>> = schema
        .owners
        .iter()
        .map(|owner| {
            let identity = u64::from_le_bytes(owner.unit.identity().to_le_bytes());
            let clustered = owner.index == 1;
            let key = (clustered && owner.unit.kind == UnitKind::InRow)
                .then(|| schema.keys.get(&owner.unit.owner).map(Vec::as_slice))
                .flatten();
            (
                identity,
                Target {
                    unit: owner.unit.clone(),
                    class: schema.units.class(identity).unwrap_or(Class::OtherCatalog),
                    clustered,
                    key,
                },
            )
        })
        .collect();
    let mut undo = Undo {
        overlay,
        targets,
        limits,
        searched: 0,
        report: Report::default(),
    };
    for (lsn, operation, transaction) in steps {
        if !operation.carries_page() {
            *undo.report.passed.entry(Class::Bookkeeping).or_insert(0) += 1;
            continue;
        }
        match collected.entries.get(&lsn) {
            None => return Err(Error::Incomplete { transaction }),
            Some(Entry::Passed(class)) => *undo.report.passed.entry(*class).or_insert(0) += 1,
            Some(Entry::Refused) => return Err(Error::Refused { lsn }),
            Some(Entry::Kept(kept)) => undo.step(kept)?,
        }
    }
    Ok(undo.report)
}

struct Undo<'o, 'k, S> {
    overlay: &'o mut PageOverlay<S>,
    targets: HashMap<u64, Target<'k>>,
    limits: Limits,
    searched: usize,
    report: Report,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Live,
    Ghost,
}

fn record_type(status: u8) -> u8 {
    (status & TYPE_BITS) >> 1
}

fn fail(at: At, fail: Fail) -> Error {
    match fail.parts() {
        (true, what) => Error::Unsupported { at, what },
        (false, what) => Error::Mismatch { at, what },
    }
}

fn data_page_unit(page: &PageBytes) -> Option<u64> {
    if u8_at(page, 1) != Some(TYPE_DATA) || u8_at(page, LEVEL_AT) != Some(0) {
        return None;
    }
    let index = u64::from(u16_at(page, INDEX_ID_AT)?);
    let object = u64::from(u32_at(page, OBJECT_ID_AT)?);
    Some((index << 48) | (object << 16))
}

fn page_unit(page: &PageBytes) -> Option<u64> {
    let index = u64::from(u16_at(page, INDEX_ID_AT)?);
    let object = u64::from(u32_at(page, OBJECT_ID_AT)?);
    Some((index << 48) | (object << 16))
}

fn body(row: &[u8]) -> Option<(u8, &[u8])> {
    let status = *row.first()?;
    let end = if status & VERSIONING_TAG != 0 {
        row.len().checked_sub(VERSIONING_TAG_LEN)?
    } else {
        row.len()
    };
    Some((
        status & !(TYPE_BITS | VERSIONING_TAG),
        row.get(1..end).unwrap_or_default(),
    ))
}

fn key_values<'a>(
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

fn has_key(columns: &[KeyColumn], values: &[Option<&[u8]>], row: &[u8]) -> bool {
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

type Regions<'a> = Vec<(usize, usize, &'a [u8], &'a [u8])>;

fn column_regions<'a>(record: &LogRecord<'a>) -> Result<Regions<'a>, &'static str> {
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

fn columns_before(row: &[u8], regions: &Regions<'_>) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(row.len() + 64);
    let mut from = 0;
    for &(before_at, after_at, before, after) in regions {
        out.extend_from_slice(row.get(from..after_at)?);
        if out.len() != before_at {
            return None;
        }
        out.extend_from_slice(before);
        from = after_at + after.len();
    }
    out.extend_from_slice(row.get(from..)?);
    Some(out)
}

impl<S: PageSource> Undo<'_, '_, S> {
    fn read(&mut self, page: u32) -> Result<(Box<PageBytes>, Option<PageOrigin>), Error> {
        let mut bytes = Box::new([0_u8; PAGE_SIZE]);
        let origin = self.overlay.read_page(page, &mut bytes)?;
        Ok((bytes, origin))
    }

    fn write(
        &mut self,
        page: u32,
        mut bytes: Box<PageBytes>,
        origin: Option<PageOrigin>,
        unit: u64,
    ) {
        bak_redo::seal(&mut bytes);
        self.overlay.insert(page, bytes, origin);
        self.report.pages.insert(page);
        self.report.units.insert(unit);
    }

    fn locate(
        &mut self,
        at: At,
        unit: &AllocUnit,
        wanted: Wanted,
        matches: &dyn Fn(&[u8]) -> bool,
    ) -> Result<(u32, PageRecord), Error> {
        let identity = u64::from_le_bytes(unit.identity().to_le_bytes());
        let pick = |page: &PageBytes, number: u32, hits: &mut Vec<(u32, PageRecord)>| {
            if data_page_unit(page) != Some(identity) {
                return;
            }
            for record in bak_redo::page_records(page) {
                let bytes = record.bytes(page);
                let kind = bytes.first().map(|status| record_type(*status));
                let taken = match wanted {
                    Wanted::Live => kind == Some(TYPE_PRIMARY),
                    Wanted::Ghost => kind == Some(TYPE_GHOST_DATA),
                };
                if taken && matches(bytes) {
                    hits.push((number, record));
                }
            }
        };
        let mut hits = Vec::new();
        let (page, _) = self.read(at.page)?;
        pick(&page, at.page, &mut hits);
        match hits.len() {
            1 => return hits.pop().ok_or(Error::Limit("a hit was lost")),
            0 => {}
            _ => {
                return Err(Error::Mismatch {
                    at,
                    what: "more than one row on the page the record names has what it changed",
                });
            }
        }
        let map = {
            let mut reader = PageReader::new(&mut *self.overlay);
            UnitMap::load(&mut reader, unit).map_err(|source| Error::Map {
                unit: unit.id,
                source,
            })?
        };
        for candidate in map.candidates() {
            let candidate = candidate.map_err(|source| Error::Map {
                unit: unit.id,
                source,
            })?;
            if candidate.file != bak_footprint::DATA_FILE {
                return Err(Error::Unsupported {
                    at,
                    what: "a unit with pages in another data file",
                });
            }
            if candidate.page == at.page || !self.overlay.is_allocated(candidate.page)? {
                continue;
            }
            self.searched += 1;
            if self.searched > self.limits.max_searched_pages {
                return Err(Error::Limit("pages read to find the rows to undo"));
            }
            let (page, _) = self.read(candidate.page)?;
            pick(&page, candidate.page, &mut hits);
            if hits.len() > 1 {
                break;
            }
        }
        match hits.len() {
            1 => {
                self.report.moved += 1;
                hits.pop().ok_or(Error::Limit("a hit was lost"))
            }
            0 => Err(Error::Mismatch {
                at,
                what: "no row of the table has what the record changed",
            }),
            _ => Err(Error::Mismatch {
                at,
                what: "more than one row of the table has what the record changed",
            }),
        }
    }

    fn step(&mut self, kept: &Kept) -> Result<(), Error> {
        let record = bak_logrec::parse(&kept.record()).map_err(|source| Error::Record {
            lsn: kept.lsn(),
            source,
        })?;
        let target = record.page.ok_or(Error::Limit(
            "a kept record of an open transaction without a page",
        ))?;
        let at = At {
            lsn: record.lsn,
            operation: record.operation,
            context: record.context,
            page: target.page.page,
        };
        let unsupported = |what| Error::Unsupported { at, what };
        if record.is_compensation() {
            return Err(unsupported("a compensation among the records to undo"));
        }
        let identity = target.allocation_unit & !0xFFFF;
        let Some(unit) = self.targets.get(&identity) else {
            return Err(Error::Mismatch {
                at,
                what: "a unit the catalog does not list",
            });
        };
        let (class, clustered, key) = (unit.class, unit.clustered, unit.key);
        let unit = unit.unit.clone();
        match class {
            Class::TableRows if !clustered => Err(unsupported("a row of a heap")),
            Class::TableRows => self.row_step(at, &record, &unit, key),
            Class::LargeValues => self.fragment_step(at, &record, identity, target.slot),
            Class::Catalog => Err(unsupported(
                "a change of the catalog by a transaction open at the end of the window",
            )),
            _ => Err(unsupported("a record of another class among the kept ones")),
        }
    }

    fn row_step(
        &mut self,
        at: At,
        record: &LogRecord<'_>,
        unit: &AllocUnit,
        key: Option<&[KeyColumn]>,
    ) -> Result<(), Error> {
        let identity = u64::from_le_bytes(unit.identity().to_le_bytes());
        let unsupported = |what| Error::Unsupported { at, what };
        let mismatch = |what| Error::Mismatch { at, what };
        match (record.operation, record.context) {
            (Operation::InsertRows, Context::Clustered) => {
                if record.elements.len() != 3 {
                    return Err(unsupported("an insert of more than one row"));
                }
                let image = record.element(0).unwrap_or_default();
                let wanted =
                    body(image).ok_or(mismatch("an insert without the row it inserted"))?;
                let (page, found) =
                    self.locate(at, unit, Wanted::Live, &|row| body(row) == Some(wanted))?;
                let (mut bytes, origin) = self.read(page)?;
                bak_redo::undo_insert(&mut bytes, found.slot).map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity);
                self.count("insert");
                Ok(())
            }
            (Operation::DeleteRows, Context::MarkAsGhost) => {
                let image = record.element(0).unwrap_or_default();
                let wanted = body(image).ok_or(mismatch("a delete without the row it deleted"))?;
                let (page, found) =
                    self.locate(at, unit, Wanted::Ghost, &|row| body(row) == Some(wanted))?;
                let (mut bytes, origin) = self.read(page)?;
                bak_redo::undo_delete(&mut bytes, found.slot, image)
                    .map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity);
                self.count("delete");
                Ok(())
            }
            (Operation::ModifyRow, Context::Clustered) => {
                let columns = key.ok_or(unsupported(
                    "a table without the key of its clustered index",
                ))?;
                let change = match record.payload {
                    bak_logrec::Payload::Row(change) => change,
                    _ => return Err(unsupported("a change of a row of another form")),
                };
                let (before, after) = (
                    record.element(0).unwrap_or_default(),
                    record.element(1).unwrap_or_default(),
                );
                let size = usize::from(change.modify_size);
                if before.len() != size {
                    return Err(unsupported("a change of a row without its before image"));
                }
                if after.len() != size {
                    return Err(unsupported("a change of the length of a row"));
                }
                let values = key_values(columns, record.element(2).unwrap_or_default())
                    .map_err(unsupported)?;
                let offset = usize::from(change.offset);
                let (page, found) = self.locate(at, unit, Wanted::Live, &|row| {
                    row.get(offset..offset + after.len()) == Some(after)
                        && has_key(columns, &values, row)
                })?;
                let (mut bytes, origin) = self.read(page)?;
                let mut row = found.bytes(&bytes).to_vec();
                row.get_mut(offset..offset + before.len())
                    .ok_or(mismatch("a change past the end of the row"))?
                    .copy_from_slice(before);
                bak_redo::replace_record(&mut bytes, found.slot, &row)
                    .map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity);
                self.count("modify_row");
                Ok(())
            }
            (Operation::ModifyColumns, Context::Clustered) => {
                let columns = key.ok_or(unsupported(
                    "a table without the key of its clustered index",
                ))?;
                let regions = column_regions(record).map_err(unsupported)?;
                let values = key_values(columns, record.element(2).unwrap_or_default())
                    .map_err(unsupported)?;
                let (page, found) = self.locate(at, unit, Wanted::Live, &|row| {
                    regions.iter().all(|&(_, after_at, _, after)| {
                        row.get(after_at..after_at + after.len()) == Some(after)
                    }) && has_key(columns, &values, row)
                })?;
                let (mut bytes, origin) = self.read(page)?;
                let row = columns_before(found.bytes(&bytes), &regions).ok_or(mismatch(
                    "the regions of the change do not fall where the record says",
                ))?;
                bak_redo::replace_record(&mut bytes, found.slot, &row)
                    .map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity);
                self.count("modify_columns");
                Ok(())
            }
            _ => Err(unsupported("the operation has no undo in this context")),
        }
    }

    fn fragment_step(
        &mut self,
        at: At,
        record: &LogRecord<'_>,
        identity: u64,
        slot: i16,
    ) -> Result<(), Error> {
        let unsupported = |what| Error::Unsupported { at, what };
        let mismatch = |what| Error::Mismatch { at, what };
        if !matches!(record.context, Context::TextMix | Context::TextTree) {
            return Err(unsupported("a change of large values in another context"));
        }
        let mixed = record.context == Context::TextMix;
        let slot =
            usize::try_from(slot).map_err(|_| mismatch("a record of a fragment without a slot"))?;
        let (mut bytes, origin) = self.read(at.page)?;
        if page_unit(&bytes) != Some(identity) {
            return Err(mismatch("the page of the fragment belongs to another unit"));
        }
        let found = bak_redo::page_records(&bytes)
            .into_iter()
            .find(|record| record.slot == slot)
            .ok_or(mismatch("no record at the slot of the fragment"))?;
        let current = found.bytes(&bytes).to_vec();
        match record.operation {
            Operation::InsertRows => {
                if record.elements.len() != 3 {
                    return Err(unsupported("an insert of more than one fragment"));
                }
                if Some(current.as_slice()) != record.element(0) {
                    return Err(mismatch(
                        "the fragment at the slot is not the one the transaction wrote",
                    ));
                }
                bak_redo::undo_fragment_insert(&mut bytes, slot)
                    .map_err(|error| fail(at, error))?;
                self.count("fragment_insert");
            }
            Operation::DeleteRows => {
                let fragment = record.element(0).unwrap_or_default();
                let status = *fragment
                    .first()
                    .ok_or(mismatch("a delete of a fragment without the fragment"))?;
                let tag = if status & VERSIONING_TAG != 0 {
                    VERSIONING_TAG_LEN
                } else {
                    0
                };
                if record_type(status) != TYPE_BLOB_FRAGMENT
                    || u16_at(fragment, 2).map(|stated| usize::from(stated) + tag)
                        != Some(fragment.len())
                {
                    return Err(unsupported("a deleted fragment of another form"));
                }
                if current.len() != DELETED_FRAGMENT_LEN
                    || current.first() != Some(&DELETED_FRAGMENT)
                {
                    return Err(mismatch(
                        "the record at the slot is not the deleted version record of a fragment",
                    ));
                }
                bak_redo::undo_fragment_delete(&mut bytes, slot, fragment)
                    .map_err(|error| fail(at, error))?;
                if mixed {
                    bak_redo::release_reserved(
                        &mut bytes,
                        fragment.len().saturating_sub(DELETED_FRAGMENT_LEN),
                    )
                    .map_err(|error| fail(at, error))?;
                }
                self.count("fragment_delete");
            }
            Operation::ModifyRow => {
                let change = match record.payload {
                    bak_logrec::Payload::Row(change) => change,
                    _ => return Err(unsupported("a change of a fragment of another form")),
                };
                let (before, after) = (
                    record.element(0).unwrap_or_default(),
                    record.element(1).unwrap_or_default(),
                );
                let (tag_before, tag_after) = (
                    record.element(4).unwrap_or_default(),
                    record.element(5).unwrap_or_default(),
                );
                if !before.is_empty() && before.len() != usize::from(change.modify_size) {
                    return Err(unsupported(
                        "a before image of another length than the change",
                    ));
                }
                let offset = usize::from(change.offset);
                if current.get(offset..offset + after.len()) != Some(after) {
                    return Err(mismatch("the fragment does not hold the after image"));
                }
                let status = *current.first().ok_or(mismatch("an empty fragment"))?;
                if record_type(status) != TYPE_BLOB_FRAGMENT {
                    return Err(mismatch("the record at the slot is no fragment"));
                }
                let tagged = status & VERSIONING_TAG != 0;
                if !tag_after.is_empty() {
                    let tag = current
                        .len()
                        .checked_sub(VERSIONING_TAG_LEN)
                        .filter(|_| tagged && tag_after.len() == VERSIONING_TAG_LEN)
                        .ok_or(unsupported("a change of a version tag of another form"))?;
                    if current.get(tag..) != Some(tag_after) {
                        return Err(mismatch("the fragment does not hold the version tag after"));
                    }
                }
                let mut fragment = current.clone();
                fragment
                    .splice(offset..offset + after.len(), before.iter().copied())
                    .for_each(drop);
                if !tag_before.is_empty() {
                    let tag = fragment
                        .len()
                        .checked_sub(VERSIONING_TAG_LEN)
                        .filter(|_| tagged && tag_before.len() == VERSIONING_TAG_LEN)
                        .ok_or(unsupported("a change of a version tag of another form"))?;
                    fragment
                        .get_mut(tag..)
                        .ok_or(mismatch("a fragment shorter than its version tag"))?
                        .copy_from_slice(tag_before);
                }
                let stated = fragment
                    .len()
                    .checked_sub(if tagged { VERSIONING_TAG_LEN } else { 0 })
                    .and_then(|stated| u16::try_from(stated).ok())
                    .ok_or(mismatch("a fragment of an impossible length"))?;
                fragment
                    .get_mut(2..4)
                    .ok_or(mismatch("a fragment shorter than its header"))?
                    .copy_from_slice(&stated.to_le_bytes());
                bak_redo::replace_record(&mut bytes, slot, &fragment)
                    .map_err(|error| fail(at, error))?;
                if mixed && fragment.len() > current.len() {
                    bak_redo::release_reserved(&mut bytes, fragment.len() - current.len())
                        .map_err(|error| fail(at, error))?;
                }
                self.count("fragment_modify");
            }
            _ => return Err(unsupported("the operation has no undo in this context")),
        }
        self.write(at.page, bytes, origin, identity);
        Ok(())
    }

    fn count(&mut self, what: &'static str) {
        *self.report.steps.entry(what).or_insert(0) += 1;
    }
}
