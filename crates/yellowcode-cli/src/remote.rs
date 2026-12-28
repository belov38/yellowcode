use std::io::{Read, Write};
use std::path::PathBuf;

use yellowcode_core::output::Out;
use yellowcode_core::remote::{
    AnswerTimeout, Answers, CfRequest, CfStorage, CfView, ClientMachine, FormCall,
    FormCommandRequest, FormEdit, FormRun, IdleMode, IdleOptions, Selection, StartMode, Unanswered,
};
use yellowcode_core::remote::{
    CallRequest, DEFAULT_LIMIT, DEFAULT_PAGE_SIZE, DcsChange, DcsFilter, DcsRequest, Edit, Filter,
    FormParam, InfoRequest, InitCall, ListRequest, Login, MetadataRequest, ModuleUrn,
    ModulesRequest, ObjectRef, ObjectRequest, Order, Param, Password, PollRequest, ReportFormat,
    ReportRequest, Request, TablePeriod, Uuid, WriteCommand, WriteMode, WriteTarget,
};
use yellowcode_core::remote::{CfeRequest, CfeVersion, ExtensionsRequest};
use yellowcode_core::remote::{
    Date, EVENTLOG_DEFAULT_LIMIT, EventFilter, EventLevel, EventLogColumn, EventLogQuery,
    EventLogRequest, TransactionStatus,
};
use yellowcode_core::remote::{DtProgress, DtRequest};
use yellowcode_core::remote::{Paper, ReportFile, SheetFileType};

pub(crate) const TIMEOUT_ENV: &str = "YELLOWCODE_REMOTE_ANSWER_TIMEOUT";

pub(crate) fn timeout_from_env(
    value: Option<&std::ffi::OsStr>,
) -> Result<Option<AnswerTimeout>, String> {
    match value {
        None => Ok(None),
        Some(v) if v.is_empty() => Ok(None),
        Some(v) => v
            .to_str()
            .ok_or_else(|| format!("{TIMEOUT_ENV}: the value is not valid Unicode"))
            .and_then(|s| AnswerTimeout::parse(s).map_err(|e| format!("{TIMEOUT_ENV}: {e}")))
            .map(Some),
    }
}

macro_rules! init_help {
    () => {
        "--init-call вызывает функцию серверного общего модуля сразу после входа, до открытия формы, как её зовёт \
клиентский код конфигурации при запуске клиента (например, стартовый вызов БСП, без которого формы отказывают \
«Не заполнены параметры клиента на сервере»); её параметры — --init-param-json, результат — строка init: (в --json \
— ключ init). ВНИМАНИЕ: это код конфигурации, он может записывать данные базы. Вызов уходит один раз: код выхода 3 \
и RESULT UNKNOWN — запрос отправлен, а ответ не получен. При YELLOWCODE_READONLY команда с --init-call отказывает \
до входа (код 4).\n\n"
    };
}

macro_rules! notes {
    () => {
        "\
Пароль пользователя (--user) не передаётся в командной строке и не набирается с клавиатуры: --password-env ИМЯ \
берёт его из переменной окружения, а без этого флага пароль читается одной строкой из stdin, поданного \
конвейером или из файла. Если stdin — терминал, команда отказывает до первого запроса. Пустой пароль — пустая \
строка: `printf '\\n' | yellowcode remote …` в sh, bash, zsh; `echo.| yellowcode remote …` в cmd. Ввод, который \
кончился раньше первой строки, — ошибка.

Адрес вида Srvr=\"хост[:порт]\";Ref=\"база\"; (строка подключения 1С) или tcp://хост[:порт]/база — подключение \
к серверу напрямую, как у тонкого клиента по /S, без веб-публикации: к менеджеру кластера (порт по умолчанию \
1541) или к ibsrv --direct-regport. Менеджер называет рабочий процесс по имени компьютера сервера; если это имя \
отсюда не разрешается, адрес рабочего процесса задаёт --worker хост:порт. Несколько менеджеров через запятую \
(Srvr=\"хост1:порт1,хост2:порт2\") перебираются, как у тонкого клиента: по порядку текстов хост:порт, до трёх \
кругов; недоступный или отказавший менеджер передаёт поиск базы следующему. Уровень безопасности соединения \
выбирает сервер; на уровнях 1 и 2 весь обмен шифруется. SLev=1 или SLev=2 в строке подключения требует не ниже \
этого уровня; соединению с адреса loopback (localhost, ssh-туннель) сервер всегда даёт уровень 0. Если сервер \
завершил сеанс (перезапуск, rac session terminate), команда входит заново и повторяет запрос, если он только читает; \
вызов серверной процедуры, вызов формы и запись не повторяются.

Адрес https:// — соединение по TLS. Сертификат сервера проверяется всегда: по встроенным корням Mozilla \
(webpki-roots) и по сертификатам из файлов --ca-cert; отключить проверку нельзя."
    };
}

macro_rules! tail {
    ($examples:literal) => {
        concat!(notes!(), "\n\nПримеры:\n", $examples)
    };
}

pub(crate) const EXAMPLES: &str = tail!("  # Сводка сервера при входе без пользователя
  yellowcode remote info http://server/base

  # Параметры входа базы с пользователями, без входа и без пароля
  yellowcode remote info http://server/base --auth-settings-only

  # Метаданные под пользователем, пароль из переменной окружения YC_PASSWORD
  yellowcode remote metadata http://server/base --user Администратор --password-env YC_PASSWORD

  # Напрямую к кластеру (/S), без веб-публикации
  yellowcode remote info 'Srvr=\"server:1541\";Ref=\"base\";' --user Администратор --password-env YC_PASSWORD

  # Напрямую к ibsrv --direct-regport через туннель: рабочий процесс тоже через туннель
  yellowcode remote info tcp://127.0.0.1:28730/base --worker 127.0.0.1:28731

  # Веб-публикация по HTTPS с корпоративным центром сертификации
  yellowcode remote info https://server/base --ca-cert corp-ca.pem

  # Пароль из файла
  yellowcode remote info http://server/base --user Администратор < password.txt

  # Пользователь без пароля (в cmd: echo.| yellowcode remote info …)
  printf '\\n' | yellowcode remote info http://server/base --user Гость

  # Вызвать экспортную функцию общего модуля с параметрами
  yellowcode remote call http://server/base --call МойМодуль.МояФункция --param n:10 --param s:текст

  # Записать тексты клиентских модулей в каталог
  yellowcode remote modules http://server/base --out client-modules

  # Вторая страница списка документов, по убыванию даты
  yellowcode remote list http://server/base --object Документ.ПриходнаяНакладная --order 'Дата desc' --page 2

  # Реквизиты формы отчёта, затем отчёт: серверная процедура формы с параметрами и её табличный документ
  yellowcode remote report http://server/base --form Отчет.Остатки.Форма.ФормаОтчета
  yellowcode remote report http://server/base --form Отчет.Остатки.Форма.ФормаОтчета \\
    --call СформироватьНаСервере --param d:2026-11-30T23:59:59 --format csv > report.csv");

/// The start call of the client: `--init-call` and its parameters (`report`, `print`, `list`, `form`, `object`).
#[derive(clap::Args)]
pub(crate) struct InitArgs {
    #[arg(
        long = "init-call",
        value_name = "МОДУЛЬ.ФУНКЦИЯ",
        help = "Функция серверного общего модуля (с вызовом сервера), которую вызвать один раз сразу после входа, \
до открытия формы, как её зовёт клиентский код конфигурации при запуске клиента; параметры — --init-param-json. \
Выполняет код конфигурации и может менять данные"
    )]
    init_call: Option<String>,
    #[arg(
        long = "init-param-json",
        value_name = "JSON",
        value_parser = Param::parse_json,
        requires = "init_call",
        help = "Параметр функции --init-call в типизированном JSON, как у remote call --param-json; для \
нескольких повторите флаг, по порядку"
    )]
    init_params: Vec<Param>,
}

impl InitArgs {
    pub(crate) fn is_set(&self) -> bool {
        self.init_call.is_some()
    }

    fn call(self) -> Option<InitCall> {
        self.init_call.map(|call| InitCall {
            call,
            params: self.init_params,
        })
    }
}

/// The server and the login, common to every subcommand.
#[derive(clap::Args)]
pub(crate) struct LoginArgs {
    #[arg(
        help = "Адрес сервера 1С: веб-публикация или ibsrv --http-port (http://, https://), либо прямое подключение /S — Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база"
    )]
    url: String,
    #[arg(
        long,
        value_name = "ПОЛЬЗОВАТЕЛЬ",
        help = "Имя пользователя информационной базы для входа с паролем; пароль берётся из --password-env или строкой из stdin (не с терминала)"
    )]
    user: Option<String>,
    #[arg(
        long,
        value_name = "ИМЯ",
        requires = "user",
        help = "Взять пароль из этой переменной окружения"
    )]
    password_env: Option<String>,
    #[arg(
        long,
        requires = "user",
        help = "Пользователь со стойким паролем: пароль передаётся как набран (по умолчанию — как у прежних версий, в верхнем регистре)"
    )]
    strong_password: bool,
    #[arg(
        long = "ca-cert",
        value_name = "PATH",
        help = "Доверять также сертификатам из этого файла PEM: корпоративный центр сертификации или самоподписанный сертификат сервера; можно повторять. Добавляются к встроенным корням, только для https://"
    )]
    ca_certs: Vec<PathBuf>,
    #[arg(
        long,
        value_name = "ВЕРСИЯ",
        value_parser = server_version,
        help = "Версия платформы, которую клиент сообщает серверу (например 8.3.27.2214); без неё — 8.5.1.1529, \
                а вход, отклонённый из-за версии, повторяется один раз с версией сервера из ответа"
    )]
    server_version: Option<String>,
    #[arg(
        long,
        value_name = "ХОСТ:ПОРТ",
        help = "Только /S: подключаться к рабочему процессу по этому адресу, а не по имени, которое назвал менеджер"
    )]
    worker: Option<String>,
    #[arg(
        long,
        value_name = "СЕКУНДЫ",
        value_parser = AnswerTimeout::parse,
        help = "Сколько ждать ответа сервера на каждый запрос, в секундах; 0 — без ограничения, как тонкий клиент \
                ждёт серверный вызов. По умолчанию переменная YELLOWCODE_REMOTE_ANSWER_TIMEOUT, иначе 3600. Запрос \
                без ответа в срок не повторяется: серверный вызов мог выполниться"
    )]
    answer_timeout: Option<AnswerTimeout>,
}

fn server_version(v: &str) -> Result<String, String> {
    if yellowcode_core::remote::is_build(v) {
        Ok(v.to_string())
    } else {
        Err(format!(
            "not a platform build: {v:?} (for example 8.3.27.2214)"
        ))
    }
}

impl LoginArgs {
    fn login(self, stdin_terminal: bool) -> Result<Login, String> {
        let password = match self.password_env {
            Some(var) => Password::Env(var),
            None if self.user.is_some() && stdin_terminal => return Err(TERMINAL.to_string()),
            None => Password::Stdin,
        };
        Ok(Login {
            url: self.url,
            user: self.user,
            password,
            strong: self.strong_password,
            ca_certs: self.ca_certs,
            server_version: self.server_version,
            worker: self.worker,
            answer_timeout: match self.answer_timeout {
                Some(t) => t,
                None => {
                    timeout_from_env(std::env::var_os(TIMEOUT_ENV).as_deref())?.unwrap_or_default()
                }
            },
        })
    }
}

const TERMINAL: &str = "the password of --user is not read from a terminal: give --password-env VAR, or pipe the \
                        password into stdin";

const JSON_HELP: &str = "Вывести один объект JSON вместо текста";

