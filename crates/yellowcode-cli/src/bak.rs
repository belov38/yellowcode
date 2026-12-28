use std::{io::Write, path::PathBuf};

use clap::ValueEnum as _;

pub(crate) const SUMMARY: &str = "Копия восстанавливается во временную базу на вашем SQL Server, результат выгружается, \
временная база удаляется; без --server копия читается прямо из файла BAK.

CF: из полной копии, в том числе сжатой; на копиях типовых конфигураций записи как в выгрузке Конфигуратора, \
с --raw — как конфигурация хранится в базе.

DT и 1CD: базы с любым режимом блокировок, в том числе конфигураций на БСП с режимом совместимости \
8.3.6–8.5.1, базы режимов 8.3.6–8.3.12 и 8.2.13, 8.2.16 (DT старого формата F2, как у платформы), база без \
конфигурации; что не поддерживается, команда отклоняет и называет причину; \
в ответе \"experimental\": true — у DT и 1CD через --server и из копии, сделанной под нагрузкой: их приёмка не закончена. Без --server DT и 1CD — только из \
копии SQL Server 2014, 2019, 2022 или 2025, несжатой или сжатой (MS_XPRESS, ZSTD), в том числе сделанной под нагрузкой; если результат нельзя доказать — отказ с подсказкой --server.

Разностные, журнальные, шифрованные (в том числе TDE), составные и повреждённые копии отклоняются до восстановления. \
Проверено на копиях SQL Server 2019, 2022 и 2025, несжатых и сжатых; SQL Server 2014 — только на несжатых копиях.
Подробности: yellowcode bak convert --help и https://yellowcode.dev/guide/bak-convert/

Примеры:
  # Разобрать файл копии без SQL Server
  yellowcode bak inspect base.bak

  # CF прямо из файла копии, без SQL Server
  yellowcode bak convert base.bak --to cf --output base.cf

  # DT прямо из файла копии, без SQL Server
  yellowcode bak convert base.bak --to dt --output base.dt

  # DT через SQL Server в Docker на той же машине; каталог с копией смонтирован в контейнер как /backup
  SQLCMDPASSWORD='<пароль>' yellowcode bak convert /backup/base.bak --server 127.0.0.1 --user sa --trust-server-certificate --to dt --output base.dt";

const INSPECT_EXAMPLES: &str = "\
Файл читается прямо, без SQL Server; выводятся размер файла, области данных, число страниц SQL и размер журнала, \
который не воспроизведён.

Примеры:
  yellowcode bak inspect base.bak
  yellowcode bak inspect 'D:\\Backup\\base.bak'";

fn parse_backup_set(value: &str) -> Result<u32, String> {
    let position = value
        .parse::<u32>()
        .map_err(|_| "ожидается номер от 1 до 2147483647".to_owned())?;
    if !(1..=i32::MAX as u32).contains(&position) {
        return Err("ожидается номер от 1 до 2147483647".into());
    }
    Ok(position)
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum Format {
    Cf,
    Dt,
    #[value(name = "1cd")]
    Onecd,
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    #[command(
        about = "Проверить структуру резервной копии без её восстановления",
        after_help = INSPECT_EXAMPLES
    )]
    Inspect {
        #[arg(help = "Файл резервной копии MS SQL Server")]
        source: PathBuf,
    },
    #[command(
        about = "Сохранить CF, DT или 1CD из копии MS SQL Server: через сервер (--server) или прямым чтением файла",
        after_help = "\
Копия восстанавливается во временную базу на вашем SQL Server, результат выгружается на машину с Yellowcode, временная \
база удаляется. Без --server копия читается прямо из файла BAK, без SQL Server.

Что нужно для работы с --server:
  - Microsoft sqlcmd на ODBC (пакет mssql-tools18 или mssql-tools) на машине с Yellowcode; go-sqlcmd не подходит;
  - логин с ролью sysadmin: команда должна уметь удалить временную базу, поэтому без этой роли она отказывает сразу, \
до создания базы;
  - место на сервере под всю базу, данные и журнал, даже если нужна только конфигурация;
  - SOURCE — путь к BAK так, как его видит служба SQL Server на машине сервера: Yellowcode файл не копирует.

