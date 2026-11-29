use std::fmt;
use std::io::Write;
use std::str::FromStr;

use brace::Guid;

use super::NativeError;
use super::binary::designer;
pub use super::binary::designer::RemoteObjects;
pub use super::binary::value::FileStat;
use super::binary::value::Value;
use super::binary::{IFACE_FILE, IFACE_FILE_HOST};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Table {
    Params,
    Profile,
    Files,
    DepotFiles,
    Config,
    ConfigSave,
    ConfigCas,
    ConfigCasSave,
}

impl Table {
    pub const ALL: [Table; 8] = [
        Table::Params,
        Table::Profile,
        Table::Files,
        Table::DepotFiles,
        Table::Config,
        Table::ConfigSave,
        Table::ConfigCas,
        Table::ConfigCasSave,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Table::Params => "Params",
            Table::Profile => "Profile",
            Table::Files => "Files",
            Table::DepotFiles => "DepotFiles",
            Table::Config => "Config",
            Table::ConfigSave => "ConfigSave",
            Table::ConfigCas => "ConfigCAS",
            Table::ConfigCasSave => "ConfigCASSave",
        }
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Table {
    type Err = FileHostError;

    fn from_str(s: &str) -> Result<Table, FileHostError> {
        Table::ALL
            .into_iter()
            .find(|t| t.name() == s)
            .ok_or_else(|| FileHostError::UnknownTable(s.to_string()))
    }
}

pub const DEFAULT_BLOCK: u64 = 1 << 20;
pub const MAX_BLOCK: u64 = 64 << 20;

const _: () = assert!(MAX_BLOCK + (64 << 10) <= super::stream::MAX_MESSAGE as u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOptions {
    block: u64,
}

impl Default for ReadOptions {
    fn default() -> ReadOptions {
        ReadOptions {
            block: DEFAULT_BLOCK,
        }
    }
}

impl ReadOptions {
    pub fn with_block(block: u64) -> Result<ReadOptions, FileHostError> {
        if (1..=MAX_BLOCK).contains(&block) {
            Ok(ReadOptions { block })
        } else {
            Err(FileHostError::BadBlock(block))
        }
    }

    pub fn block(&self) -> u64 {
        self.block
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FileHostError {
    #[error(
        "unknown table {0:?}: the server has Params, Profile, Files, DepotFiles, Config, ConfigSave, ConfigCAS, \
         ConfigCASSave"
    )]
    UnknownTable(String),
    #[error("read block {0} is out of 1..={MAX_BLOCK} bytes")]
    BadBlock(u64),
    #[error("table {table} not found on the server or not available: {message}")]
    TableNotFound { table: Table, message: String },
    #[error("file {name} of {table} is gone since the listing or cannot be opened: {message}")]
    FileGone {
        table: Table,
        name: String,
        message: String,
    },
    #[error("file {name} of {table}: listed {listed} bytes, read {read}")]
    SizeMismatch {
        table: Table,
        name: String,
        listed: u64,
        read: u64,
    },
    #[error("{what} on {table}: server exception: {message}")]
    Server {
        table: Table,
        what: &'static str,
        message: String,
    },
    #[error("writing file {name} of {table}: {source}")]
    Write {
        table: Table,
        name: String,
        source: std::io::Error,
    },
    #[error("{what} on {table}: {source}")]
    Native {
        table: Table,
        what: &'static str,
        source: NativeError,
    },
    #[error("{what} on {table}: the connection was lost by an earlier call")]
    ConnectionLost { table: Table, what: &'static str },
}

impl FileHostError {
    fn connection_lost(&self) -> bool {
        matches!(self, FileHostError::ConnectionLost { .. })
            || matches!(
                self,
                FileHostError::Native {
                    source: NativeError::Io(_)
                        | NativeError::Closed
                        | NativeError::Timeout(_)
                        | NativeError::Codec { .. }
                        | NativeError::TooLarge(..),
                    ..
                }
            )
    }
}

pub struct FileHost<'r, R: RemoteObjects> {
    remote: &'r mut R,
    table: Table,
    host: Guid,
    held: bool,
    lost: bool,
}

impl<R: RemoteObjects> fmt::Debug for FileHost<'_, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileHost")
            .field("table", &self.table)
            .field("host", &self.host)
            .field("held", &self.held)
            .field("lost", &self.lost)
            .finish()
    }
}

