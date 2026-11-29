use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use brace::Guid;

use super::NativeError;
use super::binary::designer;
pub use super::binary::designer::{StreamedCalls, StreamedReply};
use super::binary::value::{FILE_CHUNK, Value};

pub const DT_SIGNATURE: &[u8; 9] = b"1CIBDmpF3";

const DUMP_ID: u64 = 0x1C_B000_0000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DumpOptions {
    wait: Option<Duration>,
    overwrite: bool,
}

impl DumpOptions {
    pub fn new() -> DumpOptions {
        DumpOptions::default()
    }

    pub fn with_wait(self, wait: Option<Duration>) -> DumpOptions {
        DumpOptions {
            wait: wait.filter(|w| !w.is_zero()),
            ..self
        }
    }

    pub fn with_overwrite(self, overwrite: bool) -> DumpOptions {
        DumpOptions { overwrite, ..self }
    }

    pub fn wait(&self) -> Option<Duration> {
        self.wait
    }

    pub fn overwrite(&self) -> bool {
        self.overwrite
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DumpSummary {
    pub bytes: u64,
    pub chunks: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LockHolder {
    pub computer: String,
    pub user: String,
    pub session: String,
    pub started: String,
    pub application: String,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DumpError {
    #[error("the infobase is in use by other seances, the dump needs it exclusively: {text}")]
    Busy {
        sessions: Vec<LockHolder>,
        text: String,
    },
    #[error("access denied, the dump needs the right Администрирование: {0}")]
    AccessDenied(String),
    #[error("the infobase user is not authenticated: {0}")]
    NotAuthenticated(String),
    #[error("server exception: {0}")]
    Server(String),
    #[error("the dump answer broke off after {bytes} bytes: {source}")]
    Interrupted { bytes: u64, source: NativeError },
    #[error("writing the DT: {0}")]
    Write(io::Error),
    #[error("{}: {source}", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error("the DT is complete in {} but could not be renamed to {}: {source}", part.display(), path.display())]
    Rename {
        part: PathBuf,
        path: PathBuf,
        source: io::Error,
    },
    #[error("{} exists; the dump does not replace it without overwrite", .0.display())]
    Exists(PathBuf),
    #[error("the dump answer is not a DT: {bytes} bytes not starting with 1CIBDmpF3")]
    NotDt { bytes: u64 },
    #[error("the dump answer does not add up: {what}: expected {expected}, got {got}")]
    Mismatch {
        what: &'static str,
        expected: u64,
        got: u64,
    },
    #[error("{0}")]
    Native(NativeError),
}

pub fn dump_to<R: StreamedCalls + ?Sized, W: Write + ?Sized>(
    remote: &mut R,
    infobase: Guid,
    out: &mut W,
    opts: DumpOptions,
) -> Result<DumpSummary, DumpError> {
    let mut sink = Sink::new(out);
    let result = remote.call_streamed(infobase, designer::dump(DUMP_ID), &mut sink, opts.wait);
    let reply = match result {
        Ok(r) => r,
        Err(e) => return Err(sink.error(e)),
    };
    sink.flush().map_err(DumpError::Write)?;
    if !matches!(reply.value.param(0), Some(Value::File(_))) {
        return Err(DumpError::Native(NativeError::Malformed(
            "the dump answer carries no file value".into(),
        )));
    }
    let bytes = sink.bytes;
    if reply.written != bytes {
        return Err(DumpError::Mismatch {
            what: "bytes written",
            expected: reply.written,
            got: bytes,
        });
    }
    if sink.head != *DT_SIGNATURE {
        return Err(DumpError::NotDt { bytes });
    }
    let expected = bytes.div_ceil(FILE_CHUNK as u64);
    if reply.chunks != expected {
        return Err(DumpError::Mismatch {
            what: "chunks of 16 KiB",
            expected,
            got: reply.chunks,
        });
    }
    Ok(DumpSummary {
        bytes,
        chunks: reply.chunks,
    })
}

pub fn dump_to_file<R: StreamedCalls + ?Sized>(
    remote: &mut R,
    infobase: Guid,
    path: &Path,
    opts: DumpOptions,
) -> Result<DumpSummary, DumpError> {
    if !opts.overwrite {
        refuse_existing(path)?;
    }
    let (part, file) = create_part(path)?;
    let result = write_part(remote, infobase, file, opts)
        .map_err(|e| match e {
            DumpError::Write(source) => DumpError::File {
                path: part.clone(),
                source,
            },
            e => e,
        })
        .and_then(|summary| place(&part, path, opts.overwrite).map(|()| summary));
    match &result {
        Ok(_) => sync_folder(path),
        Err(DumpError::Rename { .. }) => {}
        Err(_) => {
            let _ = fs::remove_file(&part);
        }
    }
    result
}

fn write_part<R: StreamedCalls + ?Sized>(
    remote: &mut R,
    infobase: Guid,
    file: fs::File,
    opts: DumpOptions,
) -> Result<DumpSummary, DumpError> {
    let mut w = BufWriter::new(file);
    let summary = dump_to(remote, infobase, &mut w, opts)?;
    let file = w
        .into_inner()
        .map_err(|e| DumpError::Write(e.into_error()))?;
    file.sync_all().map_err(DumpError::Write)?;
    Ok(summary)
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> DumpError + '_ {
    move |source| DumpError::File {
        path: path.to_path_buf(),
        source,
    }
}

fn refuse_existing(path: &Path) -> Result<(), DumpError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(DumpError::Exists(path.to_path_buf())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(file_error(path)(e)),
    }
}

const PART_TRIES: u32 = 100;

fn create_part(path: &Path) -> Result<(PathBuf, fs::File), DumpError> {
    let Some(name) = path.file_name() else {
        return Err(file_error(path)(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the path names no file",
        )));
    };
    let mut last = None;
    for n in 0..PART_TRIES {
        let mut part = name.to_os_string();
        part.push(format!(".{}.{n}.part", std::process::id()));
        let part = path.with_file_name(part);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
        {
            Ok(f) => return Ok((part, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some((part, e)),
            Err(e) => return Err(file_error(&part)(e)),
        }
    }
    let (part, e) =
        last.unwrap_or_else(|| (path.to_path_buf(), io::ErrorKind::AlreadyExists.into()));
    Err(file_error(&part)(e))
}

fn place(part: &Path, path: &Path, overwrite: bool) -> Result<(), DumpError> {
    if !overwrite {
        if fs::hard_link(part, path).is_ok() {
            let _ = fs::remove_file(part);
            return Ok(());
        }
        refuse_existing(path)?;
    }
    rename(part, path)
}

const RENAME_TRIES: u32 = 5;
const RENAME_PAUSE: Duration = Duration::from_millis(200);

fn rename(part: &Path, path: &Path) -> Result<(), DumpError> {
    rename_with(part, path, RENAME_PAUSE, |a, b| fs::rename(a, b))
}

fn rename_with(
    part: &Path,
    path: &Path,
    pause: Duration,
    mut rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<(), DumpError> {
    let mut tries = 1;
    loop {
        match rename(part, path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && tries < RENAME_TRIES => {
                tries += 1;
                std::thread::sleep(pause);
            }
            Err(source) => {
                return Err(DumpError::Rename {
                    part: part.to_path_buf(),
                    path: path.to_path_buf(),
                    source,
                });
            }
        }
    }
}

fn sync_folder(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = fs::File::open(dir).and_then(|d| d.sync_all());
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn classify(e: NativeError, bytes: u64) -> DumpError {
    match e {
        NativeError::Server(text) => classify_text(text),
        NativeError::AccessDenied(text) => DumpError::AccessDenied(text),
        NativeError::LoginFailed(text) => DumpError::NotAuthenticated(text),
        NativeError::Io(_)
        | NativeError::Closed
        | NativeError::Timeout(_)
        | NativeError::Codec { .. }
        | NativeError::TooLarge(..) => DumpError::Interrupted { bytes, source: e },
        e => DumpError::Native(e),
    }
}

const BUSY: [&str; 3] = [
    "Ошибка исключительной блокировки",
    "База данных заблокирована",
    "Ошибка разделенного доступа",
];
const ACCESS_DENIED: [&str; 2] = ["Нарушение прав доступа", "Недостаточно прав"];
const NOT_AUTHENTICATED: [&str; 1] = ["Пользователь ИБ не идентифицирован"];

fn classify_text(text: String) -> DumpError {
    let has = |set: &[&str]| set.iter().any(|s| text.contains(s));
    if has(&BUSY) {
        DumpError::Busy {
            sessions: lock_holders(&text),
            text,
        }
    } else if has(&ACCESS_DENIED) {
        DumpError::AccessDenied(text)
    } else if has(&NOT_AUTHENTICATED) {
        DumpError::NotAuthenticated(text)
    } else {
        DumpError::Server(text)
    }
}

const COMPUTER: &str = "компьютер:";

pub fn lock_holders(text: &str) -> Vec<LockHolder> {
    let starts: Vec<usize> = text.match_indices(COMPUTER).map(|(i, _)| i).collect();
    starts
        .iter()
        .enumerate()
        .map(|(k, &at)| {
            let end = starts.get(k + 1).copied().unwrap_or(text.len());
            lock_holder(&text[at..end])
        })
        .collect()
}

fn lock_holder(seg: &str) -> LockHolder {
    let labels: [&[&str]; 5] = [
        &[COMPUTER],
        &["пользователь:"],
        &["сеанс :", "сеанс:"],
        &["сеанс начат:", "начат:"],
        &["приложение:"],
    ];
    let found: Vec<Option<(usize, usize)>> = labels
        .iter()
        .map(|forms| {
            forms
                .iter()
                .find_map(|f| seg.find(f).map(|i| (i, i + f.len())))
        })
        .collect();
    let value = |n: usize| -> String {
        let Some((_, from)) = found[n] else {
            return String::new();
        };
        let to = found
            .iter()
            .flatten()
            .map(|&(at, _)| at)
            .filter(|&at| at >= from)
            .min()
            .unwrap_or(seg.len());
        let v = &seg[from..to];
        v.split('\n')
            .next()
            .unwrap_or(v)
            .trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
            .to_string()
    };
    LockHolder {
        computer: value(0),
        user: value(1),
        session: value(2),
        started: value(3),
        application: value(4),
    }
}

struct Sink<'a, W: Write + ?Sized> {
    out: &'a mut W,
    bytes: u64,
    head: [u8; 9],
    head_len: usize,
    failed: Option<io::Error>,
}

impl<'a, W: Write + ?Sized> Sink<'a, W> {
    fn new(out: &'a mut W) -> Sink<'a, W> {
        Sink {
            out,
            bytes: 0,
            head: [0; 9],
            head_len: 0,
            failed: None,
        }
    }

    fn error(&mut self, e: NativeError) -> DumpError {
        match self.failed.take() {
            Some(failed) => DumpError::Write(failed),
            None => classify(e, self.bytes),
        }
    }
}

impl<W: Write + ?Sized> Write for Sink<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.out.write(buf) {
            Ok(n) => {
                let written = buf.get(..n).unwrap_or_default();
                let k = (self.head.len() - self.head_len).min(written.len());
                self.head[self.head_len..self.head_len + k].copy_from_slice(&written[..k]);
                self.head_len += k;
                self.bytes += n as u64;
                Ok(n)
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Err(e),
            Err(e) => {
                let kind = e.kind();
                self.failed = Some(e);
                Err(io::Error::new(kind, "the output of the DT failed"))
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
