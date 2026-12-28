use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::{
    bak_bytes::{u8_at, u16_at, u32_at},
    bak_catalog::{KeyColumn, UnitOwner},
    bak_checksum::PAGE_SIZE,
    bak_footprint::{self, Class, Treatment, Units},
    bak_guard::{Regions, column_regions, has_key, key_values, same_key},
    bak_logrec::{self, LogRecord},
    bak_logscan::{Context, Operation, Record, TransactionId},
    bak_overlay::PageOverlay,
    bak_pagemap::{self, PageOrigin},
    bak_read::{self, PageBytes, PageReader, PageSource},
    bak_redo::{self, Fail, Kept, PageRecord, Versions},
    bak_table::{AllocUnit, UnitKind, UnitMap},
    bak_txn::Window,
    media::Lsn,
};

const TYPE_BITS: u8 = 0x0E;
const VERSIONING_TAG: u8 = 0x40;
const VERSIONING_TAG_LEN: usize = 14;
const TYPE_PRIMARY: u8 = 0;
const TYPE_GHOST_DATA: u8 = 6;
const TYPE_BLOB_FRAGMENT: u8 = 4;
const DELETED_FRAGMENT: u8 = VERSIONING_TAG | (7 << 1);
const DELETED_FRAGMENT_LEN: usize = 1 + VERSIONING_TAG_LEN;
const ALLOCATION_PAGES_UNIT: u64 = 99 << 16;
const PFS_ALLOCATED: u8 = 0x40;
const RECORD_HEADER: usize = 4;
const TYPE_DATA: u8 = 1;
const LEVEL_AT: usize = 3;
const INDEX_ID_AT: usize = 6;
const OBJECT_ID_AT: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_kept_bytes: usize,
    pub max_pages: usize,
    pub max_searched_pages: usize,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        max_kept_bytes: 256 << 20,
        max_pages: bak_redo::Limits::DEFAULT.max_pages,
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
    Kept(Box<Kept>),
    Passed(Class),
    Refused,
}

impl Entry {
    fn cost(&self) -> usize {
        ENTRY_COST
            + match self {
                Entry::Kept(kept) => kept.cost(),
                Entry::Passed(_) | Entry::Refused => 0,
            }
    }
}

const ENTRY_COST: usize = 2 * size_of::<(Lsn, Entry)>();

pub(crate) fn entry_cost(record: &LogRecord<'_>, units: &Units) -> usize {
    match bak_footprint::treatment(record, units) {
        Treatment::Redo(class) if undone_by_record(class, record.operation) => {
            ENTRY_COST + Kept::cost_of(record.length)
        }
        _ => ENTRY_COST,
    }
}

pub(crate) const LIMIT_BYTES: &str = "bytes of the records of open transactions";
pub(crate) const LIMIT_PAGES: &str = "pages laid over the backup";

pub(crate) fn room_for<S: PageSource>(
    overlay: &PageOverlay<S>,
    page: u32,
    max_pages: usize,
) -> Result<(), Error> {
    if overlay.len() >= max_pages && overlay.page(page).is_none() {
        return Err(Error::Limit(LIMIT_PAGES));
    }
    Ok(())
}

#[derive(Debug)]
pub struct Collector<'a> {
    units: &'a Units,
    limits: Limits,
    live: HashMap<TransactionId, Vec<(Lsn, Entry)>>,
    bytes: usize,
    engine_fields: HashMap<u64, BTreeSet<(usize, usize)>>,
}

