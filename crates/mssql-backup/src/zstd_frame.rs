use std::fmt;

pub const MAX_OUTPUT: usize = 65_536;
pub const MIN_PACKED: usize = 9;
const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const FORM_MASK: u8 = 0x3F;
const FORM: u8 = 0x20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    Magic,
    Form(u8),
    ContentSize(u64),
    Truncated,
    Block,
    Table,
    Bits,
    Distance,
    Overrun,
    Short(usize),
    Size,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Magic => f.write_str("the data is not a ZSTD frame"),
            Error::Form(descriptor) => write!(
                f,
                "the ZSTD frame has the descriptor {descriptor:#04x}, a form not seen in a backup"
            ),
            Error::ContentSize(size) => write!(
                f,
                "the ZSTD frame says its content is {size} bytes, not what the header of the frame says"
            ),
            Error::Truncated => f.write_str("the ZSTD frame ends early"),
            Error::Block => {
                f.write_str("the ZSTD frame has a block header the format does not have")
            }
            Error::Table => f.write_str("a coding table of the ZSTD frame is damaged"),
            Error::Bits => {
                f.write_str("a bit stream of the ZSTD frame does not end where its data does")
            }
            Error::Distance => f.write_str("a match reaches before the start of the frame"),
            Error::Overrun => f.write_str("the ZSTD frame holds more than its header says"),
            Error::Short(size) => write!(f, "the ZSTD frame holds {size} bytes only"),
            Error::Size => f.write_str("the size of the frame is 0 or more than 64 KiB"),
        }
    }
}

impl std::error::Error for Error {}

struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let (head, rest) = self.0.split_at_checked(count).ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, Error> {
        let (first, rest) = self.0.split_first().ok_or(Error::Truncated)?;
        self.0 = rest;
        Ok(*first)
    }

    fn number(&mut self, count: usize) -> Result<u64, Error> {
        Ok(little_endian(self.take(count)?))
    }
}

fn little_endian(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .take(8)
        .rev()
        .fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn high_bit(value: u32) -> u32 {
    31 - value.max(1).leading_zeros()
}

fn bits_at(data: &[u8], start: usize, count: u32) -> u32 {
    let from = start / 8;
    let window = match data.get(from..).and_then(|rest| rest.first_chunk::<8>()) {
        Some(bytes) => u64::from_le_bytes(*bytes),
        None => little_endian(data.get(from..).unwrap_or_default()),
    };
    ((window >> (start % 8)) & ((1_u64 << count) - 1)) as u32
}

struct Backward<'a> {
    data: &'a [u8],
    left: usize,
}

impl<'a> Backward<'a> {
    fn new(data: &'a [u8]) -> Result<Self, Error> {
        match data.last() {
            Some(last) if *last != 0 => Ok(Backward {
                data,
                left: (data.len() - 1) * 8 + high_bit(u32::from(*last)) as usize,
            }),
            _ => Err(Error::Bits),
        }
    }

    fn peek(&self, count: u32) -> u32 {
        match self.left.checked_sub(count as usize) {
            Some(start) => bits_at(self.data, start, count),
            None => bits_at(self.data, 0, self.left as u32) << (count - self.left as u32),
        }
    }

    fn skip(&mut self, count: u32) -> Result<(), Error> {
        self.left = self.left.checked_sub(count as usize).ok_or(Error::Bits)?;
        Ok(())
    }

