use crate::bind::{arg_value, is_given, key_error, type_mismatch};
use crate::collections::{not_implemented, type_name};
use crate::fs::{fs, fs_error};
use crate::typedesc::idx;
use bsl_lib::codec::{CodePages, EncodingName, decode, resolve};
use bsl_prim::{BslDate, Str};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeIdx, TypeImpl, Value,
};
use platform_catalog::catalog;
use platform_catalog::messages::text_key;
use std::any::Any;
use std::cell::RefCell;
use std::io::{Cursor, Read};
use std::rc::Rc;
use std::sync::Arc;

pub(crate) const NOT_OPEN: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_ARCHIVE_IS_NOT_OPENED";
const BAD_FORMAT: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_BAD_FILE_FORMAT";
const WRONG_PASSWORD: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_WRONG_PASSWORD";
const NOT_ITEM: &str = "ext:IDS_EXT_ZIP64_OBJECT_INVALID_ITEM_TO_EXTRACT";
const ALREADY_OPEN: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_ARCHIVE_IS_ALREADY_OPENED";
const BAD_CRC: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_BAD_CRC";
const ARCHIVER_ERROR: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_UNKNOWN_LIB_ERROR";
const BAD_FILE_NAME: &str = "ext:IDS_EXT_ZIP64_ERROR_DESCR_OBJECT_INVALID_FILE_NAME";
const BAD_PARAM: &str = "ext:IDS_EXT_ZIP64_OBJECT_INVALID_PARAM";

const ZIPCRYPTO_HEADER: u64 = 12;
const FILE_TYPE: u32 = 0o170_000;
const REGULAR: u32 = 0o100_000;
const OWNER_WRITE: u32 = 0o200;
const UTF8_FLAG: u16 = 0x0800;

thread_local! {
    static ARCHIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn enter(t: Types) {
    ARCHIVE.with(|a| a.set(t.archive));
}

fn refuse(what: &str) -> HostError {
    let ty = if ARCHIVE.with(std::cell::Cell::get) {
        "ЧтениеФайлаАрхива"
    } else {
        "ЧтениеZipФайла"
    };
    HostError::not_implemented(ty, what)
}

fn not_open() -> HostError {
    HostError::key(NOT_OPEN)
}

#[derive(Clone, Copy)]
struct Types {
    reader: TypeIdx,
    items: TypeIdx,
    item: TypeIdx,
    restore: TypeIdx,
    archive: bool,
}

fn zip_types() -> Types {
    Types {
        reader: idx("ZipFileReader"),
        items: idx("ZipFileEntries"),
        item: idx("ZipFileEntry"),
        restore: idx("ZIPRestoreFilePathsMode"),
        archive: false,
    }
}

fn archive_types() -> Types {
    Types {
        reader: idx("ArchiveFileReader"),
        items: idx("ArchiveFileEntries"),
        item: idx("ArchiveFileEntry"),
        restore: idx("ArchiveFileRestoreFilePathsMode"),
        archive: true,
    }
}

pub(crate) fn register(reg: &mut Registry) {
    for t in [zip_types(), archive_types()] {
        reg.type_impl(
            t.reader,
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| ctor(ex, args, t))),
            },
        );
    }
}

fn mismatch_why(ex: &Execution, param: usize, key: &'static str) -> HostError {
    let mut e = type_mismatch(param);
    if let bsl_vm::MsgRef::Key(k) = &mut e.msg {
        k.suffix = format!(" ({})", text_key(key, ex.lang()).unwrap_or_default());
    }
    e
}

struct Item {
    index: usize,
    size: u64,
    compressed: Option<u64>,
    encrypted: bool,
    aes: bool,
    dir: bool,
    modified: BslDate,
    full: String,
    attrs: Option<(bool, bool)>,
    plain: bool,
}

impl Item {
    fn full(&self) -> String {
        self.full.clone()
    }
    fn name(&self) -> String {
        let f = self.full();
        f.rsplit('\\').next().unwrap_or_default().to_string()
    }
    fn path(&self) -> String {
        let f = self.full();
        match f.rfind('\\') {
            Some(i) => f[..=i].to_string(),
            None => String::new(),
        }
    }
    fn extension(&self) -> String {
        let n = self.name();
        n.rfind('.')
            .map(|i| n[i + 1..].to_string())
            .unwrap_or_default()
    }
    fn stem(&self) -> String {
        let n = self.name();
        n.rfind('.').map(|i| n[..i].to_string()).unwrap_or(n)
    }
}