#[allow(clippy::large_enum_variant)]
#[derive(clap::Subcommand)]
pub(crate) enum Command {
    #[command(
        about = "Сводка сервера: база, конфигурация, пользователь, сеанс, параметры входа, модули, разделы",
        after_help = concat!(
            "Войти на сервер и показать, что он сообщает клиенту: сервер, база, конфигурация, пользователь, \
сеанс, параметры входа, серверные модули, типы и разделы верхнего уровня. Модули не вызываются\n\n",
            tail!("  # Сводка сервера при входе без пользователя
  yellowcode remote info http://server/base

  # Параметры входа базы с пользователями, без входа и без пароля
  yellowcode remote info http://server/base --auth-settings-only

  # Под пользователем, в JSON
  yellowcode remote info http://server/base --user Администратор --password-env YC_PASSWORD --json

  # Напрямую к кластеру (/S), без веб-публикации
  yellowcode remote info 'Srvr=\"server:1541\";Ref=\"base\";' --user Администратор --password-env YC_PASSWORD

  # Напрямую к ibsrv --direct-regport через туннель: рабочий процесс тоже через туннель
  yellowcode remote info tcp://127.0.0.1:28730/base --worker 127.0.0.1:28731

  # Веб-публикация по HTTPS с корпоративным центром сертификации
  yellowcode remote info https://server/base --ca-cert corp-ca.pem

  # Пароль из файла
  yellowcode remote info http://server/base --user Администратор < password.txt

  # Пользователь без пароля (в cmd: echo.| yellowcode remote info …)
  printf '\\n' | yellowcode remote info http://server/base --user Гость")
        )
    )]
    Info {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long,
            help = "Не запрашивать экспортные методы каждого серверного модуля (modules/defs?id)"
        )]
        no_members: bool,
        #[arg(
            long,
            help = "Не запрашивать разделы командного интерфейса верхнего уровня (cmi/cmiStartData)"
        )]
        no_sections: bool,
        #[arg(
            long,
            help = "Не запрашивать параметры входа (additionalAuthSettings). По умолчанию они запрашиваются после \
about, как это делает тонкий клиент. Они вспомогательные: если запросить или прочитать их не удалось, сводка \
выводится без них, причина — в stderr (в --json — auth_settings_error), код выхода 0"
        )]
        no_auth_settings: bool,
        #[arg(
            long,
            conflicts_with_all = ["user", "password_env", "strong_password", "no_members", "no_sections", "no_auth_settings"],
            help = "Не входить: запросить и вывести только параметры входа. Сервер отдаёт их без сеанса, поэтому \
политика входа базы с пользователями (восстановление пароля, сохранение аутентификации, виды аутентификации) \
видна без пароля. Их ошибка — ошибка команды; с --json выводится строка RESULT FAIL steps=… в stdout и ошибка \
в stderr, без JSON"
        )]
        auth_settings_only: bool,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Метаданные, которые сервер отдаёт тонкому клиенту: объекты и командный интерфейс",
        after_help = concat!(
            "Войти на сервер и показать метаданные, которые он отдаёт тонкому клиенту: объекты конфигурации \
по видам (имя, представление, id типа, значения перечислений, реквизиты регистров, доступ) и командный \
интерфейс (разделы и подразделы, их команды навигации и команды панели функций — в ней отчёты раздела, такие \
команды помечены `function panel`), как их видит пользователь. Объекты, которых нет в types (отчёты, обработки, \
журналы документов, общие команды и другие объекты без типа значения), называют только команды: они показаны в \
[objects] (в --json — objects) со своими командами и разделами. Формы не открываются, модули не вызываются\n\n",
            tail!("  # Объекты и командный интерфейс, как их видит пользователь
  yellowcode remote metadata http://server/base --user Администратор --password-env YC_PASSWORD

  # С реквизитами и табличными частями объектов, в JSON
  yellowcode remote metadata http://server/base --user Администратор --password-env YC_PASSWORD --attributes --json

  # С синонимами значений перечислений
  yellowcode remote metadata http://server/base --user Администратор --password-env YC_PASSWORD --enum-synonyms")
        )
    )]
    Metadata {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long,
            help = "Показать и синоним каждого значения перечисления, как его запрашивает тонкий клиент: один \
запрос (types/view/<clsid>/values) на каждое перечисление со значениями, поэтому по умолчанию выключено. Синонимы \
приходят на языке сеанса, который выбирает сервер (значение без синонима на нём показывается именем). Они \
вспомогательные: если запросить их не удалось, метаданные выводятся без синонимов, причина — в stderr (в --json — \
enum_synonyms_error), код выхода 0"
        )]
        enum_synonyms: bool,
        #[arg(
            long,
            help = "Показать реквизиты и табличные части каждого объекта из types, который называет команда навигации: \
описание данных его основной формы (logForm?cmd=dataDescrWMethods), один запрос на объект, поэтому по умолчанию \
выключено. \
Форма при этом не открывается и код конфигурации не выполняется. Объект без команды навигации (нет в командном \
интерфейсе пользователя) показывается без реквизитов; ошибка сервера показывается у объекта, код выхода 0. Для \
отчёта и обработки из [objects] — реквизиты и табличные части самого объекта по id его стандартной команды \
(Открыть; у отчёта она бывает только в панели функций): реквизиты собственной формы отчёта так не видны. Для \
журнала документов — колонки его основной формы списка (logForm?cmd=elements): графы и стандартные поля, которые \
форма показывает. Объект без стандартной команды (только свои команды) показывается без реквизитов"
        )]
        attributes: bool,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Вызвать экспортную функцию серверного общего модуля и вывести результат",
        after_help = concat!(
            "Войти на сервер, вызвать <Модуль>.<Функция> серверного общего модуля и вывести результат. Если ответ \
не пришёл за --answer-timeout, вызов не повторяется: команда выводит unknown: и RESULT UNKNOWN и завершается с кодом 3 \
— функция могла выполниться на сервере. При YELLOWCODE_READONLY команда отказывает до входа (код 4).\n\n",
            tail!("  # Экспортная функция общего модуля с параметрами
  yellowcode remote call http://server/base --user Администратор --password-env YC_PASSWORD --call МойМодуль.МояФункция --param n:10 --param s:текст

  # Параметр-структура в типизированном JSON, результат в JSON
  yellowcode remote call http://server/base --user Администратор --password-env YC_PASSWORD --call МойМодуль.МояФункция --param-json '{\"st\":{\"Код\":\"001\"}}' --json")
        )
    )]
    Call {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long,
            value_name = "МОДУЛЬ.ФУНКЦИЯ",
            help = "Серверный общий модуль и его экспортная функция или процедура; при пустом модуле \
(`.Функция`) берётся первый серверный модуль из списка сервера"
        )]
        call: String,
        #[arg(
            long = "param",
            value_name = "ЗНАЧЕНИЕ",
            value_parser = Param::parse,
            help = "Параметр; для нескольких повторите флаг, по порядку. Префикс задаёт тип: n:1.5 (Число), \
b:true (Булево), d:2020-01-02T03:04:05 (Дата), u:<uuid> (УникальныйИдентификатор), s:текст (Строка), undef \
(Неопределено), null (NULL). Текст без известного префикса — строка"
        )]
        params: Vec<Param>,
        #[arg(
            long = "param-json",
            value_name = "JSON",
            value_parser = Param::parse_json,
            conflicts_with = "params",
            help = "Параметр в типизированном JSON; для нескольких повторите флаг, по порядку. Не вместе с \
--param, чтобы порядок был однозначным. \"текст\" Строка, true/false Булево, null Неопределено, {\"null\":null} \
NULL, {\"n\":\"1.5\"} Число (голое число JSON не принимается: оно может потерять цифры), \
{\"d\":\"2020-01-02T03:04:05\"} Дата, {\"u\":\"<uuid>\"} УникальныйИдентификатор, \
{\"ref\":[\"cfg:CatalogRef.Имя\",\"<uuid>\"]} ссылка, {\"enum\":[\"cfg:EnumRef.Имя\",\"Значение\"]} значение \
перечисления, […] Массив, {\"fix\":[…]} ФиксированныйМассив, {\"st\":{\"ключ\":…}} Структура, {\"fixst\":{…}} \
ФиксированнаяСтруктура, {\"map\":[[ключ,значение],…]} Соответствие, {\"fixmap\":[…]} ФиксированноеСоответствие, \
{\"vt\":{\"columns\":[…],\"indexes\":[[…]],\"rows\":[[…]]}} ТаблицаЗначений, \
{\"tree\":{\"columns\":[…],\"rows\":[{\"values\":[…],\"rows\":[…]}]}} ДеревоЗначений, \
{\"vl\":{\"type\":{…},\"items\":[{\"value\":…,\"presentation\":…,\"check\":true,\"id\":0}],\"last_id\":0}} \
СписокЗначений. Колонка — имя или {\"name\":…,\"type\":{…},\"title\":…,\"width\":…}; тип — \
{\"types\":[\"xs:string\",\"cfg:CatalogRef.Имя\"],\"number\":{\"digits\":10,\"fraction\":2,\"sign\":\"Any\"},\
\"string\":{\"length\":10,\"allowed\":\"Variable\"},\"date\":\"DateTime\"}. В этом виде значения выводит --json"
        )]
        params_json: Vec<Param>,
        #[arg(
            long,
            hide = true,
            help = "Также запросить /e1cib/types, как клиент с холодным кэшем"
        )]
        cold: bool,
        #[arg(
            long,
            help = "Вывести один объект JSON: возвращаемое значение (у процедуры его нет) и параметры в \
типизированном JSON --param-json, так что выведенное значение можно передать обратно как есть. Представления \
ссылок — отдельный ключ presentations: значения остаются в том виде, в каком их читает --param-json"
        )]
        json: bool,
        #[arg(
            long,
            help = "Не запрашивать представления ссылок и значений перечислений в результате. По умолчанию \
каждая ссылка и каждое значение перечисления в возвращаемом значении и параметрах (и внутри коллекций, таблиц, \
деревьев и списков значений) выводится со своим текстом, запрошенным после вызова, как это делает тонкий клиент \
(misc?cmd=refs для ссылок, types/view/<clsid>/values по разу на перечисление для синонимов значений)"
        )]
        no_presentations: bool,
    },
    #[command(
        about = "Модули, которые сервер отдаёт клиенту; с --out — тексты клиентских модулей",
        after_help = concat!(
            "Войти на сервер и показать модули, которые он отдаёт клиенту (имя, вид, id, версия); с --out \
записать текст каждого клиентского модуля так, как его получает тонкий клиент (modules/src)\n\n",
            tail!("  # Модули, которые сервер отдаёт клиенту
  yellowcode remote modules http://server/base --user Администратор --password-env YC_PASSWORD

  # Тексты клиентских модулей в каталог
  yellowcode remote modules http://server/base --user Администратор --password-env YC_PASSWORD --out client-modules

  # Обе части модуля одной формы по id из списка
  yellowcode remote modules http://server/base --user Администратор --password-env YC_PASSWORD --out form-module --id '<contextModuleId>' --id '<woContextModuleId>'")
        )
    )]
    Modules {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long,
            value_name = "КАТАЛОГ",
            help = "Записать тексты в этот каталог (несуществующий или пустой), по файлу <имя>.bsl на модуль: \
все клиентские модули списка или модули из --id. Модуль расширения конфигурации — файл по его имени в списке \
(«<расширение> <имя модуля>.bsl»). Записываются все файлы или ни одного"
        )]
        out: Option<PathBuf>,
        #[arg(
            long = "id",
            value_name = "URN",
            value_parser = ModuleUrn::parse,
            requires = "out",
            help = "Записать текст модуля с этим id вместо клиентских модулей списка; для нескольких повторите \
флаг. Для частей модуля формы — contextModuleId (ext='3') и woContextModuleId (ext='4') её формы. Текст \
серверного модуля (server в списке) сервер не отдаёт: на его id приходит HTTP 404"
        )]
        ids: Vec<ModuleUrn>,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Прочитать объект по ссылке так, как его получает форма объекта: реквизиты и табличные части",
        after_help = concat!(
            "Войти на сервер, открыть форму объекта по ссылке, прочитать реквизиты и табличные части и закрыть \
форму, как это делает тонкий клиент (logForm?cmd=query, dataDescrWMethods, processFormsClose). Открытие формы \
выполняет код формы и объекта на сервере, как у пользователя; запись не выполняется, объект не блокируется\n\n",
            init_help!(),
            tail!("  # Реквизиты и табличные части документа
  yellowcode remote object http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)'

  # То же в типизированном JSON, ссылка в виде, который выводит remote call
  yellowcode remote object http://server/base --user Администратор --password-env YC_PASSWORD --ref 'cfg:CatalogRef.Номенклатура(<uuid>)' --json")
        )
    )]
    Object {
        #[command(flatten)]
        login: LoginArgs,
        #[command(flatten)]
        init: InitArgs,
        #[arg(
            long = "ref",
            value_name = "ССЫЛКА",
            value_parser = ObjectRef::parse,
            help = "Ссылка на объект: cfg:<Вид>Ref.<Имя>(<uuid>), как её выводит yellowcode remote call, или <Вид>.<Имя>(<uuid>) \
с русским названием вида, например Документ.Счет(<uuid>). Виды: Справочник, Документ, \
ПланВидовХарактеристик, ПланСчетов, ПланВидовРасчета, ПланОбмена, БизнесПроцесс, Задача"
        )]
        reference: ObjectRef,
        #[arg(
            long,
            help = "Вывести один объект JSON: реквизиты и строки табличных частей в типизированном JSON \
--param-json; значение типа, который клиент не разбирает, — {\"raw\": текст}. Представления ссылок — отдельный \
ключ presentations"
        )]
        json: bool,
        #[arg(
            long,
            help = "Не запрашивать представления ссылок и значений перечислений объекта. По умолчанию они \
запрашиваются после закрытия формы, как в yellowcode remote call"
        )]
        no_presentations: bool,
    },
    #[command(
        about = "Строки динамического списка: справочника, журнала документов, записей регистра",
        after_help = concat!(
            "Войти на сервер, открыть форму списка объекта, как её открывает пользователь, вывести строки \
страницы в колонках формы и закрыть форму. Открытие формы выполняет её серверный код (как у пользователя); \
команда ничего не записывает. Ссылки и значения перечислений выводятся представлениями. Строки листаются с \
начала списка порциями сервера (dlist?cmd=query), поэтому дальняя страница стоит нескольких запросов\n\n\
Последняя колонка — то, чем строка открывается: «Ссылка (--ref)» — ссылка объекта строки в виде cfg:<Вид>Ref.<Имя>(<uuid>), \
её принимают --ref команд object, form, write и print (у списка по своему запросу — ключевое поле запроса); \
«Ключ записи» — части ключа записи регистра с именами (Период=…; Валюта=… у регистра сведений, \
Регистратор=…; НомерСтроки=… у регистра накопления): записи регистра не объекты, ссылки у них нет по природе, и \
открыть такую строку командой по --ref нельзя. В --json то же — поля строки ref и record_key (части: name и value). \
Регистр листается, как его листает тонкий клиент, от ключа последней записи порции. Сгруппированный список \
(группировка в настройках формы) тонкий клиент показывает группами, а строки группы читает при её раскрытии; \
команда читает все группы подряд, дальние группы — следующими порциями: строка группы помечена [группировка Поле], \
строки группы идут за ней с отступом (в --json — group и level). Если форма сама задаёт период таблицы (Период \
элемента таблицы), список показывает только строки этого периода; он выводится в заголовке, --period задаёт \
другой. Форма без главного реквизита-списка и форма, которая при открытии не отдаёт строки своего списка, — отказ \
с её именем\n\n",
            init_help!(),
            tail!("  # Вторая страница списка документов, по убыванию даты
  yellowcode remote list http://server/base --user Администратор --password-env YC_PASSWORD --object Документ.ПриходнаяНакладная --order 'Дата desc' --page 2

  # Все элементы справочника с отбором, в JSON
  yellowcode remote list http://server/base --user Администратор --password-env YC_PASSWORD --object Справочник.Номенклатура --filter 'Наименование~гвозд' --all --json

  # Записи регистра сведений за период
  yellowcode remote list http://server/base --user Администратор --password-env YC_PASSWORD --object РегистрСведений.КурсыВалют --period 2026-01-01..2026-03-31

  # Строки одной группы иерархического справочника
  yellowcode remote list http://server/base --user Администратор --password-env YC_PASSWORD --object Справочник.Номенклатура --parent <uuid>")
        )
    )]
    List {
        #[command(flatten)]
        login: LoginArgs,
        #[command(flatten)]
        init: InitArgs,
        #[arg(
            long,
            value_name = "ВИД.ИМЯ",
            help = "Объект списка: <Вид>.<Имя>, например Справочник.Имя, Документ.Имя, РегистрСведений.Имя"
        )]
        object: String,
        #[arg(
            long,
            value_name = "ФОРМА",
            help = "Форма списка объекта (по умолчанию ФормаСписка): ФормаСписка, ФормаВыбора или имя своей формы \
объекта (открывается как <Вид>.<Имя>.Форма.<ИмяФормы>)"
        )]
        form: Option<String>,
        #[arg(
            long,
            value_name = "UUID",
            value_parser = parse_uuid,
            help = "Строки группы иерархического списка с этой ссылкой (по умолчанию — корень)"
        )]
        parent: Option<Uuid>,
        #[arg(
            long = "filter",
            value_name = "ПОЛЕ ОП ЗНАЧЕНИЕ",
            value_parser = parse_filter,
            help = "Отбор: поле, операция (= <> < <= > >= ~ содержит, !~ не содержит) и значение, например \
'Наименование~Ф05', 'Цена>=10', 'Вид=Товар', 'Дата>=2026-11-01'. Значение ссылки — её uuid, значения \
перечисления — имя. Строка сравнивается как дана, с пробелами; у других значений пробелы вокруг отбрасываются. \
Для нескольких отборов (все сразу) повторите флаг"
        )]
        filters: Vec<Filter>,
        #[arg(
            long = "order",
            value_name = "ПОЛЕ [asc|desc]",
            value_parser = parse_order,
            help = "Порядок строк вместо порядка формы: поле и направление, например 'Дата desc'; для нескольких \
полей повторите флаг"
        )]
        orders: Vec<Order>,
        #[arg(
            long,
            value_name = "N",
            default_value_t = 1,
            conflicts_with = "all",
            help = "Номер страницы, с 1"
        )]
        page: usize,
        #[arg(
            long,
            value_name = "K",
            default_value_t = DEFAULT_PAGE_SIZE,
            conflicts_with = "all",
            help = "Строк на странице"
        )]
        page_size: usize,
        #[arg(long, help = "Все строки списка вместо страницы, не больше --limit")]
        all: bool,
        #[arg(
            long,
            value_name = "N",
            default_value_t = DEFAULT_LIMIT,
            help = "Наибольшее число строк, которое команда читает: у --all в списке больше строк — ошибка, у \
страницы, которая кончается дальше этой строки, — ошибка до открытия формы; ничего не выводится"
        )]
        limit: usize,
        #[arg(
            long,
            help = "Не запрашивать представления ссылок, которых нет в ответе списка, и синонимы значений \
перечислений: они выводятся своими id"
        )]
        no_presentations: bool,
        #[arg(
            long,
            value_name = "НАЧАЛО..КОНЕЦ",
            value_parser = parse_period,
            help = "Период таблицы списка вместо периода, который задаёт форма: даты ГГГГ-ММ-ДД или \
ГГГГ-ММ-ДДTчч:мм:сс, любая сторона может быть пустой (без границы), например 2026-01-01..2026-06-30 или \
2026-01-01..; '..' — без периода, все строки"
        )]
        period: Option<TablePeriod>,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Открыть форму отчёта (или форму объекта по ссылке) и показать её реквизиты; с --call — вызвать серверную процедуру формы (с --poll — дождаться длительной операции), с --generate — сформировать отчёт на СКД; вывести табличный документ",
        group = clap::ArgGroup::new("which").required(true).multiple(true).args(["form", "report", "reference"]),
        group = clap::ArgGroup::new("run").multiple(true).args(["call", "generate", "sets", "filters", "offs", "ons", "fields", "dcs_orders", "group_adds", "appearances", "drilldown", "details"]),
        group = clap::ArgGroup::new("waits").multiple(true).args(["poll", "generate", "sets", "filters", "offs", "ons", "fields", "dcs_orders", "group_adds", "appearances", "drilldown", "details"]),
        after_help = concat!(
            "Войти на сервер, открыть форму по её имени (logForm?cmd=query) и показать её реквизиты с типами; \
реквизит-табличный документ помечен (spreadsheet). С --call вызвать серверную процедуру этой формы \
(&НаСервере, как её зовёт клиентский обработчик команды «Сформировать») с параметрами --param/--param-json и \
вывести каждый табличный документ, который она изменила: строки документа, тексты ячеек через ` | `. Документ без \
содержимого дочитывается по строкам (moxel?cmd=getRowContents). Форма закрывается в конце (processFormsClose). \
Какую процедуру и с какими параметрами зовёт команда формы, видно в тексте модуля формы \
(yellowcode remote modules --out, contextModuleId формы).\n\n\
Форма объекта: --ref <Вид>.<Имя>(<uuid>) открывает форму объекта на этой ссылке (параметр Ключ, как remote object \
и remote form --ref) — форму --form, без него основную форму объекта (<Вид>.<Имя>.ФормаОбъекта). --call вызывает \
серверную процедуру этой формы, например ту, которой обработчик смены страницы заполняет реквизит-табличный \
документ; какой обработчик события какую процедуру зовёт, показывают строки event: у remote form с той же \
ссылкой, а какой реквизит изменился — remote form с той же ссылкой и --call. Не вместе с --report и --variant.\n\n\
В режиме --call клиентский код формы и конфигурации не выполняется; то, что он делает на сервере, задаётся флагами. \
--init-call — функция общего модуля с вызовом сервера, которую клиентский код зовёт при запуске клиента (до \
открытия формы). --attr — реквизиты формы, которые клиентский код заполняет при открытии; они уходят с первым \
вызовом. --before — серверные процедуры формы без параметров, которые клиентский код зовёт при открытии, по \
порядку. Длительная операция (формирование в фоне): --call её запускает, --poll опрашивает, пока процедура опроса \
не изменит табличный документ или не скажет, что операция завершилась (--poll-while — поле её Структуры), не \
дольше --timeout. Если --call вернула Ложь, операция не запущена и опроса нет. После вызовов выводятся строки \
call: (процедура и что она вернула), state: (текст состояния поля формы — например, ошибка формирования) и \
message: (сообщения пользователю).\n\n\
Отчёт на схеме компоновки данных (СКД): --report Отчет.X открывает его форму по умолчанию (Отчет.X.Форма), \
--form — любую форму отчёта. Показываются варианты отчёта (текущий отмечен *) и пользовательские настройки: \
параметры и отборы (имя, заголовок, используется ли, значение и его тип), выбранные поля и сортировка (поля по \
порядку, -Поле — не используется), отбор целиком, группировки (их поля). С --generate отчёт формируется \
платформенной командой «Сформировать» формы (logForm?cmd=call controller::composeResult) с настройками формы и \
изменениями --set, --filter, --off, --on, --field, --order, --group-add, --appearance; сервер этих изменений не \
сохраняет. Отбор по полю без своей настройки добавляется в отбор целиком, если пользователь может его менять. Вид \
сравнения отбора — знак или имя (InList, InHierarchy, Filled, BeginsWith, Like…), проверяется по видам, которые схема \
разрешает полю. Выбранные поля, сортировка и отбор группировки структуры — с [Группировка] в начале значения флага \
(имя группировки — её поля, путь Регион/Товар или id; [] — отчёт целиком). Поле ниже первого уровня \
(Номенклатура.Код) сервер описывает до формирования (dcs?cmd=getFieldInfo); неизвестное — ошибка до формирования. Значение приводится к типу \
параметра или поля схемы: строка как дана, число, булево (да/нет), дата ГГГГ-ММ-ДД[Tчч:мм:сс], стандартный период \
'ГГГГ-ММ-ДД..ГГГГ-ММ-ДД' или вариант периода (ThisYear, LastMonth, …), значение перечисления по имени, ссылка — \
её uuid или представление (поиск как при вводе текста в поле: ни одного или несколько найденных — ошибка до \
формирования). У составного типа тип пишется перед значением: 'Метка=decimal:5', 'Метка=строка:текст', \
'Метка=CatalogRef.<Имя>:<представление>' (полное имя типа, без префикса или строка/число/булево/дата). Неизвестная \
настройка и неверное значение — ошибка до формирования. Строки результата приходят с ячейками (все в пределах \
строк отчёта); отчёт, который формируется дольше 2 с, сервер дорабатывает в фоне — CLI опрашивает его \
(controller::checkBackgroundExecution, паузы 1 с ×1,4 до 20 с; новый опрос не начинается позже --timeout, по умолчанию 600 с). --drilldown R<строка>C<колонка> \
--by Поле — «Расшифровать...» ячейки (dcs?cmd=startDetailsProcessingExecute, затем та же форма отчёта с параметром \
Расшифровка): выводится отчёт расшифровки. --details добавляет расшифровку каждой ячейки \
(dcs?cmd=loadDetailsPart): значения полей ячейки и её группировок.\n\n\
Если «Сформировать» формы — её клиентский код (например, форма отчёта БСП), платформенная команда документа не \
даёт; тогда CLI читает клиентский модуль формы (modules/src), находит в нём команду, которая запускает формирование, \
и исполняет её клиентский обработчик своим клиентом, как remote form --command (строки client:): серверные функции \
формы, общие модули, обработчики ожидания опроса; документ — тот, который изменили вызовы этого кода. Перед ним \
клиент стартует (--client-start auto): обработчики ПередНачаломРаботыСистемы и ПриНачалеРаботыСистемы модуля \
приложения, как в тонком клиенте; так конфигурация на БСП сама заполняет параметры клиента на сервере, --init-call \
не нужен. Если клиент обработчик не исполняет (то, чего этот клиент не умеет, видно до первого вызова), CLI следует \
рецепту этого кода (строка recipe instead: с причиной): вызывает функцию запуска с параметрами, которые передаёт \
обработчик (литералы, реквизиты формы, поля реквизита-структуры, Не/И/Или — по данным открытой формы), и \
опрашивает функцию проверки (паузы 1 с ×1,4 до 15 с, не дольше --timeout); найденное выводится строкой recipe:. \
Изменения настроек уходят с платформенной командой перед этим. Нет такого кода — ошибка с подсказкой вызвать \
серверную процедуру формы через --call (с --poll); код без старта клиента (--client-start off) может отказать \
сам — форма покажет причину. При YELLOWCODE_READONLY этот путь не выполняется и клиент не стартует: его вызовы — \
код конфигурации, как у remote form --command.\n\n\
ВНИМАНИЕ: --variant ЗАПИСЫВАЕТ В БАЗУ. Сервер запоминает выбранный вариант как текущий вариант отчёта у \
пользователя (в хранилище его настроек), так же как при выборе варианта в клиенте 1С: следующее открытие отчёта \
этим пользователем, в том числе в клиенте 1С, начнётся с этого варианта. Без --variant команда открывает текущий \
вариант и настроек не меняет.\n\n\
ВНИМАНИЕ: --call, --before, --poll, --init-call и --generate выполняют код конфигурации на сервере, как yellowcode remote \
call: процедуры формы и \
обработчики отчёта могут записывать данные базы. Вызывайте только процедуры и отчёты, про которые известно, что \
они только читают.\n\n\
Каждый такой вызов уходит один раз, без повтора, которым соединение восстанавливается для чтения: если запрос \
отправлен, а ответ не получен или не разобран, команда выводит unknown: и RESULT UNKNOWN, повторять вызов надо \
осознанно. Код выхода: 0 — выполнено, 1 — ошибка (в том числе ответ сервера с ошибкой или исключением), 3 — вызов \
отправлен, итог неизвестен (процедура могла выполниться), 4 — отказ по YELLOWCODE_READONLY (для --call, --before, \
--init-call, --variant).\n\n\
Пределы: 100000 строк, 10000 колонок и 20000000 клеток (строки × колонки) на документ, 2000000 ячеек с \
текстом на отчёт; больший отчёт — ошибка без вывода.\n\n",
            tail!("  # Реквизиты формы отчёта, затем отчёт: серверная процедура формы с параметрами и её табличный документ
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --form Отчет.Остатки.Форма.ФормаОтчета
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --form Отчет.Остатки.Форма.ФормаОтчета \\
    --call СформироватьНаСервере --param d:2026-11-30T23:59:59 --format csv > report.csv

  # Отчёт на СКД: варианты и пользовательские настройки
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --report Отчет.Остатки

  # Сформировать с параметром и отбором
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --report Отчет.Остатки \\
    --set 'Период=2026-01-01..2026-03-31' --filter 'Номенклатура=Гвозди' --format csv > report.csv

  # Расшифровать ячейку по полю
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --report Отчет.Остатки --drilldown R5C2 --by Номенклатура

  # Отчёт БСП, который формируется в фоновом задании
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --form Отчет.Продажи.Форма \\
    --init-call СтандартныеПодсистемыВызовСервера.ПараметрыРаботыКлиентаПриЗапуске --init-param-json '{\"st\":{…}}' \\
    --call ФоновоеЗаданиеЗапустить --param b:false --param b:false \\
    --poll ФоновоеЗаданиеПроверитьНаСервере --poll-while Выполняется --format csv > report.csv

  # Табличный документ в форме документа: серверная процедура формы заполняет его реквизит
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)' \\
    --call СформироватьОтчет --attribute Отчет --format csv > document.csv

  # Отчёт на СКД в XLSX: файл формирует сервер 1С
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --report Отчет.Остатки \\
    --generate --format xlsx --out report.xlsx")
        )
    )]
    Report {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long,
            value_name = "ИМЯ_ФОРМЫ",
            conflicts_with = "report",
            help = "Полное имя формы, например Отчет.Остатки.Форма.ФормаОтчета; с --ref — форма объекта, например \
Документ.Счет.Форма.ФормаДокумента"
        )]
        form: Option<String>,
        #[arg(
            long = "ref",
            value_name = "ССЫЛКА",
            value_parser = ObjectRef::parse,
            conflicts_with_all = ["report", "variant"],
            help = "Открыть форму объекта по ссылке (параметр Ключ, как remote object и remote form --ref): \
cfg:<Вид>Ref.<Имя>(<uuid>) или <Вид>.<Имя>(<uuid>); форма — --form, без него основная форма объекта \
(<Вид>.<Имя>.ФормаОбъекта)"
        )]
        reference: Option<ObjectRef>,
        #[arg(
            long,
            value_name = "ОТЧЕТ",
            conflicts_with = "call",
            help = "Отчёт, например Отчет.Остатки: открыть его форму по умолчанию (Отчет.Остатки.Форма) и показать \
варианты и пользовательские настройки СКД"
        )]
        report: Option<String>,
        #[arg(
            long,
            value_name = "ПРОЦЕДУРА",
            help = "Серверная процедура этой формы (&НаСервере), которую вызвать; без флага форма только \
открывается и показываются её реквизиты. Выполняет код конфигурации и может менять данные"
        )]
        call: Option<String>,
        #[arg(
            long = "param",
            value_name = "ЗНАЧЕНИЕ",
            value_parser = Param::parse,
            requires = "call",
            help = "Параметр процедуры, как у yellowcode remote call --param; для нескольких повторите флаг, по порядку"
        )]
        params: Vec<Param>,
        #[arg(
            long = "param-json",
            value_name = "JSON",
            value_parser = Param::parse_json,
            conflicts_with = "params",
            requires = "call",
            help = "Параметр процедуры в типизированном JSON, как у yellowcode remote call --param-json (пустой список \
значений: {\"vl\":{}}); не вместе с --param"
        )]
        params_json: Vec<Param>,
        #[command(flatten)]
        init: InitArgs,
        #[arg(
            long = "attr",
            value_name = "РЕКВИЗИТ=ЗНАЧЕНИЕ",
            value_parser = parse_attr,
            requires = "call",
            help = "Реквизит формы, который установить перед вызовами, как это делает клиентский код формы при \
открытии (например 'Date1=2026-01-01'); значение читается по типу реквизита, как у remote write --set. Для \
нескольких повторите флаг"
        )]
        attrs: Vec<(String, String)>,
        #[arg(
            long = "before",
            value_name = "ПРОЦЕДУРА",
            requires = "call",
            help = "Серверная процедура формы без параметров, которую вызвать до --call (как её зовёт клиентский \
код при открытии формы); для нескольких повторите флаг, по порядку"
        )]
        before: Vec<String>,
        #[arg(
            long,
            value_name = "ПРОЦЕДУРА",
            requires = "call",
            help = "Длительная операция: --call её запускает, а эта серверная процедура формы без параметров \
опрашивает (пауза 1 с, затем каждая в 1,4 раза длиннее, не больше 15 с), пока не изменит табличный документ или \
не скажет, что операция завершилась: вернёт Ложь или, с --poll-while, Структуру, поле которой Ложь"
        )]
        poll: Option<String>,
        #[arg(
            long = "poll-while",
            value_name = "ПОЛЕ",
            requires = "poll",
            help = "Поле Структуры, которую возвращает процедура --poll: пока оно Истина, операция выполняется"
        )]
        poll_while: Option<String>,
        #[arg(
            long,
            value_name = "СЕКУНДЫ",
            default_value_t = 600,
            value_parser = clap::value_parser!(u64).range(1..),
            requires = "waits",
            help = "Сколько ждать длительную операцию (--poll) или отчёт, который формируется в фоне (--generate); \
по истечении — ошибка (операция может продолжаться на сервере, форма закрывается)"
        )]
        timeout: u64,
        #[arg(
            long,
            conflicts_with = "call",
            help = "Сформировать отчёт на СКД платформенной командой «Сформировать» формы; подразумевается \
флагами --set, --filter, --off, --on, --field, --order, --group-add, --appearance, --drilldown, --details"
        )]
        generate: bool,
        #[arg(
            long,
            value_name = "ВАРИАНТ",
            conflicts_with = "call",
            help = "Вариант отчёта: ключ или представление. ЗАПИСЫВАЕТ В БАЗУ: сервер запоминает его как текущий \
вариант отчёта у пользователя, как клиент 1С"
        )]
        variant: Option<String>,
        #[arg(
            long = "set",
            value_name = "ПАРАМЕТР=ЗНАЧЕНИЕ",
            value_parser = parse_set,
            conflicts_with = "call",
            help = "Значение параметра из пользовательских настроек (по имени или заголовку), например \
'Период=2026-01-01..2026-03-31'; параметр включается. Для нескольких повторите флаг"
        )]
        sets: Vec<DcsChange>,
        #[arg(
            long = "filter",
            value_name = "[ГРУППИРОВКА] ПОЛЕ ОП ЗНАЧЕНИЕ",
            value_parser = parse_dcs_filter,
            conflicts_with = "call",
            help = "Отбор из пользовательских настроек (по полю или заголовку): поле, операция и значение; отбор \
включается. Операция — = <> < <= > >= ~ (содержит) !~ (не содержит), например 'Номенклатура=Гвозди', или через \
пробелы вид сравнения по имени (английскому или русскому, без учёта регистра): InList/ВСписке, NotInList, \
InHierarchy/ВИерархии, NotInHierarchy, InListByHierarchy, NotInListByHierarchy — значения списка через ; \
('Регион InList Юг; Север', \\; — сама точка с запятой); Filled/Заполнено и NotFilled без значения ('Код Filled'); \
BeginsWith/НачинаетсяС, NotBeginsWith, Like/Подобно, NotLike, Contains, NotContains — только у строки. Вид \
сравнения проверяется по доступным для поля видам схемы; слово вида между пробелами главнее знака — поле, в \
заголовке которого есть такое слово, задавайте путём. [Группировка] в начале — отбор этой группировки \
структуры ('[Регион] Сумма>100'; [] — отбор отчёта целиком). Для нескольких повторите флаг"
        )]
        filters: Vec<DcsFilter>,
        #[arg(
            long = "off",
            value_name = "НАСТРОЙКА",
            conflicts_with = "call",
            help = "Выключить параметр, отбор или группировку из пользовательских настроек (по имени, заголовку \
или полю группировки)"
        )]
        offs: Vec<String>,
        #[command(flatten)]
        more: Box<ReportSettingsArgs>,
        #[arg(
            long,
            conflicts_with = "call",
            help = "Добавить расшифровку ячеек отчёта на СКД: значения полей ячейки и её группировок"
        )]
        details: bool,
        #[arg(
            long,
            value_name = "РЕКВИЗИТ",
            requires = "run",
            help = "Вывести только табличный документ этого реквизита формы"
        )]
        attribute: Option<String>,
        #[arg(
            long,
            value_enum,
            default_value = "text",
            requires_if("csv", "run"),
            requires_ifs([("pdf", "run"), ("xlsx", "run"), ("xls", "run"), ("ods", "run"), ("docx", "run")]),
            help = "text — реквизиты и строки документов; csv — один документ в CSV по RFC 4180 (все строки и \
колонки, строки через CRLF; строка RESULT при ошибке — в stderr), нужен --call или --generate; json — один \
объект JSON с ячейками, расшифровками и объединениями (строка RESULT при ошибке — в stderr); pdf, xlsx, xls, \
ods, docx — один документ в файл --out: файл формирует сервер 1С (moxel?cmd=write), как при «Сохранить как» \
клиента 1С; нужен --call или --generate"
        )]
        format: ReportFormatArg,
        #[command(flatten)]
        file: FileArgs,
        #[arg(
            long = "client-start",
            value_enum,
            default_value = "auto",
            value_name = "РЕЖИМ",
            help = "Старт клиента перед клиентским кодом «Сформировать» формы (--generate, когда composeResult не дал \
документа): auto — перед ним, после открытия формы (старт, который не закончился, — предупреждение), on — до \
открытия формы (не закончился — ошибка), off — не выполнять. При YELLOWCODE_READONLY клиентский код не выполняется \
и клиент не стартует"
        )]
        client_start: StartArg,
        /// `YELLOWCODE_READONLY`: the recipe of the client code of the form is not followed (its calls are server
        /// methods of the form, as those of `remote form --command`); set by `readonly_mode`, not a flag.
        #[arg(skip)]
        no_client_code: bool,
    },
    #[command(
        about = "Открыть форму с параметрами (например, форму печати документов) и вывести табличные документы, \
которые она сформировала при открытии",
        after_help = concat!(
            "Войти на сервер, открыть форму по её имени с параметрами (logForm?cmd=query, prms), как её открывает \
клиентский код команды печати, и вывести каждый табличный документ, который есть в данных открытой формы, в том \
числе в реквизитах, которые форма добавила себе при открытии: строки документа, тексты ячеек через ` | `. Ячейки \
дочитываются по строкам (moxel?cmd=getRowContents). Документ без строк не выводится. Форма закрывается в конце \
(processFormsClose). Какую форму и с какими параметрами открывает команда печати, видно в тексте её клиентского \
модуля (remote modules --out).\n\n\
Файл: с --format pdf, xlsx, xls, ods или docx документ записывает в файл сам сервер 1С (moxel?cmd=write), как при \
«Сохранить как» клиента 1С, до закрытия формы; команда сохраняет его в --out и выводит строку file: с именем \
реквизита и размером. Записывается один документ со строками (их несколько — выберите --attribute). Страницы PDF \
сервер раскладывает на бумаге, которую клиент называет при входе (--paper, по умолчанию A4), с полями и \
ориентацией из настроек печати документа.\n\n\
Параметр формы: --param Имя=значение (значение как у remote call --param: строка как есть или с префиксом n:, b:, \
d:, u:, s:, undef), --param-json Имя=JSON (типизированный JSON, как у remote call --param-json), --ref \
Имя=<Вид>.<Имя>(<uuid>) — ссылка в параметр-массив (повтор с тем же именем добавляет ссылку в тот же массив). \
Сначала передаются все --param по порядку, затем все --param-json, затем параметры-массивы --ref; имя \
параметра, заданное дважды (в том числе в --param и --ref), — ошибка до входа.\n\n\
ВНИМАНИЕ: открытие формы выполняет код конфигурации на сервере (ПриСозданииНаСервере формы и код, который она \
зовёт): он может записывать данные базы. Перед печатью прочитайте модули формы и менеджера печати.\n\n\
Стартовый вызов --init-call уходит один раз, как вызовы remote report: код выхода 0 — выполнено, 1 — ошибка, 3 — \
вызов отправлен, итог неизвестен (RESULT UNKNOWN). При YELLOWCODE_READONLY команда с --init-call отказывает до входа \
(код 4).\n\n\
Пределы: как у remote report.\n\n",
            tail!("  # Печатная форма счёта, как её открывает команда печати
  yellowcode remote print http://server/base --user Администратор --password-env YC_PASSWORD --form ОбщаяФорма.ПечатьДокументов \\
    --param ИменаМакетов=Счет --param ИмяМенеджераПечати=Документ.Счет --param ПараметрыПечати=undef \\
    --ref 'ПараметрКоманды=Документ.Счет(<uuid>)'

  # Один табличный документ формы печати в CSV
  yellowcode remote print http://server/base --user Администратор --password-env YC_PASSWORD --form Документ.Счет.Форма.ФормаПечати \\
    --ref 'Объекты=Документ.Счет(<uuid>)' --attribute ТабличныйДокумент --format csv > invoice.csv

  # Печатная форма счёта в PDF на A4: файл формирует сервер 1С, как при «Сохранить как» клиента 1С
  yellowcode remote print http://server/base --user Администратор --password-env YC_PASSWORD --form ОбщаяФорма.ПечатьДокументов \\
    --param ИменаМакетов=Счет --param ИмяМенеджераПечати=Документ.Счет --param ПараметрыПечати=undef \\
    --ref 'ПараметрКоманды=Документ.Счет(<uuid>)' --format pdf --out invoice.pdf")
        )
    )]
    Print {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long,
            value_name = "ИМЯ_ФОРМЫ",
            required_unless_present = "list",
            help = "Полное имя формы, например ОбщаяФорма.ПечатьДокументов или Документ.Счет.Форма.ФормаПечати"
        )]
        form: Option<String>,
        #[arg(
            long,
            help = "Список печатных форм объекта: не реализовано — его знает только серверный код конфигурации \
(менеджер печати), команда отказывает до входа с объяснением"
        )]
        list: bool,
        #[arg(
            long = "param",
            value_name = "ИМЯ=ЗНАЧЕНИЕ",
            value_parser = FormParam::parse,
            help = "Параметр формы: имя и значение, как у remote call --param; для нескольких повторите флаг"
        )]
        params: Vec<FormParam>,
        #[arg(
            long = "param-json",
            value_name = "ИМЯ=JSON",
            value_parser = FormParam::parse_json,
            help = "Параметр формы: имя и значение в типизированном JSON, как у remote call --param-json"
        )]
        params_json: Vec<FormParam>,
        #[arg(
            long = "ref",
            value_name = "ИМЯ=ССЫЛКА",
            value_parser = FormParam::parse_ref,
            help = "Ссылка <Вид>.<Имя>(<uuid>) в параметр-массив формы с этим именем; повтор с тем же именем \
добавляет ссылку в тот же массив"
        )]
        refs: Vec<FormParam>,
        #[command(flatten)]
        init: InitArgs,
        #[arg(
            long,
            value_name = "РЕКВИЗИТ",
            help = "Вывести только табличный документ этого реквизита формы"
        )]
        attribute: Option<String>,
        #[arg(
            long,
            value_enum,
            default_value = "text",
            help = "text — реквизиты и строки документов; csv — один документ в CSV по RFC 4180 (строка RESULT \
при ошибке — в stderr); json — один объект JSON с ячейками и объединениями; pdf, xlsx, xls, ods, docx — один \
документ в файл --out: файл формирует сервер 1С (moxel?cmd=write), как при «Сохранить как» клиента 1С"
        )]
        format: ReportFormatArg,
        #[command(flatten)]
        file: FileArgs,
    },
    #[command(
        about = "Создать объект (справочник, документ, план, бизнес-процесс, задачу) через форму объекта или запись регистра сведений через форму записи, как тонкий клиент — ИЗМЕНЯЕТ ДАННЫЕ",
        after_help = concat!(
            "Войти на сервер, открыть форму нового объекта (logForm?cmd=query), заполнить реквизиты и строки \
табличных частей и записать объект через форму (logForm?cmd=call controller::write), затем закрыть форму. \
Сообщения пользователю (проверка заполнения, Сообщить) выводятся строками message:. Новый документ \
записывается без проведения, с --post — проводится. Запись независимого регистра сведений \
(--object РегистрСведений.Имя) создаётся через его форму записи: --set задаёт период, измерения, ресурсы и \
реквизиты записи; строка written: — ключ записи в виде, который принимает remote write --ref. Записи других \
регистров (накопления и подчинённых регистратору) пишет регистратор — команда отказывает до запросов. С --start бизнес-процесс стартует, с --complete \
задача выполняется той же записью, как кнопками «Старт» и «Выполнено» формы. Код выхода: 0 — записано (или \
--dry-run), 1 — не записано, записано без части изменений (строки not applied:: сервер оставил прежний \
ТипЗначения, не стартовал процесс, не выполнил задачу) или ошибка до записи, 3 — запись отправлена, итог \
неизвестен (RESULT UNKNOWN): прочитайте объект, прежде чем повторять, 4 — отказ по YELLOWCODE_READONLY (без --dry-run).\n\n\
ВНИМАНИЕ: команда ИЗМЕНЯЕТ ДАННЫЕ БАЗЫ. Запись выполняет на сервере код формы и объекта (ПередЗаписью, \
проверку заполнения, проведение) так же, как запись пользователем. Запускайте её только на тестовых базах и \
копиях; сначала проверьте изменения с --dry-run. Отмены записи нет.\n\n",
            tail!("  # Посмотреть, что уйдёт на сервер, без записи
  yellowcode remote create http://server/base --user Администратор --password-env YC_PASSWORD --object Справочник.Номенклатура --set Наименование=Гвозди --dry-run

  # Документ с двумя строками табличной части, с проведением
  yellowcode remote create http://server/base --user Администратор --password-env YC_PASSWORD --object Документ.Счет --set Контрагент=<uuid> \\
    --set 'Товары[+1].Номенклатура=<uuid>' --set 'Товары[+1].Количество=2' \\
    --set 'Товары[+2].Номенклатура=<uuid>' --set 'Товары[+2].Количество=1' --post

  # Документ, у которого форма по умолчанию — выбор вида операции: форма и параметры открытия названы
  yellowcode remote create http://server/base --user Администратор --password-env YC_PASSWORD --object Документ.Счет \\
    --form ФормаСчетаНаТовары \\
    --param-json 'ЗначенияЗаполнения={\"st\":{\"ВидОперации\":{\"enum\":[\"cfg:EnumRef.ВидыОпераций\",\"Товары\"]}}}'

  # Изменения из файла JSON
  yellowcode remote create http://server/base --user Администратор --password-env YC_PASSWORD --object Документ.Счет --data invoice.json")
        )
    )]
    Create {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long = "set",
            value_name = "ПОЛЕ=ЗНАЧЕНИЕ",
            value_parser = Edit::parse_set,
            help = "Изменить реквизит: Поле=значение; ячейку строки табличной части: ТЧ[N].Поле=значение (N — \
номер строки, как его выводит remote object), ячейку новой строки: ТЧ[+N].Поле=значение (N — номер новой строки по \
порядку). Значение читается по типу поля: число 12.5, строка как есть, true/false, дата ГГГГ-ММ-ДД или \
ГГГГ-ММ-ДДTчч:мм:сс (время — чч:мм:сс), ссылка — uuid или <Вид>.<Имя>(<uuid>), перечисление — имя значения; \
пустое значение (Поле=) — пустое значение типа. Поле составного типа требует префикс, как у --param: s:, n:, \
d:, b:, u:, undef или ссылку. Поле типа ОписаниеТипов (ТипЗначения плана видов характеристик) — описание типов: \
Строка(50), Строка(10, Фиксированная), Число(15, 2), Число(10, 0, Неотрицательное), Дата, Дата(Время), Булево, \
<Вид>Ссылка.<Имя>, несколько через запятую. Имена — русские или английские, без учёта регистра. Для нескольких \
повторите флаг"
        )]
        set: Vec<Edit>,
        #[arg(
            long = "delete-row",
            value_name = "ТЧ[N]",
            value_parser = Edit::parse_delete,
            help = "Удалить строку N табличной части; для нескольких повторите флаг"
        )]
        delete_rows: Vec<Edit>,
        #[arg(
            long = "clear-table",
            value_name = "ТЧ",
            value_parser = Edit::parse_clear,
            help = "Очистить табличную часть (до добавления строк этой команды)"
        )]
        clear_tables: Vec<Edit>,
        #[arg(
            long,
            value_name = "ФАЙЛ",
            help = "Изменения в JSON (- — из stdin; пароль тогда только через --password-env): \
{\"set\":{\"Поле\":значение},\"tables\":{\"ТЧ\":{\"clear\":true,\"rows\":[{\"line\":2,\"set\":{…}},\
{\"line\":3,\"delete\":true},{\"add\":{…}}]}}}. Значение — строка (читается по типу поля, как в --set) или \
типизированный JSON --param-json. Флаги командной строки применяются после файла"
        )]
        data: Option<PathBuf>,
        #[arg(
            long,
            conflicts_with = "unpost",
            help = "Провести документ (РежимЗаписи Проведение)"
        )]
        post: bool,
        #[arg(
            long,
            help = "Отменить проведение документа (РежимЗаписи ОтменаПроведения)"
        )]
        unpost: bool,
        #[arg(
            long,
            conflicts_with_all = ["post", "unpost", "complete"],
            help = "Записать и стартовать бизнес-процесс (как кнопка «Старт» формы); стартован ли он — по ответу \
записи (строка not applied:, если нет)"
        )]
        start: bool,
        #[arg(
            long,
            conflicts_with_all = ["post", "unpost"],
            help = "Записать и выполнить задачу (как кнопка «Выполнено» формы); выполнена ли она — по ответу \
записи (строка not applied:, если нет)"
        )]
        complete: bool,
        #[arg(
            long = "dry-run",
            help = "Не записывать: войти, открыть форму (при этом выполняется код формы на сервере), описать и \
закрыть её и вывести изменения и тело запроса controller::write, которое ушло бы на сервер"
        )]
        dry_run: bool,
        #[arg(long, help = JSON_HELP)]
        json: bool,
        #[arg(
            long,
            value_name = "ОБЪЕКТ",
            value_parser = WriteTarget::parse_new,
            help = "Вид и имя объекта: <Вид>.<Имя>, например Справочник.Имя или Документ.Имя. \
Записываются справочники, документы, планы видов характеристик, счетов, видов расчета, планы обмена, \
бизнес-процессы и задачи, а также записи регистров сведений (РегистрСведений.Имя)"
        )]
        object: WriteTarget,
        #[arg(
            long,
            value_name = "ФОРМА",
            help = "Форма нового объекта вместо формы объекта по умолчанию: имя формы (ФормаСчетаНаТовары) или полное имя. \
Нужна, когда форма по умолчанию — выбор вида операции, а не форма объекта: отказ тогда перечисляет формы"
        )]
        form: Option<String>,
        #[arg(
            long = "param",
            value_name = "ИМЯ=ЗНАЧЕНИЕ",
            value_parser = FormParam::parse,
            help = "Параметр открытия формы: имя и значение, как у remote call --param; для нескольких повторите флаг"
        )]
        params: Vec<FormParam>,
        #[arg(
            long = "param-json",
            value_name = "ИМЯ=JSON",
            value_parser = FormParam::parse_json,
            help = "Параметр открытия формы: имя и значение в типизированном JSON, как у remote call --param-json, например \
ЗначенияЗаполнения={\"st\":{\"ВидОперации\":{\"enum\":[\"cfg:EnumRef.ВидыОпераций\",\"Товары\"]}}}"
        )]
        params_json: Vec<FormParam>,
    },
    #[command(
        about = "Изменить объект по ссылке через форму объекта или запись регистра сведений по ключу через форму записи, как тонкий клиент — ИЗМЕНЯЕТ ДАННЫЕ",
        after_help = concat!(
            "Войти на сервер, открыть форму объекта по ссылке, изменить реквизиты и строки табличных частей и \
записать объект через форму (logForm?cmd=call controller::write), затем закрыть форму. На сервер уходят только \
изменённые поля и всегда ВерсияДанных: если объект изменили после открытия формы, сервер отказывает. Проведённый \
документ с изменениями без --post/--unpost перепроводится (пометка на удаление снимает проведение), непроведённый \
записывается без проведения; без изменений документ записывается только с --post или --unpost, бизнес-процесс \
— с --start (запись и старт, как кнопка «Старт»), задача — с --complete (запись и выполнение, как кнопка \
«Выполнено»). Запись \
регистра сведений открывается по ключу (--ref РегистрСведений.Имя(Период=…; Измерение=…)) и записывается \
целиком, как её пишет тонкий клиент; изменение периода или измерения переносит запись на новый ключ; \
--delete удаляет её (misc?cmd=delete, как кнопка «Удалить» формы записи). Объект --delete удаляет сразу, без \
пометки, как команда «Удалить» списка: сервер проверяет право «Интерактивное удаление», выполняет ПередУдалением \
и не проверяет ссылки на объект. Записи регистров накопления и \
подчинённых регистратору пишет регистратор, а набор записей любого регистра — своя форма конфигурации с \
основным реквизитом-набором: --ref <Вид>.<Имя>.Форма.<Форма>(<отбор>) открывает её с параметром Отбор (у регистра, \
подчинённого регистратору, — Регистратор), --set <Реквизит>[N].Поле=…, --delete-row и --clear-table меняют записи, \
запись замещает набор отбора (проверка заполнения набора и код формы выполняются на сервере). Если запись \
отправлена, а ответ не получен или не разобран, команда сообщает, что итог неизвестен: прочитайте объект (remote object), \
прежде чем повторять. Код выхода: 0 — записано (или --dry-run), 1 — не записано, записано без части изменений \
(строки not applied:: сервер оставил прежний ТипЗначения, не стартовал процесс, не выполнил задачу) или ошибка до \
записи, 3 — запись отправлена, итог неизвестен (RESULT UNKNOWN), 4 — отказ по YELLOWCODE_READONLY (без --dry-run).\n\n\
ВНИМАНИЕ: команда ИЗМЕНЯЕТ ДАННЫЕ БАЗЫ. Запись выполняет на сервере код формы и объекта (ПередЗаписью, \
проверку заполнения, проведение) так же, как запись пользователем. Запускайте её только на тестовых базах и \
копиях; сначала проверьте изменения с --dry-run. Отмены записи нет.\n\n",
            tail!("  # Посмотреть изменения без записи
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)' --set Комментарий=Проверено --dry-run

  # Цена в первой строке, удалить вторую строку
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)' --set 'Товары[1].Цена=150' --delete-row 'Товары[2]'

  # Отменить проведение документа
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)' --unpost

  # Пометить элемент справочника на удаление; удалить его сразу
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Справочник.Номенклатура(<uuid>)' --mark-deletion
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Справочник.Номенклатура(<uuid>)' --delete

  # Тип значения вида характеристик: строка до 50 символов или номенклатура
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'ПланВидовХарактеристик.ВидыСвойств(<uuid>)' --set 'ТипЗначения=Строка(50), СправочникСсылка.Номенклатура'

  # Количество в первой записи движений документа через форму набора записей регистра
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'РегистрНакопления.ТоварныеЗапасы.Форма.ФормаНабора(Регистратор=Документ.ПриходТовара(<uuid>))' --set 'Набор[1].Количество=77'

  # Стартовать бизнес-процесс; выполнить задачу
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'БизнесПроцесс.Согласование(<uuid>)' --start
  yellowcode remote write http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Задача.ЗадачаИсполнителя(<uuid>)' --complete")
        )
    )]
    Write {
        #[command(flatten)]
        login: LoginArgs,
        #[arg(
            long = "set",
            value_name = "ПОЛЕ=ЗНАЧЕНИЕ",
            value_parser = Edit::parse_set,
            help = "Изменить реквизит: Поле=значение; ячейку строки табличной части: ТЧ[N].Поле=значение (N — \
номер строки, как его выводит remote object), ячейку новой строки: ТЧ[+N].Поле=значение (N — номер новой строки по \
порядку). Значение читается по типу поля: число 12.5, строка как есть, true/false, дата ГГГГ-ММ-ДД или \
ГГГГ-ММ-ДДTчч:мм:сс (время — чч:мм:сс), ссылка — uuid или <Вид>.<Имя>(<uuid>), перечисление — имя значения; \
пустое значение (Поле=) — пустое значение типа. Поле составного типа требует префикс, как у --param: s:, n:, \
d:, b:, u:, undef или ссылку. Поле типа ОписаниеТипов (ТипЗначения плана видов характеристик) — описание типов: \
Строка(50), Строка(10, Фиксированная), Число(15, 2), Число(10, 0, Неотрицательное), Дата, Дата(Время), Булево, \
<Вид>Ссылка.<Имя>, несколько через запятую. Имена — русские или английские, без учёта регистра. Для нескольких \
повторите флаг"
        )]
        set: Vec<Edit>,
        #[arg(
            long = "delete-row",
            value_name = "ТЧ[N]",
            value_parser = Edit::parse_delete,
            help = "Удалить строку N табличной части; для нескольких повторите флаг"
        )]
        delete_rows: Vec<Edit>,
        #[arg(
            long = "clear-table",
            value_name = "ТЧ",
            value_parser = Edit::parse_clear,
            help = "Очистить табличную часть (до добавления строк этой команды)"
        )]
        clear_tables: Vec<Edit>,
        #[arg(
            long,
            value_name = "ФАЙЛ",
            help = "Изменения в JSON (- — из stdin; пароль тогда только через --password-env): \
{\"set\":{\"Поле\":значение},\"tables\":{\"ТЧ\":{\"clear\":true,\"rows\":[{\"line\":2,\"set\":{…}},\
{\"line\":3,\"delete\":true},{\"add\":{…}}]}}}. Значение — строка (читается по типу поля, как в --set) или \
типизированный JSON --param-json. Флаги командной строки применяются после файла"
        )]
        data: Option<PathBuf>,
        #[arg(
            long,
            conflicts_with = "unpost",
            help = "Провести документ (РежимЗаписи Проведение)"
        )]
        post: bool,
        #[arg(
            long,
            help = "Отменить проведение документа (РежимЗаписи ОтменаПроведения)"
        )]
        unpost: bool,
        #[arg(
            long,
            conflicts_with_all = ["post", "unpost", "complete"],
            help = "Записать и стартовать бизнес-процесс (как кнопка «Старт» формы); стартован ли он — по ответу \
записи (строка not applied:, если нет)"
        )]
        start: bool,
        #[arg(
            long,
            conflicts_with_all = ["post", "unpost"],
            help = "Записать и выполнить задачу (как кнопка «Выполнено» формы); выполнена ли она — по ответу \
записи (строка not applied:, если нет)"
        )]
        complete: bool,
        #[arg(
            long = "dry-run",
            help = "Не записывать: войти, открыть форму (при этом выполняется код формы на сервере), описать и \
закрыть её и вывести изменения и тело запроса controller::write, которое ушло бы на сервер"
        )]
        dry_run: bool,
        #[arg(long, help = JSON_HELP)]
        json: bool,
        #[arg(
            long = "ref",
            value_name = "ССЫЛКА",
            value_parser = WriteTarget::parse_existing,
            help = "Ссылка на объект: cfg:<Вид>Ref.<Имя>(<uuid>) или <Вид>.<Имя>(<uuid>), как у remote object; \
запись регистра сведений — по ключу: РегистрСведений.<Имя>(<Поле>=<значение>; …), поля — период и все измерения \
(русские или английские имена), значения читаются по типу поля, как у --set; значение с ; или скобкой — в \
двойных кавычках (кавычка внутри удваивается); набор записей регистра — через форму конфигурации с основным \
реквизитом-набором и его отбор: <Вид>.<Имя>.Форма.<Форма>(Регистратор=Документ.<Имя>(<uuid>)), строки набора — \
<Реквизит>[N].Поле в --set, --delete-row, --clear-table"
        )]
        reference: WriteTarget,
        #[arg(
            long = "mark-deletion",
            conflicts_with = "unmark_deletion",
            help = "Пометить объект на удаление (ПометкаУдаления = Истина)"
        )]
        mark_deletion: bool,
        #[arg(long = "unmark-deletion", help = "Снять пометку удаления")]
        unmark_deletion: bool,
        #[arg(
            long = "delete",
            visible_alias = "delete-record",
            conflicts_with_all = ["set", "delete_rows", "clear_tables", "data", "post", "unpost", "start", "complete", "mark_deletion", "unmark_deletion"],
            help = "Удалить объект --ref сразу, без пометки (как команда «Удалить» списка: misc?cmd=delete; нужно право \
«Интерактивное удаление», ссылки на объект не проверяются, подчинённые элементы группы и движения документа \
удаляются), или запись регистра сведений по ключу (как кнопка «Удалить» формы записи); с --dry-run форма объекта \
открывается и закрывается, запрос не отправляется"
        )]
        delete_record: bool,
    },
    #[command(
        about = "Открыть форму (обработки, отчёта, общую, объекта), показать её реквизиты, команды и серверные методы; с --command, --event или --call — выполнить команду, обработчик события или серверный метод формы",
        group = clap::ArgGroup::new("target").required(true).multiple(true).args(["form", "reference"]),
        after_help = concat!(
            "Войти на сервер, открыть форму (logForm?cmd=query): по имени (--form), или форму объекта по \
ссылке (--ref; с --form — эту форму объекта), и показать её реквизиты со значениями, серверные методы модуля формы \
(&НаСервере — server, &НаСервереБезКонтекста — server without context) и команды формы: server — команда \
выполняется на сервере (её обработчик — серверный метод формы, или клиентский обработчик только вызывает один \
серверный метод без параметров), client — обработчик выполняется на клиенте; у неё перечислены серверные методы, \
которые вызывает обработчик. Клиентский обработчик читается в клиентской части модуля формы (modules/src). Форма \
закрывается в конце (processFormsClose).\n\n\
Модуль формы (module:) — его имя и id частей (module part: client — клиентская часть, ext='3'; out of context — \
внеконтекстная, ext='4'); их текст пишет remote modules --out <каталог> --id <id>. Обработчики событий формы и её \
элементов (logForm?cmd=elements) печатаются строками event: [Элемент.]Событие -> Обработчик (server, client или not \
known с причиной), с серверными методами, которые вызывает клиентский обработчик: методы формы и Модуль.Метод \
серверных общих модулей — прямо, через клиентские процедуры модуля формы и клиентских общих модулей (их текст \
читается modules/src), через процедуры, названные строкой (ПодключитьОбработчикОжидания(\"Имя\", …), \
Новый ОписаниеОповещения(\"Имя\", ЭтотОбъект или общий модуль)); код читается, как его компилирует тонкий клиент \
(ветки #Если других контекстов не учитываются). Так видно действия, которые выполняются не командой, а событием — \
сменой страницы, окончанием ввода. Колонка таблицы названа путём Таблица.Колонка (по данным колонки), с именем \
элемента (item …). У смены страницы, на которой лежит поле табличного документа, строка report: называет \
серверный метод, который обработчик зовёт в ветке этой страницы, и готовую команду remote report … --call <метод> \
--attribute <реквизит> (по клиентскому коду; что метод меняет, показывает remote form --call). Обработчик \
расширения помечен extension After или Around.\n\n\
--event Элемент.Событие (колонка — Таблица.Колонка.Событие, событие формы — Событие; событие — по русскому или \
английскому имени, как в строках event:) выполняет клиентский обработчик события здесь, как --command: платформа \
сначала ставит состояние (новая страница --page — текущая страница группы; у колонки — текущая колонка таблицы, если \
у таблицы есть текущая строка: --current Таблица=N или Таблица[N]; Таблица.Колонка.Выбор — выбор строки таблицы в этой \
колонке), затем зовёт обработчик с параметрами события: \
Элемент — объект элемента, ТекущаяСтраница — страница --page, Текст — текст --text (ОкончаниеВводаТекста, \
АвтоПодбор), СтандартнаяОбработка — Истина, Отказ и прочие флаги — Ложь, ДанныеВыбора и ПараметрыПолученияДанных — \
Неопределено (ПриИзменении, ПриСменеСтраницы, ОкончаниеВводаТекста, АвтоПодбор, Открытие, Очистка, НачалоВыбора, \
НачалоВыбораИзСписка, Нажатие, Регулирование, ПриНачалеРедактирования, ПриОкончанииРедактирования, \
ПередУдалением, ПослеУдаления, ПриАктивизацииСтроки/Поля/Ячейки; другое событие — только обработчик с одним \
параметром Элемент). Значение, которое пользователь вводит до события (ПриИзменении), задаёт --set перед --event, \
также ячейка строки: Таблица[N].Колонка=значение. Серверный обработчик, обработчик, которого нет в модуле, и событие с \
несколькими обработчиками (расширение) — отказ до вызова. Объект событием не записывается. --page и --text относятся \
к ближайшему --event перед ними.\n\n\
Табличные документы формы, которые изменили вызовы (как СформироватьОтчет при смене страницы), читаются до закрытия \
формы и печатаются строками document: (первые 200 строк, как их печатает remote report; весь документ — remote report \
с теми же --form/--ref и --call); --no-documents их не читает.\n\n\
--command выполняет команду. Клиентский обработчик исполняется здесь, как в тонком клиенте: реквизиты формы — \
данные открытой формы, присвоенные кодом значения уходят на сервер со следующим вызовом; серверные методы формы \
(logForm?cmd=call, callWOContext), методы серверных общих модулей (modules/call) и клиентские общие модули — как у \
тонкого клиента; то, что показалось бы пользователю (ПоказатьПредупреждение, Состояние, Сообщить…), печатается \
(shown:). Вопросы и ввод (Вопрос, ПоказатьВопрос, ВвестиЧисло, ВвестиСтроку, ВвестиДату, ВвестиЗначение и их \
Показать…) получают ответы флагов --answer (по порядку) и --answer-for (по тексту), колбэк немодального диалога \
вызывается с ответом (dialog:); диалог без ответа останавливает код (код выхода 4), если --unanswered не задаёт \
default или timeout. ОткрытьФорму, ПолучитьФорму и ОткрытьФормуМодально открывают форму на сервере (logForm?cmd=query \
с параметрами), её клиентский код исполняется здесь: ПриОткрытии, Закрыть, ОповеститьОВыборе и ОбработкаВыбора \
владельца, Оповестить и ОбработкаОповещения открытых форм, колбэк закрытия (form …:); отказ сервера открыть форму — \
Неопределено. Действия в открытой кодом форме — после обработчика команды (модальной — внутри вызова): --in-form \
<форма> и следующий за ним --command, --close [значение] или --choose <значение>, изменения --set перед ним — в этой \
форме. Незакрытые формы в конце перечисляются и закрываются на сервере. ТекущаяДата — часы и часовой пояс этой \
машины. То, что клиент без пользователя не может (файлы клиента, COM, ЗапуститьПриложение, внешние компоненты), — \
исключение кода с модулем и строкой; не пойманное — код выхода 5. Элементы формы и \
коллекции данных формы код меняет здесь: свойства элементов (Видимость, Доступность, ТолькоПросмотр, Заголовок, \
Пометка, СписокВыбора, ОтборСтрок) уходят на сервер со следующим вызовом, текущий элемент, страница, строка и \
выделенные строки — состояние формы в каждом вызове, строки таблиц значений, табличных частей и деревьев (Добавить, \
Вставить, Удалить, Очистить, Сдвинуть) — изменения данных формы; после вызовов печатаются изменения элементов \
(item:) и текущее состояние (current:). Что клиент не поддерживает (прочие методы формы, \
Элементы.Добавить, табличный документ, ТекущиеДанные строки динамического списка вне порции открытия) — отказ до первого \
вызова, если это видно по коду обработчика, иначе остановка кода в этом месте (client refused:) с модулем и строкой. \
Колбэки — как у тонкого клиента без цикла событий: ВыполнитьОбработкуОповещения вызывает процедуру описания сразу; \
колбэк предупреждения, продолжение кода Асинх-метода после Ждать и обработчики ожидания (ПодключитьОбработчикОжидания) \
выполняются после обработчика команды, обработчики ожидания — по своему сроку, по часам (callback:). Ошибка в колбэке \
приходит вызывающему коду как «Непредвиденная ошибка», а печатается исходный текст с модулем и строкой (callback \
failed:). Команда закончена, когда ждать нечего или ближайший срок дальше --idle-horizon: оставшиеся обработчики — \
работа сеанса, они печатаются (idle left:) и не выполняются; --idle skip не ждёт (idle skipped:), --idle refuse \
отказывает; пока подключён обработчик УведомленияКлиента, команда ждёт уведомления ещё --notification-wait секунд; \
--timeout, --max-idle-runs и --max-callbacks ограничивают команду (отказ, client refused:). \
Перед первым клиентским обработчиком клиент стартует, как тонкий клиент (--client-start auto, строки client: start): \
обработчики ПередНачаломРаботыСистемы и ПриНачалеРаботыСистемы модуля приложения с их колбэками и формами; \
экспортные переменные модуля приложения (ПараметрыПриложения у БСП) живут, пока работает клиент, и видны \
клиентским модулям; ПовтИсп общих модулей (cached в modules/defs) применяется: клиентский модуль на время сеанса \
не вычисляет функцию с теми же параметрами второй раз, вызов серверного модуля на время сеанса не уходит второй раз. \
Старт, который не закончился, — предупреждение (обработчики идут без него); --client-start on стартует до \
открытия формы, и тогда незаконченный старт — ошибка; off не стартует и не читает модуль приложения. \
--call вызывает серверный метод формы с параметрами --param/--param-json \
(метод &НаСервереБезКонтекста — через logForm?cmd=callWOContext, без данных формы). Вызовов может быть несколько: \
они выполняются в одной открытой форме по порядку флагов, как нажатия кнопок пользователем; --param относится к \
ближайшему --call перед ним. Изменения данных формы (--set, --set-json, --delete-row, --clear-table) делаются перед \
ближайшим вызовом после них, как их делает пользователь: Реквизит=значение (реквизит формы), Объект.Поле=значение \
(поле главного реквизита; Поле= без Объект. — если у формы нет реквизита с этим именем), строки табличной части \
главного реквизита (Объект.ТЧ[N].Поле=значение или ТЧ[N].Поле=…) и реквизита-таблицы значений \
(Таблица[N].Колонка=значение); N — номер строки в данных формы перед этим вызовом, ТЧ[+N] — новая строка. Значение \
читается по типу, как у remote write --set; стандартный период — ГГГГ-ММ-ДД..ГГГГ-ММ-ДД или вариант (ThisYear, \
LastMonth…); список значений и другие значения своего типа — --set-json в типизированном JSON, как у --param-json. \
Перед клиентским обработчиком (--command с клиентским обработчиком, --event) ячейки строк ставятся в данных формы \
на клиенте и уходят на сервер со следующим вызовом; добавление, удаление и очистка строк перед ним — отказ. \
Значение, которое клиентский код присваивает полю одного типа, приводится к типу, как это делает платформа: \
Неопределено — пустое значение типа, число — округление до точности поля. \
После каждого вызова печатаются сделанные изменения (set:), изменённые реквизиты (было -> стало, строки, которые \
вернул сервер), возвращаемое значение функции и сообщения пользователю (/e1cib/messages); ссылки — с \
представлениями. После исключения в методе данные формы перечитываются (logForm?cmd=synchException): печатается, \
что метод успел изменить (changed (after the exception):), следующие вызовы не выполняются (not run:). Код \
выхода: 0 — выполнено, 1 — ошибка, исключение на сервере (failed:) или отказ вызова до отправки (refused:), исключение, которое клиентский код не поймал, или его остановка (client \
failed:, client refused:), 3 — вызов отправлен, итог неизвестен (RESULT UNKNOWN), 4 — клиентскому коду нужен ответ \
на вопрос, ввод или закрытие модальной формы либо отказ по YELLOWCODE_READONLY, 5 — код дошёл до того, что клиент без пользователя не может.\n\n\
ВНИМАНИЕ: открытие формы, --command, --event и --call выполняют код конфигурации на сервере, как у пользователя, нажавшего \
кнопку: метод формы может записывать данные базы, писать файлы, обращаться к внешним системам. Изменения \
реквизитов формы сами объект не записывают. Вызывайте только команды и методы, про которые известно, что они только \
читают, или работайте на копии базы. При YELLOWCODE_READONLY команда с --command, --event, --call, --init-call или \
--client-start on отказывает до входа (код 4).\n\n",
            init_help!(),
            tail!("  # Реквизиты, серверные методы и команды формы обработки
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --form Обработка.Проба.Форма

  # Задать реквизит и выполнить команду
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --form Обработка.Проба.Форма --set Объект.Число1=2 --command Сложить

  # Журнал регистрации: форма встроенной обработки платформы и её серверная процедура заполнения
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD \\
    --form ExternalDataProcessor.StandardEventLog.Form --ext-proc v8res://mngbase/StandardEventLog.epf --call FillJournalList

  # События формы документа (смена страницы, окончание ввода) и метод, который строит отчёт на закладке
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)'
  yellowcode remote report http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Документ.Счет(<uuid>)' \\
    --call СформироватьОтчет --attribute Отчет

  # Команда формы элемента справочника
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --ref 'Справочник.Задачи(<uuid>)' --command Пересчитать

  # Серверная функция формы с параметрами, в JSON
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --form Обработка.Проба.Форма --call РассчитатьНаСервере --param n:7 --param s:x --json

  # Строки таблицы значений и табличной части, период, список значений, два вызова подряд
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --form Обработка.Проба.Форма --set 'Таблица[+1].Имя=а' \\
    --set 'Таблица[2].Количество=5' --delete-row 'Объект.Строки[1]' --set Период=2026-01-01..2026-03-31 \\
    --set-json 'Список={\"vl\":{\"items\":[{\"value\":\"а\"}]}}' --command Посчитать --command Посчитать

  # Ответы на вопросы клиентского кода и выбор во второй форме, которую он открыл
  yellowcode remote form http://server/base --user Администратор --password-env YC_PASSWORD --form Обработка.Проба.Форма --command Подобрать \\
    --answer yes --answer-for 'Количество=5' --in-form ФормаВыбора --choose 'Значение'")
        )
    )]
    Form {
        #[command(flatten)]
        login: LoginArgs,
        #[command(flatten)]
        init: InitArgs,
        #[arg(
            long,
            value_name = "ИМЯ_ФОРМЫ",
            help = "Полное имя формы, например Обработка.Проба.Форма (основная форма) или Обработка.Проба.Форма.Форма; \
с --ref — форма объекта этой ссылки"
        )]
        form: Option<String>,
        #[arg(
            long = "ref",
            value_name = "ССЫЛКА",
            value_parser = ObjectRef::parse,
            help = "Ссылка на объект: cfg:<Вид>Ref.<Имя>(<uuid>) или <Вид>.<Имя>(<uuid>), как у remote object; без --form \
открывается его форма объекта"
        )]
        reference: Option<ObjectRef>,
        #[arg(
            long = "ext-proc",
            value_name = "АДРЕС",
            value_parser = parse_ext_proc,
            requires = "form",
            conflicts_with = "reference",
            help = "Адрес встроенной обработки платформы (только v8res://…), чья форма --form открывается: \
--form ExternalDataProcessor.<Имя>.Form"
        )]
        ext_proc: Option<String>,
        #[arg(
            long = "set",
            value_name = "РЕКВИЗИТ=ЗНАЧЕНИЕ",
            value_parser = Edit::parse_set,
            help = "Изменение данных формы перед ближайшим вызовом после флага: Реквизит=значение, \
Объект.Поле=значение, ячейка строки ТЧ[N].Поле=значение (табличная часть главного реквизита — Объект.ТЧ или ТЧ, \
реквизит-таблица значений — Таблица) или новой строки ТЧ[+N].Поле=значение; для нескольких повторите флаг"
        )]
        set: Vec<Edit>,
        #[arg(
            long = "set-json",
            value_name = "РЕКВИЗИТ=JSON",
            value_parser = FormEdit::parse_json,
            help = "Значение реквизита формы в типизированном JSON, как у --param-json (список значений, ссылка…), \
перед ближайшим вызовом после флага"
        )]
        set_json: Vec<FormEdit>,
        #[arg(
            long = "delete-row",
            value_name = "ТЧ[N]",
            value_parser = Edit::parse_delete,
            help = "Удалить строку N табличной части или таблицы значений перед ближайшим вызовом после флага"
        )]
        delete_rows: Vec<Edit>,
        #[arg(
            long = "clear-table",
            value_name = "ТЧ",
            value_parser = Edit::parse_clear_path,
            help = "Очистить табличную часть или таблицу значений перед ближайшим вызовом после флага"
        )]
        clear_tables: Vec<Edit>,
        #[arg(
            long,
            value_name = "КОМАНДА",
            conflicts_with = "list",
            help = "Выполнить команду формы (серверную или с клиентским обработчиком); \
для нескольких вызовов повторите флаг"
        )]
        command: Vec<String>,
        #[arg(
            long = "event",
            value_name = "ЭЛЕМЕНТ.СОБЫТИЕ",
            conflicts_with = "list",
            help = "Выполнить клиентский обработчик события элемента (Элемент.Событие, колонка — Таблица.Колонка.Событие) \
или формы (Событие), как его вызывает платформа: событие — по русскому или английскому имени (строки event: формы); \
параметры события — по платформе: элемент, страница (--page), текст (--text); для нескольких повторите флаг"
        )]
        event: Vec<String>,
        #[arg(
            long = "page",
            value_name = "СТРАНИЦА",
            requires = "event",
            help = "Новая страница смены страницы (ПриСменеСтраницы) ближайшего --event перед флагом: имя страницы группы"
        )]
        page: Vec<String>,
        #[arg(
            long = "text",
            value_name = "ТЕКСТ",
            requires = "event",
            help = "Набранный текст окончания ввода (ОкончаниеВводаТекста, АвтоПодбор) ближайшего --event перед флагом"
        )]
        text: Vec<String>,
        #[arg(
            long = "no-documents",
            help = "Не читать и не выводить табличные документы, которые изменили вызовы (document:)"
        )]
        no_documents: bool,
        #[arg(
            long,
            value_name = "МЕТОД",
            conflicts_with = "list",
            help = "Вызвать серверный метод формы (&НаСервере или &НаСервереБезКонтекста) с параметрами; \
для нескольких вызовов повторите флаг"
        )]
        call: Vec<String>,
        #[arg(
            long = "param",
            value_name = "ЗНАЧЕНИЕ",
            value_parser = Param::parse,
            requires = "call",
            help = "Параметр ближайшего --call перед флагом, как у remote call --param; для нескольких повторите \
флаг, по порядку"
        )]
        params: Vec<Param>,
        #[arg(
            long = "param-json",
            value_name = "JSON",
            value_parser = Param::parse_json,
            requires = "call",
            help = "Параметр ближайшего --call перед флагом в типизированном JSON, как у remote call --param-json"
        )]
        params_json: Vec<Param>,
        #[command(flatten)]
        interactive: Box<InteractiveArgs>,
        #[arg(
            long = "current",
            value_name = "ТАБЛИЦА=СТРОКА",
            value_parser = Selection::parse_current,
            conflicts_with = "list",
            help = "Текущая строка таблицы формы перед первым вызовом (после открытия формы), как её выбрал бы \
пользователь: номер строки коллекции (Таблица=1 или Таблица[1]; в дереве 1.2 — вторая подчинённая первой), у таблицы \
динамического списка — ссылка; строка становится и выделенной; для нескольких таблиц повторите флаг"
        )]
        current: Vec<Selection>,
        #[arg(
            long = "select",
            value_name = "ТАБЛИЦА=N,M",
            value_parser = Selection::parse_select,
            conflicts_with = "list",
            help = "Выделенные строки таблицы формы перед первым вызовом (ВыделенныеСтроки): номера строк через \
запятую или ссылки; после --current той же таблицы заменяет её выделение"
        )]
        select: Vec<Selection>,
        #[arg(
            long,
            help = "Только показать реквизиты, серверные методы и команды формы (так же без --command, --event и --call)"
        )]
        list: bool,
        #[arg(
            long = "no-presentations",
            help = "Не запрашивать представления ссылок и значений перечислений (misc?cmd=refs)"
        )]
        no_presentations: bool,
        #[arg(
            long,
            value_enum,
            default_value = "wait",
            value_name = "РЕЖИМ",
            help = "Обработчики ожидания клиентского кода, которым нужно ждать: wait — ждать их срока по часам, \
skip — не ждать (перечислить и закончить команду), refuse — отказ команды"
        )]
        idle: IdleArg,
        #[arg(
            long = "client-start",
            value_enum,
            default_value = "auto",
            value_name = "РЕЖИМ",
            help = "Старт клиента — обработчики ПередНачаломРаботыСистемы и ПриНачалеРаботыСистемы модуля приложения, \
как их выполняет тонкий клиент: auto — перед первым клиентским обработчиком (--command, --event; после открытия формы; старт, \
который не закончился, — предупреждение, обработчики идут без него), on — до открытия формы (не закончился — ошибка \
команды), off — не выполнять (модуль приложения не читается, его переменные клиентскому коду недоступны)"
        )]
        client_start: StartArg,
        #[arg(
            long = "idle-horizon",
            value_name = "СЕКУНД",
            default_value_t = 15.0,
            value_parser = parse_seconds,
            help = "Обработчик ожидания со сроком дальше этого после конца очереди — работа сеанса: \
не выполняется, перечисляется (idle left:)"
        )]
        idle_horizon: f64,
        #[arg(
            long = "notification-wait",
            value_name = "СЕКУНД",
            default_value_t = 15.0,
            value_parser = parse_seconds,
            help = "Сколько ждать уведомления сервера (УведомленияКлиента) после конца очереди, пока подключён его \
обработчик; без обработчика команда не ждёт"
        )]
        notification_wait: f64,
        #[arg(
            long,
            value_name = "СЕКУНД",
            default_value_t = 600.0,
            value_parser = parse_seconds,
            help = "Предел времени клиентского кода одной команды вместе с ожиданием обработчиков"
        )]
        timeout: f64,
        #[arg(
            long = "max-idle-runs",
            value_name = "N",
            default_value_t = 200,
            help = "Предел срабатываний обработчиков ожидания одного имени за команду"
        )]
        max_idle_runs: u32,
        #[arg(
            long = "max-callbacks",
            value_name = "N",
            default_value_t = 10000,
            help = "Предел задач очереди клиентского кода за команду (колбэки, обработчики ожидания, продолжения после Ждать)"
        )]
        max_callbacks: u64,
        #[arg(long, help = JSON_HELP)]
        json: bool,
        /// The order of the flags of the calls and their changes (`with_order`); none: as given, one call.
        #[arg(skip)]
        order: Option<Vec<(usize, &'static str)>>,
    },
    #[command(
        about = "Скачать конфигурацию с сервера 1С по /S в файл CF, как «Сохранить конфигурацию в файл» Конфигуратора",
        after_help = CF_HELP
    )]
    Cf {
        #[command(flatten)]
        server: CfServerArgs,
        #[arg(
            long,
            value_name = "ФАЙЛ",
            help = "Записать конфигурацию в этот файл CF"
        )]
        out: PathBuf,
        #[arg(
            long,
            value_enum,
            value_name = "ВИД",
            default_value = "main",
            help = "main — основная конфигурация вместе с изменениями, не сохранёнными в базу данных (как /DumpCfg); \
db — конфигурация базы данных (как /DumpDBCfg)"
        )]
        view: CfViewArg,
        #[arg(
            long,
            help = "Заменить существующий файл --out (без флага команда отказывает до подключения; при YELLOWCODE_READONLY с --force отказывает до подключения, код 4)"
        )]
        force: bool,
        /// The block asked of every `read`, in bytes (service setting).
        #[arg(long, value_name = "БАЙТ", hide = true)]
        read_block: Option<u64>,
        #[arg(
            long,
            value_enum,
            value_name = "ХРАНЕНИЕ",
            help = "Где база хранит таблицы: dbms — СУБД (кластер; по умолчанию), file — файловая база (ibsrv). \
Влияет только на базу с остатками динамического обновления: поле storage_ver заголовка CF и раскладку страниц"
        )]
        storage: Option<CfStorageArg>,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Показать расширения конфигурации на сервере 1С по /S: имя, синоним, назначение, активность, поколение, версия",
        after_help = EXTENSIONS_HELP
    )]
    Extensions {
        #[command(flatten)]
        server: ExtServerArgs,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Скачать расширение конфигурации с сервера 1С по /S в файл CFE, как /DumpCfg -Extension",
        after_help = CFE_HELP
    )]
    Cfe {
        #[command(flatten)]
        server: ExtServerArgs,
        #[arg(
            long,
            value_name = "ИМЯ",
            help = "Имя расширения (регистр букв не важен); список — yellowcode remote extensions"
        )]
        name: String,
        #[arg(
            long,
            value_name = "ФАЙЛ",
            help = "Записать расширение в этот файл CFE"
        )]
        out: PathBuf,
        #[arg(
            long,
            value_enum,
            value_name = "ВИД",
            default_value = "applied",
            help = "applied — применённая версия расширения (как /DumpCfg -Extension); saved — сохранённая, \
но ещё не применённая версия"
        )]
        view: CfeViewArg,
        #[arg(
            long,
            help = "Заменить существующий файл --out (без флага команда отказывает до подключения; при YELLOWCODE_READONLY с --force отказывает до подключения, код 4)"
        )]
        force: bool,
        /// The block asked of every `read`, in bytes (service setting).
        #[arg(long, value_name = "БАЙТ", hide = true)]
        read_block: Option<u64>,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Выгрузить информационную базу с сервера 1С по /S в файл DT, как /DumpIB Конфигуратора",
        after_help = DT_HELP
    )]
    Dt {
        #[command(flatten)]
        server: CfServerArgs,
        #[arg(long, value_name = "ФАЙЛ", help = "Записать выгрузку в этот файл DT")]
        out: PathBuf,
        #[arg(
            long,
            help = "Заменить существующий файл --out (без флага команда отказывает до подключения; при YELLOWCODE_READONLY с --force отказывает до подключения, код 4)"
        )]
        force: bool,
        #[arg(
            long,
            value_name = "СЕКУНДЫ",
            value_parser = AnswerTimeout::parse,
            help = "Сколько ждать начала ответа на выгрузку, в секундах: сервер молчит, пока не запишет DT у себя; \
                    0 — без ограничения (по умолчанию)"
        )]
        dump_timeout: Option<AnswerTimeout>,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
    #[command(
        about = "Журнал регистрации базы: события по отбору (последние N) или значения для отборов",
        after_help = concat!(
            "Войти на сервер и прочитать журнал регистрации так, как его показывает штатный просмотр управляемого \
клиента: открыть форму встроенной обработки платформы (ExternalDataProcessor.StandardEventLog.Form, \
v8res://mngbase/StandardEventLog.epf), задать отбор (SetFilterItems), заполнить список (FillJournalList) и закрыть \
форму. Код конфигурации не вызывается, работает на любой базе; нужен пользователь с правом «Журнал регистрации» \
(ЖурналРегистрации), без него сервер отказывает открыть форму — ошибка «no right «Журнал регистрации»».\n\n\
Выдаются ПОСЛЕДНИЕ --limit событий отбора (по умолчанию 200, как у формы; 0 — все) по возрастанию даты: первая \
строка — самая старая из них. Весь журнал за период — --limit 0 с --from/--to. Даты — местное время сервера, обе \
границы включительно, до секунды: ГГГГ-ММ-ДД или ГГГГ-ММ-ДДTчч:мм:сс; дата без времени в --to — конец этого дня. \
Флаги отбора складываются по И, повторы одного флага — по ИЛИ. Как и форма, без --event журнал не выдаёт \
транзакционные события (_$Transaction$_.Begin/Commit/Rollback); --transactions выдаёт и их (отбор по всем событиям \
журнала, значения берутся у сервера).\n\n\
Таблица: дата, уровень, событие (представление), пользователь, компьютер, приложение (представление), метаданные \
(представление), данные (представление), комментарий, сеанс, транзакция (статус и номер). --json — все 26 полей \
строки формы с английскими именами (Date, Level, Event — внутреннее имя события, EventPresentation, UserName, \
User — uuid пользователя, Data — типизированный JSON, как у remote call --param-json, …).\n\n\
--values [КОЛОНКИ] вместо событий выводит значения, которые есть в журнале для отборов: пользователи (uuid и \
имя), события (имя и представление), приложения, компьютеры, метаданные, рабочие серверы, порты, разделение данных. \
Колонки через запятую: User, Event, ApplicationName, Computer, Metadata, ServerName, Port, SyncPort, \
SessionDataSeparation; без значения — все. Уровни и статусы транзакций — постоянные списки (--level, \
--transaction-status).\n\n",
            tail!("  # Последние 200 событий
  yellowcode remote eventlog http://server/base --user Администратор --password-env YC_PASSWORD

  # Ошибки и предупреждения пользователя за день, в JSON
  yellowcode remote eventlog http://server/base --user Администратор --password-env YC_PASSWORD \\
    --from 2026-11-30 --to 2026-11-30 --level error --level warning --user-name Иванов --json

  # Весь журнал периода с транзакционными событиями
  yellowcode remote eventlog http://server/base --user Администратор --password-env YC_PASSWORD \\
    --from 2026-11-01 --to 2026-11-30T23:59:59 --limit 0 --transactions --json > log.json

  # Добавление элементов справочника и события без пользователя
  yellowcode remote eventlog http://server/base --user Администратор --password-env YC_PASSWORD \\
    --event '_$Data$_.New' --metadata Справочник.Номенклатура
  yellowcode remote eventlog http://server/base --user Администратор --password-env YC_PASSWORD --user-name ''

  # Значения для отборов: пользователи и события
  yellowcode remote eventlog http://server/base --user Администратор --password-env YC_PASSWORD --values User,Event")
        )
    )]
    Eventlog {
        #[command(flatten)]
        login: LoginArgs,
        #[command(flatten)]
        filter: EventLogFilterArgs,
        #[arg(
            long,
            value_name = "N",
            default_value_t = EVENTLOG_DEFAULT_LIMIT,
            help = "Сколько последних событий отбора выдать (по возрастанию даты); 0 — все"
        )]
        limit: u64,
        #[arg(
            long,
            conflicts_with = "events",
            help = "Выдать и транзакционные события (_$Transaction$_.*), которые форма без отбора по событию не \
показывает: отбор по всем событиям журнала"
        )]
        transactions: bool,
        #[arg(
            long,
            value_name = "КОЛОНКИ",
            num_args = 0..=1,
            default_missing_value = "",
            value_parser = parse_eventlog_columns,
            conflicts_with_all = ["limit", "transactions", "from", "to", "user_names", "events", "levels", "apps",
                "computers", "servers", "metadata", "comment", "sessions", "transaction_statuses", "data"],
            help = "Вместо событий — значения для отборов по колонкам через запятую (User, Event, ApplicationName, \
Computer, Metadata, ServerName, Port, SyncPort, SessionDataSeparation); без значения — все колонки"
        )]
        values: Option<EventLogColumns>,
        #[arg(long, help = JSON_HELP)]
        json: bool,
    },
}

