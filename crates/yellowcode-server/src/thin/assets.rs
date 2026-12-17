static ARCHIVE: &[u8] = include_bytes!("../../data/thin/system_assets.bin");

const MAGIC: &[u8; 8] = b"YCSA0001";
const HEADER_LEN: usize = 24;
const CHUNK_REC_LEN: usize = 12;
const BLOB_REC_LEN: usize = 12;
const ENTRY_REC_LEN: usize = 16;
const MAX_CHUNK_BYTES: u64 = 4 * 1024 * 1024;

struct Archive<'a> {
    data: &'a [u8],
    chunks_off: usize,
    chunk_count: usize,
    blobs_off: usize,
    blob_count: usize,
    entries_off: usize,
    entry_count: usize,
    names: &'a [u8],
}

fn u16_le(data: &[u8], off: usize) -> Option<usize> {
    let bytes: [u8; 2] = data.get(off..off.checked_add(2)?)?.try_into().ok()?;
    Some(usize::from(u16::from_le_bytes(bytes)))
}

fn u32_le(data: &[u8], off: usize) -> Option<usize> {
    let bytes: [u8; 4] = data.get(off..off.checked_add(4)?)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(bytes)).ok()
}

impl<'a> Archive<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        if data.get(..8) != Some(MAGIC.as_slice()) || data.len() < HEADER_LEN {
            return None;
        }
        let chunk_count = u32_le(data, 8)?;
        let blob_count = u32_le(data, 12)?;
        let entry_count = u32_le(data, 16)?;
        let names_len = u32_le(data, 20)?;

        let chunks_off = HEADER_LEN;
        let blobs_off = chunks_off.checked_add(chunk_count.checked_mul(CHUNK_REC_LEN)?)?;
        let entries_off = blobs_off.checked_add(blob_count.checked_mul(BLOB_REC_LEN)?)?;
        let names_off = entries_off.checked_add(entry_count.checked_mul(ENTRY_REC_LEN)?)?;
        let names_end = names_off.checked_add(names_len)?;
        let names = data.get(names_off..names_end)?;

        Some(Self {
            data,
            chunks_off,
            chunk_count,
            blobs_off,
            blob_count,
            entries_off,
            entry_count,
            names,
        })
    }

    fn entry_key(&self, idx: usize) -> Option<(&'a [u8], &'a [u8], usize)> {
        let off = self
            .entries_off
            .checked_add(idx.checked_mul(ENTRY_REC_LEN)?)?;
        let b_off = u32_le(self.data, off)?;
        let b_len = u16_le(self.data, off + 4)?;
        let f_off = u32_le(self.data, off + 6)?;
        let f_len = u16_le(self.data, off + 10)?;
        let blob_idx = u32_le(self.data, off + 12)?;
        let bundle = self.names.get(b_off..b_off.checked_add(b_len)?)?;
        let file = self.names.get(f_off..f_off.checked_add(f_len)?)?;
        Some((bundle, file, blob_idx))
    }

    fn find_blob(&self, bundle: &[u8], file: &[u8]) -> Option<usize> {
        let mut lo = 0usize;
        let mut hi = self.entry_count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let (b, f, blob_idx) = self.entry_key(mid)?;
            match (b, f).cmp(&(bundle, file)) {
                std::cmp::Ordering::Equal => return Some(blob_idx),
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        None
    }

    fn read_blob(&self, blob_idx: usize) -> Option<Vec<u8>> {
        if blob_idx >= self.blob_count {
            return None;
        }
        let boff = self
            .blobs_off
            .checked_add(blob_idx.checked_mul(BLOB_REC_LEN)?)?;
        let chunk_idx = u32_le(self.data, boff)?;
        let raw_off = u32_le(self.data, boff + 4)?;
        let raw_len = u32_le(self.data, boff + 8)?;
        if chunk_idx >= self.chunk_count {
            return None;
        }
        let coff = self
            .chunks_off
            .checked_add(chunk_idx.checked_mul(CHUNK_REC_LEN)?)?;
        let data_off = u32_le(self.data, coff)?;
        let comp_len = u32_le(self.data, coff + 4)?;
        let chunk_raw_len = u32_le(self.data, coff + 8)?;
        let limit = u64::try_from(chunk_raw_len).ok()?.min(MAX_CHUNK_BYTES);
        let comp = self.data.get(data_off..data_off.checked_add(comp_len)?)?;
        let plain = zraw::inflate(comp, limit).ok()?;
        if plain.len() != chunk_raw_len {
            return None;
        }
        let slice = plain.get(raw_off..raw_off.checked_add(raw_len)?)?;
        Some(slice.to_vec())
    }
}

pub fn get(package: &str, file: &str) -> Option<Vec<u8>> {
    let bundle = if package == "core" { "core85" } else { package };
    let archive = Archive::parse(ARCHIVE)?;
    let blob_idx = archive.find_blob(bundle.as_bytes(), file.as_bytes())?;
    archive.read_blob(blob_idx)
}

pub fn entry_count() -> usize {
    Archive::parse(ARCHIVE).map_or(0, |a| a.entry_count)
}
