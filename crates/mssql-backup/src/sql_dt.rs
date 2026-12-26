use std::io::{Read, Seek, SeekFrom, Write};

use dtfile::{DtWriter, Source, TableHead};
use ibschema::{
    columns::{ColType, Column},
    values::ColumnValue,
};

use crate::{
    sql_blob::StorageRef,
    sql_values::{LARGE_VALUE_BYTES, LargeCell, MAX_VALUE_BYTES, SqlCell},
};

const MAX_ROW_BYTES: usize = crate::sql_json_row::MAX_ROW_BYTES;

pub(crate) type Storage<'a> = dyn FnMut(&StorageRef, &mut dyn Write) -> Result<(), String> + 'a;

pub(crate) type Fetch<'a> =
    dyn FnMut(&Column, u64, &[u8; 8], &mut dyn Write) -> Result<(), String> + 'a;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unsupported SQL table: {0}")]
    Unsupported(&'static str),
    #[error("writing DT: {0}")]
    Dt(#[from] dtfile::Error),
    #[error("reading SQL table: {0}")]
    Sql(#[from] crate::sql_rows::Error),
    #[error("reading table: {0}")]
    Source(String),
}

pub(crate) type CellSink<'a> =
    dyn FnMut(Vec<crate::sql_values::SqlCell>) -> Result<(), String> + 'a;

pub(crate) fn write_cell_table<W: Write>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    year_offset: i32,
    storage: &mut Storage<'_>,
    rows: impl FnOnce(&mut CellSink<'_>) -> Result<(), String>,
) -> Result<u64, Error> {
    begin(writer, head, year_offset)?;
    let mut count = 0_u64;
    let mut consume = |cells: Vec<crate::sql_values::SqlCell>| {
        write_cells(writer, &head.columns, cells, year_offset, storage, None)?;
        count = count
            .checked_add(1)
            .ok_or_else(|| "row count overflow".to_string())?;
        Ok(())
    };
    rows(&mut consume).map_err(Error::Source)?;
    writer.end_table()?;
    Ok(count)
}

fn begin<W: Write>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    year_offset: i32,
) -> Result<(), Error> {
    if !matches!(head.source, Source::DataBase | Source::Extension(_)) {
        return Err(Error::Unsupported("expected DataBase or Extension table"));
    }
    if year_offset < 0 {
        return Err(Error::Unsupported("negative year offset"));
    }
    writer.begin_table(head)?;
    Ok(())
}

pub fn write_sql_table<W: Write>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    input: impl Read,
    year_offset: i32,
) -> Result<u64, Error> {
    write_inner::<_, std::io::Empty>(writer, head, input, year_offset, None, Framing::Array)
}

pub fn write_framed_sql_table<W: Write>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    input: impl Read,
    year_offset: i32,
) -> Result<u64, Error> {
    write_inner::<_, std::io::Empty>(writer, head, input, year_offset, None, Framing::Rows)
}

pub fn write_sql_table_with_resolver<W: Write>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    input: impl Read,
    year_offset: i32,
    mut resolver: impl FnMut(
        &crate::sql_blob::StorageRef,
    ) -> Result<Vec<crate::sql_blob::BlobPart>, String>,
) -> Result<u64, Error> {
    write_inner::<_, std::io::Empty>(
        writer,
        head,
        input,
        year_offset,
        Some(&mut resolver),
        Framing::Array,
    )
}

pub fn write_framed_sql_table_with_resolver<W: Write>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    input: impl Read,
    year_offset: i32,
    mut resolver: impl FnMut(
        &crate::sql_blob::StorageRef,
    ) -> Result<Vec<crate::sql_blob::BlobPart>, String>,
) -> Result<u64, Error> {
    write_inner::<_, std::io::Empty>(
        writer,
        head,
        input,
        year_offset,
        Some(&mut resolver),
        Framing::Rows,
    )
}

