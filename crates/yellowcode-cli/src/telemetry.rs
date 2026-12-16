use std::io::Write;
use yellowcode_core::reason;
use yellowcode_telemetry::{Off, Outcome};

#[derive(clap::Args)]
#[command(after_help = "\
Выпуски Yellowcode раз в день отправляют анонимную статистику: случайный идентификатор установки (создаётся при первом
запуске, не связан с компьютером и пользователем), версию, способ установки (npm, PyPI, deb и т. п.), ОС, процессор, язык
системы и счётчики по дням: имя команды (например, «config metadata tree», без аргументов), исход (ok, error, usage,
refused, interrupted, crash), для ошибок — код причины из нашего кода (например, query.later.full_join) или место
падения в нашем исходном коде (файл и строка), и число запусков. Пути, имена файлов, баз и объектов, тексты модулей и
запросов, тексты ошибок, имена компьютеров и пользователей не отправляются. Окно считает только запуски,
yellowcode server — дни работы.

Статистика выключается командой yellowcode telemetry off, переменной YELLOWCODE_TELEMETRY=off или DO_NOT_TRACK=1;
в CI (переменные CI, GITHUB_ACTIONS и подобные) она не отправляется. Сборки не из выпуска её не отправляют никогда.

Примеры:
  # Включена ли статистика и почему
  yellowcode telemetry

  # Выключить для всех продуктов Yellowcode этого пользователя
  yellowcode telemetry off")]
pub(crate) struct Args {
    #[arg(
        value_enum,
        help = "status — состояние (по умолчанию), on — включить, off — выключить"
    )]
    action: Option<Action>,
}

#[derive(clap::ValueEnum, Clone, Copy, PartialEq, Eq)]
enum Action {
    Status,
    On,
    Off,
}

pub(crate) fn run(args: Args, out: &mut dyn Write) -> yellowcode_core::Result<i32> {
    let dir = yellowcode_telemetry::dir();
    match args.action.unwrap_or(Action::Status) {
        Action::Status => {
            let var = |name: &str| std::env::var_os(name);
            let state =
                yellowcode_telemetry::state(yellowcode_telemetry::URL, dir.as_deref(), &var);
            match state {
                Ok(()) => writeln!(out, "Статистика: включена")?,
                Err(off) => writeln!(out, "Статистика: выключена — {}", reason(&off))?,
            }
            if let Some(dir) = &dir {
                writeln!(out, "Каталог: {}", dir.display())?;
                if let Some(id) = yellowcode_telemetry::stored_id(dir) {
                    writeln!(out, "Идентификатор установки: {id}")?;
                }
            }
            writeln!(out, "Что отправляется: {}", yellowcode_telemetry::PAGE)?;
        }
        action => {
            let dir = dir.ok_or_else(|| {
                std::io::Error::other("нет каталога настроек пользователя (HOME, APPDATA)")
            })?;
            let on = action == Action::On;
            yellowcode_telemetry::set_enabled(&dir, on)?;
            writeln!(
                out,
                "Статистика {}",
                if on {
                    "включена"
                } else {
                    "выключена; неотправленные счётчики удалены"
                }
            )?;
        }
    }
    Ok(0)
}

fn reason(off: &Off) -> String {
    match off {
        Off::NotBuilt => "эта сборка не из выпуска и не отправляет статистику".to_owned(),
        Off::Env(name) => format!("задана переменная {name}"),
        Off::User => "выключена командой yellowcode telemetry off".to_owned(),
        Off::NoDir => "нет каталога настроек пользователя (HOME, APPDATA)".to_owned(),
    }
}

pub(crate) fn command_words(matches: &clap::ArgMatches) -> Vec<String> {
    let mut words = Vec::new();
    let mut m = matches;
    while let Some((name, sub)) = m.subcommand() {
        words.push(name.to_owned());
        m = sub;
    }
    words
}

pub(crate) fn outcome(words: &[String], code: i32) -> Outcome {
    let grep = words.first().map(String::as_str) == Some("config")
        && words.get(1).map(String::as_str) == Some("grep");
    match code {
        0 => Outcome::Ok,
        1 if grep => Outcome::Ok,
        2 => Outcome::Usage,
        4 | 5 => Outcome::Refused,
        129 | 130 | 143 => Outcome::Interrupted,
        _ => Outcome::Error,
    }
}

pub(crate) fn reason_for(outcome: Outcome) -> Option<String> {
    let noted = reason::take();
    match outcome {
        Outcome::Error | Outcome::Refused => Some(noted.map_or_else(
            || reason::UNCLASSIFIED_NONE.to_owned(),
            |r| r.as_str().to_owned(),
        )),
        _ => None,
    }
}

pub(crate) fn note_error(error: &(dyn std::error::Error + 'static)) {
    if let Some(found) = reason::classify(error) {
        reason::note(found);
    }
}