struct Archive {
    bytes: Rc<Vec<u8>>,
    items: Vec<Rc<Item>>,
    comment: String,
    password: Option<String>,
    path: String,
}

type State = Rc<RefCell<Option<Rc<Archive>>>>;

struct Reader {
    archive: State,
    t: Types,
}

fn ctor(ex: &mut Execution, args: &mut [Arg], t: Types) -> CallResult<Value> {
    enter(t);
    let r = Reader {
        archive: Rc::new(RefCell::new(None)),
        t,
    };
    if args.iter().any(|a| is_given(Some(a))) {
        r.open(ex, args, true)?;
    }
    Ok(Value::Object(Rc::new(r)))
}

const DOS_HIDDEN: u32 = 0x02;
const DOS_READ_ONLY: u32 = 0x01;
const DOS_ARCHIVE: u32 = 0x20;
const DOS_ARCHIVE_NOT_INDEXED: u32 = 0x2020;

fn attributes(system: zip::System, external: u32) -> Option<(bool, bool)> {
    let mode = external >> 16;
    let dos = external & 0xFFFF;
    match system {
        zip::System::Unix => (mode & FILE_TYPE == REGULAR && mode & OWNER_WRITE != 0 && dos == 0)
            .then_some((false, false)),
        zip::System::Dos => {
            if mode != 0 || dos & !(DOS_HIDDEN | DOS_READ_ONLY | DOS_ARCHIVE) != 0 {
                return None;
            }
            Some((dos & DOS_HIDDEN != 0, dos & DOS_READ_ONLY != 0))
        }
        _ => None,
    }
}

fn full_name(raw: &str) -> CallResult<String> {
    if let Some(dir) = raw.strip_suffix('/')
        && !dir.is_empty()
        && !dir.starts_with("../")
    {
        return Ok(format!("{}\\", full_name(dir)?));
    }
    let plain = |s: &str| !s.is_empty() && s != "." && s != ".." && !s.contains([':', '\\']);
    if let Some(tail) = raw.strip_prefix("../") {
        if plain(tail) && !tail.contains('/') {
            return Ok(format!("\\{tail}"));
        }
        return Err(refuse("Открыть: имя элемента вне наблюдений").into());
    }
    if !raw.split('/').all(plain) {
        return Err(refuse("Открыть: имя элемента вне наблюдений").into());
    }
    Ok(raw.replace('/', "\\"))
}

fn dos_date(d: zip::DateTime) -> Option<BslDate> {
    BslDate::from_parts(
        u32::from(d.year()),
        u32::from(d.month()),
        u32::from(d.day()),
        u32::from(d.hour()),
        u32::from(d.minute()),
        u32::from(d.second()),
    )
}

