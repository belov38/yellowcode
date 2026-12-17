use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    TypeId, TypeImpl, Value,
};
use platform_catalog::TypeIdx;

use super::host_data;
use super::queue::settle_later;
use super::ui::{ClientProfile, FileDialogs, unsupported};
use super::values::arg_value;

fn profile(ex: &mut Execution) -> ClientProfile {
    host_data(ex).map_or_else(ClientProfile::default, |d| {
        d.bridge.borrow().ui.answers.profile.clone()
    })
}

fn dialogs(ex: &mut Execution) -> FileDialogs {
    host_data(ex).map_or(FileDialogs::Unsupported, |d| {
        d.bridge.borrow().ui.answers.files.clone()
    })
}

fn chosen(ex: &mut Execution, what: &str) -> CallResult<Option<Vec<String>>> {
    let r = match dialogs(ex) {
        FileDialogs::Unsupported => Err(unsupported(ex, what)),
        FileDialogs::Refused => Ok(None),
        FileDialogs::Chosen(p) => Ok(Some(p)),
    };
    if let Ok(p) = &r {
        note_file_dialog(ex, p.is_some());
    }
    r
}

fn note_file_dialog(ex: &mut Execution, chosen: bool) {
    if let Some(d) = host_data(ex) {
        d.bridge.borrow_mut().file_dialog = Some(chosen);
    }
}

fn no_user(ex: &mut Execution, what: &str) -> CallResult<()> {
    match dialogs(ex) {
        FileDialogs::Unsupported => Err(unsupported(ex, what)),
        _ => Ok(()),
    }
}

fn refused(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(super::stop(
        ex,
        &format!("{what}: not implemented on this client"),
        false,
    ))
}

fn settled(ex: &mut Execution, v: Value) -> Value {
    let p = ex.new_promise();
    settle_later(ex, p.clone(), Ok(v));
    p
}

