use bsl_vm::{Arg, Exception, Execution, Value};

pub(crate) fn value(ex: &mut Execution, args: &[Arg], i: usize) -> Result<Value, Exception> {
    match args.get(i) {
        Some(Arg::Val(v)) => Ok(v.clone()),
        Some(Arg::Place(p)) => p.get(ex),
        Some(Arg::Omitted) | None => Ok(Value::Undefined),
    }
}

pub(crate) fn text(ex: &mut Execution, args: &[Arg], i: usize) -> Result<String, Exception> {
    Ok(match value(ex, args, i)? {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    })
}