fn item_name<R: Read>(f: &zip::read::ZipFile<'_, R>) -> CallResult<String> {
    let raw = f.name_raw();
    let unicode = f
        .extra_data_fields()
        .any(|e| matches!(e, zip::ExtraField::UnicodePath(_)));
    if unicode || f.flags().as_u16() & UTF8_FLAG != 0 {
        return std::str::from_utf8(raw)
            .map(str::to_string)
            .map_err(|_| refuse("Открыть: имя UTF-8 не в UTF-8").into());
    }
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn comment(raw: &[u8], items: usize, utf8: bool) -> CallResult<String> {
    if raw.is_ascii() || utf8 {
        return String::from_utf8(raw.to_vec())
            .map_err(|_| refuse("Открыть: комментарий архива не в UTF-8").into());
    }
    if items > 0 {
        return Err(refuse("Открыть: комментарий архива без имён в UTF-8").into());
    }
    let (enc, _) = resolve(EncodingName::System, &CodePages::STAND)
        .map_err(|_| refuse("Открыть: кодовая страница системы"))?;
    Ok(String::from_utf16_lossy(&decode(raw, enc)))
}

fn parse(bytes: &Rc<Vec<u8>>, path: Option<&str>) -> CallResult<(Vec<Rc<Item>>, String)> {
    let bad = || -> CallError {
        match path {
            Some(p) => key_error(BAD_FORMAT, Vec::new(), format!(": {p}")).into(),
            None => refuse("Открыть: поток не архив").into(),
        }
    };
    let mut z = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).map_err(|_| bad())?;
    let mut items = Vec::with_capacity(z.len());
    let mut utf8 = false;
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|_| bad())?;
        utf8 |= f.flags().as_u16() & UTF8_FLAG != 0;
        let name = item_name(&f)?;
        let dir = name.ends_with('/');
        let external = f.external_attributes();
        let attrs = attributes(f.system(), external);
        let (mode, dos) = (external >> 16, external & 0xFFFF);
        let plain = attrs == Some((false, false))
            || (f.system() == zip::System::Dos && external == DOS_ARCHIVE_NOT_INDEXED)
            || (f.system() == zip::System::Unix
                && mode & FILE_TYPE == 0
                && mode & OWNER_WRITE != 0
                && dos == 0);
        let full = full_name(&name)?;
        let modified = f
            .last_modified()
            .and_then(dos_date)
            .ok_or_else(|| refuse("Открыть: время элемента"))?;
        let aes = f
            .extra_data_fields()
            .any(|e| matches!(e, zip::ExtraField::AeXEncryption(_)));
        let method = f.compression();
        if f.encrypted()
            && !matches!(
                method,
                zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
            )
        {
            return Err(refuse("Открыть: способ шифрования").into());
        }
        let compressed = match (f.encrypted(), aes) {
            (true, true) => None,
            (true, false) => Some(f.compressed_size().saturating_sub(ZIPCRYPTO_HEADER)),
            _ => Some(f.compressed_size()),
        };
        items.push(Rc::new(Item {
            index: i,
            size: f.size(),
            compressed,
            encrypted: f.encrypted(),
            aes,
            dir,
            modified,
            full,
            attrs,
            plain,
        }));
    }
    let comment = comment(z.comment(), items.len(), utf8)?;
    Ok((items, comment))
}

impl Reader {
    fn open(&self, ex: &mut Execution, args: &[Arg], ctor: bool) -> CallResult<Value> {
        let most = if self.t.archive { 3 } else { 2 };
        if args.len() > most {
            return Err(refuse("Открыть: больше параметров, чем наблюдалось").into());
        }
        let mut stream = None;
        let path = match arg_value(ex, args.first())? {
            Value::String(s) => s.to_string_lossy(),
            ref v @ Value::Object(_) if !self.t.archive => match crate::binary::stream_of(v) {
                Some(s) => {
                    stream = Some(s);
                    String::new()
                }
                None => return Err(refuse("Открыть: объект не поток").into()),
            },
            ref v @ Value::Object(_) if crate::binary::stream_of(v).is_some() => {
                return Err(refuse("Открыть: поток").into());
            }
            Value::Undefined | Value::Number(_) if self.t.archive && ctor => {
                return Err(mismatch_why(ex, 1, BAD_FILE_NAME).into());
            }
            Value::Undefined if ctor => return Err(mismatch_why(ex, 1, BAD_FILE_NAME).into()),
            _ => return Err(refuse("Открыть: имя файла не строка").into()),
        };
        if path.is_empty() && stream.is_none() {
            if ctor && !self.t.archive {
                return Err(key_error(BAD_FILE_NAME, Vec::new(), String::new()).into());
            }
            return Err(refuse("Открыть: пустое имя файла").into());
        }
        if self.t.archive {
            let kind = arg_value(ex, args.get(2))?;
            let zip = crate::enums::as_enum_value(&kind)
                .is_some_and(|e| e.type_idx() == idx("ArchiveFileType") && e.name_en() == "ZIP");
            if !matches!(kind, Value::Undefined) && !zip {
                return Err(refuse("Открыть: тип архива кроме ZIP").into());
            }
        }
        let password = match arg_value(ex, args.get(1))? {
            Value::Undefined => None,
            Value::String(s) => Some(s.to_string_lossy()),
            _ if self.t.archive => return Err(refuse("Открыть: пароль не строка").into()),
            _ => return Err(type_mismatch(2).into()),
        };
        if let Some(a) = self.archive() {
            if a.path == path && stream.is_none() {
                return Err(key_error(ALREADY_OPEN, Vec::new(), format!(": {path}")).into());
            }
            return Err(refuse("Открыть: другой архив у открытого").into());
        }
        let bytes = if let Some(s) = &stream {
            Rc::new(crate::binary::read_stream(ex, s, u64::MAX)?)
        } else {
            let f = fs(ex, &path)?;
            match f.get().read(&path) {
                Ok(b) => Rc::new(b),
                Err(e) if e.kind == bsl_vm::FsErrorKind::DirNotFound => {
                    return Err(fs_error(e).into());
                }
                Err(e) if e.kind == bsl_vm::FsErrorKind::NotFound => {
                    return Err(fs_error(bsl_vm::FsError {
                        kind: bsl_vm::FsErrorKind::DirNotFound,
                        path: path.clone(),
                    })
                    .into());
                }
                Err(_) => return Err(refuse("Открыть: файл недоступен").into()),
            }
        };
        let shown = stream.is_none().then_some(path.as_str());
        let (items, comment) = parse(&bytes, shown)?;
        *self.archive.borrow_mut() = Some(Rc::new(Archive {
            bytes,
            items,
            comment,
            password,
            path,
        }));
        Ok(Value::Undefined)
    }