fn given(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<Option<Value>> {
    match args.get(i) {
        Some(Arg::Omitted) | None => Ok(None),
        Some(a) => Ok(Some(arg_value(ex, a)?)),
    }
}

fn add(reg: &mut Registry, ru: &'static str, f: bsl_vm::GlobalFn) {
    let c = platform_catalog::catalog();
    let taken = reg.global_fn_names().contains(&fold_name(ru).to_string());
    if let (Some(m), false) = (c.find_global_method(ru), taken) {
        let en = m.info.name_en.clone();
        reg.global_fn(ru, &en, f);
    }
}

fn local_path(path: &str, sep: &str) -> std::path::PathBuf {
    if sep == std::path::MAIN_SEPARATOR_STR {
        std::path::PathBuf::from(path)
    } else {
        std::path::PathBuf::from(path.replace(sep, std::path::MAIN_SEPARATOR_STR))
    }
}

fn notify_with(
    ex: &mut Execution,
    notify: &Value,
    mut args: Vec<Value>,
    refusals: &[usize],
) -> CallResult<bool> {
    if !super::notify::is_notify(notify) {
        return Ok(false);
    }
    args.push(super::notify::extra(notify));
    let places: Vec<bsl_vm::Place> = args.into_iter().map(bsl_vm::Place::temp).collect();
    let mut call: Vec<Arg> = places.iter().cloned().map(Arg::Place).collect();
    super::notify::call(ex, notify, &mut call)?;
    Ok(refusals.iter().any(|&i| {
        matches!(
            places.get(i).and_then(bsl_vm::Place::temp_value),
            Some(Value::Bool(true))
        )
    }))
}

fn put_file(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const WHAT: &str = "ПоместитьФайлНаСерверАсинх";
    no_user(ex, WHAT)?;
    let path = match given(ex, args, 3)? {
        Some(Value::String(s)) => s.to_string_lossy(),
        Some(_) => {
            return Err(refused(
                ex,
                &format!("{WHAT}: a reference of a file (not captured)"),
            ));
        }
        None => match chosen(ex, WHAT)? {
            None => return Ok(settled(ex, Value::Undefined)),
            Some(p) => p.into_iter().next().unwrap_or_default(),
        },
    };
    if given(ex, args, 2)?.is_some_and(|a| !matches!(&a, Value::String(s) if s.is_empty())) {
        return Err(refused(
            ex,
            &format!("{WHAT}: an address to put the file at (not captured)"),
        ));
    }
    let storage = match given(ex, args, 4)? {
        Some(v) => ex.present(&v)?.to_string_lossy(),
        None => {
            return Err(refused(
                ex,
                &format!("{WHAT}: without the identifier of a form (not captured)"),
            ));
        }
    };
    let sep = profile(ex).path_separator;
    let data = match std::fs::read(local_path(&path, &sep)) {
        Ok(d) => d,
        Err(e) => {
            return Err(refused(
                ex,
                &format!("{WHAT}: a file that cannot be read ({e}; not observed)"),
            ));
        }
    };
    let file = file_ref(ex, &path, &sep)?;
    let before = given(ex, args, 1)?.unwrap_or(Value::Undefined);
    if notify_with(ex, &before, vec![file.clone(), Value::Bool(false)], &[1])? {
        return Err(refused(
            ex,
            &format!("{WHAT}: the transfer refused before it started (not observed)"),
        ));
    }
    let sent = match host_data(ex) {
        Some(d) => d
            .bridge
            .borrow_mut()
            .session
            .put_file(&storage, &path, &data),
        None => return Err(refused(ex, WHAT)),
    };
    let address = match sent {
        Ok(a) => a,
        Err(e) => return Err(refused(ex, &format!("{WHAT}: {e}"))),
    };
    let progress = given(ex, args, 0)?.unwrap_or(Value::Undefined);
    notify_with(
        ex,
        &progress,
        vec![
            file.clone(),
            Value::Number(bsl_prim::Number::from(100)),
            Value::Bool(false),
        ],
        &[2],
    )?;
    let placed = record(
        "ОписаниеПомещенногоФайла",
        vec![
            ("Address", Value::String(address.as_str().into())),
            ("FileRef", file),
            ("PutFileCanceled", Value::Bool(false)),
        ],
    );
    Ok(settled(ex, placed))
}

pub(super) fn file_ref(ex: &mut Execution, path: &str, sep: &str) -> CallResult<Value> {
    let name = path.rsplit(sep).next().unwrap_or(path).to_string();
    let id = ex.construct_by_name("УникальныйИдентификатор", &mut [])?;
    Ok(Value::Object(Rc::new(Record {
        type_ru: "СсылкаНаФайл",
        values: RefCell::new(vec![
            ("Name", Value::String(name.as_str().into())),
            ("Extension", Value::String(extension(&name).as_str().into())),
            ("FileID", id),
        ]),
        settable: false,
        path: Some(path.to_string()),
    })))
}

pub(super) fn drag_params(ex: &mut Execution, paths: &[String]) -> CallResult<Value> {
    let sep = profile(ex).path_separator;
    let mut refs = Vec::with_capacity(paths.len());
    for p in paths {
        refs.push(file_ref(ex, p, &sep)?);
    }
    Ok(record(
        "ПараметрыПеретаскивания",
        vec![("Value", bsl_stdlib::new_array(refs))],
    ))
}

fn file_ref_path(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => o
            .as_any()
            .downcast_ref::<Record>()
            .filter(|r| r.type_ru == "СсылкаНаФайл")
            .and_then(|r| r.path.clone()),
        _ => None,
    }
}