/// The filter of `eventlog`.
#[derive(clap::Args)]
pub(crate) struct EventLogFilterArgs {
    #[arg(
        long,
        value_name = "ДАТА",
        value_parser = parse_eventlog_from,
        help = "Начало периода, включительно: ГГГГ-ММ-ДД или ГГГГ-ММ-ДДTчч:мм:сс, местное время сервера"
    )]
    from: Option<Date>,
    #[arg(
        long,
        value_name = "ДАТА",
        value_parser = parse_eventlog_to,
        help = "Конец периода, включительно: ГГГГ-ММ-ДДTчч:мм:сс или ГГГГ-ММ-ДД (до конца дня), местное время сервера"
    )]
    to: Option<Date>,
    #[arg(
        long = "user-name",
        id = "user_names",
        value_name = "ИМЯ",
        help = "Пользователь информационной базы по имени; '' — события без пользователя. Для нескольких повторите флаг"
    )]
    user_names: Vec<String>,
    #[arg(
        long = "event",
        id = "events",
        value_name = "ИМЯ",
        help = "Событие по внутреннему имени: _$Data$_.New, _$Session$_.Start, имя события конфигурации (имена — \
--values Event). Для нескольких повторите флаг"
    )]
    events: Vec<String>,
    #[arg(
        long = "level",
        id = "levels",
        value_name = "УРОВЕНЬ",
        value_parser = parse_eventlog_level,
        help = "Уровень: error, warning, information, note (или Ошибка, Предупреждение, Информация, Примечание). \
Для нескольких повторите флаг"
    )]
    levels: Vec<EventLevel>,
    #[arg(
        long = "app",
        id = "apps",
        value_name = "ИМЯ",
        help = "Приложение по внутреннему имени: 1CV8C (тонкий клиент), WebClient, BackgroundJob, Designer… (имена — \
--values ApplicationName). Для нескольких повторите флаг"
    )]
    apps: Vec<String>,
    #[arg(
        long = "computer",
        id = "computers",
        value_name = "ИМЯ",
        help = "Компьютер. Для нескольких повторите флаг"
    )]
    computers: Vec<String>,
    #[arg(
        long = "server",
        id = "servers",
        value_name = "ИМЯ",
        help = "Рабочий сервер. Для нескольких повторите флаг"
    )]
    servers: Vec<String>,
    #[arg(
        long = "metadata",
        id = "metadata",
        value_name = "ПОЛНОЕ_ИМЯ",
        help = "Объект метаданных по полному имени на языке конфигурации: Справочник.Номенклатура. Для нескольких \
повторите флаг"
    )]
    metadata: Vec<String>,
    #[arg(
        long,
        value_name = "ТЕКСТ",
        help = "Часть комментария, без учёта регистра"
    )]
    comment: Option<String>,
    #[arg(
        long = "session",
        id = "sessions",
        value_name = "НОМЕР",
        help = "Номер сеанса. Для нескольких повторите флаг"
    )]
    sessions: Vec<u64>,
    #[arg(
        long = "transaction-status",
        id = "transaction_statuses",
        value_name = "СТАТУС",
        value_parser = parse_eventlog_transaction,
        help = "Статус транзакции: committed, rolled-back, unfinished, not-applicable (или Зафиксирована, Отменена, \
НеЗавершена, НетТранзакции). Для нескольких повторите флаг"
    )]
    transaction_statuses: Vec<TransactionStatus>,
    #[arg(
        long = "data-json",
        id = "data",
        value_name = "JSON",
        value_parser = Param::parse_json,
        help = "Данные события — значение в типизированном JSON, как у remote call --param-json, например \
'{\"ref\":[\"cfg:CatalogRef.Номенклатура\",\"<uuid>\"]}'"
    )]
    data: Option<Param>,
}