    fn archive(&self) -> Option<Rc<Archive>> {
        self.archive.borrow().clone()
    }

    fn opened(&self, member: &str) -> CallResult<Rc<Archive>> {
        self.archive()
            .ok_or_else(|| refuse(&format!("{member}: архив не открыт")).into())
    }

    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match ru {
            "Открыть" => self.open(ex, args, false),
            "Закрыть" => {
                if self.archive.borrow_mut().take().is_none() {
                    return Err(not_open().into());
                }
                Ok(Value::Undefined)
            }
            "ИзвлечьВсе" => {
                if args.len() > 2 {
                    return Err(refuse("ИзвлечьВсе: больше двух параметров").into());
                }
                let a = self.opened(ru)?;
                let dir = dir_arg(ex, args.first(), 1, self.t, ru)?;
                let restore = restore_arg(ex, args.get(1), 2, self.t, ru)?;
                for item in &a.items {
                    extract(ex, &a, item, &dir, restore, a.password.as_deref())?;
                }
                Ok(Value::Undefined)
            }
            "Извлечь" => {
                if args.len() > 4 {
                    return Err(refuse("Извлечь: больше четырёх параметров").into());
                }
                let a = self.opened(ru)?;
                let v = arg_value(ex, args.first())?;
                let Some(item) = item_of(&v) else {
                    let suffix =
                        format!(" ({})", text_key(NOT_ITEM, ex.lang()).unwrap_or_default());
                    let mut e = type_mismatch(1);
                    if let bsl_vm::MsgRef::Key(k) = &mut e.msg {
                        k.suffix = suffix;
                    }
                    return Err(e.into());
                };
                if !a.items.iter().any(|i| Rc::ptr_eq(i, &item.item)) {
                    return Err(refuse("Извлечь: элемент другого архива").into());
                }
                let dir = dir_arg(ex, args.get(1), 2, self.t, ru)?;
                let restore = restore_arg(ex, args.get(2), 3, self.t, ru)?;
                let password = match arg_value(ex, args.get(3))? {
                    Value::Undefined => a.password.clone(),
                    Value::String(s) => Some(s.to_string_lossy()),
                    _ if self.t.archive => {
                        return Err(refuse("Извлечь: пароль не строка").into());
                    }
                    _ => return Err(type_mismatch(4).into()),
                };
                extract(ex, &a, &item.item, &dir, restore, password.as_deref())?;
                Ok(Value::Undefined)
            }
            _ => Err(refuse(ru).into()),
        }
    }
}

fn dir_arg(
    ex: &mut Execution,
    a: Option<&Arg>,
    param: usize,
    t: Types,
    member: &str,
) -> CallResult<String> {
    match arg_value(ex, a)? {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ if t.archive => Err(refuse(&format!("{member}: каталог не строка")).into()),
        _ => Err(type_mismatch(param).into()),
    }
}

