use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{
    bak_bytes::{u8_at, u16_at},
    bak_checksum::{Integrity, PAGE_SIZE, page_checksum, page_integrity},
    bak_footprint::{self, Class, Refusal, Treatment, Units},
    bak_logrec::{
        self, CountDelta, LogRecord, Payload, RootChange, RowChange, SetBits, SetFreeSpace,
    },
    bak_logscan::{self, Context, Operation, PageRef, Record, TransactionId},
    bak_overlay::PageOverlay,
    bak_pagemap,
    bak_read::{PageBytes, PageSource},
    bak_record::{self, RecordKind},
    media::Lsn,
};

const FLAGS_AT: usize = 4;
const SLOT_COUNT_AT: usize = 22;
const FREE_COUNT_AT: usize = 28;
const FREE_DATA_AT: usize = 30;
const RESERVED_COUNT_AT: usize = 38;
const XACT_RESERVED_AT: usize = 50;
const RESERVING_TRANSACTION_AT: usize = 52;
const GHOST_COUNT_AT: usize = 58;
const TORN_BITS_AT: usize = 60;
const MIN_LEN_AT: usize = 14;
const HEADER_SIZE: usize = 96;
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
const IN_ROW_FORM_MASK: u16 = 0x1FFF;
const IN_ROW_FORM: u16 = 0x1FFC;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_kept_bytes: usize,
    pub max_pages: usize,
    pub max_named_pages: usize,
}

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
    bytes: Box<[u8]>,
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

    pub(crate) fn from_record(record: &Record<'_>, length: usize) -> Option<Kept> {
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
        })
    }

    pub(crate) fn byte_len(&self) -> usize {
        self.bytes.len()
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
    rows_versioned: bool,
}

impl PageHistory {
    pub fn records(&self) -> &[Kept] {
        &self.records
    }

    pub fn last_named(&self) -> Lsn {
        self.last.lsn
    }
}

#[derive(Debug)]
pub struct Planner<'a> {
    units: &'a Units,
    first: Lsn,
    limits: Limits,
    pages: BTreeMap<u32, Vec<Kept>>,
    named: HashMap<u32, Named>,
    kept_bytes: usize,
    rows_versioned: bool,
    stats: PlanStats,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanStats {
    pub before_window: u64,
    pub redo: BTreeMap<Class, u64>,
    pub outside: BTreeMap<Class, u64>,
    pub refusals: BTreeMap<Refusal, (u64, Lsn)>,
}

