pub(crate) const SIGNATURE: [u8; 3] = [0x0E, 0xFE, 0xFF];

const STATIC: [u32; 8] = [
    0x0000, 0x0080, 0x0100, 0x0300, 0x2000, 0x2080, 0x2100, 0x3000,
];

const DYNAMIC: [u32; 8] = [
    0x0080, 0x00C0, 0x0400, 0x0600, 0x0900, 0x3040, 0x30A0, 0xFF00,
];

fn window_offset(x: u8) -> Option<u32> {
    Some(match x {
        0x01..=0x67 => u32::from(x) * 0x80,
        0x68..=0xA7 => u32::from(x) * 0x80 + 0xAC00,
        0xF9 => 0x00C0,
        0xFA => 0x0250,
        0xFB => 0x0370,
        0xFC => 0x0530,
        0xFD => 0x3040,
        0xFE => 0x30A0,
        0xFF => 0xFF60,
        _ => return None,
    })
}

fn extended(hi: u8, lo: u8) -> (usize, u32) {
    let window = usize::from(hi >> 5);
    let offset = 0x10000 + (((u32::from(hi & 0x1F) << 8) | u32::from(lo)) << 7);
    (window, offset)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<String, String> {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let push = |cp: u32, units: &mut Vec<u16>| {
        if let Some(c) = char::from_u32(cp) {
            let mut buf = [0u16; 2];
            units.extend_from_slice(c.encode_utf16(&mut buf));
        } else if cp <= 0xFFFF {
            units.push(cp as u16);
        }
    };
    let mut dynamic = DYNAMIC;
    let mut active = 0usize;
    let mut unicode = false;
    let mut i = 0usize;
    let at = |i: usize| -> Result<u8, String> {
        bytes
            .get(i)
            .copied()
            .ok_or_else(|| format!("SCSU text ends inside a tag at byte {i}"))
    };
    while i < bytes.len() {
        let b = bytes[i];
        if unicode {
            match b {
                0xE0..=0xE7 => {
                    active = usize::from(b - 0xE0);
                    unicode = false;
                    i += 1;
                }
                0xE8..=0xEF => {
                    let x = at(i + 1)?;
                    let n = usize::from(b - 0xE8);
                    dynamic[n] = window_offset(x)
                        .ok_or_else(|| format!("a reserved window at byte {}", i + 1))?;
                    active = n;
                    unicode = false;
                    i += 2;
                }
                0xF0 => {
                    let unit = u16::from_be_bytes([at(i + 1)?, at(i + 2)?]);
                    units.push(unit);
                    i += 3;
                }
                0xF1 => {
                    let (n, offset) = extended(at(i + 1)?, at(i + 2)?);
                    dynamic[n] = offset;
                    active = n;
                    unicode = false;
                    i += 3;
                }
                0xF2 => return Err(format!("a reserved tag at byte {i}")),
                _ => {
                    let unit = u16::from_be_bytes([b, at(i + 1)?]);
                    units.push(unit);
                    i += 2;
                }
            }
            continue;
        }
        match b {
            0x00 | 0x09 | 0x0A | 0x0D | 0x20..=0x7F => {
                units.push(u16::from(b));
                i += 1;
            }
            0x80..=0xFF => {
                push(dynamic[active] + u32::from(b - 0x80), &mut units);
                i += 1;
            }
            0x01..=0x08 => {
                let n = usize::from(b - 0x01);
                let x = at(i + 1)?;
                let cp = if x < 0x80 {
                    STATIC[n] + u32::from(x)
                } else {
                    dynamic[n] + u32::from(x - 0x80)
                };
                push(cp, &mut units);
                i += 2;
            }
            0x0B => {
                let (n, offset) = extended(at(i + 1)?, at(i + 2)?);
                dynamic[n] = offset;
                active = n;
                i += 3;
            }
            0x0E => {
                let unit = u16::from_be_bytes([at(i + 1)?, at(i + 2)?]);
                units.push(unit);
                i += 3;
            }
            0x0F => {
                unicode = true;
                i += 1;
            }
            0x10..=0x17 => {
                active = usize::from(b - 0x10);
                i += 1;
            }
            0x18..=0x1F => {
                let x = at(i + 1)?;
                let n = usize::from(b - 0x18);
                dynamic[n] = window_offset(x)
                    .ok_or_else(|| format!("a reserved window at byte {}", i + 1))?;
                active = n;
                i += 2;
            }
            _ => return Err(format!("a reserved tag at byte {i}")),
        }
    }
    String::from_utf16(&units).map_err(|_| "SCSU text with an unpaired surrogate".to_string())
}
