use std::sync::Arc;

use bsl_vm::{
    Arg, CallError, CallResult, ErrorInfo, Exception, Execution, HostError, Registry, TypeImpl,
    Value,
};
use onec_client::{FormRun, ObjectChange};

use super::host_data;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Unanswered {
    #[default]
    Refuse,
    Default,
    Timeout,
    Wait,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answers {
    pub queue: Vec<String>,
    pub by_text: Vec<(String, String)>,
    pub unanswered: Unanswered,
    pub files: FileDialogs,
    pub profile: ClientProfile,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum FileDialogs {
    #[default]
    Unsupported,
    Refused,
    Chosen(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClientProfile {
    pub path_separator: String,
    pub file_extension: bool,
    pub crypto_extension: bool,
    pub crypto_provider: bool,
    pub machine: ClientMachine,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientMachine {
    pub platform_type: Option<String>,
    pub os_version: Option<String>,
    pub processor: Option<String>,
    pub ram_mb: Option<u64>,
    pub computer_name: Option<String>,
    pub network_adapters: Option<Vec<super::netinfo::NetworkAdapter>>,
}

impl ClientMachine {
    pub fn from_json(text: &str) -> Result<ClientMachine, String> {
        let m: ClientMachine =
            serde_json::from_str(text).map_err(|e| format!("the client machine profile: {e}"))?;
        if let Some(t) = &m.platform_type
            && bsl_stdlib::api::system_enum_value("PlatformType", t).is_none()
        {
            return Err(format!(
                "the client machine profile: {t} is not a value of ТипПлатформы"
            ));
        }
        Ok(m)
    }
}

impl Default for ClientProfile {
    fn default() -> ClientProfile {
        ClientProfile {
            path_separator: "\\".to_string(),
            file_extension: true,
            crypto_extension: true,
            crypto_provider: false,
            machine: ClientMachine::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Got {
    Answer { text: String, by: &'static str },
    Default,
    Timeout,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InFormAction {
    Command(String),
    Close(Option<onec_client::Value>),
    Choose(onec_client::Value),
}

#[derive(Debug, Clone, PartialEq)]
pub struct InFormStep {
    pub form: String,
    pub change: ObjectChange,
    pub action: InFormAction,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClientOptions {
    pub answers: Answers,
    pub in_form: Vec<(usize, InFormStep)>,
    pub selections: Vec<super::items::Selection>,
    pub idle: super::queue::IdleOptions,
    pub coverage: Coverage,
    pub observe: bool,
    pub start: StartMode,
    pub connection: String,
    pub documents: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StartMode {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Clone, Default)]
pub struct Coverage(pub Option<std::sync::Arc<bsl_vm::CoverageSink>>);

impl std::fmt::Debug for Coverage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "Coverage(sink)"
        } else {
            "Coverage(none)"
        })
    }
}

impl PartialEq for Coverage {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

pub(crate) struct Opened {
    pub(crate) run: FormRun,
    pub(crate) name: String,
    pub(crate) pending: Vec<(String, onec_client::Value)>,
    pub(crate) open: bool,
    pub(crate) closed: bool,
}

#[derive(Default)]
pub(crate) struct Ui {
    pub(crate) answers: Answers,
    pub(crate) taken: usize,
    pub(crate) forms: Vec<Opened>,
    pub(crate) in_form: Vec<InFormStep>,
    pub(crate) unsupported: Vec<String>,
    pub(crate) refused: Vec<String>,
    pub(crate) activated: Option<(usize, usize)>,
}

impl Ui {
    pub(crate) fn waits(&self, text: &str) -> bool {
        let folded = text.to_lowercase();
        self.answers.unanswered == Unanswered::Wait
            && self.answers.queue.get(self.taken).is_none()
            && !self
                .answers
                .by_text
                .iter()
                .any(|(k, _)| !k.is_empty() && folded.contains(&k.to_lowercase()))
    }

    pub(crate) fn answer(&mut self, text: &str) -> Option<Got> {
        let folded = text.to_lowercase();
        if let Some((_, a)) = self
            .answers
            .by_text
            .iter()
            .find(|(k, _)| !k.is_empty() && folded.contains(&k.to_lowercase()))
        {
            return Some(Got::Answer {
                text: a.clone(),
                by: "--answer-for",
            });
        }
        if let Some(a) = self.answers.queue.get(self.taken) {
            self.taken += 1;
            return Some(Got::Answer {
                text: a.clone(),
                by: "--answer",
            });
        }
        match self.answers.unanswered {
            Unanswered::Default => Some(Got::Default),
            Unanswered::Timeout => Some(Got::Timeout),
            Unanswered::Refuse | Unanswered::Wait => None,
        }
    }

    pub(crate) fn find(&self, name: &str) -> Option<usize> {
        if let Ok(n) = name.trim().parse::<usize>() {
            return (n >= 1 && self.forms.get(n - 1).is_some_and(|f| !f.closed)).then_some(n);
        }
        let want = bsl_prim::fold_name(name.trim());
        self.forms
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, f)| !f.closed)
            .find(|(_, f)| {
                let names = std::iter::once(f.name.as_str())
                    .chain(f.run.view().names.iter().map(String::as_str));
                names
                    .map(bsl_prim::fold_name)
                    .any(|n| n == want || n.ends_with(&format!(".{want}")))
            })
            .map(|(i, _)| i + 1)
    }
}

pub(crate) fn unsupported_of(texts: &[String], info: &ErrorInfo) -> Option<String> {
    let mut at = Some(info);
    while let Some(i) = at {
        let d = i.description.to_string_lossy();
        if let Some(t) = texts.iter().find(|t| d.contains(t.as_str())) {
            return Some(t.clone());
        }
        at = i.cause.as_deref();
    }
    None
}

fn unsupported_text(what: &str) -> String {
    format!("{what}: недоступно в клиенте без пользователя (yellowcode remote form)")
}

pub(crate) fn unsupported(ex: &mut Execution, what: &str) -> CallError {
    let text = unsupported_text(what);
    if let Some(d) = host_data(ex) {
        d.bridge.borrow_mut().ui.unsupported.push(text.clone());
    }
    CallError::Exc(ex.error(HostError::text(&text, &text)))
}

pub(crate) fn files_refused(ex: &Execution) -> HostError {
    let text = unsupported_text("работа с файлами клиента");
    if let Some(d) = ex
        .host_data_ref()
        .and_then(|d| d.downcast_ref::<super::HostData>())
    {
        d.bridge.borrow_mut().ui.unsupported.push(text.clone());
    }
    HostError::text(&text, &text)
}

const IMPOSSIBLE: &[&str] = &[
    "ПодключитьРасширениеРаботыСФайлами",
    "УстановитьРасширениеРаботыСФайлами",
    "РабочийКаталогДанныхПользователя",
    "НачатьПолучениеРабочегоКаталогаДанныхПользователя",
    "КаталогДокументов",
    "НачатьПолучениеКаталогаДокументов",
    "НачатьПолучениеКаталогаВременныхФайлов",
    "ПоместитьФайл",
    "ПоместитьФайлы",
    "НачатьПомещениеФайла",
    "НачатьПомещениеФайлов",
    "ПолучитьФайлы",
    "НачатьПолучениеФайлов",
    "НачатьКопированиеФайла",
    "НачатьПеремещениеФайла",
    "НачатьУдалениеФайлов",
    "НачатьСозданиеКаталога",
    "НачатьПоискФайлов",
    "ЗапуститьПриложение",
    "НачатьЗапускПриложения",
    "КомандаСистемы",
    "ПодключитьВнешнююКомпоненту",
    "НачатьПодключениеВнешнейКомпоненты",
    "УстановитьВнешнююКомпоненту",
    "НачатьУстановкуВнешнейКомпоненты",
    "ПолучитьCOMОбъект",
    "ОткрытьСправку",
    "ОткрытьСодержаниеСправки",
    "ОткрытьИндексСправки",
    "ЗавершитьРаботуСистемы",
    "ПрекратитьРаботуСистемы",
];

const IMPOSSIBLE_TYPES: &[&str] = &["COMОбъект"];

fn add(reg: &mut Registry, ru: &'static str, f: bsl_vm::GlobalFn) {
    let c = platform_catalog::catalog();
    let taken = reg
        .global_fn_names()
        .contains(&bsl_prim::fold_name(ru).to_string());
    if let (Some(m), false) = (c.find_global_method(ru), taken) {
        let en = m.info.name_en.clone();
        reg.global_fn(ru, &en, f);
    }
}

pub(crate) fn client_time_zone() -> String {
    zone_name(
        std::env::var("TZ").ok().as_deref(),
        jiff::tz::TimeZone::try_system().ok().as_ref(),
        system_zone_file().as_deref(),
        jiff::Timestamp::now(),
    )
}

fn system_zone_file() -> Option<String> {
    if !cfg!(unix) {
        return None;
    }
    let path = std::fs::canonicalize("/etc/localtime").ok()?;
    path.to_str().map(str::to_string)
}

fn zone_name(
    tz: Option<&str>,
    system: Option<&jiff::tz::TimeZone>,
    file: Option<&str>,
    now: jiff::Timestamp,
) -> String {
    let known = |name: &str| {
        let units: Vec<u16> = name.encode_utf16().collect();
        bsl_intl::tz::tzdb().zone(&units).is_ok()
    };
    if let Some(tz) = tz.map(|t| t.trim_start_matches(':')).filter(|t| known(t)) {
        return tz.to_string();
    }
    let Some(sys) = system else {
        return "UTC".to_string();
    };
    if let Some(name) = sys.iana_name().filter(|n| known(n)) {
        return name.to_string();
    }
    if let Some(name) = file
        .and_then(|f| f.split_once("/zoneinfo/"))
        .map(|(_, n)| n)
        .filter(|n| known(n))
    {
        return name.to_string();
    }
    let secs = sys.to_offset(now).seconds();
    let (sign, secs) = if secs < 0 { ('-', -secs) } else { ('+', secs) };
    format!("GMT{sign}{}:{:02}", secs / 3600, secs % 3600 / 60)
}

pub(super) fn register(reg: &mut Registry) {
    for name in IMPOSSIBLE {
        add(
            reg,
            name,
            Arc::new(move |ex, _args| Err(unsupported(ex, name))),
        );
    }
    let c = platform_catalog::catalog();
    for name in IMPOSSIBLE_TYPES {
        if let Some(t) = c.find_type(name) {
            reg.type_impl(
                t,
                TypeImpl {
                    ctor: Some(Arc::new(move |ex, _args: &mut [Arg]| {
                        Err(unsupported(ex, &format!("Новый {name}")))
                    })),
                },
            );
        }
    }
    add(
        reg,
        "ОбновитьИнтерфейс",
        Arc::new(|ex, _args| {
            if let Some(d) = host_data(ex) {
                d.interface_refreshed = true;
            }
            Ok(Value::Undefined)
        }),
    );
    add(
        reg,
        "ЗвуковойСигнал",
        Arc::new(|_ex, _args| Ok(Value::Undefined)),
    );
}

pub(crate) fn arg(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<Value> {
    match args.get(i) {
        Some(Arg::Omitted) | None => Ok(Value::Undefined),
        Some(a) => Ok(super::values::arg_value(ex, a)?),
    }
}

pub(crate) fn text(ex: &mut Execution, args: &[Arg], i: usize) -> CallResult<String> {
    let v = arg(ex, args, i)?;
    Ok(ex.present(&v)?.to_string_lossy())
}

pub(crate) fn needs_answer(ex: &mut Execution, text: &str) -> Exception {
    super::stop_with(ex, text, super::StopKind::NeedsAnswer)
}
