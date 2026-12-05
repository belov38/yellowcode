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
    match dialogs(ex) {
        FileDialogs::Unsupported => Err(unsupported(ex, what)),
        FileDialogs::Refused => Ok(None),
        FileDialogs::Chosen(p) => Ok(Some(p)),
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
    refusal: usize,
) -> CallResult<bool> {
    if !super::notify::is_notify(notify) {
        return Ok(false);
    }
    args.push(super::notify::extra(notify));
    let places: Vec<bsl_vm::Place> = args.into_iter().map(bsl_vm::Place::temp).collect();
    let mut call: Vec<Arg> = places.iter().cloned().map(Arg::Place).collect();
    super::notify::call(ex, notify, &mut call)?;
    Ok(matches!(
        places.get(refusal).and_then(bsl_vm::Place::temp_value),
        Some(Value::Bool(true))
    ))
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
    let name = path
        .rsplit(sep.as_str())
        .next()
        .unwrap_or(&path)
        .to_string();
    let file = record(
        "СсылкаНаФайл",
        vec![
            ("Name", Value::String(name.as_str().into())),
            ("Extension", Value::String(extension(&name).as_str().into())),
        ],
    );
    let before = given(ex, args, 1)?.unwrap_or(Value::Undefined);
    if notify_with(ex, &before, vec![file.clone(), Value::Bool(false)], 1)? {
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
        2,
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

fn extension(name: &str) -> String {
    name.rfind('.')
        .map_or(String::new(), |i| name[i..].to_string())
}

fn record(type_ru: &'static str, values: Vec<(&'static str, Value)>) -> Value {
    Value::Object(Rc::new(Record {
        type_ru,
        values: RefCell::new(values),
        settable: false,
    }))
}

fn settable(type_ru: &'static str, values: Vec<(&'static str, Value)>) -> Value {
    Value::Object(Rc::new(Record {
        type_ru,
        values: RefCell::new(values),
        settable: true,
    }))
}

struct Record {
    type_ru: &'static str,
    values: RefCell<Vec<(&'static str, Value)>>,
    settable: bool,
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

const NOT_DONE: &[&str] = &[
    "ПоместитьФайлыНаСерверАсинх",
    "НайтиФайлыАсинх",
    "КаталогВременныхФайловАсинх",
    "ЗапуститьПриложениеАсинх",
    "ПоместитьВоВременноеХранилище",
    "ПолучитьИзВременногоХранилища",
    "ОтобразитьИзменениеДанных",
];

const NOT_DONE_TYPES: &[&str] = &["ПараметрыДиалогаПомещенияФайлов"];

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
        "ПодключитьРасширениеРаботыСКриптографиейАсинх",
        Arc::new(|ex, _args| {
            no_user(ex, "ПодключитьРасширениеРаботыСКриптографиейАсинх")?;
            let on = profile(ex).crypto_extension;
            Ok(settled(ex, Value::Bool(on)))
        }),
    );
    add(reg, "ПоместитьФайлНаСерверАсинх", Arc::new(put_file));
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
    let c = platform_catalog::catalog();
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
