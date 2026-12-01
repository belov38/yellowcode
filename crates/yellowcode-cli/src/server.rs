use std::{io::Write, net::SocketAddr, path::PathBuf, time::Duration};

#[derive(clap::Args)]
#[command(after_help = "\
Экспериментально. Yellowcode в роли сервера 1С, как ibsrv: родной тонкий клиент 1С (1cv8c) подключается по /WS и
работает с файловой базой, код конфигурации исполняет Yellowcode. Пара к yellowcode remote.

Поддержано: вход без пользователя и с паролем (алгоритмы хранения SHA-1, SHA-256, SHA-512, PBKDF2-SHA256; без пароля —
только /N), главное окно с разделами, серверные вызовы общих модулей с ролями пользователя, выход. Запросы одного
сеанса выполняются по очереди, как у 1С. Формы ещё не поддержаны: на открытие формы сервер отвечает отказом с её
названием, клиент показывает ошибку. Конфигурацию с перечислениями, регистрами и другими видами объектов, кроме
справочников и документов, сервер не запускает и называет их. Сервер пишет в базу: запускайте его на копии.

Примеры:
  # Сервер на 127.0.0.1:8314 над копией файловой базы
  yellowcode server base-copy

  # Другой адрес и имя базы, которое увидит клиент
  yellowcode server base-copy --listen 127.0.0.1:8400 --alias Склад

  # Тонкий клиент 1С: база без пользователей
  1cv8c ENTERPRISE /WS\"http://127.0.0.1:8314\"

  # База с пользователями: имя и пароль; у пользователя без пароля — только имя
  1cv8c ENTERPRISE /WS\"http://127.0.0.1:8314\" /N\"Иванов\" /P\"пароль\"
  1cv8c ENTERPRISE /WS\"http://127.0.0.1:8314\" /N\"Оператор\"

Журнал запросов (метод, адрес, код ответа, без тел и паролей) — в stderr. Если клиент висит на форме, в журнале
будет строка с кодом 501: формы пока не поддержаны.")]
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
        default_value_t = 16,
        help = "Наибольшее число одновременных соединений"
    )]
    connections: usize,
}

pub(crate) fn run(args: Args, err: &mut dyn Write) -> yellowcode_core::Result<()> {
    yellowcode_http::thin::run(
        yellowcode_http::thin::Config {
            base: args.base,
            listen: args.listen,
            alias: args.alias,
            idle: Duration::from_secs(args.idle.max(1)),
            max_connections: args.connections.max(1),
        },
        err,
    )
    .map_err(|e| e.into())
}
