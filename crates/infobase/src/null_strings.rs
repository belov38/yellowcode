use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use onecd::{
    BlobRef, BlobVal, Database, FieldType, FileStorage, Format, Locking, OpenOptions, ReadTxn,
    RecordLayout, Storage, TableDescr, Value, VerifyOptions, VerifyReport,
};

use crate::restore::{self, DATABASE_NAME, LOCK_NAME, STAGING_PREFIX};

const LIVE: u8 = 0;
const CACHE_BYTES: usize = 64 << 20;
const CHUNK: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZeroedField {
    pub table: String,
    pub field: String,
    pub rows: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZeroedNulls {
    pub fields: Vec<ZeroedField>,
    pub rows: u64,
}

impl ZeroedNulls {
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Check,
    Copy,
    Write,
    Verify,
}

#[derive(Debug, thiserror::Error)]
pub enum RepairError {
    #[error("the database is in use")]
    Busy,
    #[error("output already exists: {}", .0.display())]
    OutputExists(PathBuf),
    #[error("the database has other damage ({count}), first: {first}")]
    Damaged { count: usize, first: String },
    #[error("the database changed while it was read")]
    SourceChanged,
    #[error("the repaired copy failed its check: {0}")]
    Check(String),
    #[error("publication: {0}")]
    Publish(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Engine(onecd::Error),
}

impl From<onecd::Error> for RepairError {
    fn from(e: onecd::Error) -> Self {
        match e {
            onecd::Error::Locked { .. } => RepairError::Busy,
            onecd::Error::Io(e) => RepairError::Io(e),
            e => RepairError::Engine(e),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fill {
    Zeros,
    Blank,
}

impl Fill {
    fn byte(self, i: usize, text: usize) -> u8 {
        match i.checked_sub(text) {
            Some(n) if self == Fill::Blank && n % 2 == 0 => b' ',
            _ => 0,
        }
    }
}

struct StringSlot {
    field: usize,
    flag: usize,
    start: usize,
    end: usize,
    text: usize,
}

impl StringSlot {
    fn of(d: &TableDescr, l: &RecordLayout) -> Vec<StringSlot> {
        d.fields
            .iter()
            .zip(&l.slots)
            .enumerate()
            .filter(|(_, (f, _))| f.nullable)
            .filter_map(|(field, (f, slot))| {
                let text = match f.ty {
                    FieldType::NVC => 2,
                    FieldType::NC => 0,
                    _ => return None,
                };
                let flag = slot.offset as usize;
                let start = flag + 1;
                Some(StringSlot {
                    field,
                    flag,
                    start,
                    end: start + slot.value_size as usize,
                    text,
                })
            })
            .filter(|s| s.start + s.text < s.end)
            .collect()
    }

    fn is(&self, rec: &[u8], fill: Fill) -> bool {
        rec.get(self.flag) == Some(&0)
            && rec.get(self.start..self.end).is_some_and(|v| {
                v.iter()
                    .enumerate()
                    .all(|(i, b)| *b == fill.byte(i, self.text))
            })
    }

    fn changed(&self) -> u64 {
        (self.end - self.start - self.text).div_ceil(2) as u64
    }
}

struct Hit<'a> {
    table: &'a TableDescr,
    slot: &'a StringSlot,
    record: u64,
}

fn scan<E: From<onecd::Error>>(
    read: &ReadTxn,
    fill: Fill,
    mut on: impl FnMut(&Hit<'_>) -> Result<(), E>,
) -> Result<ZeroedNulls, E> {
    let mut found = ZeroedNulls::default();
    for name in read.table_names() {
        let table = read.table(&name)?;
        let (descr, layout) = (table.descr(), table.layout());
        let slots = StringSlot::of(descr, layout);
        if slots.is_empty() {
            continue;
        }
        let mut rows = vec![0u64; slots.len()];
        for row in 1..table.num_slots() {
            let rec = table.raw_record(row)?;
            if rec.first() != Some(&LIVE) {
                continue;
            }
            let mut any = false;
            for (slot, count) in slots.iter().zip(&mut rows) {
                if !slot.is(&rec, fill) {
                    continue;
                }
                any = true;
                *count += 1;
                on(&Hit {
                    table: descr,
                    slot,
                    record: u64::from(row) * u64::from(layout.record_len),
                })?;
            }
            found.rows += u64::from(any);
        }
        found
            .fields
            .extend(
                slots
                    .iter()
                    .zip(rows)
                    .filter(|(_, rows)| *rows > 0)
                    .map(|(slot, rows)| ZeroedField {
                        table: descr.name.clone(),
                        field: (descr.fields.get(slot.field))
                            .map(|f| f.name.clone())
                            .unwrap_or_default(),
                        rows,
                    }),
            );
    }
    Ok(found)
}

pub fn find(db: &Database) -> onecd::Result<ZeroedNulls> {
    if db.info().format != Format::V838 {
        return Ok(ZeroedNulls::default());
    }
    scan(&db.read(), Fill::Zeros, |_| Ok::<(), onecd::Error>(()))
}

pub fn open(path: &Path) -> onecd::Result<Database> {
    open_with(path, Locking::Exclusive)
}

fn open_with(path: &Path, locking: Locking) -> onecd::Result<Database> {
    Database::open(
        path,
        OpenOptions {
            locking,
            cache_bytes: CACHE_BYTES,
            ..OpenOptions::read_only()
        },
    )
}

pub fn verify(db: &Database) -> onecd::Result<VerifyReport> {
    let read = db.read();
    let tables: HashSet<String> = read.table_names().into_iter().collect();
    read.verify_with(VerifyOptions::for_imported_tables(&tables))
}

struct DataPages {
    page_size: u64,
    pages: Vec<u32>,
}

impl DataPages {
    fn read(file: &FileStorage, page_size: u32, header: u32) -> Result<DataPages, RepairError> {
        let bad = || RepairError::Check(format!("data file at page {header} is not readable"));
        let size = u64::from(page_size);
        let page = |no: u32| -> io::Result<Vec<u8>> {
            let mut buf = vec![0; page_size as usize];
            file.read_at(u64::from(no) * size, &mut buf)?;
            Ok(buf)
        };
        let numbers = |bytes: &[u8]| -> Vec<u32> {
            let units = bytes.as_chunks::<4>().0;
            units.iter().map(|b| u32::from_le_bytes(*b)).collect()
        };
        let head = page(header)?;
        let (Some([0x1C, 0xFD]), Some(level), Some(length), Some(slots)) = (
            head.first_chunk::<2>(),
            head.get(2..4).and_then(|b| b.first_chunk::<2>()),
            head.get(16..24).and_then(|b| b.first_chunk::<8>()),
            head.get(24..),
        ) else {
            return Err(bad());
        };
        let count =
            usize::try_from(u64::from_le_bytes(*length).div_ceil(size)).map_err(|_| bad())?;
        let mut pages = numbers(slots);
        match u16::from_le_bytes(*level) {
            0 => {}
            1 => {
                let per_page = page_size as usize / 4;
                pages.truncate(count.div_ceil(per_page));
                let mut data = Vec::new();
                for no in pages {
                    data.extend(numbers(&page(no)?));
                }
                pages = data;
            }
            _ => return Err(bad()),
        }
        if pages.len() < count {
            return Err(bad());
        }
        pages.truncate(count);
        Ok(DataPages {
            page_size: size,
            pages,
        })
    }

    fn locate(&self, at: u64) -> Option<(u64, usize)> {
        let page = self.pages.get(usize::try_from(at / self.page_size).ok()?)?;
        let inside = at % self.page_size;
        let left = usize::try_from(self.page_size - inside).ok()?;
        Some((u64::from(*page) * self.page_size + inside, left))
    }
}

fn rewrite(
    db: &Database,
    path: &Path,
    from: Fill,
    to: Fill,
) -> Result<(ZeroedNulls, u64), RepairError> {
    let page_size = db.info().page_size;
    let file = FileStorage::open(path, true)?;
    let mut pages: Option<(u32, DataPages)> = None;
    let mut changed = 0;
    let found = scan(&db.read(), from, |hit| -> Result<(), RepairError> {
        let [header, ..] = hit.table.files;
        if pages.as_ref().is_none_or(|(of, _)| *of != header) {
            pages = Some((header, DataPages::read(&file, page_size, header)?));
        }
        let lost = || RepairError::Check(format!("a record of {} is out of place", hit.table.name));
        let (_, map) = pages.as_ref().ok_or_else(lost)?;
        let slot = hit.slot;
        let mut done = 0;
        let len = slot.end - slot.start;
        while done < len {
            let at = hit.record + (slot.start + done) as u64;
            let (offset, left) = map.locate(at).ok_or_else(lost)?;
            let part = left.min(len - done);
            let bytes = |fill: Fill| -> Vec<u8> {
                (done..done + part)
                    .map(|i| fill.byte(i, slot.text))
                    .collect()
            };
            let mut old = vec![0; part];
            file.read_at(offset, &mut old)?;
            if old != bytes(from) {
                return Err(lost());
            }
            file.write_at(offset, &bytes(to))?;
            done += part;
        }
        changed += slot.changed();
        Ok(())
    })?;
    file.sync()?;
    Ok((found, changed))
}

fn compare(source: &FileStorage, copy: &FileStorage, changed: u64) -> Result<(), RepairError> {
    let length = source.len()?;
    if copy.len()? != length {
        return Err(RepairError::Check("the length differs".into()));
    }
    let (mut a, mut b) = (vec![0; CHUNK], vec![0; CHUNK]);
    let (mut at, mut differ) = (0u64, 0u64);
    while at < length {
        let part = usize::try_from(length - at).map_or(CHUNK, |left| left.min(CHUNK));
        a.truncate(part);
        b.truncate(part);
        source.read_at(at, &mut a)?;
        copy.read_at(at, &mut b)?;
        if a != b {
            for (old, new) in a.iter().zip(&b).filter(|(old, new)| old != new) {
                if (*old, *new) != (0, b' ') {
                    return Err(RepairError::Check(format!(
                        "an unexpected byte within {CHUNK} bytes of offset {at}"
                    )));
                }
                differ += 1;
            }
        }
        at += part as u64;
    }
    if differ != changed {
        return Err(RepairError::Check(format!(
            "{differ} bytes differ instead of {changed}"
        )));
    }
    Ok(())
}

fn unlimited_value(value: &Value) -> Option<BlobRef> {
    match value {
        Value::Image(BlobVal::Ref(at))
        | Value::NText(BlobVal::Ref(at))
        | Value::Text(BlobVal::Ref(at)) => Some(*at),
        _ => None,
    }
}

fn same_rows(source: &Database, copy: &Database, written: &[String]) -> Result<(), RepairError> {
    let (a, b) = (source.read(), copy.read());
    let names = a.table_names();
    if names != b.table_names() {
        return Err(RepairError::Check("the tables are not the same".into()));
    }
    for name in names {
        if written.iter().any(|w| w.eq_ignore_ascii_case(&name)) {
            continue;
        }
        let differs = |row: u32| RepairError::Check(format!("row {row} of {name} was changed"));
        let (old, new) = (a.table(&name)?, b.table(&name)?);
        if old.num_slots() != new.num_slots() {
            return Err(RepairError::Check(format!("the rows of {name} moved")));
        }
        let slots = StringSlot::of(old.descr(), old.layout());
        let unlimited = (old.descr().fields.iter())
            .any(|f| matches!(f.ty, FieldType::I | FieldType::NT | FieldType::T));
        for row in 0..old.num_slots() {
            let (mut was, now) = (old.raw_record(row)?, new.raw_record(row)?);
            if was.first() == Some(&LIVE) {
                for slot in slots.iter().filter(|s| s.is(&now, Fill::Blank)) {
                    if !slot.is(&was, Fill::Zeros) {
                        continue;
                    }
                    let value = slot.start..slot.end;
                    for (i, byte) in was
                        .iter_mut()
                        .skip(value.start)
                        .take(value.len())
                        .enumerate()
                    {
                        *byte = Fill::Blank.byte(i, slot.text);
                    }
                }
            }
            if was != now {
                return Err(differs(row));
            }
            if !unlimited || row == 0 || was.first() != Some(&LIVE) {
                continue;
            }
            let (Some(x), Some(y)) = (old.get(row)?, new.get(row)?) else {
                return Err(differs(row));
            };
            for pair in x.iter().zip(&y) {
                let (Some(x), Some(y)) = (unlimited_value(pair.0), unlimited_value(pair.1)) else {
                    continue;
                };
                if old.blob_bytes(x)? != new.blob_bytes(y)? {
                    return Err(differs(row));
                }
            }
        }
    }
    Ok(())
}

pub trait Totals {
    fn find(&mut self, database: &Path) -> Result<u64, String>;
    fn repair(&mut self, copy: &Path) -> Result<Vec<String>, String>;
}

pub fn repair(
    source: &Path,
    output: &Path,
    totals: &mut dyn Totals,
    stage: &mut dyn FnMut(Stage),
) -> Result<ZeroedNulls, RepairError> {
    match fs::symlink_metadata(output) {
        Ok(_) => return Err(RepairError::OutputExists(output.to_path_buf())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let stamp = || -> io::Result<_> {
        let m = fs::metadata(source)?;
        Ok((m.len(), m.modified().ok()))
    };
    let db = open(source)?;
    let before = stamp()?;
    stage(Stage::Check);
    let report = verify(&db)?;
    if let Some(first) = report.violations.first() {
        return Err(RepairError::Damaged {
            count: report.violations.len(),
            first: first.to_string(),
        });
    }
    let found = find(&db)?;
    let wrong = totals.find(source).map_err(RepairError::Check)?;
    if found.is_empty() && wrong == 0 {
        return Ok(found);
    }

    stage(Stage::Copy);
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    restore::sweep(parent);
    let staging = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(parent)?;
    let lock = File::create_new(staging.path().join(LOCK_NAME))?;
    lock.try_lock().map_err(io::Error::from)?;
    let copy = staging.path().join(DATABASE_NAME);
    io::copy(&mut File::open(source)?, &mut File::create_new(&copy)?)?;

    stage(Stage::Write);
    let (written, changed) = rewrite(&db, &copy, Fill::Zeros, Fill::Blank)?;
    if written != found {
        return Err(RepairError::Check(
            "the repair met other records than the check".into(),
        ));
    }

    stage(Stage::Verify);
    compare(
        &FileStorage::open(source, false)?,
        &FileStorage::open(&copy, false)?,
        changed,
    )?;
    let repaired = open_with(&copy, Locking::None)?;
    if verify(&repaired)? != report {
        return Err(RepairError::Check("the full check differs".into()));
    }
    if !find(&repaired)?.is_empty() {
        return Err(RepairError::Check("NULL strings are left as zeros".into()));
    }
    drop(repaired);
    if wrong > 0 {
        let written = totals.repair(&copy).map_err(RepairError::Check)?;
        let repaired = open_with(&copy, Locking::None)?;
        same_rows(&db, &repaired, &written)?;
        if let Some(first) = verify(&repaired)?.violations.first() {
            return Err(RepairError::Check(format!("after the totals: {first}")));
        }
        if !find(&repaired)?.is_empty() {
            return Err(RepairError::Check(
                "the totals brought NULL strings as zeros".into(),
            ));
        }
        drop(repaired);
        if totals.find(&copy).map_err(RepairError::Check)? != 0 {
            return Err(RepairError::Check(
                "the totals are left as they were".into(),
            ));
        }
    }
    File::options().write(true).open(&copy)?.sync_all()?;
    if stamp()? != before {
        return Err(RepairError::SourceChanged);
    }
    restore::publish(&copy, output).map_err(RepairError::Publish)?;
    restore::sync_dir(parent);
    Ok(found)
}
