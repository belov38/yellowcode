use std::sync::Arc;

use bsl_prim::{BslDate, Number, fold_name};
use bsl_vm::{Arg, CallError, CallResult, Execution, Registry, Value};
use platform_catalog::TypeIdx;

use super::ui::{Got, arg, needs_answer, text};
use super::{host_data, notify};

const MODES: &[(&str, &[&str])] = &[
    ("ДаНет", &["Да", "Нет"]),
    ("ДаНетОтмена", &["Да", "Нет", "Отмена"]),
    ("ОК", &["ОК"]),
    ("ОКОтмена", &["ОК", "Отмена"]),
    ("ПовторитьОтмена", &["Повторить", "Отмена"]),
    (
        "ПрерватьПовторитьПропустить",
        &["Прервать", "Повторить", "Пропустить"],
    ),
];

pub(crate) const CLOSE_ALL: &str = "close_all:";

fn closing(a: &str) -> (bool, String) {
    match a.strip_prefix(CLOSE_ALL) {
        Some(rest) => (true, rest.to_string()),
        None => (false, a.to_string()),
    }
}

fn is_cancel(a: &str) -> bool {
    matches!(fold_name(a.trim()).as_ref(), "cancel" | "отмена")
}

fn is_timeout(a: &str) -> bool {
    matches!(fold_name(a.trim()).as_ref(), "timeout" | "таймаут")
}

fn return_codes() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type("КодВозвратаДиалога")
}

fn code(name: &str) -> Value {
    return_codes()
        .and_then(|t| bsl_stdlib::enums::client_enum_value(t, name))
        .unwrap_or(Value::Undefined)
}

fn buttons(ex: &mut Execution, mode: &Value) -> CallResult<Vec<(Value, Vec<String>)>> {
    if let Some(e) = bsl_stdlib::enums::as_enum_value(mode) {
        let names = MODES
            .iter()
            .find(|(m, _)| *m == e.name_ru())
            .map_or(&[][..], |(_, b)| *b);
        let out = names
            .iter()
            .map(|n| {
                let v = code(n);
                let mut labels = vec![n.to_string()];
                if let Some(en) = bsl_stdlib::enums::as_enum_value(&v) {
                    labels.push(en.name_en().to_string());
                }
                (v, labels)
            })
            .collect();
        return Ok(out);
    }
    if matches!(mode, Value::Object(_)) {
        let count = ex.call_method(mode, "Количество", &mut [], true)?;
        let n = match count {
            Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
            _ => 0,
        };
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let mut at = [Arg::Val(Value::Number(Number::from(i as i64)))];
            let item = ex.call_method(mode, "Получить", &mut at, true)?;
            let value = ex.get_member(&item, "Значение")?;
            let shown = ex.get_member(&item, "Представление")?;
            let mut labels = vec![ex.present(&shown)?.to_string_lossy()];
            labels.push(ex.present(&value)?.to_string_lossy());
            out.push((value, labels));
        }
        return Ok(out);
    }
    Ok(Vec::new())
}

fn journal(ex: &mut Execution, kind: &str, text: &str, answer: String, by: &str) {
    journal_question(ex, kind, text, answer, by, Vec::new(), String::new());
}

fn journal_question(
    ex: &mut Execution,
    kind: &str,
    text: &str,
    answer: String,
    by: &str,
    buttons: Vec<String>,
    title: String,
) {
    super::flush_messages(ex);
    if let Some(d) = host_data(ex) {
        d.bridge
            .borrow_mut()
            .events
            .push(onec_client::ClientEvent::Dialog {
                kind: kind.to_string(),
                text: text.to_string(),
                answer,
                by: by.to_string(),
                buttons,
                title,
            });
    }
}