pub fn write_sql_section_with_resolver<W: Write, R: Read>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    frames: &mut crate::sql_rows::Frames<R>,
    year_offset: i32,
    mut resolver: impl FnMut(
        &crate::sql_blob::StorageRef,
    ) -> Result<Vec<crate::sql_blob::BlobPart>, String>,
) -> Result<u64, Error> {
    write_inner(
        writer,
        head,
        std::io::empty(),
        year_offset,
        Some(&mut resolver),
        Framing::Section(frames),
    )
}

pub(crate) fn write_sql_section_large<W: Write, R: Read>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    frames: &mut crate::sql_rows::Frames<R>,
    year_offset: i32,
    storage: &mut Storage<'_>,
    fetch: &mut Fetch<'_>,
) -> Result<u64, Error> {
    begin(writer, head, year_offset)?;
    let mut count = 0_u64;
    frames.rows(MAX_ROW_BYTES, |row| {
        let cells =
            crate::sql_json_row::json_cells(&head.columns, row, true).map_err(|e| e.to_string())?;
        write_cells(
            writer,
            &head.columns,
            cells,
            year_offset,
            storage,
            Some(&mut *fetch),
        )?;
        count = count
            .checked_add(1)
            .ok_or_else(|| "row count overflow".to_string())?;
        Ok(())
    })?;
    writer.end_table()?;
    Ok(count)
}

enum Pending {
    Storage(StorageRef),
    Cell(LargeCell),
}

fn too_large(column: &Column, len: u64, text: bool) -> String {
    if text {
        format!(
            "the column {} holds a string of {len} bytes of UTF-16, more than the {} MiB of a string that the DT is written from",
            column.name,
            MAX_VALUE_BYTES >> 20
        )
    } else {
        format!(
            "the column {} holds a value of {len} bytes, and only a value storage column takes a value over {} MiB",
            column.name,
            LARGE_VALUE_BYTES >> 20
        )
    }
}

pub(crate) fn write_cells<W: Write>(
    writer: &mut DtWriter<W>,
    columns: &[Column],
    cells: Vec<SqlCell>,
    year_offset: i32,
    storage: &mut Storage<'_>,
    mut fetch: Option<&mut Fetch<'_>>,
) -> Result<(), String> {
    if cells.len() != columns.len() {
        return Err("a row has another number of cells than the table has columns".to_owned());
    }
    let mut values = Vec::with_capacity(cells.len());
    let mut pending: Vec<(usize, u64, Pending)> = Vec::new();
    for (index, (column, cell)) in columns.iter().zip(cells).enumerate() {
        match cell {
            SqlCell::Large(large) => {
                let (len, text) = match &large {
                    LargeCell::Staged { len, .. } => (*len, false),
                    LargeCell::Located { len, text, .. } => (*len, *text),
                };
                if text || column.ty != ColType::I {
                    return Err(too_large(column, len, text));
                }
                values.push(ColumnValue::Bytes(Vec::new()));
                pending.push((index, len, Pending::Cell(large)));
            }
            SqlCell::Binary(data) if column.ty == ColType::I => {
                match crate::sql_blob::parse_reference(&data).map_err(|e| e.to_string())? {
                    Some(reference) if reference.size > LARGE_VALUE_BYTES => {
                        values.push(ColumnValue::Bytes(Vec::new()));
                        pending.push((index, reference.size, Pending::Storage(reference)));
                    }
                    Some(reference) => {
                        let mut payload = Vec::new();
                        storage(&reference, &mut payload)?;
                        if u64::try_from(payload.len()).ok() != Some(reference.size) {
                            return Err(crate::sql_blob::Error::mismatch().to_string());
                        }
                        let value = ColumnValue::Bytes(payload);
                        column.check(&value).map_err(|e| {
                            crate::sql_json_row::Error::from(crate::sql_values::Error::Column(e))
                                .to_string()
                        })?;
                        values.push(value);
                    }
                    None => values.push(
                        crate::sql_json_row::cell_value(
                            column,
                            SqlCell::Binary(data),
                            year_offset,
                            None,
                        )
                        .map_err(|e| e.to_string())?,
                    ),
                }
            }
            other => values.push(
                crate::sql_json_row::cell_value(column, other, year_offset, None)
                    .map_err(|e| e.to_string())?,
            ),
        }
    }
    if pending.is_empty() {
        return writer.row(&values).map_err(|e| e.to_string());
    }
    let lengths: Vec<(usize, u64)> = pending.iter().map(|(i, len, _)| (*i, *len)).collect();
    let mut failure: Option<String> = None;
    let written = writer.row_streamed(&values, &lengths, &mut |index, sink| {
        let result = match pending.iter_mut().find(|(i, _, _)| *i == index) {
            None => Err("a streamed column without its value".to_owned()),
            Some((_, _, Pending::Storage(reference))) => storage(reference, sink),
            Some((_, _, Pending::Cell(LargeCell::Staged { file, len }))) => {
                copy_staged(file, *len, sink)
            }
            Some((_, _, Pending::Cell(LargeCell::Located { len, physloc, .. }))) => {
                match (fetch.as_deref_mut(), columns.get(index)) {
                    (Some(fetch), Some(column)) => fetch(column, *len, physloc, sink),
                    _ => Err("a value left in the table without its reader".to_owned()),
                }
            }
        };
        result.map_err(|text| {
            let error = std::io::Error::other(text.clone());
            failure.get_or_insert(text);
            error
        })
    });
    match written {
        Ok(()) => Ok(()),
        Err(error) => Err(failure.unwrap_or_else(|| error.to_string())),
    }
}

