use bsl_vm::{
    CallError, Category, CategorySet, Cause, Exception, Execution, FatalError, FatalKind, HostError,
};
use query_exec::{BatchError, ExecError};
use query_syntax::ScriptVariant;
use std::rc::Rc;

pub(crate) fn internal(text: &str) -> CallError {
    fatal(FatalKind::Internal, text.to_owned())
}
fn fatal(kind: FatalKind, text: String) -> CallError {
    Exception::Fatal(Rc::new(FatalError {
        kind,
        text,
        cause: None,
    }))
    .into()
}
fn chain(messages: impl IntoIterator<Item = String>) -> HostError {
    let mut out = None;
    let items: Vec<_> = messages.into_iter().collect();
    for message in items.into_iter().rev() {
        let mut e = link(&message);
        if let Some(c) = out {
            e = e.caused_by(Cause::Host(Box::new(c)));
        }
        out = Some(e);
    }
    out.unwrap_or_else(|| {
        let mut e = HostError::text(QUERY_EXECUTION_ERROR[0], QUERY_EXECUTION_ERROR[1]);
        e.categories = Some(CategorySet::of(&[Category::OtherError]));
        e
    })
}

const QUERY_EXECUTION_ERROR: [&str; 2] = ["Ошибка выполнения запроса", "Query execution error"];

fn link(message: &str) -> HostError {
    let mut e = HostError::text(message, message);
    if QUERY_EXECUTION_ERROR.contains(&message) {
        e.categories = Some(CategorySet::of(&[Category::OtherError]));
    }
    e
}
fn query_text_error(text: &str) -> HostError {
    let mut e = HostError::text(text, text);
    e.categories = Some(CategorySet::of(&[Category::OtherError]));
    e
}
pub(crate) fn host_error(e: query_ir::HostError) -> HostError {
    let mut messages = vec![e.message];
    let mut next = e.cause;
    while let Some(e) = next {
        messages.push(e.message);
        next = e.cause;
    }
    if messages.len() > 1 && messages.last().is_some_and(|m| is_poisoned_transaction(m)) {
        let last = messages.pop().unwrap_or_default();
        let mut out = HostError::text(&last, &last);
        out.categories = Some(CategorySet::of(&[Category::OtherError]));
        for message in messages.into_iter().rev() {
            out = link(&message).caused_by(Cause::Host(Box::new(out)));
        }
        return out;
    }
    chain(messages)
}

pub(crate) fn is_poisoned_transaction(text: &str) -> bool {
    matches!(
        text,
        "В данной транзакции уже происходили ошибки!"
            | "Errors occurred earlier in this transaction!"
    )
}
pub(crate) fn of_the_rows(e: &BatchError) -> bool {
    match e {
        BatchError::Exec(ExecError::Runtime(_)) => true,
        BatchError::Exec(ExecError::Rights(e)) => {
            (e.chain.iter()).any(|m| m.msg == query_syntax::MsgId::SELECT_ERROR_ACCESSDENIEDTABLE)
        }
        BatchError::Compile(_)
        | BatchError::Exec(
            ExecError::Host(_)
            | ExecError::Fatal(_)
            | ExecError::Later { .. }
            | ExecError::Memory(_)
            | ExecError::Structure(_)
            | ExecError::Native(_),
        ) => false,
    }
}
pub(crate) fn batch_error(ex: &Execution, text: &str, e: BatchError) -> CallError {
    let lang = match ex.lang() {
        bsl_vm::Lang::Ru => query_syntax::Lang::Ru,
        bsl_vm::Lang::En => query_syntax::Lang::En,
    };
    let script = match ex.script_variant() {
        bsl_vm::Lang::Ru => ScriptVariant::Russian,
        bsl_vm::Lang::En => ScriptVariant::English,
    };
    match e {
        BatchError::Compile(e) => {
            let s = e.render(text, lang, script);
            if e.at.is_none()
                && e.msg == query_syntax::MsgId::SELECT_ERROR_WRONGPARAMETER
                && matches!(&e.quoted, Some(query_syntax::MsgArg::Text(t)) if t.as_ref() == "VALUETYPE")
            {
                return fatal(FatalKind::Internal, s);
            }
            query_text_error(&s).into()
        }
        BatchError::Exec(ExecError::Runtime(e) | ExecError::Rights(e)) => {
            chain(e.messages(lang, script)).into()
        }
        BatchError::Exec(ExecError::Host(e)) => {
            if e.payload
                .as_ref()
                .is_some_and(|p| p.is::<crate::host::PresentationBorrowConflict>())
            {
                internal(&e.message)
            } else {
                host_error(e).into()
            }
        }
        BatchError::Exec(ExecError::Later { what, .. }) => {
            HostError::not_implemented("Запрос", what).into()
        }
        BatchError::Exec(ExecError::Fatal(s)) => fatal(FatalKind::Internal, s),
        BatchError::Exec(
            e @ (ExecError::Memory(_)
            | ExecError::Structure(_)
            | ExecError::Native(query_ir::NativeError::RestartRequired { .. })),
        ) => fatal(FatalKind::Memory, e.to_string()),
        BatchError::Exec(e @ ExecError::Native(_)) => fatal(FatalKind::Internal, e.to_string()),
    }
}

pub(crate) fn walk_error(ex: &Execution, e: query_exec::walk::WalkError) -> CallError {
    use query_exec::walk::WalkError;
    let msg = |key| {
        platform_catalog::messages::text_key(key, ex.lang())
            .unwrap_or(key)
            .to_owned()
    };
    let cause = match e {
        WalkError::DivisionByZero => format!(
            "{} \"{}\"",
            msg("entext:IDS_SELECT_ERROR_ARITHMETICERROR"),
            msg("entext:IDS_SELECT_DIVIDEBYZERO")
        ),
        WalkError::DimensionNotFound(n) => format!(
            "{} \"{n}\"",
            msg("entext:IDS_SELECT_ERROR_DIMENSIONNOTFINDED")
        ),
        WalkError::DimensionNotFoundInParents(n) => format!(
            "{} \"{n}\"",
            msg("entext:IDS_SELECT_ERROR_DIMENSIONNOTFINDEDINPARENTITERATORS")
        ),
        WalkError::DifferentDimensionCount => {
            msg("entext:IDS_SELECT_ERROR_DIFFERENTCOUNTINDIMENSIONSOURCES")
        }
        WalkError::NoCurrentRecord | WalkError::ColumnNotFound(_) => {
            return crate::columns::bounds().into();
        }
        WalkError::Exec(e) => return batch_error(ex, "", BatchError::Exec(e)),
        WalkError::GroupingNotFound(_) => {
            return HostError::not_implemented(
                "ВыборкаИзРезультатаЗапроса",
                "Q4: неизвестная группировка",
            )
            .into();
        }
        WalkError::Later(what) => {
            return HostError::not_implemented("ВыборкаИзРезультатаЗапроса", what).into();
        }
    };
    HostError::text(&cause, &cause).into()
}
