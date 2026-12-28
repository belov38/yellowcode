// Derived from bcdb 0.2.1, src/BcDb.Core/Records.cs, src/BcDb.Core/Values.cs and src/BcDb.Core/Scsu.cs. Copyright (c) 2026 Stefan Maron, MIT License; see crates/mssql-backup/LICENSE-BCDB-MIT.
use crate::{
    bak_bytes::{u8_at, u16_at},
    bak_read::{Error, PageBytes},
    bak_record::HEADER_SIZE,
    bak_values::{ColumnDef, SqlType},
};

pub const CD_FORMAT: u8 = 0x01;
const CD_VERSIONING: u8 = 0x02;
const CD_GHOST: u8 = 0x0C;
const CD_INDEX: u8 = 0x18;
const CD_LONG: u8 = 0x20;
const CD_KIND_BITS: u8 = 0x1C;
const CD_UNKNOWN_BITS: u8 = 0xC0;
const LONG_REGION_HEADER: u8 = 0x01;
const LONG_COMPLEX: u16 = 0x8000;
const CLUSTER_COLUMNS: usize = 30;

const CODE_NULL: u8 = 0x0;
const CODE_EMPTY: u8 = 0x1;
const CODE_SHORT_MAX: u8 = 0x9;
const CODE_LONG: u8 = 0xA;
const CODE_BIT_ONE: u8 = 0xB;
const CODE_DICTIONARY: u8 = 0xC;

const CI_VERSION: u8 = 0x01;
const CI_ANCHOR: u8 = 0x02;
const CI_DICTIONARY: u8 = 0x04;
const CI_UNKNOWN: u8 = 0xF8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CdKind {
    Row,
    Ghost,
    Index,
}

