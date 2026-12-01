use std::io::Read;

pub const ACCEPT_ENCODING: &str = "zstd,deflate;q=0.5";

pub const MAX_DECODED: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum BodyError {
    #[error("cannot decode Content-Encoding: {0}")]
    Unsupported(String),
    #[error("{codec} decode failed: {msg}")]
    Corrupt { codec: &'static str, msg: String },
    #[error("decoded body exceeds {MAX_DECODED} bytes")]
    TooLarge,
}

pub fn zstd_compress(data: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
}

pub fn deflate_compress(data: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::io::Write;
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data)?;
    e.finish()
}

pub fn zstd_decompress(data: &[u8]) -> Result<Vec<u8>, BodyError> {
    zstd_decompress_to(data, MAX_DECODED)
}

const ZSTD_SKIPPABLE: std::ops::RangeInclusive<u32> = 0x184D_2A50..=0x184D_2A5F;

fn zstd_decompress_to(mut data: &[u8], limit: u64) -> Result<Vec<u8>, BodyError> {
    let corrupt = |e: &dyn std::fmt::Display| BodyError::Corrupt {
        codec: "zstd",
        msg: e.to_string(),
    };
    let mut out = Vec::new();
    loop {
        let magic = data
            .get(..4)
            .map(|m| u32::from_le_bytes([m[0], m[1], m[2], m[3]]));
        if magic.is_some_and(|m| ZSTD_SKIPPABLE.contains(&m)) {
            let size = data
                .get(4..8)
                .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
                .ok_or_else(|| corrupt(&"truncated skippable frame header"))?;
            data = data
                .get(8..)
                .and_then(|rest| rest.get(size..))
                .ok_or_else(|| corrupt(&"truncated skippable frame"))?;
        } else {
            let dec =
                ruzstd::decoding::StreamingDecoder::new(&mut data).map_err(|e| corrupt(&e))?;
            read_bounded_into(dec, "zstd", limit, &mut out)?;
        }
        if data.is_empty() {
            return Ok(out);
        }
    }
}

fn read_bounded_to(r: impl Read, codec: &'static str, limit: u64) -> Result<Vec<u8>, BodyError> {
    let mut out = Vec::new();
    read_bounded_into(r, codec, limit, &mut out)?;
    Ok(out)
}

fn read_bounded_into(
    r: impl Read,
    codec: &'static str,
    limit: u64,
    out: &mut Vec<u8>,
) -> Result<(), BodyError> {
    let room = limit.saturating_sub(out.len() as u64).saturating_add(1);
    r.take(room)
        .read_to_end(out)
        .map_err(|e| BodyError::Corrupt {
            codec,
            msg: e.to_string(),
        })?;
    if out.len() as u64 > limit {
        return Err(BodyError::TooLarge);
    }
    Ok(())
}

pub fn decode(body: &[u8], encoding: Option<&str>) -> Result<Vec<u8>, BodyError> {
    decode_bounded(body, encoding, MAX_DECODED)
}

pub fn decode_bounded(
    body: &[u8],
    encoding: Option<&str>,
    limit: u64,
) -> Result<Vec<u8>, BodyError> {
    let enc = encoding.unwrap_or("").trim().to_ascii_lowercase();
    match enc.as_str() {
        "" | "identity" if body.len() as u64 > limit => Err(BodyError::TooLarge),
        "" | "identity" => Ok(body.to_vec()),
        "zstd" => zstd_decompress_to(body, limit),
        "deflate" => {
            match read_bounded_to(flate2::read::DeflateDecoder::new(body), "deflate", limit) {
                Ok(v) => Ok(v),
                Err(BodyError::TooLarge) => Err(BodyError::TooLarge),
                Err(_) => read_bounded_to(flate2::read::ZlibDecoder::new(body), "deflate", limit),
            }
        }
        other => Err(BodyError::Unsupported(other.to_string())),
    }
}