fn got(ex: &mut Execution, kind: &str, text: &str, options: &str) -> CallResult<Got> {
    let a = host_data(ex).and_then(|d| d.bridge.borrow_mut().ui.answer(text));
    match a {
        Some(g) => Ok(g),
        None => {
            let t = format!(
                "{kind}: «{text}» needs an answer ({options}): --answer <answer> or --answer-for '<text>=<answer>'"
            );
            Err(CallError::Exc(needs_answer(ex, &t)))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SaveAnswer {
    Yes,
    No,
    Cancel,
}

const SAVE_TEXT: &str = "Данные были изменены. Сохранить изменения?";

pub(super) fn save_changes(ex: &mut Execution) -> CallResult<SaveAnswer> {
    const KIND: &str = "Вопрос";
    const BUTTONS: [(&str, SaveAnswer); 3] = [
        ("Да", SaveAnswer::Yes),
        ("Нет", SaveAnswer::No),
        ("Отмена", SaveAnswer::Cancel),
    ];
    let options = "Да, Нет, Отмена";
    let (answer, by) = match got(ex, KIND, SAVE_TEXT, options)? {
        Got::Default => (SaveAnswer::Yes, "default".to_string()),
        Got::Timeout => {
            return Err(super::refused(ex, KIND, "таймаут вопроса о сохранении изменений").into());
        }
        Got::Answer { text: a, by } => {
            let a = closing(&a).1;
            let n = a.trim().parse::<usize>().ok();
            let folded = fold_name(a.trim());
            let hit = BUTTONS
                .iter()
                .enumerate()
                .find(|(i, (t, _))| n == Some(i + 1) || fold_name(t) == folded);
            match hit {
                Some((_, (_, v))) => (*v, by.to_string()),
                None => {
                    let t = format!(
                        "{KIND}: «{SAVE_TEXT}»: the answer {a:?} ({by}) is not a button of the question ({options}): give another one"
                    );
                    return Err(CallError::Exc(needs_answer(ex, &t)));
                }
            }
        }
    };
    let shown = BUTTONS
        .iter()
        .find(|(_, v)| *v == answer)
        .map_or("", |(t, _)| *t);
    journal_question(
        ex,
        KIND,
        SAVE_TEXT,
        shown.to_string(),
        &by,
        BUTTONS.iter().map(|(t, _)| (*t).to_string()).collect(),
        String::new(),
    );
    Ok(answer)
}

fn got_unless(
    ex: &mut Execution,
    kind: &str,
    text: &str,
    options: &str,
    waits: bool,
) -> CallResult<Option<Got>> {
    if waits {
        return Ok(None);
    }
    got(ex, kind, text, options).map(Some)
}

fn extension_always_available(
    ex: &mut Execution,
    args: &[Arg],
    kind: &str,
    text: &str,
    available: impl Fn(&super::ui::ClientProfile) -> bool,
) -> CallResult<Value> {
    let scenario = host_data(ex)
        .is_some_and(|d| d.bridge.borrow().ui.answers.unanswered == super::ui::Unanswered::Wait);
    if !scenario {
        return Err(super::ui::unsupported(ex, kind));
    }
    if !matches!(arg(ex, args, 0)?, Value::Undefined) {
        return Err(super::refused(ex, kind, "с описанием оповещения о завершении").into());
    }
    let built_in = host_data(ex).is_some_and(|d| available(&d.bridge.borrow().ui.answers.profile));
    if !built_in {
        return Err(super::refused(ex, kind, "без встроенного расширения клиента").into());
    }
    let waits = host_data(ex).is_some_and(|d| d.bridge.borrow().ui.waits(text));
    let (answer, by) = match got_unless(ex, kind, text, "OK", waits)? {
        None => (String::new(), "waits"),
        Some(Got::Timeout) => ("OK".to_string(), "timeout"),
        Some(Got::Default) => ("OK".to_string(), "default"),
        Some(Got::Answer { by, .. }) => ("OK".to_string(), by),
    };
    journal_question(
        ex,
        kind,
        text,
        answer,
        by,
        vec!["OK".to_string()],
        WARNING_TITLE.to_string(),
    );
    Ok(Value::Undefined)
}

const WARNING_TITLE: &str = "1С:Предприятие";

struct WarningArgs {
    text: String,
    positive_timeout: u32,
    title: String,
}

fn parse_warning_args(ex: &mut Execution, args: &[Arg], first: usize) -> CallResult<WarningArgs> {
    let raw_text = arg(ex, args, first)?;
    let is_formatted = platform_catalog::catalog()
        .find_type("ФорматированнаяСтрока")
        .is_some_and(|t| raw_text.type_id() == bsl_vm::TypeId::of_catalog(t));
    let text = match &raw_text {
        Value::String(s) => s.to_string_lossy(),
        _ if is_formatted => ex.present(&raw_text)?.to_string_lossy(),
        _ => {
            let pos = first + 1;
            return Err(bsl_vm::HostError::text(
                &format!("Неверный тип параметра ({pos})"),
                &format!("Invalid parameter type ({pos})"),
            )
            .into());
        }
    };
    let positive_timeout = match arg(ex, args, first + 1)? {
        Value::Undefined => 0,
        Value::Number(n) => {
            let compat = host_data(ex)
                .and_then(|d| {
                    d.bridge
                        .borrow()
                        .session
                        .login_info()
                        .and_then(|l| l.compatibility_mode)
                })
                .unwrap_or(80501);
            if n.is_negative() && compat > 80308 {
                let pos = first + 2;
                return Err(bsl_vm::HostError::text(
                    &format!("Недопустимое значение параметра (параметр номер '{pos}')"),
                    &format!("Invalid parameter value (parameter number '{pos}')"),
                )
                .into());
            }
            let trunc = n.trunc_to_i64_saturating();
            if trunc >= 1 {
                u32::try_from(trunc).unwrap_or(u32::MAX)
            } else {
                0
            }
        }
        _ => {
            let pos = first + 2;
            return Err(bsl_vm::HostError::text(
                &format!("Неверный тип параметра ({pos})"),
                &format!("Invalid parameter type ({pos})"),
            )
            .into());
        }
    };
    let title = match arg(ex, args, first + 2)? {
        Value::Undefined => String::new(),
        Value::String(s) => s.to_string_lossy(),
        _ => {
            let pos = first + 3;
            return Err(bsl_vm::HostError::text(
                &format!("Неверный тип параметра ({pos})"),
                &format!("Invalid parameter type ({pos})"),
            )
            .into());
        }
    };
    Ok(WarningArgs {
        text,
        positive_timeout,
        title,
    })
}

fn warning_in_scenario(
    ex: &mut Execution,
    kind: &str,
    parsed: &WarningArgs,
    close_all_closes: bool,
) -> CallResult<bool> {
    if parsed.positive_timeout > 0 {
        return Err(CallError::Exc(super::stop(
            ex,
            &format!(
                "{kind}: a positive timeout ({}s) of a warning shown to the user was not observed: not implemented on this client",
                parsed.positive_timeout
            ),
            false,
        )));
    }
    let waits = host_data(ex).is_some_and(|d| d.bridge.borrow().ui.waits(&parsed.text));
    let (settled, answer, by) = match got_unless(ex, kind, &parsed.text, "OK", waits)? {
        None => (false, String::new(), "waits"),
        Some(Got::Timeout) => (true, "OK".to_string(), "timeout"),
        Some(Got::Default) => (true, "OK".to_string(), "default"),
        Some(Got::Answer { text: a, by }) => {
            let (is_close_all, rest) = closing(&a);
            let trimmed = rest.trim();
            if (close_all_closes && is_close_all)
                || trimmed == "1"
                || fold_name(trimmed) == fold_name("OK")
            {
                (true, "OK".to_string(), by)
            } else {
                (false, String::new(), "waits")
            }
        }
    };
    let title = if parsed.title.is_empty() {
        WARNING_TITLE.to_string()
    } else {
        parsed.title.clone()
    };
    journal_question(
        ex,
        kind,
        &parsed.text,
        answer,
        by,
        vec!["OK".to_string()],
        title,
    );
    Ok(settled)
}

fn warning_async(ex: &mut Execution, args: &[Arg]) -> CallResult<bool> {
    const KIND: &str = "ПредупреждениеАсинх";
    let parsed = parse_warning_args(ex, args, 0)?;
    let scenario = host_data(ex)
        .is_some_and(|d| d.bridge.borrow().ui.answers.unanswered == super::ui::Unanswered::Wait);
    if !scenario {
        super::platform::output(ex, KIND, parsed.text);
        return Ok(true);
    }
    warning_in_scenario(ex, KIND, &parsed, false)
}

fn show_warning(ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    const KIND: &str = "ПоказатьПредупреждение";
    let callback = super::platform::callback_arg(ex, args, 0)?;
    let parsed = parse_warning_args(ex, args, 1)?;
    let scenario = host_data(ex)
        .is_some_and(|d| d.bridge.borrow().ui.answers.unanswered == super::ui::Unanswered::Wait);
    if !scenario {
        super::platform::output(ex, KIND, parsed.text);
        if !matches!(callback, Value::Undefined) {
            let extra = super::notify::extra(&callback);
            super::queue::later(ex, callback, vec![extra]);
        }
        return Ok(Value::Undefined);
    }
    let answered = warning_in_scenario(ex, KIND, &parsed, true)?;
    if answered && !matches!(callback, Value::Undefined) {
        let extra = super::notify::extra(&callback);
        super::queue::later(ex, callback, vec![extra]);
    }
    Ok(Value::Undefined)
}

pub(super) struct ErrorProcessing {
    library: bsl_vm::ObjRef,
}

pub(super) const ERROR_PROCESSING: [&str; 2] = ["ОбработкаОшибок", "ErrorProcessing"];
const SHOW_ERROR: &str = "ПоказатьИнформациюОбОшибке";

pub(super) fn is_error_processing(name: &str) -> bool {
    let n = fold_name(name);
    ERROR_PROCESSING.iter().any(|p| fold_name(p) == n)
}

pub(super) fn error_processing(ex: &mut Execution) -> Result<Value, bsl_vm::Exception> {
    let v = ex.global_property(ERROR_PROCESSING[0])?;
    Ok(match v {
        Value::Object(library) => Value::Object(std::rc::Rc::new(ErrorProcessing { library })),
        other => other,
    })
}

impl bsl_vm::HostObject for ErrorProcessing {
    fn type_id(&self) -> bsl_vm::TypeId {
        bsl_vm::HostObject::type_id(&*self.library)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: bsl_vm::MemberId) -> CallResult<Value> {
        self.library.get(ex, m)
    }
    fn set(&self, ex: &mut Execution, m: bsl_vm::MemberId, v: Value) -> CallResult<()> {
        self.library.set(ex, m, v)
    }
    fn call(&self, ex: &mut Execution, m: bsl_vm::MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let show = platform_catalog::catalog()
            .find_type("МенеджерОбработкиОшибок")
            .and_then(|t| super::collections::platform_member(t, m))
            == Some(SHOW_ERROR);
        if show {
            show_error(ex, &self.library, args)
        } else {
            self.library.call(ex, m, args)
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        self.library.presentation(ex)
    }
}

const MESSAGE_FOR_USER: u32 = 80317;

fn show_error(ex: &mut Execution, library: &bsl_vm::ObjRef, args: &[Arg]) -> CallResult<Value> {
    if args.iter().skip(1).any(|a| !matches!(a, Arg::Omitted)) {
        return Err(CallError::Exc(super::stop(
            ex,
            &format!(
                "{SHOW_ERROR}: the parameters after the error are not implemented on this client"
            ),
            false,
        )));
    }
    let info = arg(ex, args, 0)?;
    let brief = host_data(ex)
        .and_then(|d| d.bridge.borrow().session.compatibility_live())
        .is_some_and(|m| m < MESSAGE_FOR_USER);
    let text = ex.call_method(
        &Value::Object(library.clone()),
        if brief {
            "КраткоеПредставлениеОшибки"
        } else {
            "СообщениеОбОшибкеДляПользователя"
        },
        &mut [Arg::Val(info)],
        true,
    )?;
    let parsed = WarningArgs {
        text: ex.present(&text)?.to_string_lossy(),
        positive_timeout: 0,
        title: String::new(),
    };
    let scenario = host_data(ex)
        .is_some_and(|d| d.bridge.borrow().ui.answers.unanswered == super::ui::Unanswered::Wait);
    if scenario {
        warning_in_scenario(ex, SHOW_ERROR, &parsed, true)?;
    } else {
        super::platform::output(ex, SHOW_ERROR, parsed.text);
    }
    Ok(Value::Undefined)
}

fn modal_warning(ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    const KIND: &str = "Предупреждение";
    let parsed = parse_warning_args(ex, args, 0)?;
    let scenario = host_data(ex)
        .is_some_and(|d| d.bridge.borrow().ui.answers.unanswered == super::ui::Unanswered::Wait);
    if !scenario {
        super::platform::output(ex, KIND, parsed.text);
        return Ok(Value::Undefined);
    }
    if !warning_in_scenario(ex, KIND, &parsed, true)? {
        return Err(CallError::Exc(super::stop_with(
            ex,
            &format!("{KIND}: the code waits for the warning window"),
            super::StopKind::Waits,
        )));
    }
    Ok(Value::Undefined)
}

fn question(ex: &mut Execution, kind: &str, args: &[Arg], first: usize) -> CallResult<Value> {
    question_or_wait(ex, kind, args, first).map(|v| v.unwrap_or(Value::Undefined))
}

fn question_or_wait(
    ex: &mut Execution,
    kind: &str,
    args: &[Arg],
    first: usize,
) -> CallResult<Option<Value>> {
    let text = text(ex, args, first)?;
    let mode = arg(ex, args, first + 1)?;
    let default = arg(ex, args, first + 3)?;
    let buttons = buttons(ex, &mode)?;
    let names: Vec<&str> = buttons
        .iter()
        .filter_map(|(_, l)| l.first().map(String::as_str))
        .collect();
    let options = names.join(", ");
    let waits =
        kind == "ВопросАсинх" && host_data(ex).is_some_and(|d| d.bridge.borrow().ui.waits(&text));
    let (value, by) = match got_unless(ex, kind, &text, &options, waits)? {
        None => (None, "waits"),
        Some(Got::Timeout) => (Some(code("Таймаут")), "timeout"),
        Some(Got::Default) => {
            let v = if matches!(default, Value::Undefined) {
                buttons.first().map_or(Value::Undefined, |(v, _)| v.clone())
            } else {
                default
            };
            (Some(v), "default")
        }
        Some(Got::Answer { text: a, by }) => {
            let a = closing(&a).1;
            let n = a.trim().parse::<usize>().ok();
            let folded = fold_name(a.trim());
            let hit = buttons.iter().enumerate().find(|(i, (_, labels))| {
                n == Some(i + 1) || labels.iter().any(|l| fold_name(l) == folded)
            });
            match hit {
                Some((_, (v, _))) => (Some(v.clone()), by),
                None if is_timeout(&a) => (Some(code("Таймаут")), by),
                None => {
                    let t = format!(
                        "{kind}: «{text}»: the answer {a:?} ({by}) is not a button of the question ({options}): give another one"
                    );
                    return Err(CallError::Exc(needs_answer(ex, &t)));
                }
            }
        }
    };
    let shown = match &value {
        Some(v) => ex.present(v)?.to_string_lossy(),
        None => String::new(),
    };
    let title = match arg(ex, args, first + 4)? {
        Value::Undefined => String::new(),
        t => ex.present(&t)?.to_string_lossy(),
    };
    let titles = names.iter().map(|n| (*n).to_string()).collect();
    journal_question(ex, kind, &text, shown, by, titles, title);
    Ok(value)
}

fn choose(
    ex: &mut Execution,
    req: bsl_stdlib::collections::ChoiceRequest<'_>,
) -> CallResult<Value> {
    let kind = req.method;
    let (first, callback) = if kind == "ПоказатьВыборЭлемента" {
        (1, Some(super::platform::callback_arg(ex, req.args, 0)?))
    } else {
        (0, None)
    };
    let title = text(ex, req.args, first)?;
    let current = arg(ex, req.args, first + 1)?;
    let names: Vec<String> = req.items.iter().map(|(_, t)| t.to_string_lossy()).collect();
    let options = format!("{}, Отмена", names.join(", "));
    let waits = kind == "ВыбратьЭлементАсинх"
        && host_data(ex).is_some_and(|d| d.bridge.borrow().ui.waits(&title));
    let (value, by) = match got_unless(ex, kind, &title, &options, waits)? {
        None => (None, "waits"),
        Some(Got::Timeout) => (Some(Value::Undefined), "timeout"),
        Some(Got::Default) => (Some(current), "default"),
        Some(Got::Answer { text: a, by }) if closing(&a).0 => (Some(Value::Undefined), by),
        Some(Got::Answer { text: a, by }) => {
            let n = a.trim().parse::<usize>().ok();
            let folded = fold_name(a.trim());
            let hit =
                req.items.iter().enumerate().find(|(i, (_, t))| {
                    n == Some(i + 1) || fold_name(&t.to_string_lossy()) == folded
                });
            match hit {
                Some((_, (item, _))) => (Some(item.clone()), by),
                None if is_cancel(&a) || is_timeout(&a) => (Some(Value::Undefined), by),
                None => {
                    let t = format!(
                        "{kind}: «{title}»: the answer {a:?} ({by}) is not an element of the list ({options}): give another one"
                    );
                    return Err(CallError::Exc(needs_answer(ex, &t)));
                }
            }
        }
    };
    let shown = match &value {
        Some(Value::Undefined) => "(cancelled)".to_string(),
        Some(v) => {
            let presented = ex.get_member(v, "Представление")?;
            ex.present(&presented)?.to_string_lossy()
        }
        None => String::new(),
    };
    journal_question(ex, kind, &title, shown, by, names, title.clone());
    match (kind, value) {
        ("ВыбратьЭлементАсинх", v) => {
            let p = ex.new_promise();
            if let Some(v) = v {
                super::queue::settle_later(ex, p.clone(), Ok(v));
            }
            Ok(p)
        }
        ("ПоказатьВыборЭлемента", v) => {
            if let (Some(cb), Some(v)) = (callback, v) {
                later(ex, cb, v);
            }
            Ok(Value::Undefined)
        }
        (_, v) => Ok(v.unwrap_or(Value::Undefined)),
    }
}

#[derive(Clone, Copy)]
enum Input {
    Number,
    Text,
    Date,
    Value,
}

impl Input {
    fn what(self) -> &'static str {
        match self {
            Input::Number => "a number",
            Input::Text => "a string",
            Input::Date => "a date: YYYY-MM-DD or YYYY-MM-DDThh:mm:ss",
            Input::Value => "a value as --param: n:, d:, b:, s:…",
        }
    }
}

fn date_of(a: &str) -> Option<BslDate> {
    let digits: String = a.chars().filter(char::is_ascii_digit).collect();
    let part = |r: std::ops::Range<usize>| digits.get(r).and_then(|d| d.parse::<u32>().ok());
    if digits.len() != 8 && digits.len() != 14 {
        return None;
    }
    let (h, mi, s) = if digits.len() == 14 {
        (part(8..10)?, part(10..12)?, part(12..14)?)
    } else {
        (0, 0, 0)
    };
    BslDate::from_parts(part(0..4)?, part(4..6)?, part(6..8)?, h, mi, s)
}

fn entered(ex: &mut Execution, input: Input, a: &str) -> Option<Value> {
    match input {
        Input::Number => Number::parse(&a.trim().replace(',', ".")).map(Value::Number),
        Input::Text => Some(Value::from(a.strip_prefix("s:").unwrap_or(a))),
        Input::Date => date_of(a.strip_prefix("d:").unwrap_or(a)).map(Value::Date),
        Input::Value => {
            let ty = host_data(ex).map_or(bsl_vm::TypeId::UNDEFINED, |d| d.types.server);
            super::super::parse_param(a)
                .ok()
                .map(|v| super::values::to_vm(ex, &v, ty))
        }
    }
}

fn input(
    ex: &mut Execution,
    kind: &str,
    input: Input,
    current: Value,
    prompt: &str,
) -> CallResult<Option<Value>> {
    let got = match got(ex, kind, prompt, input.what())? {
        Got::Answer { text, by } => Got::Answer {
            text: closing(&text).1,
            by,
        },
        other => other,
    };
    let (value, by) = match got {
        Got::Timeout => (None, "timeout"),
        Got::Default => (Some(current), "default"),
        Got::Answer { text: a, by } if is_cancel(&a) || is_timeout(&a) => (None, by),
        Got::Answer { text: a, by } => match entered(ex, input, &a) {
            Some(v) => (Some(v), by),
            None => {
                let t = format!(
                    "{kind}: «{prompt}»: the answer {a:?} ({by}) is not {}: give another one",
                    input.what()
                );
                return Err(CallError::Exc(needs_answer(ex, &t)));
            }
        },
    };
    let shown = match &value {
        Some(v) => ex.present(v)?.to_string_lossy(),
        None => "(cancelled)".to_string(),
    };
    journal(ex, kind, prompt, shown, by);
    Ok(value)
}

fn modal_input(ex: &mut Execution, args: &mut [Arg], kind: &str, i: Input) -> CallResult<Value> {
    let current = arg(ex, args, 0)?;
    let prompt = text(ex, args, 1)?;
    match input(ex, kind, i, current, &prompt)? {
        Some(v) => {
            if let Some(Arg::Place(p)) = args.first() {
                p.clone().set(ex, v)?;
            }
            Ok(Value::Bool(true))
        }
        None => Ok(Value::Bool(false)),
    }
}

fn shown_input(ex: &mut Execution, args: &mut [Arg], kind: &str, i: Input) -> CallResult<Value> {
    let callback = super::platform::callback_arg(ex, args, 0)?;
    let current = arg(ex, args, 1)?;
    let prompt = text(ex, args, 2)?;
    let v = input(ex, kind, i, current, &prompt)?.unwrap_or(Value::Undefined);
    later(ex, callback, v);
    Ok(Value::Undefined)
}

fn later(ex: &mut Execution, callback: Value, answer: Value) {
    if notify::is_notify(&callback) {
        let extra = notify::extra(&callback);
        super::queue::later(ex, callback, vec![answer, extra]);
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

fn get_file(ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    const KIND: &str = "ПолучитьФайл";
    let scenario = host_data(ex)
        .is_some_and(|d| d.bridge.borrow().ui.answers.unanswered == super::ui::Unanswered::Wait);
    if !scenario {
        return Err(super::ui::unsupported(ex, KIND));
    }
    if !matches!(arg(ex, args, 2)?, Value::Undefined | Value::Bool(true)) {
        return Err(CallError::Exc(super::stop(
            ex,
            &format!(
                "{KIND}: a file got without the dialog was not observed: not implemented on this client"
            ),
            false,
        )));
    }
    let name = text(ex, args, 1)?;
    journal_question(
        ex,
        KIND,
        &format!("Открыть или сохранить файл?  {name}"),
        String::new(),
        "waits",
        vec![
            "Открыть".to_string(),
            "Сохранить".to_string(),
            "Отмена".to_string(),
        ],
        "Получить файл".to_string(),
    );
    Err(CallError::Exc(super::stop_with(
        ex,
        &format!("{KIND}: the code waits for the window «Получить файл»"),
        super::StopKind::Waits,
    )))
}

pub(crate) const PERIOD_DIALOG: &str = "ДиалогРедактированияСтандартногоПериода";
const PERIOD_FORM: &str = "sysForm:Period";

struct PeriodDialog {
    period: std::cell::RefCell<Option<Value>>,
}

fn period_type() -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(PERIOD_DIALOG)
}

fn period_member(m: bsl_vm::MemberId) -> Option<(bool, &'static str, &'static str)> {
    let info = platform_catalog::catalog().type_info(period_type()?);
    let i = m.0 as usize;
    match info.properties.get(i) {
        Some(p) => Some((false, p.name_ru.as_str(), p.name_en.as_str())),
        None => info
            .methods
            .get(i - info.properties.len())
            .map(|x| (true, x.name_ru.as_str(), x.name_en.as_str())),
    }
}

fn period_refused(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(super::stop(
        ex,
        &format!("{PERIOD_DIALOG}.{what}: not implemented on this client"),
        false,
    ))
}

fn empty_period(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    for name in ["ДатаНачала", "ДатаОкончания"] {
        match ex.get_member(v, name)? {
            Value::Date(d) if d == BslDate::EMPTY => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn edit_period(ex: &mut Execution, period: Option<Value>) -> CallResult<Value> {
    const WHAT: &str = "РедактироватьАсинх";
    let Some(period) = period else {
        return Err(period_refused(
            ex,
            &format!("{WHAT} without Период assigned (not observed)"),
        ));
    };
    if !empty_period(ex, &period)? {
        return Err(period_refused(
            ex,
            &format!("{WHAT} of a period not empty (its window not observed)"),
        ));
    }
    let title = "Выберите период";
    let waits = host_data(ex).is_some_and(|d| d.bridge.borrow().ui.waits(title));
    let settled = match got_unless(ex, PERIOD_DIALOG, title, "Отмена", waits)? {
        None => false,
        Some(Got::Answer { text: a, .. }) => {
            let (closed, a) = closing(&a);
            if closed || is_cancel(&a) || a.trim() == "2" {
                true
            } else {
                return Err(period_refused(
                    ex,
                    &format!("{WHAT}: the answer {a:?}: the choice of a period was not observed"),
                ));
            }
        }
        Some(Got::Default | Got::Timeout) => {
            return Err(period_refused(
                ex,
                &format!("{WHAT}: the window of the period without an answer of the user"),
            ));
        }
    };
    super::windows::open_platform_dialog(ex, PERIOD_FORM)?;
    let p = ex.new_promise();
    if settled {
        super::queue::settle_later(ex, p.clone(), Ok(Value::Undefined));
    }
    Ok(p)
}

impl bsl_vm::HostObject for PeriodDialog {
    fn type_id(&self) -> bsl_vm::TypeId {
        period_type().map_or(bsl_vm::TypeId::UNDEFINED, bsl_vm::TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: bsl_vm::MemberId) -> CallResult<Value> {
        match period_member(m) {
            Some((false, _, "Period")) => match self.period.borrow().clone() {
                Some(v) => Ok(v),
                None => Err(period_refused(
                    ex,
                    "Период before it was assigned (not observed)",
                )),
            },
            Some((_, ru, _)) => Err(period_refused(ex, ru)),
            None => Err(period_refused(ex, &m.0.to_string())),
        }
    }
    fn set(&self, ex: &mut Execution, m: bsl_vm::MemberId, v: Value) -> CallResult<()> {
        match period_member(m) {
            Some((false, _, "Period")) => {
                *self.period.borrow_mut() = Some(v);
                Ok(())
            }
            Some((_, ru, _)) => Err(period_refused(ex, ru)),
            None => Err(period_refused(ex, &m.0.to_string())),
        }
    }
    fn call(
        &self,
        ex: &mut Execution,
        m: bsl_vm::MemberId,
        _args: &mut [Arg],
    ) -> CallResult<Value> {
        match period_member(m) {
            Some((true, _, "EditAsync")) => {
                let period = self.period.borrow().clone();
                edit_period(ex, period)
            }
            Some((_, ru, _)) => Err(period_refused(ex, ru)),
            None => Err(period_refused(ex, &m.0.to_string())),
        }
    }
}

pub(super) fn register(reg: &mut Registry) {
    if let Some(t) = period_type() {
        reg.type_impl(
            t,
            bsl_vm::TypeImpl {
                ctor: Some(Arc::new(|_ex, _args: &mut [Arg]| {
                    Ok(Value::Object(std::rc::Rc::new(PeriodDialog {
                        period: std::cell::RefCell::new(None),
                    })))
                })),
            },
        );
    }
    add(reg, "ПолучитьФайл", Arc::new(|ex, args| get_file(ex, args)));
    add(
        reg,
        "НачатьУстановкуРасширенияРаботыСФайлами",
        Arc::new(|ex, args| {
            extension_always_available(
                ex,
                args,
                "НачатьУстановкуРасширенияРаботыСФайлами",
                "Расширение для работы с файлами постоянно доступно в данном режиме запуска.",
                |p| p.file_extension,
            )
        }),
    );
    add(
        reg,
        "НачатьУстановкуРасширенияРаботыСКриптографией",
        Arc::new(|ex, args| {
            extension_always_available(
                ex,
                args,
                "НачатьУстановкуРасширенияРаботыСКриптографией",
                "Расширение работы с криптографией постоянно доступно в данном режиме запуска.",
                |p| p.crypto_extension,
            )
        }),
    );
    reg.set_data(bsl_stdlib::collections::ValueListChoice(Arc::new(choose)));
    add(
        reg,
        "Вопрос",
        Arc::new(|ex, args| question(ex, "Вопрос", args, 0)),
    );
    add(
        reg,
        "ПоказатьПредупреждение",
        Arc::new(|ex, args| show_warning(ex, args)),
    );
    add(
        reg,
        "Предупреждение",
        Arc::new(|ex, args| modal_warning(ex, args)),
    );
    add(
        reg,
        "ПредупреждениеАсинх",
        Arc::new(|ex, args| {
            let p = ex.new_promise();
            if warning_async(ex, args)? {
                super::queue::settle_later(ex, p.clone(), Ok(Value::Undefined));
            }
            Ok(p)
        }),
    );
    add(
        reg,
        "ВопросАсинх",
        Arc::new(|ex, args| {
            let v = question_or_wait(ex, "ВопросАсинх", args, 0)?;
            let p = ex.new_promise();
            if let Some(v) = v {
                super::queue::settle_later(ex, p.clone(), Ok(v));
            }
            Ok(p)
        }),
    );
    add(
        reg,
        "ПоказатьВопрос",
        Arc::new(|ex, args| {
            let callback = super::platform::callback_arg(ex, args, 0)?;
            let v = question(ex, "ПоказатьВопрос", args, 1)?;
            later(ex, callback, v);
            Ok(Value::Undefined)
        }),
    );
    for (modal, shown, i) in [
        ("ВвестиЧисло", "ПоказатьВводЧисла", Input::Number),
        ("ВвестиСтроку", "ПоказатьВводСтроки", Input::Text),
        ("ВвестиДату", "ПоказатьВводДаты", Input::Date),
        ("ВвестиЗначение", "ПоказатьВводЗначения", Input::Value),
    ] {
        add(
            reg,
            modal,
            Arc::new(move |ex, args| modal_input(ex, args, modal, i)),
        );
        add(
            reg,
            shown,
            Arc::new(move |ex, args| shown_input(ex, args, shown, i)),
        );
    }
}
