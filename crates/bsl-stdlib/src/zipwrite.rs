use crate::binary::{SharedStream, stream_of, write_stream};
use crate::bind::{arg_value, is_given, key_error, msg, type_mismatch};
use crate::collections::{not_implemented, type_name};
use crate::fs::{fs, fs_error};
use crate::typedesc::idx;
use crate::ziparc::{NOT_OPEN, member};
use bsl_lib::codec::{CodePages, EncodingName, encode, resolve};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, FsError, FsErrorKind, HostError, HostObject, MemberId,
    Registry, RetainedMemory, TypeId, TypeImpl, Value,
};
use platform_catalog::messages::text_key;
use std::any::Any;
use std::cell::RefCell;
use std::io::{Cursor, Write};
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "ЗаписьZipФайла";

const MADE_BY: u16 = 0x032E;
const NEEDED: u16 = 20;
const NEEDED_AES: u16 = 51;
const EXTERNAL: u32 = 0x81B4_0000;
const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_DESCRIPTOR: u16 = 0x0008;
const FLAG_UTF8: u16 = 0x0800;
const AES_FIELD: u16 = 0x9901;
const UNICODE_PATH_FIELD: u16 = 0x7075;

const OS_FILE_NOT_FOUND: &str = "2(0x00000002): The system cannot find the file specified. ";
const OS_PATH_NOT_FOUND: &str = "3(0x00000003): The system cannot find the path specified. ";
const DIR_NOT_FOUND: &str = "core85:IDS_FERROR_DIRNOTFOUND";

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

