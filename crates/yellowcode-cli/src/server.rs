use std::{io::Write, net::SocketAddr, path::PathBuf, time::Duration};

#[derive(clap::Args)]
#[command(after_help = "\
Экспериментально. Yellowcode в роли сервера 1С, как ibsrv: родной тонкий клиент 1С (1cv8c) подключается по /WS и
работает с файловой базой, код конфигурации исполняет Yellowcode. Пара к yellowcode remote. На том же порту и в том же
процессе — HTTP-сервисы (/hs/<корневой URL>/…) и веб-сервисы (/ws/<имя>) конфигурации: тонкий клиент и HTTP-запросы
работают одновременно с одной базой.

Поддержано: вход без пользователя и с паролем (алгоритмы хранения SHA-1, SHA-256, SHA-512, PBKDF2-SHA256; без пароля —
только /N), главное окно с разделами и глобальным поиском, серверные вызовы общих модулей с ролями пользователя, формы
справочников и документов (списки, элементы, группы, выбор, движения, проведение), динамические списки, форма набора
констант, журнал регистрации и выход. Запросы одного сеанса выполняются по очереди, как у 1С. На неподдержанную форму
или случай сервер отвечает отказом 501 с названием случая; конфигурации с неподдержанными для тонкого клиента видами
объектов (планы видов расчёта, регистры бухгалтерии и расчёта, интерфейс 8.5, разделение данных) обслуживаются только
через HTTP- и веб-сервисы. Сервер пишет в базу: запускайте его на копии. При YELLOWCODE_READONLY отказывает до
открытия базы (код 4).

HTTP-сервисы и веб-сервисы: Basic-аутентификация пользователями базы (те же алгоритмы паролей; при входе по /hs
пароль перехэшируется в алгоритм базы, как у 1С). Сеансы HTTP-сервиса — по его свойству «Повторное использование
сеансов»: «Использовать» — заголовок IBSession: start, затем куки ibsession, IBSession: finish; «Автоматически» — сеанс
по заголовку Authorization; простой дольше «Времени жизни сеанса» завершает сеанс. Запросы одного сеанса тоже идут по
очереди. Веб-сервис: страница сервиса и вызов операции, каждый запрос — новый сеанс; WSDL (?wsdl) не отдаётся. Коды и
тексты ошибок платформы (401, 403, 404, 503 и другие) — как у ibsrv. На запрос, ответа 1С на который не наблюдали,
сервер отвечает 501 с названием случая.

Примеры:
  # Сервер на 127.0.0.1:8314 над копией файловой базы
  yellowcode server base-copy

  # Другой адрес и имя базы, которое увидит клиент
  yellowcode server base-copy --listen 127.0.0.1:8400 --alias Склад

  # С внешней справкой платформы и восстановлением модулей без исходников (картинки и шрифты уже встроены)
  yellowcode server base-copy --platform-data ./platform-data --restore-modules

  # Тонкий клиент 1С: база без пользователей
  1cv8c ENTERPRISE /WS\"http://127.0.0.1:8314\"

  # База с пользователями: имя и пароль; у пользователя без пароля — только имя
  1cv8c ENTERPRISE /WS\"http://127.0.0.1:8314\" /N\"Иванов\" /P\"пароль\"
  1cv8c ENTERPRISE /WS\"http://127.0.0.1:8314\" /N\"Оператор\"

  # HTTP-сервис с корневым URL api от имени пользователя базы
  curl -u Оператор:пароль http://127.0.0.1:8314/hs/api/status

  # Переиспользуемый сеанс: начать, продолжить по куки, завершить
  curl -u Оператор:пароль -H \"IBSession: start\" -c cookies http://127.0.0.1:8314/hs/api/status
  curl -b cookies http://127.0.0.1:8314/hs/api/status
  curl -b cookies -H \"IBSession: finish\" http://127.0.0.1:8314/hs/api/status

Конфигурация, поставленная без исходных текстов модулей: с --restore-modules сервер исполняет модули без текста по
текстам, восстановленным из их образов. Такой текст доказан только сверкой (статус equal отчёта --roundtrip-report);
о модулях со статусом не equal и не empty и о модулях, текст которых из образа не восстановился (они не исполняются), сервер
пишет предупреждения в stderr при открытии базы.

Журнал запросов (метод, адрес без параметров, код ответа, без тел и паролей) — в stderr. С --failure-bodies запросы и
ответы с кодом 400 и выше пишутся целиком в файлы на диске (только локально, последние 200). Если клиент ждёт на окне
ошибки, в журнале будет строка с кодом 501 и названием неподдержанного случая.")]
pub(crate) struct Args {
    #[arg(help = "Файловая база: каталог или файл 1Cv8.1CD; открывается на запись монопольно")]
    base: PathBuf,
    #[arg(long, default_value = "127.0.0.1:8314", help = "Адрес HTTP")]
    listen: SocketAddr,
    #[arg(long, help = "Имя базы для клиента; по умолчанию — имя каталога базы")]
    alias: Option<String>,
    #[arg(
        long,
        default_value_t = 600,
        help = "Сколько секунд соединение ждёт следующего запроса клиента"
    )]
    idle: u64,
    #[arg(
        long,
        default_value_t = 128,
        help = "Наибольшее число одновременных соединений"
    )]
    connections: usize,
    #[arg(
        long,
        help = "Модули, поставленные без исходного текста, исполнять по текстам, восстановленным из образов"
    )]
    restore_modules: bool,
    #[arg(
        long,
        value_name = "FILE",
        requires = "restore_modules",
        help = crate::config::module::REPORT_HELP
    )]
    roundtrip_report: Option<PathBuf>,
    #[arg(
        long,
        value_name = "DIR",
        help = "Каталог данных платформы (с manifest.json): перекрывает встроенные картинки и шрифты и подключает справку платформы"
    )]
    platform_data: Option<PathBuf>,
    #[arg(
        long,
        value_name = "DIR",
        num_args = 0..=1,
        help = "Записывать запрос и ответ каждого ответа тонкому клиенту с кодом 400 и выше в каталог (по умолчанию \
yellowcode-failures рядом с базой), файл на ответ, последние 200; тела входа и заголовки Authorization и Cookie не \
пишутся. В журнал — строка thin-dump с именем файла"
    )]
    failure_bodies: Option<Option<PathBuf>>,
}

pub(crate) fn run(args: Args, err: &mut dyn Write) -> yellowcode_core::Result<()> {
    use yellowcode_core::plain::restored::{ReplicaRestorer, RoundtripReport};
    let restore_modules = if args.restore_modules {
        let report = args
            .roundtrip_report
            .as_deref()
            .map(RoundtripReport::read)
            .transpose()?;
        Some(std::sync::Arc::new(ReplicaRestorer::new(report)))
    } else {
        None
    };
    let failure_bodies = args.failure_bodies.map(|dir| {
        dir.unwrap_or_else(|| {
            let home = if args.base.is_dir() {
                args.base.clone()
            } else {
                args.base.parent().map(PathBuf::from).unwrap_or_default()
            };
            home.join("yellowcode-failures")
        })
    });
    yellowcode_http::thin::run(
        yellowcode_http::thin::Config {
            base: args.base,
            listen: args.listen,
            alias: args.alias,
            idle: Duration::from_secs(args.idle.max(1)),
            max_connections: args.connections.max(1),
            restore_modules,
            failure_bodies,
            platform_data: args.platform_data,
            on_listening: Some(Box::new(crate::server_listening)),
        },
        err,
    )
    .map_err(|e| e.into())
}
