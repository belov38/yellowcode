// Derived from bcdb 0.2.1, src/BcDb.Core/PageFile.cs and src/BcDb.Core/Mtf.cs. Copyright (c) 2026 Stefan Maron, MIT License; see crates/mssql-backup/LICENSE-BCDB-MIT.
use std::{
    collections::BTreeSet,
    io::{self, Read, Seek, SeekFrom},
};

use crate::{
    bak_checksum::{Integrity, page_integrity},
    media::{self, DataRegion, HeaderChecks},
    records::FixedVarRecord,
};

const PAGE_SIZE: usize = 8192;
const PAGE_BYTES: u64 = 8192;
const PAGES_PER_EXTENT: u64 = 8;
const INTERVAL_EXTENTS: u64 = 63_904;
const INTERVAL_PAGES: u64 = INTERVAL_EXTENTS * PAGES_PER_EXTENT;
const PFS_INTERVAL: u64 = 8_088;
const PFS_EXTENT_STEP: u64 = PFS_INTERVAL / PAGES_PER_EXTENT;
const PFS_ALLOCATED: u8 = 0x40;

const HEADER_SIZE: usize = 96;
const BITMAP_RECORD: usize = 7_992;
const BITMAP_BYTES: usize = BITMAP_RECORD - 4;
const INTERVAL_WORDS: usize = 999;
const PFS_RECORD: usize = 4 + PFS_INTERVAL as usize;

const TYPE_FILE_HEADER: u8 = 15;
const TYPE_GAM: u8 = 8;
const TYPE_SGAM: u8 = 9;
const TYPE_DCM: u8 = 16;
const TYPE_PFS: u8 = 11;
const TYPE_ML_MAP: u8 = 17;
const TYPE_FILLER: u8 = 0x65;
const KNOWN_PAGE_TYPES: [u8; 16] = [1, 2, 3, 4, 8, 9, 10, 11, 13, 14, 15, 16, 17, 18, 19, 20];