    fn take(&mut self, count: u32) -> Result<u32, Error> {
        let value = self.peek(count);
        self.skip(count)?;
        Ok(value)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct State {
    symbol: u8,
    bits: u8,
    base: u16,
}

#[derive(Debug, Default)]
struct Fse {
    states: Vec<State>,
    accuracy: u32,
}

impl Fse {
    fn set_single(&mut self, symbol: u8) {
        self.accuracy = 0;
        self.states.clear();
        self.states.push(State {
            symbol,
            ..State::default()
        });
    }

    fn build(&mut self, counts: &[i16], accuracy: u32) -> Result<(), Error> {
        let size = 1_usize << accuracy;
        self.accuracy = accuracy;
        self.states.clear();
        self.states.resize(size, State::default());
        let mut next = [0_u32; 256];
        let mut high = size;
        for (symbol, count) in counts.iter().enumerate() {
            if *count == -1 {
                high = high.checked_sub(1).ok_or(Error::Table)?;
                self.states.get_mut(high).ok_or(Error::Table)?.symbol = symbol as u8;
            }
            *next.get_mut(symbol).ok_or(Error::Table)? = u32::from(count.unsigned_abs());
        }
        let step = (size >> 1) + (size >> 3) + 3;
        let mut at = 0;
        for (symbol, count) in counts.iter().enumerate() {
            for _ in 0..(*count).max(0) {
                if at >= high {
                    return Err(Error::Table);
                }
                self.states.get_mut(at).ok_or(Error::Table)?.symbol = symbol as u8;
                loop {
                    at = (at + step) & (size - 1);
                    if at < high || at == 0 {
                        break;
                    }
                }
            }
        }
        if at != 0 {
            return Err(Error::Table);
        }
        for state in &mut self.states {
            let count = next
                .get_mut(usize::from(state.symbol))
                .ok_or(Error::Table)?;
            let value = *count;
            *count += 1;
            let bits = accuracy.checked_sub(high_bit(value)).ok_or(Error::Table)?;
            state.bits = bits as u8;
            state.base = ((value << bits) as usize)
                .checked_sub(size)
                .and_then(|base| u16::try_from(base).ok())
                .ok_or(Error::Table)?;
        }
        Ok(())
    }

    fn read(
        &mut self,
        input: &mut Input<'_>,
        max_accuracy: u32,
        max_symbol: usize,
    ) -> Result<(), Error> {
        let data = input.0;
        let accuracy = bits_at(data, 0, 4) + 5;
        let mut used = 4_usize;
        if accuracy > max_accuracy {
            return Err(Error::Table);
        }
        let mut counts = [0_i16; 256];
        let mut symbol = 0_usize;
        let mut remaining = 1_i32 << accuracy;
        while remaining > 0 {
            if symbol > max_symbol {
                return Err(Error::Table);
            }
            let most = remaining as u32 + 1;
            let bits = high_bit(most) + 1;
            let low_mask = (1_u32 << (bits - 1)) - 1;
            let threshold = (1_u32 << bits) - 1 - most;
            let mut value = bits_at(data, used, bits);
            if value & low_mask < threshold {
                value &= low_mask;
                used += bits as usize - 1;
            } else {
                if value > low_mask {
                    value -= threshold;
                }
                used += bits as usize;
            }
            let count = value as i32 - 1;
            remaining -= count.abs();
            *counts.get_mut(symbol).ok_or(Error::Table)? = count as i16;
            symbol += 1;
            let mut zeros = if count == 0 { 3 } else { 0 };
            while zeros == 3 && used < data.len() * 8 {
                zeros = bits_at(data, used, 2);
                used += 2;
                symbol += zeros as usize;
            }
            if used > data.len() * 8 {
                return Err(Error::Truncated);
            }
        }
        if remaining != 0 || symbol > max_symbol + 1 {
            return Err(Error::Table);
        }
        input.take(used.div_ceil(8))?;
        self.build(counts.get(..symbol).ok_or(Error::Table)?, accuracy)
    }

    fn start(&self, bits: &mut Backward<'_>) -> Result<State, Error> {
        let at = bits.take(self.accuracy)?;
        self.states.get(at as usize).copied().ok_or(Error::Table)
    }

    fn after(&self, state: State, bits: &mut Backward<'_>) -> Result<State, Error> {
        let at = usize::from(state.base) + bits.take(u32::from(state.bits))? as usize;
        self.states.get(at).copied().ok_or(Error::Table)
    }
}

const MAX_CODE_BITS: u32 = 11;

#[derive(Debug, Default)]
struct Huffman {
    codes: Vec<(u8, u8)>,
    bits: u32,
}

impl Huffman {
    fn read(&mut self, input: &mut Input<'_>, scratch: &mut Fse) -> Result<(), Error> {
        let mut weights = [0_u8; 256];
        let mut count = 0_usize;
        let mut push = |weight: u8| -> Result<(), Error> {
            if count >= 255 {
                return Err(Error::Table);
            }
            *weights.get_mut(count).ok_or(Error::Table)? = weight;
            count += 1;
            Ok(())
        };
        let header = input.byte()?;
        if header >= 128 {
            let direct = usize::from(header) - 127;
            for (at, byte) in input.take(direct.div_ceil(2))?.iter().enumerate() {
                push(byte >> 4)?;
                if at * 2 + 1 < direct {
                    push(byte & 15)?;
                }
            }
        } else {
            let mut coded = Input(input.take(usize::from(header))?);
            scratch.read(&mut coded, 6, 255)?;
            let mut bits = Backward::new(coded.0)?;
            let mut state = scratch.start(&mut bits)?;
            let mut other = scratch.start(&mut bits)?;
            loop {
                push(state.symbol)?;
                if usize::from(state.bits) > bits.left {
                    push(other.symbol)?;
                    break;
                }
                let next = scratch.after(state, &mut bits)?;
                state = other;
                other = next;
            }
        }
        self.build(&mut weights, count)
    }

    fn build(&mut self, weights: &mut [u8; 256], count: usize) -> Result<(), Error> {
        let mut sum = 0_u32;
        for weight in weights.iter().take(count) {
            if u32::from(*weight) > MAX_CODE_BITS {
                return Err(Error::Table);
            }
            sum += (1 << *weight) >> 1;
        }
        if sum == 0 {
            return Err(Error::Table);
        }
        let bits = high_bit(sum) + 1;
        let left = (1_u32 << bits) - sum;
        if bits > MAX_CODE_BITS || !left.is_power_of_two() {
            return Err(Error::Table);
        }
        *weights.get_mut(count).ok_or(Error::Table)? = (high_bit(left) + 1) as u8;
        if !weights.iter().take(count + 1).any(|weight| *weight == 1) {
            return Err(Error::Table);
        }
        self.bits = bits;
        self.codes.clear();
        for weight in 1..=bits {
            for (symbol, _) in weights
                .iter()
                .enumerate()
                .take(count + 1)
                .filter(|(_, own)| u32::from(**own) == weight)
            {
                let filled = self.codes.len() + (1 << (weight - 1));
                self.codes
                    .resize(filled, (symbol as u8, (bits + 1 - weight) as u8));
            }
        }
        if self.codes.len() != 1 << bits {
            return Err(Error::Table);
        }
        Ok(())
    }

    fn decode(&self, data: &[u8], count: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        let mut bits = Backward::new(data)?;
        for _ in 0..count {
            let (symbol, length) = *self
                .codes
                .get(bits.peek(self.bits) as usize)
                .ok_or(Error::Table)?;
            bits.skip(u32::from(length))?;
            out.push(symbol);
        }
        if bits.left == 0 {
            Ok(())
        } else {
            Err(Error::Bits)
        }
    }
}

const LITERALS_DEFAULT: [i16; 36] = [
    4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1,
    -1, -1, -1, -1,
];
const OFFSETS_DEFAULT: [i16; 29] = [
    1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1,
];
const MATCHES_DEFAULT: [i16; 53] = [
    1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
];
const LITERALS_EXTRA: [u8; 20] = [
    1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
];
const MATCHES_EXTRA: [u8; 21] = [
    1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
];

fn lengths(first: u32, plain: u32, extra: &[u8]) -> Vec<(u32, u8)> {
    let mut codes: Vec<(u32, u8)> = (first..first + plain).map(|value| (value, 0)).collect();
    let mut value = first + plain;
    for bits in extra {
        codes.push((value, *bits));
        value += 1 << bits;
    }
    codes
}

struct Kind {
    default: &'static [i16],
    default_accuracy: u32,
    max_accuracy: u32,
    max_symbol: usize,
}

const LITERALS: Kind = Kind {
    default: &LITERALS_DEFAULT,
    default_accuracy: 6,
    max_accuracy: 9,
    max_symbol: 35,
};
const OFFSETS: Kind = Kind {
    default: &OFFSETS_DEFAULT,
    default_accuracy: 5,
    max_accuracy: 8,
    max_symbol: 31,
};
const MATCHES: Kind = Kind {
    default: &MATCHES_DEFAULT,
    default_accuracy: 6,
    max_accuracy: 9,
    max_symbol: 52,
};

impl Kind {
    fn table(&self, mode: u8, input: &mut Input<'_>, table: &mut Fse) -> Result<(), Error> {
        match mode {
            0 => table.build(self.default, self.default_accuracy),
            1 => {
                let symbol = input.byte()?;
                if usize::from(symbol) > self.max_symbol {
                    return Err(Error::Table);
                }
                table.set_single(symbol);
                Ok(())
            }
            2 => table.read(input, self.max_accuracy, self.max_symbol),
            _ if table.states.is_empty() => Err(Error::Table),
            _ => Ok(()),
        }
    }
}

pub struct Decoder {
    huffman: Huffman,
    weights: Fse,
    literal_lengths: Fse,
    offsets: Fse,
    match_lengths: Fse,
    literals: Vec<u8>,
    repeats: [usize; 3],
    literal_codes: Vec<(u32, u8)>,
    match_codes: Vec<(u32, u8)>,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder::new()
    }
}

fn append(out: &mut Vec<u8>, bytes: &[u8], size: usize) -> Result<(), Error> {
    if bytes.len() > size - out.len().min(size) {
        return Err(Error::Overrun);
    }
    out.extend_from_slice(bytes);
    Ok(())
}

impl Decoder {
    pub fn new() -> Self {
        Decoder {
            huffman: Huffman::default(),
            weights: Fse::default(),
            literal_lengths: Fse::default(),
            offsets: Fse::default(),
            match_lengths: Fse::default(),
            literals: Vec::new(),
            repeats: [1, 4, 8],
            literal_codes: lengths(0, 16, &LITERALS_EXTRA),
            match_codes: lengths(3, 32, &MATCHES_EXTRA),
        }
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
        let total = input.len();
        if input.get(..4) != Some(MAGIC.as_slice()) {
            return Err(Error::Magic);
        }
        let mut input = Input(input);
        input.take(4)?;
        let descriptor = input.byte()?;
        if descriptor & FORM_MASK != FORM {
            return Err(Error::Form(descriptor));
        }
        let content = match descriptor >> 6 {
            0 => input.number(1)?,
            1 => input.number(2)? + 256,
            2 => input.number(4)?,
            _ => input.number(8)?,
        };
        if content != size as u64 {
            return Err(Error::ContentSize(content));
        }
        out.reserve_exact(size);
        self.huffman.codes.clear();
        for table in [
            &mut self.literal_lengths,
            &mut self.offsets,
            &mut self.match_lengths,
        ] {
            table.states.clear();
        }
        self.repeats = [1, 4, 8];
        loop {
            let header = input.number(3)?;
            let length = (header >> 3) as usize;
            match header >> 1 & 3 {
                0 => append(out, input.take(length)?, size)?,
                1 => {
                    let byte = input.byte()?;
                    if length > size - out.len() {
                        return Err(Error::Overrun);
                    }
                    out.resize(out.len() + length, byte);
                }
                2 if length > size => return Err(Error::Block),
                2 => self.block(input.take(length)?, size, out)?,
                _ => return Err(Error::Block),
            }
            if header & 1 != 0 {
                break;
            }
        }
        if out.len() != size {
            return Err(Error::Short(out.len()));
        }
        Ok(total - input.0.len())
    }

