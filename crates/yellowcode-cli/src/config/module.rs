use std::{io::Write, path::PathBuf};
use yellowcode_core::plain::metadata::Format;
use yellowcode_core::plain::module::{self, Selection, parse_lines};

use crate::scope::ScopeFlags;

macro_rules! examples {
    () => {
        "\
Примеры:
  # Модули справочников подсистемы «Пользователи»
  yellowcode config module list configuration.cf --kind Справочник --subsystem СтандартныеПодсистемы.Пользователи

  # Модуль объекта справочника
  yellowcode config module show configuration.cf Справочник.Пользователи.МодульОбъекта

  # Одна процедура с номерами строк
  yellowcode config module show configuration.cf Справочник.Пользователи.МодульОбъекта --procedure ПередЗаписью -n

  # Строки 100–160 модуля формы
  yellowcode config module show configuration.cf Справочник.Пользователи.Форма.ФормаЭлемента.МодульФормы --lines 100:160

  # Процедуры и функции общего модуля
  yellowcode config module outline configuration.cf ОбщийМодуль.Пользователи"
    };
}

pub(crate) const EXAMPLES: &str = examples!();

macro_rules! list_examples {
    () => {
        "\
Примеры:
  # Модули справочников подсистемы «Пользователи»
  yellowcode config module list configuration.cf --kind Справочник --subsystem СтандартныеПодсистемы.Пользователи

  # Все модули одного объекта: модули объекта, менеджера и форм
  yellowcode config module list configuration.cf --path Документ.Счет

  # Все модули в JSON
  yellowcode config module list base --format json > modules.json"
    };
}

const SHOW_EXAMPLES: &str = "\
Примеры:
  # Модуль объекта справочника
  yellowcode config module show configuration.cf Справочник.Пользователи.МодульОбъекта

  # Одна процедура с номерами строк
  yellowcode config module show configuration.cf Справочник.Пользователи.МодульОбъекта --procedure ПередЗаписью -n

  # Строки 100–160 модуля формы
  yellowcode config module show configuration.cf Справочник.Пользователи.Форма.ФормаЭлемента.МодульФормы --lines 100:160

  # Общий модуль целиком
  yellowcode config module show backup.dt ОбщийМодуль.Пользователи > Пользователи.bsl

  # Модуль, поставленный без исходного текста, восстановленным из образа, со статусом сверки из отчёта
  yellowcode config module show backup.dt ОбщийМодуль.Пользователи.Модуль --restore --roundtrip-report report.json";

const OUTLINE_EXAMPLES: &str = "\
Примеры:
  # Процедуры и функции общего модуля
  yellowcode config module outline configuration.cf ОбщийМодуль.Пользователи

  # То же в JSON
  yellowcode config module outline configuration.cf ОбщийМодуль.Пользователи --format json

  # Затем текст одной из них
  yellowcode config module show configuration.cf ОбщийМодуль.Пользователи --procedure ТекущийПользователь";

