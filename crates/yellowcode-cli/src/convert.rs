use clap::ValueEnum;
use std::{io::Write, path::PathBuf};
use yellowcode_core::plain::convert::{self, Format, Layout, Request};

#[derive(clap::Args)]
#[command(after_help = "\
Поддерживаемые преобразования: EPF/ERF -> XML, XML -> EPF/ERF, XML расширения -> CFE, проект EDT -> XML, XML -> проект EDT, DT -> CF, 1CD -> CF, 1CD -> DT, DT -> 1CD.

Результат — новый файл либо новый каталог XML: существующие файлы и каталоги не заменяются. Для DT -> 1CD каталог новой базы \
создайте заранее. Для EPF/ERF -> XML укажите путь к ещё не существующему каталогу. Сборка XML не требует исходного бинарника или 1С; \
вид EPF/ERF должен соответствовать корню XML.

Память (--memory-limit, для DT -> CF, DT -> 1CD и EPF/ERF <-> XML): загрузка DT в 1CD открывает получившуюся базу для проверки \
под тем же бюджетом, и проверочному открытию базам уровня УНФ нужно около 1792 МиБ, уровня ERP около 3 ГиБ. Это нижняя \
граница, а не память всей загрузки. Если памяти не хватает, команда отказывает с MEMORY_LIMIT: поднимите --memory-limit.

CF из DT и 1CD: если конфигурацию обновляли динамически и база хранит остатки обновления, CF содержит обновлённую \
конфигурацию базы данных, как выгрузка Конфигуратора (строка об этом — в stderr, числа — в dynamicUpdate ответа); с --raw — \
как конфигурация хранится в базе.

Проект 1C:EDT (каталог с DT-INF/PROJECT.PMF) переводится в выгрузку XML конфигуратора 2.21: описания объектов, \
модули, предопределённые данные, права, расписания, командный интерфейс, начальная страница, пакеты XDTO, формы, \
макеты, справка и общие картинки. Формы с картинками, табличными документами или условным оформлением в отдельных \
файлах пока не переводятся: проект с ними отклоняется с именем файла. Проект внешних обработок EDT переводится в \
выгрузку каждой обработки (<имя>.xml и каталог <имя>); обычные формы и внешние отчёты пока отклоняются.

Выгрузка XML конфигуратора (--to edt) записывается проектом 1C:EDT, как его делает импорт EDT: описания объектов с \
вложенными формами и макетами, содержимое, картинки и модули форм, настройки динамических списков, начальная \
страница, предопределённые данные, состав планов обмена, модули, права, расписания, командные интерфейсы, пакеты \
XDTO, справка, макеты и картинки; имя проекта — имя каталога --output. Выгрузка внешних обработок (<имя>.xml и \
каталог <имя>) записывается проектом внешних объектов, выгрузка расширения — проектом расширения с \
--base-project. Схемы бизнес-процессов, стили, агрегаты регистров, интерфейс клиентского приложения, расширяемые \
формы, внешние отчёты и обычные формы пока не записываются: выгрузка с ними отклоняется с именем файла.

Примеры:
  # Выгрузить внешнюю обработку или отчёт вместе с формами и макетами
  yellowcode convert processing.epf --to xml --output new-xml

  # Собрать внешнюю обработку или отчёт из XML
  yellowcode convert new-xml/Processing.xml --to epf --output new-processing.epf
  yellowcode convert Report.xml --to erf --output new-report.erf

  # Собрать расширение конфигурации из XML в CFE
  yellowcode convert ext-xml --to cfe --output extension.cfe

  # Перевести проект EDT в выгрузку XML конфигуратора
  yellowcode convert edt-project --to xml --output new-xml

  # Записать выгрузку XML конфигуратора проектом EDT
  yellowcode convert xml-dump --to edt --output edt-project

  # Сохранить конфигурацию из DT в CF
  yellowcode convert backup.dt --to cf --output configuration.cf

  # Сохранить конфигурацию из DT как она хранится, с остатками динамического обновления
  yellowcode convert backup.dt --to cf --output stored.cf --raw

  # Сохранить конфигурацию файловой базы в CF
  yellowcode convert base --to cf --output configuration.cf

  # Выгрузить файловую базу в DT
  yellowcode convert base/1Cv8.1CD --to dt --output backup.dt --users-layout users8

  # Загрузить DT в новую файловую базу (каталог new-base создать заранее), выделив 4 ГиБ памяти
  yellowcode convert backup.dt --to 1cd --output new-base/1Cv8.1CD --memory-limit 4GiB

  # Загрузить DT без пользователей (база откроется без входа, с полными правами)
  yellowcode convert backup.dt --to 1cd --output new-base/1Cv8.1CD --without-users")]
