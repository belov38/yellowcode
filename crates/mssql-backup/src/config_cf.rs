use std::{collections::HashSet, io::Write};
use v8cont::{DataSource, V8Time};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid SQL configuration: {0}")]
    Invalid(&'static str),
    #[error("unsupported SQL configuration: {0}")]
    Unsupported(&'static str),
    #[error("configuration container: {0}")]
    Container(#[from] v8cont::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CfView {
    #[default]
    Applied,
    Stored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CfOptions {
    pub view: CfView,
}

#[derive(Debug, Clone)]
pub struct ConfigRow {
    pub name: String,
    pub creation: String,
    pub modified: String,
    pub attributes: i64,
    pub part_no: i64,
    pub data_size: u64,
    pub stored_size: u64,
}

fn number(bytes: &[u8], start: usize, end: usize) -> Result<u32, Error> {
    let digits = bytes
        .get(start..end)
        .ok_or(Error::Invalid("truncated timestamp"))?;
    digits.iter().try_fold(0_u32, |value, &digit| {
        if !digit.is_ascii_digit() {
            return Err(Error::Invalid("invalid timestamp digit"));
        }
        Ok(value * 10 + u32::from(digit - b'0'))
    })
}

pub(crate) fn timestamp(value: &str, year_offset: i32) -> Result<V8Time, Error> {
    let bytes = value.as_bytes();
    if bytes.len() < 19
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(b'T' | b' '))
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return Err(Error::Invalid("timestamp must be an ISO civil date"));
    }
    let year = i32::try_from(number(bytes, 0, 4)?)
        .map_err(|_| Error::Invalid("invalid timestamp year"))?
        .checked_sub(year_offset)
        .ok_or(Error::Invalid("timestamp year overflow"))?;
    let base = V8Time::from_civil(
        year,
        number(bytes, 5, 7)?,
        number(bytes, 8, 10)?,
        number(bytes, 11, 13)?,
        number(bytes, 14, 16)?,
        number(bytes, 17, 19)?,
    )
    .ok_or(Error::Invalid("invalid timestamp date"))?;
    let fraction = if bytes.len() == 19 {
        0
    } else {
        if bytes.get(19) != Some(&b'.') || !(21..=27).contains(&bytes.len()) {
            return Err(Error::Invalid("invalid timestamp fraction"));
        }
        let digits = bytes
            .get(20..)
            .ok_or(Error::Invalid("invalid timestamp fraction"))?;
        let mut ticks = 0_u32;
        for (index, &digit) in digits.iter().enumerate() {
            if !digit.is_ascii_digit() {
                return Err(Error::Invalid("invalid timestamp fraction"));
            }
            if index < 4 {
                ticks = ticks * 10 + u32::from(digit - b'0');
            } else if digit != b'0' {
                return Err(Error::Unsupported("timestamp finer than 100 microseconds"));
            }
        }
        for _ in digits.len()..4 {
            ticks *= 10;
        }
        ticks
    };
    Ok(V8Time(
        base.0
            .checked_add(u64::from(fraction))
            .ok_or(Error::Invalid("timestamp overflow"))?,
    ))
}

pub fn write_config(
    rows: &[ConfigRow],
    year_offset: i32,
    data: &mut dyn DataSource,
    out: &mut dyn Write,
) -> Result<(), Error> {
    if rows.is_empty() {
        return Err(Error::Invalid("CONFIG is empty"));
    }
    if !rows.iter().any(|row| row.name.eq_ignore_ascii_case("root")) {
        return Err(Error::Invalid("CONFIG has no root entry"));
    }
    if year_offset < 0 {
        return Err(Error::Unsupported("negative year offset"));
    }
    let mut names = HashSet::new();
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        if row.name.is_empty() || !row.name.is_ascii() || row.name.as_bytes().contains(&0) {
            return Err(Error::Unsupported(
                "empty, non-ASCII, or NUL-containing entry name",
            ));
        }
        if !names.insert(row.name.to_ascii_lowercase()) {
            return Err(Error::Invalid("duplicate entry name"));
        }
        if row.part_no != 0 || row.attributes != 0 || row.data_size != row.stored_size {
            return Err(Error::Unsupported(
                "multipart, attributed, or size-mismatched CONFIG entry",
            ));
        }
        entries.push(cf_row(row, year_offset, 1)?);
    }
    config_rows::write_rows(&entries, data, out).map_err(Error::from_rows)
}

pub(crate) fn cf_row(
    row: &ConfigRow,
    year_offset: i32,
    parts: usize,
) -> Result<config_rows::Row, Error> {
    Ok(config_rows::Row {
        name: row.name.clone(),
        creation: timestamp(&row.creation, year_offset)?,
        modified: timestamp(&row.modified, year_offset)?,
        size: row.stored_size,
        parts,
    })
}

impl Error {
    pub(crate) fn from_rows(error: config_rows::Error) -> Self {
        match error {
            config_rows::Error::Invalid(reason) => Error::Invalid(reason),
            config_rows::Error::Unsupported(reason) => Error::Unsupported(reason),
            config_rows::Error::Container(error) => Error::Container(error),
            config_rows::Error::Io(error) => Error::Container(v8cont::Error::Io(error)),
            config_rows::Error::DynamicUpdate(_) | config_rows::Error::Main { .. } => {
                Error::Invalid("unexpected configuration view")
            }
        }
    }
}