fn restore_arg(
    ex: &mut Execution,
    a: Option<&Arg>,
    param: usize,
    t: Types,
    member: &str,
) -> CallResult<bool> {
    let v = arg_value(ex, a)?;
    if matches!(v, Value::Undefined) {
        return Ok(true);
    }
    if t.archive && crate::enums::as_enum_value(&v).is_none_or(|e| e.type_idx() != t.restore) {
        return Err(if matches!(v, Value::Bool(_)) {
            mismatch_why(ex, param, BAD_PARAM).into()
        } else {
            refuse(&format!("{member}: режим восстановления вне наблюдений")).into()
        });
    }
    let e = crate::enums::as_enum_value(&v)
        .filter(|e| e.type_idx() == t.restore)
        .ok_or_else(|| type_mismatch(param))?;
    Ok(e.name_en() == "Restore")
}

fn extract(
    ex: &mut Execution,
    a: &Archive,
    item: &Item,
    dir: &str,
    restore: bool,
    password: Option<&str>,
) -> CallResult<()> {
    let mut z = zip::ZipArchive::new(Cursor::new(a.bytes.as_slice()))
        .map_err(|_| refuse("Извлечь: архив"))?;
    let wrong = || {
        if item.path().is_empty() {
            key_error(WRONG_PASSWORD, Vec::new(), format!(": {}", item.name()))
        } else {
            refuse("Извлечь: неверный пароль элемента в каталоге")
        }
    };
    let base = dir.trim_end_matches(['\\', '/']).to_string();
    if item.dir {
        if !restore || !item.plain {
            return Err(refuse("Извлечь: элемент-каталог").into());
        }
        let target = format!("{base}\\{}", item.full().trim_end_matches('\\'));
        let f = fs(ex, &target)?;
        make_dirs(f.get(), &target)?;
        return Ok(());
    }
    if item.aes && password.is_none() {
        return Err(refuse("Извлечь: AES без пароля").into());
    }
    let mut data = Vec::new();
    if item.encrypted {
        let Some(p) = password else {
            return Err(wrong().into());
        };
        if !item.aes {
            match zipcrypto_password_fits(a, &mut z, item.index, p.as_bytes()) {
                Some(true) => {}
                Some(false) => return Err(wrong().into()),
                None => return Err(refuse("Извлечь: заголовок шифрования").into()),
            }
        }
        let mut f = match z.by_index_decrypt(item.index, p.as_bytes()) {
            Ok(f) => f,
            Err(zip::result::ZipError::InvalidPassword) if !item.aes => return Err(wrong().into()),
            Err(_) => return Err(refuse("Извлечь: способ шифрования").into()),
        };
        let deflated = f.compression() == zip::CompressionMethod::Deflated;
        if let Err(e) = f.read_to_end(&mut data) {
            let broken_stream = e.to_string().contains("corrupt deflate stream");
            if item.aes || !deflated || !broken_stream || !item.path().is_empty() {
                return Err(refuse("Извлечь: ошибка данных после пароля").into());
            }
            return Err(key_error(ARCHIVER_ERROR, Vec::new(), format!(": {}", item.name())).into());
        }
    } else {
        let mut f = z
            .by_index(item.index)
            .map_err(|_| refuse("Извлечь: способ сжатия"))?;
        if let Err(e) = f.read_to_end(&mut data) {
            if e.to_string().contains("Invalid checksum") && item.path().is_empty() {
                return Err(key_error(BAD_CRC, Vec::new(), format!(": {}", item.name())).into());
            }
            return Err(refuse("Извлечь: ошибка данных элемента").into());
        }
    }
    if !item.plain {
        return Err(refuse("Извлечь: атрибуты элемента").into());
    }
    let target_dir = if restore {
        let p = item.path();
        if p.trim_end_matches('\\').is_empty() {
            base.clone()
        } else {
            format!("{base}\\{}", p.trim_end_matches('\\'))
        }
    } else {
        base.clone()
    };
    let f = fs(ex, &target_dir)?;
    make_dirs(f.get(), &target_dir)?;
    let file = format!("{target_dir}\\{}", item.name());
    f.get().write(&file, &data, false).map_err(fs_error)?;
    Ok(())
}

