use std::io::{Read, Write};

use dtfile::{DtWriter, Source, TableHead};

const MAX_ROW_BYTES: usize = 128 * 1024 * 1024;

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
    resolver: &mut Resolver<'_>,
    rows: impl FnOnce(&mut CellSink<'_>) -> Result<(), String>,
) -> Result<u64, Error> {
    begin(writer, head, year_offset)?;
    let mut count = 0_u64;
    let mut consume = |cells: Vec<crate::sql_values::SqlCell>| {
        if cells.len() != head.columns.len() {
            return Err("a row has another number of cells than the table has columns".to_owned());
        }
        let mut values = Vec::with_capacity(cells.len());
        for (column, cell) in head.columns.iter().zip(cells) {
            values.push(
                crate::sql_json_row::cell_value(column, cell, year_offset, Some(&mut *resolver))
                    .map_err(|e| e.to_string())?,
            );
        }
        writer.row(&values).map_err(|e| e.to_string())?;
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
