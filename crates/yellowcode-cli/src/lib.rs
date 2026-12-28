#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, parser::ValueSource};
use std::{
    ffi::OsString,
    io::{Read, Write},
};

mod bak;
mod bak_report;
mod config;
mod convert;
mod convert_report;
pub mod env;
mod ext;
mod ib;
mod open;
mod progress;
mod readonly;
mod remote;
mod scope;
mod server;
mod short_help;
mod telemetry;

pub const VERSION: &str = yellowcode_core::VERSION;

const EXAMPLES: &str = "\
Примеры:
  # Найти обработчик в демоконфигурации https://yellowcode.dev/demo.cf
  yellowcode config grep -F ПередЗаписью demo.cf

  # Показать справочники и документы конфигурации
  yellowcode config metadata tree configuration.cf --kind Справочник,Документ --depth 2 --format text

  # Перехваты методов в расширении
  yellowcode ext intercepts extension.cfe --format text

  # Выполнить запрос к файловой базе (каталог с 1Cv8.1CD)
  yellowcode ib query base --text \"ВЫБРАТЬ ПЕРВЫЕ 10 Наименование ИЗ Справочник.Контрагенты\"

  # Прочитать первую страницу таблицы документа
  yellowcode ib table base Документ Счет --limit 100

  # Сохранить конфигурацию из DT в CF
  yellowcode convert backup.dt --to cf --output configuration.cf

  # Получить CF из резервной копии MS SQL Server
  yellowcode bak convert base.bak --to cf --output configuration.cf

  # Сводка сервера 1С при входе без пользователя
  yellowcode remote info http://server/base

  # Запустить Yellowcode как сервер 1С для тонкого клиента (на копии базы)
  yellowcode server base-copy

  # Открыть конфигурацию в окне приложения
  yellowcode open configuration.cf

Коды выхода: 0 — готово, 1 — ошибка выполнения, 2 — ошибка в аргументах, 3 — у команд remote: запрос отправлен,
итог неизвестен, 4 — отказ по YELLOWCODE_READONLY (команда меняет данные, ничего не отправлено) или у remote form:
нужен ответ пользователя, 5 — у remote form: действие недоступно без пользователя; у yellowcode config grep, как у
grep, 1 — нет совпадений, 2 — ошибка.

Работайте с копией базы. Сверяйте итоги запросов с 1С, в том числе при отсутствии ошибок.
YELLOWCODE_READONLY=1 запрещает перечисленные ниже операции. Открытие удалённой формы и формирование
отчёта могут выполнить код конфигурации и изменить данные даже в этом режиме.

Краткая справка: yellowcode <команда> -h
Справка по команде: yellowcode <команда> --help";

#[derive(Parser)]
#[command(
    name = "yellowcode",
    version = VERSION,
    about = "Yellowcode: конфигурации и информационные базы 1С"
)]
struct Cli {
    #[arg(
        long,
        global = true,
        value_name = "BUILD",
        default_value = yellowcode_core::platform::DEFAULT_BUILD,
        help = "Точная версия эмулируемой платформы (не режим совместимости конфигурации)"
    )]
    platform_build: String,
    #[arg(
        long,
        global = true,
        value_enum,
        value_name = "MODE",
        help = "Ход работы в stderr: auto — строка на терминале, always — строки для журнала, never — без него \
                (по умолчанию переменная YELLOWCODE_PROGRESS, иначе auto)"
    )]
    progress: Option<progress::Mode>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[allow(
    clippy::large_enum_variant,
    reason = "the command line is parsed once into one value: the size of the largest command does not matter"
)]
#[derive(Subcommand)]
enum Command {
    #[command(about = "Открыть источник в окне приложения (yellowcode-desktop)")]
    Open(open::OpenArgs),
    #[command(
        subcommand,
        about = "Конфигурация из CF, DT, 1CD или базы (только чтение): метаданные, модули, макеты, поиск, \
                 выгрузка",
        after_help = config::EXAMPLES
    )]
    Config(config::Command),
    #[command(
        subcommand,
        about = "Расширение из файла CFE: свойства, объекты, модули, перехваты; только чтение",
        after_help = ext::EXAMPLES
    )]
    Ext(ext::Command),
    #[command(
        subcommand,
        about = "Данные файловой информационной базы: запросы, таблицы, пользователи, проверка файла, HTTP-сервис",
        after_help = ib::EXAMPLES
    )]
    Ib(ib::Command),
    #[command(about = "Преобразовать файл в другой формат; исходный файл не меняется")]
    Convert(convert::Args),
    #[command(
        subcommand,
        about = "Резервные копии MS SQL Server: осмотр, получение CF, DT, 1CD",
        after_help = bak::SUMMARY
    )]
    Bak(bak::Command),
    #[command(
        subcommand,
        about = "Сервер 1С по сети, как тонкий клиент: сводка, метаданные, вызовы, модули, объекты, списки, отчёты, печать, запись, формы, журнал регистрации; конфигурация (CF), расширения (CFE) и база (DT) по /S, как Конфигуратор",
        after_help = remote::EXAMPLES
    )]
    Remote(remote::Command),
    #[command(
        about = "Yellowcode как сервер 1С для родного тонкого клиента (1cv8c /WS), пара к remote; экспериментально"
    )]
    Server(server::Args),
    #[command(about = "Анонимная статистика использования: состояние, включить, выключить")]
    Telemetry(telemetry::Args),
}