impl EventLogFilterArgs {
    fn filter(self) -> EventFilter {
        EventFilter {
            start: self.from,
            end: self.to,
            users: self.user_names,
            events: self.events,
            levels: self.levels,
            applications: self.apps,
            computers: self.computers,
            servers: self.servers,
            metadata: self.metadata,
            transaction_statuses: self.transaction_statuses,
            sessions: self.sessions,
            comment: self.comment,
            data: self.data.map(Param::into_value),
        }
    }
}

fn parse_eventlog_date(s: &str, time: &str) -> Result<Date, String> {
    let full = if s.len() == 10 {
        format!("{s}T{time}")
    } else {
        s.to_string()
    };
    Date::parse(&full).map_err(|_| format!("not a date: {s:?} (ГГГГ-ММ-ДД or ГГГГ-ММ-ДДTчч:мм:сс)"))
}

fn parse_eventlog_from(s: &str) -> Result<Date, String> {
    parse_eventlog_date(s, "00:00:00")
}

fn parse_eventlog_to(s: &str) -> Result<Date, String> {
    parse_eventlog_date(s, "23:59:59")
}

fn parse_eventlog_level(s: &str) -> Result<EventLevel, String> {
    EventLevel::parse(s).ok_or_else(|| {
        format!("not a level of the event log: {s:?} (error, warning, information, note)")
    })
}