impl<'a> Planner<'a> {
    pub fn new(units: &'a Units, first: Lsn, limits: Limits) -> Planner<'a> {
        Planner {
            units,
            first,
            limits,
            pages: BTreeMap::new(),
            named: HashMap::new(),
            kept_bytes: 0,
            rows_versioned: false,
            stats: PlanStats::default(),
        }
    }

    pub fn record(&mut self, record: &Record<'_>) -> Result<(), Error> {
        if record.lsn < self.first {
            self.stats.before_window += 1;
            return Ok(());
        }
        let parsed = bak_logrec::parse(record).map_err(|source| Error::Record {
            lsn: record.lsn,
            source,
        })?;
        if let Some(target) = parsed.page
            && target.page.file == bak_footprint::DATA_FILE
        {
            if self.named.len() >= self.limits.max_named_pages
                && !self.named.contains_key(&target.page.page)
            {
                return Err(Error::Limit("pages the records of the window name"));
            }
            self.named.insert(
                target.page.page,
                Named {
                    lsn: record.lsn,
                    operation: record.operation,
                    context: record.context,
                },
            );
        }
        match bak_footprint::treatment(&parsed, self.units) {
            Treatment::Outside(class) => *self.stats.outside.entry(class).or_insert(0) += 1,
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
                let Some(target) = parsed.page else {
                    return Ok(());
                };
                let bytes = record
                    .bytes
                    .get(..parsed.length)
                    .ok_or(Error::Limit("a record longer than its bytes"))?;
                self.kept_bytes = self.kept_bytes.saturating_add(bytes.len());
                if self.kept_bytes > self.limits.max_kept_bytes {
                    return Err(Error::Limit("bytes of the records to redo"));
                }
                if self.pages.len() >= self.limits.max_pages
                    && !self.pages.contains_key(&target.page.page)
                {
                    return Err(Error::Limit("pages to redo"));
                }
                self.pages.entry(target.page.page).or_default().push(Kept {
                    lsn: record.lsn,
                    operation: record.operation,
                    context: record.context,
                    transaction: record.transaction,
                    tag_bits: record.tag_bits,
                    fixed_len: record.fixed_len,
                    flag_bits: record.flag_bits,
                    previous: record.previous,
                    page: record.page,
                    bytes: bytes.into(),
                });
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Plan {
        let named = self.named;
        let rows_versioned = self.rows_versioned;
        let skipped: BTreeSet<u32> = named
            .keys()
            .filter(|page| !self.pages.contains_key(page))
            .copied()
            .collect();
        let pages = self
            .pages
            .into_iter()
            .filter_map(|(page, records)| {
                let last = named.get(&page).copied().or_else(|| {
                    records.last().map(|kept| Named {
                        lsn: kept.lsn,
                        operation: kept.operation,
                        context: kept.context,
                    })
                })?;
                Some((
                    page,
                    PageHistory {
                        records,
                        last,
                        rows_versioned,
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
        && record
            .elements
            .first()
            .and_then(|row| row.first())
            .is_some_and(|status| {
                record_type(*status) == TYPE_PRIMARY && status & VERSIONING_TAG != 0
            })
}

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
        if check_copy(page, copy)? {
            current = bak_logscan::page_lsn(copy);
        }
    }
    let mut applied = 0_usize;
    let held = current;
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
            if target.previous_page_lsn != found {
                return Err(Error::ChainBroken {
                    at,
                    expected: target.previous_page_lsn,
                    found,
                });
            }
        }
        apply(&mut bytes, &record, target.slot, history.rows_versioned)
            .map_err(|fail| fail.at(at))?;
        put_lsn(&mut bytes, record.lsn).map_err(|fail| fail.at(at))?;
        current = Some(record.lsn);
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
    seal(&mut bytes);
    Ok(Redone::Page { bytes, applied })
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
        put16(self.page, FREE_DATA_AT, to16(end)?)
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

    fn reserve(&mut self, amount: usize, transaction: TransactionId) -> Result<(), Fail> {
        let low =
            crate::bak_bytes::u32_at(self.page, RESERVING_TRANSACTION_AT).ok_or(OUT_OF_PAGE)?;
        let high = get16(self.page, RESERVING_TRANSACTION_AT + 4)?;
        if (low, high) != (0, 0) && (low, high) != (transaction.low, transaction.high) {
            return Err(Fail::Unsupported(
                "room of a large-value page kept for another transaction",
            ));
        }
        for at in [RESERVED_COUNT_AT, XACT_RESERVED_AT] {
            let kept = usize::from(get16(self.page, at)?) + amount;
            put16(self.page, at, to16(kept)?)?;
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
    bak_record::record_room(RecordKind::from_status(status), bytes)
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

fn apply(
    page: &mut PageBytes,
    record: &LogRecord<'_>,
    slot: i16,
    rows_versioned: bool,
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
    match (&record.payload, record.operation) {
        (Payload::InSysXact { .. }, Operation::InSysXact) => Ok(()),
        (Payload::Row(_), Operation::ModifyColumns) if record.context == Context::Clustered => {
            modify_columns(page, slot_index()?, record)
        }
        (Payload::SetBits(bits), Operation::SetBits)
            if matches!(record.context, Context::Pfs | Context::Iam) =>
        {
            set_bits(page, slot_index()?, *bits)
        }
        (Payload::SetFreeSpace(space), Operation::SetFreeSpace)
            if record.context == Context::Pfs =>
        {
            set_free_space(page, slot_index()?, *space)
        }
        (Payload::RootChange(root), Operation::RootChange)
            if record.context == Context::Clustered =>
        {
            root_change(page, slot_index()?, root)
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
            if matches!(record.context, Context::Pfs | Context::BootPage) =>
        {
            if usize::from(change.modify_size) != record.element(0).map_or(0, <[u8]>::len) {
                return Err(Fail::Unsupported(
                    "a change of an allocation or boot page without a before image of its size",
                ));
            }
            modify_row(
                page,
                slot_index()?,
                *change,
                record.context,
                record.transaction,
                record.element(0),
                record.element(1),
            )
        }
        (Payload::Row(change), Operation::ModifyHeader) => modify_header(
            page,
            usize::from(change.offset),
            record.element(0),
            record.element(1),
        ),
        (Payload::DeleteSplit(split), Operation::DeleteSplit) => {
            delete_split(page, slot_index()?, usize::from(split.rows))
        }
        (Payload::Row(_), Operation::InsertRows) if record.is_compensation() => {
            unghost(page, slot_index()?, record.element(0).unwrap_or_default())
        }
        (Payload::Row(_), Operation::InsertRows) if row_context => {
            let count = record.elements.len();
            let rows = count
                .checked_sub(2)
                .filter(|rows| *rows > 0)
                .and_then(|rows| record.elements.get(..rows))
                .ok_or(Fail::Mismatch("an insert without a row"))?;
            insert_rows(page, slot_index()?, rows)
        }
        (Payload::Row(_), Operation::DeleteRows) if record.context == Context::MarkAsGhost => {
            let stamp = if record.is_compensation() {
                Stamp::Cleared
            } else {
                Stamp::Transaction(record.transaction)
            };
            ghost(page, slot_index()?, stamp, rows_versioned)
        }
        (Payload::Row(_), Operation::DeleteRows) if large_value && !record.is_compensation() => {
            delete_fragment(
                page,
                slot_index()?,
                record.transaction,
                record.context == Context::TextMix,
            )
        }
        (Payload::Row(change), Operation::ModifyRow) if row_context => {
            let slot = slot_index()?;
            modify_row(
                page,
                slot,
                *change,
                record.context,
                record.transaction,
                record.element(0),
                record.element(1),
            )?;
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

fn unghost(page: &mut PageBytes, slot: usize, row: &[u8]) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    match record_type(status) {
        TYPE_GHOST_DATA => {}
        TYPE_GHOST_INDEX => {
            return Err(Fail::Unsupported(
                "a compensation that makes an index ghost live again",
            ));
        }
        _ => {
            return Err(Fail::Mismatch(
                "a compensation of a delete on a record that is no ghost",
            ));
        }
    }
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the ghost is not known"))?;
    let row_status = *row
        .first()
        .ok_or(Fail::Mismatch("the row a compensation restores is empty"))?;
    if record_type(row_status) != TYPE_PRIMARY {
        return Err(Fail::Mismatch(
            "the row a compensation restores is not a row",
        ));
    }
    let tag_dropped = status & VERSIONING_TAG != 0
        && row_status & VERSIONING_TAG == 0
        && row.len() + VERSIONING_TAG_LEN == length;
    if row.len() != length && !tag_dropped {
        return Err(Fail::Unsupported(
            "the row a compensation restores is not as long as the ghost",
        ));
    }
    put(slots.page, at, row)?;
    if tag_dropped {
        let data = slots.free_data()?;
        let free = slots.free_count()? + VERSIONING_TAG_LEN;
        slots.set_free(data, free)?;
    }
    slots.add_ghosts(-1)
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

fn ghost(
    page: &mut PageBytes,
    slot: usize,
    stamp: Stamp,
    rows_versioned: bool,
) -> Result<(), Fail> {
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
    if versioned_row && status & VERSIONING_TAG != 0 {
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
    } else if versioned_row && rows_versioned {
        if matches!(stamp, Stamp::Cleared) {
            return Err(Fail::Unsupported(
                "a compensation that makes a ghost of a row without a version tag",
            ));
        }
        let length = record_length(slots.page, at)
            .ok_or(Fail::Unsupported("the length of the row is not known"))?;
        let mut row = slots.page.get(at..at + length).ok_or(OUT_OF_PAGE)?.to_vec();
        row.extend_from_slice(&stamp.tag());
        if let Some(first) = row.first_mut() {
            *first = ghost_status | VERSIONING_TAG;
        }
        let free = slots
            .free_count()?
            .checked_sub(VERSIONING_TAG_LEN)
            .ok_or(Fail::Mismatch(
                "the page has less free space than the version tag of the ghost takes",
            ))?;
        slots.rewrite(slot, &row)?;
        put16(slots.page, FREE_COUNT_AT, to16(free)?)?;
        return slots.add_ghosts(1);
    } else if versioned_row {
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
) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if record_type(status) != TYPE_BLOB_FRAGMENT {
        return Err(Fail::Mismatch(
            "a delete of a large value on a record that is no fragment",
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
        2 => 1,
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

fn root_change(page: &mut PageBytes, slot: usize, root: &RootChange) -> Result<(), Fail> {
    use bak_logrec::RootKind;
    let field = match root.kind {
        RootKind::HobtRoot | RootKind::LobRoot | RootKind::SlobRoot => ROOT_PAGE_AT,
        RootKind::HobtFirst | RootKind::LobFirst | RootKind::SlobFirst => FIRST_PAGE_AT,
        RootKind::HobtFirstIam | RootKind::LobFirstIam | RootKind::SlobFirstIam => FIRST_IAM_AT,
    };
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let unit =
        crate::bak_bytes::u64_at(slots.page, at + ALLOCATION_UNIT_ID_AT).ok_or(OUT_OF_PAGE)?;
    if unit != root.allocation_unit {
        return Err(Fail::Mismatch(
            "the row of the root change is the row of another allocation unit",
        ));
    }
    let page_id = |id: bak_logrec::PageId| {
        let mut bytes = [0_u8; PAGE_ID_LEN];
        bytes[..4].copy_from_slice(&id.page.to_le_bytes());
        bytes[4..].copy_from_slice(&id.file.to_le_bytes());
        bytes
    };
    let from = at + field;
    if slots.page.get(from..from + PAGE_ID_LEN) != Some(&page_id(root.old_page)[..]) {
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
        let cuts_end = region + 1 == regions && from == old && after.is_empty();
        if after.len() != length && !cuts_end {
            moves = true;
        }
    }
    new.extend_from_slice(row.get(from..).ok_or(OUT_OF_PAGE)?);
    if new.len() == old {
        return put(slots.page, at, &new);
    }
    let count = slots.count()?;
    let limit = Slots::array_start(count)?;
    let data = slots.free_data()?;
    let free = (slots.free_count()? + old)
        .checked_sub(new.len())
        .ok_or(Fail::Mismatch(
            "the page has less free space than the change takes",
        ))?;
    if !moves && new.len() < old {
        if at + old != data {
            return Err(Fail::Unsupported(
                "the end of a row cut off where the row does not end the record area",
            ));
        }
        slots.write_row(at, &new, limit)?;
        return slots.set_free(at + new.len(), free);
    }
    if data + new.len() <= limit {
        slots.write_row(data, &new, limit)?;
        slots.set(slot, data)?;
        return slots.set_free(data + new.len(), free);
    }
    slots.compact(Some(slot))?;
    let data = slots.free_data()?;
    if data < HEADER_SIZE || data + new.len() > limit {
        return Err(Fail::Mismatch(
            "the page has no room for the changed row even compacted",
        ));
    }
    if new.len() > old && data + old + new.len() <= limit {
        slots.write_row(data, &row, limit)?;
        slots.write_row(data + old, &new, limit)?;
        slots.set(slot, data + old)?;
        return slots.set_free(data + old + new.len(), free);
    }
    if new.len() < old && data + old + 2 <= limit {
        put(slots.page, data, &row)?;
        put(slots.page, data + old, &[0, 0])?;
    }
    slots.write_row(data, &new, limit)?;
    slots.set(slot, data)?;
    slots.set_free(data + new.len(), free)
}

fn delete_split(page: &mut PageBytes, slot: usize, rows: usize) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let count = slots.count()?;
    if rows == 0 || slot.checked_add(rows) != Some(count) {
        return Err(Fail::Unsupported(
            "a split that moves rows other than the last ones of the page",
        ));
    }
    let mut freed = 0;
    let mut ghosts = 0;
    for moved in slot..count {
        let at = slots.record(moved)?;
        let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
        freed += record_length(slots.page, at).ok_or(Fail::Unsupported(
            "the length of a row a split moves is not known",
        ))? + 2;
        if RecordKind::from_status(status).is_ghost() {
            ghosts += 1;
        }
    }
    put16(slots.page, SLOT_COUNT_AT, to16(slot)?)?;
    let data = slots.free_data()?;
    let free = slots.free_count()? + freed;
    slots.set_free(data, free)?;
    slots.add_ghosts(-ghosts)
}

fn modify_row(
    page: &mut PageBytes,
    slot: usize,
    change: RowChange,
    context: Context,
    transaction: TransactionId,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
) -> Result<(), Fail> {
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
    if !matches!(context, Context::TextMix | Context::TextTree) {
        return Err(Fail::Unsupported("a change of the length of a row"));
    }
    let old = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
    let removed = if before.is_empty() { 0 } else { size };
    if offset + removed > old {
        return Err(Fail::Unsupported("a change past the end of the record"));
    }
    if after.len() < removed && context != Context::TextMix {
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
        Err(Fail::Unsupported(
            "no room in one piece for the changed record (the engine compacts the page first)",
        ))
    }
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
    let slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if status & VERSIONING_TAG == 0 {
        return Err(Fail::Unsupported(
            "a version tag added to a record that has none",
        ));
    }
    let length = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the record is not known"))?;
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

pub(crate) fn undo_insert(page: &mut PageBytes, slot: usize) -> Result<(), Fail> {
    ghost(page, slot, Stamp::Cleared, false)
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
    } else if row.len() != length {
        return Err(Fail::Unsupported(
            "the row the undo restores is not as long as the ghost",
        ));
    }
    slots.rewrite(slot, &restored)?;
    slots.add_ghosts(-1)
}

pub(crate) fn undo_fragment_insert(page: &mut PageBytes, slot: usize) -> Result<(), Fail> {
    let mut slots = Slots { page };
    let at = slots.record(slot)?;
    let status = u8_at(slots.page, at).ok_or(OUT_OF_PAGE)?;
    if record_type(status) != TYPE_BLOB_FRAGMENT {
        return Err(Fail::Mismatch(
            "the undo of the insert of a fragment finds no fragment",
        ));
    }
    let mut freed = record_length(slots.page, at)
        .ok_or(Fail::Unsupported("the length of the fragment is not known"))?;
    slots.set(slot, 0)?;
    let mut count = slots.count()?;
    while let Some(last) = count.checked_sub(1) {
        if slots.get(last)? != 0 {
            break;
        }
        count = last;
        freed += 2;
    }
    put16(slots.page, SLOT_COUNT_AT, to16(count)?)?;
    let data = slots.free_data()?;
    let free = slots.free_count()? + freed;
    slots.set_free(data, free)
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