fn put_files(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const WHAT: &str = "ПоместитьФайлыНаСерверАсинх";
    no_user(ex, WHAT)?;
    let files = given(ex, args, 2)?;
    let items = match &files {
        Some(v) if !bsl_stdlib::is_fixed_array(v) => bsl_stdlib::array_items(v),
        _ => None,
    };
    let Some(items) = items.filter(|i| !i.is_empty()) else {
        return Err(refused(
            ex,
            &format!("{WHAT} other than with an array of references of files (not observed)"),
        ));
    };
    let mut paths = Vec::with_capacity(items.len());
    for item in &items {
        match file_ref_path(item) {
            Some(p) => paths.push(p),
            None => {
                return Err(refused(
                    ex,
                    &format!(
                        "{WHAT}: an item that is not a reference of a file of the client (not observed)"
                    ),
                ));
            }
        }
    }
    let storage = match given(ex, args, 3)? {
        Some(v) => ex.present(&v)?.to_string_lossy(),
        None => {
            return Err(refused(
                ex,
                &format!("{WHAT}: without the identifier of a form (not captured)"),
            ));
        }
    };
    let sep = profile(ex).path_separator;
    let mut data = Vec::with_capacity(paths.len());
    for path in &paths {
        match std::fs::read(local_path(path, &sep)) {
            Ok(d) => data.push(d),
            Err(e) => {
                return Err(refused(
                    ex,
                    &format!("{WHAT}: a file that cannot be read ({e}; not observed)"),
                ));
            }
        }
    }
    let before = given(ex, args, 1)?.unwrap_or(Value::Undefined);
    let array = bsl_stdlib::new_array(items.clone());
    if notify_with(ex, &before, vec![array, Value::Bool(false)], &[1])? {
        return Err(refused(
            ex,
            &format!("{WHAT}: the transfer refused before it started (not observed)"),
        ));
    }
    let progress = given(ex, args, 0)?.unwrap_or(Value::Undefined);
    let n = items.len();
    let mut placed = Vec::with_capacity(n);
    for (i, ((file, path), bytes)) in items.into_iter().zip(&paths).zip(&data).enumerate() {
        let sent = match host_data(ex) {
            Some(d) => d
                .bridge
                .borrow_mut()
                .session
                .put_file(&storage, path, bytes),
            None => return Err(refused(ex, WHAT)),
        };
        let address = match sent {
            Ok(a) => a,
            Err(e) => return Err(refused(ex, &format!("{WHAT}: {e}"))),
        };
        let total = ((i + 1) * 100 / n) as i64;
        let stop = notify_with(
            ex,
            &progress,
            vec![
                file.clone(),
                Value::Number(bsl_prim::Number::from(100)),
                Value::Bool(false),
                Value::Number(bsl_prim::Number::from(total)),
                Value::Bool(false),
            ],
            &[2, 4],
        )?;
        if stop {
            return Err(refused(
                ex,
                &format!("{WHAT}: the transfer refused in its progress (not observed)"),
            ));
        }
        placed.push(record(
            "ОписаниеПомещенногоФайла",
            vec![
                ("Address", Value::String(address.as_str().into())),
                ("FileRef", file),
                ("PutFileCanceled", Value::Bool(false)),
            ],
        ));
    }
    Ok(settled(ex, bsl_stdlib::new_array(placed)))
}

fn extension(name: &str) -> String {
    name.rfind('.')
        .map_or(String::new(), |i| name[i..].to_string())
}

fn record(type_ru: &'static str, values: Vec<(&'static str, Value)>) -> Value {
    Value::Object(Rc::new(Record {
        type_ru,
        values: RefCell::new(values),
        settable: false,
        path: None,
    }))
}

fn settable(type_ru: &'static str, values: Vec<(&'static str, Value)>) -> Value {
    Value::Object(Rc::new(Record {
        type_ru,
        values: RefCell::new(values),
        settable: true,
        path: None,
    }))
}

struct Record {
    type_ru: &'static str,
    values: RefCell<Vec<(&'static str, Value)>>,
    settable: bool,
    path: Option<String>,
}

impl Record {
    fn value(&self, en: &str) -> Option<Value> {
        self.values
            .borrow()
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, v)| v.clone())
    }
}

fn property(type_ru: &str, m: MemberId) -> Option<(&'static str, &'static str)> {
    let c = platform_catalog::catalog();
    c.find_type(type_ru)
        .and_then(|t| c.type_info(t).properties.get(m.0 as usize))
        .map(|p| (p.name_ru.as_str(), p.name_en.as_str()))
}