fn parse_eventlog_transaction(s: &str) -> Result<TransactionStatus, String> {
    TransactionStatus::parse(s).ok_or_else(|| {
        format!(
            "not a status of a transaction: {s:?} (committed, rolled-back, unfinished, not-applicable)"
        )
    })
}

#[derive(Clone, Debug)]
pub(crate) struct EventLogColumns(Vec<EventLogColumn>);

fn parse_eventlog_columns(s: &str) -> Result<EventLogColumns, String> {
    let mut out: Vec<EventLogColumn> = Vec::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let c = EventLogColumn::parse(part).ok_or_else(|| {
            let all: Vec<&str> = EventLogColumn::ALL.iter().map(|c| c.name()).collect();
            format!(
                "not a column of the values of the event log: {part:?} ({}; levels, sessions and statuses of \
                 transactions are fixed lists)",
                all.join(", ")
            )
        })?;
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(EventLogColumns(out))
}

/// `cfe --view`.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum CfeViewArg {
    Applied,
    Saved,
}

/// The server and the login of `extensions` and `cfe`: as [`CfServerArgs`], but the server gives the extensions only
/// to an infobase user, so without `--user` the session logs in with the empty name.
#[derive(clap::Args)]
pub(crate) struct ExtServerArgs {
    #[arg(
        help = "Адрес сервера 1С для прямого подключения /S: Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база"
    )]
    url: String,
    #[arg(
        long,
        value_name = "ПОЛЬЗОВАТЕЛЬ",
        help = "Войти пользователем информационной базы; пароль берётся из --password-env или строкой из stdin (не с \
терминала). Без --user сеанс входит с пустым именем, как в базу без пользователей"
    )]
    user: Option<String>,
    #[arg(
        long,
        value_name = "ИМЯ",
        requires = "user",
        help = "Взять пароль из этой переменной окружения"
    )]
    password_env: Option<String>,
    #[arg(
        long,
        value_name = "ВЕРСИЯ",
        value_parser = server_version,
        help = "Версия платформы, которую клиент сообщает серверу (например 8.3.27.2342); без неё — 8.5.1.1529, \
                а подключение, отклонённое из-за версии, повторяется один раз с версией сервера из ответа"
    )]
    server_version: Option<String>,
    #[arg(
        long,
        value_name = "ХОСТ:ПОРТ[=ХОСТ:ПОРТ]",
        help = "Адрес рабочего процесса Конфигуратора, а не по имени, которое назвал менеджер. Хост и порт должны \
совпадать с рабочим процессом, который менеджер называет Конфигуратору (имя без учёта регистра, без разрешения в \
адрес); иначе — отказ (сеанс Конфигуратора на порту тонкого клиента завершает сервер). Другой маршрут (туннель, \
IP-адрес, сдвиг порта) — привязанная форма НАЗВАННЫЙ=КУДА: НАЗВАННЫЙ сверяется с рабочим процессом, который \
назвал менеджер, КУДА берётся как задан"
    )]
    worker: Option<String>,
    #[arg(
        long,
        value_name = "СЕКУНДЫ",
        value_parser = AnswerTimeout::parse,
        help = "Сколько ждать ответа сервера на каждый запрос, в секундах; 0 — без ограничения. По умолчанию \
                переменная YELLOWCODE_REMOTE_ANSWER_TIMEOUT, иначе 3600"
    )]
    answer_timeout: Option<AnswerTimeout>,
}

