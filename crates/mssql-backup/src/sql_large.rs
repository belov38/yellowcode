use std::io::{Read, Write};

use crate::sql_rows::Frames;

pub(crate) const PIECE_BYTES: u64 = crate::sql_values::LARGE_VALUE_BYTES;

pub(crate) fn pieces(len: u64) -> u64 {
    len.div_ceil(PIECE_BYTES)
}

pub(crate) fn read_value(input: impl Read, len: u64, sink: &mut dyn Write) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Piece {
        len: Option<String>,
        data: Option<String>,
    }
    let max_row = PIECE_BYTES
        .checked_mul(2)
        .and_then(|n| n.checked_add(4096))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("piece size overflow")?;
    let whole = len.to_string();
    let mut frames = Frames::new(input);
    for n in 0..pieces(len) {
        let index = n + 1;
        let want = (len - n * PIECE_BYTES).min(PIECE_BYTES);
        crate::sql_batch::begin(&mut frames, index).map_err(|e| e.to_string())?;
        let rows = frames
            .rows(max_row, |row| {
                let piece: Piece = serde_json::from_slice(row).map_err(|e| e.to_string())?;
                if piece.len.as_deref() != Some(whole.as_str()) {
                    return Err(format!(
                        "the large value changed its length: {len} bytes in the row, now {:?}",
                        piece.len
                    ));
                }
                let data = crate::sql_json_row::binary(piece.data.as_deref().unwrap_or_default())
                    .map_err(|e| e.to_string())?;
                if u64::try_from(data.len()).ok() != Some(want) {
                    return Err(format!(
                        "piece {index} of a large value has {} bytes, not {want}",
                        data.len()
                    ));
                }
                sink.write_all(&data)
                    .map_err(|e| format!("writing a large value: {e}"))
            })
            .map_err(|e| e.to_string())?;
        crate::sql_batch::end(&mut frames, index, rows).map_err(|e| e.to_string())?;
        if rows != 1 {
            return Err(format!(
                "the location of a large value names {rows} rows, not one"
            ));
        }
    }
    frames.end().map_err(|e| e.to_string())
}