impl HostObject for Record {
    fn type_id(&self) -> TypeId {
        platform_catalog::catalog()
            .find_type(self.type_ru)
            .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let prop = property(self.type_ru, m);
        match prop.and_then(|(_, en)| self.value(en)) {
            Some(v) => Ok(v),
            None => {
                let name = prop.map_or_else(|| m.0.to_string(), |(ru, _)| ru.to_string());
                Err(refused(ex, &format!("{}.{name}", self.type_ru)))
            }
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match property(self.type_ru, m) {
            Some((_, en)) if self.settable => {
                let mut values = self.values.borrow_mut();
                values.retain(|(n, _)| *n != en);
                values.push((en, v));
                Ok(())
            }
            _ => Err(refused(ex, &format!("{}.{}", self.type_ru, m.0))),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refused(ex, &format!("{}.{}", self.type_ru, m.0)))
    }
}

fn get_file(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    no_user(ex, "ПолучитьФайлССервераАсинх")?;
    let path = match given(ex, args, 1)? {
        Some(v) => ex.present(&v)?.to_string_lossy(),
        None => String::new(),
    };
    let sep = profile(ex).path_separator;
    let dir = path.rsplit_once(sep.as_str()).map_or("", |(d, _)| d);
    if !dir.is_empty() {
        return Err(refused(
            ex,
            "ПолучитьФайлССервераАсинх: the transfer of a file from the server (not captured)",
        ));
    }
    let text = format!("Ошибка получения файла {path}");
    let p = ex.new_promise();
    match ex.error(HostError::text(&text, &text)) {
        Exception::Catchable(info) => settle_later(ex, p.clone(), Err(info)),
        e @ Exception::Fatal(_) => return Err(e.into()),
    }
    Ok(p)
}

fn file_url(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const WHAT: &str = "ПолучитьНавигационнуюСсылку";
    let (Some(r), Some(Value::String(field))) = (given(ex, args, 0)?, given(ex, args, 1)?) else {
        return Err(refused(
            ex,
            &format!("{WHAT} of an object alone (not observed)"),
        ));
    };
    let r = match super::values::from_vm(ex, &r) {
        Ok(onec_client::Value::Ref(r)) => r,
        _ => {
            return Err(refused(
                ex,
                &format!("{WHAT} of a value that is not a reference (not observed)"),
            ));
        }
    };
    let field = field.to_string_lossy();
    let got = match host_data(ex) {
        Some(d) => d.bridge.borrow_mut().session.file_url(&r, &field),
        None => return Err(refused(ex, WHAT)),
    };
    match got {
        Ok(link) => Ok(Value::String(link.as_str().into())),
        Err(e) => Err(refused(ex, &format!("{WHAT}: {e}"))),
    }
}

fn get_files(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const WHAT: &str = "ПолучитьФайлыССервераАсинх";
    no_user(ex, WHAT)?;
    let (files, path, params) = (
        given(ex, args, 0)?,
        given(ex, args, 1)?,
        given(ex, args, 2)?,
    );
    let archive_always = match params.as_ref().and_then(|p| match p {
        Value::Object(o) => o
            .as_any()
            .downcast_ref::<Record>()
            .filter(|r| r.type_ru == "ПараметрыПолученияАрхиваФайлов"),
        _ => None,
    }) {
        Some(p) => match p.value("Mode") {
            Some(m) => {
                ex.present(&m)?.to_string_lossy() == "Получать архив всегда"
                    || is_enum(&m, "ПолучатьАрхивВсегда")
            }
            None => false,
        },
        None => false,
    };
    let (Some(files), Some(Value::String(path)), true) = (files, path, archive_always) else {
        return Err(refused(
            ex,
            &format!("{WHAT} other than into an archive always (not observed)"),
        ));
    };
    let count = ex.call_method(&files, "Количество", &mut [], true)?;
    let n: usize = ex.present(&count)?.to_string_lossy().parse().unwrap_or(0);
    let mut list = Vec::with_capacity(n);
    for i in 0..n {
        let mut at = [Arg::Val(Value::Number(bsl_prim::Number::from(i as i64)))];
        let item = ex.call_method(&files, "Получить", &mut at, true)?;
        let desc = match &item {
            Value::Object(o) => o
                .as_any()
                .downcast_ref::<Record>()
                .filter(|r| r.type_ru == "ОписаниеПередаваемогоФайла"),
            _ => None,
        };
        let pair = desc.and_then(|d| match (d.value("Name"), d.value("Location")) {
            (Some(Value::String(a)), Some(Value::String(b))) => {
                Some((a.to_string_lossy(), b.to_string_lossy()))
            }
            _ => None,
        });
        match pair {
            Some(p) if p.1.starts_with("e1cib/data/") => list.push(p),
            _ => {
                return Err(refused(
                    ex,
                    &format!("{WHAT}: a file that is not the data of an attribute (not observed)"),
                ));
            }
        }
    }
    let got = match host_data(ex) {
        Some(d) => d.bridge.borrow_mut().session.files_archive(&list),
        None => return Err(refused(ex, WHAT)),
    };
    let bytes = match got {
        Ok(b) => b,
        Err(e) => return Err(refused(ex, &format!("{WHAT}: {e}"))),
    };
    let path = path.to_string_lossy();
    let sep = profile(ex).path_separator;
    if let Err(e) = std::fs::write(local_path(&path, &sep), &bytes) {
        return Err(refused(
            ex,
            &format!("{WHAT}: a path that cannot be written ({e}; not observed)"),
        ));
    }
    let written = record(
        "ОписаниеПереданногоФайла",
        vec![
            ("Name", Value::String(path.as_str().into())),
            ("FullName", Value::String(path.as_str().into())),
        ],
    );
    Ok(settled(ex, bsl_stdlib::new_array(vec![written])))
}

fn is_enum(v: &Value, name: &str) -> bool {
    bsl_stdlib::enums::as_enum_value(v).is_some_and(|e| e.name_ru() == name)
}

fn get_from_temp_storage(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const WHAT: &str = "ПолучитьИзВременногоХранилища";
    let addr = match given(ex, args, 0)? {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => {
            return Err(ex
                .error(HostError::text(
                    "Недопустимое значение параметра (параметр номер '1')",
                    "Invalid parameter value (parameter number '1')",
                ))
                .into());
        }
    };
    if !addr.starts_with("e1cib/tempstorage/") {
        return Err(ex
            .error(HostError::text(
                "Недопустимое значение параметра (параметр номер '1')",
                "Invalid parameter value (parameter number '1')",
            ))
            .into());
    }
    let (got, server_ty) = match host_data(ex) {
        Some(d) => (
            d.bridge.borrow_mut().session.get_from_temp_storage(&addr),
            d.types.server,
        ),
        None => return Err(refused(ex, WHAT)),
    };
    match got {
        Ok(raw) => Ok(super::values::raw_to_vm(ex, &raw, server_ty)),
        Err(onec_client::SessionError::Step {
            status, message, ..
        }) if (400..500).contains(&status) => {
            Err(ex.error(HostError::text(&message, &message)).into())
        }
        Err(e) => Err(refused(ex, &format!("{WHAT}: {e}"))),
    }
}

fn begin_attach_extension(
    ex: &mut Execution,
    args: &mut [Arg],
    what: &str,
    on: bool,
) -> CallResult<Value> {
    no_user(ex, what)?;
    if let Some(cb) = given(ex, args, 0)?
        && super::notify::is_notify(&cb)
    {
        let extra = super::notify::extra(&cb);
        super::queue::later(ex, cb, vec![Value::Bool(on), extra]);
    }
    Ok(Value::Undefined)
}

const NOT_DONE: &[&str] = &[
    "НайтиФайлыАсинх",
    "КаталогВременныхФайловАсинх",
    "ЗапуститьПриложениеАсинх",
    "ПоместитьВоВременноеХранилище",
];

const NOT_DONE_TYPES: &[&str] = &["ПараметрыДиалогаПомещенияФайлов"];

fn crypto_type() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("МенеджерКриптографии")
}

