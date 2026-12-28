use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt,
    io::{Read, Seek},
};

use crate::{
    bak_direct::{GateFacts, GateRefusal, MapFacts},
    bak_logscan::{
        self, Context, End, Limits, Operation, Record, Summary, TransactionId, page_lsn,
    },
    bak_pagemap::PageMap,
    bak_read::ReadSet,
    bak_record::PagePtr,
    media::{BackupHeader, LogRegion, Lsn},
};

pub const KNOWN_MAJOR_VERSIONS: [u8; 4] = [12, 15, 16, 17];
const FIRST_FILE: u16 = 1;
const EXTENT_PAGES: u32 = 8;
pub const MAX_FRAME_PAGES: usize = 1 << 20;
pub const MAX_OPEN_TRANSACTIONS: usize = 1 << 20;
pub const LISTED_OPEN_TRANSACTIONS: usize = 64;
pub const LISTED_PAGES: usize = 64;
const NAMED_PAGES: usize = 6;
const LISTED_KINDS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowRules {
    pub before_first_lsn: bool,
    pub end_at_file_end: bool,
    pub replayed: bool,
}

impl WindowRules {
    pub const BASE: WindowRules = WindowRules {
        before_first_lsn: false,
        end_at_file_end: false,
        replayed: false,
    };
    pub const STRICT: WindowRules = WindowRules {
        before_first_lsn: true,
        end_at_file_end: true,
        replayed: false,
    };
    pub const REPLAYED: WindowRules = WindowRules {
        before_first_lsn: true,
        end_at_file_end: true,
        replayed: true,
    };
}

#[derive(Debug, Clone, Default)]
pub struct Footprint {
    pages: BTreeMap<u16, Vec<(u32, u32)>>,
    data_files: Option<BTreeSet<u16>>,
    units: HashSet<u32>,
    frame_extents: BTreeSet<(u16, u32)>,
    unmarked: usize,
    uncopied: usize,
    structural_unprotected: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct FileExtents<'a> {
    pub file: u16,
    pub region2: &'a [u32],
    pub unmarked: &'a [u32],
    pub uncopied: &'a [u32],
}