const HEAD_BYTES: usize = 40;
const FRAME_BLOCKS: u64 = PAGES_PER_EXTENT;
const FRAME_BYTES: usize = PAGE_SIZE * 8;
const MAX_TAIL_BLOCKS: u64 = 1_024;
const VERIFIED_SLOTS: usize = 256;
const PFS_CACHE: usize = 4;
const COMPRESSED_MAGIC: &[u8; 8] = crate::bak_compressed::MAGIC;
const PAGE_NUMBERS: u64 = 1 << 32;
const MAX_INTERVALS: u64 = 4_208;
const MAX_ABSENT: usize = 1 << 20;
const VOTE_MARGIN: u64 = 1_024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("page map I/O: {0}")]
    Io(#[from] io::Error),
    #[error("unsupported backup layout: {0}")]
    Unsupported(&'static str),
    #[error("unsupported page protection: {0}")]
    TornPage(&'static str),
    #[error("unsupported layout of the data files: {0}")]
    DataFiles(&'static str),
    #[error("inconsistent backup: {0}")]
    Inconsistent(&'static str),
    #[error("page map limit exceeded: {0}")]
    Limit(&'static str),
    #[error("page {page} ({what}) fails its integrity check")]
    Corrupt { page: u32, what: &'static str },
    #[error(
        "region 2 frame for extent {extent} of file {file} rests on its page headers alone (no lead extent, no differential map bit)"
    )]
    UnprovenFrame { file: u16, extent: u32 },
    #[error("extent {extent} of file {file} is allocated but neither data region holds it")]
    UncopiedExtent { file: u16, extent: u32 },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpenOptions {
    pub accept_unmarked_frames: bool,
    pub accept_uncopied_extents: bool,
}

impl OpenOptions {
    #[must_use]
    pub fn accepting_unmarked_frames(mut self) -> OpenOptions {
        self.accept_unmarked_frames = true;
        self
    }

    #[must_use]
    pub fn accepting_uncopied_extents(mut self) -> OpenOptions {
        self.accept_uncopied_extents = true;
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageChecks {
    pub verified: u32,
    pub unprotected: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_pages: u64,
    pub max_regions: usize,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        max_pages: 1 << 29,
        max_regions: 64,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Limits::DEFAULT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageOrigin {
    Region1,
    Region2,
}

fn from_media(error: media::Error) -> Error {
    if error.is_missing_data_stream() {
        return Error::Unsupported(
            "the backup holds no data copy (a transaction log backup, or a backup of nothing)",
        );
    }
    if error.is_truncation() {
        return Error::Inconsistent("the backup file is truncated: it ends inside its structure");
    }
    match error {
        media::Error::Io(error) => Error::Io(error),
        media::Error::Checksum(_) => Error::Inconsistent("a backup header checksum does not match"),
        media::Error::Invalid(_) => {
            Error::Inconsistent("the backup media framing is invalid (not a backup, or damaged)")
        }
        media::Error::Unsupported(reason) => Error::Unsupported(unsupported_media(&reason)),
        media::Error::ResourceLimit(_) => Error::Limit("backup media regions"),
    }
}

fn unsupported_media(reason: &str) -> &'static str {
    if reason.starts_with("unknown descriptor") {
        "the backup holds a block of a kind this reader does not know (the backup of a database with a memory-optimized filegroup has one)"
    } else if reason.starts_with("encrypted or compressed stream") {
        "a stream of the backup is encrypted or compressed"
    } else if reason.starts_with("incomplete or multi-volume") {
        "the backup is incomplete, or one volume of several"
    } else {
        "the backup media is not understood (an unknown stream prefix, or a kind of media this reader does not know)"
    }
}

fn short() -> Error {
    Error::Inconsistent("a page is shorter than its structure")
}

fn le_u16(bytes: &[u8], at: usize) -> Result<u16, Error> {
    let end = at.checked_add(2).ok_or_else(short)?;
    let pair: [u8; 2] = bytes
        .get(at..end)
        .and_then(|part| part.try_into().ok())
        .ok_or_else(short)?;
    Ok(u16::from_le_bytes(pair))
}

fn le_u32(bytes: &[u8], at: usize) -> Result<u32, Error> {
    let end = at.checked_add(4).ok_or_else(short)?;
    let quad: [u8; 4] = bytes
        .get(at..end)
        .and_then(|part| part.try_into().ok())
        .ok_or_else(short)?;
    Ok(u32::from_le_bytes(quad))
}

#[derive(Debug, Clone, Copy)]
struct Head {
    version: u8,
    kind: u8,
    page_id: u32,
    file_id: u16,
}

fn head(bytes: &[u8]) -> Result<Head, Error> {
    Ok(Head {
        version: *bytes.first().ok_or_else(short)?,
        kind: *bytes.get(1).ok_or_else(short)?,
        page_id: le_u32(bytes, 32)?,
        file_id: le_u16(bytes, 36)?,
    })
}

fn is_filler(bytes: &[u8]) -> bool {
    bytes.first() == Some(&1) && bytes.get(1) == Some(&TYPE_FILLER)
}

fn expect_page(
    bytes: &[u8],
    file: u16,
    id: u64,
    kind: Option<u8>,
    what: &'static str,
) -> Result<(), Error> {
    let found = head(bytes)?;
    let good = found.version == 1
        && found.file_id == file
        && u64::from(found.page_id) == id
        && kind.is_none_or(|k| found.kind == k);
    if good {
        Ok(())
    } else {
        Err(Error::Inconsistent(what))
    }
}

fn torn_page_refusal(what: &str) -> Error {
    macro_rules! torn {
        ($page:literal) => {
            Error::TornPage(concat!(
                "the ",
                $page,
                " carries torn-page protection (TORN_PAGE_DETECTION): its header holds bits of its content that this reader cannot put back (the database may use CHECKSUM now: a page keeps the protection it was written with until it is written again)"
            ))
        };
    }
    match what {
        "file header" => torn!("file header page"),
        "GAM" => torn!("GAM page"),
        "SGAM" => torn!("SGAM page"),
        "DCM" => torn!("DCM page"),
        "final GAM" => torn!("final GAM page of region 2"),
        "final DCM" => torn!("final DCM page of region 2"),
        "PFS" => torn!("PFS page"),
        _ => torn!("page"),
    }
}

fn check_integrity(
    page: &[u8],
    number: u64,
    what: &'static str,
    checks: &mut PageChecks,
) -> Result<(), Error> {
    let page: &[u8; PAGE_SIZE] = page.try_into().map_err(|_| short())?;
    let verdict = page_integrity(page);
    if matches!(verdict, Integrity::TornPage { .. }) {
        return Err(torn_page_refusal(what));
    }
    if verdict.is_corrupt() {
        let page = u32::try_from(number).map_err(|_| Error::Limit("pages in the file"))?;
        return Err(Error::Corrupt { page, what });
    }
    if verdict.is_verified() {
        checks.verified += 1;
    } else {
        checks.unprotected += 1;
    }
    Ok(())
}

fn extent_bitmap(page: &[u8]) -> Result<&[u8], Error> {
    if le_u16(page, 22)? != 2 {
        return Err(Error::Inconsistent(
            "an allocation page does not have two records",
        ));
    }
    let at = usize::from(le_u16(page, PAGE_SIZE - 4)?);
    let length = usize::from(le_u16(page, at.checked_add(2).ok_or_else(short)?)?);
    let end = at.checked_add(length).ok_or_else(short)?;
    if at < HEADER_SIZE || length != BITMAP_RECORD || end > PAGE_SIZE - 4 {
        return Err(Error::Inconsistent(
            "an allocation page's bitmap record is not where or what it should be",
        ));
    }
    page.get(at + 4..end).ok_or_else(short)
}

fn pfs_bytes(page: &[u8]) -> Result<&[u8], Error> {
    if le_u16(page, 22)? != 1 {
        return Err(Error::Inconsistent("a PFS page does not have one record"));
    }
    let at = usize::from(le_u16(page, PAGE_SIZE - 2)?);
    let length = usize::from(le_u16(page, at.checked_add(2).ok_or_else(short)?)?);
    let end = at.checked_add(length).ok_or_else(short)?;
    if at < HEADER_SIZE || length != PFS_RECORD || end > PAGE_SIZE - 2 {
        return Err(Error::Inconsistent(
            "a PFS page's record is not where or what it should be",
        ));
    }
    page.get(at + 4..end).ok_or_else(short)
}

fn file_header_size(page: &[u8]) -> Result<u32, Error> {
    file_size_of_record(page.get(HEADER_SIZE..PAGE_SIZE - 2).ok_or_else(short)?)
}

pub(crate) fn file_size_of_record(record: &[u8]) -> Result<u32, Error> {
    let record = FixedVarRecord::parse(record)
        .map_err(|_| Error::Inconsistent("the file header record cannot be parsed"))?;
    let size = record
        .variables
        .get(4)
        .map(|column| column.data)
        .filter(|data| data.len() == 4)
        .ok_or(Error::Inconsistent(
            "the file header record has no size column where every known layout puts it",
        ))?;
    le_u32(size, 0)
}

fn bit(bits: &[u8], index: u64) -> bool {
    usize::try_from(index / 8)
        .ok()
        .and_then(|byte| bits.get(byte))
        .is_some_and(|byte| byte & (1 << (index % 8)) != 0)
}

#[derive(Debug, Clone, Copy)]
struct Region {
    offset: u64,
    blocks: u64,
    file: u16,
}

impl Region {
    fn block_offset(&self, block: u64) -> Result<u64, Error> {
        if block >= self.blocks {
            return Err(Error::Inconsistent(
                "a block lies beyond the end of its data region",
            ));
        }
        block
            .checked_mul(PAGE_BYTES)
            .and_then(|bytes| self.offset.checked_add(bytes))
            .ok_or(Error::Inconsistent("a block offset overflows"))
    }
}

impl From<&DataRegion> for Region {
    fn from(region: &DataRegion) -> Self {
        Region {
            offset: region.offset,
            blocks: region.pages,
            file: FIRST_FILE,
        }
    }
}

fn read_at<R: Read + Seek>(reader: &mut R, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
    reader.seek(SeekFrom::Start(offset))?;
    reader.read_exact(buf)?;
    Ok(())
}

fn read_block<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    block: u64,
    buf: &mut [u8],
) -> Result<(), Error> {
    read_at(reader, region.block_offset(block)?, buf)
}

fn read_head<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    block: u64,
) -> Result<[u8; HEAD_BYTES], Error> {
    let mut bytes = [0; HEAD_BYTES];
    read_block(reader, region, block, &mut bytes)?;
    Ok(bytes)
}

fn block_is_filler<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    block: u64,
) -> Result<bool, Error> {
    let mut bytes = [0; 2];
    read_block(reader, region, block, &mut bytes)?;
    Ok(is_filler(&bytes))
}

fn names_page(found: &Head, file: u16) -> bool {
    found.file_id == file
        && match (found.version, found.kind) {
            (1, kind) => kind != TYPE_FILLER,
            (0, 0) => found.page_id != 0,
            _ => false,
        }
}

fn lead_matches(bytes: &[u8], file: u16, first_page: u64) -> bool {
    head(bytes)
        .is_ok_and(|found| names_page(&found, file) && u64::from(found.page_id) == first_page)
}

const LEAD_MISMATCH: Error = Error::Inconsistent("an extent does not lead with its own first page");

const MISPLACED_ALLOCATION_PAGE: Error = Error::Inconsistent(
    "the first page of an extent is an allocation page that cannot sit where its page id says",
);

fn allocation_page_fits(found: &Head) -> bool {
    let id = u64::from(found.page_id);
    match found.kind {
        TYPE_PFS => id != 0 && id.is_multiple_of(PFS_INTERVAL),
        TYPE_GAM => id != 0 && id.is_multiple_of(INTERVAL_PAGES),
        TYPE_SGAM | TYPE_DCM | TYPE_ML_MAP => false,
        _ => true,
    }
}

pub const FIRST_FILE: u16 = 1;

const NOT_FIRST_FILE: Error = Error::DataFiles(
    "the backup starts with the pages of a data file other than file 1 (a backup of a file or filegroup, not of the whole database)",
);

const FILES_OUT_OF_ORDER: Error = Error::DataFiles(
    "the data files of the backup do not follow one another by ascending file id, each from its own file header page",
);

pub const MAX_DATA_FILES: usize = 1_024;

fn page_of_another_file(found: &Head, file: u16) -> bool {
    found.version == 1
        && KNOWN_PAGE_TYPES.contains(&found.kind)
        && found.file_id != 0
        && found.file_id != file
}

fn frame_of_another_file<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    frame: u64,
    first: &Head,
) -> Result<bool, Error> {
    if !page_of_another_file(first, region.file) {
        return Ok(false);
    }
    let mut confirmed = false;
    for slot in 1..FRAME_BLOCKS {
        let block = frame * FRAME_BLOCKS + slot;
        if block >= region.blocks {
            break;
        }
        let sibling = head(&read_head(reader, region, block)?)?;
        if names_page(&sibling, region.file) {
            return Ok(false);
        }
        confirmed |=
            page_of_another_file(&sibling, region.file) && sibling.file_id == first.file_id;
    }
    if confirmed {
        return Ok(true);
    }
    let mut page = [0_u8; PAGE_SIZE];
    read_block(reader, region, frame * FRAME_BLOCKS, &mut page)?;
    Ok(page_integrity(&page).is_verified())
}

const FRAME_PAGE: &str = "page of a frame of region 2";

const FRAME_DISAGREES: Error =
    Error::Inconsistent("the first page of an extent disagrees with the other pages of its frame");

fn check_frame<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    frame: u64,
) -> Result<Option<FailedPage>, Error> {
    let mut first = [0_u8; PAGE_SIZE];
    read_block(reader, region, frame * FRAME_BLOCKS, &mut first)?;
    let lead = head(&first)?;
    let torn = page_integrity(&first).is_corrupt().then_some(FailedPage {
        file: region.file,
        page: lead.page_id,
        what: "first page of an extent of region 1",
    });
    let named = u64::from(lead.page_id) / PAGES_PER_EXTENT;
    let mut for_the_lead = 0_u32;
    let mut for_others: Vec<(u64, u32)> = Vec::new();
    for slot in 1..FRAME_BLOCKS {
        let other = head(&read_head(reader, region, frame * FRAME_BLOCKS + slot)?)?;
        if !names_page(&other, region.file) || u64::from(other.page_id) % PAGES_PER_EXTENT != slot {
            continue;
        }
        if torn.is_some() {
            let mut page = [0_u8; PAGE_SIZE];
            read_block(reader, region, frame * FRAME_BLOCKS + slot, &mut page)?;
            if page_integrity(&page).is_corrupt() {
                continue;
            }
        }
        let extent = u64::from(other.page_id) / PAGES_PER_EXTENT;
        if extent == named {
            for_the_lead += 1;
        } else if let Some((_, votes)) = for_others.iter_mut().find(|(e, _)| *e == extent) {
            *votes += 1;
        } else {
            for_others.push((extent, 1));
        }
    }
    if for_the_lead == 0 {
        if let Some(torn) = torn {
            return Err(torn.refusal());
        }
        if for_others.iter().any(|(_, votes)| *votes >= 2) {
            return Err(FRAME_DISAGREES);
        }
    }
    Ok(torn)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FailedPage {
    file: u16,
    page: u32,
    what: &'static str,
}

impl FailedPage {
    fn refusal(self) -> Error {
        Error::Corrupt {
            page: self.page,
            what: self.what,
        }
    }
}

fn check_padding<R: Read + Seek>(reader: &mut R, region: Region, from: u64) -> Result<(), Error> {
    let rest = region.blocks.saturating_sub(from);
    if rest > MAX_TAIL_BLOCKS {
        return Err(Error::Inconsistent(
            "the data region holds more blocks than the allocation maps account for",
        ));
    }
    for block in from..region.blocks {
        if !block_is_filler(reader, region, block)? {
            return Err(Error::Inconsistent(
                "the data region holds blocks that no allocation map accounts for",
            ));
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Interval {
    base: u64,
    present: Box<[u64]>,
    ranks: Box<[u32]>,
}

impl Interval {
    fn new(base: u64, present: Vec<u64>) -> Interval {
        let mut ranks = Vec::with_capacity(present.len());
        let mut seen = 0_u32;
        for word in &present {
            ranks.push(seen);
            seen += word.count_ones();
        }
        Interval {
            base,
            present: present.into_boxed_slice(),
            ranks: ranks.into_boxed_slice(),
        }
    }

    fn rank(&self, extent: u64) -> Option<u64> {
        let word = usize::try_from(extent / 64).ok()?;
        let bits = *self.present.get(word)?;
        if bits & (1_u64 << (extent % 64)) == 0 {
            return None;
        }
        let below = bits & ((1_u64 << (extent % 64)) - 1);
        Some(u64::from(*self.ranks.get(word)?) + u64::from(below.count_ones()))
    }

    fn neighbours(&self, extent: u64) -> (Option<u64>, Option<u64>) {
        let word = usize::try_from(extent / 64).unwrap_or(usize::MAX);
        let shift = extent % 64;
        let below_mask = (1_u64 << shift) - 1;
        let above_mask = u64::MAX
            .checked_shl(u32::try_from(shift + 1).unwrap_or(64))
            .unwrap_or(0);
        let below = self
            .present
            .iter()
            .enumerate()
            .take(word.saturating_add(1))
            .rev()
            .find_map(|(index, bits)| {
                let bits = if index == word {
                    bits & below_mask
                } else {
                    *bits
                };
                (bits != 0).then(|| index as u64 * 64 + 63 - u64::from(bits.leading_zeros()))
            });
        let above = self
            .present
            .iter()
            .enumerate()
            .skip(word)
            .find_map(|(index, bits)| {
                let bits = if index == word {
                    bits & above_mask
                } else {
                    *bits
                };
                (bits != 0).then(|| index as u64 * 64 + u64::from(bits.trailing_zeros()))
            });
        (below, above)
    }

    fn block_of(&self, extent: u64) -> Option<u64> {
        self.base
            .checked_add(self.rank(extent)?.checked_mul(PAGES_PER_EXTENT)?)
    }

    fn index_bytes(&self) -> usize {
        self.present.len() * size_of::<u64>() + self.ranks.len() * size_of::<u32>()
    }
}

fn nth_set(bits: &[u64], n: u64) -> Option<u64> {
    let mut left = n;
    for (index, word) in bits.iter().enumerate() {
        let count = u64::from(word.count_ones());
        if left < count {
            let mut rest = *word;
            for _ in 0..left {
                rest &= rest.wrapping_sub(1);
            }
            return Some(index as u64 * 64 + u64::from(rest.trailing_zeros()));
        }
        left -= count;
    }
    None
}

fn count_set(bits: &[u64]) -> u64 {
    bits.iter().map(|word| u64::from(word.count_ones())).sum()
}

fn word_bit(bits: &[u64], index: u64) -> bool {
    usize::try_from(index / 64)
        .ok()
        .and_then(|word| bits.get(word))
        .is_some_and(|word| word & (1_u64 << (index % 64)) != 0)
}

fn set_word_bit(bits: &mut [u64], index: u64, on: bool) {
    let word = usize::try_from(index / 64)
        .ok()
        .and_then(|word| bits.get_mut(word));
    if let Some(word) = word {
        if on {
            *word |= 1_u64 << (index % 64);
        } else {
            *word &= !(1_u64 << (index % 64));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lead {
    Filler,
    Page(u64),
    OtherFile { file: u16, header: bool },
}

impl Lead {
    fn ends_file(self, file: u16) -> Result<bool, Error> {
        match self {
            Lead::Filler => Ok(true),
            Lead::Page(_) => Ok(false),
            Lead::OtherFile { file: other, .. } if other > file => Ok(true),
            Lead::OtherFile { .. } => Err(FILES_OUT_OF_ORDER),
        }
    }
}

fn lead_of<R: Read + Seek>(reader: &mut R, region: Region, frame: u64) -> Result<Lead, Error> {
    let bytes = read_head(reader, region, frame * FRAME_BLOCKS)?;
    if is_filler(&bytes) {
        return Ok(Lead::Filler);
    }
    let found = head(&bytes)?;
    if names_page(&found, region.file) && u64::from(found.page_id).is_multiple_of(PAGES_PER_EXTENT)
    {
        if !allocation_page_fits(&found) {
            return Err(MISPLACED_ALLOCATION_PAGE);
        }
        Ok(Lead::Page(u64::from(found.page_id)))
    } else if frame_of_another_file(reader, region, frame, &found)? {
        Ok(Lead::OtherFile {
            file: found.file_id,
            header: found.page_id == 0 && found.kind == TYPE_FILE_HEADER,
        })
    } else {
        Err(LEAD_MISMATCH)
    }
}

fn frame_extent<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    frame: u64,
    first_page: u64,
) -> Result<u64, Error> {
    match lead_of(reader, region, frame)? {
        Lead::Page(id) => {
            let extent = id.checked_sub(first_page).ok_or(LEAD_MISMATCH)? / PAGES_PER_EXTENT;
            if extent < INTERVAL_EXTENTS {
                Ok(extent)
            } else {
                Err(LEAD_MISMATCH)
            }
        }
        Lead::Filler | Lead::OtherFile { .. } => Err(LEAD_MISMATCH),
    }
}

fn interval_end<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    from: u64,
    total: u64,
    boundary: u64,
) -> Result<u64, Error> {
    let (mut low, mut high) = (from, total);
    while low < high {
        let middle = low + (high - low) / 2;
        let lead = lead_of(reader, region, middle)?;
        let beyond = match lead {
            Lead::Page(id) => id >= boundary,
            Lead::Filler | Lead::OtherFile { .. } => lead.ends_file(region.file)?,
        };
        if beyond {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(low)
}

struct Absent {
    extent: u64,
    allocated: bool,
    after_last: bool,
}

struct Placed {
    present: Vec<u64>,
    absent: Vec<Absent>,
}

fn skew<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    named: &Interval,
    from: u64,
    frame: u64,
    first_page: u64,
) -> Result<Option<u64>, Error> {
    let extent = frame_extent(reader, region, from + frame, first_page)?;
    Ok(named.rank(extent).and_then(|rank| rank.checked_sub(frame)))
}

fn without_skipped<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    named: &[u64],
    from: u64,
    frames: u64,
    first_page: u64,
) -> Result<Option<Vec<u64>>, Error> {
    let index = Interval::new(0, named.to_vec());
    let last = frames.checked_sub(1).ok_or(LEAD_MISMATCH)?;
    let Some(last_skew) = skew(reader, region, &index, from, last, first_page)? else {
        return Ok(None);
    };
    if skew(reader, region, &index, from, 0, first_page)? != Some(0) {
        return Ok(None);
    }
    let mut runs: Vec<(u64, u64)> = Vec::new();
    let mut pending = vec![(0_u64, 0_u64, last, last_skew)];
    while let Some((low, low_skew, high, high_skew)) = pending.pop() {
        if low_skew == high_skew {
            continue;
        }
        if high == low + 1 {
            runs.push((low + low_skew + 1, high_skew - low_skew));
            continue;
        }
        let middle = low + (high - low) / 2;
        let Some(middle_skew) = skew(reader, region, &index, from, middle, first_page)? else {
            return Ok(None);
        };
        if middle_skew < low_skew || middle_skew > high_skew {
            return Ok(None);
        }
        pending.push((middle, middle_skew, high, high_skew));
        pending.push((low, low_skew, middle, middle_skew));
    }
    runs.sort_unstable();
    let last_rank = last + last_skew;
    let mut present = named.to_vec();
    let (mut rank, mut next_run) = (0_u64, 0_usize);
    for (word_index, word) in named.iter().enumerate() {
        let mut rest = *word;
        while rest != 0 {
            let extent = word_index as u64 * 64 + u64::from(rest.trailing_zeros());
            rest &= rest.wrapping_sub(1);
            while runs
                .get(next_run)
                .is_some_and(|(start, len)| rank >= start + len)
            {
                next_run += 1;
            }
            let inside = runs.get(next_run).is_some_and(|(start, _)| rank >= *start);
            if inside || rank > last_rank {
                set_word_bit(&mut present, extent, false);
            }
            rank += 1;
        }
    }
    Ok(Some(present))
}

fn scan_extents<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    from: u64,
    frames: u64,
    first_page: u64,
) -> Result<Vec<u64>, Error> {
    let mut present = vec![0_u64; INTERVAL_WORDS];
    let mut previous: Option<u64> = None;
    for frame in 0..frames {
        let extent = frame_extent(reader, region, from + frame, first_page)?;
        if previous.is_some_and(|p| extent <= p) || (frame == 0 && extent != 0) {
            return Err(Error::Inconsistent(
                "the extents of the data region do not ascend from the lead extent of their interval",
            ));
        }
        previous = Some(extent);
        set_word_bit(&mut present, extent, true);
    }
    Ok(present)
}

fn place_extents<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    interval: u64,
    from: u64,
    frames: u64,
    named: Vec<u64>,
    maps: (&[u8], &[u8]),
) -> Result<Placed, Error> {
    let first_page = interval * INTERVAL_PAGES;
    let count = count_set(&named);
    let (Some(last_frame), Some(last_named)) = (frames.checked_sub(1), count.checked_sub(1)) else {
        return Err(LEAD_MISMATCH);
    };
    let as_named = frames == count
        && nth_set(&named, last_named)
            == Some(frame_extent(reader, region, from + last_frame, first_page)?);
    let present = if as_named {
        named.clone()
    } else if frames < count {
        match without_skipped(reader, region, &named, from, frames, first_page)? {
            Some(present) => present,
            None => scan_extents(reader, region, from, frames, first_page)?,
        }
    } else {
        scan_extents(reader, region, from, frames, first_page)?
    };
    let last = count_set(&present)
        .checked_sub(1)
        .and_then(|n| nth_set(&present, n))
        .ok_or(LEAD_MISMATCH)?;
    let (gam, sgam) = maps;
    let mut absent = Vec::new();
    for extent in 0..INTERVAL_EXTENTS {
        if !as_named && word_bit(&named, extent) && !word_bit(&present, extent) {
            absent.push(Absent {
                extent: interval * INTERVAL_EXTENTS + extent,
                allocated: !bit(gam, extent) || bit(sgam, extent),
                after_last: extent > last,
            });
        }
    }
    Ok(Placed { present, absent })
}

struct Walk1 {
    end_frame: u64,
    intervals: Vec<Interval>,
    checks: PageChecks,
    header_size: u32,
    derived_end: u64,
    absent: Vec<Absent>,
    highest: Vec<u64>,
    last_frames: Vec<u64>,
}

fn highest_allocated(gam: &[u8]) -> u64 {
    (0..INTERVAL_EXTENTS)
        .rev()
        .find(|extent| !bit(gam, *extent))
        .unwrap_or(0)
}

fn walk_region1<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    limits: &Limits,
) -> Result<Walk1, Error> {
    let file = region.file;
    let mut page = [0_u8; PAGE_SIZE];
    read_block(reader, region, 0, &mut page)?;
    if frame_of_another_file(reader, region, 0, &head(&page)?)? {
        return Err(if file == FIRST_FILE {
            NOT_FIRST_FILE
        } else {
            FILES_OUT_OF_ORDER
        });
    }
    let mut checks = PageChecks::default();
    check_integrity(&page, 0, "file header", &mut checks)?;
    expect_page(
        &page,
        file,
        0,
        Some(TYPE_FILE_HEADER),
        "block 0 of the data region is not the file header page",
    )?;
    let header_size = file_header_size(&page)?;
    if header_size == 0 || !u64::from(header_size).is_multiple_of(PAGES_PER_EXTENT) {
        return Err(Error::Inconsistent(
            "the file header records a size that is not a positive multiple of 8 pages",
        ));
    }
    if u64::from(header_size) > limits.max_pages {
        return Err(Error::Limit("pages in the file"));
    }
    if u64::from(header_size).div_ceil(INTERVAL_PAGES) > MAX_INTERVALS {
        return Err(Error::Limit("GAM intervals in the file"));
    }

    let mut walk = Walk1 {
        end_frame: 0,
        intervals: Vec::new(),
        checks,
        header_size,
        derived_end: 0,
        absent: Vec::new(),
        highest: Vec::new(),
        last_frames: Vec::new(),
    };
    let total = region.blocks / FRAME_BLOCKS;
    let mut cursor = 0_u64;
    let mut gam_page = [0_u8; PAGE_SIZE];
    let mut sgam_page = [0_u8; PAGE_SIZE];
    for interval in 0_u64.. {
        let first_page = interval * INTERVAL_PAGES;
        if interval > 0 {
            if cursor >= total || lead_of(reader, region, cursor)?.ends_file(file)? {
                break;
            }
            if first_page >= limits.max_pages.min(PAGE_NUMBERS) {
                return Err(Error::Limit("pages in the file"));
            }
            if interval >= MAX_INTERVALS {
                return Err(Error::Limit("GAM intervals in the file"));
            }
        }
        let block = cursor * FRAME_BLOCKS;
        let (gam_at, gam_id) = if interval == 0 {
            (2, 2)
        } else {
            (0, first_page)
        };
        read_block(reader, region, block + gam_at, &mut gam_page)?;
        check_integrity(&gam_page, gam_id, "GAM", &mut walk.checks)?;
        expect_page(
            &gam_page,
            file,
            gam_id,
            Some(TYPE_GAM),
            "the GAM page of an interval is not where the stream puts it",
        )?;
        read_block(reader, region, block + gam_at + 1, &mut sgam_page)?;
        check_integrity(&sgam_page, gam_id + 1, "SGAM", &mut walk.checks)?;
        expect_page(
            &sgam_page,
            file,
            gam_id + 1,
            Some(TYPE_SGAM),
            "the SGAM page of an interval is not where the stream puts it",
        )?;
        read_block(reader, region, block + 6, &mut page)?;
        check_integrity(&page, first_page + 6, "DCM", &mut walk.checks)?;
        expect_page(
            &page,
            file,
            first_page + 6,
            Some(TYPE_DCM),
            "the DCM page of an interval is not where the stream puts it",
        )?;
        let gam = extent_bitmap(&gam_page)?;
        let sgam = extent_bitmap(&sgam_page)?;
        if gam.len() != BITMAP_BYTES || sgam.len() != BITMAP_BYTES {
            return Err(Error::Inconsistent("an extent bitmap has the wrong size"));
        }

        let mut named = vec![0_u64; INTERVAL_WORDS];
        for extent in 0..INTERVAL_EXTENTS {
            let global = interval * INTERVAL_EXTENTS + extent;
            let wanted = extent == 0
                || !bit(gam, extent)
                || bit(sgam, extent)
                || global.is_multiple_of(PFS_EXTENT_STEP);
            if wanted {
                set_word_bit(&mut named, extent, true);
            }
        }

        let end = interval_end(reader, region, cursor, total, first_page + INTERVAL_PAGES)?;
        let placed = place_extents(
            reader,
            region,
            interval,
            cursor,
            end - cursor,
            named,
            (gam, sgam),
        )?;
        let last = count_set(&placed.present)
            .checked_sub(1)
            .and_then(|n| nth_set(&placed.present, n))
            .ok_or(LEAD_MISMATCH)?;
        walk.last_frames.push(end - 1);
        walk.derived_end = walk
            .derived_end
            .max(first_page + (last + 1) * PAGES_PER_EXTENT);
        if walk.absent.len().saturating_add(placed.absent.len()) > MAX_ABSENT {
            return Err(Error::Limit(
                "extents that the allocation maps name and that are absent from region 1",
            ));
        }
        walk.absent.extend(placed.absent);
        walk.highest.push(highest_allocated(gam));
        walk.intervals
            .push(Interval::new(cursor * FRAME_BLOCKS, placed.present));
        cursor = end;
    }

    let last_interval = (walk.intervals.len() as u64).saturating_sub(1);
    walk.absent.retain(|absent| {
        !(absent.extent / INTERVAL_EXTENTS == last_interval
            && absent.after_last
            && !absent.allocated)
    });
    walk.end_frame = cursor;
    let intervals_by_size = u64::from(header_size).div_ceil(INTERVAL_PAGES);
    if intervals_by_size > walk.intervals.len() as u64 {
        return Err(Error::Inconsistent(
            "the file size reaches into a GAM interval that the data region does not hold",
        ));
    }
    if walk.derived_end > limits.max_pages {
        return Err(Error::Limit("pages in the file"));
    }
    Ok(walk)
}

fn marked(file: u16, extent: u64, current: Option<(u16, u64)>, final_dcm: &[u8]) -> bool {
    let interval = extent / INTERVAL_EXTENTS;
    (file == FIRST_FILE && interval == 0 && extent <= 1)
        || extent == interval * INTERVAL_EXTENTS
        || (current == Some((file, interval))
            && bit(final_dcm, extent - interval * INTERVAL_EXTENTS))
}

struct VoteBounds<'a> {
    file: u16,
    vote_limit: u64,
    highest: &'a [u64],
}

#[derive(Default)]
struct Walk2 {
    frames: Vec<(u16, u32)>,
    unmarked: Vec<(u16, u32)>,
    final_gam: Vec<((u16, u64), Vec<u8>)>,
    checks: PageChecks,
    torn: Vec<FailedPage>,
}

fn walk_region2<R: Read + Seek>(
    reader: &mut R,
    region: Region,
    files: &[VoteBounds<'_>],
) -> Result<Walk2, Error> {
    let mut walk = Walk2::default();
    let mut frame = vec![0_u8; FRAME_BYTES];
    let mut block = 0_u64;
    let mut previous: Option<(u16, u64)> = None;
    let mut current: Option<(u16, u64)> = None;
    let mut final_dcm: Vec<u8> = Vec::new();
    let mut final_highest = 0_u64;
    while block + FRAME_BLOCKS <= region.blocks {
        read_block(reader, region, block, &mut frame)?;
        let mut candidates: Vec<((u16, u64), u32)> = Vec::with_capacity(8);
        let mut padding = true;
        let mut beyond = 0_u32;
        let mut torn = [false; 8];
        let mut torn_claim: Option<u32> = None;
        for (slot, torn) in torn.iter_mut().enumerate() {
            let page: &[u8; PAGE_SIZE] = frame
                .get(slot * PAGE_SIZE..(slot + 1) * PAGE_SIZE)
                .and_then(|bytes| bytes.try_into().ok())
                .ok_or_else(short)?;
            let bytes = page.get(..HEAD_BYTES).ok_or_else(short)?;
            padding &= is_filler(bytes);
            *torn = page_integrity(page).is_corrupt();
            let found = head(bytes)?;
            let identifies = match (found.version, found.kind) {
                (1, kind) => KNOWN_PAGE_TYPES.contains(&kind),
                (0, 0) => frame
                    .get(slot * PAGE_SIZE + HEADER_SIZE..(slot + 1) * PAGE_SIZE)
                    .is_some_and(|body| body.iter().all(|b| *b == 0)),
                _ => false,
            };
            let Some(bounds) = files.iter().find(|bounds| bounds.file == found.file_id) else {
                continue;
            };
            if !identifies
                || !names_page(&found, bounds.file)
                || u64::from(found.page_id) >= bounds.vote_limit
                || u64::from(found.page_id) % PAGES_PER_EXTENT != slot as u64
            {
                continue;
            }
            if *torn {
                torn_claim = torn_claim.or(Some(found.page_id));
                continue;
            }
            let extent = u64::from(found.page_id) / PAGES_PER_EXTENT;
            let interval = extent / INTERVAL_EXTENTS;
            let mut top = usize::try_from(interval)
                .ok()
                .and_then(|index| bounds.highest.get(index))
                .copied();
            if current == Some((bounds.file, interval)) {
                top = top.map(|region1| region1.max(final_highest));
            }
            if top.is_none_or(|top| extent % INTERVAL_EXTENTS > top.saturating_add(VOTE_MARGIN)) {
                beyond += 1;
                continue;
            }
            let key = (bounds.file, extent);
            match candidates.iter_mut().find(|(named, _)| *named == key) {
                Some((_, votes)) => *votes += 1,
                None => candidates.push((key, 1)),
            }
        }
        if candidates.is_empty() {
            if padding {
                break;
            }
            if let Some(page) = torn_claim {
                return Err(Error::Corrupt {
                    page,
                    what: FRAME_PAGE,
                });
            }
            if beyond > 0 {
                return Err(Error::Inconsistent(
                    "a region 2 frame names only extents far beyond the highest allocated one",
                ));
            }
            return Err(Error::Inconsistent(
                "a region 2 frame has no frame-aligned page id and is not padding",
            ));
        }
        let later: Vec<((u16, u64), u32)> = candidates
            .into_iter()
            .filter(|(key, _)| previous.is_none_or(|p| *key > p))
            .collect();
        let most = later.iter().map(|(_, votes)| *votes).max();
        let leaders: Vec<(u16, u64)> = later
            .iter()
            .filter(|(_, votes)| Some(*votes) == most)
            .map(|(key, _)| *key)
            .collect();
        let (file, extent) = match leaders.as_slice() {
            [] => {
                return Err(Error::Inconsistent(
                    "a region 2 frame fits no extent after the previous frame",
                ));
            }
            [only] => *only,
            several => {
                let mut allowed = several
                    .iter()
                    .copied()
                    .filter(|(file, extent)| marked(*file, *extent, current, &final_dcm));
                match (allowed.next(), allowed.next()) {
                    (Some(one), None) => one,
                    _ => {
                        return Err(Error::Inconsistent(
                            "a region 2 frame's page headers name more than one extent equally often and the final differential map does not decide",
                        ));
                    }
                }
            }
        };
        let interval = extent / INTERVAL_EXTENTS;
        if current != Some((file, interval)) {
            if extent != interval * INTERVAL_EXTENTS {
                return Err(Error::Inconsistent(
                    "a region 2 section does not start with the lead extent of its interval",
                ));
            }
            let dcm = frame.get(6 * PAGE_SIZE..7 * PAGE_SIZE).ok_or_else(short)?;
            check_integrity(
                dcm,
                interval * INTERVAL_PAGES + 6,
                "final DCM",
                &mut walk.checks,
            )?;
            expect_page(
                dcm,
                file,
                interval * INTERVAL_PAGES + 6,
                Some(TYPE_DCM),
                "the final DCM page of an interval is not where region 2 puts it",
            )?;
            final_dcm = extent_bitmap(dcm)?.to_vec();
            let gam_slot = if interval == 0 { 2 } else { 0 };
            let gam_id = if interval == 0 {
                2
            } else {
                interval * INTERVAL_PAGES
            };
            let gam = frame
                .get(gam_slot * PAGE_SIZE..(gam_slot + 1) * PAGE_SIZE)
                .ok_or_else(short)?;
            check_integrity(gam, gam_id, "final GAM", &mut walk.checks)?;
            expect_page(
                gam,
                file,
                gam_id,
                Some(TYPE_GAM),
                "the final GAM page of an interval is not where region 2 puts it",
            )?;
            let final_bitmap = extent_bitmap(gam)?;
            final_highest = highest_allocated(final_bitmap);
            walk.final_gam
                .push(((file, interval), final_bitmap.to_vec()));
            current = Some((file, interval));
        }
        let number = u32::try_from(extent).map_err(|_| Error::Limit("pages in the file"))?;
        for (slot, _) in (0_u32..).zip(torn).filter(|(_, torn)| *torn) {
            walk.torn.push(FailedPage {
                file,
                page: number.saturating_mul(8).saturating_add(slot),
                what: FRAME_PAGE,
            });
        }
        if !marked(file, extent, current, &final_dcm) {
            walk.unmarked.push((file, number));
        }
        walk.frames.push((file, number));
        previous = Some((file, extent));
        block += FRAME_BLOCKS;
    }
    check_padding(reader, region, block)?;
    Ok(walk)
}

fn vouch_by_first_copy<R: Read + Seek>(
    reader: &mut R,
    files: &[(Region, Walk1)],
    region2: Region,
    walk: &mut Walk2,
) -> Result<(), Error> {
    let mut left = Vec::new();
    let (mut first, mut second) = ([0_u8; PAGE_SIZE], [0_u8; PAGE_SIZE]);
    for &(file, extent) in &walk.unmarked {
        let lead = files
            .iter()
            .find(|(part, _)| part.file == file)
            .and_then(|(part, walk)| {
                let extent = u64::from(extent);
                let interval = usize::try_from(extent / INTERVAL_EXTENTS).ok()?;
                let block = walk
                    .intervals
                    .get(interval)?
                    .block_of(extent % INTERVAL_EXTENTS)?;
                Some((*part, block))
            });
        let frame = walk.frames.binary_search(&(file, extent)).ok();
        let mut repeats = false;
        if let (Some((part, lead)), Some(frame)) = (lead, frame) {
            repeats = true;
            for slot in 0..PAGES_PER_EXTENT {
                read_block(reader, part, lead + slot, &mut first)?;
                read_block(
                    reader,
                    region2,
                    frame as u64 * FRAME_BLOCKS + slot,
                    &mut second,
                )?;
                if first != second {
                    repeats = false;
                    break;
                }
            }
        }
        if !repeats {
            left.push((file, extent));
        }
    }
    walk.unmarked = left;
    Ok(())
}

struct FileMap {
    file: u16,
    region1: Region,
    intervals: Vec<Interval>,
    frames: Vec<u32>,
    frame_base: u64,
    unmarked: Vec<u32>,
    uncopied: Vec<u32>,
    header_size: u32,
    file_pages: u64,
    data_end: u64,
    verified: Box<[u32; VERIFIED_SLOTS]>,
    pfs: Vec<(u32, Box<[u8]>)>,
    accept_uncopied: bool,
    again: Vec<bool>,
}

impl FileMap {
    fn lead_block(&self, extent: u32) -> Option<u64> {
        let extent = u64::from(extent);
        self.intervals
            .get(usize::try_from(extent / INTERVAL_EXTENTS).ok()?)?
            .block_of(extent % INTERVAL_EXTENTS)
    }

    fn read_again<R: Read + Seek>(&mut self, reader: &mut R, extent: u32) -> Result<bool, Error> {
        let number = u64::from(extent) / INTERVAL_EXTENTS;
        let Ok(index) = usize::try_from(number) else {
            return Ok(false);
        };
        let (Some(interval), Some(again)) =
            (self.intervals.get_mut(index), self.again.get_mut(index))
        else {
            return Ok(false);
        };
        if std::mem::replace(again, true) {
            return Ok(false);
        }
        let present = match scan_extents(
            reader,
            self.region1,
            interval.base / FRAME_BLOCKS,
            count_set(&interval.present),
            number * INTERVAL_PAGES,
        ) {
            Ok(present) => present,
            Err(Error::Io(error)) => return Err(Error::Io(error)),
            Err(_) => return Ok(false),
        };
        if *interval.present == *present {
            return Ok(false);
        }
        let found = Interval::new(interval.base, present.clone());
        for extent in 0..INTERVAL_EXTENTS {
            if word_bit(&present, extent)
                && !word_bit(&interval.present, extent)
                && let Some(lead) = found.block_of(extent)
            {
                match check_frame(reader, self.region1, lead / FRAME_BLOCKS) {
                    Ok(None) => {}
                    Ok(Some(torn)) => return Err(torn.refusal()),
                    Err(Error::Inconsistent(_)) => return Ok(false),
                    Err(error) => return Err(error),
                }
            }
        }
        for lost in 0..INTERVAL_EXTENTS {
            if word_bit(&interval.present, lost) && !word_bit(&present, lost) {
                let Ok(lost) = u32::try_from(number * INTERVAL_EXTENTS + lost) else {
                    continue;
                };
                if self.frames.binary_search(&lost).is_err()
                    && let Err(at) = self.uncopied.binary_search(&lost)
                {
                    if !self.accept_uncopied {
                        return Err(Error::UncopiedExtent {
                            file: self.file,
                            extent: lost,
                        });
                    }
                    self.uncopied.insert(at, lost);
                }
            }
        }
        *interval = found;
        self.verified.fill(0);
        Ok(true)
    }

    fn index_bytes(&self) -> usize {
        self.intervals
            .iter()
            .map(Interval::index_bytes)
            .sum::<usize>()
            + self.frames.len() * size_of::<u32>()
            + self.intervals.len() * size_of::<Interval>()
            + size_of::<[u32; VERIFIED_SLOTS]>()
    }
}

fn ensure_lead<R: Read + Seek>(
    reader: &mut R,
    map: &mut FileMap,
    extent: u32,
    lead: u64,
) -> Result<(), Error> {
    let slot = extent as usize % VERIFIED_SLOTS;
    if map.verified.get(slot) == Some(&(extent + 1)) {
        return Ok(());
    }
    let bytes = read_head(reader, map.region1, lead)?;
    if !lead_matches(&bytes, map.file, u64::from(extent) * PAGES_PER_EXTENT) {
        return Err(LEAD_MISMATCH);
    }
    if let Some(entry) = map.verified.get_mut(slot) {
        *entry = extent + 1;
    }
    Ok(())
}

pub struct PageMap<R: Read + Seek> {
    reader: R,
    region2: Option<Region>,
    files: Vec<FileMap>,
    checks: HeaderChecks,
    page_checks: PageChecks,
}

impl<R: Read + Seek> std::fmt::Debug for PageMap<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageMap")
            .field(
                "files",
                &self.files.iter().map(|file| file.file).collect::<Vec<_>>(),
            )
            .field("file_pages", &self.file_pages())
            .field("header_size", &self.header_size_pages())
            .field(
                "intervals",
                &self
                    .files
                    .iter()
                    .map(|file| file.intervals.len())
                    .sum::<usize>(),
            )
            .field(
                "region2_frames",
                &self
                    .files
                    .iter()
                    .map(|file| file.frames.len())
                    .sum::<usize>(),
            )
            .finish_non_exhaustive()
    }
}

fn account_absent<R: Read + Seek>(
    reader: &mut R,
    walk: &Walk1,
    region1: Region,
    frames: &[u32],
    final_gam: &[((u16, u64), Vec<u8>)],
    options: &OpenOptions,
    torn: &mut Vec<FailedPage>,
) -> Result<Vec<u32>, Error> {
    let file = region1.file;
    let mut uncopied: Vec<u32> = Vec::new();
    let mut gaps: Vec<u64> = Vec::new();
    for absent in &walk.absent {
        let in_region2 =
            u32::try_from(absent.extent).is_ok_and(|extent| frames.binary_search(&extent).is_ok());
        let freed = absent.allocated
            && final_gam
                .binary_search_by_key(&(file, absent.extent / INTERVAL_EXTENTS), |(key, _)| *key)
                .ok()
                .and_then(|index| final_gam.get(index))
                .is_some_and(|(_, gam)| bit(gam, absent.extent % INTERVAL_EXTENTS));
        if !in_region2 && !freed {
            let extent =
                u32::try_from(absent.extent).map_err(|_| Error::Limit("pages in the file"))?;
            if !options.accept_uncopied_extents {
                return Err(Error::UncopiedExtent { file, extent });
            }
            uncopied.push(extent);
        } else if !in_region2 {
            gaps.push(absent.extent);
        }
    }
    let mut adopted: BTreeSet<u64> = walk.last_frames.iter().copied().collect();
    for gap in gaps {
        let Some(interval) = usize::try_from(gap / INTERVAL_EXTENTS)
            .ok()
            .and_then(|index| walk.intervals.get(index))
        else {
            continue;
        };
        let (below, above) = interval.neighbours(gap % INTERVAL_EXTENTS);
        for neighbour in [below, above].into_iter().flatten() {
            if let Some(block) = interval.block_of(neighbour) {
                adopted.insert(block / FRAME_BLOCKS);
            }
        }
    }
    for frame in adopted {
        torn.extend(check_frame(reader, region1, frame)?);
    }
    Ok(uncopied)
}

fn part_from(region: Region, frame: u64, file: u16) -> Result<Region, Error> {
    let skipped = frame
        .checked_mul(FRAME_BLOCKS)
        .filter(|blocks| *blocks <= region.blocks)
        .ok_or(Error::Inconsistent(
            "a block lies beyond the end of its data region",
        ))?;
    Ok(Region {
        offset: region.block_offset(skipped)?,
        blocks: region.blocks - skipped,
        file,
    })
}

impl<R: Read + Seek> PageMap<R> {
    pub fn open(reader: R, limits: Limits) -> Result<Self, Error> {
        PageMap::open_with(reader, limits, OpenOptions::default())
    }

    pub fn open_with(mut reader: R, limits: Limits, options: OpenOptions) -> Result<Self, Error> {
        let mut magic = [0_u8; 8];
        reader.seek(SeekFrom::Start(0))?;
        if reader.read_exact(&mut magic).is_ok() && &magic == COMPRESSED_MAGIC {
            return Err(Error::Unsupported(
                "a compressed or encrypted backup (the file starts with MSSQLBAK)",
            ));
        }
        let info = media::inspect_checked(&mut reader).map_err(from_media)?;
        let regions: Vec<Region> = info
            .regions
            .iter()
            .filter(|region| region.pages != 0)
            .map(Region::from)
            .collect();
        if regions.len() > limits.max_regions {
            return Err(Error::Limit("data regions"));
        }
        if regions.len() > 2 {
            return Err(Error::Unsupported(
                "more than two data regions: only a full copy and a re-dump of changed extents are known",
            ));
        }
        if regions
            .iter()
            .any(|region| region.blocks > limits.max_pages)
        {
            return Err(Error::Limit("pages in a data region"));
        }
        let region1 = *regions
            .first()
            .ok_or(Error::Inconsistent("the backup holds no data region"))?;
        let mut walks: Vec<(Region, Walk1)> = Vec::new();
        let mut part = region1;
        loop {
            let walk = walk_region1(&mut reader, part, &limits)?;
            let end = walk.end_frame;
            let file = part.file;
            walks.push((part, walk));
            let next = if end < part.blocks / FRAME_BLOCKS {
                lead_of(&mut reader, part, end)?
            } else {
                Lead::Filler
            };
            match next {
                Lead::Filler => {
                    check_padding(&mut reader, part, end * FRAME_BLOCKS)?;
                    break;
                }
                Lead::OtherFile {
                    file: other,
                    header: true,
                } if other > file => {
                    if walks.len() >= MAX_DATA_FILES {
                        return Err(Error::Limit("data files in the backup"));
                    }
                    part = part_from(part, end, other)?;
                }
                Lead::OtherFile { .. } | Lead::Page(_) => return Err(FILES_OUT_OF_ORDER),
            }
        }
        let region2 = regions.get(1).copied();
        let bounds: Vec<VoteBounds<'_>> = walks
            .iter()
            .map(|(part, walk)| VoteBounds {
                file: part.file,
                vote_limit: (walk.intervals.len() as u64) * INTERVAL_PAGES,
                highest: &walk.highest,
            })
            .collect();
        let mut walk2 = match region2 {
            Some(region) => walk_region2(&mut reader, region, &bounds)?,
            None => Walk2::default(),
        };
        drop(bounds);
        if let Some(region) = region2 {
            vouch_by_first_copy(&mut reader, &walks, region, &mut walk2)?;
        }
        if !options.accept_unmarked_frames
            && let Some(&(file, extent)) = walk2.unmarked.first()
        {
            return Err(Error::UnprovenFrame { file, extent });
        }
        let mut page_checks = walk2.checks;
        let mut torn = std::mem::take(&mut walk2.torn);
        let mut files = Vec::with_capacity(walks.len());
        for (part, walk) in walks {
            let file = part.file;
            let start = walk2.frames.partition_point(|(other, _)| *other < file);
            let frames: Vec<u32> = walk2
                .frames
                .iter()
                .skip(start)
                .take_while(|(other, _)| *other == file)
                .map(|(_, extent)| *extent)
                .collect();
            let unmarked: Vec<u32> = walk2
                .unmarked
                .iter()
                .filter(|(other, _)| *other == file)
                .map(|(_, extent)| *extent)
                .collect();
            let region2_end = frames
                .last()
                .map_or(0, |extent| (u64::from(*extent) + 1) * PAGES_PER_EXTENT);
            let data_end = walk.derived_end.max(region2_end);
            let file_pages = u64::from(walk.header_size).max(data_end);
            if file_pages > limits.max_pages {
                return Err(Error::Limit("pages in the file"));
            }
            let uncopied = account_absent(
                &mut reader,
                &walk,
                part,
                &frames,
                &walk2.final_gam,
                &options,
                &mut torn,
            )?;
            page_checks.verified += walk.checks.verified;
            page_checks.unprotected += walk.checks.unprotected;
            files.push(FileMap {
                file,
                region1: part,
                accept_uncopied: options.accept_uncopied_extents,
                again: vec![false; walk.intervals.len()],
                intervals: walk.intervals,
                frames,
                frame_base: start as u64,
                unmarked,
                uncopied,
                header_size: walk.header_size,
                file_pages,
                data_end,
                verified: Box::new([0; VERIFIED_SLOTS]),
                pfs: Vec::new(),
            });
        }
        let placed: usize = files.iter().map(|file| file.frames.len()).sum();
        if placed != walk2.frames.len() {
            return Err(Error::Inconsistent(
                "a region 2 frame belongs to no data file of region 1",
            ));
        }
        let mut map = PageMap {
            reader,
            region2,
            files,
            checks: info.header_checks.unwrap_or_default(),
            page_checks,
        };
        for torn in torn {
            if map.is_in_use(torn.file, torn.page, &walk2.final_gam)? {
                return Err(torn.refusal());
            }
        }
        Ok(map)
    }

    fn is_in_use(
        &mut self,
        file: u16,
        page: u32,
        final_gam: &[((u16, u64), Vec<u8>)],
    ) -> Result<bool, Error> {
        let number = u64::from(page);
        if number < 10
            || number.is_multiple_of(PFS_INTERVAL)
            || number % INTERVAL_PAGES < PAGES_PER_EXTENT
        {
            return Ok(true);
        }
        let extent = number / PAGES_PER_EXTENT;
        let given_back = final_gam
            .binary_search_by_key(&(file, extent / INTERVAL_EXTENTS), |(key, _)| *key)
            .ok()
            .and_then(|index| final_gam.get(index))
            .is_some_and(|(_, gam)| bit(gam, extent % INTERVAL_EXTENTS));
        Ok(!given_back && self.is_allocated_in(file, page)?)
    }

    fn first(&self) -> Option<&FileMap> {
        self.map_of(FIRST_FILE)
    }

    fn map_of(&self, file: u16) -> Option<&FileMap> {
        self.files.iter().find(|map| map.file == file)
    }

    pub fn data_files(&self) -> Vec<u16> {
        self.files.iter().map(|file| file.file).collect()
    }

    pub fn file_pages(&self) -> u64 {
        self.file_pages_in(FIRST_FILE)
    }

    pub fn file_pages_in(&self, file: u16) -> u64 {
        self.map_of(file).map_or(0, |map| map.file_pages)
    }

    pub fn header_size_pages(&self) -> u32 {
        self.first().map_or(0, |map| map.header_size)
    }

    pub fn region2_extents(&self) -> &[u32] {
        self.region2_extents_in(FIRST_FILE)
    }

    pub fn region2_extents_in(&self, file: u16) -> &[u32] {
        self.map_of(file).map_or(&[], |map| &map.frames)
    }

    pub fn region2_unmarked_extents(&self) -> &[u32] {
        self.region2_unmarked_extents_in(FIRST_FILE)
    }

    pub fn region2_unmarked_extents_in(&self, file: u16) -> &[u32] {
        self.map_of(file).map_or(&[], |map| &map.unmarked)
    }

    pub fn uncopied_extents(&self) -> &[u32] {
        self.uncopied_extents_in(FIRST_FILE)
    }

    pub fn uncopied_extents_in(&self, file: u16) -> &[u32] {
        self.map_of(file).map_or(&[], |map| &map.uncopied)
    }

    pub fn mtf_header_checks(&self) -> HeaderChecks {
        self.checks
    }

    pub fn structural_page_checks(&self) -> PageChecks {
        self.page_checks
    }

    pub fn index_bytes(&self) -> usize {
        self.files.iter().map(FileMap::index_bytes).sum()
    }

    pub fn read_page(
        &mut self,
        page: u32,
        out: &mut [u8; PAGE_SIZE],
    ) -> Result<Option<PageOrigin>, Error> {
        self.read_page_in(FIRST_FILE, page, out)
    }

    pub fn read_page_in(
        &mut self,
        file: u16,
        page: u32,
        out: &mut [u8; PAGE_SIZE],
    ) -> Result<Option<PageOrigin>, Error> {
        let extent = page / PAGES_PER_EXTENT as u32;
        let slot = u64::from(page) % PAGES_PER_EXTENT;
        let PageMap {
            reader,
            region2,
            files,
            ..
        } = self;
        let Some(map) = files.iter_mut().find(|map| map.file == file) else {
            out.fill(0);
            return Ok(None);
        };
        if let Ok(frame) = map.frames.binary_search(&extent) {
            let region = region2.ok_or(Error::Inconsistent(
                "a region 2 frame exists without a region 2",
            ))?;
            let block = (map.frame_base + frame as u64) * FRAME_BLOCKS + slot;
            read_block(reader, region, block, out)?;
            return Ok(Some(PageOrigin::Region2));
        }
        let mut lead = map.lead_block(extent);
        let placed = match lead {
            Some(lead) => ensure_lead(reader, map, extent, lead),
            None => Err(LEAD_MISMATCH),
        };
        match placed {
            Ok(()) => {}
            Err(Error::Inconsistent(_)) if map.read_again(reader, extent)? => {
                lead = map.lead_block(extent);
                if let Some(lead) = lead {
                    ensure_lead(reader, map, extent, lead)?;
                }
            }
            Err(_) if lead.is_none() => {}
            Err(error) => return Err(error),
        }
        let Some(lead) = lead else {
            out.fill(0);
            return Ok(None);
        };
        read_block(reader, map.region1, lead + slot, out)?;
        Ok(Some(PageOrigin::Region1))
    }

    pub fn is_allocated(&mut self, page: u32) -> Result<bool, Error> {
        self.is_allocated_in(FIRST_FILE, page)
    }

    pub fn is_allocated_in(&mut self, file: u16, page: u32) -> Result<bool, Error> {
        let Some(map) = self.map_of(file) else {
            return Ok(false);
        };
        if u64::from(page) >= map.file_pages {
            return Ok(false);
        }
        let base = page / PFS_INTERVAL as u32 * PFS_INTERVAL as u32;
        let offset = (page - base) as usize;
        let cached = map
            .pfs
            .iter()
            .find(|(first, _)| *first == base)
            .and_then(|(_, bytes)| bytes.get(offset).copied());
        let byte = match cached {
            Some(byte) => byte,
            None => self.load_pfs(file, base, offset)?,
        };
        Ok(byte & PFS_ALLOCATED != 0)
    }

    fn load_pfs(&mut self, file: u16, base: u32, offset: usize) -> Result<u8, Error> {
        let pfs_page = if base == 0 { 1 } else { base };
        let data_end = self.map_of(file).map_or(0, |map| map.data_end);
        let mut page = [0_u8; PAGE_SIZE];
        if self.read_page_in(file, pfs_page, &mut page)?.is_none() {
            if u64::from(base) >= data_end {
                return Ok(0);
            }
            return Err(Error::Inconsistent("a PFS page is not in the backup"));
        }
        check_integrity(&page, u64::from(pfs_page), "PFS", &mut self.page_checks)?;
        expect_page(
            &page,
            file,
            u64::from(pfs_page),
            Some(TYPE_PFS),
            "a page that should be a PFS page is not",
        )?;
        let bytes: Box<[u8]> = pfs_bytes(&page)?.into();
        let byte = bytes
            .get(offset)
            .copied()
            .ok_or(Error::Inconsistent("a PFS record is too short"))?;
        if let Some(map) = self.files.iter_mut().find(|map| map.file == file) {
            if map.pfs.len() >= PFS_CACHE {
                map.pfs.remove(0);
            }
            map.pfs.push((base, bytes));
        }
        Ok(byte)
    }

    pub fn verify_layout(&mut self) -> Result<u64, Error> {
        let mut checked = 0_u64;
        for map in &self.files {
            for (index, interval) in map.intervals.iter().enumerate() {
                let first_page = index as u64 * INTERVAL_PAGES;
                let mut position = 0_u64;
                for (word_index, word) in interval.present.iter().enumerate() {
                    let mut rest = *word;
                    while rest != 0 {
                        let extent = word_index as u64 * 64 + u64::from(rest.trailing_zeros());
                        rest &= rest.wrapping_sub(1);
                        let bytes = read_head(
                            &mut self.reader,
                            map.region1,
                            interval.base + position * PAGES_PER_EXTENT,
                        )?;
                        if !lead_matches(&bytes, map.file, first_page + extent * PAGES_PER_EXTENT) {
                            return Err(LEAD_MISMATCH);
                        }
                        position += 1;
                        checked += 1;
                    }
                }
            }
        }
        Ok(checked)
    }
}
