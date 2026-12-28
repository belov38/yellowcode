use crate::{
    bak_bytes::{slice, u8_at, u16_at, u32_at, u64_at},
    bak_logscan::{Context, Operation, Record, TransactionId},
    media::Lsn,
};

pub const COMPENSATION: u16 = 0x0001;
pub const ROW_FIXED_LEN: u16 = 62;
pub const MAX_ELEMENTS: usize = 32_768;

const AU_HIGH_AT: usize = 46;
const OFFSET_IN_ROW_AT: usize = 56;
const MODIFY_SIZE_AT: usize = 58;
const ROW_FLAGS_AT: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error(
        "the log record {lsn} ({} {}) has a fixed part of {found} bytes, and its operation is known with {expected}",
        operation.name(), context.name()
    )]
    FixedLength {
        lsn: Lsn,
        operation: Operation,
        context: Context,
        found: u16,
        expected: u16,
    },
    #[error("the log record {lsn} ({} {}) is malformed: {what}", operation.name(), context.name())]
    Malformed {
        lsn: Lsn,
        operation: Operation,
        context: Context,
        what: &'static str,
    },
    #[error("the log record {lsn} ({} {}) has a form that is not known: {what}", operation.name(), context.name())]
    UnknownForm {
        lsn: Lsn,
        operation: Operation,
        context: Context,
        what: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageId {
    pub file: u16,
    pub page: u32,
}

impl std::fmt::Display for PageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04x}:{:08x}", self.file, self.page)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageTarget {
    pub page: PageId,
    pub slot: i16,
    pub allocation_unit: u64,
    pub previous_page_lsn: Lsn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowChange {
    pub offset: u16,
    pub modify_size: u16,
    pub row_flags: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatPage {
    pub page_type: u8,
    pub type_flag_bits: u8,
    pub level: u8,
    pub flag_bits: u16,
    pub index_id: u16,
    pub object_id: u32,
    pub previous_page: PageId,
    pub next_page: PageId,
    pub min_len: u16,
    pub start_page: PageId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeleteSplit {
    pub new_page: PageId,
    pub rows: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetBits {
    pub first_bit: u16,
    pub count: u16,
    pub value: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetFreeSpace {
    pub offset: u16,
    pub old: u8,
    pub new: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CountAction {
    HobtCount,
    RowsetCount,
    RowsetColumnCount,
    RowsetLobCount,
    SlobCount,
}

impl CountAction {
    fn from_number(number: u32) -> Option<CountAction> {
        match number {
            0 => Some(CountAction::HobtCount),
            1 => Some(CountAction::RowsetCount),
            2 => Some(CountAction::RowsetColumnCount),
            3 => Some(CountAction::RowsetLobCount),
            4 => Some(CountAction::SlobCount),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountField {
    pub offset: u16,
    pub size: u8,
    pub value: u64,
}

pub const MAX_COUNT_FIELDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountDelta {
    pub action: CountAction,
    pub rowset: u64,
    pub column: Option<u32>,
    fields: [CountField; MAX_COUNT_FIELDS],
    count: u8,
}

impl CountDelta {
    pub fn fields(&self) -> &[CountField] {
        self.fields.get(..usize::from(self.count)).unwrap_or(&[])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RootKind {
    HobtRoot,
    HobtFirst,
    HobtFirstIam,
    LobRoot,
    LobFirst,
    LobFirstIam,
    SlobRoot,
    SlobFirst,
    SlobFirstIam,
}

impl RootKind {
    pub const ALL: [(RootKind, u32, &'static str); 9] = [
        (RootKind::HobtRoot, 0, "HOBT_ROOT"),
        (RootKind::HobtFirst, 1, "HOBT_FIRST"),
        (RootKind::HobtFirstIam, 2, "HOBT_FIRST_IAM"),
        (RootKind::LobRoot, 3, "LOB_ROOT"),
        (RootKind::LobFirst, 4, "LOB_FIRST"),
        (RootKind::LobFirstIam, 5, "LOB_FIRST_IAM"),
        (RootKind::SlobRoot, 6, "SLOB_ROOT"),
        (RootKind::SlobFirst, 7, "SLOB_FIRST"),
        (RootKind::SlobFirstIam, 8, "SLOB_FIRST_IAM"),
    ];

    pub fn from_number(number: u32) -> Option<RootKind> {
        RootKind::ALL
            .iter()
            .find(|entry| entry.1 == number)
            .map(|entry| entry.0)
    }

    pub fn number(self) -> u32 {
        RootKind::ALL
            .iter()
            .find(|entry| entry.0 == self)
            .map_or(0, |entry| entry.1)
    }

    pub fn name(self) -> &'static str {
        RootKind::ALL
            .iter()
            .find(|entry| entry.0 == self)
            .map_or("", |entry| entry.2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootChange {
    pub kind: RootKind,
    pub rowset: u64,
    pub allocation_unit: u64,
    pub new_page: PageId,
    pub old_page: PageId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HobtAction {
    Create,
    Alter,
    Drop,
}

impl HobtAction {
    fn from_number(number: u32) -> Option<HobtAction> {
        match number {
            1 => Some(HobtAction::Create),
            2 => Some(HobtAction::Alter),
            3 => Some(HobtAction::Drop),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyVersionInfo {
    pub page_lsn: Lsn,
    pub page: PageId,
    pub rows: u32,
    pub slot: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransactionKind {
    Ordinary,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeginXact<'a> {
    pub kind: TransactionKind,
    pub parent: Option<TransactionId>,
    pub name_utf16: &'a [u8],
}

impl BeginXact<'_> {
    pub fn name(&self) -> String {
        let units: Vec<u16> = self
            .name_utf16
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndXact {
    pub begin: Lsn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrepXact {
    pub begin: Lsn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkSavepoint<'a> {
    pub previous_savepoint: Option<Lsn>,
    pub name_utf16: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload<'a> {
    Row(RowChange),
    FormatPage(FormatPage),
    DeleteSplit(DeleteSplit),
    InSysXact { on: bool },
    ResetVersionInfo,
    SetBits(SetBits),
    SetFreeSpace(SetFreeSpace),
    RootChange(RootChange),
    CountDelta(CountDelta),
    CopyVersionInfo(CopyVersionInfo),
    BeginXact(BeginXact<'a>),
    EndXact(EndXact),
    PrepXact(PrepXact),
    MarkSavepoint(MarkSavepoint<'a>),
    Bookkeeping,
    HobtDdl(HobtAction),
    InvalidateCache,
    NotDecoded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecord<'a> {
    pub lsn: Lsn,
    pub operation: Operation,
    pub context: Context,
    pub transaction: TransactionId,
    pub previous: Lsn,
    pub flag_bits: u16,
    pub fixed_len: u16,
    pub length: usize,
    pub page: Option<PageTarget>,
    pub elements: Vec<&'a [u8]>,
    pub payload: Payload<'a>,
}

impl LogRecord<'_> {
    pub fn is_compensation(&self) -> bool {
        self.flag_bits & COMPENSATION != 0
    }

    pub fn element(&self, index: usize) -> Option<&[u8]> {
        self.elements.get(index).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Elements(Option<u16>),
    Fixed(Option<u16>),
    Unknown,
}

fn shape(operation: Operation) -> Shape {
    use Operation::{
        AbortXact, BeginCkpt, BeginXact, BufWrite, BulkExtAllocation, ClearGamBits, CommitXact,
        CopyVersionInfo, CountDelta, CreateAllocChain, CsiRowgroup, DeleteRows, DeleteSplit,
        EndCkpt, ExpungeRows, FileHdrModify, FormatPage, HobtDdl, HobtDelta, InSysXact, InsertRows,
        InvalidateCache, LockXact, MarkSavepoint, MigrateLocks, ModifyColumns, ModifyHeader,
        ModifyRow, PrepXact, RangeInsert, ResetVersionInfo, RootChange, SetBits, SetFreeSpace,
        ShrinkNoop, XactCkpt,
    };
    match operation {
        InsertRows | DeleteRows | ModifyRow | ModifyHeader | ModifyColumns | ExpungeRows
        | FileHdrModify | ClearGamBits => Shape::Elements(Some(ROW_FIXED_LEN)),
        FormatPage | CommitXact | AbortXact => Shape::Elements(Some(80)),
        SetBits => Shape::Elements(Some(54)),
        InSysXact => Shape::Elements(Some(50)),
        BeginXact => Shape::Elements(Some(76)),
        PrepXact => Shape::Elements(Some(64)),
        MarkSavepoint => Shape::Elements(Some(34)),
        SetFreeSpace => Shape::Fixed(Some(52)),
        DeleteSplit => Shape::Fixed(Some(60)),
        RootChange => Shape::Fixed(Some(96)),
        CopyVersionInfo | ResetVersionInfo => Shape::Fixed(Some(48)),
        LockXact | XactCkpt | BufWrite | ShrinkNoop | MigrateLocks | InvalidateCache => {
            Shape::Elements(None)
        }
        CountDelta => Shape::Fixed(Some(208)),
        HobtDelta | CreateAllocChain | BeginCkpt | EndCkpt | HobtDdl => Shape::Fixed(None),
        BulkExtAllocation => Shape::Elements(Some(46)),
        RangeInsert | CsiRowgroup => Shape::Unknown,
    }
}

pub fn parse<'a>(record: &Record<'a>) -> Result<LogRecord<'a>, Error> {
    let bytes = record.bytes;
    let malformed = |what: &'static str| Error::Malformed {
        lsn: record.lsn,
        operation: record.operation,
        context: record.context,
        what,
    };
    let unknown = |what: &'static str| Error::UnknownForm {
        lsn: record.lsn,
        operation: record.operation,
        context: record.context,
        what,
    };
    let fixed = record.fixed_len;
    let (elements, length) = match shape(record.operation) {
        Shape::Elements(Some(expected)) | Shape::Fixed(Some(expected)) if fixed != expected => {
            return Err(Error::FixedLength {
                lsn: record.lsn,
                operation: record.operation,
                context: record.context,
                found: fixed,
                expected,
            });
        }
        Shape::Elements(_) => element_array(bytes, usize::from(fixed)).map_err(malformed)?,
        Shape::Fixed(_) | Shape::Unknown => (Vec::new(), usize::from(fixed)),
    };
    if length > bytes.len() {
        return Err(malformed("the record is longer than its bytes"));
    }
    let page = match record.page {
        Some(page) => match page.detail {
            Some(detail) => {
                let high = u16_at(bytes, AU_HIGH_AT)
                    .ok_or_else(|| malformed("the page header is cut off"))?;
                Some(PageTarget {
                    page: PageId {
                        file: page.file,
                        page: page.page,
                    },
                    slot: detail.slot,
                    allocation_unit: allocation_unit(high, detail.allocation_unit_word),
                    previous_page_lsn: detail.previous_page_lsn,
                })
            }
            None => None,
        },
        None => None,
    };
    let field = |at: usize| u16_at(bytes, at).ok_or_else(|| malformed("a field is cut off"));
    let payload = match record.operation {
        Operation::InsertRows
        | Operation::DeleteRows
        | Operation::ModifyRow
        | Operation::ModifyHeader
        | Operation::ModifyColumns
        | Operation::ExpungeRows
        | Operation::FileHdrModify
        | Operation::ClearGamBits => Payload::Row(RowChange {
            offset: field(OFFSET_IN_ROW_AT)?,
            modify_size: field(MODIFY_SIZE_AT)?,
            row_flags: field(ROW_FLAGS_AT)?,
        }),
        Operation::FormatPage => Payload::FormatPage(FormatPage {
            page_type: u8_at(bytes, 48).ok_or_else(|| malformed("a field is cut off"))?,
            type_flag_bits: u8_at(bytes, 49).ok_or_else(|| malformed("a field is cut off"))?,
            level: u8_at(bytes, 50).ok_or_else(|| malformed("a field is cut off"))?,
            flag_bits: u16::from(u8_at(bytes, 51).ok_or_else(|| malformed("a field is cut off"))?)
                << 8,
            index_id: field(AU_HIGH_AT)?,
            object_id: u32_at(bytes, 32).ok_or_else(|| malformed("a field is cut off"))?,
            previous_page: page_id(bytes, 52).ok_or_else(|| malformed("a field is cut off"))?,
            min_len: field(58)?,
            next_page: page_id(bytes, 60).ok_or_else(|| malformed("a field is cut off"))?,
            start_page: page_id(bytes, 68).ok_or_else(|| malformed("a field is cut off"))?,
        }),
        Operation::DeleteSplit => Payload::DeleteSplit(DeleteSplit {
            new_page: page_id(bytes, 48).ok_or_else(|| malformed("a field is cut off"))?,
            rows: field(54)?,
        }),
        Operation::InSysXact => match u8_at(bytes, 48) {
            Some(0) => Payload::InSysXact { on: false },
            Some(1) => Payload::InSysXact { on: true },
            Some(_) => return Err(unknown("the InSysXact byte at 48 is neither 0 nor 1")),
            None => return Err(malformed("a field is cut off")),
        },
        Operation::ResetVersionInfo => Payload::ResetVersionInfo,
        Operation::SetBits => Payload::SetBits(SetBits {
            first_bit: field(48)?,
            count: field(50)?,
            value: field(52)?,
        }),
        Operation::SetFreeSpace => Payload::SetFreeSpace(SetFreeSpace {
            offset: field(48)?,
            new: u8_at(bytes, 50).ok_or_else(|| malformed("a field is cut off"))?,
            old: u8_at(bytes, 51).ok_or_else(|| malformed("a field is cut off"))?,
        }),
        Operation::CountDelta => {
            Payload::CountDelta(count_delta(bytes).map_err(|fail| match fail {
                Fail::Malformed(what) => malformed(what),
                Fail::Unknown(what) => unknown(what),
            })?)
        }
        Operation::RootChange => {
            let number = u32_at(bytes, 48).ok_or_else(|| malformed("a field is cut off"))?;
            let kind = RootKind::from_number(number)
                .ok_or_else(|| unknown("the type of the root change at 48"))?;
            let low = u32_at(bytes, 64).ok_or_else(|| malformed("a field is cut off"))?;
            let high = field(68)?;
            Payload::RootChange(RootChange {
                kind,
                rowset: u64_at(bytes, 56).ok_or_else(|| malformed("a field is cut off"))?,
                allocation_unit: allocation_unit(high, low),
                new_page: page_id(bytes, 72).ok_or_else(|| malformed("a field is cut off"))?,
                old_page: page_id(bytes, 80).ok_or_else(|| malformed("a field is cut off"))?,
            })
        }
        Operation::CopyVersionInfo => Payload::CopyVersionInfo(CopyVersionInfo {
            page_lsn: lsn_at(bytes, 24).ok_or_else(|| malformed("a field is cut off"))?,
            page: page_id(bytes, 34).ok_or_else(|| malformed("a field is cut off"))?,
            rows: u32_at(bytes, 40).ok_or_else(|| malformed("a field is cut off"))?,
            slot: u32_at(bytes, 44).ok_or_else(|| malformed("a field is cut off"))?,
        }),
        Operation::BeginXact => {
            let kind = match u32_at(bytes, 32) {
                Some(1) => TransactionKind::Ordinary,
                Some(3) => TransactionKind::System,
                Some(_) => {
                    return Err(unknown(
                        "the type of the transaction at 32 is neither 1 nor 3",
                    ));
                }
                None => return Err(malformed("a field is cut off")),
            };
            let parent =
                transaction_at(bytes, 70).ok_or_else(|| malformed("a field is cut off"))?;
            let name_utf16 = elements
                .first()
                .copied()
                .ok_or_else(|| unknown("a transaction without a name element"))?;
            Payload::BeginXact(BeginXact {
                kind,
                parent: (!parent.is_none()).then_some(parent),
                name_utf16,
            })
        }
        Operation::CommitXact | Operation::AbortXact => Payload::EndXact(EndXact {
            begin: lsn_at(bytes, 32).ok_or_else(|| malformed("a field is cut off"))?,
        }),
        Operation::PrepXact => Payload::PrepXact(PrepXact {
            begin: lsn_at(bytes, 44).ok_or_else(|| malformed("a field is cut off"))?,
        }),
        Operation::MarkSavepoint => {
            let previous = lsn_at(bytes, 24).ok_or_else(|| malformed("a field is cut off"))?;
            let name_utf16 = elements
                .first()
                .copied()
                .ok_or_else(|| unknown("a savepoint without a name element"))?;
            Payload::MarkSavepoint(MarkSavepoint {
                previous_savepoint: (previous != Lsn::default()).then_some(previous),
                name_utf16,
            })
        }
        Operation::HobtDelta
        | Operation::LockXact
        | Operation::MigrateLocks
        | Operation::BufWrite
        | Operation::ShrinkNoop
        | Operation::CreateAllocChain
        | Operation::BeginCkpt
        | Operation::XactCkpt
        | Operation::EndCkpt => Payload::Bookkeeping,
        Operation::HobtDdl => {
            let number = u32_at(bytes, 32).ok_or_else(|| malformed("a field is cut off"))?;
            HobtAction::from_number(number).map_or(Payload::NotDecoded, Payload::HobtDdl)
        }
        Operation::InvalidateCache => Payload::InvalidateCache,
        Operation::BulkExtAllocation => {
            let extents = elements.iter().all(|element| {
                page_id(element, 0).is_some_and(|first| first.page % 8 == 0) && element.len() == 6
            });
            if elements.is_empty() || !extents {
                return Err(unknown("a list of extents of another form"));
            }
            Payload::Bookkeeping
        }
        Operation::RangeInsert | Operation::CsiRowgroup => Payload::NotDecoded,
    };
    Ok(LogRecord {
        lsn: record.lsn,
        operation: record.operation,
        context: record.context,
        transaction: record.transaction,
        previous: record.previous,
        flag_bits: record.flag_bits,
        fixed_len: fixed,
        length,
        page,
        elements,
        payload,
    })
}

enum Fail {
    Malformed(&'static str),
    Unknown(&'static str),
}

fn count_delta(bytes: &[u8]) -> Result<CountDelta, Fail> {
    let cut = || Fail::Malformed("a field is cut off");
    let number = u32_at(bytes, 48).ok_or_else(cut)?;
    let action =
        CountAction::from_number(number).ok_or(Fail::Unknown("the action of the count at 48"))?;
    let rowset = u64_at(bytes, 56).ok_or_else(cut)?;
    let empty = CountField {
        offset: 0,
        size: 0,
        value: 0,
    };
    let mut fields = [empty; MAX_COUNT_FIELDS];
    let mut count = 0_u8;
    let field = |offset: u32, size: u32, value: u64| -> Result<CountField, Fail> {
        let size = match size {
            0 | 8 => 8,
            4 => 4,
            _ => return Err(Fail::Unknown("a counter of a size other than 4 or 8 bytes")),
        };
        Ok(CountField {
            offset: u16::try_from(offset)
                .map_err(|_| Fail::Unknown("a counter past the end of a row"))?,
            size,
            value,
        })
    };
    let mut column = None;
    if action == CountAction::RowsetColumnCount {
        column = Some(u32_at(bytes, 80).ok_or_else(cut)?);
        let value = u64_at(bytes, 88).ok_or_else(cut)?;
        let offset = u32_at(bytes, 96).ok_or_else(cut)?;
        let size = u32_at(bytes, 100).ok_or_else(cut)?;
        if offset == 0 {
            return Err(Fail::Unknown(
                "a column count without the offset of its field",
            ));
        }
        fields[0] = field(offset, size, value)?;
        count = 1;
    } else {
        for (index, slot) in fields.iter_mut().enumerate() {
            let at = 80 + 16 * index;
            let offset = u32_at(bytes, at + 8).ok_or_else(cut)?;
            if offset == 0 {
                break;
            }
            *slot = field(
                offset,
                u32_at(bytes, at + 12).ok_or_else(cut)?,
                u64_at(bytes, at).ok_or_else(cut)?,
            )?;
            count += 1;
        }
    }
    Ok(CountDelta {
        action,
        rowset,
        column,
        fields,
        count,
    })
}

fn element_array(bytes: &[u8], at: usize) -> Result<(Vec<&[u8]>, usize), &'static str> {
    let count = usize::from(u16_at(bytes, at).ok_or("the element count is cut off")?);
    if count > MAX_ELEMENTS {
        return Err("the element count is larger than a record can hold");
    }
    let lengths_at = at + 2;
    let lengths = (0..count)
        .map(|index| u16_at(bytes, lengths_at + 2 * index).map(usize::from))
        .collect::<Option<Vec<usize>>>()
        .ok_or("the element lengths are cut off")?;
    let mut next = align4(lengths_at + 2 * count);
    let mut elements = Vec::with_capacity(count);
    for length in lengths {
        let element =
            slice(bytes, next, length).ok_or("an element reaches past the end of the record")?;
        elements.push(element);
        next = align4(next + length);
    }
    if next > bytes.len() {
        return Err("the padding of the last element reaches past the end of the record");
    }
    Ok((elements, next))
}

fn align4(at: usize) -> usize {
    at.div_ceil(4) * 4
}

fn allocation_unit(high: u16, word: u32) -> u64 {
    (u64::from(high) << 48) | (u64::from(word) << 16)
}

fn page_id(bytes: &[u8], at: usize) -> Option<PageId> {
    Some(PageId {
        page: u32_at(bytes, at)?,
        file: u16_at(bytes, at + 4)?,
    })
}

fn lsn_at(bytes: &[u8], at: usize) -> Option<Lsn> {
    Some(Lsn {
        vlf: u32_at(bytes, at)?,
        block: u32_at(bytes, at + 4)?,
        slot: u16_at(bytes, at + 8)?,
    })
}

fn transaction_at(bytes: &[u8], at: usize) -> Option<TransactionId> {
    Some(TransactionId {
        low: u32_at(bytes, at)?,
        high: u16_at(bytes, at + 4)?,
    })
}
