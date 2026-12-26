use std::{io::Write, path::PathBuf};
use yellowcode_core::plain::metadata::Format;
use yellowcode_core::plain::rights::{self, Mode, RightsArgs};

const AFTER_HELP: &str = "\
Без имени роли и без `--object` выводит сводку по всем ролям конфигурации (классы: admin, write, readonly, empty).
С именем роли (`Роль.Имя` или `Имя`) показывает флаги роли, шаблоны ограничений (RLS) и права по объектам.
С `--object` показывает все роли, выдающие права на указанный объект (`Документ.Счет`, `Configuration` и т. д.).

Примеры:
  # Аудит всех ролей конфигурации
  yellowcode config rights configuration.cf

  # Только роли с правами администратора (в JSON)
  yellowcode config rights configuration.cf --admin-only --format json

  # Только роли только на чтение
  yellowcode config rights configuration.cf --readonly-only

  # Права одной роли по документам и справочникам
  yellowcode config rights configuration.cf Роль.ПолныеПрава --kind Документ,Справочник

  # Какие роли дают доступ к объекту
  yellowcode config rights configuration.cf --object Документ.Счет";

#[derive(clap::Args)]
#[command(after_help = AFTER_HELP)]
pub(crate) struct Args {
    #[arg(help = "Конфигурация: CF, DT, файл 1Cv8.1CD или каталог базы")]
    source: PathBuf,
    #[arg(
        value_name = "РОЛЬ",
        conflicts_with_all = ["object", "readonly_only", "admin_only"],
        help = "Имя роли (`Роль.Имя` или `Имя`) для подробного просмотра"
    )]
    role: Option<String>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = super::DT_MEMORY_LIMIT_HELP
    )]
    memory_limit: Option<String>,
    #[arg(
        long,
        value_name = "ОБЪЕКТ",
        conflicts_with_all = ["role", "readonly_only", "admin_only", "kind", "rls"],
        help = "Обратный поиск: показать роли, выдающие права на объект (например Документ.Счет или Configuration)"
    )]
    object: Option<String>,
    #[arg(
        long,
        conflicts_with_all = ["role", "object", "admin_only", "kind", "rls"],
        help = "В сводке оставить только роли класса readonly"
    )]
    readonly_only: bool,
    #[arg(
        long,
        conflicts_with_all = ["role", "object", "readonly_only", "kind", "rls"],
        help = "В сводке оставить только роли класса admin"
    )]
    admin_only: bool,
    #[arg(
        long,
        value_name = "ВИДЫ",
        requires = "role",
        conflicts_with_all = ["object", "readonly_only", "admin_only"],
        help = "Только объекты этих видов через запятую, например Справочник,Документ"
    )]
    kind: Option<String>,
    #[arg(
        long,
        requires = "role",
        conflicts_with_all = ["object", "readonly_only", "admin_only"],
        help = "Показать раздел шаблонов ограничений (RLS) роли"
    )]
    rls: bool,
    #[arg(long, value_enum, default_value = "text", help = "Формат вывода")]
    format: Format,
}

pub(crate) fn run(args: Args, out: &mut dyn Write) -> yellowcode_core::Result<()> {
    let mode = if let Some(object) = args.object {
        Mode::Object { object }
    } else if let Some(role) = args.role {
        Mode::Role {
            role,
            kind: args.kind,
            rls: args.rls,
        }
    } else {
        Mode::Summary {
            readonly_only: args.readonly_only,
            admin_only: args.admin_only,
        }
    };
    let rights_args = RightsArgs {
        source: args.source,
        mode,
        format: args.format,
    };
    rights::run_with_memory_limit(rights_args, args.memory_limit, out)
}