impl ExtServerArgs {
    fn login(self) -> Result<Login, String> {
        CfServerArgs {
            url: self.url,
            user: self.user,
            password_env: self.password_env,
            server_version: self.server_version,
            worker: self.worker,
            answer_timeout: self.answer_timeout,
        }
        .login(false)
    }
}

const EXTENSIONS_HELP: &str = concat!(
    "\
Подключиться к серверу 1С напрямую по /S так же, как Конфигуратор, и прочитать список расширений конфигурации \
(таблица _ExtensionsInfo, тот же запрос, что выполняет сам сервер) и список сохранённых версий (таблица-папка \
ConfigCASSave). Данные базы не меняются: режим обновления базы данных включается только на время запроса и базу не \
пишет.

",
    "\
Список расширений сервер отдаёт только сеансу, вошедшему пользователем информационной базы. Без --user сеанс входит \
с пустым именем: так входят в базу без пользователей; если в базе есть пользователи, сервер откажет (вид \
login_failed) — укажите --user. Пароль (--user) не передаётся в командной строке и не набирается с клавиатуры: \
--password-env ИМЯ берёт его из переменной окружения, а без этого флага пароль читается одной строкой из stdin, \
поданного конвейером или из файла; если stdin — терминал, команда отказывает до первого запроса.

Адрес — строка подключения Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база: менеджер кластера \
(порт по умолчанию 1541) или ibsrv --direct-regport. SLev=1 или SLev=2 в строке подключения требует \
шифрованного канала не ниже этого уровня (с адреса loopback сервер даёт только уровень 0).",
    "

Вывод: сборка и вход, затем строка на расширение в порядке расширений: имя, purpose (patch, customization, add-on — \
как у ibcmd), scope (infobase, data-separation), active, generation — SHA-1 применённого поколения (hash-sum у \
ibcmd; none — расширение ни разу не применялось), saved — есть ли сохранённая, но не применённая версия (partial — в ConfigCASSave только часть строк расширения \
без его configinfo; cfe --view saved такую версию отклоняет), version — свойство «Версия» применённого поколения \
из корня расширения в ConfigCAS, в кавычках, или none(<причина>): never-applied — расширение ни разу не применялось, \
unsupported-body — версия структуры корня, которую разбор не знает, unreadable-root — корень не читается (причина в stderr); синонимы. --json — один \
объект, у каждого расширения ещё id, order, safe_mode, security_profile, unsafe_action_warnings, saved_partial, \
version (null без значения), version_note (причина или null) и version_error (текст для unreadable-root). Ошибка — строка RESULT FAIL kind=<вид> в stdout (в --json \
— объект с полями kind и error) и текст в stderr, код выхода 1.

Примеры:
  # База без пользователей
  yellowcode remote extensions 'Srvr=\"server:1541\";Ref=\"base\";'

  # Под пользователем, пароль из переменной окружения YC_PASSWORD, в JSON
  yellowcode remote extensions tcp://server/base --user Администратор --password-env YC_PASSWORD --json"
);

const CFE_HELP: &str = concat!(
    "\
Подключиться к серверу 1С напрямую по /S так же, как Конфигуратор, найти расширение в списке расширений и сложить \
файл CFE из строк таблиц-папок ConfigCAS (применённая версия) или ConfigCASSave (сохранённая) так, как его сохраняет \
платформа. Данные базы не меняются. Файл пишется во временный рядом с --out и переименовывается в него, только когда \
записан целиком; при ошибке --out не меняется. Если команду прервать (Ctrl-C), рядом с --out может остаться \
временный файл .yellowcode-*.cfe.part.

",
    "\
Список расширений сервер отдаёт только сеансу, вошедшему пользователем информационной базы, поэтому и cfe входит \
всегда. Без --user сеанс входит с пустым именем: так входят в базу без пользователей; если в базе есть пользователи, \
сервер откажет (вид login_failed) — укажите --user. Пароль (--user) не передаётся в командной строке и не \
набирается с клавиатуры: --password-env ИМЯ берёт его из переменной окружения, а без этого флага пароль читается \
одной строкой из stdin, поданного конвейером или из файла; если stdin — терминал, команда отказывает до первого \
запроса.

Адрес — строка подключения Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база: менеджер кластера \
(порт по умолчанию 1541) или ibsrv --direct-regport. SLev=1 или SLev=2 в строке подключения требует \
шифрованного канала не ниже этого уровня (с адреса loopback сервер даёт только уровень 0).",
    "

Ограничения:
  --view applied совпадает с /DumpCfg -Extension и ibcmd config save --extension --db побайтно;
  --view saved совпадает с /DumpCfg -Extension и ibcmd config save --extension побайтно, кроме времён изменённых \
записей: платформа ставит им текущее время выгрузки (две её выгрузки одной базы различаются), здесь — времена строк;
  CFE расширения, которое ни разу не применялось, не выгружается (вид never_applied): есть только его сохранённая \
версия, --view saved;
  манифест или сохранённая версия вида, который ещё не сверен с платформой, — отказ (вид refused).

Вывод: файл, расширение, вид, поколение, сборка и вход, число строк таблиц и записей CFE, размер, время; --json — \
один объект с этими полями. Ошибка — строка RESULT FAIL kind=<вид> в stdout (в --json — объект с полями kind и \
error, у extension_not_found ещё names — имена расширений базы) и текст в stderr, код выхода 1. Виды: \
extension_not_found, never_applied, no_saved_version, refused, login_failed, output_exists и виды remote cf.

Примеры:
  # Применённая версия расширения, база без пользователей
  yellowcode remote cfe 'Srvr=\"server:1541\";Ref=\"base\";' --name МоёРасширение --out ext.cfe

  # Сохранённая версия под пользователем, пароль из переменной окружения YC_PASSWORD, с заменой файла
  yellowcode remote cfe tcp://server/base --name МоёРасширение --view saved --user Администратор \
--password-env YC_PASSWORD --out ext.cfe --force"
);

/// `cf --view`.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum CfViewArg {
    Main,
    Db,
}

/// `cf --storage`.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum CfStorageArg {
    Dbms,
    File,
}

