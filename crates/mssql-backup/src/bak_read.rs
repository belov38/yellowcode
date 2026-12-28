use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{Read, Seek},
    ops::RangeInclusive,
};

use crate::{
    bak_bytes::{u8_at, u16_at, u32_at},
    bak_checksum::{Integrity, PAGE_SIZE, page_integrity},
    bak_pagemap::{self, PageMap, PageOrigin},
};

pub type PageBytes = [u8; PAGE_SIZE];

pub const MAX_READ_SET_RANGES: usize = 1 << 16;
pub const MAX_READ_SET_BITMAP_PAGES: u32 = 1 << 29;
pub const MAX_READ_SET_IDS: usize = 1 << 16;
const PFS_CACHE: usize = 16;
const TORN_PAGE_PROTECTION: &str = "a page with torn-page protection (TORN_PAGE_DETECTION moves bits of the page into its header and this reader does not undo that)";
const PFS_INTERVAL: u32 = 8_088;
pub const TYPE_DATA: u8 = 1;
pub const TYPE_INDEX: u8 = 2;
pub const TYPE_TEXT_MIX: u8 = 3;
pub const TYPE_TEXT_TREE: u8 = 4;
pub const TYPE_GAM: u8 = 8;
pub const TYPE_SGAM: u8 = 9;
pub const TYPE_IAM: u8 = 10;
pub const TYPE_PFS: u8 = 11;
pub const TYPE_BOOT: u8 = 13;
pub const TYPE_DCM: u8 = 16;
pub const TYPE_BCM: u8 = 17;

