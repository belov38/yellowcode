use clap::Command;
use std::ffi::OsString;

const MODULE_HELP: &str =
    "  yellowcode config module show demo.cf Catalog.Товары.ObjectModule --procedure ПередЗаписью";

const TABLE_HELP: &str = "--limit N              Число строк на странице\n\
             --cursor               Курсор следующей страницы\n\
             --list-indexes         Доступные индексы и их поля\n\n  \
             yellowcode ib table base-copy Справочник Товары --limit 10 --format json";

pub(super) fn for_args(command: Command, args: &[OsString]) -> Command {
    for arg in args.iter().skip(1) {
        if arg == "-h" {
            return attach(command, "yellowcode");
        }
        if arg == "--" || arg == "--help" {
            break;
        }
    }
    command
}

fn attach(command: Command, path: &str) -> Command {
    let about = match path {
        "yellowcode config" => "Метаданные, модули, макеты и поиск по CF, DT и 1CD",
        "yellowcode config grep" => "Поиск по модулям, запросам СКД и именам объектов",
        "yellowcode server" => {
            "Экспериментальный сервер для тонкого клиента 1С, HTTP- и веб-сервисов"
        }
        "yellowcode remote" => "Подключение к серверу 1С",
        "yellowcode remote create" => "Создать объект или запись регистра через форму",
        "yellowcode remote write" => "Изменить объект или запись регистра через форму",
        "yellowcode remote form" => {
            "Открыть удалённую форму, посмотреть реквизиты, команды и методы"
        }
        "yellowcode remote report" => "Открыть форму отчёта или объекта и получить результат",
        "yellowcode remote print" => "Получить табличные документы из формы",
        "yellowcode remote extensions" => "Показать расширения базы на сервере 1С",
        _ => "",
    };
    let command = if about.is_empty() {
        command
    } else {
        command.about(about)
    };
    let detail = match path {
        "yellowcode" => {
            "Скачайте https://yellowcode.dev/demo.cf и выполните в папке с файлом\n  yellowcode config grep -F ПередЗаписью demo.cf"
        }
        "yellowcode config" => {
            "  yellowcode config grep -F ПередЗаписью demo.cf\nКод 1 — совпадений нет, 2 — ошибка."
        }
        "yellowcode config grep" => {
            "-F                     Искать подстроку вместо регулярного выражения\n\
             -C N                   Показать N строк вокруг совпадения\n\
             --in code,queries,names   Где искать, по умолчанию code\n\n  \
             yellowcode config grep -F ПередЗаписью demo.cf\n\
             Код 1 — совпадений нет, 2 — ошибка."
        }
        "yellowcode config module" | "yellowcode config module show" => MODULE_HELP,
        "yellowcode config template" => "  yellowcode config template list configuration.cf",
        "yellowcode config rights" => {
            "--readonly-only        В сводке только роли только на чтение\n\
             --admin-only           В сводке только роли с правами администратора\n\
             --object ОБЪЕКТ        Какие роли дают права на объект\n\n  \
             yellowcode config rights configuration.cf"
        }
        "yellowcode convert" => {
            "--to                   Формат результата (cf, dt, 1cd, xml, epf, erf, edt, cfe)\n\
             --output               Новый файл или каталог\n\
             --base-project         Имя основной конфигурации в EDT для расширения из XML\n\n  \
             yellowcode convert backup.dt --to cf --output result.cf"
        }
        "yellowcode ib" => {
            "  yellowcode ib query base-copy --text \"ВЫБРАТЬ 1 КАК Ответ\" --format json\n\
             Работайте с копией базы. Команды управления пользователями могут менять данные."
        }
        "yellowcode ib query" => {
            "BASE                    Каталог с 1Cv8.1CD или сам файл\n\
             --file                  Файл с текстом запроса в UTF-8\n\
             --param Имя=Значение    Параметр запроса\n\
             --format table|json|csv   Формат результата\n\n  \
             yellowcode ib query base-copy --text \"ВЫБРАТЬ 1 КАК Ответ\" --format json\n\
             Сверяйте с 1С итоги и остатки. Возможны расхождения без сообщения об ошибке."
        }
        "yellowcode ib table" => TABLE_HELP,
        "yellowcode ib serve" => {
            "  yellowcode ib serve base-copy --listen 127.0.0.1:8080\n\
             Сервис не видит изменений базы после запуска. Работайте с неизменной копией.\n\
             Сверяйте результаты /query с 1С. Возможны расхождения без сообщения об ошибке."
        }
        "yellowcode server" => {
            "  yellowcode server base-copy\n\
             --no-restore-modules   Пропустить восстановление модулей без исходного текста\n\
             Сервер открывает базу монопольно на запись. Работайте только с копией.\n\
             Поддержка форм и расширений частичная. Проверяйте сообщения при запуске."
        }
        "yellowcode remote" | "yellowcode remote form" | "yellowcode remote report" => {
            "Открытие формы и формирование отчёта могут вызвать код конфигурации\n\
             и изменить данные даже при YELLOWCODE_READONLY=1."
        }
        "yellowcode remote call" | "yellowcode remote create" | "yellowcode remote write" => {
            "Команда может изменить данные на сервере. При коде выхода 3 результат неизвестен.\n\
             Проверьте результат перед повторным вызовом."
        }
        "yellowcode ib users create"
        | "yellowcode ib users edit"
        | "yellowcode ib users delete"
        | "yellowcode ib users clear-password" => {
            "Прямая запись в файл базы. Закройте базу в 1С и сделайте резервную копию."
        }
        "yellowcode bak convert" => {
            "  yellowcode bak convert base.bak --to cf --output base.cf --strict\n\
             Без --server файл читается напрямую. С --server создаётся временная база на SQL Server.\n\
             При прямом чтении --strict требует проверки CF. Для DT и 1CD проверка обязательна."
        }
        "yellowcode open" => {
            "  yellowcode open demo.cf\nНужен пакет с приложением — https://yellowcode.dev/start/install/"
        }
        _ => "",
    };
    let mut summary = String::new();
    let command = command.mut_subcommands(|sub| {
        let name = format!("{path} {}", sub.get_name());
        attach(sub, &name)
    });
    for sub in command.get_subcommands().filter(|sub| !sub.is_hide_set()) {
        let about = sub.get_about().cloned().unwrap_or_default();
        summary.push_str(&format!("  {:12} {about}\n", sub.get_name()));
    }
    if !summary.is_empty() {
        summary.push('\n');
    }
    summary.push_str(detail);
    if detail.is_empty()
        && let Some(full) = command.get_after_help()
    {
        if let Some(example) = full.to_string().lines().map(str::trim).find(|line| {
            line.strip_prefix(path)
                .is_some_and(|rest| rest.starts_with(' '))
                && line.chars().count() <= 100
                && !line.ends_with('\\')
        }) {
            summary.push_str("  ");
            summary.push_str(example);
        }
    }
    if !summary.is_empty() && !summary.ends_with('\n') {
        summary.push_str("\n\n");
    }
    summary.push_str(&format!("Все параметры и примеры — {path} --help"));
    command
        .after_help(summary)
        .help_template("{about-with-newline}\n{usage}{after-help}")
}