fn crypto_member(m: MemberId) -> Option<(bool, &'static str)> {
    let info = platform_catalog::catalog().type_info(crypto_type()?);
    let i = m.0 as usize;
    match info.properties.get(i) {
        Some(p) => Some((false, p.name_ru.as_str())),
        None => info
            .methods
            .get(i - info.properties.len())
            .map(|x| (true, x.name_ru.as_str())),
    }
}

struct CryptoManager;

impl HostObject for CryptoManager {
    fn type_id(&self) -> TypeId {
        crypto_type().map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = crypto_member(m).map_or_else(|| m.0.to_string(), |(_, n)| n.to_string());
        Err(refused(ex, &format!("МенеджерКриптографии.{name}")))
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let name = crypto_member(m).map_or_else(|| m.0.to_string(), |(_, n)| n.to_string());
        Err(refused(ex, &format!("МенеджерКриптографии.{name}")))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        match crypto_member(m) {
            Some((true, "ИнициализироватьАсинх")) if !profile(ex).crypto_provider =>
            {
                let text = "МенеджерКриптографии: криптопровайдер не установлен";
                let p = ex.new_promise();
                match ex.error(HostError::text(text, text)) {
                    Exception::Catchable(info) => settle_later(ex, p.clone(), Err(info)),
                    e @ Exception::Fatal(_) => return Err(e.into()),
                }
                Ok(p)
            }
            Some((_, name)) => Err(refused(ex, &format!("МенеджерКриптографии.{name}"))),
            None => Err(refused(ex, &format!("МенеджерКриптографии.{}", m.0))),
        }
    }
}

