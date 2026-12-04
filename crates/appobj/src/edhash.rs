use onecd::Numeric;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotObserved(pub &'static str);

#[derive(Debug, Clone, Copy)]
pub enum EdHashValue<'a> {
    Undefined,
    Null,
    Bool(bool),
    Number(&'a Numeric),
    Str(&'a str),
    Ref { table: u32, rrref: &'a [u8; 16] },
    Date,
}

pub fn ed_hash<'a>(values: impl IntoIterator<Item = EdHashValue<'a>>) -> Result<i32, NotObserved> {
    let mut h: u32 = 0;
    for v in values {
        h = h.wrapping_mul(5).wrapping_add(value_hash(v)?);
    }
    Ok(h as i32)
}

fn value_hash(v: EdHashValue<'_>) -> Result<u32, NotObserved> {
    Ok(match v {
        EdHashValue::Undefined => 0x7FFF_FFFF,
        EdHashValue::Null => 0x7FFF_FFFE,
        EdHashValue::Bool(b) => 0x7FFF_FFFC + u32::from(b),
        EdHashValue::Number(n) => number_hash(n)?,
        EdHashValue::Str(s) => s
            .encode_utf16()
            .fold(0u32, |h, u| h.wrapping_mul(37).wrapping_add(u32::from(u))),
        EdHashValue::Ref { table, rrref } => {
            let [a0, a1, a2, a3, _, _, _, _, _, _, _, _, d0, d1, d2, d3] = *rrref;
            let a = u32::from_le_bytes([a0, a1, a2, a3]);
            let d = u32::from_le_bytes([d0, d1, d2, d3]);
            table
                .wrapping_add(a.wrapping_mul(5))
                .wrapping_add(d.wrapping_mul(25))
        }
        EdHashValue::Date => {
            return Err(NotObserved("EDHash of a date value (not observed)"));
        }
    })
}

fn number_hash(n: &Numeric) -> Result<u32, NotObserved> {
    let digits = n.digits();
    let int_len = digits.len().saturating_sub(n.scale() as usize);
    let (int, frac) = digits.split_at(int_len);
    if frac.iter().any(|&d| d != 0) {
        return Err(NotObserved(
            "EDHash of a number with a fraction (not observed)",
        ));
    }
    let m = int
        .iter()
        .fold(0u32, |h, &d| h.wrapping_mul(10).wrapping_add(u32::from(d)));
    Ok(if n.is_negative() { m.wrapping_neg() } else { m })
}