Примеры:
  # CF через SQL Server: Windows, локальный именованный экземпляр, доверенное подключение
  yellowcode bak convert 'C:\\Backup\\base.bak' --server localhost\\SQL2022 --to cf --output base.cf

  # CF без SQL Server: прямое чтение локального файла копии
  yellowcode bak convert base.bak --to cf --output base.cf

  # DT и 1CD без SQL Server (каталог new-base создать заранее)
  yellowcode bak convert base.bak --to dt --output base.dt
  yellowcode bak convert base.bak --to 1cd --output new-base/1Cv8.1CD --memory-limit 4GiB

  # DT: Linux, SQL Server 2022 в Docker на той же машине, SQL-логин; каталог с копией смонтирован в контейнер как /backup
  SQLCMDPASSWORD='<пароль>' yellowcode bak convert /backup/base.bak --server 127.0.0.1 --user sa --trust-server-certificate --to dt --output base.dt

  # 1CD: новая файловая база (каталог new-base создать заранее), 4 ГиБ памяти на загрузку DT
  SQLCMDPASSWORD='<пароль>' yellowcode bak convert /backup/base.bak --server 127.0.0.1 --user sa --trust-server-certificate --to 1cd --output new-base/1Cv8.1CD --memory-limit 4GiB

Что получается:
  CF — из полной копии, в том числе сжатой. Если конфигурацию обновляли динамически, CF такой же, как выгрузка \
Конфигуратора; с --raw — как конфигурация хранится в базе. На копиях баз типовых конфигураций записи CF совпадают с \
выгрузкой Конфигуратора 8.5.1.
  CF без --server: если копия полная, одним файлом, несжатая или сжатая (MS_XPRESS, ZSTD), сделана SQL Server 2014, 2019, 2022 или 2025 без \
ускоренного восстановления (ADR) и с контрольными суммами журнала, CF совпадает с CF через сервер (в ответе proven: \
true). Если в базу писали во время копирования, журнал копии применяется без SQL Server, как при восстановлении: \
записи повторяются на страницах, незавершённые транзакции откатываются (в ответе logApplied: true, logRedone и \
logUndone — число повторённых и откатанных записей, в stderr — строка об этом). Иначе CF всё равно пишется (кроме \
отклоняемых копий, см. ниже), а в stderr выводится строка предупреждения с причиной: журнал копии тогда не применён. \
Если при этом не сходится контрольная сумма страницы, журнала или сжатого кадра, отдельная строка называет файл копии \
повреждённым (backup_damaged в warnings). --strict вместо предупреждения отказывает; точный вид даёт --server.
  DT и 1CD без --server: только строго, режима с предупреждением нет. Копия должна быть такой же, как для CF с proven: \
true (полная, одним файлом, несжатая или сжатая MS_XPRESS или ZSTD, SQL Server 2014, 2019, 2022 или 2025, без ADR (копия SQL Server 2019 или 2022, снятая без нагрузки, — и с ADR), с контрольными суммами журнала; \
копия под нагрузкой — с применённым журналом); иначе отказ с кодом в квадратных скобках (например [log_undo_mismatch]) \
и подсказкой --server. Журнал, который прямое чтение не может повторить или откатить, отклоняется по имени: \
log_redo_unsupported, log_redo_mismatch, log_chain_broken, log_undo_unsupported, log_undo_mismatch, \
log_in_doubt_transaction, log_ddl_in_window (незнакомая форма изменения схемы), log_other_file, \
log_unit_unknown, log_operation_unknown, log_not_proven; окно журнала больше пределов — log_window_limit (пределы \
повтора зависят от --memory-limit). Проверки базы и отказы те же, что через сервер; на проверенных копиях строки \
каждой таблицы DT совпадают с выгрузкой платформы или DT через сервер того же момента, порядок строк может \
отличаться. В ответе ещё reader, logRecords, logApplied, logRedone, logUndone, proven, warnings — как у CF без --server.
  Сжатая копия (BACKUP ... WITH COMPRESSION, алгоритм MS_XPRESS — по умолчанию — или ZSTD, SQL Server 2025) без --server \