const CRYPTO_CONTEXT_ERR_RU: &str = "Ошибка при получении контекста модуля криптографии.";
const CRYPTO_CONTEXT_ERR_EN: &str = "Error acquiring cryptography module context.";

fn crypto_tools_type() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("СредстваКриптографии")
}

fn crypto_tools_member(m: MemberId) -> Option<(bool, &'static str)> {
    let info = platform_catalog::catalog().type_info(crypto_tools_type()?);
    let i = m.0 as usize;
    match info.properties.get(i) {
        Some(p) => Some((false, p.name_ru.as_str())),
        None => info
            .methods
            .get(i - info.properties.len())
            .map(|x| (true, x.name_ru.as_str())),
    }
}

fn make_error_info(ex: &mut Execution, ru: &str, en: &str) -> CallResult<Rc<bsl_vm::ErrorInfo>> {
    match ex.error(HostError::text(ru, en)) {
        Exception::Catchable(info) => Ok(info),
        e @ Exception::Fatal(_) => Err(e.into()),
    }
}

fn type_mismatch_info(ex: &mut Execution, param_no: usize) -> CallResult<Rc<bsl_vm::ErrorInfo>> {
    let ru = format!("Несоответствие типов (параметр номер '{param_no}')");
    let en = format!("Type mismatch (parameter number '{param_no}')");
    make_error_info(ex, &ru, &en)
}

fn parse_crypto_module_args(
    ex: &mut Execution,
    args: &[Arg],
    offset: usize,
) -> CallResult<Result<(String, i64), Rc<bsl_vm::ErrorInfo>>> {
    let name = match given(ex, args, 0)? {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => return Ok(Err(type_mismatch_info(ex, offset + 1)?)),
    };
    match given(ex, args, 1)? {
        Some(Value::String(_)) => {}
        _ => return Ok(Err(type_mismatch_info(ex, offset + 2)?)),
    }
    let kind = match given(ex, args, 2)? {
        Some(Value::Number(n)) => n.trunc().to_i64().unwrap_or(0),
        _ => return Ok(Err(type_mismatch_info(ex, offset + 3)?)),
    };
    Ok(Ok((name, kind)))
}

struct CryptoTools;

impl HostObject for CryptoTools {
    fn type_id(&self) -> TypeId {
        crypto_tools_type().map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = crypto_tools_member(m).map_or_else(|| m.0.to_string(), |(_, n)| n.to_string());
        Err(refused(ex, &format!("СредстваКриптографии.{name}")))
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let name = crypto_tools_member(m).map_or_else(|| m.0.to_string(), |(_, n)| n.to_string());
        Err(refused(ex, &format!("СредстваКриптографии.{name}")))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match crypto_tools_member(m) {
            Some((true, "ПолучитьИнформациюМодуляКриптографии")) =>
            {
                let (name, kind) = match parse_crypto_module_args(ex, args, 0)? {
                    Ok(v) => v,
                    Err(info) => return Err(Exception::Catchable(info).into()),
                };
                if name.is_empty() && kind == 0 {
                    return Ok(Value::Undefined);
                }
                if !profile(ex).crypto_provider {
                    return Err(ex
                        .error(HostError::text(
                            CRYPTO_CONTEXT_ERR_RU,
                            CRYPTO_CONTEXT_ERR_EN,
                        ))
                        .into());
                }
                Err(refused(
                    ex,
                    "СредстваКриптографии.ПолучитьИнформациюМодуляКриптографии with a provider",
                ))
            }
            Some((true, "НачатьПолучениеИнформацииМодуляКриптографии")) =>
            {
                let cb = match given(ex, args, 0)? {
                    Some(v) if super::notify::is_notify(&v) => v,
                    _ => {
                        let info = type_mismatch_info(ex, 1)?;
                        return Err(Exception::Catchable(info).into());
                    }
                };
                let rest = args.get(1..).unwrap_or(&[]);
                let (name, kind) = match parse_crypto_module_args(ex, rest, 1)? {
                    Ok(v) => v,
                    Err(info) => {
                        super::queue::fail_later(ex, cb, info);
                        return Ok(Value::Undefined);
                    }
                };
                if name.is_empty() && kind == 0 {
                    let extra = super::notify::extra(&cb);
                    super::queue::later(ex, cb, vec![Value::Undefined, extra]);
                    return Ok(Value::Undefined);
                }
                if !profile(ex).crypto_provider {
                    let info = make_error_info(ex, CRYPTO_CONTEXT_ERR_RU, CRYPTO_CONTEXT_ERR_EN)?;
                    super::queue::fail_later(ex, cb, info);
                    return Ok(Value::Undefined);
                }
                Err(refused(
                    ex,
                    "СредстваКриптографии.НачатьПолучениеИнформацииМодуляКриптографии with a provider",
                ))
            }
            Some((true, "ПолучитьИнформациюМодуляКриптографииАсинх")) =>
            {
                let (name, kind) = match parse_crypto_module_args(ex, args, 0)? {
                    Ok(v) => v,
                    Err(info) => {
                        let p = ex.new_promise();
                        settle_later(ex, p.clone(), Err(info));
                        return Ok(p);
                    }
                };
                if name.is_empty() && kind == 0 {
                    return Ok(settled(ex, Value::Undefined));
                }
                if !profile(ex).crypto_provider {
                    let info = make_error_info(ex, CRYPTO_CONTEXT_ERR_RU, CRYPTO_CONTEXT_ERR_EN)?;
                    let p = ex.new_promise();
                    settle_later(ex, p.clone(), Err(info));
                    return Ok(p);
                }
                Err(refused(
                    ex,
                    "СредстваКриптографии.ПолучитьИнформациюМодуляКриптографииАсинх with a provider",
                ))
            }
            Some((_, name)) => Err(refused(ex, &format!("СредстваКриптографии.{name}"))),
            None => Err(refused(ex, &format!("СредстваКриптографии.{}", m.0))),
        }
    }
}