fn zipcrypto_password_fits(
    a: &Archive,
    z: &mut zip::ZipArchive<Cursor<&[u8]>>,
    index: usize,
    password: &[u8],
) -> Option<bool> {
    let f = z.by_index_raw(index).ok()?;
    let (start, crc) = (f.header_start(), f.crc32());
    let central_time = f.last_modified().map(|t| t.timepart());
    drop(f);
    let bytes = a.bytes.as_slice();
    let at = |o: u64| usize::try_from(start.checked_add(o)?).ok();
    let u16_at = |o: u64| -> Option<u16> {
        let i = at(o)?;
        Some(u16::from_le_bytes([
            *bytes.get(i)?,
            *bytes.get(i.checked_add(1)?)?,
        ]))
    };
    let (flags, time) = (u16_at(6)?, u16_at(10)?);
    let data = at(30 + u64::from(u16_at(26)?) + u64::from(u16_at(28)?))?;
    let header = bytes.get(data..data.checked_add(12)?)?;
    let mut keys = ZipCryptoKeys::new(password);
    let plain: Vec<u8> = header.iter().map(|&c| keys.decrypt(c)).collect();
    if flags & 0x0008 != 0 {
        if central_time != Some(time) {
            return None;
        }
        Some(plain[10..12] == time.to_le_bytes())
    } else {
        Some(plain[11] == (crc >> 24) as u8)
    }
}

struct ZipCryptoKeys([u32; 3]);

impl ZipCryptoKeys {
    fn new(password: &[u8]) -> Self {
        let mut k = ZipCryptoKeys([0x1234_5678, 0x2345_6789, 0x3456_7890]);
        for &b in password {
            k.update(b);
        }
        k
    }
    fn crc(c: u32, b: u8) -> u32 {
        let mut c = c ^ u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
        c
    }
    fn update(&mut self, b: u8) {
        self.0[0] = Self::crc(self.0[0], b);
        self.0[1] = self.0[1]
            .wrapping_add(self.0[0] & 0xFF)
            .wrapping_mul(134_775_813)
            .wrapping_add(1);
        self.0[2] = Self::crc(self.0[2], (self.0[1] >> 24) as u8);
    }
    fn decrypt(&mut self, c: u8) -> u8 {
        let t = (self.0[2] | 2) & 0xFFFF;
        let p = c ^ ((t.wrapping_mul(t ^ 1) >> 8) & 0xFF) as u8;
        self.update(p);
        p
    }
}

fn make_dirs(fs: &dyn bsl_vm::FileSystem, dir: &str) -> CallResult<()> {
    let mut missing = Vec::new();
    let mut cur = dir.to_string();
    loop {
        if fs.stat(&cur).map_err(fs_error)?.is_some() {
            break;
        }
        missing.push(cur.clone());
        match cur.rfind(['\\', '/']) {
            Some(i) if i > 0 => cur.truncate(i),
            _ => break,
        }
    }
    for d in missing.iter().rev() {
        fs.create_dir(d).map_err(fs_error)?;
    }
    Ok(())
}

pub(crate) fn member(t: TypeIdx, m: MemberId) -> Option<(bool, &'static str)> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| (false, p.name_ru.as_str())),
        Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.as_str())),
    }
}