распаковывается на лету, без временных файлов: CF и DT те же, что у несжатой копии того же момента. Проверяются сумма \
каждого сжатого кадра и, как у несжатой копии, контрольные суммы носителя и страниц. Правило суммы кадра проверено на \
копиях SQL Server 2019, 2022 и 2025; у копии другой версии несовпадение — предупреждение compressed_frame_sum у CF, отказ с тем же кодом у DT и 1CD. Шифрованная копия и сжатая копия \
базы с TDE — отказ [encrypted], сжатая QAT_DEFLATE — [compression_algorithm], сжатая копия, которая не распаковывается, — [compressed_damaged]; у всех трёх подсказка --server.
  DT и 1CD — для баз с любым режимом управления блокировкой данных (в заголовке DT UseMVCC = 1 для управляемого и 0 \
для автоматического и смешанного, как в выгрузке платформы), в том числе конфигураций на БСП с режимом совместимости \
8.3.6–8.5.1 (в ответе \"experimental\": true — у DT и 1CD через --server и из копии, сделанной под нагрузкой: их приёмка не закончена). Служебная \
строка IBVersion — одна из тех, для которых DT сверен с выгрузкой платформы: 0/80214 (режимы 8.2.13, 8.2.16), \
2/80306 (режимы 8.3.6, 8.3.7), 3/80308 \
(8.3.8, 8.3.9), 4/80310, 5/80311, 6/80312 (8.3.10, 8.3.11, 8.3.12) и 7/80313 (8.3.13 и новее); у базы \
IBVersion 2 могут быть старые типы колонок (datetime, image, ntext) и \
может не быть таблицы V8CMSDPWDS — тогда в DT нет и её. Базы режимов 8.2.13 и 8.2.16 (IBVersion 0) пишутся в DT \
формата F2, как у платформы: режим в заголовке 2 или 80214, IndexCompatibility и UseMVCC 0, без папок ConfigCAS и \
ConfigCASSave; база без конфигурации (пустая Config) — DT с режимом 80501 и пустой папкой Config. 1CD — загрузка того же \
DT в новую файловую базу.
  Память (--memory-limit): при выгрузке DT и 1CD индекс двоичного хранилища (около 48 байт на строку таблицы \
BINARYDATA, данные — во временном файле) занимает не больше половины бюджета; если строк больше, отказ приходит сразу \
после восстановления и называет нужный --memory-limit. Загрузка 1CD дополнительно открывает базу для проверки под тем \
же бюджетом: базам уровня УНФ нужно около 1792 МиБ, уровня ERP — около 3 ГиБ. Без --server журнал копии под \
нагрузкой применяется в памяти: записи повтора, страницы, которые он меняет (8 КиБ каждая), и записи откатываемых \
транзакций занимают каждое не больше четверти бюджета; страницы остаются в памяти до конца выгрузки. Если не \
хватает, отказ [log_window_limit] называет --memory-limit, которого примерно хватит. У CF этого параметра нет: пределы те \
же, от бюджета auto или YELLOWCODE_MEMORY_LIMIT, сверх них CF пишется без журнала, с предупреждением.
  Пользователи переносятся. В DT нет колонки с адресом почты пользователя, как и в выгрузке платформы: результат пишется, \
в stderr — предупреждение с числом пользователей с адресом, в ответе — usersWithEmail. В 1CD адреса есть. В 1CD пользователи конфигурации \
без разделения пользователей пересобираются при загрузке DT; вход таких пользователей платформой ещё не принят. \
Политики паролей (V8USERPWDPLCS) переносятся как есть, как в выгрузке платформы.
  Строки двоичного хранилища (BINARYDATA), на которые не ссылается ни одно значение базы, пропускаются, как в выгрузке \
платформы: в stderr и в warnings ответа — предупреждение unreferenced_storage_rows с их числом. Ссылка без своей строки — отказ.
  Расширения конфигурации (ConfigCAS и блок хранения SchemaStorage SchemaID 1 с таблицами X1) переносятся в DT (число \
таблиц расширений — extensionTables в ответе); в 1CD блок расширений загружается в рамках поддерживаемого профиля восстановления. \
Сохранённые, но не применённые изменения конфигурации и расширений (ConfigSave, ConfigCASSave) переносятся как есть, как \
в выгрузке платформы: применить их можно потом в Конфигураторе.

Что отклоняется (сообщение называет причину; у отказов DT и 1CD по профилю конфигурации — ещё и код в квадратных \
скобках, например [compatibility_unverified]):
  - разностные, журнальные, шифрованные (в том числе TDE), составные и повреждённые копии — до восстановления, временная \
база не создаётся;
  - без --server: шифрованные ([encrypted]), сжатые QAT_DEFLATE ([compression_algorithm]), повреждённые \
сжатые ([compressed_damaged]) копии и копии SQL Server старше 2014 (поддерживается только первый набор); DT и 1CD — ещё \
копии под нагрузкой, журнал которых не удалось применить, с ADR, без контрольных сумм журнала или другой версией \
SQL Server;
  - DT и 1CD: незавершённая реструктуризация расширений, схемы расширений кроме SchemaID 1, \
сторонние таблицы SQL (если не задан --ignore-extra-tables; не-dbo схемы и двойники X<N> отклоняются всегда), только старый \
список пользователей (users.usr) при пустой V8USERS, скомпрометированные пароли, ключи сопоставления пользователей и другие \
служебные данные, которые команда не переносит (сообщение перечисляет найденное);
  - DT и 1CD: режим совместимости 8.1 ([compatibility_old]), вне 8.3.6–8.5.1 у конфигурации с общими реквизитами \
([compatibility_unverified]), расширения в базе режима 8.2;
  - 1CD: таблица базы режима 8.2, которую разделяют больше двух общих реквизитов или реквизиты не числового типа; этот \
отказ приходит уже после выгрузки из SQL Server;
  - DT и 1CD: копия с другой служебной строкой IBVersion.
Проверено на копиях SQL Server 2019, 2022 и 2025, несжатых и сжатых; SQL Server 2014 — только на несжатых копиях.

Подключение к SQL Server.
  --server передаётся sqlcmd как есть (-S): имя или адрес машины, имя\\экземпляр или имя,порт.
  Без --user — доверенное подключение (Windows-аутентификация) под учётной записью, от которой запущен Yellowcode; на Linux \
и macOS без настроенного Kerberos нужен SQL-логин. С --user пароль берётся только из переменной SQLCMDPASSWORD.
  Соединение всегда шифруется; для самоподписанного сертификата (тестовый сервер, Docker) добавьте \
--trust-server-certificate.
  Если sqlcmd нет в PATH, укажите путь через --sqlcmd.

Прерывание и сбои (с --server). Имя временной базы — первая строка stderr. Ctrl-C или истёкший срок (одна команда \
sqlcmd — 30 минут, проход по двоичному хранилищу — по его размеру, см. --sqlcmd-lifecycle-timeout; сообщение называет \
шаг, сколько прочитано и значение для повтора) останавливают работу: временная база удаляется, результат не \
публикуется; если удалить её не удалось, сообщение называет базу и команду для администратора.

Отчёт о сбое и трасса (только с --server; без --server --trace и YELLOWCODE_TRACE — ошибка запуска, код 2): после \
сбоя рядом с --output пишется отчёт \
yellowcode-bak-failure-<время UTC>.log (имена в нём заменены хешами; что скрыто и что нет — \
https://yellowcode.dev/guide/bak-failure-report/); --trace или переменная YELLOWCODE_TRACE пишут такую трассу и при \
успехе. При YELLOWCODE_READONLY=1 запуск с --server отказывает до подключения (код 4).

Подробности (проверенные записи подключения, пути с Юникодом, динамическое обновление, части CONFIG, пределы, сигналы, \
очистка вручную, пачки sqlcmd): https://yellowcode.dev/guide/bak-convert/"
    )]
    Convert {
        #[arg(
            help = "Путь к BAK: с --server — на машине SQL Server, без --server — локальный файл"
        )]
        source: String,
        #[arg(
            long,
            help = "Сервер для sqlcmd -S: имя или адрес машины, имя\\экземпляр или имя,порт (см. «Подключение к SQL Server» ниже); без него копия читается из файла напрямую"
        )]
        server: Option<String>,
        #[arg(long, default_value = "1", value_parser = parse_backup_set, help = "Номер набора резервной копии в BAK (позиция из RESTORE HEADERONLY; без --server поддерживается только 1)")]
        backup_set: u32,
        #[arg(long, value_enum, help = "Формат результата")]
        to: Format,
        #[arg(long, help = "Путь к новому файлу на машине с Yellowcode")]
        output: PathBuf,
        #[arg(
            long,
            help = "SQL-логин; пароль только из переменной SQLCMDPASSWORD; без --user — доверенное подключение (Windows-аутентификация)"
        )]
        user: Option<String>,
        #[arg(long, help = "Путь к Microsoft sqlcmd (ODBC); по умолчанию sqlcmd")]
        sqlcmd: Option<PathBuf>,
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..), help = "Общий срок каждой команды sqlcmd в секундах (по умолчанию 1800 + 120 на остановку; проходу по двоичному хранилищу — по его размеру: 600 с и размер, делённый на 4 МБ/с, не меньше 1800, + 120); значение заменяет оба срока; очистка получает отдельный срок")]
        sqlcmd_lifecycle_timeout: Option<u64>,
        #[arg(
            long,
            help = "Доверять сертификату SQL Server без проверки его цепочки (нужно для самоподписанного сертификата, например в Docker)"
        )]
        trust_server_certificate: bool,
        #[arg(
            long,
            value_name = "FILE",
            help = "Только с --server: записать трассу выполнения в новый файл и при успехе (или задайте переменную YELLOWCODE_TRACE; без --server трасса не поддерживается)"
        )]
        trace: Option<PathBuf>,
        #[arg(
            long,
            allow_hyphen_values = true,
            help = "Только для DT и 1CD: бюджет памяти (auto или B/KiB/MiB/GiB; переменная YELLOWCODE_MEMORY_LIMIT) для индекса двоичного хранилища при выгрузке (из SQL Server или из файла) и, у 1CD, для восстановления DT; не ограничивает MS SQL Server"
        )]
        memory_limit: Option<String>,
        #[arg(
            long,
            help = "Только для CF: вернуть CONFIG как он хранится в базе, не применяя остатки динамического обновления"
        )]
        raw: bool,
        #[arg(
            long,
            help = "Только без --server: отказать, если CF нельзя доказать равным восстановленному SQL Server (журнал не применён, ADR, другая версия SQL Server), вместо предупреждения; DT и 1CD без --server всегда строгие"
        )]
        strict: bool,
        #[arg(
            long,
            help = "Только для DT и 1CD: пропустить сторонние не-1С таблицы в схеме dbo (отсутствующие таблицы 1С и двойники расширений X<N> не пропускаются)"
        )]
        ignore_extra_tables: bool,
    },
}

