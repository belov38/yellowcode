use std::{
    collections::{BTreeSet, HashMap},
    io::{Read, Seek},
};

use crate::{
    bak_catalog::Catalog,
    bak_checksum::PAGE_SIZE,
    bak_direct::{Error, Scope},
    bak_footprint::{Class, Units},
    bak_logrec,
    bak_logscan::{self, End, Operation},
    bak_overlay::PageOverlay,
    bak_read::{PageReader, PageSource},
    bak_redo::{self, Planner, Redone, redo_page},
    bak_table::{TableDef, UnitKind},
    bak_txn::Transactions,
    bak_undo::{self, Collector, Schema},
    media::MediaInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub scan: bak_logscan::Limits,
    pub redo: bak_redo::Limits,
    pub undo: bak_undo::Limits,
    pub from_memory: bool,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        scan: bak_logscan::Limits::DEFAULT,
        redo: bak_redo::Limits::DEFAULT,
        undo: bak_undo::Limits::DEFAULT,
        from_memory: false,
    };

    pub fn within_memory(bytes: u64) -> Limits {
        let quarter = usize::try_from(bytes / 4).unwrap_or(usize::MAX);
        let defaults = Limits::DEFAULT;
        Limits {
            scan: defaults.scan,
            redo: bak_redo::Limits {
                max_kept_bytes: defaults.redo.max_kept_bytes.min(quarter),
                max_pages: defaults.redo.max_pages.min(quarter / PAGE_SIZE),
                max_named_pages: defaults.redo.max_named_pages,
            },
            undo: bak_undo::Limits {
                max_kept_bytes: defaults.undo.max_kept_bytes.min(quarter),
                max_searched_pages: defaults.undo.max_searched_pages,
            },
            from_memory: true,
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
}

impl Replayed {
    pub fn skipped_pages(&self) -> &BTreeSet<u32> {
        &self.skipped
    }

    pub fn row_slack(&self, table: &TableDef) -> u64 {
        table
            .units
            .iter()
            .filter(|unit| unit.kind == UnitKind::InRow)
            .filter_map(|unit| {
                self.row_changes
                    .get(&u64::from_le_bytes(unit.identity().to_le_bytes()))
            })
            .fold(0_u64, |sum, rows| sum.saturating_add(*rows))
    }
}

fn rows_changed(record: &bak_logrec::LogRecord<'_>) -> u64 {
    match record.operation {
        Operation::InsertRows | Operation::DeleteRows => {
            u64::try_from(record.elements.len().max(1)).unwrap_or(u64::MAX)
        }
        _ => 0,
    }
}

fn replay_refusal(code: &'static str, what: String) -> Error {
    Error::Scope(Scope::LogReplay { code, what })
}

fn limit(what: String, limits: &Limits) -> Error {
    let what = if limits.from_memory {
        format!("{what} (the bounds of the replay follow --memory-limit)")
    } else {
        what
    };
    Error::Scope(Scope::LogWindowLimit { what })
}

fn redo_error(error: bak_redo::Error, limits: &Limits) -> Error {
    match error {
        bak_redo::Error::PageMap(error) => Error::from(error),
        bak_redo::Error::Limit(what) => limit(format!("the redo keeps at most {what}"), limits),
        other => replay_refusal(other.code(), other.to_string()),
    }
}

fn undo_error(error: bak_undo::Error, limits: &Limits) -> Error {
    match error {
        bak_undo::Error::PageMap(error) => Error::from(error),
        bak_undo::Error::Map { source, .. } => Error::from(source),
        bak_undo::Error::Limit(what) => limit(format!("the undo keeps at most {what}"), limits),
        other => replay_refusal(other.code(), other.to_string()),
    }
}

pub fn replay<R: Read + Seek, S: PageSource>(
    log: &mut R,
    media: &MediaInfo,
    mut base: S,
    limits: Limits,
) -> Result<(PageOverlay<S>, Replayed), Error> {
    let header = media.header.as_ref().ok_or_else(|| {
        Error::Scope(Scope::LogNotProven {
            what: "the backup carries no header this reader understands, so the window of its log is not known"
                .to_owned(),
        })
    })?;
    let (first, last) = (header.first_lsn, header.last_lsn);
    let owners = {
        let mut reader = PageReader::new(&mut base);
        let catalog = Catalog::open(&mut reader)?;
        catalog.allocation_units(&mut reader)?
    };
    let units = Units::from_catalog(&owners);

    let mut planner = Planner::new(&units, first, limits.redo);
    let mut transactions = Transactions::new();
    let mut collector = Collector::new(&units, limits.undo);
    let mut row_changes: HashMap<u64, u64> = HashMap::new();
    let mut failure: Option<Error> = None;
    let scanned = bak_logscan::scan_window(
        log,
        &media.log_regions,
        first,
        last,
        limits.scan,
        End::AtLastLsnOrFileEnd,
        |record| {
            if failure.is_some() {
                return;
            }
            if let Err(error) = planner.record(record) {
                failure = Some(redo_error(error, &limits));
                return;
            }
            if let Err(error) = collector.record(record) {
                failure = Some(undo_error(error, &limits));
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
            if record.lsn >= first
                && let Some(target) = parsed.page
                && units.class(target.allocation_unit) == Some(Class::TableRows)
            {
                let rows = rows_changed(&parsed);
                if rows > 0 {
                    let entry = row_changes.entry(target.allocation_unit).or_insert(0);
                    *entry = entry.saturating_add(rows);
                }
            }
            if let Err(error) = transactions.record(&parsed) {
                failure = Some(Error::Scope(Scope::LogNotProven {
                    what: format!("the transactions of the window: {error}"),
                }));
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
    let mut report = Report {
        records: summary.records,
        ..Report::default()
    };
    let plan = planner.finish();
    let window = transactions.finish();
    let collected = collector.finish();
    if let Some(open) = window.in_doubt().next() {
        return Err(undo_error(
            bak_undo::Error::InDoubt {
                transaction: open.transaction.id,
            },
            &limits,
        ));
    }
    if let Some((lsn, refusal)) = plan.refusal() {
        return Err(redo_error(
            bak_redo::Error::Window { lsn, refusal },
            &limits,
        ));
    }

    let mut laid = Vec::new();
    let mut copy = Box::new([0_u8; PAGE_SIZE]);
    for (page, history) in plan.pages() {
        let origin = base.read_page(page, &mut copy)?;
        match redo_page(page, origin.is_some().then_some(&*copy), history)
            .map_err(|error| redo_error(error, &limits))?
        {
            Redone::Current => report.current_pages += 1,
            Redone::Page { bytes, applied } => {
                report.redone_pages += 1;
                report.redone_records = report
                    .redone_records
                    .saturating_add(u64::try_from(applied).unwrap_or(u64::MAX));
                laid.push((page, bytes, origin));
            }
        }
    }
    let skipped = plan.skipped().clone();
    drop(plan);
    let mut overlay = PageOverlay::new(base);
    for (page, bytes, origin) in laid {
        overlay.insert(page, bytes, origin);
    }

    report.open_transactions = u64::try_from(window.open.len()).unwrap_or(u64::MAX);
    if !window.open.is_empty() {
        let (owners, keys) = {
            let mut reader = PageReader::new(&mut overlay);
            let catalog = Catalog::open(&mut reader)?;
            (
                catalog.allocation_units(&mut reader)?,
                catalog.clustered_keys(&mut reader)?,
            )
        };
        let undone = bak_undo::undo(
            &window,
            &collected,
            Schema {
                owners: &owners,
                units: &units,
                keys: &keys,
            },
            &mut overlay,
            limits.undo,
        )
        .map_err(|error| undo_error(error, &limits))?;
        report.undone_records = undone.steps.values().sum();
        report.undone_pages = u64::try_from(undone.pages.len()).unwrap_or(u64::MAX);
        for unit in &undone.units {
            if let Some(rows) = row_changes.get_mut(unit) {
                *rows = rows.saturating_mul(2);
            }
        }
    }
    report.laid_pages = u64::try_from(overlay.len()).unwrap_or(u64::MAX);
    Ok((
        overlay,
        Replayed {
            report,
            skipped,
            row_changes,
        },
    ))
}