impl HostObject for Reader {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        let n = self
            .archive()
            .map_or(0, |a| a.bytes.len() as u64 + a.items.len() as u64 * 128);
        visit.bytes(n)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.reader)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.t.reader)))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        enter(self.t);
        let t = self.t;
        match member(t.reader, m) {
            Some((false, "Элементы")) => {
                let Some(a) = self.archive() else {
                    return Err(not_open().into());
                };
                Ok(Value::Object(Rc::new(Items {
                    archive: a,
                    state: self.archive.clone(),
                    t: self.t,
                })))
            }
            Some((false, "Комментарий")) => Ok(Value::String(Str::from(
                self.opened("Комментарий")?.comment.as_str(),
            ))),
            _ => Err(not_implemented(t.reader, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(self.t.reader, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        enter(self.t);
        match member(self.t.reader, m) {
            Some((true, ru)) => self.call_method(ex, ru, args),
            _ => Err(not_implemented(self.t.reader, m).into()),
        }
    }
}

struct Items {
    archive: Rc<Archive>,
    state: State,
    t: Types,
}

impl Items {
    fn live(&self) -> CallResult<&Archive> {
        match &*self.state.borrow() {
            Some(a) if Rc::ptr_eq(a, &self.archive) => Ok(&self.archive),
            None => Err(not_open().into()),
            Some(_) => Err(refuse("Элементы: архив открыт заново").into()),
        }
    }

    fn item(&self, i: usize) -> Option<Value> {
        let item = self.archive.items.get(i)?.clone();
        Some(Value::Object(Rc::new(ItemObj { item, t: self.t })))
    }

    fn position(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<usize> {
        let v = arg_value(ex, a)?;
        let Value::Number(n) = &v else {
            return Err(refuse("Элементы: индекс не число").into());
        };
        n.to_i64()
            .filter(|_| n.is_integer())
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < self.archive.items.len())
            .ok_or_else(|| refuse("Элементы: индекс вне коллекции").into())
    }
}

impl HostObject for Items {
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.items)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.t.items)))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        enter(self.t);
        Err(not_implemented(self.t.items, m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(self.t.items, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        enter(self.t);
        let t = self.t.items;
        let Some((true, ru)) = member(t, m) else {
            return Err(not_implemented(t, m).into());
        };
        let a = self.live()?;
        match ru {
            "Количество" => Ok(Value::from(
                i64::try_from(a.items.len()).unwrap_or(i64::MAX),
            )),
            "Получить" => {
                let i = self.position(ex, args.first())?;
                self.item(i)
                    .ok_or_else(|| refuse("Элементы.Получить").into())
            }
            "Найти" => {
                let v = arg_value(ex, args.first())?;
                let Value::String(s) = v else {
                    return Err(refuse("Элементы.Найти: не строка").into());
                };
                let name = s.to_string_lossy();
                if let Some(i) = a.items.iter().position(|i| i.name() == name) {
                    return Ok(self.item(i).unwrap_or(Value::Undefined));
                }
                let unobserved = a
                    .items
                    .iter()
                    .any(|i| i.name().to_lowercase() == name.to_lowercase() || i.full() == name);
                if unobserved {
                    return Err(refuse("Элементы.Найти: регистр или полное имя").into());
                }
                Ok(Value::Undefined)
            }
            _ => Err(not_implemented(t, m).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        enter(self.t);
        self.live()?;
        let i = self.position(ex, Some(&Arg::Val(key.clone())))?;
        self.item(i).ok_or_else(|| refuse("Элементы[]").into())
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.archive.items.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        enter(self.t);
        self.live()?;
        self.item(i).ok_or_else(|| refuse("Элементы: обход").into())
    }
}

struct ItemObj {
    item: Rc<Item>,
    t: Types,
}

fn item_of(v: &Value) -> Option<&ItemObj> {
    match v {
        Value::Object(o) => o.as_any().downcast_ref::<ItemObj>(),
        _ => None,
    }
}

impl HostObject for ItemObj {
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.item)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.t.item)))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        enter(self.t);
        let t = self.t.item;
        let Some((false, ru)) = member(t, m) else {
            return Err(not_implemented(t, m).into());
        };
        let i = &self.item;
        let s = |x: String| Ok(Value::String(Str::from(x.as_str())));
        let n = |x: u64| Ok(Value::from(i64::try_from(x).unwrap_or(i64::MAX)));
        match ru {
            "Имя" | "ИсходноеИмя" => s(i.name()),
            "ПолноеИмя" | "ИсходноеПолноеИмя" => s(i.full()),
            "Путь" | "ИсходныйПуть" => s(i.path()),
            "Расширение" | "ИсходноеРасширение" => s(i.extension()),
            "ИмяБезРасширения" | "ИсходноеИмяБезРасширения" => {
                s(i.stem())
            }
            "РазмерНесжатого" => n(i.size),
            "РазмерСжатого" => match i.compressed {
                Some(c) => n(c),
                None => Err(not_implemented(t, m).into()),
            },
            "Зашифрован" => Ok(Value::Bool(i.encrypted)),
            "ВремяИзменения" => Ok(Value::Date(i.modified)),
            "Невидимый" => i
                .attrs
                .map(|(hidden, _)| Value::Bool(hidden))
                .ok_or_else(|| not_implemented(t, m).into()),
            "ТолькоЧтение" => i
                .attrs
                .map(|(_, read_only)| Value::Bool(read_only))
                .ok_or_else(|| not_implemented(t, m).into()),
            _ => Err(not_implemented(t, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(self.t.item, m).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        enter(self.t);
        Err(not_implemented(self.t.item, m).into())
    }
}
