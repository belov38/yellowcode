use std::{
    fmt,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{media, xca, zstd_frame};

pub const MAGIC: &[u8; 8] = b"MSSQLBAK";
const VERSION: u32 = 2;
const FLAGS_XPRESS: u32 = 0x03;
const FLAGS_ZSTD: u32 = 0x83;
const FLAG_ENCRYPTED: u32 = 0x04;
const FLAGS_TDE: u32 = 0x28;
const FIRST_RECORD: u64 = 0x1E0;

const FRAME_HEADER: u64 = 28;
const PAD_HEADER: u64 = 24;
const INDEX_HEADER: u64 = 0x28;
const KIND_FRAME: u8 = 0x21;
const KIND_STORED: u8 = 0x23;
const KIND_PAD: u8 = 0x24;
const KIND_INDEX: u8 = 0x2c;
const KIND_ENCRYPTED: u8 = 0x10;
pub const SUM_MAJORS: [u8; 3] = [15, 16, 17];
const SUM_BYTES: u64 = 4;
const MAX_INDEX_BYTES: u64 = 64 << 20;
const MAX_PIECES: usize = 64 << 20;
const _: () = assert!(size_of::<Piece>() == 32);
const CACHE_FRAMES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Algorithm {
    Xpress,
    Zstd,
}

impl Algorithm {
    fn min_packed(self) -> u64 {
        match self {
            Algorithm::Xpress => xca::TABLE_BYTES as u64 + 4,
            Algorithm::Zstd => zstd_frame::MIN_PACKED as u64,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    Encrypted { what: String },
    Algorithm { what: String },
    Damaged { what: String },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Encrypted { what }
            | Refusal::Algorithm { what }
            | Refusal::Damaged { what } => f.write_str(what),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Refused(Refusal),
}

fn damaged(what: impl Into<String>) -> OpenError {
    OpenError::Refused(Refusal::Damaged { what: what.into() })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PieceKind {
    Frame { packed: u32, stored: bool },
    Raw,
}

#[derive(Debug, Clone, Copy)]
struct Piece {
    out: u64,
    file: u64,
    len: u32,
    kind: PieceKind,
}

#[derive(Debug)]
struct FrameIndex {
    pieces: Vec<Piece>,
    stream_bytes: u64,
    file_bytes: u64,
    frames: u64,
    algorithm: Algorithm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Summary {
    pub file_bytes: u64,
    pub stream_bytes: u64,
    pub frames: u64,
    pub algorithm: Algorithm,
}

fn read_exact_at<R: Read + Seek>(reader: &mut R, at: u64, buf: &mut [u8]) -> io::Result<()> {
    reader.seek(SeekFrom::Start(at))?;
    reader.read_exact(buf)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    bytes
        .get(at..at + 2)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    bytes
        .get(at..at + 8)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

pub fn is_compressed<R: Read + Seek>(reader: &mut R) -> io::Result<bool> {
    let size = reader.seek(SeekFrom::End(0))?;
    if size < MAGIC.len() as u64 {
        return Ok(false);
    }
    let mut magic = [0_u8; 8];
    read_exact_at(reader, 0, &mut magic)?;
    Ok(&magic == MAGIC)
}

fn check_header(header: &[u8; 16]) -> Result<Algorithm, OpenError> {
    let version = u32_at(header, 8);
    let flags = u32_at(header, 12);
    if flags & FLAG_ENCRYPTED != 0 {
        return Err(OpenError::Refused(Refusal::Encrypted {
            what: format!(
                "the backup is encrypted (WITH ENCRYPTION; container flags {flags:#04x}), and only SQL Server with its certificate reads it"
            ),
        }));
    }
    if version != VERSION {
        return Err(OpenError::Refused(Refusal::Algorithm {
            what: format!(
                "the compressed backup has a container of version {version}, and the direct reader knows version {VERSION} only"
            ),
        }));
    }
    match flags {
        FLAGS_XPRESS => Ok(Algorithm::Xpress),
        FLAGS_ZSTD => Ok(Algorithm::Zstd),
        tde if tde & FLAGS_TDE == FLAGS_TDE => Err(OpenError::Refused(Refusal::Encrypted {
            what: format!(
                "the backup is of a database with transparent data encryption (TDE; container flags {flags:#04x}), and only SQL Server with its certificate reads it"
            ),
        })),
        other => Err(OpenError::Refused(Refusal::Algorithm {
            what: format!(
                "the backup is compressed with an algorithm the direct reader does not read (container flags {other:#04x}; QAT_DEFLATE, or one not seen), and it reads MS_XPRESS and ZSTD only"
            ),
        })),
    }
}

pub fn frame_sum(data: &[u8]) -> u32 {
    let (words, rest) = data.as_chunks::<4>();
    let mut sum = words.iter().fold(0_u32, |sum, word| {
        sum.rotate_left(1) ^ u32::from_le_bytes(*word)
    });
    if !rest.is_empty() {
        let mut last = [0_u8; 4];
        for (to, from) in last.iter_mut().zip(rest) {
            *to = *from;
        }
        sum = sum.rotate_left(1) ^ u32::from_le_bytes(last);
    }
    sum
}

enum Unpacker {
    Xpress(xca::Decoder),
    Zstd(Box<zstd_frame::Decoder>),
}

impl Unpacker {
    fn new(algorithm: Algorithm) -> Self {
        match algorithm {
            Algorithm::Xpress => Unpacker::Xpress(xca::Decoder::new()),
            Algorithm::Zstd => Unpacker::Zstd(Box::default()),
        }
    }

    fn unpack(
        &mut self,
        record: &[u8],
        stored: bool,
        len: usize,
        strict: bool,
        out: &mut Vec<u8>,
    ) -> Result<bool, String> {
        let (sum, packed) = record
            .split_first_chunk::<{ SUM_BYTES as usize }>()
            .ok_or("the frame is cut short")?;
        let (sum, computed) = (u32::from_le_bytes(*sum), frame_sum(packed));
        let fits = sum == computed;
        if strict && !fits {
            return Err(format!(
                "the sum of its bytes is {computed:#010x} and its header says {sum:#010x} (the sum was verified on backups of SQL Server 2019, 2022 and 2025)"
            ));
        }
        if stored {
            if packed.len() != len {
                return Err(format!(
                    "it is stored in {} bytes and its header says {len}",
                    packed.len()
                ));
            }
            out.clear();
            out.extend_from_slice(packed);
            return Ok(fits);
        }
        let used = match self {
            Unpacker::Xpress(decoder) => decoder
                .decompress(packed, len, out)
                .map_err(|error| error.to_string())?,
            Unpacker::Zstd(decoder) => decoder
                .decompress(packed, len, out)
                .map_err(|error| error.to_string())?,
        };
        if used != packed.len() {
            return Err(format!(
                "the data of the frame takes {used} of its {} bytes",
                packed.len()
            ));
        }
        Ok(fits)
    }
}

impl FrameIndex {
    fn push(&mut self, piece: Piece) -> Result<(), OpenError> {
        if self.pieces.len() >= MAX_PIECES {
            return Err(OpenError::Refused(Refusal::Damaged {
                what: format!("the compressed backup has more than {MAX_PIECES} records"),
            }));
        }
        if self.pieces.len() == self.pieces.capacity() {
            self.pieces
                .try_reserve(self.pieces.len().max(1024))
                .map_err(|error| io::Error::new(io::ErrorKind::OutOfMemory, error))?;
        }
        self.stream_bytes = self
            .stream_bytes
            .checked_add(u64::from(piece.len))
            .ok_or_else(|| damaged("the unpacked stream is longer than 2^64 bytes"))?;
        self.pieces.push(piece);
        Ok(())
    }

    fn build<R: Read + Seek>(reader: &mut R) -> Result<Self, OpenError> {
        let file_bytes = reader.seek(SeekFrom::End(0))?;
        let mut header = [0_u8; 16];
        let cut_short = || {
            damaged(format!(
                "the compressed backup is {file_bytes} bytes long, shorter than its first frame: the file is cut short"
            ))
        };
        if file_bytes < header.len() as u64 {
            return Err(cut_short());
        }
        read_exact_at(reader, 0, &mut header)?;
        if header.get(..8) != Some(MAGIC.as_slice()) {
            return Err(damaged("the file does not start with MSSQLBAK"));
        }
        let algorithm = check_header(&header)?;
        if file_bytes < FIRST_RECORD + FRAME_HEADER {
            return Err(cut_short());
        }
        let mut index = FrameIndex {
            pieces: Vec::new(),
            stream_bytes: 0,
            file_bytes,
            frames: 0,
            algorithm,
        };
        let mut unpacker = Unpacker::new(algorithm);
        let mut scratch = Vec::new();
        let mut block: Option<u64> = None;
        let mut set_start = 0_u64;
        let mut pos = FIRST_RECORD;
        let past_end = |at: u64, what: &str| {
            damaged(format!(
                "the file ends inside the {what} at offset {at}: the compressed backup is cut short or not fully copied"
            ))
        };
        while pos < file_bytes {
            let mut head = [0_u8; 0x28];
            let available = usize::try_from((file_bytes - pos).min(0x28)).unwrap_or(0x28);
            let head = head.get_mut(..available).unwrap_or_default();
            read_exact_at(reader, pos, head)?;
            let kind = head.first().copied().unwrap_or(0);
            if kind & 0xE0 == 0x20 && kind & KIND_ENCRYPTED != 0 {
                return Err(OpenError::Refused(Refusal::Encrypted {
                    what: format!(
                        "the backup holds an encrypted frame (kind {kind:#04x} at offset {pos}), and only SQL Server with its certificate reads it"
                    ),
                }));
            }
            if head.get(..4) == Some(b"SFMB".as_slice()) {
                let Some(length) = block else {
                    return Err(damaged(format!(
                        "an SFMB block at offset {pos} comes before the TAPE block"
                    )));
                };
                if !pos.is_multiple_of(length)
                    || media::filemark_length(u16_at(head, 8), Some(length)) != Some(length)
                {
                    return Err(damaged(format!(
                        "the SFMB block at offset {pos} is not on a boundary of the block size {length} or not that long"
                    )));
                }
                let end = pos.checked_add(length).filter(|end| *end <= file_bytes);
                let end = end.ok_or_else(|| past_end(pos, "SFMB block"))?;
                set_start = index.stream_bytes + length;
                index.push(Piece {
                    out: index.stream_bytes,
                    file: pos,
                    len: u32::try_from(length).unwrap_or(u32::MAX),
                    kind: PieceKind::Raw,
                })?;
                pos = end;
                continue;
            }
            match kind {
                KIND_FRAME | KIND_STORED => {
                    let stored = kind == KIND_STORED;
                    if head.len() < FRAME_HEADER as usize {
                        return Err(past_end(pos, "header of a frame"));
                    }
                    let units = head.get(1).copied().unwrap_or(0);
                    let len = u64::from(units) * 512;
                    let size_field = u16_at(head, 2);
                    if len == 0 || len > xca::MAX_OUTPUT as u64 {
                        return Err(damaged(format!(
                            "the frame at offset {pos} says it unpacks to {len} bytes (1 to 65,536)"
                        )));
                    }
                    let packed = if stored {
                        if u64::from(size_field) != len % (1 << 16) {
                            return Err(damaged(format!(
                                "the frame at offset {pos} is stored as it is and gives two sizes: {len} and {size_field} bytes"
                            )));
                        }
                        len
                    } else {
                        u64::from(size_field)
                    };
                    if !stored && packed < algorithm.min_packed() {
                        return Err(damaged(format!(
                            "the frame at offset {pos} says it is {packed} bytes packed, less than the smallest frame"
                        )));
                    }
                    if u32_at(head, 20) != 0 {
                        return Err(damaged(format!(
                            "the header of the frame at offset {pos} has bytes 20..24 not zero"
                        )));
                    }
                    let data = pos + FRAME_HEADER;
                    let end = data + packed;
                    if end > file_bytes {
                        return Err(past_end(pos, "frame"));
                    }
                    if block.is_none() {
                        let mut record =
                            vec![0_u8; usize::try_from(SUM_BYTES + packed).unwrap_or(0)];
                        read_exact_at(reader, data - SUM_BYTES, &mut record)?;
                        unpacker
                            .unpack(&record, stored, len as usize, false, &mut scratch)
                            .map_err(|what| {
                                damaged(format!(
                                    "the frame at offset {pos} does not unpack: {what}"
                                ))
                            })?;
                        if scratch.get(..4) != Some(b"TAPE".as_slice()) {
                            return Err(damaged(
                                "the first frame of the compressed backup does not hold a TAPE block",
                            ));
                        }
                        let field = [
                            scratch.get(64).copied().unwrap_or(0),
                            scratch.get(65).copied().unwrap_or(0),
                        ];
                        let size = media::soft_filemark_bytes(field)
                            .filter(|size| (512..=65_536).contains(size) && size.is_power_of_two());
                        block = Some(size.ok_or_else(|| {
                            damaged("the TAPE block of the compressed backup gives no block size of 512 to 65,536 bytes")
                        })?);
                    }
                    index.push(Piece {
                        out: index.stream_bytes,
                        file: data,
                        len: len as u32,
                        kind: PieceKind::Frame {
                            packed: packed as u32,
                            stored,
                        },
                    })?;
                    index.frames += 1;
                    pos = end;
                }
                KIND_PAD => {
                    if head.len() < PAD_HEADER as usize {
                        return Err(past_end(pos, "header of padding"));
                    }
                    let end = pos + PAD_HEADER + u64::from(u16_at(head, 2));
                    if end > file_bytes {
                        return Err(past_end(pos, "padding"));
                    }
                    if head
                        .get(4..PAD_HEADER as usize)
                        .is_some_and(|rest| rest.iter().any(|b| *b != 0))
                        || block.is_none_or(|block| !end.is_multiple_of(block))
                    {
                        return Err(damaged(format!(
                            "the padding at offset {pos} does not end on a boundary of the block size or has a header not seen"
                        )));
                    }
                    pos = end;
                }
                KIND_INDEX => {
                    if head.len() < INDEX_HEADER as usize {
                        return Err(past_end(pos, "header of a seek index"));
                    }
                    let length = u64::from(u32_at(head, 0x20));
                    let end = pos + PAD_HEADER + length;
                    if end > file_bytes {
                        return Err(past_end(pos, "seek index"));
                    }
                    if !(INDEX_HEADER - PAD_HEADER + 16..=MAX_INDEX_BYTES).contains(&length) {
                        return Err(damaged(format!(
                            "the seek index at offset {pos} is {length} bytes long"
                        )));
                    }
                    let mut record = vec![0_u8; usize::try_from(PAD_HEADER + length).unwrap_or(0)];
                    read_exact_at(reader, pos, &mut record)?;
                    index.check_seek_index(&record, pos, set_start, block)?;
                    pos = end;
                }
                other => {
                    return Err(damaged(format!(
                        "the compressed backup has a record of kind {other:#04x} at offset {pos}, which the direct reader does not know"
                    )));
                }
            }
        }
        if block.is_none() {
            return Err(damaged("the compressed backup holds no frame"));
        }
        Ok(index)
    }

    fn check_seek_index(
        &self,
        record: &[u8],
        pos: u64,
        set_start: u64,
        block: Option<u64>,
    ) -> Result<(), OpenError> {
        let bad = |what: &str| damaged(format!("the seek index at offset {pos} {what}"));
        let total = record.len();
        let count = usize::try_from(u32_at(record, 0x1c)).unwrap_or(usize::MAX);
        let entries_end = count
            .checked_mul(16)
            .and_then(|bytes| bytes.checked_add(INDEX_HEADER as usize))
            .filter(|end| end.checked_add(16).is_some_and(|tail| tail <= total))
            .ok_or_else(|| bad("has more entries than room"))?;
        let head = record.get(0x18..INDEX_HEADER as usize);
        let tail = record.get(total - 16..);
        if record
            .get(1..0x18)
            .is_none_or(|bytes| bytes.iter().any(|b| *b != 0))
            || u16_at(record, 0x18) != 1
            || u16_at(record, 0x1a) != 1
            || head != tail
        {
            return Err(bad("has a header not seen"));
        }
        if block.is_none_or(|block| !(pos + total as u64).is_multiple_of(block)) {
            return Err(bad("does not end on a boundary of the block size"));
        }
        let entries = record
            .get(INDEX_HEADER as usize..entries_end)
            .unwrap_or_default();
        for entry in entries.as_chunks::<16>().0 {
            let offset = u64_at(entry, 0);
            let frame = u64_at(entry, 8);
            let found = self
                .pieces
                .binary_search_by_key(&(frame + FRAME_HEADER), |piece| piece.file)
                .ok()
                .and_then(|at| self.pieces.get(at))
                .filter(|piece| matches!(piece.kind, PieceKind::Frame { .. }));
            if found.is_none_or(|piece| Some(piece.out) != set_start.checked_add(offset)) {
                return Err(bad(&format!(
                    "names the frame at offset {frame} for the unpacked offset {offset} of the set, and there is no such frame"
                )));
            }
        }
        Ok(())
    }

    fn piece_at(&self, pos: u64, hint: usize) -> Option<usize> {
        let within = |at: usize| {
            self.pieces
                .get(at)
                .is_some_and(|piece| piece.out <= pos && pos - piece.out < u64::from(piece.len))
        };
        if within(hint) {
            return Some(hint);
        }
        if within(hint + 1) {
            return Some(hint + 1);
        }
        let at = self.pieces.partition_point(|piece| piece.out <= pos);
        let at = at.checked_sub(1)?;
        within(at).then_some(at)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct FrameSums {
    pub mismatched: u64,
    pub read: u64,
}

#[derive(Debug)]
struct Shared {
    index: FrameIndex,
    strict_sums: bool,
    mismatched: AtomicU64,
    damage: OnceLock<String>,
    unpacked: Vec<AtomicU64>,
}

impl Shared {
    fn new(index: FrameIndex, strict_sums: bool) -> Self {
        let words = index.pieces.len().div_ceil(64);
        Shared {
            index,
            strict_sums,
            mismatched: AtomicU64::new(0),
            damage: OnceLock::new(),
            unpacked: (0..words).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    fn mark(&self, piece: usize) -> bool {
        let bit = 1 << (piece % 64);
        self.unpacked
            .get(piece / 64)
            .is_some_and(|word| word.fetch_or(bit, Ordering::Relaxed) & bit == 0)
    }

    fn sums(&self) -> Option<FrameSums> {
        let mismatched = self.mismatched.load(Ordering::Relaxed);
        (mismatched > 0).then(|| FrameSums {
            mismatched,
            read: self
                .unpacked
                .iter()
                .map(|word| u64::from(word.load(Ordering::Relaxed).count_ones()))
                .sum(),
        })
    }

    fn is_unpacked(&self, piece: usize) -> bool {
        self.unpacked
            .get(piece / 64)
            .is_some_and(|word| word.load(Ordering::Relaxed) & (1 << (piece % 64)) != 0)
    }

    fn unpack_piece<R: Read + Seek>(
        &self,
        inner: &mut R,
        at: usize,
        unpacker: &mut Unpacker,
        record: &mut Vec<u8>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let Some(piece) = self.index.pieces.get(at) else {
            return Err(io::Error::other("no such frame"));
        };
        let PieceKind::Frame {
            packed: size,
            stored,
        } = piece.kind
        else {
            return Err(io::Error::other("not a frame"));
        };
        record.resize(SUM_BYTES as usize + size as usize, 0);
        read_exact_at(inner, piece.file - SUM_BYTES, record)?;
        let strict = self.strict_sums;
        match unpacker.unpack(record, stored, piece.len as usize, strict, out) {
            Ok(fits) => {
                if self.mark(at) && !fits {
                    self.mismatched.fetch_add(1, Ordering::Relaxed);
                }
                Ok(())
            }
            Err(what) => {
                let what = format!(
                    "the frame at offset {} of the compressed backup does not unpack: {what}",
                    piece.file - FRAME_HEADER
                );
                let _ = self.damage.set(what.clone());
                Err(io::Error::new(io::ErrorKind::InvalidData, what))
            }
        }
    }
}

struct Cached {
    piece: usize,
    used: u64,
    bytes: Vec<u8>,
}

pub struct CompressedReader<R> {
    inner: R,
    shared: Arc<Shared>,
    pos: u64,
    hint: usize,
    cache: Vec<Cached>,
    tick: u64,
    unpacker: Unpacker,
    record: Vec<u8>,
}

impl<R: Read + Seek> CompressedReader<R> {
    pub fn new(mut inner: R) -> Result<Self, OpenError> {
        let index = FrameIndex::build(&mut inner)?;
        let mut head = Self::over(inner, Shared::new(index, false));
        let major = crate::bak_direct::configured_version(&mut head).map(|(major, _)| major);
        let CompressedReader { inner, shared, .. } = head;
        let index = Arc::try_unwrap(shared)
            .map_err(|_| io::Error::other("the walk of the container is still in use"))?
            .index;
        let strict = major.is_some_and(|major| SUM_MAJORS.contains(&major));
        let mut reader = Self::over(inner, Shared::new(index, strict));
        if let Err(error) = reader.read_exact(&mut [0_u8; 4]) {
            return Err(reader.damage().map_or(OpenError::Io(error), damaged));
        }
        reader.pos = 0;
        Ok(reader)
    }

    fn over(inner: R, shared: Shared) -> Self {
        CompressedReader {
            inner,
            unpacker: Unpacker::new(shared.index.algorithm),
            shared: Arc::new(shared),
            pos: 0,
            hint: 0,
            cache: Vec::new(),
            tick: 0,
            record: Vec::new(),
        }
    }

    pub fn damage(&self) -> Option<String> {
        self.shared.damage.get().cloned()
    }

    pub fn summary(&self) -> Summary {
        let index = &self.shared.index;
        Summary {
            file_bytes: index.file_bytes,
            stream_bytes: index.stream_bytes,
            frames: index.frames,
            algorithm: index.algorithm,
        }
    }

    fn sibling(&self, inner: R) -> Self {
        CompressedReader {
            inner,
            shared: Arc::clone(&self.shared),
            pos: 0,
            hint: 0,
            cache: Vec::new(),
            tick: 0,
            unpacker: Unpacker::new(self.shared.index.algorithm),
            record: Vec::new(),
        }
    }

    fn frame(&mut self, at: usize) -> io::Result<usize> {
        self.tick += 1;
        if let Some(slot) = self.cache.iter().position(|cached| cached.piece == at) {
            if let Some(cached) = self.cache.get_mut(slot) {
                cached.used = self.tick;
            }
            return Ok(slot);
        }
        let slot = if self.cache.len() < CACHE_FRAMES {
            self.cache.push(Cached {
                piece: usize::MAX,
                used: 0,
                bytes: Vec::new(),
            });
            self.cache.len() - 1
        } else {
            self.cache
                .iter()
                .enumerate()
                .min_by_key(|(_, cached)| cached.used)
                .map_or(0, |(slot, _)| slot)
        };
        let Some(cached) = self.cache.get_mut(slot) else {
            return Err(io::Error::other("the frame cache lost a slot"));
        };
        cached.piece = usize::MAX;
        self.shared.unpack_piece(
            &mut self.inner,
            at,
            &mut self.unpacker,
            &mut self.record,
            &mut cached.bytes,
        )?;
        cached.piece = at;
        cached.used = self.tick;
        Ok(slot)
    }
}

impl CompressedReader<File> {
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(self.sibling(self.inner.try_clone()?))
    }
}

impl<R: Read + Seek> Read for CompressedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let index = &self.shared.index;
        if buf.is_empty() || self.pos >= index.stream_bytes {
            return Ok(0);
        }
        let Some(at) = index.piece_at(self.pos, self.hint) else {
            return Err(io::Error::other(
                "no record holds an offset inside the stream",
            ));
        };
        let Some(piece) = index.pieces.get(at).copied() else {
            return Err(io::Error::other(
                "no record holds an offset inside the stream",
            ));
        };
        self.hint = at;
        let offset = self.pos - piece.out;
        let left = u64::from(piece.len) - offset;
        let count = usize::try_from(left).map_or(buf.len(), |left| left.min(buf.len()));
        let Some(target) = buf.get_mut(..count) else {
            return Ok(0);
        };
        match piece.kind {
            PieceKind::Raw => read_exact_at(&mut self.inner, piece.file + offset, target)?,
            PieceKind::Frame { .. } => {
                let slot = self.frame(at)?;
                let from = offset as usize;
                let bytes = self
                    .cache
                    .get(slot)
                    .and_then(|cached| cached.bytes.get(from..from + count))
                    .ok_or_else(|| {
                        io::Error::other("an unpacked frame is shorter than its header says")
                    })?;
                target.copy_from_slice(bytes);
            }
        }
        self.pos += count as u64;
        Ok(count)
    }
}

impl<R: Read + Seek> Seek for CompressedReader<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(delta) => self.shared.index.stream_bytes.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
        };
        self.pos = target.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "seek before the start of the stream",
            )
        })?;
        Ok(self.pos)
    }
}

pub enum Backup {
    Plain(File),
    Compressed(CompressedReader<File>),
}

impl Backup {
    pub fn from_file(mut file: File) -> Result<Backup, OpenError> {
        if is_compressed(&mut file)? {
            return Ok(Backup::Compressed(CompressedReader::new(file)?));
        }
        file.seek(SeekFrom::Start(0))?;
        Ok(Backup::Plain(file))
    }

    pub fn open(path: &std::path::Path) -> Result<Backup, OpenError> {
        Backup::from_file(File::open(path)?)
    }

    pub fn try_clone(&self) -> io::Result<Backup> {
        Ok(match self {
            Backup::Plain(file) => Backup::Plain(file.try_clone()?),
            Backup::Compressed(reader) => Backup::Compressed(reader.try_clone()?),
        })
    }

    pub fn stream_bytes(&self) -> io::Result<u64> {
        match self {
            Backup::Plain(file) => Ok(file.metadata()?.len()),
            Backup::Compressed(reader) => Ok(reader.shared.index.stream_bytes),
        }
    }

    pub fn compressed(&self) -> Option<Summary> {
        match self {
            Backup::Plain(_) => None,
            Backup::Compressed(reader) => Some(reader.summary()),
        }
    }

    pub fn damage(&self) -> Option<String> {
        match self {
            Backup::Plain(_) => None,
            Backup::Compressed(reader) => reader.damage(),
        }
    }

    pub fn damage_probe(&self) -> io::Result<DamageProbe> {
        Ok(DamageProbe(match self {
            Backup::Plain(_) => None,
            Backup::Compressed(reader) => {
                Some((Arc::clone(&reader.shared), reader.inner.try_clone()?))
            }
        }))
    }
}

#[derive(Default)]
pub struct DamageProbe(Option<(Arc<Shared>, File)>);

impl DamageProbe {
    pub fn get(&self) -> Option<String> {
        self.0
            .as_ref()
            .and_then(|(shared, _)| shared.damage.get().cloned())
    }

    pub fn sums(&self) -> Option<FrameSums> {
        self.0.as_ref().and_then(|(shared, _)| shared.sums())
    }

    pub fn find(&self) -> Option<String> {
        let (shared, file) = self.0.as_ref()?;
        if let Some(found) = shared.damage.get() {
            return Some(found.clone());
        }
        let mut file = file;
        let mut unpacker = Unpacker::new(shared.index.algorithm);
        let (mut record, mut out) = (Vec::new(), Vec::new());
        for (at, piece) in shared.index.pieces.iter().enumerate() {
            if !matches!(piece.kind, PieceKind::Frame { .. }) || shared.is_unpacked(at) {
                continue;
            }
            if let Err(error) =
                shared.unpack_piece(&mut file, at, &mut unpacker, &mut record, &mut out)
            {
                return Some(
                    shared
                        .damage
                        .get()
                        .cloned()
                        .unwrap_or_else(|| error.to_string()),
                );
            }
        }
        None
    }
}

impl Read for Backup {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Backup::Plain(file) => file.read(buf),
            Backup::Compressed(reader) => reader.read(buf),
        }
    }
}

impl Seek for Backup {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match self {
            Backup::Plain(file) => file.seek(to),
            Backup::Compressed(reader) => reader.seek(to),
        }
    }
}