impl<'a> Collector<'a> {
    pub fn new(units: &'a Units, limits: Limits) -> Collector<'a> {
        Collector {
            units,
            limits,
            live: HashMap::new(),
            bytes: 0,
            engine_fields: HashMap::new(),
        }
    }

    pub fn record(&mut self, record: &Record<'_>) -> Result<(), Error> {
        if matches!(
            record.operation,
            Operation::CountDelta | Operation::RootChange
        ) {
            self.engine_field(record)?;
        }
        let id = record.transaction;
        if id.is_none() {
            return Ok(());
        }
        if matches!(
            record.operation,
            Operation::CommitXact | Operation::AbortXact
        ) {
            if let Some(entries) = self.live.remove(&id) {
                let freed: usize = entries.iter().map(|(_, entry)| entry.cost()).sum();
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
            Treatment::Redo(class) if undone_by_record(class, record.operation) => {
                let kept = Kept::from_record(record, parsed.length)
                    .ok_or(Error::Limit("a record longer than its bytes"))?;
                Entry::Kept(Box::new(kept))
            }
            Treatment::Redo(class) | Treatment::Outside(class) => Entry::Passed(class),
            Treatment::Refuse(_) => Entry::Refused,
        };
        self.bytes = self.bytes.saturating_add(entry.cost());
        if self.bytes > self.limits.max_kept_bytes {
            return Err(Error::Limit(LIMIT_BYTES));
        }
        self.live.entry(id).or_default().push((record.lsn, entry));
        Ok(())
    }

    fn engine_field(&mut self, record: &Record<'_>) -> Result<(), Error> {
        let parsed = bak_logrec::parse(record).map_err(|source| Error::Record {
            lsn: record.lsn,
            source,
        })?;
        let Some(target) = parsed.page else {
            return Ok(());
        };
        let fields = self
            .engine_fields
            .entry(target.allocation_unit & !0xFFFF)
            .or_default();
        match &parsed.payload {
            bak_logrec::Payload::CountDelta(count) => {
                fields.extend(count.fields().iter().map(|field| {
                    let at = usize::from(field.offset);
                    (at, at + usize::from(field.size))
                }));
            }
            bak_logrec::Payload::RootChange(root) => {
                let at = bak_redo::root_field(root.kind);
                fields.insert((at, at + bak_redo::page_id(root.new_page).len()));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn kept(&self, transaction: TransactionId, lsn: Lsn) -> Option<&Kept> {
        let entries = self.live.get(&transaction)?;
        let index = entries.binary_search_by_key(&lsn, |(at, _)| *at).ok()?;
        match entries.get(index) {
            Some((_, Entry::Kept(kept))) => Some(kept),
            _ => None,
        }
    }

    pub fn finish(self) -> Collected {
        let mut entries: Vec<(Lsn, Entry)> = self.live.into_values().flatten().collect();
        entries.sort_unstable_by_key(|(lsn, _)| *lsn);
        Collected {
            engine_fields: self.engine_fields,
            entries,
        }
    }
}

#[derive(Debug, Default)]
pub struct Collected {
    entries: Vec<(Lsn, Entry)>,
    engine_fields: HashMap<u64, BTreeSet<(usize, usize)>>,
}

impl Collected {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn entry(&self, lsn: Lsn) -> Option<&Entry> {
        let index = self
            .entries
            .binary_search_by_key(&lsn, |(at, _)| *at)
            .ok()?;
        self.entries.get(index).map(|(_, entry)| entry)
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

fn undone_by_record(class: Class, operation: Operation) -> bool {
    match class {
        Class::TableRows | Class::LargeValues | Class::Catalog => true,
        Class::Pfs => operation == Operation::ModifyRow,
        Class::Iam => matches!(operation, Operation::SetBits | Operation::ModifyRow),
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Catalog,
    Rows,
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
    pub left: &'a BTreeSet<u32>,
    pub versioned: bool,
}

pub fn undo<S: PageSource>(
    window: &Window,
    collected: &Collected,
    part: Part,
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
    if part == Part::Rows {
        for (_, entry) in &collected.entries {
            let Entry::Kept(kept) = entry else { continue };
            if kept.operation() != Operation::FormatPage {
                continue;
            }
            let record = bak_logrec::parse(&kept.record()).map_err(|source| Error::Record {
                lsn: kept.lsn(),
                source,
            })?;
            if !record.elements.is_empty()
                && record.page.is_some_and(|page| {
                    schema.units.class(page.allocation_unit) != Some(Class::Catalog)
                })
            {
                return Err(Error::Unsupported {
                    at: At {
                        lsn: record.lsn,
                        operation: record.operation,
                        context: record.context,
                        page: record.page.map_or(0, |page| page.page.page),
                    },
                    what: "a page a transaction open at the end of the window wrote whole",
                });
            }
        }
    }
    let mut undo = Undo {
        overlay,
        targets,
        engine_fields: &collected.engine_fields,
        left: schema.left,
        versioned: schema.versioned,
        limits,
        searched: 0,
        report: Report::default(),
    };
    for (lsn, operation, transaction) in steps {
        if !operation.carries_page() {
            *undo.report.passed.entry(Class::Bookkeeping).or_insert(0) += 1;
            continue;
        }
        match collected.entry(lsn) {
            None => return Err(Error::Incomplete { transaction }),
            Some(Entry::Passed(class)) => *undo.report.passed.entry(*class).or_insert(0) += 1,
            Some(Entry::Refused) => return Err(Error::Refused { lsn }),
            Some(Entry::Kept(kept)) => undo.step(kept, part)?,
        }
    }
    Ok(undo.report)
}

pub fn deallocations<S: PageSource>(
    window: &Window,
    collected: &Collected,
    units: &Units,
    overlay: &mut PageOverlay<S>,
    limits: Limits,
) -> Result<BTreeSet<u32>, Error> {
    let mut steps: Vec<&Kept> = window
        .open
        .iter()
        .flat_map(|open| &open.undo)
        .filter_map(|step| match collected.entry(step.lsn) {
            Some(Entry::Kept(kept)) if kept.context() == Context::Pfs => Some(&**kept),
            _ => None,
        })
        .collect();
    steps.sort_unstable_by_key(|kept| std::cmp::Reverse(kept.lsn()));
    let mut pages = BTreeSet::new();
    for kept in steps {
        let record = bak_logrec::parse(&kept.record()).map_err(|source| Error::Record {
            lsn: kept.lsn(),
            source,
        })?;
        let target = record.page.ok_or(Error::Limit(
            "a kept record of an open transaction without a page",
        ))?;
        if target.allocation_unit != ALLOCATION_PAGES_UNIT
            && !units
                .class(target.allocation_unit)
                .is_some_and(Class::is_read)
        {
            continue;
        }
        let at = At {
            lsn: record.lsn,
            operation: record.operation,
            context: record.context,
            page: target.page.page,
        };
        let (before, after) = (
            record.element(0).unwrap_or_default(),
            record.element(1).unwrap_or_default(),
        );
        let bak_logrec::Payload::Row(change) = record.payload else {
            return Err(Error::Unsupported {
                at,
                what: "a change of a PFS page of another form",
            });
        };
        if before.is_empty() || before.len() != after.len() {
            return Err(Error::Unsupported {
                at,
                what: "a change of a PFS page without its images",
            });
        }
        let allocated = |byte: &u8| byte & PFS_ALLOCATED != 0;
        let gained = before
            .iter()
            .zip(after)
            .any(|(before, after)| !allocated(before) && allocated(after));
        let lost = before
            .iter()
            .zip(after)
            .any(|(before, after)| allocated(before) && !allocated(after));
        match (lost, gained) {
            (false, _) => continue,
            (true, false) => {}
            (true, true) => {
                return Err(Error::Unsupported {
                    at,
                    what: "a change of a PFS page that allocates and deallocates",
                });
            }
        }
        let mut bytes = Box::new([0_u8; PAGE_SIZE]);
        let origin = overlay.read_page(target.page.page, &mut bytes)?;
        let slot = usize::try_from(target.slot).map_err(|_| Error::Mismatch {
            at,
            what: "a change of a PFS page without a slot",
        })?;
        bak_redo::undo_bytes(&mut bytes, slot, usize::from(change.offset), before, after)
            .map_err(|error| fail(at, error))?;
        bak_redo::seal(&mut bytes);
        room_for(overlay, target.page.page, limits.max_pages)?;
        overlay.insert(target.page.page, bytes, origin);
        pages.insert(target.page.page);
    }
    Ok(pages)
}

struct Undo<'o, 'k, S> {
    overlay: &'o mut PageOverlay<S>,
    targets: HashMap<u64, Target<'k>>,
    left: &'k BTreeSet<u32>,
    versioned: bool,
    engine_fields: &'k HashMap<u64, BTreeSet<(usize, usize)>>,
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

pub(crate) fn data_page_unit(page: &PageBytes) -> Option<u64> {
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

fn same_bytes(
    held: &[u8],
    wanted: &[u8],
    offset: usize,
    fields: Option<&BTreeSet<(usize, usize)>>,
) -> bool {
    held.len() == wanted.len()
        && (held == wanted
            || fields.is_some_and(|fields| {
                held.iter().zip(wanted).enumerate().all(|(index, (a, b))| {
                    a == b
                        || fields
                            .iter()
                            .any(|&(from, end)| (from..end).contains(&(offset + index)))
                })
            }))
}

fn same_row(
    held: Option<(u8, &[u8])>,
    wanted: Option<(u8, &[u8])>,
    fields: Option<&BTreeSet<(usize, usize)>>,
) -> bool {
    match (held, wanted) {
        (Some((status, held)), Some((other, wanted))) => {
            status == other && same_bytes(held, wanted, 1, fields)
        }
        _ => false,
    }
}

fn leaves_nothing(record: &LogRecord<'_>) -> bool {
    matches!(record.payload, bak_logrec::Payload::Row(change) if change.modify_size == 0)
}

fn row_before(row: &[u8], record: &LogRecord<'_>) -> Option<Vec<u8>> {
    let bak_logrec::Payload::Row(change) = record.payload else {
        return None;
    };
    let (before, after) = (record.element(0)?, record.element(1)?);
    let offset = usize::from(change.offset);
    if before.len() != usize::from(change.modify_size)
        || row.get(offset..offset + after.len()) != Some(after)
    {
        return None;
    }
    let mut out = row.to_vec();
    out.splice(offset..offset + after.len(), before.iter().copied())
        .for_each(drop);
    Some(out)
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
    ) -> Result<(), Error> {
        room_for(self.overlay, page, self.limits.max_pages)?;
        bak_redo::seal(&mut bytes);
        self.overlay.insert(page, bytes, origin);
        self.report.pages.insert(page);
        self.report.units.insert(unit);
        Ok(())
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
        if !self.left.contains(&at.page) {
            let (page, _) = self.read(at.page)?;
            pick(&page, at.page, &mut hits);
        }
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
            if self.left.contains(&candidate.page) {
                return Err(Error::Unsupported {
                    at,
                    what: "a page of the unit that the redo left as the backup holds it",
                });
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

    fn step(&mut self, kept: &Kept, part: Part) -> Result<(), Error> {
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
        let identity = target.allocation_unit & !0xFFFF;
        let of_part = match (part, record.context) {
            (_, Context::Pfs) => false,
            (Part::Catalog, _) => self.class(identity) == Some(Class::Catalog),
            (Part::Rows, _) => self.class(identity) != Some(Class::Catalog),
        };
        if !of_part {
            let class = if record.context == Context::Pfs {
                Class::Pfs
            } else {
                self.class(identity).unwrap_or(Class::Later)
            };
            *self.report.passed.entry(class).or_insert(0) += 1;
            return Ok(());
        }
        if record.is_compensation() {
            return Err(unsupported("a compensation among the records to undo"));
        }
        if record.context == Context::Iam {
            return self.extent_step(at, &record, identity);
        }
        let Some(unit) = self.targets.get(&identity) else {
            return Err(Error::Mismatch {
                at,
                what: "a unit the catalog does not list",
            });
        };
        let (class, clustered, key) = (unit.class, unit.clustered, unit.key);
        let unit = unit.unit.clone();
        match class {
            Class::TableRows if !clustered => self.heap_step(at, &record, identity, target.slot),
            Class::TableRows => self.row_step(at, &record, &unit, key),
            Class::LargeValues => self.fragment_step(at, &record, identity, target.slot),
            Class::Catalog => match record.payload {
                bak_logrec::Payload::RootChange(root) => self.root_step(at, root, &unit),
                _ => self.row_step(at, &record, &unit, key),
            },
            _ => Err(unsupported("a record of another class among the kept ones")),
        }
    }

    fn class(&self, identity: u64) -> Option<Class> {
        self.targets.get(&identity).map(|target| target.class)
    }

    fn extent_step(&mut self, at: At, record: &LogRecord<'_>, identity: u64) -> Result<(), Error> {
        let slot = record
            .page
            .and_then(|page| usize::try_from(page.slot).ok())
            .ok_or(Error::Mismatch {
                at,
                what: "a change of an IAM page without a slot",
            })?;
        let (taken, single) = match (&record.payload, record.operation) {
            (bak_logrec::Payload::SetBits(bits), Operation::SetBits) => (bits.value != 0, None),
            (bak_logrec::Payload::Row(change), Operation::ModifyRow) => {
                let (before, after) = bak_redo::single_page_change(slot, *change, record)
                    .map_err(|error| fail(at, error))?;
                (after.iter().any(|&byte| byte != 0), Some((*change, before)))
            }
            _ => {
                return Err(Error::Unsupported {
                    at,
                    what: "a change of an IAM page of another form",
                });
            }
        };
        if taken {
            *self.report.passed.entry(Class::Iam).or_insert(0) += 1;
            return Ok(());
        }
        if self.left.contains(&at.page) {
            return Err(Error::Unsupported {
                at,
                what: "an IAM page that the redo left as the backup holds it",
            });
        }
        let (mut bytes, origin) = self.read(at.page)?;
        match (single, &record.payload) {
            (Some((change, before)), _) => bak_redo::undo_single_page(&mut bytes, change, before),
            (None, bak_logrec::Payload::SetBits(bits)) => {
                bak_redo::undo_cleared_bit(&mut bytes, slot, *bits)
            }
            (None, _) => Ok(()),
        }
        .map_err(|error| fail(at, error))?;
        self.write(at.page, bytes, origin, identity)?;
        self.count("extent");
        Ok(())
    }

    fn root_step(
        &mut self,
        at: At,
        root: bak_logrec::RootChange,
        unit: &AllocUnit,
    ) -> Result<(), Error> {
        let identity = u64::from_le_bytes(unit.identity().to_le_bytes());
        let wanted = root.allocation_unit.to_le_bytes();
        let (page, found) = self.locate(at, unit, Wanted::Live, &|row| {
            row.get(RECORD_HEADER..RECORD_HEADER + wanted.len()) == Some(&wanted[..])
        })?;
        let (mut bytes, origin) = self.read(page)?;
        let mut row = found.bytes(&bytes).to_vec();
        let old = bak_redo::page_id(root.old_page);
        let field = bak_redo::root_field(root.kind);
        row.get_mut(field..field + old.len())
            .ok_or(Error::Mismatch {
                at,
                what: "the row of the allocation unit is cut off",
            })?
            .copy_from_slice(&old);
        bak_redo::replace_record(&mut bytes, found.slot, &row).map_err(|error| fail(at, error))?;
        self.write(page, bytes, origin, identity)?;
        self.count("root_change");
        Ok(())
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
        let catalog = self.class(identity) == Some(Class::Catalog);
        let versions = if catalog || !self.versioned {
            Versions::Never
        } else {
            Versions::Kept
        };
        let fields = self.engine_fields.get(&identity).filter(|_| catalog);
        match (record.operation, record.context) {
            (Operation::InsertRows, Context::Clustered) => {
                if record.elements.len() != 3 {
                    return Err(unsupported("an insert of more than one row"));
                }
                let image = record.element(0).unwrap_or_default();
                let wanted =
                    body(image).ok_or(mismatch("an insert without the row it inserted"))?;
                let (page, found) = self.locate(at, unit, Wanted::Live, &|row| {
                    same_row(body(row), Some(wanted), fields)
                })?;
                let (mut bytes, origin) = self.read(page)?;
                bak_redo::undo_insert(&mut bytes, found.slot, versions)
                    .map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity)?;
                self.count("insert");
                Ok(())
            }
            (Operation::DeleteRows, Context::MarkAsGhost) => {
                let image = record.element(0).unwrap_or_default();
                let wanted = body(image).ok_or(mismatch("a delete without the row it deleted"))?;
                let by_key = key.filter(|columns| {
                    !columns.is_empty() && columns.iter().all(|column| !column.uniquifier)
                });
                let (page, found) = self.locate(at, unit, Wanted::Ghost, &|row| match by_key {
                    Some(columns) => same_key(columns, row, image),
                    None => same_row(body(row), Some(wanted), fields),
                })?;
                let (mut bytes, origin) = self.read(page)?;
                bak_redo::undo_delete(&mut bytes, found.slot, image)
                    .map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity)?;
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
                let values = key_values(columns, record.element(2).unwrap_or_default())
                    .map_err(unsupported)?;
                let offset = usize::from(change.offset);
                let (page, found) = self.locate(at, unit, Wanted::Live, &|row| {
                    row.get(offset..offset + after.len())
                        .is_some_and(|held| same_bytes(held, after, offset, fields))
                        && has_key(columns, &values, row)
                })?;
                let (mut bytes, origin) = self.read(page)?;
                let mut row = found.bytes(&bytes).to_vec();
                row.splice(offset..offset + after.len(), before.iter().copied())
                    .for_each(drop);
                bak_redo::replace_record(&mut bytes, found.slot, &row)
                    .map_err(|error| fail(at, error))?;
                self.write(page, bytes, origin, identity)?;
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
                self.write(page, bytes, origin, identity)?;
                self.count("modify_columns");
                Ok(())
            }
            _ => Err(unsupported("the operation has no undo in this context")),
        }
    }

    fn heap_step(
        &mut self,
        at: At,
        record: &LogRecord<'_>,
        identity: u64,
        slot: i16,
    ) -> Result<(), Error> {
        let unsupported = |what| Error::Unsupported { at, what };
        let mismatch = |what| Error::Mismatch { at, what };
        let slot =
            usize::try_from(slot).map_err(|_| mismatch("a record of a row without a slot"))?;
        if record.context != Context::Heap {
            return Err(unsupported("a change of a heap in another context"));
        }
        if self.left.contains(&at.page) {
            return Err(unsupported(
                "a page of a heap that the redo left as the backup holds it",
            ));
        }
        let (mut bytes, origin) = self.read(at.page)?;
        if data_page_unit(&bytes) != Some(identity) {
            return Err(mismatch("the page of the row belongs to another unit"));
        }
        if record.operation == Operation::DeleteRows && leaves_nothing(record) {
            let image = record.element(0).unwrap_or_default();
            if image.first().map(|status| record_type(*status)) != Some(TYPE_PRIMARY) {
                return Err(unsupported("a deleted record of a heap that is no row"));
            }
            bak_redo::insert_at_slot(&mut bytes, slot, image, true)
                .map_err(|error| fail(at, error))?;
            self.count("heap_delete");
            self.write(at.page, bytes, origin, identity)?;
            return Ok(());
        }
        let current = bak_redo::page_records(&bytes)
            .into_iter()
            .find(|record| record.slot == slot)
            .map(|found| found.bytes(&bytes).to_vec())
            .ok_or(mismatch("no record at the slot of the row"))?;
        let live = current.first().map(|status| record_type(*status)) == Some(TYPE_PRIMARY);
        match record.operation {
            Operation::InsertRows => {
                let image = record.element(0).unwrap_or_default();
                if record.elements.len() != 3 {
                    return Err(unsupported("an insert of more than one row"));
                }
                if !live || !same_row(body(&current), body(image), None) {
                    return Err(mismatch(
                        "the row at the slot is not the one the transaction wrote",
                    ));
                }
                bak_redo::undo_heap_insert(&mut bytes, slot).map_err(|error| fail(at, error))?;
                self.count("heap_insert");
            }
            Operation::DeleteRows => {
                let image = record.element(0).unwrap_or_default();
                if image.first().map(|status| record_type(*status)) != Some(TYPE_PRIMARY) {
                    return Err(unsupported("a deleted record of a heap that is no row"));
                }
                if current.len() != DELETED_FRAGMENT_LEN
                    || current.first() != Some(&DELETED_FRAGMENT)
                {
                    return Err(mismatch(
                        "the record at the slot is not the deleted version record of a row",
                    ));
                }
                bak_redo::undo_fragment_delete(&mut bytes, slot, image)
                    .map_err(|error| fail(at, error))?;
                bak_redo::release_reserved(
                    &mut bytes,
                    image.len().saturating_sub(DELETED_FRAGMENT_LEN),
                )
                .map_err(|error| fail(at, error))?;
                self.count("heap_delete");
            }
            Operation::ModifyRow | Operation::ModifyColumns => {
                if !live {
                    return Err(mismatch("the record at the slot is no row"));
                }
                let row = if record.operation == Operation::ModifyRow {
                    row_before(&current, record)
                } else {
                    let regions = column_regions(record).map_err(unsupported)?;
                    regions
                        .iter()
                        .all(|&(_, after_at, _, after)| {
                            current.get(after_at..after_at + after.len()) == Some(after)
                        })
                        .then(|| columns_before(&current, &regions))
                        .flatten()
                }
                .ok_or(mismatch("the row does not hold what the record wrote"))?;
                bak_redo::replace_record(&mut bytes, slot, &row)
                    .map_err(|error| fail(at, error))?;
                self.count("heap_modify");
            }
            _ => return Err(unsupported("the operation has no undo in this context")),
        }
        self.write(at.page, bytes, origin, identity)?;
        Ok(())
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
        if self.left.contains(&at.page) {
            return Err(unsupported(
                "a page of large values that the redo left as the backup holds it",
            ));
        }
        let (mut bytes, origin) = self.read(at.page)?;
        if page_unit(&bytes) != Some(identity) {
            return Err(mismatch("the page of the fragment belongs to another unit"));
        }
        if record.operation == Operation::DeleteRows && leaves_nothing(record) {
            let image = record.element(0).unwrap_or_default();
            if image.first().map(|status| record_type(*status)) != Some(TYPE_BLOB_FRAGMENT) {
                return Err(unsupported("a deleted fragment of another form"));
            }
            bak_redo::insert_at_slot(&mut bytes, slot, image, true)
                .map_err(|error| fail(at, error))?;
            self.count("fragment_delete");
            self.write(at.page, bytes, origin, identity)?;
            return Ok(());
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
        self.write(at.page, bytes, origin, identity)?;
        Ok(())
    }

    fn count(&mut self, what: &'static str) {
        *self.report.steps.entry(what).or_insert(0) += 1;
    }
}