pub(crate) fn register(reg: &mut Registry) {
    reg.type_impl(
        idx("ZipFileWriter"),
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Method {
    Store,
    Deflate,
    Bzip2,
}

#[derive(Clone, Copy)]
enum Crypt {
    ZipCrypto,
    Aes(zip::AesMode),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    Utf8,
    System,
}

enum Target {
    File(String),
    Stream(SharedStream),
}

struct Entry {
    shown: String,
    raw_name: Vec<u8>,
    flags: u16,
    method: u16,
    needed: u16,
    time: u16,
    date: u16,
    crc: u32,
    size: u32,
    data: Vec<u8>,
    extra: Vec<u8>,
}

struct Settings {
    password: Option<String>,
    comment: String,
    method: Method,
    level: Option<i64>,
    crypt: Option<Crypt>,
    names: Names,
}

struct Open {
    target: Option<Target>,
    settings: Settings,
    entries: Vec<Entry>,
    held: u64,
}

struct Writer {
    state: RefCell<Option<Open>>,
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let w = Writer {
        state: RefCell::new(None),
    };
    if args.iter().any(|a| is_given(Some(a))) {
        let open = open_args(ex, args, true)?;
        *w.state.borrow_mut() = Some(open);
    } else {
        *w.state.borrow_mut() = Some(Open {
            target: None,
            settings: Settings {
                password: None,
                comment: String::new(),
                method: Method::Deflate,
                level: None,
                crypt: None,
                names: Names::Utf8,
            },
            entries: Vec::new(),
            held: 0,
        });
    }
    Ok(Value::Object(Rc::new(w)))
}

fn enum_arg(
    ex: &mut Execution,
    a: Option<&Arg>,
    ty: &str,
    what: &str,
) -> CallResult<Option<&'static str>> {
    let v = arg_value(ex, a)?;
    if matches!(v, Value::Undefined) {
        return Ok(None);
    }
    match crate::enums::as_enum_value(&v) {
        Some(e) if e.type_idx() == idx(ty) => Ok(Some(e.name_en())),
        _ => Err(refuse(&format!("{what}: значение вне наблюдений")).into()),
    }
}

fn open_args(ex: &mut Execution, args: &[Arg], ctor: bool) -> CallResult<Open> {
    let target = match arg_value(ex, args.first())? {
        Value::String(s) => {
            let p = s.to_string_lossy();
            if p.is_empty() {
                return Err(refuse("Открыть: пустое имя файла").into());
            }
            Target::File(p)
        }
        ref v @ Value::Object(_) => match stream_of(v) {
            Some(s) => Target::Stream(s),
            None => return Err(refuse("Открыть: цель не строка и не поток").into()),
        },
        _ => return Err(refuse("Открыть: цель вне наблюдений").into()),
    };
    let password = match arg_value(ex, args.get(1))? {
        Value::Undefined => None,
        Value::String(s) if !s.is_empty() => Some(s.to_string_lossy()),
        _ => return Err(refuse("Открыть: пароль вне наблюдений").into()),
    };
    let comment = match arg_value(ex, args.get(2))? {
        Value::Undefined => String::new(),
        Value::String(s) => s.to_string_lossy(),
        _ if ctor => {
            let mut e = type_mismatch(3);
            if let bsl_vm::MsgRef::Key(k) = &mut e.msg {
                k.suffix = format!(
                    " ({})",
                    text_key(msg::ZIP_INVALID_PASSWORD, ex.lang()).unwrap_or_default()
                );
            }
            return Err(e.into());
        }
        _ => return Err(refuse("Открыть: комментарий не строка").into()),
    };
    let method = match enum_arg(ex, args.get(3), "ZIPCompressionMethod", "МетодСжатия")?
    {
        None | Some("Deflate") => Method::Deflate,
        Some("Copy") => Method::Store,
        Some("BZIP2") => Method::Bzip2,
        Some(_) => return Err(refuse("Открыть: метод сжатия").into()),
    };
    let level = match enum_arg(ex, args.get(4), "ZIPCompressionLevel", "УровеньСжатия")?
    {
        None => None,
        Some("Minimum") => Some(1),
        Some("Optimal") => Some(6),
        Some("Maximum") => Some(9),
        Some(_) => return Err(refuse("Открыть: уровень сжатия").into()),
    };
    let crypt = match enum_arg(ex, args.get(5), "ZIPEncryptionMethod", "МетодШифрования")?
    {
        None | Some("Zip20") => Crypt::ZipCrypto,
        Some("AES128") => Crypt::Aes(zip::AesMode::Aes128),
        Some("AES192") => Crypt::Aes(zip::AesMode::Aes192),
        Some("AES256") => Crypt::Aes(zip::AesMode::Aes256),
        Some(_) => return Err(refuse("Открыть: метод шифрования").into()),
    };
    let names = match enum_arg(
        ex,
        args.get(6),
        "FileNamesEncodingInZipFile",
        "КодировкаИмён",
    )? {
        None | Some("Auto" | "UTF8") => Names::Utf8,
        Some("OSEncodingWithUTF8") => Names::System,
        Some(_) => return Err(refuse("Открыть: кодировка имён").into()),
    };
    if args.len() > 7 {
        return Err(refuse("Открыть: больше параметров, чем наблюдалось").into());
    }
    Ok(Open {
        target: Some(target),
        settings: Settings {
            crypt: password.as_ref().map(|_| crypt),
            password,
            comment,
            method,
            level,
            names,
        },
        entries: Vec::new(),
        held: 0,
    })
}

fn relative(path: &str, base: &str) -> Result<String, HostError> {
    let fold = |s: &str| s.replace('/', "\\").to_lowercase();
    let (p, b) = (fold(path), fold(base));
    if b.split('\\').any(|seg| seg == "..") || b.contains("\\\\") || !p.starts_with(&b) {
        return Err(refuse("Добавить: путь элемента вне каталога"));
    }
    let same_len = p.len() == path.len() && b.len() == base.len();
    let at_separator = b.ends_with('\\') || p[b.len()..].starts_with('\\');
    let rel = path.get(base.len()..).unwrap_or_default();
    if !same_len || !at_separator || rel.is_empty() {
        return Err(refuse("Добавить: путь элемента вне каталога"));
    }
    Ok(rel.trim_start_matches(['\\', '/']).to_string())
}

fn dos_time(d: bsl_prim::BslDate) -> (u16, u16) {
    let p = d.parts();
    if p.year < 1980 {
        return (0, (1 << 5) | 1);
    }
    let time = (p.hour << 11) | (p.minute << 5) | (p.second / 2);
    let date = ((p.year - 1980).min(127) << 9) | (p.month << 5) | p.day;
    (
        u16::try_from(time).unwrap_or(0),
        u16::try_from(date).unwrap_or(0),
    )
}

fn system_name(name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    match resolve(EncodingName::System, &CodePages::STAND) {
        Ok((enc, _)) => encode(&units, enc),
        Err(_) => name
            .bytes()
            .map(|b| if b.is_ascii() { b } else { b'?' })
            .collect(),
    }
}

fn le16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn le32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn rd16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn rd32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn stored_item(archive: &[u8]) -> Option<(u16, u32, Vec<u8>, Vec<u8>)> {
    let end = archive.len().checked_sub(22)?;
    if rd32(archive, end)? != 0x0605_4B50 {
        return None;
    }
    let cd = usize::try_from(rd32(archive, end + 16)?).ok()?;
    if rd32(archive, cd)? != 0x0201_4B50 {
        return None;
    }
    let method = rd16(archive, cd + 10)?;
    let crc = rd32(archive, cd + 16)?;
    let csize = usize::try_from(rd32(archive, cd + 20)?).ok()?;
    let name_len = usize::from(rd16(archive, cd + 28)?);
    let extra_len = usize::from(rd16(archive, cd + 30)?);
    let local = usize::try_from(rd32(archive, cd + 42)?).ok()?;
    let extra = archive.get(cd + 46 + name_len..cd + 46 + name_len + extra_len)?;
    let mut aes = Vec::new();
    let mut i = 0;
    while i + 4 <= extra.len() {
        let id = rd16(extra, i)?;
        let len = usize::from(rd16(extra, i + 2)?);
        if id == AES_FIELD {
            aes = extra.get(i..i + 4 + len)?.to_vec();
        }
        i += 4 + len;
    }
    let start = local
        + 30
        + usize::from(rd16(archive, local + 26)?)
        + usize::from(rd16(archive, local + 28)?);
    Some((
        method,
        crc,
        archive.get(start..start + csize)?.to_vec(),
        aes,
    ))
}

fn pack(
    data: &[u8],
    s: &Settings,
    time: (u16, u16),
) -> Result<(u16, u32, Vec<u8>, Vec<u8>), String> {
    use zip::write::SimpleFileOptions;
    let (method, level) = match s.method {
        Method::Store => (zip::CompressionMethod::Stored, None),
        Method::Deflate => (zip::CompressionMethod::Deflated, s.level),
        Method::Bzip2 => (zip::CompressionMethod::Bzip2, None),
    };
    let dt = zip::DateTime::try_from_msdos(time.1, time.0).map_err(|e| e.to_string())?;
    let mut o = SimpleFileOptions::default()
        .compression_method(method)
        .compression_level(level)
        .last_modified_time(dt);
    let password = s.password.as_deref().unwrap_or_default();
    match s.crypt {
        None => {}
        Some(Crypt::ZipCrypto) => {
            use zip::unstable::write::FileOptionsExt;
            o = o
                .with_deprecated_encryption(password.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        Some(Crypt::Aes(mode)) => o = o.with_aes_encryption(mode, password),
    }
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    w.start_file("x", o).map_err(|e| e.to_string())?;
    w.write_all(data).map_err(|e| e.to_string())?;
    let bytes = w.finish().map_err(|e| e.to_string())?.into_inner();
    stored_item(&bytes).ok_or_else(|| "the archive of the crate".to_owned())
}

fn split(path: &str) -> Option<(&str, &str)> {
    let i = path.rfind(['\\', '/'])?;
    Some((&path[..=i], &path[i + 1..]))
}

impl Writer {
    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match ru {
            "Открыть" => {
                {
                    let st = self.state.borrow();
                    match &*st {
                        Some(o) if o.target.is_none() && o.entries.is_empty() => {}
                        _ => return Err(refuse("Открыть: открытая или закрытая запись").into()),
                    }
                }
                let open = open_args(ex, args, false)?;
                *self.state.borrow_mut() = Some(open);
                Ok(Value::Undefined)
            }
            "Добавить" => self.add(ex, args),
            "Записать" => self.write(ex),
            _ => Err(refuse(ru).into()),
        }
    }

    fn add(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        if self.state.borrow().is_none() {
            return Err(HostError::key(NOT_OPEN).into());
        }
        let path = match arg_value(ex, args.first())? {
            Value::String(s) => s.to_string_lossy(),
            _ => return Err(refuse("Добавить: путь не строка").into()),
        };
        let store =
            enum_arg(ex, args.get(1), "ZIPStorePathMode", "Добавить")?.unwrap_or("DontStorePath");
        let recursive = match enum_arg(ex, args.get(2), "ZIPSubDirProcessingMode", "Добавить")?
        {
            None | Some("DontProcess") => false,
            Some(_) => true,
        };
        let Some((dir, mask)) = split(&path) else {
            return Err(refuse("Добавить: путь без каталога").into());
        };
        let f = fs(ex, &path)?;
        let fsys = f.get();
        let is_dir = |p: &str| -> CallResult<bool> {
            Ok(fsys.stat(p).map_err(fs_error)?.is_some_and(|s| s.is_dir))
        };
        let folder = dir.trim_end_matches(['\\', '/']);
        if !is_dir(folder)? {
            return Err(refuse("Добавить: каталог пути не найден").into());
        }
        let mut files: Vec<(String, String)> = Vec::new();
        if mask.is_empty() {
            if store != "StoreRelativePath" || !recursive {
                return Err(refuse("Добавить: каталог с разделителем в этом режиме").into());
            }
            let Some((parent, _)) = split(folder) else {
                return Err(refuse("Добавить: каталог без родителя").into());
            };
            for p in fsys.list(folder, "*", true).map_err(fs_error)? {
                if is_dir(&p)? {
                    continue;
                }
                let rel = relative(&p, parent)?;
                files.push((p, rel));
            }
        } else {
            let found = fsys.list(folder, mask, recursive).map_err(fs_error)?;
            if found.is_empty() {
                let e = if mask.contains(['*', '?']) {
                    key_error(
                        DIR_NOT_FOUND,
                        Vec::new(),
                        format!(" 'file://{path}'. {OS_PATH_NOT_FOUND}"),
                    )
                } else {
                    key_error(
                        msg::FILE_NOT_FOUND,
                        Vec::new(),
                        format!(" '{path}'. {OS_FILE_NOT_FOUND}"),
                    )
                };
                return Err(e.into());
            }
            for p in found {
                if is_dir(&p)? {
                    continue;
                }
                let name = match store {
                    "DontStorePath" => split(&p).map_or(p.as_str(), |(_, n)| n).to_string(),
                    "StoreRelativePath" => relative(&p, dir)?,
                    "StoreFullPath" => match p.get(1..3) {
                        Some(":\\" | ":/") => p[3..].to_string(),
                        _ => return Err(refuse("Добавить: полный путь без диска").into()),
                    },
                    _ => return Err(refuse("Добавить: режим сохранения путей").into()),
                };
                files.push((p, name.replace('/', "\\")));
            }
        }
        for (source, name) in files {
            self.add_file(ex, fsys, &source, &name)?;
        }
        Ok(Value::Undefined)
    }

    fn add_file(
        &self,
        ex: &mut Execution,
        fsys: &dyn bsl_vm::FileSystem,
        source: &str,
        shown: &str,
    ) -> CallResult<()> {
        {
            let st = self.state.borrow();
            let Some(o) = st.as_ref() else {
                return Err(HostError::key(NOT_OPEN).into());
            };
            ex.charge(o.entries.len() as u64 + 1)?;
            let folded = shown.to_lowercase();
            for e in &o.entries {
                if e.shown == shown {
                    return Err(key_error(
                        msg::ZIP_FILE_ALREADY_ADDED,
                        Vec::new(),
                        format!(": {shown} - {source}"),
                    )
                    .into());
                }
                if e.shown.to_lowercase() == folded {
                    return Err(refuse("Добавить: имя другого регистра").into());
                }
            }
        }
        let Some(stat) = fsys.stat(source).map_err(fs_error)? else {
            return Err(fs_error(FsError {
                kind: FsErrorKind::NotFound,
                path: source.to_owned(),
            })
            .into());
        };
        let held = self.state.borrow().as_ref().map_or(0, |o| o.held);
        ex.reserve(held.saturating_add(stat.size.saturating_mul(3)))?;
        let data = fsys.read(source).map_err(fs_error)?;
        ex.charge(data.len() as u64 / 64 + 1)?;
        let time = dos_time(stat.modified_utc);
        let mut st = self.state.borrow_mut();
        let Some(o) = st.as_mut() else {
            return Err(HostError::key(NOT_OPEN).into());
        };
        let (method, crc, stored, aes) =
            pack(&data, &o.settings, time).map_err(|e| refuse(&format!("Добавить: {e}")))?;
        let zip_name = shown.replace('\\', "/");
        let mut flags = 0;
        let mut extra = aes;
        let raw_name = match o.settings.names {
            Names::Utf8 => {
                flags |= FLAG_UTF8;
                zip_name.as_bytes().to_vec()
            }
            Names::System => {
                let raw = system_name(&zip_name);
                if !zip_name.is_ascii() {
                    let u = zip_name.as_bytes();
                    le16(&mut extra, UNICODE_PATH_FIELD);
                    le16(&mut extra, u16::try_from(5 + u.len()).unwrap_or(u16::MAX));
                    extra.push(1);
                    le32(&mut extra, crc32fast::hash(&raw));
                    extra.extend_from_slice(u);
                }
                raw
            }
        };
        if matches!(o.settings.method, Method::Bzip2) && o.settings.crypt.is_some() {
            return Err(refuse("Добавить: BZIP2 с паролем").into());
        }
        let needed = match o.settings.crypt {
            Some(Crypt::ZipCrypto) => {
                flags |= FLAG_ENCRYPTED | FLAG_DESCRIPTOR;
                NEEDED
            }
            Some(Crypt::Aes(_)) => {
                flags |= FLAG_ENCRYPTED;
                NEEDED_AES
            }
            None => NEEDED,
        };
        let size = u32::try_from(data.len()).map_err(|_| refuse("Добавить: файл больше 4 ГБ"))?;
        if u32::try_from(stored.len()).is_err() {
            return Err(refuse("Добавить: файл больше 4 ГБ").into());
        }
        o.held = o
            .held
            .saturating_add(stored.len() as u64 + raw_name.len() as u64 + 128);
        o.entries.push(Entry {
            shown: shown.to_owned(),
            raw_name,
            flags,
            method,
            needed,
            time: time.0,
            date: time.1,
            crc,
            size,
            data: stored,
            extra,
        });
        Ok(())
    }

    fn write(&self, ex: &mut Execution) -> CallResult<Value> {
        let Some(mut o) = self.state.borrow_mut().take() else {
            return Err(refuse("Записать: запись закрыта").into());
        };
        let Some(target) = o.target.take() else {
            *self.state.borrow_mut() = Some(o);
            return Err(refuse("Записать: без файла").into());
        };
        ex.reserve(o.held.saturating_mul(2))?;
        let bytes = archive(&o.entries, &o.settings.comment)?;
        ex.charge(bytes.len() as u64 / 64 + 1)?;
        match target {
            Target::File(path) => {
                let f = fs(ex, &path)?;
                f.get().write(&path, &bytes, false).map_err(fs_error)?;
            }
            Target::Stream(s) => write_stream(ex, &s, &bytes)?,
        }
        Ok(Value::Undefined)
    }
}

fn archive(entries: &[Entry], comment: &str) -> Result<Vec<u8>, HostError> {
    if entries.len() >= usize::from(u16::MAX) {
        return Err(refuse("Записать: больше 65534 элементов (ZIP64)"));
    }
    if comment.len() > usize::from(u16::MAX) {
        return Err(refuse("Записать: комментарий длиннее 65535 байт"));
    }
    if entries
        .iter()
        .any(|e| e.raw_name.len() > usize::from(u16::MAX) || e.extra.len() > usize::from(u16::MAX))
    {
        return Err(refuse("Записать: имя или поле элемента длиннее 65535 байт"));
    }
    let fits = |n: usize| u32::try_from(n).is_ok_and(|v| v < u32::MAX);
    let mut out = Vec::new();
    let mut offsets = Vec::with_capacity(entries.len());
    for e in entries {
        if !fits(out.len()) {
            return Err(refuse("Записать: архив больше 4 ГБ (ZIP64)"));
        }
        offsets.push(u32::try_from(out.len()).unwrap_or(u32::MAX));
        let descriptor = e.flags & FLAG_DESCRIPTOR != 0;
        let csize = u32::try_from(e.data.len()).unwrap_or(u32::MAX);
        le32(&mut out, 0x0403_4B50);
        le16(&mut out, e.needed);
        le16(&mut out, e.flags);
        le16(&mut out, e.method);
        le16(&mut out, e.time);
        le16(&mut out, e.date);
        for v in if descriptor {
            [0, 0, 0]
        } else {
            [e.crc, csize, e.size]
        } {
            le32(&mut out, v);
        }
        le16(
            &mut out,
            u16::try_from(e.raw_name.len()).unwrap_or(u16::MAX),
        );
        le16(&mut out, u16::try_from(e.extra.len()).unwrap_or(u16::MAX));
        out.extend_from_slice(&e.raw_name);
        out.extend_from_slice(&e.extra);
        out.extend_from_slice(&e.data);
        if descriptor {
            le32(&mut out, 0x0807_4B50);
            le32(&mut out, e.crc);
            le32(&mut out, csize);
            le32(&mut out, e.size);
        }
    }
    let cd = out.len();
    for (e, off) in entries.iter().zip(offsets) {
        le32(&mut out, 0x0201_4B50);
        le16(&mut out, MADE_BY);
        le16(&mut out, e.needed);
        le16(&mut out, e.flags);
        le16(&mut out, e.method);
        le16(&mut out, e.time);
        le16(&mut out, e.date);
        le32(&mut out, e.crc);
        le32(&mut out, u32::try_from(e.data.len()).unwrap_or(u32::MAX));
        le32(&mut out, e.size);
        le16(
            &mut out,
            u16::try_from(e.raw_name.len()).unwrap_or(u16::MAX),
        );
        le16(&mut out, u16::try_from(e.extra.len()).unwrap_or(u16::MAX));
        le16(&mut out, 0);
        le16(&mut out, 0);
        le16(&mut out, 0);
        le32(&mut out, EXTERNAL);
        le32(&mut out, off);
        out.extend_from_slice(&e.raw_name);
        out.extend_from_slice(&e.extra);
    }
    let cd_size = out.len() - cd;
    if !fits(cd) || !fits(cd_size) || !fits(out.len()) {
        return Err(refuse("Записать: архив больше 4 ГБ (ZIP64)"));
    }
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    le32(&mut out, 0x0605_4B50);
    le32(&mut out, 0);
    le16(&mut out, count);
    le16(&mut out, count);
    le32(&mut out, u32::try_from(cd_size).unwrap_or(u32::MAX));
    le32(&mut out, u32::try_from(cd).unwrap_or(u32::MAX));
    let c = comment.as_bytes();
    le16(&mut out, u16::try_from(c.len()).unwrap_or(u16::MAX));
    out.extend_from_slice(c);
    Ok(out)
}

impl HostObject for Writer {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.bytes(self.state.borrow().as_ref().map_or(0, |o| o.held))?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(idx("ZipFileWriter"))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, idx("ZipFileWriter"))))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(idx("ZipFileWriter"), m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(idx("ZipFileWriter"), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = idx("ZipFileWriter");
        match member(t, m) {
            Some((true, ru)) => self.call_method(ex, ru, args),
            _ => Err(not_implemented(t, m).into()),
        }
    }
}
