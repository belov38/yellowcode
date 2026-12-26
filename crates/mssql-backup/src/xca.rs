use std::fmt;

pub const MAX_OUTPUT: usize = 65_536;
pub const TABLE_BYTES: usize = 256;
const TABLE_BITS: u32 = 15;
const END_SYMBOL: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    Table,
    Truncated,
    BadCode,
    Distance,
    Overrun,
    NoEnd,
    Size,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Error::Table => "the Huffman code lengths are oversubscribed",
            Error::Truncated => "the compressed data ends early",
            Error::BadCode => "the compressed data holds a code the table does not have",
            Error::Distance => "a match reaches before the start of the frame",
            Error::Overrun => "a match runs past the end of the frame",
            Error::NoEnd => "the end-of-data symbol does not follow the last byte of the frame",
            Error::Size => "the size of the frame is 0 or more than 64 KiB",
        })
    }
}

impl std::error::Error for Error {}

pub struct Decoder {
    table: Vec<u16>,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder::new()
    }
}

struct Bits<'a> {
    input: &'a [u8],
    pos: usize,
    next: u32,
    extra: i32,
}

impl<'a> Bits<'a> {
    fn new(input: &'a [u8], pos: usize) -> Result<Self, Error> {
        let high = word(input, pos)?;
        let low = word(input, pos + 2)?;
        Ok(Bits {
            input,
            pos: pos + 4,
            next: (high << 16) | low,
            extra: 16,
        })
    }

    fn peek(&self, bits: u32) -> u32 {
        self.next >> (32 - bits)
    }

    fn skip(&mut self, bits: u32) -> Result<(), Error> {
        self.next <<= bits;
        self.extra -= bits as i32;
        if self.extra < 0 {
            self.next |= word(self.input, self.pos)? << self.extra.unsigned_abs();
            self.pos += 2;
            self.extra += 16;
        }
        Ok(())
    }

    fn byte(&mut self) -> Result<u32, Error> {
        let byte = *self.input.get(self.pos).ok_or(Error::Truncated)?;
        self.pos += 1;
        Ok(u32::from(byte))
    }

    fn word(&mut self) -> Result<u32, Error> {
        let value = word(self.input, self.pos)?;
        self.pos += 2;
        Ok(value)
    }

    fn dword(&mut self) -> Result<u32, Error> {
        let bytes: [u8; 4] = self
            .input
            .get(self.pos..self.pos + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or(Error::Truncated)?;
        self.pos += 4;
        Ok(u32::from_le_bytes(bytes))
    }
}

fn word(input: &[u8], pos: usize) -> Result<u32, Error> {
    match input.get(pos..pos + 2) {
        Some(&[low, high]) => Ok(u32::from(u16::from_le_bytes([low, high]))),
        _ => Err(Error::Truncated),
    }
}

impl Decoder {
    pub fn new() -> Self {
        Decoder {
            table: vec![0; 1 << TABLE_BITS],
        }
    }

    fn build(&mut self, lengths: &[u8]) -> Result<(), Error> {
        let mut code = 0_usize;
        for length in 1..=TABLE_BITS {
            for symbol in 0..512_usize {
                let byte = *lengths.get(symbol / 2).ok_or(Error::Truncated)?;
                let nibble = if symbol % 2 == 0 {
                    byte & 15
                } else {
                    byte >> 4
                };
                if u32::from(nibble) != length {
                    continue;
                }
                let span = 1_usize << (TABLE_BITS - length);
                let entries = self.table.get_mut(code..code + span).ok_or(Error::Table)?;
                entries.fill(((symbol as u16) << 4) | length as u16);
                code += span;
            }
        }
        if let Some(rest) = self.table.get_mut(code..) {
            rest.fill(0);
        }
        Ok(())
    }

    fn symbol(&self, bits: &Bits<'_>) -> Result<(usize, u32), Error> {
        let entry = *self
            .table
            .get(bits.peek(TABLE_BITS) as usize)
            .ok_or(Error::BadCode)?;
        if entry == 0 {
            return Err(Error::BadCode);
        }
        Ok((usize::from(entry >> 4), u32::from(entry & 15)))
    }

    pub fn decompress(
        &mut self,
        input: &[u8],
        size: usize,
        out: &mut Vec<u8>,
    ) -> Result<usize, Error> {
        out.clear();
        if size == 0 || size > MAX_OUTPUT {
            return Err(Error::Size);
        }
        self.build(input.get(..TABLE_BYTES).ok_or(Error::Truncated)?)?;
        out.reserve(size);
        let mut bits = Bits::new(input, TABLE_BYTES)?;
        while out.len() < size {
            let (symbol, length) = self.symbol(&bits)?;
            bits.skip(length)?;
            if symbol < END_SYMBOL {
                out.push(symbol as u8);
                continue;
            }
            let packed = symbol - END_SYMBOL;
            let mut match_length = (packed & 15) as u32;
            let distance_bits = (packed >> 4) as u32;
            if match_length == 15 {
                match_length = bits.byte()?;
                if match_length == 255 {
                    match_length = bits.word()?;
                    if match_length == 0 {
                        match_length = bits.dword()?;
                    }
                    match_length = match_length.checked_sub(15).ok_or(Error::BadCode)?;
                }
                match_length = match_length.checked_add(15).ok_or(Error::Overrun)?;
            }
            let match_length = usize::try_from(match_length)
                .ok()
                .and_then(|length| length.checked_add(3))
                .ok_or(Error::Overrun)?;
            let mut distance = 1_usize << distance_bits;
            if distance_bits > 0 {
                distance |= bits.peek(distance_bits) as usize;
                bits.skip(distance_bits)?;
            }
            if distance > out.len() {
                return Err(Error::Distance);
            }
            if match_length > size - out.len() {
                return Err(Error::Overrun);
            }
            let start = out.len() - distance;
            if distance >= match_length {
                out.extend_from_within(start..start + match_length);
            } else {
                for at in start..start + match_length {
                    let byte = *out.get(at).ok_or(Error::Distance)?;
                    out.push(byte);
                }
            }
        }
        let (symbol, length) = self.symbol(&bits).map_err(|_| Error::NoEnd)?;
        if symbol != END_SYMBOL {
            return Err(Error::NoEnd);
        }
        let rest = bits.extra - length as i32;
        Ok(if rest < 0 { bits.pos + 2 } else { bits.pos })
    }
}