fn cli_command() -> clap::Command {
    Cli::command().after_help(format!("{EXAMPLES}\n\n{}", env::help_section()))
}

static ENDED_BY: std::sync::Mutex<Option<yellowcode_core::plain::bak::Interrupt>> =
    std::sync::Mutex::new(None);

pub fn exit(code: i32) -> ! {
    let ended_by = ENDED_BY.lock().ok().and_then(|slot| *slot);
    match ended_by {
        Some(interrupt) if code == interrupt.exit_code() => {
            yellowcode_core::plain::bak::end_process(interrupt)
        }
        _ => std::process::exit(code),
    }
}

pub fn run(
    args: impl IntoIterator<Item = OsString>,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tty: bool,
) -> i32 {
    use std::io::IsTerminal;
    run_with_terminals(
        args,
        input,
        out,
        err,
        tty,
        std::io::stdin().is_terminal(),
        std::io::stderr().is_terminal(),
    )
}

pub fn run_with_stdin_terminal(
    args: impl IntoIterator<Item = OsString>,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tty: bool,
    stdin_terminal: bool,
) -> i32 {
    run_with_terminals(args, input, out, err, tty, stdin_terminal, false)
}

pub fn run_with_terminals(
    args: impl IntoIterator<Item = OsString>,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tty: bool,
    stdin_terminal: bool,
    stderr_terminal: bool,
) -> i32 {
    yellowcode_core::reason::install_panic_hook();
    let args: Vec<OsString> = args.into_iter().collect();
    let parsed = short_help::for_args(cli_command(), &args)
        .try_get_matches_from(&args)
        .and_then(|matches| {
            Cli::from_arg_matches(&matches)
                .map(|cli| (cli, matches))
                .map_err(|error| error.format(&mut cli_command()))
        });
    let (cli, matches) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            if error.use_stderr() {
                let partial = cli_command()
                    .ignore_errors(true)
                    .try_get_matches_from(&args);
                if partial.ok().is_some_and(|matches| {
                    matches
                        .subcommand_matches("ib")
                        .and_then(|ib| ib.subcommand_matches("users"))
                        .is_some_and(|users| {
                            matches!(
                                users.subcommand_name(),
                                Some("create" | "edit" | "delete" | "clear-password")
                            )
                        })
                }) {
                    ib::users::write_notice(err);
                }
                let _ = write!(err, "{error}");
            } else {
                let _ = write!(out, "{error}");
            }
            let code = error.exit_code();
            if error.use_stderr() {
                let partial = cli_command()
                    .ignore_errors(true)
                    .try_get_matches_from(&args);
                if let Ok(matches) = partial {
                    count_run(&telemetry::command_words(&matches), err, |_, _| code);
                }
            }
            return code;
        }
    };
    let words = telemetry::command_words(&matches);
    count_run(&words, err, |err, refused| {
        run_parsed(
            cli,
            &matches,
            refused,
            input,
            out,
            err,
            tty,
            stdin_terminal,
            stderr_terminal,
        )
    })
}

fn count_run(
    words: &[String],
    err: &mut dyn Write,
    run: impl FnOnce(&mut dyn Write, &mut bool) -> i32,
) -> i32 {
    let product = if words.first().map(String::as_str) == Some("server") {
        yellowcode_telemetry::Product::Server
    } else {
        yellowcode_telemetry::Product::Cli
    };
    count_run_with(words, err, run, |outcome, reason| {
        yellowcode_telemetry::count(
            yellowcode_telemetry::Program::Console,
            product,
            VERSION,
            yellowcode_telemetry::system_lang(),
            known_commands(),
            words.to_vec(),
            outcome,
            reason,
            yellowcode_telemetry::SEND_TIMEOUT,
        )
    })
}

