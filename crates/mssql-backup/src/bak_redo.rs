use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::Arc,
};

use crate::{
    bak_bytes::{u8_at, u16_at},
    bak_catalog::KeyColumn,
    bak_checksum::{Integrity, PAGE_SIZE, page_checksum, page_integrity},
    bak_footprint::{self, Class, Refusal, Treatment, Units},
    bak_guard::{self, Against, KeptSlots},
    bak_logrec::{
        self, CountDelta, DeleteSplit, LogRecord, Payload, RootChange, RowChange, SetBits,
        SetFreeSpace,
    },
    bak_logscan::{self, Context, Operation, PageRef, Record, TransactionId},
    bak_overlay::PageOverlay,
    bak_pagemap,
    bak_read::{PageBytes, PageSource},
    bak_record::{self, RecordKind},
    media::Lsn,
};

const FLAGS_AT: usize = 4;
pub(crate) const SLOT_COUNT_AT: usize = 22;
const FREE_COUNT_AT: usize = 28;
const FREE_DATA_AT: usize = 30;
const RESERVED_COUNT_AT: usize = 38;
const XACT_RESERVED_AT: usize = 50;
const RESERVING_TRANSACTION_AT: usize = 52;
const GHOST_COUNT_AT: usize = 58;
const TORN_BITS_AT: usize = 60;
const MIN_LEN_AT: usize = 14;
const HEADER_SIZE: usize = 96;
const LEVEL_AT: usize = 3;
const TYPE_DATA: u8 = 1;
const TYPE_IAM: u8 = 10;
const IAM_HEADER_LEN: usize = 94;
const IAM_START_PAGE_AT: usize = 40;
const IAM_BITMAP_LEN: usize = 7992;
const ALLOCATION_UNIT_ID_AT: usize = 4;
const FIRST_PAGE_AT: usize = 27;
const ROOT_PAGE_AT: usize = 33;
const FIRST_IAM_AT: usize = 39;
const PAGE_ID_LEN: usize = 6;
const FLAG_CHECKSUM: u16 = 0x0200;
const FLAG_SLOT_ORDER: u16 = 0x0004;
pub const WRITE_TIME_FLAG_BITS: u16 = 0xE200;
const TYPE_BITS: u8 = 0x0E;
const LEAST_ROOM: usize = 9;
const VERSIONING_TAG: u8 = 0x40;
const VERSIONING_TAG_LEN: usize = 14;
const TYPE_PRIMARY: u8 = 0;
const TYPE_INDEX: u8 = 3;
const TYPE_BLOB_FRAGMENT: u8 = 4;
const TYPE_GHOST_INDEX: u8 = 5;
const TYPE_GHOST_DATA: u8 = 6;
const TYPE_GHOST_VERSION: u8 = 7;
const HAS_NULL_BITMAP: u8 = 0x10;
const HAS_VARIABLE_COLUMNS: u8 = 0x20;
const DELETED_FRAGMENT_LEN: usize = 1 + VERSIONING_TAG_LEN;
const FLAG_EMPTY_SLOTS: u16 = 0x0008;
const FLAG_IMAGE: u16 = 0x0020;
const IMAGE_MARK_AT: usize = 64;
const STAMPED: u16 = 0x0100;
const LEAVES_STUB: u16 = 0x0400;
pub(crate) const OVER_GHOST: u16 = 2;
const IN_ROW_FORM_MASK: u16 = 0x1FFF;
const IN_ROW_FORM: u16 = 0x1FFC;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_kept_bytes: usize,
    pub max_pages: usize,
    pub max_named_pages: usize,
}

pub(crate) const LIMIT_BYTES: &str = "bytes of the records to redo";
pub(crate) const LIMIT_PAGES: &str = "pages to redo";
const MOST_DROPPED: usize = 256;
const MOST_GROWTHS: usize = 1 << 16;
const PFS_INTERVAL: u32 = 8088;
const TYPE_PFS: u8 = 11;
const TYPE_BULK: u8 = crate::bak_read::TYPE_BULK;
const PFS_RECORD_LEN: usize = 4 + PFS_INTERVAL as usize;
const PFS_OBJECT: u32 = 99;
const MOST_SLOTS: usize = (PAGE_SIZE - HEADER_SIZE) / (LEAST_ROOM + 2);
const PFS_ITSELF: u8 = 0x40;

impl Limits {
    pub const DEFAULT: Limits = Limits {
        max_kept_bytes: 256 << 20,
        max_pages: 1 << 16,
        max_named_pages: 1 << 21,
    };
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    pub page: u32,
    pub lsn: Lsn,
    pub operation: Operation,
    pub context: Context,
}

