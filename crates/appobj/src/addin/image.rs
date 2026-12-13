pub(crate) const EAN13_WIDTH: u32 = 109;

pub(crate) fn code39_width(n: usize) -> u32 {
    let n = u32::try_from(n).unwrap_or(u32::MAX / 32);
    (n.saturating_add(2)).saturating_mul(16).saturating_sub(1)
}

pub(crate) fn ean13_check(digits: &[u8]) -> u8 {
    let sum: u32 = digits
        .iter()
        .take(12)
        .enumerate()
        .map(|(i, d)| u32::from(*d) * if i % 2 == 0 { 1 } else { 3 })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

const L: [u8; 10] = [
    0b0001101, 0b0011001, 0b0010011, 0b0111101, 0b0100011, 0b0110001, 0b0101111, 0b0111011,
    0b0110111, 0b0001011,
];
const G: [u8; 10] = [
    0b0100111, 0b0110011, 0b0011011, 0b0100001, 0b0011101, 0b0111001, 0b0000101, 0b0010001,
    0b0001001, 0b0010111,
];
const R: [u8; 10] = [
    0b1110010, 0b1100110, 0b1101100, 0b1000010, 0b1011100, 0b1001110, 0b1010000, 0b1000100,
    0b1001000, 0b1110100,
];
const PARITY: [u8; 10] = [
    0b000000, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110,
    0b011010,
];

pub(crate) fn ean13_modules(digits: &[u8; 13]) -> [bool; 95] {
    let mut m = [false; 95];
    let mut at = 0;
    let mut put = |bits: u8, n: u32, m: &mut [bool; 95]| {
        for k in (0..n).rev() {
            if let Some(slot) = m.get_mut(at) {
                *slot = bits >> k & 1 == 1;
            }
            at += 1;
        }
    };
    put(0b101, 3, &mut m);
    let at = |table: &[u8; 10], d: u8| table.get(usize::from(d % 10)).copied().unwrap_or(0);
    let parity = at(&PARITY, digits[0]);
    for (i, d) in digits.iter().skip(1).take(6).enumerate() {
        let set = if parity >> (5 - i) & 1 == 1 { &G } else { &L };
        put(at(set, *d), 7, &mut m);
    }
    put(0b01010, 5, &mut m);
    for d in digits.iter().skip(7) {
        put(at(&R, *d), 7, &mut m);
    }
    put(0b101, 3, &mut m);
    m
}

const DIGITS: [[u8; 9]; 10] = [
    [0x1E, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x33, 0x1E],
    [0x0C, 0x1C, 0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3F],
    [0x1E, 0x33, 0x03, 0x03, 0x06, 0x0C, 0x18, 0x30, 0x3F],
    [0x1E, 0x33, 0x03, 0x03, 0x0E, 0x03, 0x03, 0x33, 0x1E],
    [0x06, 0x0E, 0x1E, 0x36, 0x36, 0x3F, 0x06, 0x06, 0x06],
    [0x3F, 0x30, 0x30, 0x3E, 0x03, 0x03, 0x03, 0x33, 0x1E],
    [0x0E, 0x18, 0x30, 0x3E, 0x33, 0x33, 0x33, 0x33, 0x1E],
    [0x3F, 0x03, 0x03, 0x06, 0x06, 0x0C, 0x0C, 0x18, 0x18],
    [0x1E, 0x33, 0x33, 0x33, 0x1E, 0x33, 0x33, 0x33, 0x1E],
    [0x1E, 0x33, 0x33, 0x33, 0x1F, 0x03, 0x03, 0x06, 0x1C],
];

pub(crate) struct Canvas {
    pub width: u32,
    pub height: u32,
    pixels: Vec<bool>,
}

impl Canvas {
    pub(crate) fn new(width: u32, height: u32) -> Canvas {
        let n = usize::try_from(u64::from(width) * u64::from(height)).unwrap_or(0);
        Canvas {
            width,
            height,
            pixels: vec![false; n],
        }
    }

    fn set(&mut self, x: i64, y: i64) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let i = y as u64 * u64::from(self.width) + x as u64;
        if let Some(p) = usize::try_from(i).ok().and_then(|i| self.pixels.get_mut(i)) {
            *p = true;
        }
    }

    fn digit(&mut self, d: u8, x: i64, top: i64) {
        let Some(glyph) = DIGITS.get(usize::from(d % 10)) else {
            return;
        };
        for (dy, row) in glyph.iter().enumerate() {
            for dx in 0..6 {
                if row >> (5 - dx) & 1 == 1 {
                    self.set(x + dx, top + dy as i64);
                }
            }
        }
    }
}

pub(crate) fn draw_ean13(digits: &[u8; 13], width: u32, height: u32) -> Canvas {
    let mut c = Canvas::new(width, height);
    let left = i64::from(width.saturating_sub(EAN13_WIDTH) / 2);
    let bars = left + 6;
    let h = i64::from(height);
    let modules = ean13_modules(digits);
    for (i, bar) in modules.iter().enumerate() {
        if !bar {
            continue;
        }
        let guard = i < 3 || (45..50).contains(&i);
        let bottom = if guard { h - 11 } else { h - 13 };
        for y in 0..bottom {
            c.set(bars + i as i64, y);
        }
    }
    let top = h - 11;
    c.digit(digits[0], bars - 8, top);
    for (i, d) in digits.iter().skip(1).take(6).enumerate() {
        c.digit(*d, bars + 2 + 7 * i as i64, top);
    }
    for (i, d) in digits.iter().skip(7).enumerate() {
        c.digit(*d, bars + 49 + 7 * i as i64, top);
    }
    c
}

pub(crate) fn png(c: &Canvas) -> Result<Vec<u8>, String> {
    let w = usize::try_from(c.width).map_err(|e| e.to_string())?;
    let mut raw = Vec::with_capacity((w + 1) * c.pixels.len().checked_div(w).unwrap_or(0));
    for row in c.pixels.chunks(w.max(1)) {
        raw.push(0);
        raw.extend(row.iter().map(|b| u8::from(*b)));
    }
    let deflated = zraw::deflate(&raw, 9).map_err(|e| e.to_string())?;
    let mut zlib = Vec::with_capacity(deflated.len() + 6);
    zlib.extend_from_slice(&[0x78, 0xDA]);
    zlib.extend_from_slice(&deflated);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&c.width.to_be_bytes());
    ihdr.extend_from_slice(&c.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 3, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"PLTE", &[0xFF, 0xFF, 0xFF, 0, 0, 0]);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(out.get(start..).unwrap_or_default());
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for b in data {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for x in chunk {
            a += u32::from(*x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}