pub fn cd_kind(status: u8) -> Result<CdKind, Error> {
    if status & CD_FORMAT == 0 {
        return Err(Error::Inconsistent(
            "a record is not in the column-descriptor format",
        ));
    }
    if status & (CD_VERSIONING | CD_UNKNOWN_BITS) != 0 {
        return Err(Error::Compression(
            "a compressed record with row-version information or header bits that this reader does not know",
        ));
    }
    match status & CD_KIND_BITS {
        0 => Ok(CdKind::Row),
        CD_GHOST => Ok(CdKind::Ghost),
        CD_INDEX => Ok(CdKind::Index),
        _ => Err(Error::Compression(
            "a compressed record of a kind that this reader does not know",
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CdCell {
    Null,
    Bytes(Vec<u8>),
    Complex(Vec<u8>),
    BitOne,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageCompression {
    anchors: Option<Vec<CdCell>>,
    dictionary: Vec<Vec<u8>>,
    room: usize,
}

impl PageCompression {
    pub fn room(&self) -> usize {
        self.room
    }
}

fn cut() -> Error {
    Error::Inconsistent("a compressed record runs past its page or its own lengths")
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn u8(&mut self) -> Result<u8, Error> {
        let byte = u8_at(self.bytes, self.at).ok_or_else(cut)?;
        self.at += 1;
        Ok(byte)
    }

    fn u16(&mut self) -> Result<u16, Error> {
        let word = u16_at(self.bytes, self.at).ok_or_else(cut)?;
        self.at += 2;
        Ok(word)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self.at.checked_add(len).ok_or_else(cut)?;
        let part = self.bytes.get(self.at..end).ok_or_else(cut)?;
        self.at = end;
        Ok(part)
    }
}

const LONG_PREFIX: u8 = 0x80;

fn resolve(stored: &[u8], anchor: Option<&CdCell>) -> Result<Vec<u8>, Error> {
    let Some(CdCell::Bytes(anchor)) =
        anchor.filter(|cell| matches!(cell, CdCell::Bytes(bytes) if !bytes.is_empty()))
    else {
        return Ok(stored.to_vec());
    };
    let Some((&first, rest)) = stored.split_first() else {
        return Ok(anchor.clone());
    };
    let (prefix, suffix) = if first & LONG_PREFIX == 0 {
        (usize::from(first), rest)
    } else {
        let Some((&low, rest)) = rest.split_first() else {
            return Err(Error::Inconsistent(
                "the prefix length of a compressed value is cut off",
            ));
        };
        let length = (usize::from(first & !LONG_PREFIX) << 8) | usize::from(low);
        if length < usize::from(LONG_PREFIX) {
            return Err(Error::Compression(
                "a prefix length written in two bytes that fits one",
            ));
        }
        (length, rest)
    };
    let prefix = anchor.get(..prefix).ok_or(Error::Inconsistent(
        "a compressed value takes a longer prefix than its anchor has",
    ))?;
    let mut value = Vec::with_capacity(prefix.len() + suffix.len());
    value.extend_from_slice(prefix);
    value.extend_from_slice(suffix);
    Ok(value)
}

pub fn parse_record(
    bytes: &[u8],
    page: Option<&PageCompression>,
) -> Result<(Vec<CdCell>, usize), Error> {
    let mut cursor = Cursor { bytes, at: 0 };
    let status = cursor.u8()?;
    if status & CD_FORMAT == 0 {
        return Err(Error::Inconsistent(
            "a record is not in the column-descriptor format",
        ));
    }
    let first = cursor.u8()?;
    let columns = if first & 0x80 != 0 {
        (usize::from(first & 0x7F) << 8) | usize::from(cursor.u8()?)
    } else {
        usize::from(first)
    };
    let codes_bytes = cursor.take(columns.div_ceil(2))?;
    let codes: Vec<u8> = (0..columns)
        .map(|index| {
            let byte = codes_bytes.get(index / 2).copied().unwrap_or(0);
            if index.is_multiple_of(2) {
                byte & 0x0F
            } else {
                byte >> 4
            }
        })
        .collect();
    let clusters = columns.div_ceil(CLUSTER_COLUMNS);
    let cluster_lengths = cursor.take(clusters.saturating_sub(1))?.to_vec();
    let anchors = page.and_then(|page| page.anchors.as_deref());
    let mut cells: Vec<CdCell> = Vec::with_capacity(columns);
    let mut long_columns: Vec<usize> = Vec::new();
    let mut cluster_sum = 0_usize;
    for (index, code) in codes.iter().copied().enumerate() {
        if index > 0 && index % CLUSTER_COLUMNS == 0 {
            if cluster_lengths
                .get(index / CLUSTER_COLUMNS - 1)
                .copied()
                .map(usize::from)
                != Some(cluster_sum)
            {
                return Err(Error::Inconsistent(
                    "the short length of a cluster of a compressed record is not the sum of its codes",
                ));
            }
            cluster_sum = 0;
        }
        let anchor = anchors.and_then(|anchors| anchors.get(index));
        let cell = match code {
            CODE_NULL => CdCell::Null,
            CODE_EMPTY => CdCell::Bytes(resolve(&[], anchor)?),
            2..=CODE_SHORT_MAX => {
                let len = usize::from(code - 1);
                cluster_sum += len;
                CdCell::Bytes(resolve(cursor.take(len)?, anchor)?)
            }
            CODE_LONG => {
                long_columns.push(index);
                CdCell::Null
            }
            CODE_BIT_ONE => CdCell::BitOne,
            CODE_DICTIONARY => {
                cluster_sum += 1;
                let symbol = usize::from(cursor.u8()?);
                let entry = page.and_then(|page| page.dictionary.get(symbol)).ok_or(
                    Error::Inconsistent(
                        "a compressed record names a dictionary entry the page does not have",
                    ),
                )?;
                CdCell::Bytes(resolve(entry, anchor)?)
            }
            _ => {
                return Err(Error::Compression(
                    "a column descriptor code that this reader does not know",
                ));
            }
        };
        cells.push(cell);
    }
    if status & CD_LONG != 0 {
        if cursor.u8()? != LONG_REGION_HEADER {
            return Err(Error::Compression(
                "a long region of a compressed record with a header this reader does not know",
            ));
        }
        let count = usize::from(cursor.u16()?);
        if count != long_columns.len() {
            return Err(Error::Inconsistent(
                "the long region of a compressed record does not hold one value per long column",
            ));
        }
        let mut ends = Vec::with_capacity(count);
        for _ in 0..count {
            ends.push(cursor.u16()?);
        }
        cursor.take(clusters.saturating_sub(1))?;
        let base = cursor.at;
        let mut previous = 0_usize;
        for (column, raw) in long_columns.iter().zip(ends) {
            let end = usize::from(raw & !LONG_COMPLEX);
            let len = end.checked_sub(previous).ok_or(Error::Inconsistent(
                "the end offsets of the long region of a compressed record go backwards",
            ))?;
            let stored = bytes
                .get(base + previous..base + previous + len)
                .ok_or_else(cut)?;
            let anchor = anchors.and_then(|anchors| anchors.get(*column));
            let cell = if raw & LONG_COMPLEX != 0 {
                CdCell::Complex(stored.to_vec())
            } else {
                CdCell::Bytes(resolve(stored, anchor)?)
            };
            if let Some(slot) = cells.get_mut(*column) {
                *slot = cell;
            }
            previous = end;
        }
        cursor.at = base + previous;
    } else if !long_columns.is_empty() {
        return Err(Error::Inconsistent(
            "a compressed record has long columns and no long region",
        ));
    }
    Ok((cells, cursor.at))
}

pub fn parse_page_compression(page: &PageBytes) -> Result<PageCompression, Error> {
    let area = page.get(HEADER_SIZE..).ok_or_else(cut)?;
    let mut cursor = Cursor { bytes: area, at: 0 };
    let header = cursor.u8()?;
    if header & (CI_VERSION | CI_UNKNOWN) != 0 {
        return Err(Error::Compression(
            "the compression information of a page is of a version this reader does not know",
        ));
    }
    let _modifications = cursor.u16()?;
    let anchor_end = if header & CI_ANCHOR != 0 {
        Some(usize::from(cursor.u16()?))
    } else {
        None
    };
    let dictionary_end = if header & CI_DICTIONARY != 0 {
        Some(usize::from(cursor.u16()?))
    } else {
        None
    };
    let mut room = cursor.at;
    let anchors = match anchor_end {
        Some(end) => {
            let record = area.get(cursor.at..end).ok_or_else(cut)?;
            let (cells, used) = parse_record(record, None)?;
            if used != record.len() {
                return Err(Error::Inconsistent(
                    "the anchor record of a page does not end where the compression information says",
                ));
            }
            room = end;
            Some(cells)
        }
        None => None,
    };
    let mut dictionary = Vec::new();
    if let Some(end) = dictionary_end {
        let start = room;
        let block = area.get(start..end).ok_or_else(cut)?;
        let mut entries = Cursor {
            bytes: block,
            at: 0,
        };
        let count = usize::from(entries.u16()?);
        let mut previous = 2 + 2 * count;
        let mut offsets = Vec::with_capacity(count);
        for _ in 0..count {
            offsets.push(usize::from(entries.u16()?));
        }
        for offset in offsets {
            let entry = block.get(previous..offset).ok_or_else(cut)?;
            dictionary.push(entry.to_vec());
            previous = offset;
        }
        if previous != block.len() {
            return Err(Error::Inconsistent(
                "the dictionary of a page does not end where the compression information says",
            ));
        }
        room = end;
    }
    Ok(PageCompression {
        anchors,
        dictionary,
        room,
    })
}

fn numeric_width(precision: u8) -> usize {
    match precision {
        0..=9 => 5,
        10..=19 => 9,
        20..=28 => 13,
        _ => 17,
    }
}

fn refuse(_column: &ColumnDef, what: &'static str) -> Error {
    Error::Compression(what)
}

fn bad(column: &ColumnDef, what: &'static str) -> Error {
    Error::BadValue {
        column: column.name.clone(),
        what,
    }
}

fn compressed_int(bytes: &[u8], signed: bool, column: &ColumnDef) -> Result<i128, Error> {
    if bytes.len() > 8 {
        return Err(bad(column, "a compressed integer of more than eight bytes"));
    }
    let raw = bytes
        .iter()
        .fold(0_u64, |acc, byte| (acc << 8) | u64::from(*byte));
    if bytes.is_empty() || !signed {
        return Ok(i128::from(raw));
    }
    let bias = 1_i128 << (8 * bytes.len() - 1);
    Ok(i128::from(raw) - bias)
}

const FULL_GROUPS: usize = 12;

fn vardecimal(bytes: &[u8], scale: u8, column: &ColumnDef) -> Result<(bool, u128), Error> {
    let Some((&head, digits)) = bytes.split_first() else {
        return Ok((false, 0));
    };
    let negative = head & 0x80 == 0;
    let exponent = i32::from(head & 0x7F) - 64 + 1;
    let bits = 8 * digits.len();
    let groups = bits.div_ceil(10);
    let mut mantissa = 0_u128;
    let mut places = 0_i32;
    for group in 0..groups {
        let mut value = 0_u32;
        for bit in 0..10 {
            let index = group * 10 + bit;
            let set = index < bits
                && digits
                    .get(index / 8)
                    .is_some_and(|byte| (byte >> (7 - index % 8)) & 1 == 1);
            value = (value << 1) | u32::from(set);
        }
        if value > 999 {
            return Err(bad(
                column,
                "a group of digits of a compressed numeric above 999",
            ));
        }
        let (mut value, mut digits) = (value, 3);
        if group >= FULL_GROUPS {
            while digits > 0 && value % 10 == 0 {
                value /= 10;
                digits -= 1;
            }
        }
        if digits > 0 && places < 3 * i32::try_from(group).unwrap_or(i32::MAX) {
            return Err(bad(column, "a compressed numeric beyond 38 digits"));
        }
        mantissa = mantissa
            .checked_mul(10_u128.pow(digits))
            .and_then(|m| m.checked_add(u128::from(value)))
            .ok_or_else(|| bad(column, "a compressed numeric beyond 38 digits"))?;
        places += i32::try_from(digits).unwrap_or(i32::MAX);
    }
    let shift = exponent - places + i32::from(scale);
    let scaled = if shift >= 0 {
        10_u128
            .checked_pow(shift.unsigned_abs())
            .and_then(|power| mantissa.checked_mul(power))
            .ok_or_else(|| bad(column, "a compressed numeric beyond 38 digits"))?
    } else {
        let power = 10_u128.checked_pow(shift.unsigned_abs()).ok_or_else(|| {
            bad(
                column,
                "a compressed numeric with more fraction digits than its scale",
            )
        })?;
        if !mantissa.is_multiple_of(power) {
            return Err(bad(
                column,
                "a compressed numeric with more fraction digits than its scale",
            ));
        }
        mantissa / power
    };
    Ok((negative && scaled != 0, scaled))
}

fn unicode(bytes: &[u8], column: &ColumnDef) -> Result<Vec<u8>, Error> {
    if bytes.len().is_multiple_of(2) {
        return Ok(bytes.to_vec());
    }
    let units = scsu(bytes).map_err(|what| bad(column, what))?;
    Ok(units.iter().flat_map(|unit| unit.to_le_bytes()).collect())
}

const SCSU_STATIC: [u32; 8] = [
    0x0000, 0x0080, 0x0100, 0x0300, 0x2000, 0x2080, 0x2100, 0x3000,
];
const SCSU_DYNAMIC: [u32; 8] = [
    0x0080, 0x00C0, 0x0400, 0x0600, 0x0900, 0x3040, 0x30A0, 0xFF00,
];

fn scsu_window(index: u8) -> Result<u32, &'static str> {
    match index {
        0x01..=0x67 => Ok(u32::from(index) * 0x80),
        0x68..=0xA7 => Ok(u32::from(index) * 0x80 + 0xAC00),
        0xF9 => Ok(0x00C0),
        0xFA => Ok(0x0250),
        0xFB => Ok(0x0370),
        0xFC => Ok(0x0530),
        0xFD => Ok(0x3040),
        0xFE => Ok(0x30A0),
        0xFF => Ok(0xFF60),
        _ => Err("an SCSU window index that the standard reserves"),
    }
}

fn window_offset(windows: &[u32; 8], n: usize) -> Result<u32, &'static str> {
    windows
        .get(n)
        .copied()
        .ok_or("an SCSU window number above 7")
}

fn set_window(windows: &mut [u32; 8], n: usize, offset: u32) -> Result<(), &'static str> {
    *windows.get_mut(n).ok_or("an SCSU window number above 7")? = offset;
    Ok(())
}

fn push_code_point(out: &mut Vec<u16>, code_point: u32) -> Result<(), &'static str> {
    let ch =
        char::from_u32(code_point).ok_or("an SCSU character that is no Unicode scalar value")?;
    let mut units = [0_u16; 2];
    out.extend_from_slice(ch.encode_utf16(&mut units));
    Ok(())
}

pub fn scsu(bytes: &[u8]) -> Result<Vec<u16>, &'static str> {
    const TRUNCATED: &str = "an SCSU tag without the bytes it needs";
    let mut out = Vec::with_capacity(bytes.len());
    let mut dynamic = SCSU_DYNAMIC;
    let mut window = 0_usize;
    let mut unicode_mode = false;
    let mut at = 0_usize;
    let byte = |index: usize| bytes.get(index).copied().ok_or(TRUNCATED);
    while let Some(&c) = bytes.get(at) {
        if !unicode_mode {
            match c {
                0x80..=0xFF => {
                    push_code_point(
                        &mut out,
                        window_offset(&dynamic, window)? + u32::from(c) - 0x80,
                    )?;
                    at += 1;
                }
                0x00 | 0x09 | 0x0A | 0x0D | 0x20..=0x7F => {
                    out.push(u16::from(c));
                    at += 1;
                }
                0x01..=0x08 => {
                    let quoted = byte(at + 1)?;
                    let n = usize::from(c - 1);
                    let code_point = if quoted < 0x80 {
                        window_offset(&SCSU_STATIC, n)? + u32::from(quoted)
                    } else {
                        window_offset(&dynamic, n)? + u32::from(quoted) - 0x80
                    };
                    push_code_point(&mut out, code_point)?;
                    at += 2;
                }
                0x0B => {
                    let value = (u32::from(byte(at + 1)?) << 8) | u32::from(byte(at + 2)?);
                    window = (value >> 13) as usize;
                    set_window(&mut dynamic, window, 0x10000 + (value & 0x1FFF) * 0x80)?;
                    at += 3;
                }
                0x0E => {
                    out.push((u16::from(byte(at + 1)?) << 8) | u16::from(byte(at + 2)?));
                    at += 3;
                }
                0x0F => {
                    unicode_mode = true;
                    at += 1;
                }
                0x10..=0x17 => {
                    window = usize::from(c - 0x10);
                    at += 1;
                }
                0x18..=0x1F => {
                    window = usize::from(c - 0x18);
                    set_window(&mut dynamic, window, scsu_window(byte(at + 1)?)?)?;
                    at += 2;
                }
                _ => return Err("an SCSU tag that the standard reserves"),
            }
        } else {
            match c {
                0xE0..=0xE7 => {
                    unicode_mode = false;
                    window = usize::from(c - 0xE0);
                    at += 1;
                }
                0xE8..=0xEF => {
                    unicode_mode = false;
                    window = usize::from(c - 0xE8);
                    set_window(&mut dynamic, window, scsu_window(byte(at + 1)?)?)?;
                    at += 2;
                }
                0xF0 => {
                    out.push((u16::from(byte(at + 1)?) << 8) | u16::from(byte(at + 2)?));
                    at += 3;
                }
                0xF1 => {
                    let value = (u32::from(byte(at + 1)?) << 8) | u32::from(byte(at + 2)?);
                    unicode_mode = false;
                    window = (value >> 13) as usize;
                    set_window(&mut dynamic, window, 0x10000 + (value & 0x1FFF) * 0x80)?;
                    at += 3;
                }
                0xF2 => return Err("an SCSU tag that the standard reserves"),
                _ => {
                    out.push((u16::from(c) << 8) | u16::from(byte(at + 1)?));
                    at += 2;
                }
            }
        }
    }
    Ok(out)
}

