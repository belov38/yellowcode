use crate::Application;
use bsl_vm::{HostError, Registry, Value};
use std::sync::Arc;

pub(crate) fn path_separator() -> &'static str {
    if cfg!(windows) { "\\" } else { "/" }
}

pub(crate) fn platform_type() -> &'static str {
    platform_type_of(std::env::consts::OS, std::env::consts::ARCH)
}

fn platform_type_of(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("windows", "x86") => "Windows_x86",
        ("windows", _) => "Windows_x86_64",
        ("macos", _) => "MacOS_x86_64",
        ("linux", "aarch64") => "Linux_ARM64",
        ("linux", "x86") => "Linux_x86",
        _ => "Linux_x86_64",
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    reg.global_fn(
        "ПолучитьРазделительПути",
        "GetPathSeparator",
        Arc::new(|_, _| Ok(Value::from(path_separator()))),
    );
    reg.global_fn(
        "ПолучитьРазделительПутиСервера",
        "GetServerPathSeparator",
        Arc::new(|_, _| Ok(Value::from(path_separator()))),
    );
    reg.global_fn(
        "КонфигурацияБазыДанныхИзмененаДинамически",
        "DataBaseConfigurationChangedDynamically",
        Arc::new(|_, _| Ok(Value::Bool(false))),
    );
    let computer = app.options().computer_name.clone();
    reg.global_fn(
        "ИмяКомпьютера",
        "ComputerName",
        Arc::new(move |_, _| match &computer {
            Some(name) => Ok(Value::from(name.as_str())),
            None => Err(HostError::not_implemented("Глобальный контекст", "ИмяКомпьютера").into()),
        }),
    );
}