/// The server and the login of `cf`: a `/S` address only, the password as for the other subcommands; no TLS and no
/// `--strong-password` (the Designer sends the password as typed).
#[derive(clap::Args)]
pub(crate) struct CfServerArgs {
    #[arg(
        help = "Адрес сервера 1С для прямого подключения /S: Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база"
    )]
    url: String,
    #[arg(
        long,
        value_name = "ПОЛЬЗОВАТЕЛЬ",
        help = "Войти пользователем информационной базы; пароль берётся из --password-env или строкой из stdin (не с \
терминала). Без --user remote cf открывает сеанс без входа, а remote dt входит с пустым именем"
    )]
    user: Option<String>,
    #[arg(
        long,
        value_name = "ИМЯ",
        requires = "user",
        help = "Взять пароль из этой переменной окружения"
    )]
    password_env: Option<String>,
    #[arg(
        long,
        value_name = "ВЕРСИЯ",
        value_parser = server_version,
        help = "Версия платформы, которую клиент сообщает серверу (например 8.3.27.2342); без неё — 8.5.1.1529, \
                а подключение, отклонённое из-за версии, повторяется один раз с версией сервера из ответа"
    )]
    server_version: Option<String>,
    #[arg(
        long,
        value_name = "ХОСТ:ПОРТ[=ХОСТ:ПОРТ]",
        help = "Адрес рабочего процесса Конфигуратора, а не по имени, которое назвал менеджер. Хост и порт должны \
совпадать с рабочим процессом, который менеджер называет Конфигуратору (имя без учёта регистра, без разрешения в \
адрес); иначе — отказ (сеанс Конфигуратора на порту тонкого клиента завершает сервер). Другой маршрут (туннель, \
IP-адрес, сдвиг порта) — привязанная форма НАЗВАННЫЙ=КУДА: НАЗВАННЫЙ сверяется с рабочим процессом, который \
назвал менеджер, КУДА берётся как задан"
    )]
    worker: Option<String>,
    #[arg(
        long,
        value_name = "СЕКУНДЫ",
        value_parser = AnswerTimeout::parse,
        help = "Сколько ждать ответа сервера на каждый запрос, в секундах; 0 — без ограничения. По умолчанию \
                переменная YELLOWCODE_REMOTE_ANSWER_TIMEOUT, иначе 3600"
    )]
    answer_timeout: Option<AnswerTimeout>,
}

impl CfServerArgs {
    fn login(self, stdin_terminal: bool) -> Result<Login, String> {
        LoginArgs {
            url: self.url,
            user: self.user,
            password_env: self.password_env,
            strong_password: false,
            ca_certs: Vec::new(),
            server_version: self.server_version,
            worker: self.worker,
            answer_timeout: self.answer_timeout,
        }
        .login(stdin_terminal)
    }
}

const CF_HELP: &str = "\
Подключиться к серверу 1С напрямую по /S так же, как Конфигуратор, прочитать файлы конфигурации из таблиц-папок \
Config и ConfigSave и сложить из них файл CF так, как его сохраняет платформа. Данные базы не меняются: \
конфигурация не блокируется, файлы на сервере только читаются. Файл пишется во временный рядом с --out и \
переименовывается в него, только когда записан целиком; при ошибке --out не меняется. Если команду прервать \
(Ctrl-C), рядом с --out может остаться временный файл .yellowcode-*.cf.part.

Сервер отдаёт файлы конфигурации и сеансу без входа; без --user команда не входит в базу. С --user сеанс входит пользователем базы.

Пароль (--user) не передаётся в командной строке и не набирается с клавиатуры: --password-env ИМЯ берёт его из \
переменной окружения, а без этого флага пароль читается одной строкой из stdin, поданного конвейером или из \
файла. Если stdin — терминал, команда отказывает до первого запроса. Пустой пароль — пустая строка: \
`printf '\\n' | yellowcode remote cf …` в sh, bash, zsh; `echo.| yellowcode remote cf …` в cmd.

Адрес — строка подключения Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база: менеджер кластера \
(порт по умолчанию 1541) или ibsrv --direct-regport. SLev=1 или SLev=2 в строке подключения требует \
шифрованного канала не ниже этого уровня (с адреса loopback сервер даёт только уровень 0).

Ограничения:
  --view main совпадает с /DumpCfg побайтно, кроме времён записей, которые добавило динамическое обновление \
(у платформы — момент выгрузки); порядок блоков приблизителен, если в имени файла ConfigSave есть заглавная буква;
  после динамического обновления поле storage_ver заголовка файла и раскладка страниц зависят от того, где база \
хранит таблицы, а по /S этого не видно: по умолчанию команда пишет файл как у базы в СУБД (кластер), для файловой \
базы под ibsrv нужен --storage file. PostgreSQL и другие СУБД считаются как Microsoft SQL Server, это не сверено с платформой;
  если ConfigSave имеет вид, который ещё не сверен с платформой (файлы динамического обновления в самой \
ConfigSave, удаление объекта, который остался после динамического обновления), --view main отказывает с объяснением, \
а --view db работает;
  расширения конфигурации не выгружаются (для них — yellowcode remote cfe).

Вывод: сборка, вид, был ли вход, был ли повтор по версии, число файлов таблиц и записей CF, размер, вид хранения \
(по умолчанию или из --storage) и storage_ver, время; \
--json — один объект с этими полями. Ошибка — строка RESULT FAIL kind=<вид> в stdout (в --json — объект с полями \
kind и error) и текст в stderr, код выхода 1. Виды: infobase_not_found, login_failed, access_denied, \
version_mismatch, table_not_found, file_gone, main_refused, output_exists и другие.

Примеры:
  # Основная конфигурация, без входа
  yellowcode remote cf 'Srvr=\"server:1541\";Ref=\"base\";' --out base.cf

  # Конфигурация базы данных под пользователем, пароль из переменной окружения YC_PASSWORD
  yellowcode remote cf tcp://server/base --view db --user Администратор --password-env YC_PASSWORD --out db.cf

  # Напрямую к ibsrv --direct-regport через туннель, с заменой файла
  yellowcode remote cf tcp://127.0.0.1:28730/base --worker server:1561=127.0.0.1:28731 --out base.cf --force

  # Сервер другой версии, сводка в JSON
  yellowcode remote cf tcp://server/base --server-version 8.3.27.2342 --out base.cf --json";

/// The flags of the dialogs of the client code and of the forms it opens (`remote form`, spec §3.20).
#[derive(Debug, clap::Args)]
pub(crate) struct InteractiveArgs {
    #[arg(
        long = "answer",
        value_name = "ОТВЕТ",
        help = "Ответ на очередной вопрос или ввод клиентского кода, по порядку: кнопка (yes, no, ok, cancel, \
abort, retry, ignore, timeout или Да, Нет, ОК, Отмена…; номер или представление кнопки из списка значений), \
значение ввода (число, строка, дата ГГГГ-ММ-ДД[Tчч:мм:сс]; для ВвестиЗначение — как --param), cancel — закрыть ввод \
без значения; для нескольких повторите флаг"
    )]
    answers: Vec<String>,
    #[arg(
        long = "answer-for",
        value_name = "ТЕКСТ=ОТВЕТ",
        value_parser = parse_answer_for,
        help = "Ответ на вопрос или ввод, текст которого содержит ТЕКСТ (без учёта регистра); важнее --answer и \
действует на каждый такой диалог"
    )]
    answers_for: Vec<(String, String)>,
    #[arg(
        long,
        value_enum,
        value_name = "ПОЛИТИКА",
        default_value = "refuse",
        help = "Диалог без ответа: refuse — остановить код (код выхода 4), default — кнопка по умолчанию \
(иначе первая), ввод оставляет значение, timeout — КодВозвратаДиалога.Таймаут, ввод не выполнен"
    )]
    unanswered: UnansweredArg,
    #[arg(
        long = "in-form",
        value_name = "ФОРМА",
        help = "Следующее действие (--command, --close, --choose) и изменения перед ним (--set…) — в форме, \
которую открыл клиентский код ближайшей --command перед флагом: имя формы, его окончание (Вторая) или номер \
открытой формы с 1"
    )]
    in_form: Vec<String>,
    #[arg(
        long = "close",
        value_name = "ЗНАЧЕНИЕ",
        num_args = 0..=1,
        default_missing_value = "undef",
        value_parser = Param::parse,
        requires = "in_form",
        help = "Закрыть форму --in-form со значением (как Закрыть(Значение); значение — как --param)"
    )]
    close: Vec<Param>,
    #[arg(
        long = "choose",
        value_name = "ЗНАЧЕНИЕ",
        value_parser = Param::parse,
        requires = "in_form",
        help = "Выбор значения в форме --in-form (как ОповеститьОВыборе(Значение); значение — как --param)"
    )]
    choose: Vec<Param>,
    #[arg(
        long = "client-machine",
        value_name = "ФАЙЛ",
        value_parser = parse_client_machine,
        help = "Машина клиента для СистемнаяИнформация: JSON {\"platform_type\", \"os_version\", \"processor\", \
\"ram_mb\"} (например, как у 1cv8c стенда); без него ВерсияОС и Процессор отказывают, ТипПлатформы — этой машины"
    )]
    client_machine: Option<ClientMachine>,
}

fn parse_client_machine(path: &str) -> Result<ClientMachine, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    ClientMachine::from_json(&text)
}

fn parse_answer_for(s: &str) -> Result<(String, String), String> {
    match s.split_once('=') {
        Some((t, a)) if !t.trim().is_empty() => Ok((t.trim().to_string(), a.to_string())),
        _ => Err(format!("not ТЕКСТ=ОТВЕТ: {s:?}")),
    }
}

/// `--unanswered`.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum UnansweredArg {
    Refuse,
    Default,
    Timeout,
}

const DT_HELP: &str = "\
Подключиться к серверу 1С напрямую по /S так же, как Конфигуратор, и выгрузить информационную базу в файл DT \
одним вызовом, как /DumpIB. DT целиком готовит сервер; команда принимает его потоком и не держит в памяти. Файл \
пишется во временный рядом с --out и переименовывается в него, только когда ответ получен целиком и проверен; при \
ошибке и при прерывании (Ctrl-C) временный файл удаляется, --out не меняется.

Внимание:
  на время выгрузки база монопольно занята: сервер берёт исключительную блокировку сам, и новые сеансы получают \
отказ (тонкий клиент — при входе, другая выгрузка — вид infobase_busy), пока выгрузка не закончится;
  если с базой уже работают другие сеансы, сервер отказывает (вид infobase_busy) и называет их, а не завершает; \
спящие сеансы не мешают. Завершите сеансы (консоль кластера, rac session terminate) и повторите;
  после прерывания (Ctrl-C) сервер замечает закрытое соединение не сразу: несколько секунд база ещё занята;
  сервер сначала пишет DT во временный файл у себя (каталог временных файлов рабочего процесса): там нужно \
свободное место размером с DT. Ответ начинается только после этого, поэтому первый байт приходит не сразу \
(≈20 с на базу в 1 ГиБ); --dump-timeout по умолчанию не ограничивает ожидание;
  нужно право «Администрирование». Данные базы команда не меняет: конфигурацию не блокирует и, в отличие от \
Конфигуратора, не сохраняет в базе профиль пользователя.

Без --user команда входит с пустым именем пользователя, как в базу без пользователей: сервер требует вход и там. \
С --user сеанс входит пользователем базы. Пароль не передаётся в командной строке и не набирается с клавиатуры: \
--password-env ИМЯ берёт его из переменной окружения, а без этого флага пароль читается одной строкой из stdin, \
поданного конвейером или из файла. Если stdin — терминал, команда отказывает до первого запроса.

Адрес — строка подключения Srvr=\"хост[:порт]\";Ref=\"база\"; или tcp://хост[:порт]/база: менеджер кластера \
(порт по умолчанию 1541) или ibsrv --direct-regport. SLev=1 или SLev=2 в строке подключения требует \
шифрованного канала не ниже этого уровня (с адреса loopback сервер даёт только уровень 0). \
Если stderr — терминал, команда показывает, сколько принято (--progress).

Вывод: сборка, пользователь, размер, число кусков ответа, ожидание сервера, время; --json — один объект с этими \
полями. Ошибка — строка RESULT FAIL kind=<вид> в stdout (в --json — объект с полями kind и error) и текст в \
stderr, код выхода 1. Виды: infobase_busy (в --json ещё sessions: computer, user, session, started, application), \
access_denied, login_failed, interrupted (ответ оборвался или не начался за --dump-timeout; в --json ещё bytes — \
сколько пришло), version_mismatch, infobase_not_found, output_exists и другие.

Примеры:
  # База без пользователей
  yellowcode remote dt 'Srvr=\"server:1541\";Ref=\"base\";' --out base.dt

  # Под пользователем, пароль из переменной окружения YC_PASSWORD, сводка в JSON
  yellowcode remote dt tcp://server/base --user Администратор --password-env YC_PASSWORD --out base.dt --json

  # Напрямую к ibsrv --direct-regport, с заменой файла и пределом ожидания в час
  yellowcode remote dt tcp://127.0.0.1:28730/base --out base.dt --force --dump-timeout 3600";

fn parse_uuid(s: &str) -> Result<Uuid, String> {
    Uuid::parse(s).map_err(|e| e.to_string())
}

fn parse_filter(s: &str) -> Result<Filter, String> {
    Filter::parse(s).map_err(|e| e.to_string())
}

fn parse_dcs_filter(s: &str) -> Result<DcsFilter, String> {
    DcsFilter::parse(s)
}

fn parse_set(s: &str) -> Result<DcsChange, String> {
    DcsChange::parse_set(s).ok_or_else(|| format!("not ПАРАМЕТР=ЗНАЧЕНИЕ: {s:?}"))
}

fn parse_dcs_field(s: &str) -> Result<DcsChange, String> {
    DcsChange::parse_field(s).ok_or_else(|| format!("not [+|-]ПОЛЕ: {s:?}"))
}

fn parse_dcs_group(s: &str) -> Result<DcsChange, String> {
    DcsChange::parse_group(s).ok_or_else(|| format!("not ПОЛЕ[, ПОЛЕ…]: {s:?}"))
}

fn parse_dcs_appearance(s: &str) -> Result<DcsChange, String> {
    DcsChange::parse_appearance(s).ok_or_else(|| format!("not ПОЛЕ[, ПОЛЕ…]: ПАРАМЕТР=ЦВЕТ: {s:?}"))
}

fn parse_dcs_order(s: &str) -> Result<DcsChange, String> {
    DcsChange::parse_order(s).ok_or_else(|| format!("not ПОЛЕ [asc|desc]: {s:?}"))
}

fn parse_order(s: &str) -> Result<Order, String> {
    Order::parse(s).map_err(|e| e.to_string())
}

fn parse_period(s: &str) -> Result<TablePeriod, String> {
    TablePeriod::parse(s).map_err(|e| e.to_string())
}

/// The flags of `report` for the user settings of other kinds and the drill down of a cell (boxed: inline they would
/// make the command too large).
#[derive(Debug, clap::Args)]
pub(crate) struct ReportSettingsArgs {
    #[arg(
        long = "on",
        value_name = "НАСТРОЙКА",
        conflicts_with = "call",
        help = "Включить параметр, отбор или группировку из пользовательских настроек, не меняя значения"
    )]
    ons: Vec<String>,
    #[arg(
        long = "field",
        value_name = "[ГРУППИРОВКА] [+|-]ПОЛЕ",
        value_parser = parse_dcs_field,
        conflicts_with = "call",
        allow_hyphen_values = true,
        help = "Поле выбранных полей пользовательских настроек: -Поле выключить, Поле или +Поле включить (поле, \
которого в выборе нет, добавляется, если оно среди доступных полей отчёта; поле ниже первого уровня — путём через \
точку, например Номенклатура.Артикул). [Группировка] в начале — выбранные поля этой группировки структуры \
('[Регион] -Сумма'; [] — отчёта целиком); без неё — единственные или отчёта целиком. Для нескольких повторите флаг"
    )]
    fields: Vec<DcsChange>,
    #[arg(
        long = "order",
        id = "dcs_orders",
        value_name = "[ГРУППИРОВКА] ПОЛЕ [asc|desc]",
        value_parser = parse_dcs_order,
        conflicts_with = "call",
        help = "Элемент сортировки пользовательских настроек; флаги --order по порядку заменяют всю сортировку, \
например --order 'Сумма desc' --order Товар. Поле ниже первого уровня — путём через точку; [Группировка] в начале — \
сортировка этой группировки ('[Регион] Сумма desc'), как у --field"
    )]
    dcs_orders: Vec<DcsChange>,
    #[arg(
        long = "group-add",
        value_name = "ПОЛЕ[, ПОЛЕ…]",
        value_parser = parse_dcs_group,
        conflicts_with = "call",
        help = "Добавить группировку по полям (через запятую — одна группировка по нескольким) в пользовательскую \
структуру отчёта: добавленные группировки идут над структурой варианта, каждая следующая — внутри предыдущей, \
как при добавлении группировки в клиенте 1С. Убрать группировку варианта — --off. Для нескольких повторите флаг"
    )]
    group_adds: Vec<DcsChange>,
    #[arg(
        long = "appearance",
        value_name = "ПОЛЕ[, ПОЛЕ…]: ПАРАМЕТР=ЦВЕТ",
        value_parser = parse_dcs_appearance,
        conflicts_with = "call",
        help = "Добавить элемент условного оформления без условия: ЦветТекста (TextColor) или ЦветФона \
(BackColor) полей — цвет из веб-цветов по имени, например 'Сумма: ЦветТекста=Red'. Для нескольких повторите флаг"
    )]
    appearances: Vec<DcsChange>,
    #[arg(
        long,
        value_name = "ЯЧЕЙКА",
        requires = "by",
        conflicts_with = "call",
        help = "Расшифровать ячейку сформированного отчёта, как «Расшифровать...» клиента 1С: R<строка>C<колонка> \
(с 1, как в тексте отчёта) или #<id расшифровки>; выводится отчёт расшифровки — тот же отчёт с отбором по \
группировкам ячейки, сгруппированный по полю --by"
    )]
    drilldown: Option<String>,
    #[arg(
        long,
        value_name = "ПОЛЕ",
        requires = "drilldown",
        help = "Поле отчёта, по которому сгруппировать отчёт расшифровки --drilldown"
    )]
    by: Option<String>,
}

/// `--client-start` of `form`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum StartArg {
    Auto,
    On,
    Off,
}

impl StartArg {
    pub(crate) fn mode(self) -> StartMode {
        match self {
            StartArg::Auto => StartMode::Auto,
            StartArg::On => StartMode::On,
            StartArg::Off => StartMode::Off,
        }
    }
}

/// `--idle` of `form`.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum IdleArg {
    Wait,
    Skip,
    Refuse,
}

fn parse_ext_proc(s: &str) -> Result<String, String> {
    const SCHEME: &str = "v8res://";
    let rest = s
        .get(..SCHEME.len())
        .filter(|p| p.eq_ignore_ascii_case(SCHEME))
        .map(|_| &s[SCHEME.len()..]);
    match rest {
        Some(r) if !r.is_empty() && !r.chars().any(|c| c.is_control() || c.is_whitespace()) => {
            Ok(s.to_string())
        }
        _ => Err(format!(
            "not an address of a data processor of the platform: {s:?} (v8res://<resource>/<file>.epf)"
        )),
    }
}

fn parse_seconds(s: &str) -> Result<f64, String> {
    match s.trim().parse::<f64>() {
        Ok(v) if (0.0..=86_400.0).contains(&v) => Ok(v),
        _ => Err(format!("not a number of seconds from 0 to 86400: {s:?}")),
    }
}

/// The output form of `report`.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum ReportFormatArg {
    Text,
    Csv,
    Json,
    Pdf,
    Xlsx,
    Xls,
    Ods,
    Docx,
}