fn dialog_type() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("ДиалогВыбораФайла")
}

struct Dialog {
    props: RefCell<Vec<(&'static str, Value)>>,
}

fn member(m: MemberId) -> Option<(bool, &'static str, &'static str)> {
    let info = platform_catalog::catalog().type_info(dialog_type()?);
    let i = m.0 as usize;
    match info.properties.get(i) {
        Some(p) => Some((false, p.name_ru.as_str(), p.name_en.as_str())),
        None => info
            .methods
            .get(i - info.properties.len())
            .map(|x| (true, x.name_ru.as_str(), x.name_en.as_str())),
    }
}

fn dialog_refused(ex: &mut Execution, member: &str) -> CallError {
    refused(ex, &format!("ДиалогВыбораФайла.{member}"))
}

impl HostObject for Dialog {
    fn type_id(&self) -> TypeId {
        dialog_type().map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let assigned = |en: &str| {
            self.props
                .borrow()
                .iter()
                .find(|(n, _)| *n == en)
                .map(|(_, v)| v.clone())
        };
        match member(m) {
            Some((false, ru, en)) => match assigned(en) {
                Some(v) => Ok(v),
                None => Err(dialog_refused(ex, ru)),
            },
            Some((true, ru, _)) => Err(dialog_refused(ex, ru)),
            None => Err(dialog_refused(ex, &m.0.to_string())),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, _, en)) = member(m) else {
            return Err(dialog_refused(ex, &m.0.to_string()));
        };
        let mut props = self.props.borrow_mut();
        props.retain(|(n, _)| *n != en);
        props.push((en, v));
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        match member(m) {
            Some((true, _, "ChooseAsync")) => {
                let v = match chosen(ex, "ДиалогВыбораФайла.ВыбратьАсинх")?
                {
                    None => Value::Undefined,
                    Some(paths) => bsl_stdlib::new_array(
                        paths
                            .iter()
                            .map(|p| Value::String(p.as_str().into()))
                            .collect(),
                    ),
                };
                Ok(settled(ex, v))
            }
            Some((_, ru, _)) => Err(dialog_refused(ex, ru)),
            None => Err(dialog_refused(ex, &m.0.to_string())),
        }
    }
}

