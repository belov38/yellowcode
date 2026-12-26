use std::{collections::HashMap, fmt};

use ibschema::{
    columns::{ColType, Column},
    values::ColumnValue,
};
use serde::{
    Deserialize,
    de::{MapAccess, Visitor},
};

use crate::sql_values::{SqlCell, convert_cell};

pub(crate) const MAX_ROW_BYTES: usize = 160 * 1024 * 1024;
const MAX_BINARY_BYTES: usize = crate::sql_values::MAX_VALUE_BYTES;
pub(crate) const LARGE_MARKER: &str = "YC_L:";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid SQL row: {0}")]
    Invalid(&'static str),
    #[error("invalid SQL row JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid SQL cell: {0}")]
    Cell(#[from] crate::sql_values::Error),
    #[error("invalid SQL binary storage: {0}")]
    Storage(#[from] crate::sql_blob::Error),
    #[error("SQL binary storage read failed: {0}")]
    StorageRead(String),
}

struct Fields(HashMap<String, Option<String>>);

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;
        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = Fields;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object with unique string or null fields")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
                let mut fields = HashMap::new();
                while let Some((key, value)) = map.next_entry::<String, Option<String>>()? {
                    if fields.insert(key, value).is_some() {
                        return Err(serde::de::Error::custom("duplicate field"));
                    }
                }
                Ok(Fields(fields))
            }
        }
        deserializer.deserialize_map(FieldsVisitor)
    }
}

pub(crate) fn binary(text: &str) -> Result<Vec<u8>, Error> {
    let hex = text
        .strip_prefix("0x")
        .ok_or(Error::Invalid("binary prefix"))?
        .as_bytes();
    if hex.len() % 2 != 0 || hex.len() / 2 > MAX_BINARY_BYTES {
        return Err(Error::Invalid("binary length"));
    }
    hex.as_chunks::<2>()
        .0
        .iter()
        .map(|&[high, low]| {
            let digit = |b: u8| {
                (b as char)
                    .to_digit(16)
                    .ok_or(Error::Invalid("binary hexadecimal digit"))
            };
            Ok(((digit(high)? << 4) | digit(low)?) as u8)
        })
        .collect()
}

fn utf16_text(text: &str) -> Result<String, Error> {
    let bytes = binary(text)?;
    let (units, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(Error::Invalid("odd UTF-16 byte length"));
    }
    let units: Vec<u16> = units.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
    String::from_utf16(&units).map_err(|_| Error::Invalid("invalid UTF-16"))
}

pub fn convert_json_row(
    columns: &[Column],
    input: &[u8],
    year_offset: i32,
) -> Result<Vec<ColumnValue>, Error> {
    convert_inner(columns, input, year_offset, None)
}

pub fn convert_json_row_with_resolver(
    columns: &[Column],
    input: &[u8],
    year_offset: i32,
    mut resolver: impl FnMut(
        &crate::sql_blob::StorageRef,
    ) -> Result<Vec<crate::sql_blob::BlobPart>, String>,
) -> Result<Vec<ColumnValue>, Error> {
    convert_inner(columns, input, year_offset, Some(&mut resolver))
}

pub(crate) type Resolver<'a> =
    dyn FnMut(&crate::sql_blob::StorageRef) -> Result<Vec<crate::sql_blob::BlobPart>, String> + 'a;

fn convert_inner(
    columns: &[Column],
    input: &[u8],
    year_offset: i32,
    mut resolver: Option<&mut Resolver<'_>>,
) -> Result<Vec<ColumnValue>, Error> {
    if year_offset < 0 {
        return Err(Error::Invalid("negative year offset"));
    }
    let cells = json_cells(columns, input, false)?;
    let mut output = Vec::with_capacity(columns.len());
    for (column, cell) in columns.iter().zip(cells) {
        output.push(cell_value(
            column,
            cell,
            year_offset,
            resolver.as_deref_mut(),
        )?);
    }
    Ok(output)
}

pub(crate) fn json_cells(
    columns: &[Column],
    input: &[u8],
    large: bool,
) -> Result<Vec<SqlCell>, Error> {
    if input.len() > MAX_ROW_BYTES {
        return Err(Error::Invalid("row size limit exceeded"));
    }
    let Fields(mut fields) = serde_json::from_slice(input)?;
    let mut output = Vec::with_capacity(columns.len());
    for column in columns {
        if column.ty == ColType::RV {
            return Err(Error::Invalid("rowversion is not a DT data column"));
        }
        let value = fields
            .remove(&column.name)
            .ok_or(Error::Invalid("missing or duplicate schema column"))?;
        let cell = match value {
            None => SqlCell::Null,
            Some(text) if large && text.starts_with(LARGE_MARKER) => {
                let text_column =
                    matches!(column.ty, ColType::NC(_) | ColType::NVC(_) | ColType::NT);
                if !text_column && column.ty != ColType::I {
                    return Err(Error::Invalid("a large value marker in a short column"));
                }
                let (len, physloc) = large_marker(&text)?;
                SqlCell::Large(crate::sql_values::LargeCell::Located {
                    len,
                    physloc,
                    text: text_column,
                })
            }
            Some(text) => match column.ty {
                ColType::L | ColType::B(_) | ColType::VB(_) | ColType::I => {
                    SqlCell::Binary(binary(&text)?)
                }
                ColType::NC(_) | ColType::NVC(_) | ColType::NT => SqlCell::Text(utf16_text(&text)?),
                ColType::N(_, _) => SqlCell::Decimal(text),
                ColType::DT => SqlCell::Date(text),
                ColType::RV => return Err(Error::Invalid("rowversion is not a DT data column")),
            },
        };
        output.push(cell);
    }
    if !fields.is_empty() {
        return Err(Error::Invalid("unexpected SQL column"));
    }
    Ok(output)
}

pub(crate) fn large_marker(text: &str) -> Result<(u64, [u8; 8]), Error> {
    let bad = Error::Invalid("invalid large value marker");
    let rest = text
        .strip_prefix(LARGE_MARKER)
        .ok_or(Error::Invalid("invalid large value marker"))?;
    let (len, location) = rest
        .split_once(':')
        .ok_or(Error::Invalid("invalid large value marker"))?;
    if len.is_empty() || !len.bytes().all(|b| b.is_ascii_digit()) || location.len() != 16 {
        return Err(bad);
    }
    let len = len
        .parse::<u64>()
        .map_err(|_| Error::Invalid("invalid large value marker"))?;
    let bytes = binary(&format!("0x{location}"))?;
    let physloc: [u8; 8] = bytes
        .try_into()
        .map_err(|_| Error::Invalid("invalid large value marker"))?;
    Ok((len, physloc))
}

pub(crate) fn cell_value(
    column: &Column,
    cell: SqlCell,
    year_offset: i32,
    resolver: Option<&mut Resolver<'_>>,
) -> Result<ColumnValue, Error> {
    if let (ColType::I, SqlCell::Binary(data), Some(resolve)) = (column.ty, &cell, resolver)
        && let Some(reference) = crate::sql_blob::parse_reference(data)?
    {
        let parts = resolve(&reference).map_err(Error::StorageRead)?;
        let payload = crate::sql_blob::resolve_single_part(&reference, parts)?;
        let value = ColumnValue::Bytes(payload);
        column
            .check(&value)
            .map_err(crate::sql_values::Error::Column)?;
        return Ok(value);
    }
    Ok(convert_cell(column, cell, year_offset)?)
}
