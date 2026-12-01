use bsl_vm::{Registry, Value};
use std::sync::Arc;

pub(crate) fn path_separator() -> &'static str {
    if cfg!(windows) { "\\" } else { "/" }
}

pub(crate) fn register(reg: &mut Registry) {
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
}
