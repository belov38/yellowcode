use brace::Guid;

use super::NativeError;
use super::binary::call::{Call, ValueReply};
pub use super::binary::designer::RemoteObjects;
use super::binary::value::Value;
use super::binary::wire::{Atom, Item};
use super::binary::{IFACE_DATABASE_EX, T_SDBL_RESULT, designer, guid};

pub const EXTENSIONS_QUERY: &str = "SELECT ID,ExtensionOrder,ExtName,UpdateTime,ExtensionUsePurpose,ExtensionScope,\
     ExtensionZippedInfo,MasterNode,UsedInDistributedInfoBase,Version FROM ExtensionsInfo ORDER BY \
     SUBSTRING(MasterNode, 1, 34) = \"0:00000000000000000000000000000000\",ExtensionUsePurpose,ExtensionScope,\
     ExtensionOrder";

const COLUMNS: [&str; 10] = [
    "ID",
    "ExtensionOrder",
    "ExtName",
    "UpdateTime",
    "ExtensionUsePurpose",
    "ExtensionScope",
    "ExtensionZippedInfo",
    "MasterNode",
    "UsedInDistributedInfoBase",
    "Version",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionsInfoRow {
    pub id: [u8; 16],
    pub id_table: i64,
    pub order: i64,
    pub name: String,
    pub update_time: i64,
    pub purpose: i64,
    pub scope: i64,
    pub zipped_info: Vec<u8>,
    pub master_node: String,
    pub used_in_distributed_infobase: bool,
    pub version: i64,
}

fn idrref(g: Guid) -> [u8; 16] {
    let b = g.as_bytes();
    let mut id = [0u8; 16];
    id[..8].copy_from_slice(&b[8..]);
    id[8..10].copy_from_slice(&b[6..8]);
    id[10..12].copy_from_slice(&b[4..6]);
    id[12..].copy_from_slice(&b[..4]);
    id
}

#[derive(Debug, thiserror::Error)]
pub enum ExtInfoError {
    #[error("getServerDataBase gave no database object: log in with an infobase user")]
    NoDatabase,
    #[error(
        "IDataBaseEx of {methods} methods on {build}: the index of executeSDBLEx_SOS is known for 8.3.25 and 8.5.1 \
         with 57 methods and 8.3.27 with 59 only; the query was not sent"
    )]
    UnknownDatabase { build: String, methods: u32 },
    #[error(
        "executeSDBLEx_SOS, the method {index} of {methods} of IDataBaseEx on {build}, gave no table (Undefined): \
         the method at this index is likely another one on this build"
    )]
    NoTable {
        build: String,
        methods: u32,
        index: u32,
    },
    #[error("{what}: server exception: {message}")]
    Server { what: &'static str, message: String },
    #[error("the rows of _ExtensionsInfo: {0}")]
    Rows(String),
    #[error("{what}: {source}")]
    Native {
        what: &'static str,
        source: NativeError,
    },
}

impl ExtInfoError {
    fn of(what: &'static str, e: NativeError) -> ExtInfoError {
        match e {
            NativeError::Server(message) | NativeError::Retry(message) => {
                ExtInfoError::Server { what, message }
            }
            source => ExtInfoError::Native { what, source },
        }
    }

