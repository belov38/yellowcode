use std::{io::Write, path::PathBuf};
use yellowcode_core::plain::metadata::{self, Format};

pub(crate) const EXAMPLES: &str = "\
Примеры:
  # Свойства расширения
  yellowcode ext info extension.cfe --format text

  # Объекты верхнего уровня расширения
  yellowcode ext objects extension.cfe

  # Модули расширения, затем текст одного модуля
  yellowcode ext modules extension.cfe
  yellowcode ext modules extension.cfe --entry-id <entryId> --module ObjectModule

  # Перехваты методов
  yellowcode ext intercepts extension.cfe --format text

Справка по команде: yellowcode ext <команда> --help";

const INFO_EXAMPLES: &str = "\
Примеры:
  # Свойства расширения текстом
  yellowcode ext info extension.cfe --format text

  # То же в JSON
  yellowcode ext info extension.cfe";

const OBJECTS_EXAMPLES: &str = "\
Ссылки выводятся в исходном порядке, включая дубликаты. Без дочерних объектов, форм и модулей. Это не полная проверка CFE.

Примеры:
  # Собственные и заимствованные объекты текстом
  yellowcode ext objects extension.cfe --format text

  # В JSON
  yellowcode ext objects extension.cfe > objects.json";

const MODULES_EXAMPLES: &str = "\
Примеры:
  # Модули расширения: entryId объекта и moduleKind каждого модуля
  yellowcode ext modules extension.cfe --format text

  # Исходный текст одного модуля
  yellowcode ext modules extension.cfe --entry-id <entryId> --module ObjectModule > ObjectModule.bsl";

const INTERCEPTS_EXAMPLES: &str = "\
Примеры:
  # Перехваты методов текстом
  yellowcode ext intercepts extension.cfe --format text

  # В JSON
  yellowcode ext intercepts extension.cfe > intercepts.json";

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    #[command(about = "Свойства расширения из файла CFE (только чтение)", after_help = INFO_EXAMPLES)]
    Info {
        #[arg(help = "Файл расширения CFE")]
        source: PathBuf,
        #[arg(long, value_enum, default_value = "json", help = "Формат вывода")]
        format: Format,
    },
    #[command(
        about = "Объекты верхнего уровня расширения CFE (только чтение)",
        after_help = OBJECTS_EXAMPLES
    )]
    Objects {
        #[arg(help = "Файл расширения CFE")]
        source: PathBuf,
        #[arg(long, value_enum, default_value = "json", help = "Формат вывода")]
        format: Format,
    },
    #[command(about = "Модули объектов расширения CFE (только чтение)", after_help = MODULES_EXAMPLES)]
    Modules {
        #[arg(help = "Файл расширения CFE")]
        source: PathBuf,
        #[arg(long, value_enum, default_value = "json", help = "Формат списка")]
        format: Format,
        #[arg(
            long,
            requires = "module",
            conflicts_with = "format",
            value_parser = metadata::parse_entry_id,
            help = "UUID записи объекта из поля entryId списка"
        )]
        entry_id: Option<String>,
        #[arg(
            long,
            requires = "entry_id",
            value_name = "KIND",
            help = "Вид модуля из поля moduleKind списка. Выводит исходные байты BSL"
        )]
        module: Option<String>,
    },
    #[command(
        about = "Перехваты методов в модулях расширения CFE (только чтение)",
        after_help = INTERCEPTS_EXAMPLES
    )]
    Intercepts {
        #[arg(help = "Файл расширения CFE")]
        source: PathBuf,
        #[arg(long, value_enum, default_value = "json", help = "Формат списка")]
        format: Format,
    },
}

impl From<Command> for metadata::Command {
    fn from(c: Command) -> metadata::Command {
        match c {
            Command::Info { source, format } => metadata::Command::ExtensionInfo { source, format },
            Command::Objects { source, format } => {
                metadata::Command::ExtensionObjects { source, format }
            }
            Command::Modules {
                source,
                format,
                entry_id,
                module,
            } => metadata::Command::ExtensionModules {
                source,
                format,
                selection: entry_id.zip(module),
            },
            Command::Intercepts { source, format } => {
                metadata::Command::ExtensionIntercepts { source, format }
            }
        }
    }
}

pub(crate) fn run(command: Command, out: &mut dyn Write) -> yellowcode_core::Result<()> {
    metadata::run_with_memory_limit(command.into(), None, out)
}
