use bsl_vm::{Registry, Value};
use std::sync::Arc;

pub(crate) fn register(reg: &mut Registry) {
    reg.global_fn(
        "ПолучитьИнформациюЭкрановКлиента",
        "GetClientDisplaysInformation",
        Arc::new(|_, _| Ok(Value::Undefined)),
    );
}
