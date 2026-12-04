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

fn put_file(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    no_user(ex, "ПоместитьФайлНаСерверАсинх")?;
    if given(ex, args, 3)?.is_some() {
        return Err(refused(
            ex,
            "ПоместитьФайлНаСерверАсинх: the transfer of a file to the server (not captured)",
        ));
    }
    match chosen(ex, "ПоместитьФайлНаСерверАсинх")? {
        None => Ok(settled(ex, Value::Undefined)),
        Some(_) => Err(refused(
            ex,
            "ПоместитьФайлНаСерверАсинх: the transfer of the file chosen to the server (not captured)",
        )),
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

const NOT_DONE: &[&str] = &[
    "ПоместитьФайлыНаСерверАсинх",
    "ПолучитьФайлыССервераАсинх",
    "НайтиФайлыАсинх",
    "КаталогВременныхФайловАсинх",
    "ЗапуститьПриложениеАсинх",
    "ПоместитьВоВременноеХранилище",
    "ПолучитьИзВременногоХранилища",
    "ОтобразитьИзменениеДанных",
];

const NOT_DONE_TYPES: &[&str] = &[
    "ПараметрыДиалогаПомещенияФайлов",
    "ПараметрыПолученияАрхиваФайлов",
];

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