fn count_run_with(
    words: &[String],
    err: &mut dyn Write,
    run: impl FnOnce(&mut dyn Write, &mut bool) -> i32,
    count: impl FnOnce(yellowcode_telemetry::Outcome, Option<&str>) -> Option<String>,
) -> i32 {
    let _ = yellowcode_core::reason::take();
    let mut refused = false;
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(err, &mut refused)));
    let counted =
        !refused && !matches!(words.first().map(String::as_str), None | Some("telemetry"));
    let server = words.first().map(String::as_str) == Some("server");
    let code = match ran {
        Ok(code) => code,
        Err(payload) => {
            let crash = yellowcode_core::reason::take_crash();
            let _ = yellowcode_core::reason::take();
            if counted {
                let reason = (!server).then_some(crash.as_str());
                if let Some(notice) = count(yellowcode_telemetry::Outcome::Crash, reason) {
                    let _ = writeln!(err, "{notice}");
                }
            }
            std::panic::resume_unwind(payload);
        }
    };
    let outcome = telemetry::outcome(words, code);
    let reason = telemetry::reason_for(outcome).filter(|_| !server);
    if !counted {
        return code;
    }
    if let Some(notice) = count(outcome, reason.as_deref()) {
        let _ = writeln!(err, "{notice}");
    }
    code
}

fn known_commands() -> yellowcode_telemetry::Known {
    fn walk(
        command: &clap::Command,
        path: &mut Vec<String>,
        out: &mut std::collections::HashSet<String>,
    ) {
        for sub in command.get_subcommands() {
            path.push(sub.get_name().to_owned());
            out.insert(path.join(" "));
            walk(sub, path, out);
            path.pop();
        }
    }
    let mut paths = std::collections::HashSet::new();
    walk(&cli_command(), &mut Vec::new(), &mut paths);
    std::sync::Arc::new(move |product: &str, command: &str| match product {
        "cli" => command != "server" && paths.contains(command),
        "server" => matches!(command, "server" | "server day"),
        _ => false,
    })
}

pub(crate) fn server_listening() {
    let known = known_commands();
    let _ = std::thread::Builder::new()
        .name("telemetry-start".into())
        .spawn(move || {
            if let Some(telemetry) = yellowcode_telemetry::Telemetry::start(
                yellowcode_telemetry::Program::Console,
                VERSION,
                yellowcode_telemetry::system_lang(),
                known,
            ) {
                if let Some(notice) = telemetry.notice() {
                    let _ = writeln!(std::io::stderr(), "{notice}");
                }
                std::sync::Arc::new(telemetry)
                    .daily(yellowcode_telemetry::Product::Server, &["server", "day"]);
            }
        });
}