    fn read_literals(&mut self, input: &mut Input<'_>, size: usize) -> Result<(), Error> {
        self.literals.clear();
        let first = *input.0.first().ok_or(Error::Truncated)?;
        let format = first >> 2 & 3;
        if first & 2 == 0 {
            let (header, shift) = match format {
                0 | 2 => (1, 3),
                1 => (2, 4),
                _ => (3, 4),
            };
            let count = (input.number(header)? >> shift) as usize;
            if count > size {
                return Err(Error::Overrun);
            }
            if first & 1 == 0 {
                self.literals.extend_from_slice(input.take(count)?);
            } else {
                self.literals.resize(count, input.byte()?);
            }
            return Ok(());
        }
        let (header, width) = match format {
            0 | 1 => (3, 10),
            2 => (4, 14),
            _ => (5, 18),
        };
        let sizes = input.number(header)? >> 4;
        let count = (sizes & ((1 << width) - 1)) as usize;
        let packed = (sizes >> width) as usize;
        if count > size {
            return Err(Error::Overrun);
        }
        let mut data = Input(input.take(packed)?);
        if first & 1 == 0 {
            self.huffman.read(&mut data, &mut self.weights)?;
        } else if self.huffman.codes.is_empty() {
            return Err(Error::Table);
        }
        if format == 0 {
            return self.huffman.decode(data.0, count, &mut self.literals);
        }
        let mut sizes = [0_usize; 3];
        for size in &mut sizes {
            *size = data.number(2)? as usize;
        }
        let quarter = count.div_ceil(4);
        let last = count.checked_sub(3 * quarter).ok_or(Error::Block)?;
        for size in sizes {
            self.huffman
                .decode(data.take(size)?, quarter, &mut self.literals)?;
        }
        self.huffman.decode(data.0, last, &mut self.literals)
    }