pub const TYPE_BULK: u8 = 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("page map: {0}")]
    PageMap(#[from] bak_pagemap::Error),
    #[error(
        "page {page} fails its checksum or torn-page check; that check was verified on pages of SQL Server 2014, 2019, 2022 and 2025 only, \
         so on another version a good page may fail it: use --server to let SQL Server read the backup"
    )]
    Corrupt { page: u32 },
    #[error("page {page} says it is page {header_file}:{header_page}")]
    WrongId {
        page: u32,
        header_page: u32,
        header_file: u16,
    },
    #[error("page {page} has type {found}, but only types {expected:?} are expected there")]
    WrongType {
        page: u32,
        found: u8,
        expected: &'static [u8],
    },
    #[error("unsupported: {0}")]
    Unsupported(&'static str),
    #[error("unsupported compression: {0}")]
    Compression(&'static str),
    #[error("unsupported type {type_name} of column {column}")]
    UnsupportedType { column: String, type_name: String },
    #[error("inconsistent database: {0}")]
    Inconsistent(&'static str),
    #[error("column {column}: {what}")]
    BadValue { column: String, what: &'static str },
    #[error("column {column} is not read: {what}")]
    UnsupportedColumn { column: String, what: &'static str },
    #[error("column {column}: {what}")]
    UnsupportedValue { column: String, what: &'static str },
    #[error("page {page} is malformed: {what}")]
    Malformed { page: u32, what: &'static str },
    #[error("the leaf pages of a clustered index are not one chain (page {page}): {what}")]
    LeafChain { page: u32, what: String },
    #[error("the figures of page {page} are not consistent: {what}")]
    PageAccounting { page: u32, what: &'static str },
    #[error(
        "record {slot} of page {page} is a large-object record of type {record_type}, which is not read"
    )]
    UnsupportedLobRecord {
        page: u32,
        slot: u16,
        record_type: u16,
    },
    #[error("limit exceeded: {0}")]
    Limit(&'static str),
    #[error("writing a large value to its sink failed: {0}")]
    Sink(#[source] std::io::Error),
    #[error("table {schema}.{name} is not in the database")]
    NotFound { schema: String, name: String },
}

pub const FIRST_FILE: u16 = 1;

pub trait PageSource {
    fn read_page(
        &mut self,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error>;
    fn is_allocated(&mut self, page: u32) -> Result<bool, bak_pagemap::Error>;
    fn file_pages(&self) -> u64;
    fn read_page_in(
        &mut self,
        file: u16,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        if file == FIRST_FILE {
            self.read_page(page, out)
        } else {
            out.fill(0);
            Ok(None)
        }
    }
    fn is_allocated_in(&mut self, file: u16, page: u32) -> Result<bool, bak_pagemap::Error> {
        if file == FIRST_FILE {
            self.is_allocated(page)
        } else {
            Ok(false)
        }
    }
    fn file_pages_in(&self, file: u16) -> u64 {
        if file == FIRST_FILE {
            self.file_pages()
        } else {
            0
        }
    }
}

impl<S: PageSource + ?Sized> PageSource for &mut S {
    fn read_page(
        &mut self,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        (**self).read_page(page, out)
    }

    fn is_allocated(&mut self, page: u32) -> Result<bool, bak_pagemap::Error> {
        (**self).is_allocated(page)
    }

    fn file_pages(&self) -> u64 {
        (**self).file_pages()
    }

    fn read_page_in(
        &mut self,
        file: u16,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        (**self).read_page_in(file, page, out)
    }

    fn is_allocated_in(&mut self, file: u16, page: u32) -> Result<bool, bak_pagemap::Error> {
        (**self).is_allocated_in(file, page)
    }

    fn file_pages_in(&self, file: u16) -> u64 {
        (**self).file_pages_in(file)
    }
}

impl<R: Read + Seek> PageSource for PageMap<R> {
    fn read_page(
        &mut self,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        PageMap::read_page(self, page, out)
    }

    fn is_allocated(&mut self, page: u32) -> Result<bool, bak_pagemap::Error> {
        PageMap::is_allocated(self, page)
    }

    fn file_pages(&self) -> u64 {
        PageMap::file_pages(self)
    }

    fn read_page_in(
        &mut self,
        file: u16,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        PageMap::read_page_in(self, file, page, out)
    }

    fn is_allocated_in(&mut self, file: u16, page: u32) -> Result<bool, bak_pagemap::Error> {
        PageMap::is_allocated_in(self, file, page)
    }

    fn file_pages_in(&self, file: u16) -> u64 {
        PageMap::file_pages_in(self, file)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IntegrityReport {
    pub checksum_verified: u64,
    pub torn_page_verified: u64,
    pub unprotected: u64,
}

impl IntegrityReport {
    pub fn verified(&self) -> u64 {
        self.checksum_verified
            .saturating_add(self.torn_page_verified)
    }

    pub fn pages(&self) -> u64 {
        self.verified().saturating_add(self.unprotected)
    }

    pub fn all_protected(&self) -> bool {
        self.unprotected == 0
    }
}

impl fmt::Display for IntegrityReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} pages used: {} verified by checksum, {} unprotected (nothing to verify)",
            self.pages(),
            self.checksum_verified,
            self.unprotected
        )
    }
}

#[derive(Debug, Clone)]
enum PageRuns {
    Runs(BTreeMap<u32, u32>),
    Bits { words: Vec<u64>, count: u64 },
}

impl Default for PageRuns {
    fn default() -> Self {
        PageRuns::Runs(BTreeMap::new())
    }
}

fn bit_of(page: u32) -> (usize, u64) {
    let word = usize::try_from(page / 64).unwrap_or(usize::MAX);
    (word, 1_u64 << (page % 64))
}

impl PageRuns {
    fn contains(&self, page: u32) -> bool {
        match self {
            PageRuns::Runs(runs) => runs
                .range(..=page)
                .next_back()
                .is_some_and(|(_, &end)| end >= page),
            PageRuns::Bits { words, .. } => {
                let (word, bit) = bit_of(page);
                words.get(word).is_some_and(|value| value & bit != 0)
            }
        }
    }

    fn count(&self) -> u64 {
        match self {
            PageRuns::Runs(runs) => runs
                .iter()
                .map(|(&start, &end)| u64::from(end - start) + 1)
                .sum(),
            PageRuns::Bits { count, .. } => *count,
        }
    }

    fn ranges(&self) -> Box<dyn Iterator<Item = RangeInclusive<u32>> + '_> {
        match self {
            PageRuns::Runs(runs) => Box::new(runs.iter().map(|(&start, &end)| start..=end)),
            PageRuns::Bits { words, .. } => Box::new(BitRuns {
                words,
                next: 0,
                end: u64::try_from(words.len())
                    .unwrap_or(u64::MAX)
                    .saturating_mul(64),
            }),
        }
    }

    fn insert(&mut self, page: u32) -> Result<bool, Error> {
        if self.contains(page) {
            return Ok(false);
        }
        let runs = match self {
            PageRuns::Bits { words, count } => {
                if page >= MAX_READ_SET_BITMAP_PAGES {
                    return Err(Error::Limit(
                        "a page beyond what the bitmap of the read set holds",
                    ));
                }
                let (word, bit) = bit_of(page);
                if words.len() <= word {
                    words.resize(word + 1, 0);
                }
                if let Some(value) = words.get_mut(word) {
                    *value |= bit;
                }
                *count += 1;
                return Ok(true);
            }
            PageRuns::Runs(runs) => runs,
        };
        let touches_before = runs
            .range(..page)
            .next_back()
            .map(|(&start, &end)| (start, end))
            .filter(|&(_, end)| end.checked_add(1) == Some(page));
        let next = page.checked_add(1).filter(|next| runs.contains_key(next));
        match (touches_before, next) {
            (Some((start, _)), Some(next)) => {
                let end = runs.remove(&next).unwrap_or(next);
                runs.insert(start, end);
            }
            (Some((start, _)), None) => {
                runs.insert(start, page);
            }
            (None, Some(next)) => {
                let end = runs.remove(&next).unwrap_or(next);
                runs.insert(page, end);
            }
            (None, None) => {
                if runs.len() >= MAX_READ_SET_RANGES {
                    self.make_bits()?;
                    return self.insert(page);
                }
                runs.insert(page, page);
            }
        }
        Ok(true)
    }

    fn make_bits(&mut self) -> Result<(), Error> {
        let PageRuns::Runs(runs) = self else {
            return Ok(());
        };
        let highest = runs.values().next_back().copied().unwrap_or(0);
        if highest >= MAX_READ_SET_BITMAP_PAGES {
            return Err(Error::Limit(
                "a page beyond what the bitmap of the read set holds",
            ));
        }
        let mut words = vec![0_u64; usize::try_from(highest / 64 + 1).unwrap_or(0)];
        let mut count = 0_u64;
        for (&start, &end) in runs.iter() {
            for page in start..=end {
                let (word, bit) = bit_of(page);
                if let Some(value) = words.get_mut(word) {
                    *value |= bit;
                }
            }
            count += u64::from(end - start) + 1;
        }
        *self = PageRuns::Bits { words, count };
        Ok(())
    }
}

struct BitRuns<'a> {
    words: &'a [u64],
    next: u64,
    end: u64,
}

impl BitRuns<'_> {
    fn is_set(&self, bit: u64) -> bool {
        let word = usize::try_from(bit / 64).unwrap_or(usize::MAX);
        self.words
            .get(word)
            .is_some_and(|value| value & (1_u64 << (bit % 64)) != 0)
    }

    fn seek(&self, from: u64, set: bool) -> u64 {
        let mut bit = from;
        while bit < self.end {
            let word = usize::try_from(bit / 64).unwrap_or(usize::MAX);
            let value = self.words.get(word).copied().unwrap_or(0);
            let value = if set { value } else { !value };
            let masked = value & (u64::MAX << (bit % 64));
            if masked != 0 {
                return (bit / 64 * 64 + u64::from(masked.trailing_zeros())).min(self.end);
            }
            bit = (bit / 64 + 1) * 64;
        }
        self.end
    }
}

impl Iterator for BitRuns<'_> {
    type Item = RangeInclusive<u32>;

    fn next(&mut self) -> Option<Self::Item> {
        let start = self.seek(self.next, true);
        if start >= self.end || !self.is_set(start) {
            self.next = self.end;
            return None;
        }
        let stop = self.seek(start, false);
        self.next = stop;
        Some(u32::try_from(start).ok()?..=u32::try_from(stop - 1).ok()?)
    }
}

#[derive(Debug, Default, Clone)]
struct FileRuns {
    pages: PageRuns,
    region2: PageRuns,
    unprotected: PageRuns,
}

#[derive(Debug, Default, Clone)]
pub struct ReadSet {
    files: BTreeMap<u16, FileRuns>,
    allocation_units: BTreeSet<i64>,
    objects: BTreeSet<i32>,
}

impl ReadSet {
    pub fn new() -> ReadSet {
        ReadSet::default()
    }

    fn file(&self, file: u16) -> Option<&FileRuns> {
        self.files.get(&file)
    }

    pub fn insert_page(&mut self, page: u32, from_region2: bool) -> Result<bool, Error> {
        self.insert_page_in(FIRST_FILE, page, from_region2)
    }

    pub fn insert_page_in(
        &mut self,
        file: u16,
        page: u32,
        from_region2: bool,
    ) -> Result<bool, Error> {
        let runs = self.files.entry(file).or_default();
        if from_region2 {
            runs.region2.insert(page)?;
        }
        runs.pages.insert(page)
    }

    pub fn mark_unprotected(&mut self, page: u32) -> Result<(), Error> {
        self.mark_unprotected_in(FIRST_FILE, page)
    }

    pub fn mark_unprotected_in(&mut self, file: u16, page: u32) -> Result<(), Error> {
        self.files
            .entry(file)
            .or_default()
            .unprotected
            .insert(page)
            .map(|_| ())
    }

    pub fn insert_allocation_unit(&mut self, auid: i64) -> Result<bool, Error> {
        if !self.allocation_units.contains(&auid) && self.allocation_units.len() >= MAX_READ_SET_IDS
        {
            return Err(Error::Limit("allocation units in the read set"));
        }
        Ok(self.allocation_units.insert(auid))
    }

    pub fn insert_object(&mut self, object_id: i32) -> Result<bool, Error> {
        if !self.objects.contains(&object_id) && self.objects.len() >= MAX_READ_SET_IDS {
            return Err(Error::Limit("objects in the read set"));
        }
        Ok(self.objects.insert(object_id))
    }

    pub fn contains_page(&self, page: u32) -> bool {
        self.contains_page_in(FIRST_FILE, page)
    }

    pub fn contains_page_in(&self, file: u16, page: u32) -> bool {
        self.file(file)
            .is_some_and(|runs| runs.pages.contains(page))
    }

    pub fn contains_region2_page(&self, page: u32) -> bool {
        self.contains_region2_page_in(FIRST_FILE, page)
    }

    pub fn contains_region2_page_in(&self, file: u16, page: u32) -> bool {
        self.file(file)
            .is_some_and(|runs| runs.region2.contains(page))
    }

    pub fn contains_unprotected_page(&self, page: u32) -> bool {
        self.file(FIRST_FILE)
            .is_some_and(|runs| runs.unprotected.contains(page))
    }

    pub fn page_count(&self) -> u64 {
        self.files.values().map(|runs| runs.pages.count()).sum()
    }

    pub fn files(&self) -> impl Iterator<Item = u16> + '_ {
        self.files.keys().copied()
    }

    pub fn page_ranges(&self) -> impl Iterator<Item = RangeInclusive<u32>> + '_ {
        self.page_ranges_in(FIRST_FILE)
    }

    pub fn page_ranges_in(&self, file: u16) -> impl Iterator<Item = RangeInclusive<u32>> + '_ {
        self.file(file)
            .into_iter()
            .flat_map(|runs| runs.pages.ranges())
    }

    pub fn region2_page_ranges(&self) -> impl Iterator<Item = RangeInclusive<u32>> + '_ {
        self.region2_page_ranges_in(FIRST_FILE)
    }

    pub fn region2_page_ranges_in(
        &self,
        file: u16,
    ) -> impl Iterator<Item = RangeInclusive<u32>> + '_ {
        self.file(file)
            .into_iter()
            .flat_map(|runs| runs.region2.ranges())
    }

    pub fn unprotected_page_ranges(&self) -> impl Iterator<Item = RangeInclusive<u32>> + '_ {
        self.unprotected_page_ranges_in(FIRST_FILE)
    }

    pub fn unprotected_page_ranges_in(
        &self,
        file: u16,
    ) -> impl Iterator<Item = RangeInclusive<u32>> + '_ {
        self.file(file)
            .into_iter()
            .flat_map(|runs| runs.unprotected.ranges())
    }

    pub fn allocation_units(&self) -> &BTreeSet<i64> {
        &self.allocation_units
    }

    pub fn objects(&self) -> &BTreeSet<i32> {
        &self.objects
    }
}