const TRACE_VARIABLE: &str = "YELLOWCODE_TRACE";

fn direct_conflicts(command: &Command, trace_variable: Option<&std::ffi::OsStr>) -> Vec<String> {
    let Command::Convert {
        server: None,
        backup_set,
        to,
        user,
        sqlcmd,
        sqlcmd_lifecycle_timeout,
        trust_server_certificate,
        trace,
        memory_limit,
        ..
    } = command
    else {
        return Vec::new();
    };
    let mut conflicts = Vec::new();
    if *backup_set != 1 {
        conflicts.push(format!("--backup-set {backup_set}"));
    }
    for (given, name) in [
        (user.is_some(), "--user"),
        (sqlcmd.is_some(), "--sqlcmd"),
        (
            sqlcmd_lifecycle_timeout.is_some(),
            "--sqlcmd-lifecycle-timeout",
        ),
        (*trust_server_certificate, "--trust-server-certificate"),
        (
            memory_limit.is_some() && matches!(to, Format::Cf),
            "--memory-limit",
        ),
        (trace.is_some(), "--trace"),
        (
            trace_variable.is_some_and(|value| !value.is_empty()),
            TRACE_VARIABLE,
        ),
    ] {
        if given {
            conflicts.push(name.to_owned());
        }
    }
    conflicts
}