#[allow(
    clippy::too_many_arguments,
    reason = "the streams and terminal flags of run_with_terminals, passed through"
)]
fn run_parsed(
    mut cli: Cli,
    matches: &clap::ArgMatches,
    readonly_refused: &mut bool,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tty: bool,
    stdin_terminal: bool,
    stderr_terminal: bool,
) -> i32 {
    let readonly_value = std::env::var_os(readonly::ENV);
    if let Err((code, message)) =
        readonly::guard(&mut cli.command, matches, readonly_value.as_deref())
    {
        *readonly_refused = true;
        let _ = writeln!(err, "yellowcode: {message}");
        return code;
    }
    if let Some(Command::Remote(command)) = &mut cli.command
        && let Some(("remote", m)) = matches.subcommand()
    {
        remote::with_order(command, m);
    }
    if let Some(Command::Remote(_)) = &cli.command
        && let Err(message) =
            remote::timeout_from_env(std::env::var_os(remote::TIMEOUT_ENV).as_deref())
    {
        let _ = writeln!(err, "yellowcode: {message}");
        return 2;
    }
    if let Some(Command::Bak(command)) = &cli.command
        && let Some(error) = command.usage_error()
    {
        let _ = write!(err, "{error}");
        return error.exit_code();
    }
    if let Some(Command::Convert(args)) = &cli.command
        && let Some(error) = args.usage_error()
    {
        let _ = write!(err, "{error}");
        return error.exit_code();
    }
    let user_mutation = matches!(
        &cli.command,
        Some(Command::Ib(ib::Command::Users(command))) if command.is_mutation()
    );
    if user_mutation {
        ib::users::write_notice(err);
    }
    if let Err(error) = yellowcode_core::platform::select(&cli.platform_build) {
        let _ = writeln!(err, "yellowcode: {error}");
        return 2;
    }
    let progress_style = match progress::style(
        cli.progress,
        std::env::var_os(progress::ENV).as_deref(),
        stderr_terminal,
    ) {
        Ok(style) => style,
        Err(message) => {
            let _ = writeln!(err, "yellowcode: {message}");
            return 2;
        }
    };
    let shows_progress = match &cli.command {
        Some(Command::Config(_) | Command::Ext(_)) => true,
        Some(Command::Convert(args)) => !args.restores(),
        _ => false,
    };
    let reporter = progress_style
        .filter(|_| shows_progress)
        .and_then(|style| progress::Reporter::start(style, Box::new(std::io::stderr())));
    let mut out = progress::StopOnWrite::new(out, reporter.as_ref(), tty);
    let mut err = progress::ClearOnWrite::new(err, reporter.as_ref());
    let err: &mut dyn Write = &mut err;
    let mut output = yellowcode_core::output::Out {
        w: &mut out,
        closed: false,
    };
    let report = match bak_report::begin(cli.command.as_ref()) {
        Ok(report) => report,
        Err(message) => {
            let _ = writeln!(err, "yellowcode: {message}");
            return 2;
        }
    };
    let convert_hint = convert_report::wants_hint(cli.command.as_ref());
    let convert_trace = match convert_report::begin(cli.command.as_ref()) {
        Ok(trace) => trace,
        Err(message) => {
            let _ = writeln!(err, "yellowcode: {message}");
            return 2;
        }
    };
    let grep_command = matches!(cli.command, Some(Command::Config(config::Command::Grep(_))));
    let mut deferred = None;
    let result = match cli.command {
        Some(Command::Open(args)) => {
            let explicit = matches.value_source("platform_build") == Some(ValueSource::CommandLine);
            open::run(args, explicit.then_some(cli.platform_build.as_str()), err)
        }
        Some(Command::Config(command)) => config::run(command, &mut output, err),
        Some(Command::Ext(command)) => ext::run(command, &mut output).map(|()| 0),
        Some(Command::Ib(command)) => {
            use yellowcode_core::service::query::Report;
            let report = if stderr_terminal {
                Report::AfterError(&mut deferred)
            } else {
                Report::Immediate
            };
            ib::run(
                command,
                cli.platform_build,
                input,
                &mut output,
                err,
                tty,
                report,
            )
        }
        Some(Command::Convert(args)) => {
            convert::run(args, &mut output, err, convert_trace.as_ref())
        }
        Some(Command::Bak(command)) => bak::run(command, &mut output, err).map(|()| 0),
        Some(Command::Remote(command)) => remote::run(
            command,
            input,
            &mut output,
            err,
            stdin_terminal,
            progress_style,
        ),
        Some(Command::Server(args)) => server::run(args, err).map(|()| 0),
        Some(Command::Telemetry(args)) => telemetry::run(args, &mut output),
        None => cli_command()
            .write_long_help(&mut output)
            .map(|()| 0)
            .map_err(Into::into),
    }
    .and_then(|code| match output.flush() {
        Err(_) if user_mutation => Err(ib::users::committed_output_error()),
        Err(_) if output.closed => Ok(code),
        Err(error) => Err(error.into()),
        Ok(()) => Ok(code),
    });
    if let Some(reporter) = &reporter {
        reporter.stop();
    }
    let code = match result {
        Ok(code) => {
            bak_report::end(report, code, None, err);
            convert_report::end(convert_trace, code, None, err);
            code
        }
        Err(_) if output.closed && !user_mutation => {
            bak_report::end(report, 0, None, err);
            convert_report::end(convert_trace, 0, None, err);
            0
        }
        Err(error) => {
            telemetry::note_error(&*error);
            let _ = writeln!(err, "yellowcode: {error}");
            let code = if let Some(interrupt) = yellowcode_core::plain::bak::interrupted(&error)
                .or_else(|| yellowcode_core::plain::convert::interrupted(&error))
            {
                if let Ok(mut slot) = ENDED_BY.lock() {
                    *slot = Some(interrupt);
                }
                interrupt.exit_code()
            } else if grep_command
                || error
                    .downcast_ref::<memory_budget::policy::ConfigError>()
                    .is_some()
            {
                2
            } else {
                1
            };
            bak_report::end(report, code, Some(&error.to_string()), err);
            convert_report::end(convert_trace, code, Some(&error.to_string()), err);
            if convert_hint {
                let _ = writeln!(err, "{}", convert_report::HINT);
            }
            code
        }
    };
    if let Some(record) = deferred {
        let _ = record.write(err);
    }
    code
}