fn pfs_page_of(page: u32) -> u32 {
    let base = page / PFS_INTERVAL * PFS_INTERVAL;
    if base == 0 { 1 } else { base }
}

fn check_header(
    file_asked: u16,
    page: u32,
    bytes: &PageBytes,
    expected_types: &'static [u8],
) -> Result<(), Error> {
    let bytes = bytes.as_slice();
    let (Some(version), Some(kind), Some(id), Some(file)) = (
        u8_at(bytes, 0),
        u8_at(bytes, 1),
        u32_at(bytes, 32),
        u16_at(bytes, 36),
    ) else {
        return Err(Error::Malformed {
            page,
            what: "truncated page header",
        });
    };
    if version != 1 {
        return Err(Error::Malformed {
            page,
            what: "the page is not formatted (its header version is not 1)",
        });
    }
    if id != page || file != file_asked {
        return Err(Error::WrongId {
            page,
            header_page: id,
            header_file: file,
        });
    }
    if !expected_types.is_empty() && !expected_types.contains(&kind) {
        return Err(Error::WrongType {
            page,
            found: kind,
            expected: expected_types,
        });
    }
    Ok(())
}

pub struct PageReader<S: PageSource> {
    source: S,
    report: IntegrityReport,
    read_set: ReadSet,
    pfs_verified: Vec<(u16, u32)>,
}