fn copy_staged(file: &mut std::fs::File, len: u64, sink: &mut dyn Write) -> Result<(), String> {
    let staged = |e: std::io::Error| format!("the staging file of a large value: {e}");
    file.seek(SeekFrom::Start(0)).map_err(staged)?;
    let copied = std::io::copy(&mut Read::by_ref(file).take(len), sink)
        .map_err(|e| format!("copying a large value: {e}"))?;
    if copied != len {
        return Err(format!(
            "the staging file of a large value holds {copied} of its {len} bytes"
        ));
    }
    Ok(())
}

enum Framing<'a, R: Read> {
    Array,
    Rows,
    Section(&'a mut crate::sql_rows::Frames<R>),
}

use crate::sql_json_row::Resolver;

fn write_inner<W: Write, R: Read>(
    writer: &mut DtWriter<W>,
    head: &TableHead,
    input: impl Read,
    year_offset: i32,
    mut resolver: Option<&mut Resolver<'_>>,
    framing: Framing<'_, R>,
) -> Result<u64, Error> {
    begin(writer, head, year_offset)?;
    let mut count = 0_u64;
    let mut consume = |row: &[u8]| {
        let values = match resolver.as_deref_mut() {
            Some(resolve) => crate::sql_json_row::convert_json_row_with_resolver(
                &head.columns,
                row,
                year_offset,
                resolve,
            ),
            None => crate::sql_json_row::convert_json_row(&head.columns, row, year_offset),
        }
        .map_err(|e| e.to_string())?;
        writer.row(&values).map_err(|e| e.to_string())?;
        count = count
            .checked_add(1)
            .ok_or_else(|| "row count overflow".to_string())?;
        Ok(())
    };
    match framing {
        Framing::Array => crate::sql_rows::read_rows(input, MAX_ROW_BYTES, &mut consume)?,
        Framing::Rows => crate::sql_rows::read_framed_rows(input, MAX_ROW_BYTES, &mut consume)?,
        Framing::Section(frames) => {
            frames.rows(MAX_ROW_BYTES, &mut consume)?;
        }
    }
    writer.end_table()?;
    Ok(count)
}