pub(crate) struct Args {
    #[arg(
        help = "Исходный файл: EPF, ERF, корневой XML, DT, файл 1Cv8.1CD, каталог базы или проекта EDT; формат определяется по содержимому"
    )]
    source: PathBuf,
    #[arg(long, value_enum, help = "Формат результата")]
    to: Format,
    #[arg(
        long,
        help = "Путь к новому файлу или новому каталогу XML; родительский каталог должен существовать, результат не перезаписывается"
    )]
    output: PathBuf,
    #[arg(
        long,
        value_enum,
        help = "Формат таблицы пользователей в DT при выгрузке 1CD -> DT (обязателен, сам не выбирается): \
                users8 — таблица Users из 8 колонок, users-spr11 — таблица UsersSpr из 11 колонок \
                (пользователи разделены по областям данных)"
    )]
    users_layout: Option<Layout>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Бюджет памяти для DT -> CF, DT -> 1CD и EPF/ERF <-> XML: auto или целое число байт с суффиксом B/KiB/MiB/GiB \
                (как у yellowcode ib query и yellowcode ib serve; переменная YELLOWCODE_MEMORY_LIMIT)"
    )]
    memory_limit: Option<String>,
    #[arg(
        long,
        help = "Только DT -> 1CD: загрузить базу без пользователей (если их нельзя перенести как есть). \
                Такая база открывается без входа, с полными правами"
    )]
    without_users: bool,
    #[arg(
        long,
        help = "Только DT -> CF и 1CD -> CF: вернуть конфигурацию как она хранится в базе, не применяя остатки \
                динамического обновления"
    )]
    raw: bool,
    #[arg(
        long,
        value_name = "NAME",
        help = "Только XML -> EDT для расширения: имя проекта базовой конфигурации в рабочей области EDT \
                (Base-Project проекта расширения)"
    )]
    base_project: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        help = "Записать трассу (журнал для отчёта о сбое) в новый файл, при успехе и при отказе: шаги, память, \
                заголовок и служебные записи источника, место ошибки разбора схемы (переменная YELLOWCODE_TRACE). \
                Строк таблиц, текста модулей, имён пользователей и путей в трассе нет"
    )]
    trace: Option<PathBuf>,
}

impl Args {
    pub(crate) fn trace(&self) -> Option<&std::path::Path> {
        self.trace.as_deref()
    }

    pub(crate) fn source(&self) -> &std::path::Path {
        &self.source
    }

    pub(crate) fn output(&self) -> &std::path::Path {
        &self.output
    }

    pub(crate) fn target(&self) -> Format {
        self.to
    }

    pub(crate) fn memory_limit_given(&self) -> bool {
        self.memory_limit.is_some()
    }

    pub(crate) fn without_users(&self) -> bool {
        self.without_users
    }

    pub(crate) fn raw(&self) -> bool {
        self.raw
    }

    pub(crate) fn usage_error(&self) -> Option<clap::Error> {
        if !self.raw || matches!(self.to, Format::Cf) {
            return None;
        }
        let to = self.to.to_possible_value()?;
        let mut cli = <crate::Cli as clap::CommandFactory>::command();
        cli.build();
        Some(cli.find_subcommand_mut("convert")?.error(
            clap::error::ErrorKind::ArgumentConflict,
            format!(
                "the argument '--raw' cannot be used with '--to {}': only a CF has a stored form to return",
                to.get_name()
            ),
        ))
    }

    pub(crate) fn users_layout(&self) -> Option<Layout> {
        self.users_layout
    }

    pub(crate) fn restores(&self) -> bool {
        matches!(self.to, Format::Infobase)
    }
}

impl From<Args> for Request {
    fn from(a: Args) -> Request {
        Request {
            source: a.source,
            to: a.to,
            output: a.output,
            users_layout: a.users_layout,
            memory_limit: a.memory_limit,
            without_users: a.without_users,
        }
    }
}

pub(crate) fn run(
    args: Args,
    out: &mut dyn Write,
    err: &mut dyn Write,
    report: Option<&crate::convert_report::Session>,
) -> yellowcode_core::Result<i32> {
    let base_project = args.base_project.clone();
    let run = if args.raw {
        convert::run_stored
    } else {
        convert::run_observed
    };
    let request: Request = args.into();
    if let Some(base) = base_project {
        return match report {
            Some(report) => {
                report.survey_before(&request);
                convert::run_write_edt_observed(request, base, out, &mut |step| report.step(step))
            }
            None => convert::run_write_edt_observed(request, base, out, &mut |_| {}),
        };
    }
    match report {
        Some(report) => {
            report.survey_before(&request);
            run(request, out, err, &mut |step| report.step(step))
        }
        None => run(request, out, err, &mut |_| {}),
    }
}