impl std::fmt::Display for At {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "page {} record {} ({} {})",
            self.page,
            self.lsn,
            self.operation.name(),
            self.context.name()
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("log record {lsn}: {refusal}")]
    Window { lsn: Lsn, refusal: Refusal },
    #[error("{at}: redo of this record is not implemented: {what}")]
    Unsupported { at: At, what: &'static str },
    #[error("{at}: the record follows page LSN {expected}, and the page carries {found}")]
    ChainBroken { at: At, expected: Lsn, found: Lsn },
    #[error("{at}: the backup does not hold the page, and the record does not format it")]
    MissingPage { at: At },
    #[error(
        "{at}: the last record of the page is not redone, so the page is not the page at the end of the window"
    )]
    Unfinished { at: At },
    #[error("{at}: the page does not hold what the record changes: {what}")]
    Mismatch { at: At, what: &'static str },
    #[error("page {page} of the backup: {what}")]
    CopyPage { page: u32, what: &'static str },
    #[error("log record {lsn}: {source}")]
    Record {
        lsn: Lsn,
        #[source]
        source: bak_logrec::Error,
    },
    #[error("the window is larger than the redo keeps: {0}")]
    Limit(&'static str),
    #[error("page map: {0}")]
    PageMap(#[from] bak_pagemap::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::Window { refusal, .. } => refusal.code(),
            Error::Unsupported { .. } | Error::Unfinished { .. } => "log_redo_unsupported",
            Error::ChainBroken { .. } | Error::MissingPage { .. } => "log_chain_broken",
            Error::Mismatch { .. } | Error::CopyPage { .. } => "log_redo_mismatch",
            Error::Record { .. } => "log_operation_unknown",
            Error::Limit(_) => "log_window_limit",
            Error::PageMap(_) => "page_map",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Kept {
    lsn: Lsn,
    operation: Operation,
    context: Context,
    transaction: TransactionId,
    tag_bits: u16,
    fixed_len: u16,
    flag_bits: u16,
    previous: Lsn,
    page: Option<PageRef>,
    bytes: Arc<[u8]>,
    shared: bool,
    undoes: Option<Box<Kept>>,
    moved: Option<Box<[Box<[u8]>]>>,
}

impl Kept {
    pub fn lsn(&self) -> Lsn {
        self.lsn
    }

    pub fn operation(&self) -> Operation {
        self.operation
    }

    pub fn context(&self) -> Context {
        self.context
    }

    pub fn transaction(&self) -> TransactionId {
        self.transaction
    }

    pub fn record(&self) -> Record<'_> {
        Record {
            lsn: self.lsn,
            operation: self.operation,
            context: self.context,
            transaction: self.transaction,
            tag_bits: self.tag_bits,
            fixed_len: self.fixed_len,
            flag_bits: self.flag_bits,
            previous: self.previous,
            page: self.page,
            bytes: &self.bytes,
        }
    }

    pub fn from_record(record: &Record<'_>, length: usize) -> Option<Kept> {
        Some(Kept {
            lsn: record.lsn,
            operation: record.operation,
            context: record.context,
            transaction: record.transaction,
            tag_bits: record.tag_bits,
            fixed_len: record.fixed_len,
            flag_bits: record.flag_bits,
            previous: record.previous,
            page: record.page,
            bytes: record.bytes.get(..length)?.into(),
            shared: false,
            undoes: None,
            moved: None,
        })
    }

    fn taken_back(&self, records: &[Kept]) -> Kept {
        let there = records
            .binary_search_by_key(&self.lsn, |record| record.lsn)
            .ok()
            .and_then(|index| records.get(index));
        Kept {
            bytes: Arc::clone(&there.unwrap_or(self).bytes),
            shared: there.is_some(),
            undoes: None,
            moved: None,
            ..*self
        }
    }

    #[doc(hidden)]
    pub fn gone_wrong(&self, slot: Option<i16>, modify_size: Option<u16>) -> Kept {
        let mut wrong = self.clone();
        if let (Some(slot), Some(detail)) = (
            slot,
            wrong.page.as_mut().and_then(|page| page.detail.as_mut()),
        ) {
            detail.slot = slot;
        }
        if let Some(size) = modify_size {
            let mut bytes = self.bytes.to_vec();
            if let Some(field) = bytes.get_mut(58..60) {
                field.copy_from_slice(&size.to_le_bytes());
            }
            wrong.bytes = bytes.into();
        }
        wrong
    }

    pub(crate) fn cost(&self) -> usize {
        let moved = self.moved.as_deref().map_or(0, |rows| {
            rows.iter()
                .map(|row| row.len() + 2 * size_of::<Box<[u8]>>())
                .sum::<usize>()
        });
        let length = if self.shared { 0 } else { self.bytes.len() };
        Kept::cost_of(length) + self.undoes.as_deref().map_or(0, Kept::cost) + moved
    }

    pub(crate) const fn cost_of(length: usize) -> usize {
        length + 2 * size_of::<Kept>()
    }

    pub fn parse(&self) -> Result<LogRecord<'_>, Error> {
        bak_logrec::parse(&self.record()).map_err(|source| Error::Record {
            lsn: self.lsn,
            source,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Named {
    lsn: Lsn,
    operation: Operation,
    context: Context,
}

#[derive(Debug, Clone)]
pub struct PageHistory {
    records: Vec<Kept>,
    last: Named,
    class: Class,
    versions: Versions,
    dropped: VecDeque<Lsn>,
    guard: Option<Option<Arc<[KeyColumn]>>>,
    copy: CopyPage,
    grown: Option<Lsn>,
    tally: Tally,
    held: Option<Lsn>,
    given: BTreeMap<u16, bool>,
    until: Option<Lsn>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tally {
    records: u64,
    numbers: u64,
}

impl Tally {
    fn add(&mut self, lsn: Lsn) {
        let place = (u64::from(lsn.vlf) << 32) | u64::from(lsn.block);
        let number = place ^ (u64::from(lsn.slot) << 48);
        self.records += 1;
        self.numbers = self.numbers.rotate_left(7) ^ number;
    }

    fn of(records: &[Kept]) -> Tally {
        let mut tally = Tally::default();
        for kept in records {
            tally.add(kept.lsn);
        }
        tally
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopyPage {
    Ours,
    Foreign,
    Unknown,
}

impl PageHistory {
    pub fn records(&self) -> &[Kept] {
        &self.records
    }

    pub fn last_named(&self) -> Lsn {
        self.last.lsn
    }

    #[doc(hidden)]
    pub fn with_records(&self, records: Vec<Kept>) -> PageHistory {
        let mut other = self.clone();
        if let Some(last) = records.last() {
            other.last = Named {
                lsn: last.lsn,
                operation: last.operation,
                context: last.context,
            };
        }
        other.tally = Tally::of(&records);
        other.records = records;
        other
    }

    #[doc(hidden)]
    pub fn without_record(&self, index: usize) -> PageHistory {
        let mut other = self.clone();
        if index < other.records.len() {
            other.records.remove(index);
        }
        other
    }

    #[doc(hidden)]
    pub fn without_record_and_count(&self, index: usize) -> PageHistory {
        let mut other = self.without_record(index);
        other.tally = Tally::of(&other.records);
        other
    }

    fn formats_over(&self, copy: &PageBytes) -> bool {
        self.records
            .first()
            .filter(|first| first.operation == Operation::FormatPage)
            .zip(bak_logscan::page_lsn(copy))
            .is_some_and(|(first, number)| {
                number < first.lsn || self.until.is_some_and(|until| number > until)
            })
    }

    #[doc(hidden)]
    pub fn key_columns(&self) -> Option<&[KeyColumn]> {
        self.guard.as_ref()?.as_deref()
    }

    pub fn class(&self) -> Class {
        self.class
    }
}

pub type HeldLsn<'h> = dyn FnMut(u32) -> Result<Option<Lsn>, Error> + 'h;

#[derive(Debug)]
struct Planned {
    records: Vec<Kept>,
    tally: Tally,
    given: BTreeMap<u16, bool>,
    unit: u64,
    class: Class,
    held: Option<Lsn>,
    dropped: VecDeque<Lsn>,
    foreign: bool,
    left_out: bool,
    confirmed: bool,
}

pub(crate) const NAMED_COST: usize = 2 * size_of::<(u32, Named)>();
pub(crate) const PLANNED_COST: usize = 2 * size_of::<(u32, Planned)>();

type PutRows = (u32, Vec<Box<[u8]>>);

#[derive(Debug)]
pub struct Planner<'a> {
    units: &'a Units,
    first: Lsn,
    limits: Limits,
    pages: BTreeMap<u32, Planned>,
    named: HashMap<u32, Named>,
    kept_bytes: usize,
    kept_pages: usize,
    versioned: Option<bool>,
    rows_versioned: bool,
    keys: Option<UnitKeys>,
    last: Option<Lsn>,
    grown: Vec<(Lsn, u32, u32)>,
    put: HashMap<TransactionId, PutRows>,
    stats: PlanStats,
}

pub type UnitKeys = HashMap<u64, Arc<[KeyColumn]>>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanStats {
    pub before_window: u64,
    pub redo: BTreeMap<Class, u64>,
    pub outside: BTreeMap<Class, u64>,
    pub refusals: BTreeMap<Refusal, (u64, Lsn)>,
}

impl<'a> Planner<'a> {
    pub fn versioned(mut self, versioned: bool) -> Planner<'a> {
        self.versioned = Some(versioned);
        self
    }

    pub fn until(mut self, last: Lsn) -> Planner<'a> {
        self.last = Some(last);
        self
    }

    pub fn guarded(mut self, keys: UnitKeys) -> Planner<'a> {
        self.keys = Some(keys);
        self
    }

    pub fn new(units: &'a Units, first: Lsn, limits: Limits) -> Planner<'a> {
        Planner {
            units,
            first,
            limits,
            pages: BTreeMap::new(),
            named: HashMap::new(),
            kept_bytes: 0,
            kept_pages: 0,
            versioned: None,
            rows_versioned: false,
            keys: None,
            last: None,
            grown: Vec::new(),
            put: HashMap::new(),
            stats: PlanStats::default(),
        }
    }

    pub fn record(&mut self, record: &Record<'_>) -> Result<(), Error> {
        self.record_on(record, &mut |_| Ok(None))
    }

    pub fn record_on(&mut self, record: &Record<'_>, held: &mut HeldLsn<'_>) -> Result<(), Error> {
        self.record_taking_back(record, held, None)
    }

    pub fn record_taking_back(
        &mut self,
        record: &Record<'_>,
        held: &mut HeldLsn<'_>,
        undone: Option<&Kept>,
    ) -> Result<(), Error> {
        if record.lsn < self.first {
            self.stats.before_window += 1;
            return Ok(());
        }
        let parsed = bak_logrec::parse(record).map_err(|source| Error::Record {
            lsn: record.lsn,
            source,
        })?;
        let moved = self.rows_moved(&parsed);
        if let Some(target) = parsed.page
            && target.page.file == bak_footprint::DATA_FILE
        {
            if self.named.len() >= self.limits.max_named_pages
                && !self.named.contains_key(&target.page.page)
            {
                return Err(Error::Limit("pages the records of the window name"));
            }
            let named = Named {
                lsn: record.lsn,
                operation: record.operation,
                context: record.context,
            };
            if self.named.insert(target.page.page, named).is_none() {
                self.keep(NAMED_COST)?;
            }
        }
        match bak_footprint::treatment(&parsed, self.units) {
            Treatment::Outside(class) => {
                *self.stats.outside.entry(class).or_insert(0) += 1;
                if let Some(target) = parsed.page
                    && target.page.file == bak_footprint::DATA_FILE
                    && let Some(planned) = self.pages.get_mut(&target.page.page)
                {
                    planned.confirmed |= planned.held == Some(record.lsn);
                }
                if record.operation == Operation::FormatPage
                    && let Some(target) = parsed.page
                    && target.page.file == bak_footprint::DATA_FILE
                    && let Some(left) = self.pages.remove(&target.page.page)
                {
                    self.forget(&left.records);
                }
            }
            Treatment::Refuse(refusal) => {
                self.stats
                    .refusals
                    .entry(refusal)
                    .or_insert((0, record.lsn))
                    .0 += 1;
            }
            Treatment::Redo(class) => {
                *self.stats.redo.entry(class).or_insert(0) += 1;
                if class == Class::TableRows && writes_versioned_row(&parsed) {
                    self.rows_versioned = true;
                }
                if class == Class::FileHeader
                    && self.grown.len() < MOST_GROWTHS
                    && let Some((before, after)) = growth(&parsed)
                {
                    self.grown.push((record.lsn, before, after));
                }
                let Some(target) = parsed.page else {
                    return Ok(());
                };
                let page = target.page.page;
                if record.operation == Operation::FormatPage
                    && let Some(planned) = self.pages.get_mut(&page)
                {
                    let left = std::mem::take(&mut planned.records);
                    planned.tally = Tally::default();
                    planned.unit = target.allocation_unit;
                    planned.class = class;
                    self.forget(&left);
                }
                if !self.pages.contains_key(&page) {
                    if self.pages.len() >= self.limits.max_named_pages {
                        return Err(Error::Limit("pages the records of the window name"));
                    }
                    let number = held(page)?;
                    let foreign = number
                        .zip(self.last)
                        .is_some_and(|(number, last)| number > last);
                    self.pages.insert(
                        page,
                        Planned {
                            records: Vec::new(),
                            tally: Tally::default(),
                            given: BTreeMap::new(),
                            unit: target.allocation_unit,
                            class,
                            held: number.filter(|_| !foreign),
                            dropped: VecDeque::new(),
                            foreign,
                            left_out: false,
                            confirmed: false,
                        },
                    );
                    self.keep(PLANNED_COST)?;
                }
                let Some(planned) = self.pages.get_mut(&page) else {
                    return Ok(());
                };
                planned.confirmed |= planned.held == Some(record.lsn);
                if planned.held.is_some_and(|lsn| record.lsn <= lsn) {
                    planned.left_out = true;
                    if class == Class::Pfs {
                        if planned.dropped.len() == MOST_DROPPED {
                            planned.dropped.pop_front();
                        } else {
                            self.kept_bytes = self.kept_bytes.saturating_add(size_of::<Lsn>());
                        }
                        planned.dropped.push_back(record.lsn);
                        for (at, allocated) in allocations(&parsed) {
                            if planned.given.insert(at, allocated).is_none() {
                                self.kept_bytes = self.kept_bytes.saturating_add(GIVEN_COST);
                            }
                        }
                        if self.kept_bytes > self.limits.max_kept_bytes {
                            return Err(Error::Limit(LIMIT_BYTES));
                        }
                    }
                    return Ok(());
                }
                let mut kept = Kept::from_record(record, parsed.length)
                    .ok_or(Error::Limit("a record longer than its bytes"))?;
                kept.undoes = undone.map(|undone| Box::new(undone.taken_back(&planned.records)));
                kept.moved = moved;
                planned.tally.add(kept.lsn);
                if planned.records.is_empty() {
                    self.kept_pages += 1;
                }
                self.kept_bytes = self.kept_bytes.saturating_add(kept.cost());
                planned.records.push(kept);
                if self.kept_bytes > self.limits.max_kept_bytes {
                    return Err(Error::Limit(LIMIT_BYTES));
                }
                if self.kept_pages > self.limits.max_pages {
                    return Err(Error::Limit(LIMIT_PAGES));
                }
            }
        }
        Ok(())
    }

    fn rows_moved(&mut self, record: &LogRecord<'_>) -> Option<Box<[Box<[u8]>]>> {
        if record.transaction.is_none() {
            return None;
        }
        if matches!(
            record.operation,
            Operation::CommitXact | Operation::AbortXact
        ) {
            self.put.remove(&record.transaction);
            return None;
        }
        if record.context != Context::Clustered {
            return None;
        }
        match (record.operation, &record.payload) {
            (Operation::InsertRows, _) if !record.is_compensation() => {
                let page = record.page?.page.page;
                let (of, rows) = self.put.entry(record.transaction).or_default();
                if *of != page {
                    *of = page;
                    rows.clear();
                }
                if rows.len() > 2 * MOST_SLOTS {
                    rows.drain(..MOST_SLOTS);
                }
                let count = record.elements.len().saturating_sub(2);
                rows.extend(
                    record
                        .elements
                        .iter()
                        .take(count)
                        .map(|row| Box::from(*row)),
                );
                None
            }
            (Operation::DeleteSplit, Payload::DeleteSplit(split)) => {
                let (_, rows) = self.put.remove(&record.transaction)?;
                let first = rows.len().checked_sub(usize::from(split.rows))?;
                rows.get(first..).map(Box::from)
            }
            _ => None,
        }
    }

    fn keep(&mut self, bytes: usize) -> Result<(), Error> {
        self.kept_bytes = self.kept_bytes.saturating_add(bytes);
        if self.kept_bytes > self.limits.max_kept_bytes {
            return Err(Error::Limit(LIMIT_BYTES));
        }
        Ok(())
    }

    fn forget(&mut self, records: &[Kept]) {
        if !records.is_empty() {
            self.kept_pages = self.kept_pages.saturating_sub(1);
            let bytes: usize = records.iter().map(Kept::cost).sum();
            self.kept_bytes = self.kept_bytes.saturating_sub(bytes);
        }
    }

    pub fn finish(self) -> Plan {
        let named = self.named;
        let versions = match (self.versioned, self.rows_versioned) {
            (Some(true), _) | (None, true) => Versions::Kept,
            (Some(false), false) => Versions::Never,
            (Some(false), true) | (None, false) => Versions::Unknown,
        };
        let skipped: BTreeSet<u32> = named
            .keys()
            .filter(|page| !self.pages.contains_key(page))
            .copied()
            .collect();
        let pages = self
            .pages
            .into_iter()
            .filter_map(|(page, planned)| {
                let last = named.get(&page).copied()?;
                let copy = if planned.foreign {
                    CopyPage::Foreign
                } else if self.last.is_some() && planned.left_out && !planned.confirmed {
                    CopyPage::Unknown
                } else {
                    CopyPage::Ours
                };
                Some((
                    page,
                    PageHistory {
                        copy,
                        grown: self
                            .grown
                            .iter()
                            .find(|(_, before, after)| {
                                planned.class == Class::Pfs
                                    && planned.held.is_none()
                                    && !planned.foreign
                                    && page > 0
                                    && page.is_multiple_of(PFS_INTERVAL)
                                    && (*before..*after).contains(&page)
                            })
                            .map(|(lsn, _, _)| *lsn),
                        guard: self
                            .keys
                            .as_ref()
                            .map(|keys| keys.get(&(planned.unit & !0xFFFF)).cloned()),
                        tally: planned.tally,
                        held: planned.held,
                        given: planned.given,
                        until: self.last,
                        records: planned.records,
                        dropped: planned.dropped,
                        last,
                        class: planned.class,
                        versions: match planned.class {
                            Class::Catalog => Versions::Never,
                            _ => versions,
                        },
                    },
                ))
            })
            .collect();
        Plan {
            pages,
            skipped,
            stats: self.stats,
        }
    }
}

fn writes_versioned_row(record: &LogRecord<'_>) -> bool {
    record.operation == Operation::InsertRows
        && matches!(record.context, Context::Clustered | Context::Heap)
        && !record.is_compensation()
        && record.element(0).is_some_and(|row| {
            row.first().is_some_and(|status| {
                record_type(*status) == TYPE_PRIMARY && status & VERSIONING_TAG != 0
            }) && row.ends_with(&Stamp::Transaction(record.transaction).tag()[8..])
        })
}

pub(crate) fn rows_cost(record: &LogRecord<'_>) -> usize {
    let count = record.elements.len().saturating_sub(2);
    let rows = record.elements.iter().take(count);
    rows.map(|row| row.len() + 2 * size_of::<Box<[u8]>>()).sum()
}

pub(crate) fn dropped_cost(record: &LogRecord<'_>) -> usize {
    size_of::<Lsn>() + allocations(record).len() * GIVEN_COST
}

const GIVEN_COST: usize = 4 * size_of::<(u16, bool)>();

#[derive(Debug, Clone)]
pub struct Plan {
    pages: BTreeMap<u32, PageHistory>,
    skipped: BTreeSet<u32>,
    stats: PlanStats,
}

impl Plan {
    pub fn pages(&self) -> impl ExactSizeIterator<Item = (u32, &PageHistory)> + '_ {
        self.pages.iter().map(|(page, history)| (*page, history))
    }

    pub fn stats(&self) -> &PlanStats {
        &self.stats
    }

    pub fn skipped(&self) -> &BTreeSet<u32> {
        &self.skipped
    }

    pub fn refusal(&self) -> Option<(Lsn, Refusal)> {
        self.stats
            .refusals
            .iter()
            .map(|(refusal, (_, lsn))| (*lsn, *refusal))
            .min()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redone {
    Current,
    Page {
        bytes: Box<PageBytes>,
        applied: usize,
    },
}

pub fn redo<S: PageSource>(plan: &Plan, mut source: S) -> Result<PageOverlay<S>, Error> {
    if let Some((lsn, refusal)) = plan.refusal() {
        return Err(Error::Window { lsn, refusal });
    }
    let mut laid = Vec::new();
    let mut copy = Box::new([0_u8; PAGE_SIZE]);
    for (page, history) in plan.pages() {
        let origin = source.read_page(page, &mut copy)?;
        if let Redone::Page { bytes, .. } =
            redo_page(page, origin.is_some().then_some(&*copy), history)?
        {
            laid.push((page, bytes, origin));
        }
    }
    let mut overlay = PageOverlay::new(source);
    for (page, bytes, origin) in laid {
        overlay.insert(page, bytes, origin);
    }
    Ok(overlay)
}

pub fn redo_page(
    page: u32,
    copy: Option<&PageBytes>,
    history: &PageHistory,
) -> Result<Redone, Error> {
    let mut bytes = Box::new([0_u8; PAGE_SIZE]);
    let mut current = None;
    if let Some(copy) = copy {
        *bytes = *copy;
        let ours = match check_copy(page, copy) {
            Err(_) if history.formats_over(copy) => false,
            checked => checked?,
        };
        if ours && history.copy != CopyPage::Foreign {
            current = bak_logscan::page_lsn(copy);
        }
    }
    if history.copy == CopyPage::Unknown {
        return Err(Error::Mismatch {
            at: At {
                page,
                lsn: history.last.lsn,
                operation: history.last.operation,
                context: history.last.context,
            },
            what: "the backup holds the page with a number that no record of the window gave it",
        });
    }
    if copy.is_none()
        && let Some(grown) = history.grown
        && let Some(first) = history.records.first()
    {
        let first = first.parse()?;
        let before = first.page.map(|target| target.previous_page_lsn);
        if first.operation != Operation::FormatPage
            && first.lsn > grown
            && let Some(before) = before.filter(|before| *before < grown)
        {
            blank_pfs(&mut bytes, page, before).map_err(|fail| {
                fail.at(At {
                    page,
                    lsn: first.lsn,
                    operation: first.operation,
                    context: first.context,
                })
            })?;
            current = Some(before);
        }
    }
    let last = At {
        page,
        lsn: history.last.lsn,
        operation: history.last.operation,
        context: history.last.context,
    };
    if Tally::of(&history.records) != history.tally {
        return Err(Error::Mismatch {
            at: last,
            what: "the records of the page are not those the plan of the window counted",
        });
    }
    if current.is_some() && current == history.held {
        has_what_it_was_given(page, &bytes, &history.given)?;
    }
    let mut applied = 0_usize;
    let mut seen: HashSet<Lsn> = HashSet::new();
    let held = current;
    let mut rows = history
        .guard
        .as_ref()
        .and(current.map_or(Some(0), |_| live_rows(&bytes)));
    for kept in history
        .records
        .iter()
        .filter(|kept| held.is_none_or(|lsn| kept.lsn > lsn))
    {
        let record = kept.parse()?;
        let at = At {
            page,
            lsn: record.lsn,
            operation: record.operation,
            context: record.context,
        };
        let target = record.page.ok_or(Error::Mismatch {
            at,
            what: "a record to redo without a page",
        })?;
        if record.operation != Operation::FormatPage {
            let Some(found) = current else {
                return Err(Error::MissingPage { at });
            };
            let forked = history.class == Class::Pfs
                && target.previous_page_lsn < found
                && (Some(target.previous_page_lsn) == held
                    || seen.contains(&target.previous_page_lsn)
                    || history.dropped.contains(&target.previous_page_lsn));
            if target.previous_page_lsn != found && !forked {
                return Err(Error::ChainBroken {
                    at,
                    expected: target.previous_page_lsn,
                    found,
                });
            }
        }
        let undone = kept.undoes.as_deref().map(Kept::parse).transpose()?;
        let guarded = history
            .guard
            .as_ref()
            .zip(usize::try_from(target.slot).ok());
        if history.guard.is_some()
            && let (Payload::DeleteSplit(split), Context::Clustered) =
                (&record.payload, record.context)
        {
            moves_its_rows(&mut bytes, target.slot, *split, kept.moved.as_deref())
                .map_err(|fail| fail.at(at))?;
        }
        let change = rows_left(&record, kept.moved.as_deref());
        if let Some((keys, slot)) = guarded {
            let against = Against {
                keys: keys.as_deref(),
                undone: undone.as_ref(),
                catalog: history.class == Class::Catalog,
            };
            bak_guard::before(&mut bytes, &record, slot, against).map_err(|fail| fail.at(at))?;
        }
        let kept_slots = guarded.and_then(|(_, slot)| KeptSlots::before(&bytes, &record, slot));
        apply(&mut bytes, &record, target.slot, history.versions).map_err(|fail| fail.at(at))?;
        if let Some(kept) = kept_slots {
            kept.hold(&bytes).map_err(|fail| fail.at(at))?;
        }
        if let Some((keys, slot)) = guarded {
            bak_guard::after(&mut bytes, &record, slot, keys.as_deref())
                .map_err(|fail| fail.at(at))?;
        }
        put_lsn(&mut bytes, record.lsn).map_err(|fail| fail.at(at))?;
        rows = match change {
            RowsLeft::More(change) => rows.map(|rows| rows + change),
            RowsLeft::AsWritten => rows.and_then(|_| live_rows(&bytes)),
        };
        current = Some(record.lsn);
        if history.class == Class::Pfs {
            seen.insert(record.lsn);
        }
        applied += 1;
    }
    if current.is_none_or(|lsn| lsn < history.last.lsn) {
        return Err(Error::Unfinished {
            at: At {
                page,
                lsn: history.last.lsn,
                operation: history.last.operation,
                context: history.last.context,
            },
        });
    }
    if applied == 0 {
        return Ok(Redone::Current);
    }
    if let Some(rows) = rows
        && u8_at(bytes.as_slice(), 1) == Some(TYPE_DATA)
        && live_rows(&bytes) != Some(rows)
    {
        return Err(Error::Mismatch {
            at: last,
            what: "the page does not hold as many rows as its records leave",
        });
    }
    check_accounts(&mut bytes).map_err(|fail| {
        fail.at(At {
            page,
            lsn: history.last.lsn,
            operation: history.last.operation,
            context: history.last.context,
        })
    })?;
    seal(&mut bytes);
    Ok(Redone::Page { bytes, applied })
}

enum RowsLeft {
    More(i64),
    AsWritten,
}

fn is_live(row: &[u8]) -> bool {
    row.first()
        .is_some_and(|status| status & 1 == 0 && record_type(*status) == TYPE_PRIMARY)
}

fn live_rows(page: &PageBytes) -> Option<i64> {
    let count = u16_at(page, SLOT_COUNT_AT)?;
    let mut live = 0;
    for slot in 0..usize::from(count) {
        let at = usize::from(u16_at(page, Slots::slot_at(slot).ok()?)?);
        if at != 0 {
            live += i64::from(is_live(page.get(at..)?));
        }
    }
    Some(live)
}

fn rows_left(record: &LogRecord<'_>, moved: Option<&[Box<[u8]>]>) -> RowsLeft {
    let clr = record.is_compensation();
    RowsLeft::More(match (record.operation, record.context) {
        (Operation::FormatPage, _) => return RowsLeft::AsWritten,
        (Operation::InsertRows, Context::Clustered | Context::Heap) if clr => 1,
        (Operation::InsertRows, Context::Clustered | Context::Heap) => {
            let count = record.elements.len().saturating_sub(2);
            let rows = record.elements.iter().take(count);
            rows.map(|row| i64::from(is_live(row))).sum()
        }
        (Operation::DeleteRows, Context::Clustered | Context::Heap) if clr => -1,
        (Operation::DeleteRows, Context::MarkAsGhost) => -1,
        (Operation::DeleteRows, Context::Heap) => -i64::from(record.element(0).is_none_or(is_live)),
        (Operation::DeleteSplit, _) => {
            let rows = moved.unwrap_or_default().iter();
            -rows.map(|row| i64::from(is_live(row))).sum::<i64>()
        }
        _ => 0,
    })
}

pub(crate) fn rows_put(record: &LogRecord<'_>) -> i64 {
    match rows_left(record, None) {
        RowsLeft::More(rows) => rows,
        RowsLeft::AsWritten => 0,
    }
}

fn moves_its_rows(
    page: &mut PageBytes,
    slot: i16,
    split: DeleteSplit,
    moved: Option<&[Box<[u8]>]>,
) -> Result<(), Fail> {
    let moved = moved.ok_or(Fail::Unsupported(
        "a split without the insert of the rows it moves",
    ))?;
    let first = usize::try_from(slot).map_err(|_| Fail::Mismatch("a split without a slot"))?;
    let same = moved.len() == usize::from(split.rows)
        && moved.iter().enumerate().all(|(index, row)| {
            record_at(page, first + index)
                .is_ok_and(|held| is_live(held) == is_live(row) && same_image(held, row))
        });
    if !same {
        return Err(Fail::Mismatch(
            "a split takes other rows off the page than its transaction has put on the other one",
        ));
    }
    Ok(())
}

fn allocations(record: &LogRecord<'_>) -> Vec<(u16, bool)> {
    let allocated = |byte: u8| byte & PFS_ITSELF != 0;
    match &record.payload {
        Payload::SetFreeSpace(space) => vec![(space.offset, allocated(space.new))],
        Payload::Row(change) if record.operation == Operation::ModifyRow => {
            let after = record.element(1).unwrap_or_default();
            after
                .iter()
                .enumerate()
                .filter_map(|(index, byte)| {
                    let at = change.offset.checked_add(u16::try_from(index).ok()?)?;
                    Some((at, allocated(*byte)))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn has_what_it_was_given(
    page: u32,
    bytes: &PageBytes,
    given: &BTreeMap<u16, bool>,
) -> Result<(), Error> {
    if given.is_empty() {
        return Ok(());
    }
    let lacks = Error::CopyPage {
        page,
        what: "it lacks an allocation that its number says it has",
    };
    let Some(at) = Slots::slot_at(0).ok().and_then(|slot| u16_at(bytes, slot)) else {
        return Err(lacks);
    };
    let has = |offset: u16, allocated: bool| {
        u8_at(bytes, usize::from(at) + usize::from(offset))
            .is_some_and(|byte| (byte & PFS_ITSELF != 0) == allocated)
    };
    if given
        .iter()
        .all(|(offset, allocated)| has(*offset, *allocated))
    {
        Ok(())
    } else {
        Err(lacks)
    }
}

fn growth(record: &LogRecord<'_>) -> Option<(u32, u32)> {
    if record.operation != Operation::FileHdrModify || record.is_compensation() {
        return None;
    }
    let size = |index: usize| bak_pagemap::file_size_of_record(record.element(index)?).ok();
    let (before, after) = (size(0)?, size(1)?);
    (before < after).then_some((before, after))
}

fn blank_pfs(out: &mut PageBytes, page: u32, lsn: Lsn) -> Result<(), Fail> {
    let end = HEADER_SIZE + PFS_RECORD_LEN;
    out.fill(0);
    put(out, 0, &[1, TYPE_PFS])?;
    put16(out, FLAGS_AT, FLAG_CHECKSUM)?;
    put16(out, SLOT_COUNT_AT, 1)?;
    put(out, 24, &PFS_OBJECT.to_le_bytes())?;
    put(out, 32, &page.to_le_bytes())?;
    put16(out, 36, bak_footprint::DATA_FILE)?;
    put16(out, HEADER_SIZE + 2, to16(PFS_RECORD_LEN)?)?;
    put(out, HEADER_SIZE + 4, &[PFS_ITSELF])?;
    put_lsn(out, lsn)?;
    let mut slots = Slots { page: out };
    slots.set(0, HEADER_SIZE)?;
    slots.set_free(end, Slots::array_start(1)? - end)
}

pub(crate) fn held_lsn<S: PageSource>(
    source: &mut S,
    page: u32,
    copy: &mut PageBytes,
) -> Result<Option<Lsn>, Error> {
    if source.read_page(page, copy)?.is_none() || !check_copy(page, copy).unwrap_or(false) {
        return Ok(None);
    }
    Ok(bak_logscan::page_lsn(copy))
}

fn check_copy(page: u32, copy: &PageBytes) -> Result<bool, Error> {
    let names_itself = u8_at(copy, 0) == Some(1)
        && crate::bak_bytes::u32_at(copy, 32) == Some(page)
        && u16_at(copy, 36) == Some(bak_footprint::DATA_FILE);
    if !names_itself {
        return Ok(false);
    }
    match page_integrity(copy) {
        Integrity::Checksum { stored, computed } if stored != computed => {
            return Err(Error::CopyPage {
                page,
                what: "it fails its checksum",
            });
        }
        Integrity::TornPage { .. } => {
            return Err(Error::CopyPage {
                page,
                what: "it carries torn-page bits, which this reader does not undo",
            });
        }
        Integrity::InvalidProtection { .. } => {
            return Err(Error::CopyPage {
                page,
                what: "its protection field is invalid",
            });
        }
        Integrity::Checksum { .. } | Integrity::Unprotected => {}
    }
    Ok(true)
}

pub(crate) fn seal(page: &mut PageBytes) {
    if u16_at(page, FLAGS_AT).is_some_and(|flags| flags & FLAG_CHECKSUM != 0) {
        let sum = page_checksum(page);
        let _ = put(page, TORN_BITS_AT, &sum.to_le_bytes());
    }
}

pub fn write_time_normalized(page: &PageBytes) -> Box<PageBytes> {
    let mut out = Box::new(*page);
    if let Some(flags) = u16_at(out.as_slice(), FLAGS_AT) {
        let _ = put(
            &mut out,
            FLAGS_AT,
            &(flags & !WRITE_TIME_FLAG_BITS).to_le_bytes(),
        );
    }
    let _ = put(&mut out, TORN_BITS_AT, &[0; 4]);
    out
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Fail {
    Unsupported(&'static str),
    Mismatch(&'static str),
}

impl Fail {
    fn at(self, at: At) -> Error {
        match self {
            Fail::Unsupported(what) => Error::Unsupported { at, what },
            Fail::Mismatch(what) => Error::Mismatch { at, what },
        }
    }
}

const OUT_OF_PAGE: Fail = Fail::Mismatch("a change reaches past the page");

fn put(page: &mut PageBytes, at: usize, bytes: &[u8]) -> Result<(), Fail> {
    page.get_mut(at..at.checked_add(bytes.len()).ok_or(OUT_OF_PAGE)?)
        .ok_or(OUT_OF_PAGE)?
        .copy_from_slice(bytes);
    Ok(())
}

fn get16(page: &PageBytes, at: usize) -> Result<u16, Fail> {
    u16_at(page, at).ok_or(OUT_OF_PAGE)
}

fn put16(page: &mut PageBytes, at: usize, value: u16) -> Result<(), Fail> {
    put(page, at, &value.to_le_bytes())
}

fn to16(value: usize) -> Result<u16, Fail> {
    u16::try_from(value).map_err(|_| OUT_OF_PAGE)
}

fn put_lsn(page: &mut PageBytes, lsn: Lsn) -> Result<(), Fail> {
    let at = bak_logscan::PAGE_LSN_AT;
    put(page, at, &lsn.vlf.to_le_bytes())?;
    put(page, at + 4, &lsn.block.to_le_bytes())?;
    put(page, at + 8, &lsn.slot.to_le_bytes())
}

struct Slots<'a> {
    page: &'a mut PageBytes,
}

impl Slots<'_> {
    fn count(&self) -> Result<usize, Fail> {
        get16(self.page, SLOT_COUNT_AT).map(usize::from)
    }

    fn slot_at(index: usize) -> Result<usize, Fail> {
        index
            .checked_add(1)
            .and_then(|n| n.checked_mul(2))
            .and_then(|n| PAGE_SIZE.checked_sub(n))
            .filter(|at| *at >= HEADER_SIZE)
            .ok_or(Fail::Mismatch("the slot array reaches the page header"))
    }

    fn get(&self, index: usize) -> Result<usize, Fail> {
        get16(self.page, Slots::slot_at(index)?).map(usize::from)
    }

    fn set(&mut self, index: usize, offset: usize) -> Result<(), Fail> {
        put16(self.page, Slots::slot_at(index)?, to16(offset)?)
    }

    fn record(&self, slot: usize) -> Result<usize, Fail> {
        if slot >= self.count()? {
            return Err(Fail::Mismatch("the slot is past the slot array"));
        }
        let at = self.get(slot)?;
        if at < HEADER_SIZE || at >= self.free_data()? {
            return Err(Fail::Mismatch(
                "the slot is empty or points outside the record area",
            ));
        }
        Ok(at)
    }

    fn free_data(&self) -> Result<usize, Fail> {
        get16(self.page, FREE_DATA_AT).map(usize::from)
    }

    fn free_count(&self) -> Result<usize, Fail> {
        get16(self.page, FREE_COUNT_AT).map(usize::from)
    }

    fn set_free(&mut self, data: usize, count: usize) -> Result<(), Fail> {
        put16(self.page, FREE_DATA_AT, to16(data)?)?;
        put16(self.page, FREE_COUNT_AT, to16(count)?)
    }

    fn add_ghosts(&mut self, delta: i32) -> Result<(), Fail> {
        let ghosts = i32::from(get16(self.page, GHOST_COUNT_AT)?);
        let ghosts = u16::try_from(ghosts + delta)
            .map_err(|_| Fail::Mismatch("the ghost count of the page does not allow the change"))?;
        put16(self.page, GHOST_COUNT_AT, ghosts)
    }

    fn array_start(count: usize) -> Result<usize, Fail> {
        count
            .checked_mul(2)
            .and_then(|n| PAGE_SIZE.checked_sub(n))
            .ok_or(Fail::Mismatch("the slot array does not fit the page"))
    }

    fn write_row(&mut self, at: usize, row: &[u8], limit: usize) -> Result<(), Fail> {
        put(self.page, at, row)?;
        let end = at + row.len();
        if end + 2 <= limit {
            put(self.page, end, &[0, 0])?;
        }
        Ok(())
    }

    fn clear_slot_order(&mut self) -> Result<(), Fail> {
        let flags = get16(self.page, FLAGS_AT)?;
        put16(self.page, FLAGS_AT, flags & !FLAG_SLOT_ORDER)
    }

    fn compact(&mut self, without: Option<usize>) -> Result<(), Fail> {
        let count = self.count()?;
        let mut laid = Vec::with_capacity(count);
        for slot in 0..count {
            let at = self.get(slot)?;
            if at == 0 || Some(slot) == without {
                continue;
            }
            let length = record_length(self.page, at).ok_or(Fail::Unsupported(
                "the compaction of a page with a record whose length is not known",
            ))?;
            laid.push((at, slot, length));
        }
        laid.sort_unstable();
        let mut end = HEADER_SIZE;
        let limit = Slots::array_start(count)?;
        for (at, slot, length) in laid {
            if at < end || at + length > limit {
                return Err(Fail::Mismatch("records of the page overlap"));
            }
            self.page.copy_within(at..at + length, end);
            self.set(slot, end)?;
            end += length;
        }
        let flags = get16(self.page, FLAGS_AT)?;
        if flags & FLAG_EMPTY_SLOTS != 0 {
            let mut empty = false;
            for slot in 0..count {
                empty |= self.get(slot)? == 0;
            }
            if !empty {
                put16(self.page, FLAGS_AT, flags & !FLAG_EMPTY_SLOTS)?;
            }
        }
        put16(self.page, FREE_DATA_AT, to16(end)?)
    }

    fn empty(&mut self, slot: usize, length: usize, trim: bool) -> Result<(), Fail> {
        self.set(slot, 0)?;
        let mut freed = length;
        let mut count = self.count()?;
        while trim && let Some(last) = count.checked_sub(1) {
            if self.get(last)? != 0 {
                break;
            }
            count = last;
            freed += 2;
        }
        put16(self.page, SLOT_COUNT_AT, to16(count)?)?;
        let data = self.free_data()?;
        let free = self.free_count()? + freed;
        self.set_free(data, free)
    }

    fn mark_empty_slots(&mut self) -> Result<(), Fail> {
        let flags = get16(self.page, FLAGS_AT)?;
        put16(self.page, FLAGS_AT, flags | FLAG_EMPTY_SLOTS)
    }

    fn rewrite(&mut self, slot: usize, row: &[u8]) -> Result<(), Fail> {
        let count = self.count()?;
        let limit = Slots::array_start(count)?;
        if self.free_data()? + row.len() > limit {
            self.compact(Some(slot))?;
        }
        let data = self.free_data()?;
        if data < HEADER_SIZE || data + row.len() > limit {
            return Err(Fail::Mismatch(
                "the page has no room for the record even compacted",
            ));
        }
        self.write_row(data, row, limit)?;
        self.set(slot, data)?;
        put16(self.page, FREE_DATA_AT, to16(data + row.len())?)?;
        if slot + 1 < count {
            self.clear_slot_order()?;
        }
        Ok(())
    }

    fn close_gap(&mut self, slot: usize, rows: usize) -> Result<(), Fail> {
        for moved in slot + rows..self.count()? {
            let offset = self.get(moved)?;
            self.set(moved - rows, offset)?;
        }
        Ok(())
    }

    fn reserve(&mut self, amount: usize, transaction: TransactionId) -> Result<(), Fail> {
        let low =
            crate::bak_bytes::u32_at(self.page, RESERVING_TRANSACTION_AT).ok_or(OUT_OF_PAGE)?;
        let high = get16(self.page, RESERVING_TRANSACTION_AT + 4)?;
        let another = (low, high) != (0, 0) && (low, high) != (transaction.low, transaction.high);
        for at in [RESERVED_COUNT_AT, XACT_RESERVED_AT] {
            let before = if another {
                0
            } else {
                usize::from(get16(self.page, at)?)
            };
            put16(self.page, at, to16(before + amount)?)?;
        }
        put(
            self.page,
            RESERVING_TRANSACTION_AT,
            &transaction.low.to_le_bytes(),
        )?;
        put(
            self.page,
            RESERVING_TRANSACTION_AT + 4,
            &transaction.high.to_le_bytes(),
        )
    }
}

fn record_type(status: u8) -> u8 {
    (status & TYPE_BITS) >> 1
}

fn record_length(page: &PageBytes, at: usize) -> Option<usize> {
    let bytes = page.get(at..)?;
    let status = *bytes.first()?;
    if record_type(status) == TYPE_BLOB_FRAGMENT {
        let stated = usize::from(u16_at(bytes, 2)?);
        let tag = if status & VERSIONING_TAG != 0 {
            VERSIONING_TAG_LEN
        } else {
            0
        };
        return stated.checked_add(tag);
    }
    if matches!(record_type(status), TYPE_INDEX | TYPE_GHOST_INDEX) {
        return index_record_length(page, bytes);
    }
    bak_record::record_room(RecordKind::from_status(status), bytes).map(|room| room.max(LEAST_ROOM))
}

fn index_record_length(page: &PageBytes, bytes: &[u8]) -> Option<usize> {
    let status = *bytes.first()?;
    if status & 1 != 0 {
        return None;
    }
    let mut end = usize::from(u16_at(page, MIN_LEN_AT)?);
    if end == 0 {
        return None;
    }
    if status & HAS_NULL_BITMAP != 0 {
        let columns = usize::from(u16_at(bytes, end)?);
        end = end.checked_add(2)?.checked_add(columns.div_ceil(8))?;
    }
    if status & HAS_VARIABLE_COLUMNS != 0 {
        let count = usize::from(u16_at(bytes, end)?);
        end = end.checked_add(2)?;
        if let Some(last) = count.checked_sub(1) {
            end = usize::from(u16_at(bytes, end.checked_add(last.checked_mul(2)?)?)? & 0x7FFF);
        }
    }
    if status & VERSIONING_TAG != 0 {
        end = end.checked_add(VERSIONING_TAG_LEN)?;
    }
    Some(end)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Versions {
    Kept,
    Never,
    Unknown,
}

fn apply(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    slot: i16,
    versions: Versions,
) -> Result<(), Fail> {
    let row_context = matches!(
        record.context,
        Context::Clustered
            | Context::Heap
            | Context::IndexLeaf
            | Context::IndexInterior
            | Context::TextMix
            | Context::TextTree
    );
    let slot_index =
        || usize::try_from(slot).map_err(|_| Fail::Mismatch("a row operation without a slot"));
    let large_value = matches!(record.context, Context::TextMix | Context::TextTree);
    let keeps_slots = large_value || record.context == Context::Heap;
    if record.context == Context::BulkOperationPage {
        bulk_page_step(record)?;
    }
    match (&record.payload, record.operation) {
        (Payload::InSysXact { .. }, Operation::InSysXact) => Ok(()),
        (Payload::ResetVersionInfo, Operation::ResetVersionInfo)
            if record.context == Context::RemoveVersionInfo =>
        {
            reset_versions(page)
        }
        (Payload::Row(_), Operation::ModifyColumns)
            if matches!(record.context, Context::Clustered | Context::Heap) =>
        {
            modify_columns(page, slot_index()?, record)
        }
        (Payload::SetBits(bits), Operation::SetBits)
            if matches!(record.context, Context::Pfs | Context::Iam) =>
        {
            let slot = slot_index()?;
            if slot != usize::from(record.context == Context::Iam) {
                return Err(Fail::Unsupported(
                    "a change of a bit in another record of an allocation page",
                ));
            }
            set_bits(page, slot, *bits)
        }
        (Payload::SetFreeSpace(space), Operation::SetFreeSpace)
            if record.context == Context::Pfs =>
        {
            set_free_space(page, slot_index()?, *space)
        }
        (Payload::RootChange(root), Operation::RootChange)
            if record.context == Context::Clustered =>
        {
            root_change(page, slot_index()?, root, record.is_compensation())
        }
        (Payload::CountDelta(count), Operation::CountDelta)
            if record.context == Context::Clustered =>
        {
            count_delta(page, slot_index()?, count)
        }
        (Payload::Row(_), Operation::FileHdrModify) if record.context == Context::FileHeader => {
            file_header(
                page,
                slot_index()?,
                record.element(0).unwrap_or_default(),
                record.element(1).unwrap_or_default(),
            )
        }
        (Payload::Row(change), Operation::ModifyRow)
            if matches!(
                record.context,
                Context::Pfs | Context::BootPage | Context::ObjectId
            ) =>
        {
            if usize::from(change.modify_size) != record.element(0).map_or(0, <[u8]>::len) {
                return Err(Fail::Unsupported(
                    "a change of an allocation or boot page without a before image of its size",
                ));
            }
            modify_row(page, slot_index()?, *change, record)
        }
        (Payload::Row(change), Operation::ModifyRow) if record.context == Context::Iam => {
            let slot = slot_index()?;
            single_page_change(slot, *change, record)?;
            modify_row(page, slot, *change, record)
        }
        (Payload::Row(change), Operation::ModifyHeader) => modify_header(
            page,
            usize::from(change.offset),
            record.element(0),
            record.element(1),
        ),
        (Payload::DeleteSplit(split), Operation::DeleteSplit) => {
            delete_split(page, slot_index()?, *split)
        }
        (Payload::Row(change), Operation::InsertRows)
            if record.is_compensation() && record.context == Context::Clustered =>
        {
            let row = record.element(0).unwrap_or_default();
            match change.modify_size {
                OVER_GHOST => insert_over_ghost(page, slot_index()?, row),
                0 => insert_rows(page, slot_index()?, &[row]),
                _ => Err(Fail::Unsupported(
                    "a compensation of a delete of another form",
                )),
            }
        }
        (Payload::Row(change), Operation::InsertRows)
            if record.is_compensation() && keeps_slots =>
        {
            let row = record.element(0).unwrap_or_default();
            match change.modify_size {
                LEAVES_STUB => give_back(page, slot_index()?, row),
                0 => insert_at_slot(page, slot_index()?, row, true),
                _ => Err(Fail::Unsupported(
                    "a compensation of a delete of another form",
                )),
            }
        }
        (Payload::Row(_), Operation::InsertRows) if record.is_compensation() => Err(
            Fail::Unsupported("a compensation of a delete outside a clustered index"),
        ),
        (Payload::Row(change), Operation::InsertRows)
            if record.context == Context::Clustered
                && change.modify_size & OVER_GHOST != 0
                && change.modify_size & !(OVER_GHOST | 1) == 0 =>
        {
            if record.elements.len() != 3 {
                return Err(Fail::Unsupported(
                    "an insert of more than one row over a ghost",
                ));
            }
            insert_over_ghost(page, slot_index()?, record.element(0).unwrap_or_default())
        }
        (Payload::Row(change), Operation::InsertRows)
            if row_context
                && (change.modify_size == 0
                    || change.modify_size == 1 && record.context == Context::Clustered) =>
        {
            let count = record.elements.len();
            let rows = count
                .checked_sub(2)
                .filter(|rows| *rows > 0)
                .and_then(|rows| record.elements.get(..rows))
                .ok_or(Fail::Mismatch("an insert without a row"))?;
            let first = slot_index()?;
            if keeps_slots {
                for (index, row) in rows.iter().enumerate() {
                    let past = matches!(record.context, Context::Heap | Context::TextMix);
                    insert_at_slot(page, first + index, row, past)?;
                }
                return Ok(());
            }
            insert_rows(page, first, rows)
        }
        (Payload::Row(change), Operation::DeleteRows) if record.context == Context::MarkAsGhost => {
            let stamp = if record.is_compensation() && change.modify_size & STAMPED == 0 {
                Stamp::Cleared
            } else {
                Stamp::Transaction(record.transaction)
            };
            let slot = slot_index()?;
            holds_image(page, slot, record.element(0).unwrap_or_default())?;
            ghost(page, slot, stamp, versions)
        }
        (Payload::Row(_), Operation::DeleteRows)
            if record.context == Context::IndexInterior && !record.is_compensation() =>
        {
            remove_row(page, slot_index()?, record.element(0))
        }
        (Payload::Row(_), Operation::DeleteRows)
            if record.context == Context::Clustered
                && record.is_compensation()
                && versions == Versions::Never =>
        {
            remove_row(page, slot_index()?, None)
        }
        (Payload::Row(_), Operation::DeleteRows) if keeps_slots && record.is_compensation() => {
            take_back_insert(page, slot_index()?, record.context)
        }
        (Payload::Row(change), Operation::DeleteRows) if keeps_slots => {
            delete_kept_slot(page, slot_index()?, record, change.modify_size)
        }
        (Payload::Row(change), Operation::ModifyRow) if row_context => {
            let slot = slot_index()?;
            modify_row(page, slot, *change, record)?;
            if large_value {
                retag(
                    page,
                    slot,
                    record.element(4).unwrap_or_default(),
                    record.element(5).unwrap_or_default(),
                )?;
            }
            Ok(())
        }
        (Payload::Row(_), Operation::ExpungeRows)
            if matches!(record.context, Context::Clustered | Context::IndexLeaf) =>
        {
            expunge(page, slot_index()?)
        }
        (Payload::FormatPage(format), Operation::FormatPage) => {
            let target = record
                .page
                .ok_or(Fail::Mismatch("a format without a page"))?;
            if !record.elements.is_empty() {
                return format_image(page, record, format, target);
            }
            let mut header = [0_u8; HEADER_SIZE];
            let fields: [(usize, &[u8]); 14] = [
                (0, &[1]),
                (1, &[format.page_type]),
                (2, &[format.type_flag_bits]),
                (3, &[format.level]),
                (4, &format.flag_bits.to_le_bytes()),
                (6, &format.index_id.to_le_bytes()),
                (8, &format.previous_page.page.to_le_bytes()),
                (12, &format.previous_page.file.to_le_bytes()),
                (14, &format.min_len.to_le_bytes()),
                (16, &format.next_page.page.to_le_bytes()),
                (20, &format.next_page.file.to_le_bytes()),
                (24, &format.object_id.to_le_bytes()),
                (32, &target.page.page.to_le_bytes()),
                (36, &target.page.file.to_le_bytes()),
            ];
            for (at, value) in fields {
                header
                    .get_mut(at..at + value.len())
                    .ok_or(OUT_OF_PAGE)?
                    .copy_from_slice(value);
            }
            put(page, 0, &header)?;
            let mut slots = Slots { page };
            slots.set_free(HEADER_SIZE, PAGE_SIZE - HEADER_SIZE)?;
            if format.page_type == TYPE_IAM {
                format_iam(page, format.start_page)?;
            }
            Ok(())
        }
        _ => Err(Fail::Unsupported(
            "the operation has no handler in this context",
        )),
    }
}

fn format_image(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    format: &bak_logrec::FormatPage,
    target: bak_logrec::PageTarget,
) -> Result<(), Fail> {
    let form = Fail::Unsupported("a format with an image of the page of another form");
    match record.elements.as_slice() {
        [whole] if whole.len() == PAGE_SIZE => put(page, 0, whole)?,
        [used, slots] if used.len() >= HEADER_SIZE && used.len() + slots.len() <= PAGE_SIZE => {
            page.fill(0);
            put(page, 0, used)?;
            put(page, PAGE_SIZE - slots.len(), slots)?;
        }
        _ => return Err(form),
    }
    let count = usize::from(get16(page, SLOT_COUNT_AT)?);
    let data = usize::from(get16(page, FREE_DATA_AT)?);
    if let [used, slots] = record.elements.as_slice()
        && (data != used.len() || 2 * count != slots.len())
    {
        return Err(Fail::Mismatch(
            "the image of a page is not as long as its header says",
        ));
    }
    let same = u8_at(page, 0) == Some(1)
        && u8_at(page, 1) == Some(format.page_type)
        && u8_at(page, 3) == Some(format.level)
        && u16_at(page, 6) == Some(format.index_id)
        && u16_at(page, MIN_LEN_AT) == Some(format.min_len)
        && crate::bak_bytes::u32_at(page, 24) == Some(format.object_id)
        && crate::bak_bytes::u32_at(page, 32) == Some(target.page.page)
        && u16_at(page, 36) == Some(target.page.file)
        && data >= HEADER_SIZE
        && data <= Slots::array_start(count)?;
    if !same {
        return Err(Fail::Mismatch(
            "the image of a page has another header than its record",
        ));
    }
    let flags = get16(page, FLAGS_AT)?;
    put16(page, FLAGS_AT, flags & !FLAG_IMAGE)?;
    put(page, IMAGE_MARK_AT, &[0])
}

fn insert_over_ghost(page: &mut PageBytes, slot: usize, row: &[u8]) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    let new_status = *row
        .first()
        .ok_or(Fail::Mismatch("an insert of an empty row"))?;
    match (record_type(status), record_type(new_status)) {
        (TYPE_GHOST_DATA, TYPE_PRIMARY) => {}
        (TYPE_GHOST_INDEX, TYPE_INDEX) => {
            return Err(Fail::Unsupported("an index record put over an index ghost"));
        }
        (TYPE_GHOST_DATA | TYPE_GHOST_INDEX, _) => {
            return Err(Fail::Unsupported(
                "an insert over a ghost of a record that is no row",
            ));
        }
        _ => {
            return Err(Fail::Mismatch(
                "an insert over a ghost finds a record that is no ghost",
            ));
        }
    }
    let old = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the ghost is not known"))?;
    if row.len() <= old {
        put(slots.page, at, row)?;
        let data = slots.free_data()?;
        let free = slots.free_count()? + old - row.len();
        slots.set_free(data, free)?;
    } else {
        slots.grow(slot, at, old, row)?;
    }
    slots.clear_slot_order()?;
    slots.add_ghosts(-1)
}

fn remove_row(page: &mut PageBytes, slot: usize, row: Option<&[u8]>) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    if row.is_some_and(|row| slots.page.get(at..at + length) != Some(row)) {
        return Err(Fail::Mismatch(
            "the row a delete takes off the page is another one",
        ));
    }
    let count = slots.count()?;
    slots.close_gap(slot, 1)?;
    put16(slots.page, SLOT_COUNT_AT, to16(count - 1)?)?;
    let data = slots.free_data()?;
    let free = slots.free_count()? + length + 2;
    slots.set_free(data, free)
}

fn is_deleted_fragment(record: &[u8]) -> bool {
    record.len() == DELETED_FRAGMENT_LEN
        && record.first() == Some(&(VERSIONING_TAG | (TYPE_GHOST_VERSION << 1)))
}

fn delete_kept_slot(
    page: &mut PageBytes,
    slot: usize,
    record: &LogRecord<'_>,
    size: u16,
) -> Result<(), Fail> {
    let gone = record.element(0).unwrap_or_default();
    let tree = record.context == Context::TextTree;
    let expected = if record.context == Context::Heap {
        TYPE_PRIMARY
    } else {
        TYPE_BLOB_FRAGMENT
    };
    if !is_deleted_fragment(gone) {
        match size {
            LEAVES_STUB => {
                holds_image(page, slot, gone)?;
                return delete_fragment(page, slot, record.transaction, !tree, expected);
            }
            0 => {}
            _ => {
                return Err(Fail::Unsupported(
                    "a delete of a row of a heap or of a fragment of another form",
                ));
            }
        }
    }
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    let held = slots.page.get(at..at + length).ok_or(OUT_OF_PAGE)?;
    let stub = is_deleted_fragment(gone);
    if stub != is_deleted_fragment(held) || (!stub && held != gone) {
        return Err(Fail::Mismatch(
            "the record a delete takes off the page is another one",
        ));
    }
    if stub {
        slots.add_ghosts(-1)?;
    }
    slots.empty(slot, length, tree)?;
    if !tree {
        slots.reserve(length, record.transaction)?;
        slots.mark_empty_slots()?;
    }
    Ok(())
}

fn take_back_insert(page: &mut PageBytes, slot: usize, context: Context) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    slots.empty(slot, length, true)?;
    if context != Context::TextTree {
        slots.mark_empty_slots()?;
    }
    Ok(())
}

pub(crate) fn insert_at_slot(
    page: &mut PageBytes,
    slot: usize,
    row: &[u8],
    past_the_array: bool,
) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let count = slots.count()?;
    if slot >= MOST_SLOTS {
        return Err(Fail::Mismatch(
            "the slot of an insert is one no page has room for",
        ));
    }
    if slot > count && !past_the_array {
        return Err(Fail::Mismatch(
            "the slot of an insert is past the slot array",
        ));
    }
    if row.is_empty() {
        return Err(Fail::Mismatch("an insert of an empty row"));
    }
    if slot < count && slots.get(slot)? != 0 {
        return Err(Fail::Mismatch("the slot of an insert is taken"));
    }
    let grown = count.max(slot + 1);
    let limit = Slots::array_start(grown)?;
    let free = slots
        .free_count()?
        .checked_sub(row.len() + 2 * (grown - count))
        .ok_or(Fail::Mismatch(
            "the page has less free space than the row takes",
        ))?;
    if slots.free_data()? + row.len() > limit {
        slots.compact(None)?;
    }
    let data = slots.free_data()?;
    if data < HEADER_SIZE || data + row.len() > limit {
        return Err(Fail::Mismatch(
            "the page has no room for the row even compacted",
        ));
    }
    slots.write_row(data, row, limit)?;
    for empty in count..grown {
        slots.set(empty, 0)?;
    }
    slots.set(slot, data)?;
    put16(slots.page, SLOT_COUNT_AT, to16(grown)?)?;
    slots.set_free(data + row.len(), free)
}

fn give_back(page: &mut PageBytes, slot: usize, row: &[u8]) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    if !slots
        .page
        .get(at..at + DELETED_FRAGMENT_LEN)
        .is_some_and(is_deleted_fragment)
    {
        return Err(Fail::Mismatch(
            "a compensation of a delete finds no deleted version record",
        ));
    }
    slots.grow(slot, at, DELETED_FRAGMENT_LEN, row)?;
    slots.add_ghosts(-1)
}

pub(crate) fn image_body(record: &[u8]) -> Option<(u8, &[u8])> {
    let status = *record.first()?;
    let end = if status & VERSIONING_TAG != 0 {
        record.len().checked_sub(VERSIONING_TAG_LEN)?
    } else {
        record.len()
    };
    Some((
        status & !(TYPE_BITS | VERSIONING_TAG),
        record.get(1..end).unwrap_or_default(),
    ))
}

pub(crate) fn bytes_at_slot(
    page: &mut PageBytes,
    slot: usize,
    offset: usize,
    length: usize,
) -> Result<&[u8], Fail> {
    let slots = Slots { page };
    let from = slots.record(slot)? + offset;
    slots.page.get(from..from + length).ok_or(OUT_OF_PAGE)
}

pub(crate) fn record_at(page: &mut PageBytes, slot: usize) -> Result<&[u8], Fail> {
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    slots.page.get(at..at + length).ok_or(OUT_OF_PAGE)
}

pub(crate) fn same_image(held: &[u8], image: &[u8]) -> bool {
    match (image_body(held), image_body(image)) {
        (Some((status, held)), Some((other, image))) => {
            let (short, long) = if held.len() <= image.len() {
                (held, image)
            } else {
                (image, held)
            };
            status == other
                && long.strip_prefix(short).is_some_and(|rest| {
                    rest.is_empty()
                        || (long.len() < LEAST_ROOM && rest.iter().all(|byte| *byte == 0))
                })
        }
        _ => false,
    }
}

fn holds_image(page: &mut PageBytes, slot: usize, image: &[u8]) -> Result<(), Fail> {
    if image.is_empty() {
        return Ok(());
    }
    if same_image(record_at(page, slot)?, image) {
        Ok(())
    } else {
        Err(Fail::Mismatch(
            "the record at the slot is not the one the log deletes",
        ))
    }
}

fn check_accounts(page: &mut PageBytes) -> Result<(), Fail> {
    if u8_at(page, 1) != Some(TYPE_DATA) || u8_at(page, LEVEL_AT) != Some(0) {
        return Ok(());
    }
    let slots = Slots { page };
    let count = slots.count()?;
    let mut laid = Vec::with_capacity(count);
    let mut ghosts = 0_usize;
    for slot in 0..count {
        if slots.get(slot)? == 0 {
            continue;
        }
        let at = slots.record(slot)?;
        let length = record_length(slots.page, at).ok_or(Fail::Unsupported(
            "a record of the redone page whose length is not known (a compressed table)",
        ))?;
        let length = length.max(LEAST_ROOM);
        let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
        ghosts += usize::from(RecordKind::from_status(status).is_ghost());
        laid.push((at, at + length));
    }
    laid.sort_unstable();
    let overlap = laid
        .windows(2)
        .any(|pair| matches!(pair, [(_, end), (next, _)] if end > next));
    let limit = Slots::array_start(count)?;
    let taken: usize = laid.iter().map(|(at, end)| end - at).sum();
    let free = limit.checked_sub(HEADER_SIZE + taken);
    if overlap || laid.last().is_some_and(|(_, end)| *end > limit) {
        return Err(Fail::Mismatch("records of the redone page overlap"));
    }
    if ghosts != usize::from(get16(slots.page, GHOST_COUNT_AT)?) {
        return Err(Fail::Mismatch(
            "the redone page does not hold as many ghosts as its header counts",
        ));
    }
    if free != Some(slots.free_count()?) {
        return Err(Fail::Mismatch(
            "the free count of the redone page is not what its records leave",
        ));
    }
    Ok(())
}

fn insert_rows(page: &mut PageBytes, slot: usize, rows: &[&[u8]]) -> Result<(), Fail> {
    let mut slots = Slots { page };
    if slot > slots.count()? {
        return Err(Fail::Mismatch(
            "the slot of an insert is past the slot array",
        ));
    }
    for (index, row) in rows.iter().enumerate() {
        let status = *row
            .first()
            .ok_or(Fail::Mismatch("an insert of an empty row"))?;
        let count = slots.count()?;
        let at = slot + index;
        if at < count {
            slots.clear_slot_order()?;
        } else if let Some(last) = count.checked_sub(1) {
            let last_at = slots.get(last)?;
            let end = record_length(slots.page, last_at)
                .map(|length| last_at + length)
                .ok_or(Fail::Unsupported(
                    "the length of the record of the last slot is not known",
                ))?;
            if end != slots.free_data()? {
                slots.clear_slot_order()?;
            }
        }
        let limit = Slots::array_start(count + 1)?;
        let free = slots
            .free_count()?
            .checked_sub(row.len() + 2)
            .ok_or(Fail::Mismatch(
                "the page has less free space than the row takes",
            ))?;
        if slots.free_data()? + row.len() > limit {
            slots.compact(None)?;
        }
        let data = slots.free_data()?;
        if data < HEADER_SIZE || data + row.len() > limit {
            return Err(Fail::Mismatch(
                "the page has no room for the row even compacted",
            ));
        }
        slots.write_row(data, row, limit)?;
        for moved in (at..count).rev() {
            let offset = slots.get(moved)?;
            slots.set(moved + 1, offset)?;
        }
        slots.set(at, data)?;
        put16(slots.page, SLOT_COUNT_AT, to16(count + 1)?)?;
        slots.set_free(data + row.len(), free)?;
        if RecordKind::from_status(status).is_ghost() {
            slots.add_ghosts(1)?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum Stamp {
    Transaction(TransactionId),
    Cleared,
}

impl Stamp {
    fn tag(self) -> [u8; VERSIONING_TAG_LEN] {
        let mut tag = [0; VERSIONING_TAG_LEN];
        if let Stamp::Transaction(transaction) = self {
            tag[8..12].copy_from_slice(&transaction.low.to_le_bytes());
            tag[12..14].copy_from_slice(&transaction.high.to_le_bytes());
        }
        tag
    }
}

fn ghost(page: &mut PageBytes, slot: usize, stamp: Stamp, versions: Versions) -> Result<(), Fail> {
    let data_page = u8_at(page, 1) == Some(TYPE_DATA);
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    let ghost = match record_type(status) {
        TYPE_PRIMARY => TYPE_GHOST_DATA,
        TYPE_INDEX => TYPE_GHOST_INDEX,
        _ => {
            return Err(Fail::Unsupported(
                "a ghost of a record that is neither a row nor an index record",
            ));
        }
    };
    let ghost_status = (status & !TYPE_BITS) | (ghost << 1);
    let versioned_row = record_type(status) == TYPE_PRIMARY && data_page;
    if versioned_row && status & VERSIONING_TAG != 0 && versions == Versions::Never {
    } else if versioned_row && status & VERSIONING_TAG != 0 {
        let length = record_length(slots.page, at)
            .ok_or(Fail::Unsupported("the length of the row is not known"))?;
        let end = at + length;
        let tag = end
            .checked_sub(VERSIONING_TAG_LEN)
            .ok_or(Fail::Mismatch("a row shorter than its version tag"))?;
        let word = get16(slots.page, tag + 6)?;
        if word & IN_ROW_FORM_MASK == IN_ROW_FORM {
            return Err(Fail::Unsupported(
                "a ghost of a row with the version tag of accelerated database recovery",
            ));
        }
        put(slots.page, tag, &stamp.tag())?;
    } else if versioned_row && versions == Versions::Kept {
        if matches!(stamp, Stamp::Cleared) {
            return Err(Fail::Unsupported(
                "a compensation that makes a ghost of a row without a version tag",
            ));
        }
        let old = record_length(slots.page, at)
            .ok_or(Fail::Unsupported("the length of the row is not known"))?;
        let content = slots
            .page
            .get(at..)
            .and_then(|bytes| {
                bak_record::record_room(RecordKind::from_status(status), bytes)
                    .and_then(|room| bytes.get(..room))
            })
            .ok_or(OUT_OF_PAGE)?;
        let mut row = content.to_vec();
        row.extend_from_slice(&stamp.tag());
        if let Some(first) = row.first_mut() {
            *first = ghost_status | VERSIONING_TAG;
        }
        slots.grow(slot, at, old, &row)?;
        return slots.add_ghosts(1);
    } else if versioned_row && versions == Versions::Unknown {
        return Err(Fail::Unsupported(
            "a ghost of a row without a version tag where the window does not show whether the database versions rows",
        ));
    }
    put(slots.page, at, &[ghost_status])?;
    slots.add_ghosts(1)
}

fn delete_fragment(
    page: &mut PageBytes,
    slot: usize,
    transaction: TransactionId,
    keep_for_transaction: bool,
    expected: u8,
) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if record_type(status) != expected {
        return Err(Fail::Mismatch(
            "a delete of a fragment or of a row of a heap finds a record of another type",
        ));
    }
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the fragment is not known"))?;
    let freed = length
        .checked_sub(DELETED_FRAGMENT_LEN)
        .ok_or(Fail::Unsupported(
            "a fragment shorter than the record of its deletion",
        ))?;
    put(
        slots.page,
        at,
        &[VERSIONING_TAG | (TYPE_GHOST_VERSION << 1)],
    )?;
    put(slots.page, at + 1, &Stamp::Transaction(transaction).tag())?;
    let data = slots.free_data()?;
    let free = slots.free_count()? + freed;
    slots.set_free(data, free)?;
    slots.add_ghosts(1)?;
    if keep_for_transaction {
        slots.reserve(freed, transaction)?;
    }
    Ok(())
}

fn bulk_page_step(record: &LogRecord<'_>) -> Result<(), Fail> {
    let known = match &record.payload {
        Payload::FormatPage(format) => format.page_type == TYPE_BULK && record.elements.is_empty(),
        Payload::Row(change) => {
            record.operation == Operation::ModifyHeader
                && change.offset == 1
                && record.element(0) == Some(&[TYPE_BULK])
                && matches!(record.element(1), Some([1 | 2]))
        }
        _ => false,
    };
    if known && !record.is_compensation() {
        Ok(())
    } else {
        Err(Fail::Unsupported(
            "a record on a page of a bulk load of another form",
        ))
    }
}

fn modify_header(
    page: &mut PageBytes,
    offset: usize,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
) -> Result<(), Fail> {
    let (Some(before), Some(after)) = (before, after) else {
        return Err(Fail::Mismatch(
            "a change of the header without a before and an after image",
        ));
    };
    let length = match offset {
        8 | 16 => 6,
        1 | 2 => 1,
        _ => 0,
    };
    if length == 0 || before.len() != length || after.len() != length {
        return Err(Fail::Unsupported(
            "a change of a field of the header other than the links to the neighbours",
        ));
    }
    if page.get(offset..offset + length) != Some(before) {
        return Err(Fail::Mismatch(
            "the before image of the header field is not what the page holds",
        ));
    }
    put(page, offset, after)
}

fn reset_versions(page: &mut PageBytes) -> Result<(), Fail> {
    let slots = Slots { page };
    for slot in 0..slots.count()? {
        if slots.get(slot)? == 0 {
            continue;
        }
        let at = slots.record(slot)?;
        if u8_at(slots.page, at).ok_or(OUT_OF_PAGE)? & VERSIONING_TAG == 0 {
            continue;
        }
        let length = record_length(slots.page, at)
            .ok_or(Fail::Unsupported("the length of the record is not known"))?;
        let tag = (at + length)
            .checked_sub(VERSIONING_TAG_LEN)
            .filter(|tag| *tag >= at)
            .ok_or(Fail::Mismatch("a record shorter than its version tag"))?;
        if get16(slots.page, tag + 6)? & IN_ROW_FORM_MASK == IN_ROW_FORM {
            return Err(Fail::Unsupported(
                "a reset of the version tags of accelerated database recovery",
            ));
        }
        put(slots.page, tag, &[0; VERSIONING_TAG_LEN])?;
    }
    Ok(())
}

fn stated_length(page: &PageBytes, at: usize) -> Result<usize, Fail> {
    get16(page, at + 2).map(usize::from)
}

fn set_bits(page: &mut PageBytes, slot: usize, bits: SetBits) -> Result<(), Fail> {
    if bits.count != 1 || bits.value > 1 {
        return Err(Fail::Unsupported(
            "a change of more than one bit, or of a bit to a value other than 0 or 1",
        ));
    }
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let bit = usize::from(bits.first_bit);
    if bit / 8 >= stated_length(slots.page, at)? {
        return Err(Fail::Mismatch("a bit past the end of the record"));
    }
    let byte = at + bit / 8;
    let mask = 1_u8 << (bit % 8);
    let value = u8_at(slots.page, byte).ok_or(OUT_OF_PAGE)?;
    let value = if bits.value == 1 {
        value | mask
    } else {
        value & !mask
    };
    put(slots.page, byte, &[value])
}

fn set_free_space(page: &mut PageBytes, slot: usize, space: SetFreeSpace) -> Result<(), Fail> {
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let offset = usize::from(space.offset);
    if offset >= stated_length(slots.page, at)? {
        return Err(Fail::Mismatch("a byte past the end of the PFS record"));
    }
    if u8_at(slots.page, at + offset) != Some(space.old) {
        return Err(Fail::Mismatch(
            "the PFS byte is not the one the record changes",
        ));
    }
    put(slots.page, at + offset, &[space.new])
}

pub(crate) fn root_field(kind: bak_logrec::RootKind) -> usize {
    use bak_logrec::RootKind;
    match kind {
        RootKind::HobtRoot | RootKind::LobRoot | RootKind::SlobRoot => ROOT_PAGE_AT,
        RootKind::HobtFirst | RootKind::LobFirst | RootKind::SlobFirst => FIRST_PAGE_AT,
        RootKind::HobtFirstIam | RootKind::LobFirstIam | RootKind::SlobFirstIam => FIRST_IAM_AT,
    }
}

pub(crate) fn page_id(id: bak_logrec::PageId) -> [u8; PAGE_ID_LEN] {
    let mut bytes = [0_u8; PAGE_ID_LEN];
    bytes[..4].copy_from_slice(&id.page.to_le_bytes());
    bytes[4..].copy_from_slice(&id.file.to_le_bytes());
    bytes
}

fn root_change(
    page: &mut PageBytes,
    slot: usize,
    root: &RootChange,
    compensation: bool,
) -> Result<(), Fail> {
    let field = root_field(root.kind);
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let unit =
        crate::bak_bytes::u64_at(slots.page, at + ALLOCATION_UNIT_ID_AT).ok_or(OUT_OF_PAGE)?;
    if unit != root.allocation_unit {
        return Err(Fail::Mismatch(
            "the row of the root change is the row of another allocation unit",
        ));
    }
    let from = at + field;
    if !compensation
        && slots.page.get(from..from + PAGE_ID_LEN) != Some(&page_id(root.old_page)[..])
    {
        return Err(Fail::Mismatch(
            "the row does not hold the page the root change starts from",
        ));
    }
    put(slots.page, from, &page_id(root.new_page))
}

fn count_delta(page: &mut PageBytes, slot: usize, count: &CountDelta) -> Result<(), Fail> {
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let length = record_length(slots.page, at).ok_or(Fail::Unsupported(
        "the length of the catalog row is not known",
    ))?;
    for field in count.fields() {
        let offset = usize::from(field.offset);
        let size = usize::from(field.size);
        if offset < 4 || offset + size > length {
            return Err(Fail::Mismatch("a counter outside the catalog row"));
        }
        let value = field.value.to_le_bytes();
        put(
            slots.page,
            at + offset,
            value.get(..size).ok_or(OUT_OF_PAGE)?,
        )?;
    }
    Ok(())
}

fn file_header(page: &mut PageBytes, slot: usize, before: &[u8], after: &[u8]) -> Result<(), Fail> {
    if before.is_empty() || before.len() != after.len() {
        return Err(Fail::Unsupported(
            "a change of the file header of another form than a whole record of the same length",
        ));
    }
    let slots = Slots { page };
    let at = slots.record(slot)?;
    if slots.page.get(at..at + before.len()) != Some(before) {
        return Err(Fail::Mismatch(
            "the file header is not what the record changes",
        ));
    }
    put(slots.page, at, after)
}

fn format_iam(page: &mut PageBytes, start: bak_logrec::PageId) -> Result<(), Fail> {
    let bitmap_at = HEADER_SIZE + IAM_HEADER_LEN;
    let end = bitmap_at + IAM_BITMAP_LEN;
    let mut slots = Slots { page };
    let limit = Slots::array_start(2)?;
    let body = slots.page.get_mut(HEADER_SIZE..end).ok_or(OUT_OF_PAGE)?;
    body.fill(0);
    put16(slots.page, HEADER_SIZE + 2, to16(IAM_HEADER_LEN)?)?;
    put(
        slots.page,
        HEADER_SIZE + IAM_START_PAGE_AT,
        &start.page.to_le_bytes(),
    )?;
    put(
        slots.page,
        HEADER_SIZE + IAM_START_PAGE_AT + 4,
        &start.file.to_le_bytes(),
    )?;
    put16(slots.page, bitmap_at + 2, to16(IAM_BITMAP_LEN)?)?;
    put16(slots.page, SLOT_COUNT_AT, 2)?;
    slots.set(0, HEADER_SIZE)?;
    slots.set(1, bitmap_at)?;
    slots.set_free(end, limit - end)
}

fn modify_columns(page: &mut PageBytes, slot: usize, record: &LogRecord<'_>) -> Result<(), Fail> {
    let form = Fail::Unsupported("a change of columns of another form");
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
    let offsets = words(record.element(0)).ok_or(form)?;
    let lengths = words(record.element(1)).ok_or(form)?;
    let regions = lengths.len();
    if regions == 0 || offsets.len() != 2 * regions || record.elements.len() != 4 + 2 * regions {
        return Err(form);
    }
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let old = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the row is not known"))?;
    let row = slots.page.get(at..at + old).ok_or(OUT_OF_PAGE)?.to_vec();
    let mut new = Vec::with_capacity(old + 64);
    let mut from = 0_usize;
    let mut moves = false;
    for region in 0..regions {
        let (Some(&before_at), Some(&after_at), Some(&length)) = (
            offsets.get(2 * region),
            offsets.get(2 * region + 1),
            lengths.get(region),
        ) else {
            return Err(form);
        };
        let before = record.element(4 + 2 * region).ok_or(form)?;
        let after = record.element(5 + 2 * region).ok_or(form)?;
        if before_at < from || before_at + length > old {
            return Err(Fail::Mismatch("a region of the change is outside the row"));
        }
        if !before.is_empty()
            && (before.len() != length || row.get(before_at..before_at + length) != Some(before))
        {
            return Err(Fail::Mismatch(
                "the before image of a region is not what the row holds",
            ));
        }
        new.extend_from_slice(row.get(from..before_at).ok_or(OUT_OF_PAGE)?);
        if new.len() != after_at {
            return Err(Fail::Mismatch(
                "the offset of a region in the changed row is not where it falls",
            ));
        }
        new.extend_from_slice(after);
        from = before_at + length;
        let cuts_end =
            region + 1 == regions && from == old && after.is_empty() && record.is_compensation();
        if after.len() != length && !cuts_end {
            moves = true;
        }
    }
    new.extend_from_slice(row.get(from..).ok_or(OUT_OF_PAGE)?);
    if new.len() == old {
        return put(slots.page, at, &new);
    }
    let limit = Slots::array_start(slots.count()?)?;
    let free = (slots.free_count()? + old)
        .checked_sub(new.len())
        .ok_or(Fail::Mismatch(
            "the page has less free space than the change takes",
        ))?;
    if !moves && new.len() < old {
        let data = slots.free_data()?;
        if at + old != data {
            put(slots.page, at, &new)?;
            return slots.set_free(data, free);
        }
        slots.write_row(at, &new, limit)?;
        return slots.set_free(at + new.len(), free);
    }
    slots.write_changed(slot, &row, &new, free)
}

impl Slots<'_> {
    fn grow(&mut self, slot: usize, mut at: usize, old: usize, new: &[u8]) -> Result<(), Fail> {
        let growth = new.len().checked_sub(old).ok_or(OUT_OF_PAGE)?;
        let free = self
            .free_count()?
            .checked_sub(growth)
            .ok_or(Fail::Mismatch(
                "the page has less free space than the record grows by",
            ))?;
        let count = self.count()?;
        let limit = Slots::array_start(count)?;
        let mut data = self.free_data()? + growth;
        if count == 1 && data > limit {
            self.compact(None)?;
            at = self.record(slot)?;
            data = self.free_data()? + growth;
        }
        if count == 1 && data <= limit {
            put(self.page, at, new)?;
            if data + 2 <= limit {
                put(self.page, data, &[0, 0])?;
            }
            self.set_free(data, free)?;
            return self.clear_slot_order();
        }
        let row = self.page.get(at..at + old).ok_or(OUT_OF_PAGE)?.to_vec();
        self.write_changed(slot, &row, new, free)?;
        if slot + 1 < count {
            self.clear_slot_order()?;
        }
        Ok(())
    }

    fn write_changed(
        &mut self,
        slot: usize,
        row: &[u8],
        new: &[u8],
        free: usize,
    ) -> Result<(), Fail> {
        let old = row.len();
        let limit = Slots::array_start(self.count()?)?;
        let data = self.free_data()?;
        if data + new.len() <= limit {
            self.write_row(data, new, limit)?;
            self.set(slot, data)?;
            return self.set_free(data + new.len(), free);
        }
        self.compact(Some(slot))?;
        let data = self.free_data()?;
        if data < HEADER_SIZE || data + new.len() > limit {
            return Err(Fail::Mismatch(
                "the page has no room for the changed row even compacted",
            ));
        }
        if new.len() > old && data + old + new.len() <= limit {
            self.write_row(data, row, limit)?;
            self.write_row(data + old, new, limit)?;
            self.set(slot, data + old)?;
            return self.set_free(data + old + new.len(), free);
        }
        if new.len() < old && data + old + 2 <= limit {
            put(self.page, data, row)?;
            put(self.page, data + old, &[0, 0])?;
        }
        self.write_row(data, new, limit)?;
        self.set(slot, data)?;
        self.set_free(data + new.len(), free)
    }
}

fn delete_split(page: &mut PageBytes, slot: usize, split: DeleteSplit) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let rows = usize::from(split.rows);
    let count = slots.count()?;
    let end = slot.saturating_add(rows);
    let in_place = if split.new_page.page == 0 {
        slot == 0
    } else {
        end == count
    };
    if rows == 0 || end > count || !in_place {
        return Err(Fail::Unsupported(
            "a split that moves rows from the middle of the page",
        ));
    }
    let mut freed = 0;
    let mut ghosts = 0;
    for moved in slot..end {
        let at = slots.record(moved)?;
        let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
        freed += record_length(slots.page, at).ok_or(Fail::Unsupported(
            "the length of a row a split moves is not known",
        ))? + 2;
        if RecordKind::from_status(status).is_ghost() {
            ghosts += 1;
        }
    }
    slots.close_gap(slot, rows)?;
    put16(slots.page, SLOT_COUNT_AT, to16(count - rows)?)?;
    let data = slots.free_data()?;
    let free = slots.free_count()? + freed;
    slots.set_free(data, free)?;
    slots.add_ghosts(-ghosts)
}

fn modify_row(
    page: &mut PageBytes,
    slot: usize,
    change: RowChange,
    record: &LogRecord<'_>,
) -> Result<(), Fail> {
    let (context, transaction, compensation) =
        (record.context, record.transaction, record.is_compensation());
    let (before, after) = (record.element(0), record.element(1));
    let (Some(before), Some(after)) = (before, after) else {
        return Err(Fail::Mismatch(
            "a change without a before and an after image",
        ));
    };
    let offset = usize::from(change.offset);
    let size = usize::from(change.modify_size);
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let from = at + offset;
    if !before.is_empty() {
        if before.len() != size {
            return Err(Fail::Unsupported(
                "a before image of another length than the change",
            ));
        }
        if slots.page.get(from..from + size) != Some(before) {
            return Err(Fail::Mismatch(
                "the before image is not what the page holds",
            ));
        }
    }
    let limit = Slots::array_start(slots.count()?)?;
    if after.len() == size {
        if from + size > limit {
            return Err(OUT_OF_PAGE);
        }
        return put(slots.page, from, after);
    }
    if matches!(context, Context::Clustered | Context::Heap) {
        return modify_row_length(&mut slots, slot, at, (offset, size), after);
    }
    if !matches!(context, Context::TextMix | Context::TextTree) {
        return Err(Fail::Unsupported("a change of the length of a row"));
    }
    let old = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    let removed = size;
    if offset + removed > old {
        return Err(Fail::Unsupported("a change past the end of the record"));
    }
    if after.len() < removed && context != Context::TextMix && !compensation {
        return Err(Fail::Unsupported(
            "a fragment of a large-value tree that shrinks",
        ));
    }
    let mut row = slots.page.get(at..at + old).ok_or(OUT_OF_PAGE)?.to_vec();
    row.splice(offset..offset + removed, after.iter().copied())
        .for_each(drop);
    let status = *row.first().ok_or(OUT_OF_PAGE)?;
    if record_type(status) != TYPE_BLOB_FRAGMENT {
        return Err(Fail::Unsupported(
            "a change of the length of a record that is no fragment",
        ));
    }
    let tag = if status & VERSIONING_TAG != 0 {
        VERSIONING_TAG_LEN
    } else {
        0
    };
    let stated = to16(row.len().checked_sub(tag).ok_or(OUT_OF_PAGE)?)?;
    row.get_mut(2..4)
        .ok_or(OUT_OF_PAGE)?
        .copy_from_slice(&stated.to_le_bytes());
    let count = slots.count()?;
    let data = slots.free_data()?;
    if row.len() < old {
        let freed = old - row.len();
        put(slots.page, at, &row)?;
        let free = slots.free_count()? + freed;
        slots.set_free(data, free)?;
        if context != Context::TextMix {
            return Ok(());
        }
        return slots.reserve(freed, transaction);
    }
    let free = (slots.free_count()? + old)
        .checked_sub(row.len())
        .ok_or(Fail::Mismatch(
            "the page has less free space than the change takes",
        ))?;
    if count == 1 && at + old == data && at + row.len() <= limit {
        slots.write_row(at, &row, limit)?;
        slots.set_free(at + row.len(), free)
    } else if data + row.len() <= limit {
        slots.write_row(data, &row, limit)?;
        slots.set(slot, data)?;
        slots.set_free(data + row.len(), free)
    } else {
        let before = slots.page.get(at..at + old).ok_or(OUT_OF_PAGE)?.to_vec();
        slots.write_changed(slot, &before, &row, free)
    }
}

fn modify_row_length(
    slots: &mut Slots<'_>,
    slot: usize,
    at: usize,
    (offset, size): (usize, usize),
    after: &[u8],
) -> Result<(), Fail> {
    let old = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the row is not known"))?;
    if offset + size > old {
        return Err(Fail::Mismatch("a change past the end of the row"));
    }
    let row = slots.page.get(at..at + old).ok_or(OUT_OF_PAGE)?.to_vec();
    let mut new = row.clone();
    new.splice(offset..offset + size, after.iter().copied())
        .for_each(drop);
    let count = slots.count()?;
    let limit = Slots::array_start(count)?;
    let free = (slots.free_count()? + old)
        .checked_sub(new.len())
        .ok_or(Fail::Mismatch(
            "the page has less free space than the change takes",
        ))?;
    let data = slots.free_data()?;
    if new.len() < old {
        put(slots.page, at, &new)?;
        return slots.set_free(data, free);
    }
    let grown = data + new.len() - old;
    if count == 1 && grown <= limit {
        put(slots.page, at, &new)?;
        if grown + 2 <= limit {
            put(slots.page, grown, &[0, 0])?;
        }
        return slots.set_free(grown, free);
    }
    slots.write_changed(slot, &row, &new, free)
}

fn retag(page: &mut PageBytes, slot: usize, before: &[u8], after: &[u8]) -> Result<(), Fail> {
    if before.is_empty() && after.is_empty() {
        return Ok(());
    }
    if after.len() != VERSIONING_TAG_LEN
        || !(before.is_empty() || before.len() == VERSIONING_TAG_LEN)
    {
        return Err(Fail::Unsupported(
            "a change of a version tag of another form",
        ));
    }
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    if status & VERSIONING_TAG == 0 {
        if !before.is_empty() {
            return Err(Fail::Mismatch(
                "a version tag replaced on a record that has none",
            ));
        }
        let data = slots.free_data()?;
        let end = data + VERSIONING_TAG_LEN;
        if at + length != data || end > Slots::array_start(slots.count()?)? {
            let mut tagged = slots.page.get(at..at + length).ok_or(OUT_OF_PAGE)?.to_vec();
            if let Some(first) = tagged.first_mut() {
                *first = status | VERSIONING_TAG;
            }
            tagged.extend_from_slice(after);
            return slots.grow(slot, at, length, &tagged);
        }
        let free = slots
            .free_count()?
            .checked_sub(VERSIONING_TAG_LEN)
            .ok_or(Fail::Mismatch(
                "the page has less free space than a version tag takes",
            ))?;
        put(slots.page, data, after)?;
        put(slots.page, at, &[status | VERSIONING_TAG])?;
        return slots.set_free(end, free);
    }
    let tag = (at + length)
        .checked_sub(VERSIONING_TAG_LEN)
        .filter(|tag| *tag >= at)
        .ok_or(Fail::Mismatch("a record shorter than its version tag"))?;
    if !before.is_empty() && slots.page.get(tag..tag + VERSIONING_TAG_LEN) != Some(before) {
        return Err(Fail::Mismatch(
            "the version tag before is not what the page holds",
        ));
    }
    put(slots.page, tag, after)
}

fn expunge(page: &mut PageBytes, slot: usize) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if !RecordKind::from_status(status).is_ghost() {
        return Err(Fail::Mismatch("an expunge of a record that is no ghost"));
    }
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the ghost is not known"))?;
    let count = slots.count()?;
    for moved in slot..count - 1 {
        let offset = slots.get(moved + 1)?;
        slots.set(moved, offset)?;
    }
    if slot + 1 == count {
        slots.set(slot, 0)?;
    }
    put16(slots.page, SLOT_COUNT_AT, to16(count - 1)?)?;
    let data = slots.free_data()?;
    let free = slots.free_count()? + length + 2;
    slots.set_free(data, free)?;
    slots.add_ghosts(-1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageRecord {
    pub slot: usize,
    pub at: usize,
    pub length: usize,
}

impl PageRecord {
    pub(crate) fn bytes<'a>(&self, page: &'a PageBytes) -> &'a [u8] {
        page.get(self.at..self.at + self.length).unwrap_or_default()
    }
}

pub(crate) fn page_records(page: &PageBytes) -> Vec<PageRecord> {
    let (Some(count), Some(free_data)) = (u16_at(page, SLOT_COUNT_AT), u16_at(page, FREE_DATA_AT))
    else {
        return Vec::new();
    };
    let free_data = usize::from(free_data);
    let mut out = Vec::new();
    for slot in 0..usize::from(count) {
        let Some(at) = Slots::slot_at(slot)
            .ok()
            .and_then(|place| u16_at(page, place))
            .map(usize::from)
        else {
            break;
        };
        if at < HEADER_SIZE || at >= free_data {
            continue;
        }
        if let Some(length) = record_length(page, at).filter(|length| at + length <= free_data) {
            out.push(PageRecord { slot, at, length });
        }
    }
    out
}

pub(crate) fn undo_bytes(
    page: &mut PageBytes,
    slot: usize,
    offset: usize,
    before: &[u8],
    after: &[u8],
) -> Result<(), Fail> {
    let from = Slots { page }.record(slot)? + offset;
    if page.get(from..from + after.len()) != Some(after) {
        return Err(Fail::Mismatch(
            "the page does not hold what the record wrote",
        ));
    }
    put(page, from, before)
}

const SINGLES_AT: usize = 46;
const SINGLES: usize = 8;
const SINGLE_SIZE: usize = 6;

pub(crate) fn single_page_change<'r>(
    slot: usize,
    change: RowChange,
    record: &'r LogRecord<'_>,
) -> Result<(&'r [u8], &'r [u8]), Fail> {
    let (Some(before), Some(after)) = (record.element(0), record.element(1)) else {
        return Err(Fail::Mismatch(
            "a change without a before and an after image",
        ));
    };
    let unsaid = before.is_empty() && record.is_compensation();
    let whole_slot = slot == 0
        && usize::from(change.modify_size) == SINGLE_SIZE
        && (unsaid || before.len() == SINGLE_SIZE)
        && after.len() == SINGLE_SIZE
        && usize::from(change.offset)
            .checked_sub(SINGLES_AT)
            .is_some_and(|at| at % SINGLE_SIZE == 0 && at / SINGLE_SIZE < SINGLES);
    let empty = |image: &[u8]| image.iter().all(|&byte| byte == 0);
    if !whole_slot || (!unsaid && empty(before) == empty(after)) {
        return Err(Fail::Unsupported(
            "a change of an IAM page that is not a page of a mixed extent taken or given back",
        ));
    }
    Ok((before, after))
}

pub(crate) fn undo_single_page(
    page: &mut PageBytes,
    change: RowChange,
    before: &[u8],
) -> Result<(), Fail> {
    let from = Slots { page }.record(0)? + usize::from(change.offset);
    let held = page.get(from..from + before.len()).ok_or(OUT_OF_PAGE)?;
    if held.iter().any(|&byte| byte != 0) {
        return Err(Fail::Mismatch(
            "the single-page slot the record emptied is taken",
        ));
    }
    put(page, from, before)
}

pub(crate) fn undo_cleared_bit(
    page: &mut PageBytes,
    slot: usize,
    bits: SetBits,
) -> Result<(), Fail> {
    let at = Slots { page }.record(slot)?;
    let bit = usize::from(bits.first_bit);
    let byte = u8_at(page, at + bit / 8).ok_or(OUT_OF_PAGE)?;
    if byte & (1 << (bit % 8)) != 0 {
        return Err(Fail::Mismatch("the bit the record cleared is set"));
    }
    set_bits(page, slot, SetBits { value: 1, ..bits })
}

pub(crate) fn undo_insert(
    page: &mut PageBytes,
    slot: usize,
    versions: Versions,
) -> Result<(), Fail> {
    ghost(page, slot, Stamp::Cleared, versions)
}

pub(crate) fn undo_delete(page: &mut PageBytes, slot: usize, row: &[u8]) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if record_type(status) != TYPE_GHOST_DATA {
        return Err(Fail::Mismatch("the undo of a delete finds no ghost"));
    }
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the ghost is not known"))?;
    let row_status = *row
        .first()
        .ok_or(Fail::Mismatch("the row the undo restores is empty"))?;
    if record_type(row_status) != TYPE_PRIMARY {
        return Err(Fail::Mismatch("the row the undo restores is not a row"));
    }
    let mut restored = row.to_vec();
    if row_status & VERSIONING_TAG == 0
        && status & VERSIONING_TAG != 0
        && row.len() + VERSIONING_TAG_LEN == length
    {
        restored.extend_from_slice(&[0; VERSIONING_TAG_LEN]);
        if let Some(first) = restored.first_mut() {
            *first |= VERSIONING_TAG;
        }
    }
    let free = (slots.free_count()? + length)
        .checked_sub(restored.len())
        .ok_or(Fail::Mismatch(
            "the page has less free space than the row the undo restores takes",
        ))?;
    slots.rewrite(slot, &restored)?;
    put16(slots.page, FREE_COUNT_AT, to16(free)?)?;
    slots.add_ghosts(-1)
}

pub(crate) fn undo_fragment_insert(page: &mut PageBytes, slot: usize) -> Result<(), Fail> {
    take_off(page, slot, TYPE_BLOB_FRAGMENT)
}

pub(crate) fn undo_heap_insert(page: &mut PageBytes, slot: usize) -> Result<(), Fail> {
    take_off(page, slot, TYPE_PRIMARY)
}

fn take_off(page: &mut PageBytes, slot: usize, expected: u8) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if record_type(status) != expected {
        return Err(Fail::Mismatch(
            "the undo of an insert finds a record of another type",
        ));
    }
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    slots.empty(slot, length, true)
}

pub(crate) fn undo_fragment_delete(
    page: &mut PageBytes,
    slot: usize,
    fragment: &[u8],
) -> Result<(), Fail> {
    replace_record(page, slot, fragment)?;
    Slots { page }.add_ghosts(-1)
}

pub(crate) fn release_reserved(page: &mut PageBytes, amount: usize) -> Result<(), Fail> {
    let mut left = 0;
    for at in [RESERVED_COUNT_AT, XACT_RESERVED_AT] {
        let kept = usize::from(get16(page, at)?).saturating_sub(amount);
        put16(page, at, to16(kept)?)?;
        left = kept;
    }
    if left == 0 {
        put(page, RESERVING_TRANSACTION_AT, &[0; PAGE_ID_LEN])?;
    }
    Ok(())
}

pub(crate) fn replace_record(page: &mut PageBytes, slot: usize, new: &[u8]) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let old = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    if new.len() == old {
        return put(slots.page, at, new);
    }
    let count = slots.count()?;
    let limit = Slots::array_start(count)?;
    let data = slots.free_data()?;
    let free = (slots.free_count()? + old)
        .checked_sub(new.len())
        .ok_or(Fail::Mismatch(
            "the page has less free space than the undo of the change takes",
        ))?;
    let ends_area = at + old == data;
    if new.len() < old {
        if ends_area {
            slots.write_row(at, new, limit)?;
            return slots.set_free(at + new.len(), free);
        }
        put(slots.page, at, new)?;
        let cleared = (old - new.len()).min(2);
        put(
            slots.page,
            at + new.len(),
            [0_u8; 2].get(..cleared).unwrap_or_default(),
        )?;
        return put16(slots.page, FREE_COUNT_AT, to16(free)?);
    }
    if ends_area && at + new.len() <= limit {
        slots.write_row(at, new, limit)?;
        return slots.set_free(at + new.len(), free);
    }
    slots.rewrite(slot, new)?;
    put16(slots.page, FREE_COUNT_AT, to16(free)?)
}

impl Fail {
    pub(crate) fn parts(self) -> (bool, &'static str) {
        match self {
            Fail::Unsupported(what) => (true, what),
            Fail::Mismatch(what) => (false, what),
        }
    }
}