fn unit_word(auid: i64) -> u32 {
    let [_, _, a, b, c, d, _, _] = auid.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

fn runs_touch(pages: &[(u32, u32)], low: u32, high: u32) -> bool {
    let after = pages.partition_point(|(start, _)| *start <= high);
    after
        .checked_sub(1)
        .and_then(|index| pages.get(index))
        .is_some_and(|(_, end)| *end >= low)
}

impl Footprint {
    pub fn new(
        read_set: &ReadSet,
        region2_extents: &[u32],
        unmarked_region2_extents: &[u32],
        uncopied_extents: &[u32],
    ) -> Footprint {
        Footprint::of_files(
            read_set,
            &[FileExtents {
                file: FIRST_FILE,
                region2: region2_extents,
                unmarked: unmarked_region2_extents,
                uncopied: uncopied_extents,
            }],
        )
    }

    pub fn of_files(read_set: &ReadSet, files: &[FileExtents<'_>]) -> Footprint {
        let mut pages: BTreeMap<u16, Vec<(u32, u32)>> = BTreeMap::new();
        for file in read_set.files() {
            let runs: Vec<(u32, u32)> = read_set
                .page_ranges_in(file)
                .map(|run| (*run.start(), *run.end()))
                .collect();
            if !runs.is_empty() {
                pages.insert(file, runs);
            }
        }
        let mut frame_extents: BTreeSet<(u16, u32)> = BTreeSet::new();
        let mut unmarked = 0_usize;
        let mut uncopied = 0_usize;
        for lists in files {
            let runs = pages.get(&lists.file).map_or(&[][..], Vec::as_slice);
            let touched = |extent: &u32| {
                extent.checked_mul(EXTENT_PAGES).is_some_and(|first| {
                    runs_touch(runs, first, first.saturating_add(EXTENT_PAGES - 1))
                })
            };
            let mut extents: BTreeSet<u32> = lists
                .region2
                .iter()
                .chain(lists.unmarked)
                .copied()
                .filter(touched)
                .collect();
            for run in read_set.region2_page_ranges_in(lists.file) {
                extents.extend(*run.start() / EXTENT_PAGES..=*run.end() / EXTENT_PAGES);
            }
            unmarked += lists
                .unmarked
                .iter()
                .filter(|extent| extents.contains(extent))
                .count();
            uncopied += lists.uncopied.len();
            frame_extents.extend(extents.into_iter().map(|extent| (lists.file, extent)));
        }
        for file in read_set.files() {
            if files.iter().all(|lists| lists.file != file) {
                for run in read_set.region2_page_ranges_in(file) {
                    frame_extents.extend(
                        (*run.start() / EXTENT_PAGES..=*run.end() / EXTENT_PAGES)
                            .map(|extent| (file, extent)),
                    );
                }
            }
        }
        Footprint {
            units: read_set
                .allocation_units()
                .iter()
                .map(|auid| unit_word(*auid))
                .collect(),
            pages,
            data_files: (!files.is_empty()).then(|| files.iter().map(|lists| lists.file).collect()),
            frame_extents,
            unmarked,
            uncopied,
            structural_unprotected: 0,
        }
    }

    pub fn of_map<R: Read + Seek>(read_set: &ReadSet, map: &PageMap<R>) -> Footprint {
        let files: Vec<FileExtents<'_>> = map
            .data_files()
            .into_iter()
            .map(|file| FileExtents {
                file,
                region2: map.region2_extents_in(file),
                unmarked: map.region2_unmarked_extents_in(file),
                uncopied: map.uncopied_extents_in(file),
            })
            .collect();
        Footprint::of_files(read_set, &files)
            .with_structure(map.structural_page_checks().unprotected)
    }

    pub fn of_facts(read_set: &ReadSet, map: &MapFacts) -> Footprint {
        let mut files = vec![FileExtents {
            file: FIRST_FILE,
            region2: &map.region2_extents,
            unmarked: &map.unmarked_region2_extents,
            uncopied: &map.uncopied_extents,
        }];
        files.extend(map.other_files.iter().map(|other| FileExtents {
            file: other.file,
            region2: &other.region2_extents,
            unmarked: &other.unmarked_region2_extents,
            uncopied: &other.uncopied_extents,
        }));
        Footprint::of_files(read_set, &files).with_structure(map.structural_page_checks.unprotected)
    }

    #[must_use]
    pub fn with_structure(mut self, unprotected: u32) -> Footprint {
        self.structural_unprotected = unprotected;
        self
    }

    fn runs(&self, file: u16) -> &[(u32, u32)] {
        self.pages.get(&file).map_or(&[], Vec::as_slice)
    }

    pub fn read_page(&self, page: u32) -> bool {
        self.read_page_in(FIRST_FILE, page)
    }

    pub fn read_page_in(&self, file: u16, page: u32) -> bool {
        runs_touch(self.runs(file), page, page)
    }

    pub fn read_pages(&self, low: u32, high: u32) -> bool {
        self.read_pages_in(FIRST_FILE, low, high)
    }

    pub fn read_pages_in(&self, file: u16, low: u32, high: u32) -> bool {
        runs_touch(self.runs(file), low, high)
    }

    pub fn holds_file(&self, file: u16) -> bool {
        self.data_files
            .as_ref()
            .is_none_or(|files| files.contains(&file))
    }

    pub fn used_unit(&self, word: u32) -> bool {
        self.units.contains(&word)
    }

    pub fn frame_extents(&self) -> impl Iterator<Item = (u16, u32)> + '_ {
        self.frame_extents.iter().copied()
    }

    pub fn frame_pages(&self) -> impl Iterator<Item = PagePtr> + '_ {
        self.frame_extents
            .iter()
            .flat_map(|&(file, extent)| {
                let first = extent.saturating_mul(EXTENT_PAGES);
                (first..first.saturating_add(EXTENT_PAGES)).map(move |page| PagePtr { page, file })
            })
            .filter(|at| self.read_page_in(at.file, at.page))
    }

    pub fn page_count(&self) -> u64 {
        self.pages
            .values()
            .flatten()
            .map(|(start, end)| u64::from(end - start) + 1)
            .sum()
    }

    pub fn unit_count(&self) -> usize {
        self.units.len()
    }

    pub fn structural_pages_unprotected(&self) -> u32 {
        self.structural_unprotected
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Blocker {
    ReadPage,
    UsedUnit,
    UndecodedOperation(Operation),
    UnknownCounterUpdate,
    OtherFile,
    TransactionBeforeWindow,
}

impl fmt::Display for Blocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Blocker::ReadPage => f.write_str("on pages the conversion read"),
            Blocker::UsedUnit => f.write_str("in allocation units the conversion used"),
            Blocker::UndecodedOperation(operation) => {
                write!(
                    f,
                    "of the operation {}, which this reader does not decode",
                    operation.name()
                )
            }
            Blocker::UnknownCounterUpdate => {
                f.write_str("counter updates that this reader does not know")
            }
            Blocker::OtherFile => f.write_str("on a data file the backup does not hold"),
            Blocker::TransactionBeforeWindow => {
                f.write_str("of transactions that began before the window")
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blocked {
    pub records: u64,
    pub first: Lsn,
    pub first_page: Option<u32>,
}

pub type BlockedKinds = BTreeMap<(Operation, Context), u64>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CounterAction {
    PageCounts,
    RowCount,
    ColumnModifications,
    LobPageCounts,
    OverflowPageCounts,
}

const COUNTER_ACTION_AT: usize = 48;
const COUNTER_ROWSET_AT: usize = 56;
const SYSALLOCUNITS_WORD: u32 = 7;
const SYSROWSETS_WORD: u32 = 5;
const SYSRSCOLS_WORD: u32 = 3;

pub fn counter_action(record: &Record<'_>) -> Option<(CounterAction, u64)> {
    let action = crate::bak_bytes::u32_at(record.bytes, COUNTER_ACTION_AT)?;
    let rowset = crate::bak_bytes::u64_at(record.bytes, COUNTER_ROWSET_AT)?;
    let word = record.page?.detail?.allocation_unit_word;
    let (action, table) = match action {
        0 => (CounterAction::PageCounts, SYSALLOCUNITS_WORD),
        1 => (CounterAction::RowCount, SYSROWSETS_WORD),
        2 => (CounterAction::ColumnModifications, SYSRSCOLS_WORD),
        3 => (CounterAction::LobPageCounts, SYSALLOCUNITS_WORD),
        4 => (CounterAction::OverflowPageCounts, SYSALLOCUNITS_WORD),
        _ => return None,
    };
    (word == table).then_some((action, rowset))
}

const END_CKPT_MIN_RECOVERY_AT: usize = 32;

pub fn end_checkpoint_min_recovery(record: &Record<'_>) -> Option<Lsn> {
    use crate::bak_bytes::{u16_at, u32_at};
    if record.operation != Operation::EndCkpt
        || usize::from(record.fixed_len) < END_CKPT_MIN_RECOVERY_AT + 10
    {
        return None;
    }
    Some(Lsn {
        vlf: u32_at(record.bytes, END_CKPT_MIN_RECOVERY_AT)?,
        block: u32_at(record.bytes, END_CKPT_MIN_RECOVERY_AT + 4)?,
        slot: u16_at(record.bytes, END_CKPT_MIN_RECOVERY_AT + 8)?,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PfsEffect {
    Allocation { low: u32, high: u32 },
    Other,
}

const OFFSET_IN_ROW_AT: usize = 56;
const MODIFY_SIZE_AT: usize = 58;
const HEADER_ELEMENT_LENGTHS_AT: usize = 64;
const SET_BITS_FIRST_AT: usize = 48;
const SET_BITS_COUNT_AT: usize = 50;
const PFS_ROW_PREFIX: u32 = 4;
const PFS_PAGES: u32 = 8_088;
const FIRST_PFS_PAGE: u32 = 1;
const PFS_ALLOCATED_BIT: u32 = 6;
const HEADER_TYPE_FLAG_BITS: u16 = 2;
const MAX_SET_BITS: u32 = 64;

fn pfs_target(record: &Record<'_>) -> Option<(u32, u32, bool)> {
    use crate::bak_bytes::u16_at;
    if record.context != Context::Pfs {
        return None;
    }
    let pfs_page = record.page?.page;
    let base = if pfs_page == FIRST_PFS_PAGE {
        0
    } else {
        pfs_page
    };
    match record.operation {
        Operation::ModifyRow => {
            let offset = u32::from(u16_at(record.bytes, OFFSET_IN_ROW_AT)?);
            let size = u32::from(u16_at(record.bytes, MODIFY_SIZE_AT)?);
            let first = offset.checked_sub(PFS_ROW_PREFIX)?;
            let last = first.checked_add(size.checked_sub(1)?)?;
            (last < PFS_PAGES).then_some((base.checked_add(first)?, base.checked_add(last)?, true))
        }
        Operation::SetBits => {
            let first = u32::from(u16_at(record.bytes, SET_BITS_FIRST_AT)?);
            let count = u32::from(u16_at(record.bytes, SET_BITS_COUNT_AT)?);
            if count == 0 || count > MAX_SET_BITS {
                return None;
            }
            let last = first.checked_add(count - 1)?;
            let allocated = (first..=last).any(|bit| bit % 8 == PFS_ALLOCATED_BIT);
            let low_byte = (first / 8).checked_sub(PFS_ROW_PREFIX)?;
            let high_byte = (last / 8).checked_sub(PFS_ROW_PREFIX)?;
            (high_byte < PFS_PAGES).then_some((
                base.checked_add(low_byte)?,
                base.checked_add(high_byte)?,
                allocated,
            ))
        }
        _ => None,
    }
}

pub fn pfs_pages(record: &Record<'_>) -> Option<(u32, u32)> {
    pfs_target(record).map(|(low, high, _)| (low, high))
}

pub fn pfs_effect(record: &Record<'_>) -> Option<PfsEffect> {
    use crate::bak_bytes::u16_at;
    if record.context != Context::Pfs {
        return None;
    }
    if record.operation == Operation::ModifyHeader {
        let offset = u16_at(record.bytes, OFFSET_IN_ROW_AT)?;
        let lengths = (
            u16_at(record.bytes, HEADER_ELEMENT_LENGTHS_AT)?,
            u16_at(record.bytes, HEADER_ELEMENT_LENGTHS_AT + 2)?,
        );
        return (offset == HEADER_TYPE_FLAG_BITS && lengths == (1, 1)).then_some(PfsEffect::Other);
    }
    let (low, high, allocated) = pfs_target(record)?;
    Some(if allocated {
        PfsEffect::Allocation { low, high }
    } else {
        PfsEffect::Other
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct WindowFacts {
    pub first: Lsn,
    pub last: Lsn,
    pub scan: Summary,
    pub operations: BTreeMap<Operation, u64>,
    pub counter_updates: BTreeMap<CounterAction, u64>,
    pub blocked: BTreeMap<Blocker, Blocked>,
    pub blocked_kinds: BlockedKinds,
    pub open_transactions: Vec<TransactionId>,
    pub open_transaction_count: u64,
    pub passed_bookkeeping: u64,
    pub passed_differential_map: u64,
    pub passed_counter_updates: u64,
    pub passed_pfs_updates: u64,
    pub passed_outside_footprint: u64,
    pub footprint_pages: u64,
    pub footprint_units: u64,
    pub frame_extents_read: u64,
    pub unmarked_extents_read: u64,
    pub frame_pages_read: u64,
    pub frame_pages_identified: u64,
    pub frame_pages_unchanged: u64,
    pub frame_pages_unproven: Vec<u32>,
    pub frame_pages_unproven_count: u64,
    pub records_before_first: u64,
    pub pages_before_first_checked: u64,
    pub checkpoint_min_recovery: Option<Lsn>,
}

impl WindowFacts {
    pub fn blocked_records(&self) -> u64 {
        self.blocked.values().map(|blocked| blocked.records).sum()
    }

    pub fn log_integrity(&self) -> LogIntegrity {
        if self.scan.blocks == 0 {
            LogIntegrity::NotRead
        } else if self.scan.blocks_without_checksum > 0 {
            LogIntegrity::Structure
        } else {
            LogIntegrity::Checksums
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogIntegrity {
    NotRead,
    Checksums,
    Structure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofKind {
    Idle,
    OutsideTheFootprint,
    Replayed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Proof {
    pub kind: ProofKind,
    pub window: WindowFacts,
    pub structural_pages_unprotected: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caveat {
    LogBlocksUnprotected,
    NoLogStreamChecksum,
    StructureUnprotected { pages: u32 },
    OpenTransactions { count: u64 },
}

impl Proof {
    pub fn caveats(&self) -> Vec<Caveat> {
        let mut caveats = Vec::new();
        if self.window.scan.blocks_without_checksum > 0 {
            caveats.push(Caveat::LogBlocksUnprotected);
        }
        if self.window.scan.streams_without_checksum > 0 {
            caveats.push(Caveat::NoLogStreamChecksum);
        }
        if self.structural_pages_unprotected > 0 {
            caveats.push(Caveat::StructureUnprotected {
                pages: self.structural_pages_unprotected,
            });
        }
        if self.window.open_transaction_count > 0 {
            caveats.push(Caveat::OpenTransactions {
                count: self.window.open_transaction_count,
            });
        }
        caveats
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    NoHeader,
    UnknownSoftwareVersion { major: u8, minor: u8, build: u16 },
    FlaggedDamaged,
    Differential,
    LogRegionsIncomplete,
    LogNotRead(String),
    LogWindowLimit { what: &'static str },
    UncopiedExtents { count: usize },
    FramesNotShownGenuine { count: u64, pages: Vec<u32> },
    PageHeaderNotRead(String),
    Records,
    BusyWindowWithoutChecksums,
    BeforeWindowNotConfirmed { min_recovery: Option<Lsn> },
    PagesOlderThanRecordsBeforeWindow { count: u64, pages: Vec<u32> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Refusal {
    pub reason: Reason,
    pub window: Option<WindowFacts>,
    pub structural_pages_unprotected: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Proven(Proof),
    Refused(Refusal),
}

impl Verdict {
    pub fn is_proven(&self) -> bool {
        matches!(self, Verdict::Proven(_))
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.reason {
            Reason::NoHeader => f.write_str(
                "the backup carries no header this reader understands, so the window of its transaction log cannot be checked (the log was not read)",
            )?,
            Reason::UnknownSoftwareVersion { major, minor, build } => write!(
                f,
                "the backup was made by SQL Server {major}.{minor} (build {build}); the check of the transaction log was verified on SQL Server 2014 (12), 2019 (15), 2022 (16) and 2025 (17) only (the log was not read)"
            )?,
            Reason::FlaggedDamaged => f.write_str(
                "the server flagged the backup as made from a damaged database (the log was not read)",
            )?,
            Reason::Differential => f.write_str(
                "this is a differential backup, not a full one (the log was not read)",
            )?,
            Reason::LogRegionsIncomplete => f.write_str(
                "the backup holds more transaction log streams than the reader keeps (the log was not read)",
            )?,
            Reason::LogNotRead(why) => write!(f, "the transaction log of the backup could not be read: {why}")?,
            Reason::LogWindowLimit { what } => write!(
                f,
                "the window of the transaction log of the backup is larger than the direct reader scans ({what})"
            )?,
            Reason::UncopiedExtents { count } => write!(
                f,
                "the backup does not hold {count} extents that are allocated, so it cannot be shown to hold what a restore would produce"
            )?,
            Reason::FramesNotShownGenuine { count, pages } => {
                write!(
                    f,
                    "{count} pages that the conversion read from extents the backup copied a second time while it ran cannot be placed by its transaction log: the log has no record of the page with the sequence number that the page carries, or the page carries the number of a change that the log does not show (a copy of an extent shifted to another place and sealed again looks like a real one; the first pages:"
                )?;
                for page in pages.iter().take(NAMED_PAGES) {
                    write!(f, " {page}")?;
                }
                f.write_str(")")?;
            }
            Reason::PageHeaderNotRead(why) => write!(
                f,
                "the header of a page that the conversion read from an extent the backup copied a second time could not be read again to be compared with the transaction log: {why}"
            )?,
            Reason::BusyWindowWithoutChecksums => f.write_str(
                "the transaction log of the backup carries no block checksum (the database was set to PAGE_VERIFY NONE), and it holds records beyond the three checkpoint records; without checksums a damaged block could hide a record, so such a log is accepted only when it holds nothing else",
            )?,
            Reason::Records => f.write_str("the backup was written to while it ran")?,
            Reason::BeforeWindowNotConfirmed { min_recovery } => {
                f.write_str("the first block of the transaction log holds records before FirstLSN, and the checkpoint of the backup does not show that a restore begins at FirstLSN (")?;
                match min_recovery {
                    Some(lsn) => write!(f, "its log_minRecoveryLsn is {lsn}")?,
                    None => f.write_str("no END_CKPT of the window carries one")?,
                }
                f.write_str(")")?;
            }
            Reason::PagesOlderThanRecordsBeforeWindow { count, pages } => {
                write!(
                    f,
                    "{count} pages that the conversion read carry a sequence number older than a record of the transaction log before FirstLSN that changed them (the first pages:"
                )?;
                for page in pages.iter().take(NAMED_PAGES) {
                    write!(f, " {page}")?;
                }
                f.write_str(")")?;
            }
        }
        let Some(window) = &self.window else {
            if self.structural_pages_unprotected > 0 {
                write!(
                    f,
                    "; {}",
                    structure_caveat_text(self.structural_pages_unprotected)
                )?;
            }
            return Ok(());
        };
        write!(
            f,
            "; the log window ({} records in {} blocks, {} bytes) was read",
            window.scan.records, window.scan.blocks, window.scan.bytes
        )?;
        if matches!(self.reason, Reason::Records) {
            f.write_str(", and")?;
            let mut first = true;
            for (blocker, blocked) in &window.blocked {
                write!(
                    f,
                    "{} {} records {}",
                    if first { "" } else { "," },
                    blocked.records,
                    blocker
                )?;
                first = false;
            }
            write!(
                f,
                " cannot be shown to leave alone what the reader read (the first at {}; the records are",
                window
                    .blocked
                    .values()
                    .map(|blocked| blocked.first)
                    .min()
                    .unwrap_or_default()
            )?;
            let mut kinds: Vec<_> = window.blocked_kinds.iter().collect();
            kinds.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (index, ((operation, context), count)) in
                kinds.iter().take(LISTED_KINDS).enumerate()
            {
                write!(
                    f,
                    "{} {} {} in {}",
                    if index == 0 { "" } else { "," },
                    count,
                    operation.name(),
                    context.name()
                )?;
            }
            if kinds.len() > LISTED_KINDS {
                f.write_str(", and others")?;
            }
            f.write_str(")")?;
        }
        if window.open_transaction_count > 0 {
            write!(
                f,
                "; {} transactions were still open at its end",
                window.open_transaction_count
            )?;
        }
        if self.structural_pages_unprotected > 0 {
            write!(
                f,
                "; {}",
                structure_caveat_text(self.structural_pages_unprotected)
            )?;
        }
        Ok(())
    }
}

pub fn structure_caveat_text(pages: u32) -> String {
    format!(
        "{pages} structural pages of the backup (the file header and the allocation maps) carry no checksum (the database used PAGE_VERIFY NONE), so a damaged byte in them would go unnoticed"
    )
}

#[derive(Debug, Clone, Copy)]
pub struct LogInput<'a> {
    pub header: Option<&'a BackupHeader>,
    pub regions: &'a [LogRegion],
    pub regions_complete: bool,
}

struct Rules<'a> {
    footprint: &'a Footprint,
    facts: WindowFacts,
    open: HashSet<TransactionId>,
    overflowed: bool,
    sequence: Vec<Operation>,
    idle_possible: bool,
    frames: BTreeMap<(u16, u32), Frame>,
    before_first_lsn: bool,
    first: Lsn,
    checkpoint: Lsn,
    last: Lsn,
    replayed: bool,
    first_is_begin_ckpt: bool,
    before_pages: BTreeMap<(u16, u32), Lsn>,
    before_live: HashMap<TransactionId, BlockedAt>,
}

#[derive(Debug, Clone, Copy)]
struct BlockedAt {
    lsn: Lsn,
    operation: Operation,
    context: Context,
    page: Option<u32>,
}

impl BlockedAt {
    fn of(record: &Record<'_>) -> BlockedAt {
        BlockedAt {
            lsn: record.lsn,
            operation: record.operation,
            context: record.context,
            page: record.page.map(|page| page.page),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Frame {
    header: Lsn,
    named: bool,
    identified: bool,
}

impl<'a> Rules<'a> {
    fn new(
        footprint: &'a Footprint,
        frames: BTreeMap<(u16, u32), Frame>,
        before_first_lsn: bool,
        (first, checkpoint, last): (Lsn, Lsn, Lsn),
        replayed: bool,
    ) -> Rules<'a> {
        Rules {
            footprint,
            facts: WindowFacts {
                footprint_pages: footprint.page_count(),
                footprint_units: footprint.unit_count() as u64,
                ..WindowFacts::default()
            },
            open: HashSet::new(),
            overflowed: false,
            sequence: Vec::new(),
            idle_possible: true,
            frames,
            before_first_lsn,
            first,
            checkpoint,
            last,
            replayed,
            first_is_begin_ckpt: false,
            before_pages: BTreeMap::new(),
            before_live: HashMap::new(),
        }
    }

    fn block(&mut self, blocker: Blocker, record: &Record<'_>) {
        self.block_at(blocker, BlockedAt::of(record));
    }

    fn block_at(&mut self, blocker: Blocker, at: BlockedAt) {
        *self
            .facts
            .blocked_kinds
            .entry((at.operation, at.context))
            .or_insert(0) += 1;
        self.facts
            .blocked
            .entry(blocker)
            .and_modify(|blocked| {
                blocked.records += 1;
                if at.lsn < blocked.first {
                    blocked.first = at.lsn;
                    blocked.first_page = at.page;
                }
            })
            .or_insert(Blocked {
                records: 1,
                first: at.lsn,
                first_page: at.page,
            });
    }

    fn name_frame(&mut self, record: &Record<'_>) {
        if let Some(page) = record.page
            && let Some(frame) = self.frames.get_mut(&(page.file, page.page))
        {
            frame.named = true;
            frame.identified |= record.lsn == frame.header;
            if self.replayed {
                if let Some(detail) = page.detail {
                    frame.identified |= detail.previous_page_lsn == frame.header;
                }
                frame.identified |= record.operation == Operation::FormatPage
                    && (record.lsn > frame.header || frame.header > self.last);
            }
        }
    }

    fn before_window(&mut self, record: &Record<'_>) {
        use Operation::{
            AbortXact, BeginCkpt, BeginXact, CommitXact, EndCkpt, LockXact, PrepXact, XactCkpt,
        };
        self.facts.records_before_first += 1;
        let transaction = record.transaction;
        match record.operation {
            CommitXact | AbortXact => {
                self.before_live.remove(&transaction);
            }
            _ if !transaction.is_none() && !self.before_live.contains_key(&transaction) => {
                if self.before_live.len() >= MAX_OPEN_TRANSACTIONS {
                    self.overflowed = true;
                } else {
                    self.before_live.insert(transaction, BlockedAt::of(record));
                }
            }
            _ => {}
        }
        match record.page {
            Some(page) if !self.footprint.holds_file(page.file) => {
                self.block(Blocker::OtherFile, record);
            }
            Some(page) => {
                self.name_frame(record);
                if self.footprint.read_page_in(page.file, page.page) {
                    let latest = self
                        .before_pages
                        .entry((page.file, page.page))
                        .or_insert(record.lsn);
                    *latest = (*latest).max(record.lsn);
                }
            }
            None => match record.operation {
                BeginCkpt | XactCkpt | EndCkpt | BeginXact | CommitXact | AbortXact | PrepXact
                | LockXact => {}
                operation => self.block(Blocker::UndecodedOperation(operation), record),
            },
        }
    }

    fn finish_before_window(&mut self) {
        let mut live: Vec<BlockedAt> = self.before_live.drain().map(|(_, at)| at).collect();
        live.sort_unstable_by_key(|at| at.lsn);
        for at in live {
            self.block_at(Blocker::TransactionBeforeWindow, at);
        }
    }

    fn record(&mut self, record: &Record<'_>) {
        use Operation::{
            AbortXact, BeginCkpt, BeginXact, ClearGamBits, CommitXact, CountDelta, EndCkpt,
            LockXact, MigrateLocks, PrepXact, SetBits, XactCkpt,
        };
        if self.before_first_lsn && record.lsn < self.first {
            self.before_window(record);
            return;
        }
        let operation = record.operation;
        if record.lsn == self.first {
            self.first_is_begin_ckpt = operation == BeginCkpt;
        }
        if record.lsn >= self.first
            && let Some(lsn) = end_checkpoint_min_recovery(record)
            && (self.facts.checkpoint_min_recovery.is_none()
                || self.replayed && lsn == self.checkpoint)
        {
            self.facts.checkpoint_min_recovery = Some(lsn);
        }
        self.before_live.remove(&record.transaction);
        if self.replayed {
            self.name_frame(record);
        }
        *self.facts.operations.entry(operation).or_insert(0) += 1;
        if record.context == Context::CtrAborted {
            self.idle_possible = false;
        }
        if self.idle_possible {
            self.sequence.push(operation);
            if self.sequence.len() > 3 {
                self.idle_possible = false;
                self.sequence = Vec::new();
            }
        }
        let transaction = record.transaction;
        match operation {
            BeginXact => {
                if self.open.len() >= MAX_OPEN_TRANSACTIONS {
                    self.overflowed = true;
                } else {
                    self.open.insert(transaction);
                }
            }
            CommitXact | AbortXact => {
                if !self.open.remove(&transaction) && !transaction.is_none() {
                    self.block(Blocker::TransactionBeforeWindow, record);
                    return;
                }
            }
            _ => {
                if !transaction.is_none() && !self.open.contains(&transaction) && !self.overflowed {
                    self.block(Blocker::TransactionBeforeWindow, record);
                    return;
                }
            }
        }
        if let Some(page) = record.page
            && !self.footprint.holds_file(page.file)
        {
            self.block(Blocker::OtherFile, record);
            return;
        }
        self.name_frame(record);
        match operation {
            BeginCkpt | XactCkpt | EndCkpt | BeginXact | CommitXact | AbortXact | PrepXact
            | LockXact => {
                self.facts.passed_bookkeeping += 1;
                return;
            }
            CountDelta => {
                match counter_action(record) {
                    Some((action, _)) => {
                        *self.facts.counter_updates.entry(action).or_insert(0) += 1;
                        self.facts.passed_counter_updates += 1;
                    }
                    None => self.block(Blocker::UnknownCounterUpdate, record),
                }
                return;
            }
            SetBits | ClearGamBits if record.context == Context::DiffMap => {
                self.facts.passed_differential_map += 1;
                return;
            }
            _ => {}
        }
        let Some(page) = record.page else {
            self.block(Blocker::UndecodedOperation(operation), record);
            return;
        };
        let footprint = self.footprint;
        if let Some(effect) = pfs_effect(record)
            && !page
                .detail
                .is_some_and(|detail| footprint.used_unit(detail.allocation_unit_word))
        {
            match effect {
                PfsEffect::Allocation { low, high }
                    if footprint.read_pages_in(page.file, low, high) =>
                {
                    self.block(Blocker::ReadPage, record);
                }
                PfsEffect::Allocation { .. } | PfsEffect::Other => {
                    self.facts.passed_pfs_updates += 1;
                }
            }
            return;
        }
        if footprint.read_page_in(page.file, page.page) {
            self.block(Blocker::ReadPage, record);
        } else if page
            .detail
            .is_some_and(|detail| footprint.used_unit(detail.allocation_unit_word))
        {
            self.block(Blocker::UsedUnit, record);
        } else if operation == MigrateLocks || page.detail.is_some() {
            self.facts.passed_outside_footprint += 1;
        } else {
            self.block(Blocker::UndecodedOperation(operation), record);
        }
    }

    fn idle(&self) -> bool {
        self.idle_possible
            && self.sequence
                == [
                    Operation::BeginCkpt,
                    Operation::XactCkpt,
                    Operation::EndCkpt,
                ]
    }
}

pub type PageLsns<'a> = dyn FnMut(PagePtr) -> Result<Option<Lsn>, String> + 'a;

fn no_page_headers(_: PagePtr) -> Result<Option<Lsn>, String> {
    Err("no source of page headers was given to the check".to_owned())
}

pub fn check<R: Read + Seek>(log: &mut R, input: &LogInput<'_>, footprint: &Footprint) -> Verdict {
    check_with_limits(log, input, footprint, Limits::DEFAULT)
}

pub fn check_with_limits<R: Read + Seek>(
    log: &mut R,
    input: &LogInput<'_>,
    footprint: &Footprint,
    limits: Limits,
) -> Verdict {
    check_pages_with_limits(log, input, footprint, limits, &mut no_page_headers)
}

pub fn check_pages<R: Read + Seek>(
    log: &mut R,
    input: &LogInput<'_>,
    footprint: &Footprint,
    header_of: &mut PageLsns<'_>,
) -> Verdict {
    check_pages_with_limits(log, input, footprint, Limits::DEFAULT, header_of)
}

pub fn check_map<R: Read + Seek, L: Read + Seek>(
    map: &mut PageMap<R>,
    read_set: &ReadSet,
    log: &mut L,
    input: &LogInput<'_>,
) -> Verdict {
    let footprint = Footprint::of_map(read_set, map);
    check_pages(log, input, &footprint, &mut |at: PagePtr| {
        let mut bytes = [0_u8; 8192];
        match map.read_page_in(at.file, at.page, &mut bytes) {
            Ok(Some(_)) => page_lsn(&bytes)
                .map(Some)
                .ok_or_else(|| "the page is cut off".to_owned()),
            Ok(None) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    })
}

fn show_page(at: PagePtr) -> String {
    if at.file == FIRST_FILE {
        at.page.to_string()
    } else {
        format!("{}:{}", at.file, at.page)
    }
}

fn frame_headers(
    footprint: &Footprint,
    header_of: &mut PageLsns<'_>,
) -> Result<BTreeMap<(u16, u32), Frame>, Reason> {
    if footprint.frame_pages().nth(MAX_FRAME_PAGES).is_some() {
        return Err(Reason::PageHeaderNotRead(format!(
            "the conversion read more than {MAX_FRAME_PAGES} pages from extents the backup copied a second time, more than the check reads the headers of"
        )));
    }
    let mut frames = BTreeMap::new();
    for at in footprint.frame_pages() {
        let page = show_page(at);
        match header_of(at) {
            Ok(Some(header)) => {
                frames.insert(
                    (at.file, at.page),
                    Frame {
                        header,
                        named: false,
                        identified: false,
                    },
                );
            }
            Ok(None) => {
                return Err(Reason::PageHeaderNotRead(format!(
                    "page {page} is not in the backup"
                )));
            }
            Err(why) => {
                return Err(Reason::PageHeaderNotRead(format!("page {page}: {why}")));
            }
        }
    }
    Ok(frames)
}

#[derive(Debug, Default)]
struct FrameVerdict {
    identified: u64,
    unchanged: u64,
    unproven: Vec<u32>,
    unproven_count: u64,
}

fn judge_frames(frames: &BTreeMap<(u16, u32), Frame>, start: Lsn) -> FrameVerdict {
    let mut verdict = FrameVerdict::default();
    for ((_, page), frame) in frames {
        let shown = if frame.named {
            frame.identified
        } else {
            frame.header < start
        };
        if !shown {
            verdict.unproven_count += 1;
            if verdict.unproven.len() < LISTED_PAGES {
                verdict.unproven.push(*page);
            }
        } else if frame.named {
            verdict.identified += 1;
        } else {
            verdict.unchanged += 1;
        }
    }
    verdict
}

pub fn check_pages_with_limits<R: Read + Seek>(
    log: &mut R,
    input: &LogInput<'_>,
    footprint: &Footprint,
    limits: Limits,
    header_of: &mut PageLsns<'_>,
) -> Verdict {
    check_pages_with_rules(log, input, footprint, limits, WindowRules::BASE, header_of)
}

pub fn check_pages_with_rules<R: Read + Seek>(
    log: &mut R,
    input: &LogInput<'_>,
    footprint: &Footprint,
    limits: Limits,
    window_rules: WindowRules,
    header_of: &mut PageLsns<'_>,
) -> Verdict {
    let structure = footprint.structural_pages_unprotected();
    let refuse = |reason: Reason| {
        Verdict::Refused(Refusal {
            reason,
            window: None,
            structural_pages_unprotected: structure,
        })
    };
    let Some(header) = input.header else {
        return refuse(Reason::NoHeader);
    };
    if !KNOWN_MAJOR_VERSIONS.contains(&header.software.major) {
        return refuse(Reason::UnknownSoftwareVersion {
            major: header.software.major,
            minor: header.software.minor,
            build: header.software.build,
        });
    }
    if header.is_damaged() {
        return refuse(Reason::FlaggedDamaged);
    }
    if header.is_differential() {
        return refuse(Reason::Differential);
    }
    if !input.regions_complete {
        return refuse(Reason::LogRegionsIncomplete);
    }
    if footprint.uncopied > 0 && !window_rules.replayed {
        return refuse(Reason::UncopiedExtents {
            count: footprint.uncopied,
        });
    }
    let frames = match frame_headers(footprint, header_of) {
        Ok(frames) => frames,
        Err(reason) => return refuse(reason),
    };
    let mut rules = Rules::new(
        footprint,
        frames,
        window_rules.before_first_lsn,
        (header.first_lsn, header.checkpoint_lsn, header.last_lsn),
        window_rules.replayed,
    );
    let end = if window_rules.end_at_file_end {
        End::AtLastLsnOrFileEnd
    } else {
        End::AtLastLsn
    };
    let scanned = bak_logscan::scan_window(
        log,
        input.regions,
        header.first_lsn,
        header.last_lsn,
        limits,
        end,
        |record| rules.record(record),
    );
    let summary = match scanned {
        Ok(summary) => summary,
        Err(bak_logscan::Error::Limit(what)) => return refuse(Reason::LogWindowLimit { what }),
        Err(error) => return refuse(Reason::LogNotRead(error.to_string())),
    };
    rules.finish_before_window();
    let idle = rules.idle();
    let start = summary
        .first_block
        .map_or(header.first_lsn, |(vlf, block)| Lsn {
            vlf,
            block,
            slot: 1,
        })
        .min(header.first_lsn);
    let frame_verdict = judge_frames(&rules.frames, start);
    let mut facts = rules.facts;
    facts.first = header.first_lsn;
    facts.last = header.last_lsn;
    facts.scan = summary;
    facts.open_transaction_count = rules.open.len() as u64;
    let mut open: Vec<TransactionId> = rules.open.iter().copied().collect();
    open.sort_unstable();
    open.truncate(LISTED_OPEN_TRANSACTIONS);
    facts.open_transactions = open;
    facts.frame_extents_read = footprint.frame_extents.len() as u64;
    facts.unmarked_extents_read = footprint.unmarked as u64;
    facts.frame_pages_read = rules.frames.len() as u64;
    facts.frame_pages_identified = frame_verdict.identified;
    facts.frame_pages_unchanged = frame_verdict.unchanged;
    facts.frame_pages_unproven = frame_verdict.unproven.clone();
    facts.frame_pages_unproven_count = frame_verdict.unproven_count;
    let refused = |reason: Reason, facts: WindowFacts| {
        Verdict::Refused(Refusal {
            reason,
            window: Some(facts),
            structural_pages_unprotected: structure,
        })
    };
    if rules.overflowed {
        return refused(
            Reason::LogNotRead(
                "more transactions were open at once than the gate keeps track of".to_owned(),
            ),
            facts,
        );
    }
    let before_first = facts.records_before_first > 0;
    let before_confirmed = if window_rules.replayed {
        facts
            .checkpoint_min_recovery
            .is_some_and(|min_recovery| min_recovery >= header.first_lsn)
    } else {
        rules.first_is_begin_ckpt
            && header.checkpoint_lsn == header.first_lsn
            && facts.checkpoint_min_recovery == Some(header.first_lsn)
    };
    if before_first && !before_confirmed {
        let min_recovery = facts.checkpoint_min_recovery;
        return refused(Reason::BeforeWindowNotConfirmed { min_recovery }, facts);
    }
    if !facts.blocked.is_empty() && !window_rules.replayed {
        return refused(Reason::Records, facts);
    }
    if !rules.before_pages.is_empty() {
        let mut older = Vec::new();
        let mut older_count = 0_u64;
        for (&(file, number), lsn) in &rules.before_pages {
            let at = PagePtr { page: number, file };
            let page = show_page(at);
            match header_of(at) {
                Ok(Some(header)) if header >= *lsn => {}
                Ok(Some(_)) => {
                    older_count += 1;
                    if older.len() < LISTED_PAGES {
                        older.push(number);
                    }
                }
                Ok(None) => {
                    return refused(
                        Reason::PageHeaderNotRead(format!("page {page} is not in the backup")),
                        facts,
                    );
                }
                Err(why) => {
                    return refused(
                        Reason::PageHeaderNotRead(format!("page {page}: {why}")),
                        facts,
                    );
                }
            }
        }
        facts.pages_before_first_checked = rules.before_pages.len() as u64;
        if older_count > 0 {
            return refused(
                Reason::PagesOlderThanRecordsBeforeWindow {
                    count: older_count,
                    pages: older,
                },
                facts,
            );
        }
    }
    if frame_verdict.unproven_count > 0 {
        return refused(
            Reason::FramesNotShownGenuine {
                count: frame_verdict.unproven_count,
                pages: frame_verdict.unproven,
            },
            facts,
        );
    }
    let proven = |kind: ProofKind, facts: WindowFacts| {
        Verdict::Proven(Proof {
            kind,
            window: facts,
            structural_pages_unprotected: structure,
        })
    };
    if idle {
        return proven(ProofKind::Idle, facts);
    }
    if facts.scan.blocks_without_checksum > 0 {
        return refused(Reason::BusyWindowWithoutChecksums, facts);
    }
    if window_rules.replayed {
        return proven(ProofKind::Replayed, facts);
    }
    proven(ProofKind::OutsideTheFootprint, facts)
}

pub fn consistency_gate() -> impl FnOnce(&GateFacts<'_>) -> Result<(), GateRefusal> {
    |facts| {
        let footprint = Footprint::of_facts(facts.read_set, facts.map);
        let input = LogInput {
            header: facts.backup.header.as_ref(),
            regions: &facts.backup.log_regions,
            regions_complete: facts.backup.log_regions_complete,
        };
        let mut container = facts.container.borrow_mut();
        let mut log: &mut dyn crate::bak_direct::ReadSeek = &mut *container;
        match check_pages(&mut log, &input, &footprint, &mut |page| {
            (facts.page_lsn)(page)
        }) {
            Verdict::Proven(proof) => {
                facts.outcome.record(proof);
                Ok(())
            }
            Verdict::Refused(refusal) => Err(GateRefusal {
                reason: refusal.to_string(),
            }),
        }
    }
}