    fn block(&mut self, data: &[u8], size: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        let mut input = Input(data);
        self.read_literals(&mut input, size)?;
        let first = usize::from(input.byte()?);
        let count = match first {
            0..128 => first,
            128..255 => ((first - 128) << 8) + usize::from(input.byte()?),
            _ => input.number(2)? as usize + 0x7F00,
        };
        if count == 0 {
            if !input.0.is_empty() {
                return Err(Error::Block);
            }
            return append(out, &self.literals, size);
        }
        let modes = input.byte()?;
        if modes & 3 != 0 {
            return Err(Error::Block);
        }
        LITERALS.table(modes >> 6, &mut input, &mut self.literal_lengths)?;
        OFFSETS.table(modes >> 4 & 3, &mut input, &mut self.offsets)?;
        MATCHES.table(modes >> 2 & 3, &mut input, &mut self.match_lengths)?;
        let mut bits = Backward::new(input.0)?;
        let mut literal_state = self.literal_lengths.start(&mut bits)?;
        let mut offset_state = self.offsets.start(&mut bits)?;
        let mut match_state = self.match_lengths.start(&mut bits)?;
        let mut used = 0_usize;
        for left in (0..count).rev() {
            let offset_bits = u32::from(offset_state.symbol);
            let offset_value = (1_usize << offset_bits) + bits.take(offset_bits)? as usize;
            let code = |codes: &[(u32, u8)], state: State| {
                codes
                    .get(usize::from(state.symbol))
                    .copied()
                    .ok_or(Error::Table)
            };
            let (base, extra) = code(&self.match_codes, match_state)?;
            let match_length = (base + bits.take(u32::from(extra))?) as usize;
            let (base, extra) = code(&self.literal_codes, literal_state)?;
            let literal_length = (base + bits.take(u32::from(extra))?) as usize;
            if left > 0 {
                literal_state = self.literal_lengths.after(literal_state, &mut bits)?;
                match_state = self.match_lengths.after(match_state, &mut bits)?;
                offset_state = self.offsets.after(offset_state, &mut bits)?;
            }
            let literals = self
                .literals
                .get(used..used + literal_length)
                .ok_or(Error::Block)?;
            append(out, literals, size)?;
            used += literal_length;
            let offset = self.offset(offset_value, literal_length == 0)?;
            let start = out.len().checked_sub(offset).ok_or(Error::Distance)?;
            if match_length > size - out.len() {
                return Err(Error::Overrun);
            }
            if offset >= match_length {
                out.extend_from_within(start..start + match_length);
            } else {
                for at in start..start + match_length {
                    let byte = *out.get(at).ok_or(Error::Distance)?;
                    out.push(byte);
                }
            }
        }
        if bits.left != 0 {
            return Err(Error::Bits);
        }
        append(out, self.literals.get(used..).unwrap_or_default(), size)
    }

    fn offset(&mut self, value: usize, no_literals: bool) -> Result<usize, Error> {
        let [first, second, third] = self.repeats;
        let (offset, repeats) = match value + usize::from(no_literals && value <= 3) {
            _ if value > 3 => (value - 3, [value - 3, first, second]),
            1 => (first, [first, second, third]),
            2 => (second, [second, first, third]),
            3 => (third, [third, first, second]),
            _ => (first - 1, [first - 1, first, second]),
        };
        if offset == 0 {
            return Err(Error::Distance);
        }
        self.repeats = repeats;
        Ok(offset)
    }
}