    fn connection_lost(&self) -> bool {
        matches!(
            self,
            ExtInfoError::Native {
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

struct Run<'r, R: RemoteObjects> {
    remote: &'r mut R,
    build: &'r str,
    lost: bool,
}

impl<R: RemoteObjects> Run<'_, R> {
    fn check<T>(&mut self, r: Result<T, ExtInfoError>) -> Result<T, ExtInfoError> {
        if let Err(e) = &r {
            self.lost |= e.connection_lost();
        }
        r
    }

    fn call(
        &mut self,
        what: &'static str,
        object: Guid,
        call: Call,
    ) -> Result<ValueReply, ExtInfoError> {
        let r = self
            .remote
            .call(object, call)
            .map_err(|e| ExtInfoError::of(what, e));
        self.check(r)
    }

    fn bind(&mut self, object: Guid) -> Result<u32, ExtInfoError> {
        const WHAT: &str = "bind IDataBaseEx";
        let r = self
            .remote
            .bind(object, IFACE_DATABASE_EX)
            .map_err(|e| ExtInfoError::of(WHAT, e));
        self.check(r)
    }

    fn release(&mut self, object: Guid) -> Result<(), ExtInfoError> {
        if self.lost {
            return Ok(());
        }
        let r = self
            .remote
            .release(object)
            .map_err(|e| ExtInfoError::of("release IDataBaseEx", e));
        self.check(r)
    }

    fn database(&mut self, infobase: Guid) -> Result<Guid, ExtInfoError> {
        const WHAT: &str = "getServerDataBase";
        let r = self.call(WHAT, infobase, designer::server_database())?;
        match r.ret {
            Some(Value::ObjectRef(g)) => Ok(g),
            Some(Value::Undefined) => Err(ExtInfoError::NoDatabase),
            other => Err(ExtInfoError::Native {
                what: WHAT,
                source: NativeError::Malformed(format!("returned {other:?}")),
            }),
        }
    }

    fn select(&mut self, db: Guid) -> Result<Vec<ExtensionsInfoRow>, ExtInfoError> {
        let methods = self.bind(db)?;
        let index = designer::execute_sdbl_index(self.build, methods).ok_or_else(|| {
            ExtInfoError::UnknownDatabase {
                build: self.build.to_string(),
                methods,
            }
        })?;
        let r = self.call(
            "executeSDBLEx_SOS",
            db,
            designer::execute_sdbl(index, EXTENSIONS_QUERY),
        )?;
        if matches!(r.ret, Some(Value::Undefined)) {
            return Err(ExtInfoError::NoTable {
                build: self.build.to_string(),
                methods,
                index,
            });
        }
        rows(&r)
    }

    fn update_off(&mut self, infobase: Guid) -> Result<(), ExtInfoError> {
        if self.lost {
            return Ok(());
        }
        self.call(
            "setServerDataBaseUpdateMode(false)",
            infobase,
            designer::set_update_mode(false),
        )
        .map(drop)
    }
}

fn first_error<T>(
    result: Result<T, ExtInfoError>,
    cleanup: Result<(), ExtInfoError>,
) -> Result<T, ExtInfoError> {
    match (result, cleanup) {
        (Ok(_), Err(e)) => Err(e),
        (result, _) => result,
    }
}

pub fn extensions_info<R: RemoteObjects>(
    remote: &mut R,
    infobase: Guid,
    build: &str,
) -> Result<Vec<ExtensionsInfoRow>, ExtInfoError> {
    let mut run = Run {
        remote,
        build,
        lost: false,
    };
    run.call(
        "setServerDataBaseUpdateMode(true)",
        infobase,
        designer::set_update_mode(true),
    )?;
    let (db, rows) = match run.database(infobase) {
        Ok(db) => (Some(db), run.select(db)),
        Err(e) => (None, Err(e)),
    };
    let off = run.update_off(infobase);
    let released = match db {
        Some(db) => run.release(db),
        None => Ok(()),
    };
    first_error(first_error(rows, off), released)
}

fn bad(what: impl Into<String>) -> ExtInfoError {
    ExtInfoError::Rows(what.into())
}

struct Cursor<'a> {
    items: &'a [Item],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn next(&mut self, what: &str) -> Result<&'a Item, ExtInfoError> {
        let it = self
            .items
            .get(self.at)
            .ok_or_else(|| bad(format!("the table ends before {what}")))?;
        self.at += 1;
        Ok(it)
    }

    fn done(&self) -> bool {
        self.at == self.items.len()
    }

    fn mark(&mut self, want: u8, what: &str) -> Result<(), ExtInfoError> {
        let got = self.next(what)?.as_atom().and_then(Atom::as_str);
        if got.as_deref().map(str::as_bytes) == Some(&[want]) {
            Ok(())
        } else {
            Err(bad(format!(
                "{what}: {got:?} instead of the mark {:?}",
                char::from(want)
            )))
        }
    }

    fn int(&mut self, what: &str) -> Result<i64, ExtInfoError> {
        self.next(what)?
            .as_int()
            .and_then(|v| i64::try_from(v).ok())
            .ok_or_else(|| bad(format!("{what} is not an integer")))
    }

    fn str(&mut self, what: &str) -> Result<String, ExtInfoError> {
        self.next(what)?
            .as_atom()
            .and_then(Atom::as_str)
            .ok_or_else(|| bad(format!("{what} is not a string")))
    }

    fn guid(&mut self, what: &str) -> Result<Guid, ExtInfoError> {
        self.next(what)?
            .as_atom()
            .and_then(Atom::as_guid)
            .ok_or_else(|| bad(format!("{what} is not a GUID")))
    }

    fn binary(&mut self, what: &str) -> Result<Vec<u8>, ExtInfoError> {
        let list = self
            .next(what)?
            .as_list()
            .ok_or_else(|| bad(format!("{what} is not a list of bytes")))?;
        let mut out = Vec::new();
        for it in list {
            let b = it
                .as_atom()
                .and_then(Atom::as_bytes)
                .ok_or_else(|| bad(format!("{what}: a piece is not bytes")))?;
            out.extend_from_slice(&b);
        }
        Ok(out)
    }

    fn any_mark(&mut self, what: &str) -> Result<String, ExtInfoError> {
        self.next(what)?
            .as_atom()
            .and_then(Atom::as_str)
            .ok_or_else(|| bad(format!("{what}: no mark")))
    }

    fn sized_bytes(&mut self, what: &str) -> Result<Vec<u8>, ExtInfoError> {
        let len = self.int(what)?;
        let b = self
            .next(what)?
            .as_atom()
            .and_then(Atom::as_bytes)
            .ok_or_else(|| bad(format!("{what}: not bytes after the mark 'B'")))?;
        if usize::try_from(len).ok() != Some(b.len()) {
            return Err(bad(format!(
                "{what}: {} bytes, the length says {len}",
                b.len()
            )));
        }
        Ok(b.to_vec())
    }

    fn binary_value(&mut self, what: &str) -> Result<Vec<u8>, ExtInfoError> {
        match self.any_mark(what)?.as_str() {
            "H" => self.binary(what),
            "B" => self.sized_bytes(what),
            got => Err(bad(format!(
                "{what}: {got:?} instead of the mark 'H' or 'B'"
            ))),
        }
    }

    fn row_version(&mut self, what: &str) -> Result<i64, ExtInfoError> {
        match self.any_mark(what)?.as_str() {
            "V" => self.int(what),
            "B" => {
                let b = self.sized_bytes(what)?;
                let b: [u8; 8] = b
                    .try_into()
                    .map_err(|b: Vec<u8>| bad(format!("{what}: {} bytes, not 8", b.len())))?;
                i64::try_from(u64::from_be_bytes(b))
                    .map_err(|_| bad(format!("{what}: {b:02x?} is out of range")))
            }
            got => Err(bad(format!(
                "{what}: {got:?} instead of the mark 'V' or 'B'"
            ))),
        }
    }

    fn value<T>(
        &mut self,
        want: u8,
        what: &str,
        read: impl FnOnce(&mut Self, &str) -> Result<T, ExtInfoError>,
    ) -> Result<T, ExtInfoError> {
        self.mark(want, what)?;
        read(self, what)
    }
}

pub fn rows(r: &ValueReply) -> Result<Vec<ExtensionsInfoRow>, ExtInfoError> {
    let rest = match &r.ret {
        Some(Value::Typed { ty, rest }) if *ty == guid(T_SDBL_RESULT) => rest,
        other => return Err(bad(format!("the query returned {other:?}"))),
    };
    let table = match rest.as_slice() {
        [one, table] if one.as_int() == Some(1) => table
            .as_list()
            .ok_or_else(|| bad("the result is not a list"))?,
        _ => return Err(bad("the result is not 1,{…}")),
    };
    let mut c = Cursor {
        items: table,
        at: 0,
    };
    c.mark(b'T', "the head")?;
    let (two, one) = (c.int("the head")?, c.int("the head")?);
    let empty = c.value(b'S', "the head", Cursor::str)?;
    if (two, one, empty.as_str()) != (2, 1, "") {
        return Err(bad(format!(
            "the head is \"T\",{two},{one},\"S\",{empty:?}, not \"T\",2,1,\"S\",\"\""
        )));
    }
    c.mark(b'T', "the table")?;
    let count = c.int("the table")?;
    let n = c.int("the column count")?;
    if n != COLUMNS.len() as i64 {
        return Err(bad(format!("{n} columns instead of {}", COLUMNS.len())));
    }
    for name in COLUMNS {
        let got = c.value(b'S', "a column", Cursor::str)?;
        if got != name {
            return Err(bad(format!("column {got:?} instead of {name:?}")));
        }
    }
    let mut out = Vec::new();
    while !c.done() {
        out.push(row(&mut c)?);
    }
    if count != out.len() as i64 + 1 {
        return Err(bad(format!(
            "{} rows, the table says {count} - 1",
            out.len()
        )));
    }
    Ok(out)
}

fn row(c: &mut Cursor<'_>) -> Result<ExtensionsInfoRow, ExtInfoError> {
    let [
        c_id,
        c_order,
        c_name,
        c_update,
        c_purpose,
        c_scope,
        c_zipped,
        c_master,
        c_dib,
        c_version,
    ] = COLUMNS;
    let id_table = c.value(b'R', c_id, Cursor::int)?;
    let id = idrref(c.guid(c_id)?);
    let order = c.value(b'N', c_order, Cursor::int)?;
    let name = c.value(b'S', c_name, Cursor::str)?;
    let update_time = c.value(b'D', c_update, Cursor::int)?;
    let purpose = c.value(b'N', c_purpose, Cursor::int)?;
    let scope = c.value(b'N', c_scope, Cursor::int)?;
    let zipped_info = c.binary_value(c_zipped)?;
    let master_node = c.value(b'S', c_master, Cursor::str)?;
    let used_in_distributed_infobase = match c.value(b'L', c_dib, Cursor::int)? {
        0 => false,
        1 => true,
        v => return Err(bad(format!("{c_dib} is {v}"))),
    };
    let version = c.row_version(c_version)?;
    Ok(ExtensionsInfoRow {
        id,
        id_table,
        order,
        name,
        update_time,
        purpose,
        scope,
        zipped_info,
        master_node,
        used_in_distributed_infobase,
        version,
    })
}