impl<S: PageSource> PageReader<S> {
    pub fn new(source: S) -> PageReader<S> {
        PageReader {
            source,
            report: IntegrityReport::default(),
            read_set: ReadSet::new(),
            pfs_verified: Vec::new(),
        }
    }

    pub fn read(
        &mut self,
        page: u32,
        expected_types: &'static [u8],
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, Error> {
        self.read_in(FIRST_FILE, page, expected_types, out)
    }

    pub fn read_in(
        &mut self,
        file: u16,
        page: u32,
        expected_types: &'static [u8],
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, Error> {
        let Some(origin) = self.source.read_page_in(file, page, out)? else {
            return Ok(None);
        };
        let integrity = page_integrity(out);
        if integrity.is_corrupt() {
            return Err(Error::Corrupt { page });
        }
        if matches!(integrity, Integrity::TornPage { .. }) {
            return Err(Error::Unsupported(TORN_PAGE_PROTECTION));
        }
        check_header(file, page, out, expected_types)?;
        let new = self
            .read_set
            .insert_page_in(file, page, origin == PageOrigin::Region2)?;
        match integrity {
            Integrity::Checksum { .. } if new => self.report.checksum_verified += 1,
            Integrity::Unprotected if new => {
                self.report.unprotected += 1;
                self.read_set.mark_unprotected_in(file, page)?;
            }
            Integrity::Checksum { .. } | Integrity::Unprotected => {}
            Integrity::TornPage { .. } | Integrity::InvalidProtection { .. } => {
                return Err(Error::Corrupt { page });
            }
        }
        Ok(Some(origin))
    }

    pub fn is_allocated(&mut self, page: u32) -> Result<bool, Error> {
        self.is_allocated_in(FIRST_FILE, page)
    }

    pub fn is_allocated_in(&mut self, file: u16, page: u32) -> Result<bool, Error> {
        if u64::from(page) >= self.source.file_pages_in(file) {
            return Ok(false);
        }
        let pfs = (file, pfs_page_of(page));
        if !self.pfs_verified.contains(&pfs) {
            self.verify_pfs(pfs)?;
        }
        Ok(self.source.is_allocated_in(file, page)?)
    }

    fn verify_pfs(&mut self, (file, pfs): (u16, u32)) -> Result<(), Error> {
        let mut bytes = [0_u8; PAGE_SIZE];
        if self.read_in(file, pfs, &[TYPE_PFS], &mut bytes)?.is_none() {
            return Err(Error::Inconsistent("a PFS page is not in the backup"));
        }
        if self.pfs_verified.len() >= PFS_CACHE {
            self.pfs_verified.remove(0);
        }
        self.pfs_verified.push((file, pfs));
        Ok(())
    }

    pub fn file_pages(&self) -> u64 {
        self.source.file_pages()
    }

    pub fn file_pages_in(&self, file: u16) -> u64 {
        self.source.file_pages_in(file)
    }

    pub fn integrity(&self) -> IntegrityReport {
        self.report
    }

    pub fn read_set(&self) -> &ReadSet {
        &self.read_set
    }

    pub fn note_allocation_unit(&mut self, auid: i64) -> Result<(), Error> {
        self.read_set.insert_allocation_unit(auid).map(|_| ())
    }

    pub fn note_object(&mut self, object_id: i32) -> Result<(), Error> {
        self.read_set.insert_object(object_id).map(|_| ())
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    pub fn into_parts(self) -> (S, IntegrityReport, ReadSet) {
        (self.source, self.report, self.read_set)
    }
}