fn report_output(
    format: ReportFormatArg,
    file: FileArgs,
) -> Result<(ReportFormat, Option<ReportFile>, Option<Paper>), String> {
    let paper = file.paper.map(|p| match p {
        PaperArg::A4 => Paper::A4,
        PaperArg::A3 => Paper::A3,
        PaperArg::A5 => Paper::A5,
        PaperArg::Letter => Paper::Letter,
        PaperArg::Legal => Paper::Legal,
    });
    let (text, file_type) = match format {
        ReportFormatArg::Text => (ReportFormat::Text, None),
        ReportFormatArg::Csv => (ReportFormat::Csv, None),
        ReportFormatArg::Json => (ReportFormat::Json, None),
        ReportFormatArg::Pdf => (ReportFormat::Text, Some(SheetFileType::Pdf)),
        ReportFormatArg::Xlsx => (ReportFormat::Text, Some(SheetFileType::Xlsx)),
        ReportFormatArg::Xls => (ReportFormat::Text, Some(SheetFileType::Xls)),
        ReportFormatArg::Ods => (ReportFormat::Text, Some(SheetFileType::Ods)),
        ReportFormatArg::Docx => (ReportFormat::Text, Some(SheetFileType::Docx)),
    };
    match (file_type, file.out) {
        (Some(file_type), Some(out)) => Ok((
            text,
            Some(ReportFile { file_type, out }),
            Some(paper.unwrap_or_default()),
        )),
        (Some(t), None) => Err(format!(
            "--format {} needs --out <ФАЙЛ>: the file the server writes",
            t.extension()
        )),
        (None, Some(_)) => Err("--out is for --format pdf, xlsx, xls, ods or docx".to_string()),
        (None, None) => Ok((text, None, paper)),
    }
}

/// The file of a document written by the server (`--format pdf|xlsx|xls|ods|docx`) and its paper.
#[derive(clap::Args)]
pub(crate) struct FileArgs {
    #[arg(
        long,
        value_name = "ФАЙЛ",
        help = "Файл для --format pdf|xlsx|xls|ods|docx (существующий файл заменяется); с другими форматами не используется"
    )]
    out: Option<PathBuf>,
    #[arg(
        long,
        value_enum,
        help = "Бумага, которую клиент сообщает серверу при входе как бумагу своего принтера: на ней сервер \
раскладывает страницы PDF (и разрывы страниц печатных форм); по умолчанию A4 для --format pdf|xlsx|xls|ods|docx, \
без файла и без --paper — вход как прежде"
    )]
    paper: Option<PaperArg>,
}

/// The paper of `--paper`.
#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum PaperArg {
    A4,
    A3,
    A5,
    Letter,
    Legal,
}

fn request(command: Command, stdin_terminal: bool) -> Result<Request, String> {
    Ok(match command {
        Command::Info {
            login,
            no_members,
            no_sections,
            no_auth_settings,
            auth_settings_only,
            json,
        } => Request::Info(InfoRequest {
            login: login.login(stdin_terminal)?,
            members: !no_members,
            sections: !no_sections,
            auth_settings: !no_auth_settings,
            auth_settings_only,
            json,
        }),
        Command::Metadata {
            login,
            enum_synonyms,
            attributes,
            json,
        } => Request::Metadata(MetadataRequest {
            login: login.login(stdin_terminal)?,
            enum_synonyms,
            attributes,
            json,
        }),
        Command::Call {
            login,
            call,
            params,
            params_json,
            cold,
            json,
            no_presentations,
        } => Request::Call(CallRequest {
            login: login.login(stdin_terminal)?,
            call,
            params: params.into_iter().chain(params_json).collect(),
            cold,
            json,
            presentations: !no_presentations,
        }),
        Command::Modules {
            login,
            out,
            ids,
            json,
        } => Request::Modules(ModulesRequest {
            login: login.login(stdin_terminal)?,
            out,
            ids,
            json,
        }),
        Command::Object {
            login,
            init,
            reference,
            json,
            no_presentations,
        } => Request::Object(ObjectRequest {
            login: login.login(stdin_terminal)?,
            reference,
            json,
            presentations: !no_presentations,
            init: init.call(),
        }),
        Command::List {
            login,
            init,
            object,
            form,
            parent,
            filters,
            orders,
            page,
            page_size,
            all,
            limit,
            no_presentations,
            period,
            json,
        } => Request::List(ListRequest {
            login: login.login(stdin_terminal)?,
            object,
            form,
            parent,
            filters,
            orders,
            page,
            page_size,
            all,
            limit,
            presentations: !no_presentations,
            period,
            init: init.call(),
            json,
        }),
        Command::Report {
            login,
            form,
            reference,
            report,
            call,
            params,
            params_json,
            init,
            attrs,
            before,
            poll,
            poll_while,
            timeout,
            generate,
            variant,
            sets,
            filters,
            offs,
            more,
            details,
            attribute,
            format,
            file,
            client_start,
            no_client_code,
        } => {
            let (format, file, paper) = report_output(format, file)?;
            Request::Report(ReportRequest {
                login: login.login(stdin_terminal)?,
                open_params: Vec::new(),
                dcs: dcs_request(
                    report.is_some(),
                    generate,
                    variant,
                    sets.into_iter()
                        .chain(filters.into_iter().map(DcsChange::Filter))
                        .chain(offs.into_iter().map(|name| DcsChange::Off { name }))
                        .chain(more.ons.into_iter().map(|name| DcsChange::On { name }))
                        .chain(more.fields)
                        .chain(more.dcs_orders)
                        .chain(more.group_adds)
                        .chain(more.appearances)
                        .collect(),
                    more.drilldown.zip(more.by),
                    details,
                    std::time::Duration::from_secs(timeout),
                )
                .map(|d| DcsRequest {
                    client_code: !no_client_code,
                    client_start: client_start.mode(),
                    ..d
                }),
                form: form
                    .or_else(|| report.map(|r| format!("{r}.Форма")))
                    .unwrap_or_default(),
                reference,
                init: init.call(),
                attributes: attrs,
                before,
                call,
                params: params.into_iter().chain(params_json).collect(),
                poll: poll.map(|procedure| PollRequest {
                    procedure,
                    running: poll_while,
                    timeout: std::time::Duration::from_secs(timeout),
                }),
                attribute,
                format,
                file,
                paper,
            })
        }
        Command::Print { list: true, .. } => return Err(PRINT_LIST.to_string()),
        Command::Print {
            login,
            form,
            params,
            params_json,
            refs,
            init,
            attribute,
            format,
            file,
            list: false,
        } => {
            let (format, file, paper) = report_output(format, file)?;
            Request::Report(ReportRequest {
                login: login.login(stdin_terminal)?,
                form: form.unwrap_or_default(),
                reference: None,
                open_params: params.into_iter().chain(params_json).chain(refs).collect(),
                init: init.call(),
                attributes: Vec::new(),
                before: Vec::new(),
                call: None,
                params: Vec::new(),
                poll: None,
                attribute,
                format,
                dcs: None,
                file,
                paper,
            })
        }
        Command::Create {
            login,
            set,
            delete_rows,
            clear_tables,
            data,
            post,
            unpost,
            start,
            complete,
            dry_run,
            json,
            object,
            form,
            params,
            params_json,
        } => Request::Write(WriteCommand {
            login: login.login(stdin_terminal)?,
            target: object,
            edits: set
                .into_iter()
                .chain(delete_rows)
                .chain(clear_tables)
                .collect(),
            data,
            mode: write_mode(post, unpost, start, complete),
            deletion_mark: None,
            delete: false,
            dry_run,
            json,
            form,
            form_params: params.into_iter().chain(params_json).collect(),
        }),
        Command::Write {
            login,
            set,
            delete_rows,
            clear_tables,
            data,
            post,
            unpost,
            start,
            complete,
            dry_run,
            json,
            reference,
            mark_deletion,
            unmark_deletion,
            delete_record,
        } => Request::Write(WriteCommand {
            login: login.login(stdin_terminal)?,
            target: reference,
            edits: set
                .into_iter()
                .chain(delete_rows)
                .chain(clear_tables)
                .collect(),
            data,
            mode: write_mode(post, unpost, start, complete),
            deletion_mark: match (mark_deletion, unmark_deletion) {
                (true, _) => Some(true),
                (_, true) => Some(false),
                _ => None,
            },
            delete: delete_record,
            dry_run,
            json,
            form: None,
            form_params: Vec::new(),
        }),
        Command::Form {
            login,
            init,
            form,
            reference,
            ext_proc,
            set,
            set_json,
            delete_rows,
            clear_tables,
            command,
            event,
            page,
            text,
            no_documents,
            call,
            params,
            params_json,
            current,
            select,
            interactive,
            list: _,
            no_presentations,
            idle,
            client_start,
            idle_horizon,
            notification_wait,
            timeout,
            max_idle_runs,
            max_callbacks,
            json,
            order,
        } => {
            let InteractiveArgs {
                answers,
                answers_for,
                unanswered,
                in_form,
                close,
                choose,
                client_machine,
            } = *interactive;
            let calls = form_calls(
                FormFlags {
                    event,
                    page,
                    text,
                    set,
                    set_json,
                    delete_rows,
                    clear_tables,
                    command,
                    call,
                    params,
                    params_json,
                    in_form,
                    close,
                    choose,
                },
                order,
            )?;
            Request::Form(FormCommandRequest {
                login: login.login(stdin_terminal)?,
                form,
                reference: reference.map(ObjectRef::into_ref),
                ext_proc,
                calls,
                json,
                presentations: !no_presentations,
                init: init.call(),
                selections: current.into_iter().chain(select).collect(),
                answers: {
                    let mut a = Answers {
                        queue: answers,
                        by_text: answers_for,
                        unanswered: match unanswered {
                            UnansweredArg::Refuse => Unanswered::Refuse,
                            UnansweredArg::Default => Unanswered::Default,
                            UnansweredArg::Timeout => Unanswered::Timeout,
                        },
                        ..Default::default()
                    };
                    if let Some(m) = client_machine {
                        a.profile.machine = m;
                    }
                    a
                },
                idle: IdleOptions {
                    idle: match idle {
                        IdleArg::Wait => IdleMode::Wait,
                        IdleArg::Skip => IdleMode::Skip,
                        IdleArg::Refuse => IdleMode::Refuse,
                    },
                    horizon: std::time::Duration::from_secs_f64(idle_horizon),
                    notification_wait: std::time::Duration::from_secs_f64(notification_wait),
                    timeout: std::time::Duration::from_secs_f64(timeout),
                    max_idle_runs,
                    max_callbacks,
                    virtual_clock: false,
                    step_clock: None,
                },
                start: client_start.mode(),
                documents: !no_documents,
            })
        }
        Command::Cf {
            server,
            out,
            view,
            force,
            read_block,
            storage,
            json,
        } => Request::Cf(CfRequest {
            login: server.login(false)?,
            stdin_terminal,
            out,
            view: match view {
                CfViewArg::Main => CfView::Main,
                CfViewArg::Db => CfView::Database,
            },
            force,
            read_block,
            storage: storage.map(|s| match s {
                CfStorageArg::Dbms => CfStorage::Dbms,
                CfStorageArg::File => CfStorage::File,
            }),
            json,
        }),
        Command::Extensions { server, json } => Request::Extensions(ExtensionsRequest {
            login: server.login()?,
            stdin_terminal,
            json,
        }),
        Command::Cfe {
            server,
            name,
            out,
            view,
            force,
            read_block,
            json,
        } => Request::Cfe(CfeRequest {
            login: server.login()?,
            name,
            out,
            view: match view {
                CfeViewArg::Applied => CfeVersion::Applied,
                CfeViewArg::Saved => CfeVersion::Saved,
            },
            force,
            read_block,
            stdin_terminal,
            json,
        }),
        Command::Dt {
            server,
            out,
            force,
            dump_timeout,
            json,
        } => Request::Dt(DtRequest {
            login: server.login(false)?,
            stdin_terminal,
            out,
            force,
            dump_timeout: dump_timeout.and_then(|t| t.0),
            progress: None,
            json,
        }),
        Command::Eventlog {
            login,
            filter,
            limit,
            transactions,
            values,
            json,
        } => Request::EventLog(EventLogRequest {
            login: login.login(stdin_terminal)?,
            query: EventLogQuery {
                filter: filter.filter(),
                limit,
                transactions,
            },
            values: values.map(|c| c.0),
            json,
        }),
    })
}

struct FormFlags {
    event: Vec<String>,
    page: Vec<String>,
    text: Vec<String>,
    set: Vec<Edit>,
    set_json: Vec<FormEdit>,
    delete_rows: Vec<Edit>,
    clear_tables: Vec<Edit>,
    command: Vec<String>,
    call: Vec<String>,
    params: Vec<Param>,
    params_json: Vec<Param>,
    in_form: Vec<String>,
    close: Vec<Param>,
    choose: Vec<Param>,
}

const FORM_ORDERED: &[&str] = &[
    "event",
    "page",
    "text",
    "set",
    "set_json",
    "delete_rows",
    "clear_tables",
    "command",
    "call",
    "params",
    "params_json",
    "in_form",
    "close",
    "choose",
];

pub(crate) fn readonly_mode(command: &mut Command) {
    if let Command::Report { no_client_code, .. } = command {
        *no_client_code = true;
    }
}

pub(crate) fn with_order(command: &mut Command, matches: &clap::ArgMatches) {
    let Command::Form { order, .. } = command else {
        return;
    };
    let Some(("form", m)) = matches.subcommand() else {
        return;
    };
    let mut all: Vec<(usize, &'static str)> = Vec::new();
    for id in FORM_ORDERED {
        if let Some(ix) = m.indices_of(id) {
            all.extend(ix.map(|i| (i, *id)));
        }
    }
    all.sort_unstable();
    *order = Some(all);
}

fn form_calls(
    f: FormFlags,
    order: Option<Vec<(usize, &'static str)>>,
) -> Result<Vec<FormCall>, String> {
    let order = order.ok_or("the order of the flags of remote form is not known")?;
    let mut set = f.set.into_iter();
    let mut set_json = f.set_json.into_iter();
    let mut delete_rows = f.delete_rows.into_iter();
    let mut clear_tables = f.clear_tables.into_iter();
    let mut command = f.command.into_iter();
    let mut call = f.call.into_iter();
    let mut params = f.params.into_iter();
    let mut params_json = f.params_json.into_iter();
    let mut in_form = f.in_form.into_iter();
    let mut close = f.close.into_iter();
    let mut choose = f.choose.into_iter();
    let mut event = f.event.into_iter();
    let mut page = f.page.into_iter();
    let mut text = f.text.into_iter();
    let mut calls: Vec<FormCall> = Vec::new();
    let mut edits: Vec<FormEdit> = Vec::new();
    let mut form: Option<String> = None;
    let missing = |id: &str| format!("the flag {id} is out of its order");
    for (_, id) in order {
        match id {
            "set" | "delete_rows" | "clear_tables" => {
                let e = match id {
                    "set" => set.next(),
                    "delete_rows" => delete_rows.next(),
                    _ => clear_tables.next(),
                }
                .ok_or_else(|| missing(id))?;
                edits.push(FormEdit::Edit(e));
            }
            "set_json" => {
                edits.push(set_json.next().ok_or_else(|| missing(id))?);
            }
            "in_form" => {
                if !edits.is_empty() {
                    return Err(
                        "--set, --set-json, --delete-row and --clear-table before --in-form: put them after it, before its action"
                            .into(),
                    );
                }
                if form.is_some() {
                    return Err(
                        "--in-form is followed by its action (--command, --close, --choose)".into(),
                    );
                }
                form = Some(in_form.next().ok_or_else(|| missing(id))?);
            }
            "command" | "close" | "choose" => {
                let run = match id {
                    "command" => FormRun::Command(command.next().ok_or_else(|| missing(id))?),
                    "close" => FormRun::Close(Some(close.next().ok_or_else(|| missing(id))?)),
                    _ => FormRun::Choose(choose.next().ok_or_else(|| missing(id))?),
                };
                if id != "command" && form.is_none() {
                    return Err("--close and --choose follow --in-form".into());
                }
                calls.push(FormCall {
                    edits: std::mem::take(&mut edits),
                    run,
                    in_form: form.take(),
                });
            }
            "event" => {
                if form.is_some() {
                    return Err(
                        "--event is not run in a form the code opened (not implemented): use --in-form … --command"
                            .into(),
                    );
                }
                calls.push(FormCall {
                    edits: std::mem::take(&mut edits),
                    run: FormRun::Event {
                        target: event.next().ok_or_else(|| missing(id))?,
                        page: None,
                        text: None,
                    },
                    in_form: None,
                });
            }
            "page" | "text" => {
                let v = match id {
                    "page" => page.next(),
                    _ => text.next(),
                }
                .ok_or_else(|| missing(id))?;
                let Some(FormCall {
                    run: FormRun::Event { page, text, .. },
                    ..
                }) = calls.last_mut()
                else {
                    return Err("--page and --text follow the --event they belong to".into());
                };
                let slot = if id == "page" { page } else { text };
                if slot.is_some() {
                    return Err(format!("--{id} is given twice for one --event"));
                }
                *slot = Some(v);
            }
            "call" => {
                if form.is_some() {
                    return Err(
                        "--call is not run in a form the code opened: use --in-form … --command"
                            .into(),
                    );
                }
                calls.push(FormCall {
                    edits: std::mem::take(&mut edits),
                    run: FormRun::Call {
                        name: call.next().ok_or_else(|| missing(id))?,
                        params: Vec::new(),
                    },
                    in_form: None,
                });
            }
            _ => {
                let p = match id {
                    "params" => params.next(),
                    _ => params_json.next(),
                }
                .ok_or_else(|| missing(id))?;
                match calls.last_mut() {
                    Some(FormCall {
                        run: FormRun::Call { params, .. },
                        ..
                    }) => params.push(p),
                    _ => {
                        return Err(
                            "--param and --param-json follow the --call they belong to".into()
                        );
                    }
                }
            }
        }
    }
    if form.is_some() {
        return Err("--in-form is followed by its action (--command, --close, --choose)".into());
    }
    if !edits.is_empty() {
        return Err(if calls.is_empty() {
            "--set, --set-json, --delete-row and --clear-table need --command or --call after them"
                .into()
        } else {
            "--set, --set-json, --delete-row and --clear-table after the last call change nothing: put them before a \
             --command or --call"
                .into()
        });
    }
    Ok(calls)
}

fn parse_attr(arg: &str) -> std::result::Result<(String, String), String> {
    match arg.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => {
            Ok((name.trim().to_string(), value.to_string()))
        }
        _ => Err(format!("not an attribute: {arg:?} (Реквизит=значение)")),
    }
}

fn write_mode(post: bool, unpost: bool, start: bool, complete: bool) -> WriteMode {
    match (post, unpost, start, complete) {
        (true, ..) => WriteMode::Post,
        (_, true, ..) => WriteMode::Unpost,
        (_, _, true, _) => WriteMode::Start,
        (.., true) => WriteMode::Complete,
        _ => WriteMode::Default,
    }
}

const PRINT_LIST: &str = "remote print --list: not implemented: the list of the print forms of an object is known \
only to the server code of the configuration (its print manager: a server module the client does not call), and \
the client code of a print command of the object (its command module and the print library: the forms it opens, \
the questions it asks, the history of printing it writes) is not run by this client; open the print form with \
--form and the parameters its print command passes (the client module of the command: remote modules --out)";

fn dcs_request(
    report: bool,
    generate: bool,
    variant: Option<String>,
    changes: Vec<DcsChange>,
    drilldown: Option<(String, String)>,
    details: bool,
    timeout: std::time::Duration,
) -> Option<DcsRequest> {
    let generate = generate || details || drilldown.is_some() || !changes.is_empty();
    (report || generate || variant.is_some()).then_some(DcsRequest {
        variant,
        changes,
        generate,
        details,
        drilldown,
        timeout: Some(timeout),
        client_code: true,
        client_start: StartMode::Auto,
    })
}

pub(crate) fn run(
    command: Command,
    input: &mut dyn Read,
    out: &mut Out,
    err: &mut dyn Write,
    stdin_terminal: bool,
    progress: Option<crate::progress::Style>,
) -> yellowcode_core::Result<i32> {
    let mut request = request(command, stdin_terminal)?;
    if let Request::Dt(r) = &mut request {
        r.progress = progress.map(|style| match style {
            crate::progress::Style::Line => DtProgress::Line,
            crate::progress::Style::Log => DtProgress::Log,
        });
    }
    yellowcode_core::remote::run(request, out, err, &mut std::io::BufReader::new(input))
}