const SOURCE_HELP: &str = "Конфигурация: CF, DT, файл 1Cv8.1CD или каталог базы";
const MEMORY_LIMIT_HELP: &str = super::DT_MEMORY_LIMIT_HELP;
const FORMAT_HELP: &str = "Формат вывода";
const RESTORE_HELP: &str = "Модуль, поставленный без исходного текста, показать восстановленным из скомпилированного образа: \
первая строка — `// Восстановлено из образа yellowcode; сверка: <статус>` (вне нумерации строк), в JSON — `restored` и \
`roundtrip`. Статус: `equal`, `differ`, `empty`, `refused` по отчёту сверки, `empty` для образа без кода, иначе `unknown`. \
Образ, из которого текст не восстанавливается, — ошибка, код 1. Модуль с текстом показывается как обычно";
pub(crate) const REPORT_HELP: &str = "Отчёт круговой сверки (JSON): статус берётся по пути модуля, sha256 образа и \
восстановленного текста; запись другого образа, модуля или текста не применяется; вместе с --restore";

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    #[command(
        about = "Список модулей конфигурации, по одному пути на строку",
        after_help = concat!(
            "Путь из списка принимают `yellowcode config module show` и `yellowcode config module outline`. Модули объектов внешних источников \
данных не перечисляются и по путям модулей не адресуются. Модули, поставленные без исходного текста (в конфигурации только \
скомпилированный образ), идут после модулей с текстом; в строке после пути — табуляция и `no source text`, в JSON — `text: false` \
и `lines: null`; `show` печатает их только с `--restore` (текст, восстановленный из образа), `outline` не печатает, \
`yellowcode config export` пишет их образ. Модуль обычной формы \
перечисляется как модуль управляемой.\n\n",
            list_examples!()
        )
    )]
    List {
        #[arg(help = SOURCE_HELP)]
        source: PathBuf,
        #[arg(long, allow_hyphen_values = true, help = MEMORY_LIMIT_HELP)]
        memory_limit: Option<String>,
        #[command(flatten)]
        scope: ScopeFlags,
        #[arg(long, value_enum, default_value = "text", help = FORMAT_HELP)]
        format: Format,
    },
    #[command(
        about = "Текст модуля, целиком, по строкам или одна процедура",
        after_help = SHOW_EXAMPLES
    )]
    Show {
        #[arg(help = SOURCE_HELP)]
        source: PathBuf,
        #[arg(long, allow_hyphen_values = true, help = MEMORY_LIMIT_HELP)]
        memory_limit: Option<String>,
        #[arg(
            help = "Путь модуля из `yellowcode config module list` (для --restore нужен полный путь с видом модуля) или объект с единственным модулем, например Справочник.Пользователи.МодульОбъекта"
        )]
        module: String,
        #[arg(
            long,
            value_name = "A:B",
            value_parser = parse_lines,
            conflicts_with = "procedure",
            help = "Только строки с A по B (с единицы); `A:` — до конца модуля"
        )]
        lines: Option<Selection>,
        #[arg(
            long,
            value_name = "ИМЯ",
            help = "Только процедура или функция с этим именем, с комментариями и директивами над ней"
        )]
        procedure: Option<String>,
        #[arg(
            short = 'n',
            long = "line-numbers",
            help = "Начинать каждую строку с её номера в модуле"
        )]
        numbers: bool,
        #[arg(long, value_enum, default_value = "text", help = FORMAT_HELP)]
        format: Format,
        #[arg(long, help = RESTORE_HELP)]
        restore: bool,
        #[arg(
            long,
            value_name = "FILE",
            requires = "restore",
            help = REPORT_HELP
        )]
        roundtrip_report: Option<PathBuf>,
    },
    #[command(
        about = "Процедуры и функции модуля с номерами строк",
        after_help = OUTLINE_EXAMPLES
    )]
    Outline {
        #[arg(help = SOURCE_HELP)]
        source: PathBuf,
        #[arg(long, allow_hyphen_values = true, help = MEMORY_LIMIT_HELP)]
        memory_limit: Option<String>,
        #[arg(
            help = "Путь модуля из `yellowcode config module list` или объект с единственным модулем, например ОбщийМодуль.Пользователи"
        )]
        module: String,
        #[arg(long, value_enum, default_value = "text", help = FORMAT_HELP)]
        format: Format,
    },
}

fn split(command: Command) -> (module::Command, Option<String>) {
    match command {
        Command::List {
            source,
            memory_limit,
            scope,
            format,
        } => (
            module::Command::List {
                source,
                scope: scope.into(),
                format,
            },
            memory_limit,
        ),
        Command::Show {
            source,
            memory_limit,
            module,
            lines,
            procedure,
            numbers,
            format,
            restore,
            roundtrip_report,
        } => {
            let selection = match (lines, procedure) {
                (Some(lines), _) => lines,
                (None, Some(name)) => Selection::Procedure(name),
                (None, None) => Selection::Whole,
            };
            (
                module::Command::Show {
                    source,
                    module,
                    selection,
                    numbers,
                    format,
                    restore,
                    roundtrip_report,
                },
                memory_limit,
            )
        }
        Command::Outline {
            source,
            memory_limit,
            module,
            format,
        } => (
            module::Command::Outline {
                source,
                module,
                format,
            },
            memory_limit,
        ),
    }
}

pub(crate) fn run(command: Command, out: &mut dyn Write) -> yellowcode_core::Result<()> {
    let (command, limit) = split(command);
    module::run_with_memory_limit(command, limit, out)
}