impl Command {
    pub(crate) fn usage_error(&self) -> Option<clap::Error> {
        self.usage_error_with(std::env::var_os(TRACE_VARIABLE).as_deref())
    }

    fn usage_error_with(&self, trace_variable: Option<&std::ffi::OsStr>) -> Option<clap::Error> {
        let Command::Convert {
            raw,
            to,
            strict,
            ignore_extra_tables,
            server,
            ..
        } = self
        else {
            return None;
        };
        let message = if let Some(name) = (*raw && !matches!(to, Format::Cf))
            .then(|| to.to_possible_value())
            .flatten()
        {
            format!(
                "the argument '--raw' cannot be used with '--to {}': only a CF has a stored form to return",
                name.get_name()
            )
        } else if *strict && server.is_some() {
            "--strict только без --server: через SQL Server журнал копии применяется, и предупреждать не о чем".to_owned()
        } else if *ignore_extra_tables && matches!(to, Format::Cf) {
            "--ignore-extra-tables только для --to dt и --to 1cd: для CF таблицы данных SQL не проверяются".to_owned()
        } else {
            let conflicts = direct_conflicts(self, trace_variable);
            if conflicts.is_empty() {
                return None;
            }
            let trace = if conflicts
                .iter()
                .any(|name| name == "--trace" || name == TRACE_VARIABLE)
            {
                "; трасса доступна только с --server"
            } else {
                ""
            };
            format!(
                "без --server копия читается прямо из файла BAK (только первый набор, без подключения к SQL Server), и не допускается: {}{trace}",
                conflicts.join(", ")
            )
        };
        let mut cli = <crate::Cli as clap::CommandFactory>::command();
        cli.build();
        let convert = cli
            .find_subcommand_mut("bak")?
            .find_subcommand_mut("convert")?;
        Some(convert.error(clap::error::ErrorKind::ArgumentConflict, message))
    }
}