pub(super) fn register(reg: &mut Registry) {
    for name in ["ПолучитьРазделительПути", "ПолучитьРазделительПутиКлиента"]
    {
        add(
            reg,
            name,
            Arc::new(|ex, _args| Ok(Value::String(profile(ex).path_separator.as_str().into()))),
        );
    }
    add(
        reg,
        "ПодключитьРасширениеРаботыСФайламиАсинх",
        Arc::new(|ex, _args| {
            no_user(ex, "ПодключитьРасширениеРаботыСФайламиАсинх")?;
            let on = profile(ex).file_extension;
            Ok(settled(ex, Value::Bool(on)))
        }),
    );
    add(
        reg,
        "НачатьПодключениеРасширенияРаботыСФайлами",
        Arc::new(|ex, args| {
            let on = profile(ex).file_extension;
            begin_attach_extension(ex, args, "НачатьПодключениеРасширенияРаботыСФайлами", on)
        }),
    );
    add(
        reg,
        "ПодключитьРасширениеРаботыСКриптографиейАсинх",
        Arc::new(|ex, _args| {
            no_user(ex, "ПодключитьРасширениеРаботыСКриптографиейАсинх")?;
            let on = profile(ex).crypto_extension;
            Ok(settled(ex, Value::Bool(on)))
        }),
    );
    add(
        reg,
        "НачатьПодключениеРасширенияРаботыСКриптографией",
        Arc::new(|ex, args| {
            let on = profile(ex).crypto_extension;
            begin_attach_extension(
                ex,
                args,
                "НачатьПодключениеРасширенияРаботыСКриптографией",
                on,
            )
        }),
    );
    add(
        reg,
        "ПолучитьИзВременногоХранилища",
        Arc::new(get_from_temp_storage),
    );
    add(reg, "ПоместитьФайлНаСерверАсинх", Arc::new(put_file));
    add(reg, "ПоместитьФайлыНаСерверАсинх", Arc::new(put_files));
    add(reg, "ПолучитьФайлССервераАсинх", Arc::new(get_file));
    add(reg, "ПолучитьФайлыССервераАсинх", Arc::new(get_files));
    add(reg, "ПолучитьНавигационнуюСсылку", Arc::new(file_url));
    for (name, props) in [
        ("ОписаниеПередаваемогоФайла", &["Name", "Location"][..]),
        ("ПараметрыПолученияАрхиваФайлов", &[][..]),
    ] {
        if let Some(t) = platform_catalog::catalog().find_type(name) {
            reg.type_impl(
                t,
                TypeImpl {
                    ctor: Some(Arc::new(move |ex, args: &mut [Arg]| {
                        no_user(ex, &format!("Новый {name}"))?;
                        let mut values = Vec::new();
                        for (i, en) in props.iter().enumerate() {
                            if let Some(v) = given(ex, args, i)? {
                                values.push((*en, v));
                            }
                        }
                        Ok(settable(name, values))
                    })),
                },
            );
        }
    }
    for name in NOT_DONE {
        add(
            reg,
            name,
            Arc::new(move |ex, _args| {
                no_user(ex, name)?;
                Err(refused(ex, name))
            }),
        );
    }
    if let Some(t) = crypto_type() {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|ex, args: &mut [Arg]| {
                    const WHAT: &str = "Новый МенеджерКриптографии";
                    no_user(ex, WHAT)?;
                    for i in 0..args.len() {
                        if given(ex, args, i)?.is_some() {
                            return Err(refused(ex, &format!("{WHAT} with its parameters")));
                        }
                    }
                    Ok(Value::Object(Rc::new(CryptoManager)))
                })),
            },
        );
    }
    let c = platform_catalog::catalog();
    if let Some(p) = c.find_global_property("СредстваКриптографии") {
        let en = p.name_en.clone();
        reg.global_prop(
            "СредстваКриптографии",
            &en,
            Arc::new(|_ex| Ok(Value::Object(Rc::new(CryptoTools)))),
        );
    }
    if let Some(t) = dialog_type() {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|ex, _| {
                    no_user(ex, "Новый ДиалогВыбораФайла")?;
                    Ok(Value::Object(Rc::new(Dialog {
                        props: RefCell::new(Vec::new()),
                    })))
                })),
            },
        );
    }
    for name in NOT_DONE_TYPES {
        if let Some(t) = c.find_type(name) {
            reg.type_impl(
                t,
                TypeImpl {
                    ctor: Some(Arc::new(move |ex, _args: &mut [Arg]| {
                        Err(refused(ex, &format!("Новый {name}")))
                    })),
                },
            );
        }
    }
}