pub fn uncompressed(stored: &[u8], column: &ColumnDef) -> Result<Vec<u8>, Error> {
    let width = usize::try_from(column.max_len).ok();
    let fixed_int = |signed: bool, bytes: usize| -> Result<Vec<u8>, Error> {
        let value = compressed_int(stored, signed, column)?;
        let fits = if signed {
            let half = 1_i128 << (8 * bytes - 1);
            (-half..half).contains(&value)
        } else {
            value < (1_i128 << (8 * bytes))
        };
        if !fits {
            return Err(bad(column, "a compressed integer beyond its type"));
        }
        Ok(value
            .to_le_bytes()
            .get(..bytes)
            .unwrap_or_default()
            .to_vec())
    };
    match column.ty {
        SqlType::TinyInt => fixed_int(false, 1),
        SqlType::SmallInt => fixed_int(true, 2),
        SqlType::Int => fixed_int(true, 4),
        SqlType::BigInt => fixed_int(true, 8),
        SqlType::Real | SqlType::Float => {
            let full = if column.ty == SqlType::Real { 4 } else { 8 };
            if stored.len() > full {
                return Err(bad(column, "a compressed float wider than its type"));
            }
            let mut value = vec![0_u8; full.saturating_sub(stored.len())];
            value.extend_from_slice(stored);
            Ok(value)
        }
        SqlType::Numeric { precision, scale } => {
            let (negative, magnitude) = vardecimal(stored, scale, column)?;
            let width = numeric_width(precision);
            let bytes = magnitude.to_le_bytes();
            if bytes
                .get(width - 1..)
                .is_some_and(|rest| rest.iter().any(|byte| *byte != 0))
            {
                return Err(bad(column, "a compressed numeric beyond its precision"));
            }
            let mut value = vec![u8::from(!negative)];
            value.extend_from_slice(
                bytes
                    .get(..width - 1)
                    .ok_or_else(|| bad(column, "a numeric width"))?,
            );
            Ok(value)
        }
        SqlType::DateTime => {
            let value = compressed_int(stored, true, column)?;
            let value = i64::try_from(value)
                .map_err(|_| bad(column, "a compressed datetime beyond its type"))?;
            let days = i32::try_from(value >> 32)
                .map_err(|_| bad(column, "a compressed datetime beyond its type"))?;
            let ticks = (value & 0xFFFF_FFFF) as u32;
            let mut out = ticks.to_le_bytes().to_vec();
            out.extend_from_slice(&days.to_le_bytes());
            Ok(out)
        }
        SqlType::Date | SqlType::Time(_) | SqlType::DateTime2(_) => {
            let full = match column.ty {
                SqlType::Date => 3,
                SqlType::Time(scale) => time_width(scale),
                SqlType::DateTime2(scale) => time_width(scale) + 3,
                _ => 0,
            };
            if stored.is_empty() {
                Ok(vec![0; full])
            } else {
                Ok(stored.to_vec())
            }
        }
        SqlType::UniqueIdentifier => Ok(stored.to_vec()),
        SqlType::Binary => {
            let Some(width) = width else {
                return Err(bad(column, "a binary column without a width"));
            };
            if stored.len() > width {
                return Err(bad(column, "a value longer than its column"));
            }
            let mut value = stored.to_vec();
            value.resize(width, 0);
            Ok(value)
        }
        SqlType::VarBinary | SqlType::VarChar => Ok(stored.to_vec()),
        SqlType::Char => {
            let Some(width) = width else {
                return Err(bad(column, "a char column without a width"));
            };
            if stored.len() > width {
                return Err(bad(column, "a value longer than its column"));
            }
            let mut value = stored.to_vec();
            value.resize(width, b' ');
            Ok(value)
        }
        SqlType::NVarChar if column.max_len < 0 => Ok(stored.to_vec()),
        SqlType::NVarChar => unicode(stored, column),
        SqlType::NChar => {
            let Some(width) = width else {
                return Err(bad(column, "an nchar column without a width"));
            };
            let mut value = unicode(stored, column)?;
            if value.len() > width {
                return Err(bad(column, "a value longer than its column"));
            }
            while value.len() < width {
                value.extend_from_slice(&0x0020_u16.to_le_bytes());
            }
            Ok(value)
        }
        SqlType::Bit => Err(bad(column, "stored bytes in a compressed bit column")),
        SqlType::Money
        | SqlType::SmallMoney
        | SqlType::SmallDateTime
        | SqlType::Text
        | SqlType::NText
        | SqlType::Image => Err(refuse(
            column,
            "a compressed value of a type whose compressed form this reader does not know (money, smallmoney, smalldatetime, text, ntext, image)",
        )),
        SqlType::Unsupported(_) => Err(refuse(
            column,
            "a compressed value of a type that is not read",
        )),
    }
}

fn time_width(scale: u8) -> usize {
    match scale {
        0..=2 => 3,
        3..=4 => 4,
        _ => 5,
    }
}