pub(crate) fn run(
    command: Command,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> yellowcode_core::Result<()> {
    match command {
        Command::Inspect { source } => yellowcode_core::plain::bak::inspect(&source, out),
        Command::Convert {
            source,
            server,
            backup_set,
            to,
            output,
            user,
            sqlcmd,
            sqlcmd_lifecycle_timeout,
            trust_server_certificate,
            trace: _,
            memory_limit,
            raw,
            strict,
            ignore_extra_tables,
        } => {
            if memory_limit.is_some() && matches!(to, Format::Cf) {
                return Err("--memory-limit is only for DT and 1CD conversion".into());
            }
            let cf_options = yellowcode_core::plain::bak::CfOptions {
                view: if raw {
                    yellowcode_core::plain::bak::CfView::Stored
                } else {
                    yellowcode_core::plain::bak::CfView::Applied
                },
            };
            let dt_options = yellowcode_core::plain::bak::DtOptions {
                ignore_extra_tables,
            };
            let Some(server) = server else {
                let source = std::path::Path::new(&source);
                return match to {
                    Format::Cf => yellowcode_core::plain::bak::convert_direct(
                        source,
                        &output,
                        &cf_options,
                        strict,
                        out,
                        err,
                    ),
                    Format::Dt => yellowcode_core::plain::bak::convert_dt_direct(
                        source,
                        &output,
                        memory_limit,
                        dt_options,
                        out,
                        err,
                    ),
                    Format::Onecd => yellowcode_core::plain::bak::convert_onecd_direct(
                        source,
                        &output,
                        memory_limit,
                        dt_options,
                        out,
                        err,
                    ),
                };
            };
            let request = yellowcode_core::plain::bak::SqlConvertRequest {
                backup_path: source,
                server,
                output,
                user,
                sqlcmd: sqlcmd.unwrap_or_else(|| PathBuf::from("sqlcmd")),
                lifecycle_timeout: sqlcmd_lifecycle_timeout.map(std::time::Duration::from_secs),
                trust_server_certificate,
            };
            match to {
                Format::Cf => yellowcode_core::plain::bak::convert_with_options(
                    request,
                    backup_set,
                    &cf_options,
                    out,
                    err,
                ),
                Format::Dt => yellowcode_core::plain::bak::convert_dt_with_memory(
                    request,
                    memory_limit,
                    backup_set,
                    dt_options,
                    out,
                    err,
                ),
                Format::Onecd => yellowcode_core::plain::bak::convert_onecd_with_options(
                    request,
                    memory_limit,
                    backup_set,
                    dt_options,
                    out,
                    err,
                ),
            }
        }
    }
}