impl<'r, R: RemoteObjects> FileHost<'r, R> {
    pub fn open(
        remote: &'r mut R,
        infobase: Guid,
        table: Table,
    ) -> Result<FileHost<'r, R>, FileHostError> {
        let host = match remote.call(infobase, designer::file_host(table.name())) {
            Ok(r) => designer::returned_object(&r).map_err(|e| FileHostError::TableNotFound {
                table,
                message: e.to_string(),
            })?,
            Err(NativeError::Server(message)) => {
                return Err(FileHostError::TableNotFound { table, message });
            }
            Err(e) => return Err(native(table, "getServerFileHost", e)),
        };
        let mut fh = FileHost {
            remote,
            table,
            host,
            held: true,
            lost: false,
        };
        let bound = fh
            .remote
            .bind(host, IFACE_FILE_HOST)
            .map(drop)
            .map_err(|e| fh.error("bind IFolderFileHost", e));
        bound.map(|()| fh)
    }

    pub fn table(&self) -> Table {
        self.table
    }

    pub fn object(&self) -> Guid {
        self.host
    }

    fn error(&mut self, what: &'static str, e: NativeError) -> FileHostError {
        let e = match e {
            NativeError::Server(message) => FileHostError::Server {
                table: self.table,
                what,
                message,
            },
            e => native(self.table, what, e),
        };
        self.lost |= e.connection_lost();
        e
    }

    fn alive(&self, what: &'static str) -> Result<(), FileHostError> {
        if self.lost {
            Err(FileHostError::ConnectionLost {
                table: self.table,
                what,
            })
        } else {
            Ok(())
        }
    }

    fn release_after<T>(
        &mut self,
        object: Guid,
        result: Result<T, FileHostError>,
    ) -> Result<T, FileHostError> {
        if self.lost {
            return result;
        }
        let released = self
            .remote
            .release(object)
            .map_err(|e| self.error("release", e));
        match (result, released) {
            (Ok(_), Err(e)) => Err(e),
            (result, _) => result,
        }
    }

    pub fn list(&mut self) -> Result<Vec<FileStat>, FileHostError> {
        self.alive("find")?;
        let r = self
            .remote
            .call(self.host, designer::find("", Some("*.*")))
            .map_err(|e| self.error("find", e))?;
        let stat = r.ret.as_ref().and_then(Value::as_object);
        let files = designer::found(&r)
            .map(|(_, files)| files)
            .map_err(|e| self.error("find", e));
        match stat {
            Some(stat) => self.release_after(stat, files),
            None => files,
        }
    }

    pub fn read_to<W: Write + ?Sized>(
        &mut self,
        file: &FileStat,
        out: &mut W,
        opt: ReadOptions,
    ) -> Result<u64, FileHostError> {
        self.alive("open")?;
        let opened = match self.remote.call(self.host, designer::open(&file.name)) {
            Ok(r) => designer::returned_object(&r).map_err(|e| self.error("open", e))?,
            Err(NativeError::Server(message)) => {
                return Err(FileHostError::FileGone {
                    table: self.table,
                    name: file.name.clone(),
                    message,
                });
            }
            Err(e) => return Err(self.error("open", e)),
        };
        let read = self.read_open(opened, file, out, opt);
        self.release_after(opened, read)
    }

    fn read_open<W: Write + ?Sized>(
        &mut self,
        object: Guid,
        file: &FileStat,
        out: &mut W,
        opt: ReadOptions,
    ) -> Result<u64, FileHostError> {
        self.remote
            .bind(object, IFACE_FILE)
            .map_err(|e| self.error("bind IFolderFileEx", e))?;
        let table = self.table;
        let mismatch = |read| FileHostError::SizeMismatch {
            table,
            name: file.name.clone(),
            listed: file.size,
            read,
        };
        let mut done = 0u64;
        loop {
            let r = self
                .remote
                .call(object, designer::read(done, opt.block))
                .map_err(|e| self.error("read", e))?;
            let block = designer::read_block(r).map_err(|e| self.error("read", e))?;
            if block.is_empty() {
                break;
            }
            done = done.saturating_add(block.len() as u64);
            if done > file.size {
                return Err(mismatch(done));
            }
            out.write_all(&block)
                .map_err(|source| FileHostError::Write {
                    table: self.table,
                    name: file.name.clone(),
                    source,
                })?;
        }
        if done == file.size {
            Ok(done)
        } else {
            Err(mismatch(done))
        }
    }

    pub fn read_vec(
        &mut self,
        file: &FileStat,
        opt: ReadOptions,
    ) -> Result<Vec<u8>, FileHostError> {
        let mut out = Vec::with_capacity(usize::try_from(file.size.min(MAX_BLOCK)).unwrap_or(0));
        self.read_to(file, &mut out, opt)?;
        Ok(out)
    }

    pub fn close(mut self) -> Result<(), FileHostError> {
        self.held = false;
        self.alive("release IFolderFileHost")?;
        let host = self.host;
        self.remote
            .release(host)
            .map_err(|e| self.error("release IFolderFileHost", e))
    }
}

impl<R: RemoteObjects> Drop for FileHost<'_, R> {
    fn drop(&mut self) {
        if self.held && !self.lost {
            let _ = self.remote.release(self.host);
        }
    }
}

fn native(table: Table, what: &'static str, source: NativeError) -> FileHostError {
    FileHostError::Native {
        table,
        what,
        source,
    }
}
