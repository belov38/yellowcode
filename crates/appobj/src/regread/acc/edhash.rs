use ibschema::fields::FieldValue;
use ibschema::{DateTime, Numeric};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unobserved {
    Fraction,
}

type Result<T> = std::result::Result<T, Unobserved>;

#[derive(Debug, Clone, Copy)]
pub(crate) enum EdHashValue<'a> {
    Undefined,
    Null,
    Bool(bool),
    Number(&'a Numeric),
    Str(&'a str),
    Ref { table: u32, rrref: &'a [u8; 16] },
    Date(&'a DateTime),
}

impl<'a> EdHashValue<'a> {
    pub(crate) fn stored(v: Option<&'a FieldValue>) -> Option<Self> {
        Some(match v {
            Some(FieldValue::Undefined) => Self::Undefined,
            Some(FieldValue::Null) | None => Self::Null,
            Some(FieldValue::Bool(b)) => Self::Bool(*b),
            Some(FieldValue::Number(n)) => Self::Number(n),
            Some(FieldValue::String(s)) => Self::Str(s),
            Some(FieldValue::Ref { table, id }) => Self::Ref {
                table: *table,
                rrref: &id.0,
            },
            Some(FieldValue::Date(d)) => Self::Date(d),
            Some(_) => return None,
        })
    }
}

pub(crate) fn ed_hash<'a>(values: impl IntoIterator<Item = EdHashValue<'a>>) -> Result<i32> {
    let mut h: u32 = 0;
    for v in values {
        h = h.wrapping_mul(5).wrapping_add(value_hash(v)?);
    }
    Ok(h as i32)
}

fn value_hash(v: EdHashValue<'_>) -> Result<u32> {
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
        EdHashValue::Date(d) => seconds(d),
    })
}

fn seconds(d: &DateTime) -> u32 {
    let (y, m) = (u64::from(d.year.max(1)), usize::from(d.month.clamp(1, 12)));
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let past = y - 1;
    let days = past * 365 + past / 4 - past / 100
        + past / 400
        + before.get(m - 1).copied().unwrap_or(0)
        + u64::from(leap && m > 2)
        + u64::from(d.day.max(1))
        - 1;
    let time = u64::from(d.hour) * 3600 + u64::from(d.minute) * 60 + u64::from(d.second);
    (days * 86_400 + time) as u32
}

fn number_hash(n: &Numeric) -> Result<u32> {
    let digits = n.digits();
    let int_len = digits.len().saturating_sub(n.scale() as usize);
    let (int, frac) = digits.split_at(int_len);
    if frac.iter().any(|&d| d != 0) {
        return Err(Unobserved::Fraction);
    }
    let m = int
        .iter()
        .fold(0u32, |h, &d| h.wrapping_mul(10).wrapping_add(u32::from(d)));
    Ok(if n.is_negative() { m.wrapping_neg() } else { m })
}
