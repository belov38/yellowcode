use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::{Read, Seek},
};

use crate::{
    bak_bytes::{u8_at, u16_at, u32_at},
    bak_catalog::{Catalog, KeyColumn, UnitOwner},
    bak_checksum::{PAGE_SIZE, page_integrity},
    bak_direct::{Error, Scope},
    bak_footprint::{Class, Units},
    bak_guard,
    bak_logrec::{self, LogRecord},
    bak_logscan::{self, End, Operation},
    bak_need,
    bak_overlay::PageOverlay,
    bak_read::{PageBytes, PageReader, PageSource, TYPE_DATA},
    bak_record::{PageHeader, record_spans},
    bak_redo::{self, Planner, Redone, UnitKeys, redo_page},
    bak_rowcount::RowCounts,
    bak_table::{TableDef, UnitKind},
    bak_txn::{self, Transactions},
    bak_undo::{self, Collector, Part, Schema},
    media::MediaInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub scan: bak_logscan::Limits,
    pub redo: bak_redo::Limits,
    pub undo: bak_undo::Limits,
    pub transactions: bak_txn::Limits,
    pub budget: Option<u64>,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        scan: bak_logscan::Limits::DEFAULT,
        redo: bak_redo::Limits::DEFAULT,
        undo: bak_undo::Limits::DEFAULT,
        transactions: bak_txn::Limits::DEFAULT,
        budget: None,
    };

    pub fn within_memory(bytes: u64) -> Limits {
        let quarter = usize::try_from(bytes / 4).unwrap_or(usize::MAX);
        let defaults = Limits::DEFAULT;
        Limits {
            scan: defaults.scan,
            redo: bak_redo::Limits {
                max_kept_bytes: quarter,
                max_pages: quarter / PAGE_SIZE,
                max_named_pages: usize::MAX,
            },
            undo: bak_undo::Limits {
                max_kept_bytes: quarter / 2,
                max_pages: quarter / PAGE_SIZE,
                max_searched_pages: defaults.undo.max_searched_pages,
            },
            transactions: bak_txn::Limits::within_memory(quarter / 2),
            budget: Some(bytes),
        }
    }

    #[must_use]
    pub fn at_least(self, least: &Limits) -> Limits {
        let (redo, undo, transactions) = (least.redo, least.undo, least.transactions);
        Limits {
            redo: bak_redo::Limits {
                max_kept_bytes: self.redo.max_kept_bytes.max(redo.max_kept_bytes),
                max_pages: self.redo.max_pages.max(redo.max_pages),
                max_named_pages: self.redo.max_named_pages.max(redo.max_named_pages),
            },
            undo: bak_undo::Limits {
                max_kept_bytes: self.undo.max_kept_bytes.max(undo.max_kept_bytes),
                max_pages: self.undo.max_pages.max(undo.max_pages),
                max_searched_pages: self.undo.max_searched_pages.max(undo.max_searched_pages),
            },
            transactions: bak_txn::Limits {
                max_open: self.transactions.max_open.max(transactions.max_open),
                max_records: self.transactions.max_records.max(transactions.max_records),
                max_ended: self.transactions.max_ended.max(transactions.max_ended),
            },
            ..self
        }
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::DEFAULT
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Report {
    pub records: u64,
    pub redone_records: u64,
    pub redone_pages: u64,
    pub current_pages: u64,
    pub open_transactions: u64,
    pub undone_records: u64,
    pub undone_pages: u64,
    pub laid_pages: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Replayed {
    pub report: Report,
    skipped: BTreeSet<u32>,
    row_changes: HashMap<u64, u64>,
    counted: HashMap<u64, i64>,
}

fn in_row_units(table: &TableDef) -> impl Iterator<Item = u64> + '_ {
    table
        .units
        .iter()
        .filter(|unit| unit.kind == UnitKind::InRow)
        .map(|unit| u64::from_le_bytes(unit.identity().to_le_bytes()))
}

impl Replayed {
    pub fn skipped_pages(&self) -> &BTreeSet<u32> {
        &self.skipped
    }

    pub fn rows_over(&self, table: &TableDef) -> i64 {
        in_row_units(table)
            .filter_map(|unit| self.counted.get(&unit))
            .fold(0_i64, |sum, rows| sum.saturating_add(*rows))
    }

    pub fn row_slack(&self, table: &TableDef) -> u64 {
        in_row_units(table)
            .filter(|unit| !self.counted.contains_key(unit))
            .filter_map(|unit| self.row_changes.get(&unit))
            .fold(0_u64, |sum, rows| sum.saturating_add(*rows))
    }
}

fn rows_changed(record: &LogRecord<'_>) -> u64 {
    match record.operation {
        Operation::InsertRows | Operation::DeleteRows => {
            u64::try_from(record.elements.len().max(1)).unwrap_or(u64::MAX)
        }
        Operation::FormatPage => record
            .element(0)
            .filter(|image| crate::bak_bytes::u8_at(image, 3) == Some(0))
            .and_then(|image| u16_at(image, 22))
            .map_or(0, u64::from),
        _ => 0,
    }
}

fn replay_refusal(code: &'static str, what: String) -> Error {
    Error::Scope(Scope::LogReplay { code, what })
}

const RAISE: &str = " within the memory budget; raise --memory-limit";

fn limit(what: &str, memory: bool, limits: &Limits) -> Error {
    let raise = if memory && limits.budget.is_some() {
        RAISE
    } else {
        ""
    };
    Error::Scope(Scope::LogWindowLimit {
        what: format!("the log window has more {what} than the replay keeps{raise}"),
    })
}

fn redo_error(error: bak_redo::Error, limits: &Limits) -> Error {
    match error {
        bak_redo::Error::PageMap(error) => Error::from(error),
        bak_redo::Error::Limit(what) => limit(
            what,
            matches!(what, bak_redo::LIMIT_BYTES | bak_redo::LIMIT_PAGES),
            limits,
        ),
        other => replay_refusal(other.code(), other.to_string()),
    }
}

fn undo_error(error: bak_undo::Error, limits: &Limits) -> Error {
    match error {
        bak_undo::Error::PageMap(error) => Error::from(error),
        bak_undo::Error::Map { source, .. } => Error::from(source),
        bak_undo::Error::Limit(what) => limit(
            what,
            matches!(what, bak_undo::LIMIT_BYTES | bak_undo::LIMIT_PAGES),
            limits,
        ),
        other => replay_refusal(other.code(), other.to_string()),
    }
}

fn transactions_error(error: &bak_txn::Error, limits: &Limits) -> Error {
    if let bak_txn::Error::Limit(what) = *error {
        return limit(
            what,
            matches!(what, bak_txn::LIMIT_RECORDS | bak_txn::LIMIT_ENDED),
            limits,
        );
    }
    Error::Scope(Scope::LogNotProven {
        what: format!("the transactions of the window: {error}"),
    })
}

fn with_need<R: Read + Seek, S: PageSource>(
    error: Error,
    log: &mut R,
    media: &MediaInfo,
    work: Work<S>,
    limits: &Limits,
) -> Error {
    let Some(budget) = limits.budget else {
        return error;
    };
    let what = match &error {
        Error::Scope(Scope::LogWindowLimit { what }) => what.strip_suffix(RAISE),
        _ => None,
    };
    let Some(what) = what else {
        return error;
    };
    let mut source = work.overlay.into_source();
    let units = work.units.unwrap_or_else(|| {
        let mut reader = PageReader::new(&mut source);
        let owners = Catalog::open(&mut reader)
            .and_then(|catalog| catalog.allocation_units(&mut reader))
            .unwrap_or_default();
        Units::guessed(&owners)
    });
    let need = bak_need::budget_of_window(log, media, &units, &mut source, limits.scan)
        .filter(|need| *need > budget)
        .unwrap_or_else(|| budget.saturating_mul(2));
    Error::Scope(Scope::LogWindowLimit {
        what: format!("{what}{RAISE} to about {}", bak_need::as_limit(need)),
    })
}

struct Reading {
    plan: bak_redo::Plan,
    window: bak_txn::Window,
    collected: bak_undo::Collected,
    records: u64,
    versioned: bool,
}

fn read_window<R: Read + Seek, S: PageSource>(
    log: &mut R,
    media: &MediaInfo,
    (units, keys): (&Units, UnitKeys),
    source: &mut S,
    limits: &Limits,
    each: &mut dyn FnMut(&LogRecord<'_>),
) -> Result<Reading, Error> {
    let header = media.header.as_ref().ok_or_else(|| {
        Error::Scope(Scope::LogNotProven {
            what: "the backup carries no header this reader understands, so the window of its log is not known"
                .to_owned(),
        })
    })?;
    let versioned = crate::bak_catalog::versions_rows(&mut PageReader::new(&mut *source))
        .map_err(catalog_error)?;
    let mut planner = Planner::new(units, header.first_lsn, limits.redo)
        .versioned(versioned)
        .until(header.last_lsn)
        .guarded(keys);
    let mut transactions = Transactions::within(limits.transactions);
    let mut collector = Collector::new(units, limits.undo);
    let mut copy = Box::new([0_u8; PAGE_SIZE]);
    let mut failure: Option<Error> = None;
    let scanned = bak_logscan::scan_window(
        log,
        &media.log_regions,
        header.first_lsn,
        header.last_lsn,
        limits.scan,
        End::AtLastLsnOrFileEnd,
        |record| {
            if failure.is_some() {
                return;
            }
            let parsed = match bak_logrec::parse(record) {
                Ok(parsed) => parsed,
                Err(error) => {
                    failure = Some(replay_refusal(
                        "log_operation_unknown",
                        format!("log record {}: {error}", record.lsn),
                    ));
                    return;
                }
            };
            each(&parsed);
            let taken_back = match transactions.record(&parsed) {
                Ok(taken_back) => taken_back,
                Err(error) => {
                    failure = Some(transactions_error(&error, limits));
                    return;
                }
            };
            let undone = taken_back.and_then(|lsn| collector.kept(record.transaction, lsn));
            let mut held = |page| bak_redo::held_lsn(source, page, &mut copy);
            if let Err(error) = planner.record_taking_back(record, &mut held, undone) {
                failure = Some(redo_error(error, limits));
                return;
            }
            if let Err(error) = collector.record(record) {
                failure = Some(undo_error(error, limits));
            }
        },
    );
    let summary = match scanned {
        Ok(summary) => summary,
        Err(bak_logscan::Error::Limit(what)) => {
            return Err(Error::Scope(Scope::LogWindowLimit {
                what: what.to_owned(),
            }));
        }
        Err(error) => {
            return Err(Error::Scope(Scope::LogNotProven {
                what: error.to_string(),
            }));
        }
    };
    if let Some(failure) = failure {
        return Err(failure);
    }
    if summary.blocks_without_checksum > 0 {
        return Err(Error::Scope(Scope::NoLogBlockChecksums));
    }
    let plan = planner.finish();
    if let Some((lsn, refusal)) = plan.refusal() {
        return Err(redo_error(bak_redo::Error::Window { lsn, refusal }, limits));
    }
    Ok(Reading {
        plan,
        window: transactions.finish(),
        collected: collector.finish(),
        records: summary.records,
        versioned,
    })
}

struct Work<S> {
    overlay: PageOverlay<S>,
    report: Report,
    left: BTreeSet<u32>,
    units: Option<Units>,
}

impl<S: PageSource> Work<S> {
    fn units_held(
        &mut self,
        plan: &bak_redo::Plan,
        catalog: &Units,
        out: &mut HashSet<u64>,
    ) -> Result<(), Error> {
        let mut copy = Box::new([0_u8; PAGE_SIZE]);
        for (page, history) in plan.pages() {
            if history.class() == Class::Catalog
                && self.overlay.read_page(page, &mut copy)?.is_some()
            {
                units_on(&copy, page, catalog, out);
            }
        }
        Ok(())
    }

    fn redo(
        &mut self,
        plan: &bak_redo::Plan,
        limits: &Limits,
        wanted: impl Fn(Class) -> bool,
    ) -> Result<(), Error> {
        let mut copy = Box::new([0_u8; PAGE_SIZE]);
        for (page, history) in plan.pages() {
            if !wanted(history.class()) {
                continue;
            }
            let mapped = matches!(
                history.class(),
                Class::Pfs | Class::BootPage | Class::FileHeader
            );
            if !mapped && !self.overlay.is_allocated(page)? {
                self.left.insert(page);
                continue;
            }
            let origin = self.overlay.read_page(page, &mut copy)?;
            match redo_page(page, origin.is_some().then_some(&*copy), history)
                .map_err(|error| redo_error(error, limits))?
            {
                Redone::Current => {
                    self.report.current_pages += 1;
                    if history.class() == Class::Iam {
                        self.overlay.reach(end_of_extents(&copy));
                    }
                }
                Redone::Page { bytes, applied } => {
                    if history.class() == Class::Iam {
                        self.overlay.reach(end_of_extents(&bytes));
                    }
                    self.report.redone_pages += 1;
                    self.report.redone_records = self
                        .report
                        .redone_records
                        .saturating_add(u64::try_from(applied).unwrap_or(u64::MAX));
                    bak_undo::room_for(&self.overlay, page, limits.undo.max_pages)
                        .map_err(|error| undo_error(error, limits))?;
                    self.overlay.insert(page, bytes, origin);
                }
            }
        }
        Ok(())
    }

    fn undo(
        &mut self,
        reading: &Reading,
        part: Part,
        units: &Units,
        limits: &Limits,
    ) -> Result<BTreeSet<u64>, Error> {
        let (owners, keys) = {
            let mut reader = PageReader::new(&mut self.overlay);
            let catalog = Catalog::open(&mut reader).map_err(catalog_error)?;
            (
                catalog
                    .allocation_units(&mut reader)
                    .map_err(catalog_error)?,
                catalog.clustered_keys(&mut reader).map_err(catalog_error)?,
            )
        };
        let undone = bak_undo::undo(
            &reading.window,
            &reading.collected,
            part,
            Schema {
                owners: &owners,
                units,
                keys: &keys,
                left: &self.left,
                versioned: reading.versioned,
            },
            &mut self.overlay,
            limits.undo,
        )
        .map_err(|error| undo_error(error, limits))?;
        self.report.undone_records = self
            .report
            .undone_records
            .saturating_add(undone.steps.values().sum());
        self.report.undone_pages = self
            .report
            .undone_pages
            .saturating_add(u64::try_from(undone.pages.len()).unwrap_or(u64::MAX));
        Ok(undone.units)
    }
}

fn end_of_extents(page: &crate::bak_read::PageBytes) -> u64 {
    let record = |slot: usize| u16_at(page, PAGE_SIZE - 2 * (slot + 1)).map(usize::from);
    let (Some(header), Some(bitmap)) = (record(0), record(1)) else {
        return 0;
    };
    let Some(start) = u32_at(page, header + 40) else {
        return 0;
    };
    let length = u16_at(page, bitmap + 2).map_or(0, usize::from);
    let last = (4..length).rev().find_map(|at| {
        u8_at(page, bitmap + at)
            .filter(|byte| *byte != 0)
            .map(|byte| (at, byte))
    });
    last.map_or(0, |(at, byte)| {
        let extent = 8 * (at as u64 - 4) + u64::from(7 - byte.leading_zeros());
        u64::from(start) + 8 * (extent + 1)
    })
}

fn catalog_error(error: crate::bak_read::Error) -> Error {
    replay_refusal(
        "log_redo_mismatch",
        format!("the catalog is not readable after the replay: {error}"),
    )
}

fn units_named(record: &LogRecord<'_>, catalog: &Units, out: &mut HashSet<u64>) {
    if !matches!(
        record.operation,
        Operation::InsertRows | Operation::DeleteRows
    ) || !record
        .page
        .is_some_and(|page| catalog.is_allocation_units(page.allocation_unit))
    {
        return;
    }
    out.extend(record.elements.iter().filter_map(|row| unit_of_row(row)));
}

fn units_on(copy: &PageBytes, page: u32, catalog: &Units, out: &mut HashSet<u64>) {
    let Ok(header) = PageHeader::parse(copy, page) else {
        return;
    };
    if page_integrity(copy).is_corrupt()
        || header.page_type != TYPE_DATA
        || !u64::try_from(header.unit_identity())
            .is_ok_and(|unit| catalog.is_allocation_units(unit))
    {
        return;
    }
    let spans = record_spans(copy, &header, page).unwrap_or_default();
    out.extend(
        spans
            .iter()
            .filter_map(|span| span.bytes(copy).and_then(unit_of_row)),
    );
}

fn unit_of_row(row: &[u8]) -> Option<u64> {
    (row.len() >= LEAST_UNIT_ROW)
        .then(|| crate::bak_bytes::u64_at(row, 4))
        .flatten()
        .map(|unit| unit & !0xFFFF)
}

const LEAST_UNIT_ROW: usize = 60;

fn unit_keys(owners: &[UnitOwner], mut keys: HashMap<i64, Vec<KeyColumn>>) -> UnitKeys {
    owners
        .iter()
        .filter(|owner| owner.index == 1 && owner.unit.kind == UnitKind::InRow)
        .filter_map(|owner| {
            let identity = u64::from_le_bytes(owner.unit.identity().to_le_bytes());
            Some((identity, keys.remove(&owner.unit.owner)?.into()))
        })
        .collect()
}

fn check_keys<S: PageSource>(overlay: &mut PageOverlay<S>, keys: &UnitKeys) -> Result<(), Error> {
    let mut near = Box::new([0_u8; PAGE_SIZE]);
    for page in overlay.pages().collect::<Vec<u32>>() {
        let Some(bytes) = overlay.page(page).map(|bytes| Box::new(*bytes)) else {
            continue;
        };
        let unit = bak_undo::data_page_unit(&bytes);
        let Some(columns) = unit.and_then(|unit| keys.get(&unit)) else {
            continue;
        };
        let uncut = |what: &str| {
            replay_refusal(
                "log_redo_unsupported",
                format!("page {page} after the replay: {what}"),
            )
        };
        if let Some(slot) = bak_guard::out_of_order(columns, &bytes).map_err(uncut)? {
            return Err(replay_refusal(
                "log_redo_mismatch",
                format!(
                    "page {page} does not hold its rows in the order of their keys after the replay (slot {slot})"
                ),
            ));
        }
        let rows = bak_guard::live_keys(columns, &bytes).map_err(uncut)?;
        let mut seen: HashSet<Vec<u8>> = HashSet::with_capacity(rows.len());
        let mut twice = rows.into_iter().any(|key| !seen.insert(key));
        for (link, answer) in [(8, 16), (16, 8)] {
            let linked = |bytes: &PageBytes, at: usize| {
                u32_at(bytes, at).filter(|_| u16_at(bytes, at + 4) == Some(1))
            };
            let Some(neighbour) =
                linked(&bytes, link).filter(|next| *next < page || overlay.page(*next).is_none())
            else {
                continue;
            };
            if twice
                || overlay.read_page(neighbour, &mut near)?.is_none()
                || bak_undo::data_page_unit(&near) != unit
                || linked(&near, answer) != Some(page)
            {
                continue;
            }
            twice = bak_guard::live_keys(columns, &near)
                .map_err(uncut)?
                .iter()
                .any(|key| seen.contains(key));
            let (before, after) = if link == 8 {
                (&near, &bytes)
            } else {
                (&bytes, &near)
            };
            if !bak_guard::ends_below(columns, before, after).map_err(uncut)? {
                return Err(replay_refusal(
                    "log_redo_mismatch",
                    format!(
                        "pages {page} and {neighbour} of a clustered index do not follow each other in the order of their keys after the replay"
                    ),
                ));
            }
        }
        if twice {
            return Err(replay_refusal(
                "log_redo_mismatch",
                format!(
                    "page {page} of a clustered index holds a key twice after the replay, or shares one with the page next to it"
                ),
            ));
        }
    }
    Ok(())
}

pub fn replay<R: Read + Seek, S: PageSource>(
    log: &mut R,
    media: &MediaInfo,
    base: S,
    limits: Limits,
) -> Result<(PageOverlay<S>, Replayed), Error> {
    let mut work = Work {
        overlay: PageOverlay::new(base),
        report: Report::default(),
        left: BTreeSet::new(),
        units: None,
    };
    match replay_on(&mut work, log, media, &limits) {
        Ok(replayed) => Ok((
            work.overlay,
            Replayed {
                report: work.report,
                ..replayed
            },
        )),
        Err(error) => Err(with_need(error, log, media, work, &limits)),
    }
}

fn replay_on<R: Read + Seek, S: PageSource>(
    work: &mut Work<S>,
    log: &mut R,
    media: &MediaInfo,
    limits: &Limits,
) -> Result<Replayed, Error> {
    let catalog_units = Units::catalog_only();
    let mut named = HashSet::new();
    let first = read_window(
        log,
        media,
        (&catalog_units, Units::keys_of_the_catalog()),
        &mut work.overlay,
        limits,
        &mut |record| units_named(record, &catalog_units, &mut named),
    )?;
    if let Some(open) = first.window.in_doubt().next() {
        return Err(undo_error(
            bak_undo::Error::InDoubt {
                transaction: open.transaction.id,
            },
            limits,
        ));
    }
    work.report.records = first.records;
    work.units_held(&first.plan, &catalog_units, &mut named)?;
    work.redo(&first.plan, limits, |class| {
        matches!(class, Class::Pfs | Class::BootPage | Class::FileHeader)
    })?;
    work.redo(&first.plan, limits, |class| {
        matches!(class, Class::Catalog | Class::Iam)
    })?;
    let open = !first.window.open.is_empty();
    work.report.open_transactions = u64::try_from(first.window.open.len()).unwrap_or(u64::MAX);
    if open {
        work.undo(&first, Part::Catalog, &catalog_units, limits)?;
    }
    let (units, keys, mut counts) = {
        let mut reader = PageReader::new(&mut work.overlay);
        let catalog = Catalog::open(&mut reader).map_err(catalog_error)?;
        let owners = catalog
            .allocation_units(&mut reader)
            .map_err(catalog_error)?;
        if !Units::agrees_on_the_catalog(&owners) {
            return Err(replay_refusal(
                "log_unit_unknown",
                "the tables of the catalog have other allocation units than every database seen"
                    .to_owned(),
            ));
        }
        let keys = unit_keys(
            &owners,
            catalog.clustered_keys(&mut reader).map_err(catalog_error)?,
        );
        if Units::keys_of_the_catalog()
            .iter()
            .any(|(unit, columns)| keys.get(unit) != Some(columns))
        {
            return Err(replay_refusal(
                "log_unit_unknown",
                "the tables of the catalog have other keys than in every database seen".to_owned(),
            ));
        }
        let freed = catalog
            .units_freed_later(&mut reader)
            .map_err(catalog_error)?;
        named.extend(
            freed
                .iter()
                .map(|unit| u64::from_le_bytes(unit.to_le_bytes())),
        );
        let counts = RowCounts::new(&owners);
        (Units::at_the_end(&owners, named), keys, counts)
    };
    if open {
        let pages = bak_undo::deallocations(
            &first.window,
            &first.collected,
            &units,
            &mut work.overlay,
            limits.undo,
        )
        .map_err(|error| undo_error(error, limits))?;
        work.report.undone_pages = work
            .report
            .undone_pages
            .saturating_add(u64::try_from(pages.len()).unwrap_or(u64::MAX));
    }
    drop(first);
    work.units = Some(units.clone());

    let mut row_changes: HashMap<u64, u64> = HashMap::new();
    let first_lsn = media.header.as_ref().map(|header| header.first_lsn);
    let second = read_window(
        log,
        media,
        (&units, keys.clone()),
        &mut work.overlay,
        limits,
        &mut |record| {
            counts.record(record);
            if first_lsn.is_some_and(|first| record.lsn >= first)
                && let Some(target) = record.page
                && units.class(target.allocation_unit) == Some(Class::TableRows)
            {
                let rows = rows_changed(record);
                if rows > 0 {
                    let entry = row_changes.entry(target.allocation_unit).or_insert(0);
                    *entry = entry.saturating_add(rows);
                }
            }
        },
    )?;
    work.redo(&second.plan, limits, |class| {
        matches!(class, Class::TableRows | Class::LargeValues | Class::Iam)
    })?;
    if open {
        let undone = work.undo(&second, Part::Rows, &units, limits)?;
        for unit in &undone {
            if let Some(rows) = row_changes.get_mut(unit) {
                *rows = rows.saturating_mul(2);
            }
        }
    }
    let mut skipped = second.plan.skipped().clone();
    skipped.append(&mut work.left);
    check_keys(&mut work.overlay, &keys)?;
    work.report.laid_pages = u64::try_from(work.overlay.len()).unwrap_or(u64::MAX);
    Ok(Replayed {
        report: Report::default(),
        skipped,
        row_changes,
        counted: counts.finish(),
    })
}
