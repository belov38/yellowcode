# Yellowcode

Ищите код в конфигурациях 1С, выполняйте запросы к копии файловой базы и извлекайте конфигурацию из выгрузки. Для этих задач устанавливать платформу 1С не нужно.

[Установка](https://yellowcode.dev/start/install/) · [Справка CLI](https://yellowcode.dev/cli/) · [Приложение](https://yellowcode.dev/app/) · [Выпуски](https://github.com/belov38/yellowcode/releases)

> **Альфа-версия.** Работайте с копией базы. В некоторых запросах суммы и строки могут отличаться от 1С без сообщения об ошибке. Сверяйте важные результаты с 1С. [Известные ограничения](https://yellowcode.dev/releases/limitations/)

## Что можно сделать

### Найти код в учебной базе

Скачайте [demo.dt](https://yellowcode.dev/demo.dt) в пустую папку. Это учебная база магазина канцтоваров от Yellowcode. В ней семь товаров, два склада и четыре продажи. Код и метаданные можно читать прямо из DT.

Откройте терминал в папке с файлом. Для запуска через `npx` понадобится Node.js 18 или новее. При первом запуске `npx` предложит скачать пакет.

```sh
npx @belov.ai/yellowcode config grep -F ПередЗаписью demo.dt
```

Если у вас есть `uv`, ту же команду можно выполнить через `uvx`.

```sh
uvx yellowcode config grep -F ПередЗаписью demo.dt
```

Вы увидите путь к модулю, номер строки и текст совпадения.

```text
Catalog.Товары.ObjectModule:1:Процедура ПередЗаписью(Отказ)
```

Чтобы прочитать процедуру целиком, укажите найденный модуль и имя процедуры.

```sh
npx @belov.ai/yellowcode config module show demo.dt Catalog.Товары.ObjectModule --procedure ПередЗаписью
```

### Посмотреть, как устроена продажа

В том же файле откройте табличную часть «Позиции». Команда покажет ссылку на справочник «Товары» и три числовых поля — количество, цену и сумму.

```sh
npx @belov.ai/yellowcode config metadata tree demo.dt --path Документ.Продажа.ТабличнаяЧасть.Позиции --depth 1 --format text
```

В [разборе примера](https://yellowcode.dev/guide/configuration/#учебный-магазин) можно проследить, где рассчитывается сумма и как товар списывается со склада.

### Посчитать выручку

В той же папке разверните выгрузку в новую файловую базу. Команда создаст файл `1Cv8.1CD` рядом с `demo.dt`. Если в папке уже есть база, выберите другую папку.

```sh
npx @belov.ai/yellowcode convert demo.dt --to 1cd --output 1Cv8.1CD
```

Выполните запрос к проведённым продажам.

```sh
npx @belov.ai/yellowcode ib query 1Cv8.1CD --text "ВЫБРАТЬ КОЛИЧЕСТВО(*) КАК Продаж, СУММА(СуммаДокумента) КАК Выручка ИЗ Документ.Продажа ГДЕ Проведен" --format table
```

В учебном магазине четыре продажи на 2 325 рублей.

```text
Продаж | Выручка
4 | 2325
(1 rows)
```

[Ещё один запрос](https://yellowcode.dev/guide/infobase/#учебная-база) покажет, сколько товара осталось на складах. Чтобы посмотреть данные в окне, откройте `1Cv8.1CD` в [приложении](https://yellowcode.dev/app/).

### Перейти к своим файлам

В следующих примерах `yellowcode` уже установлен. Можно заменить его на `npx @belov.ai/yellowcode` или `uvx yellowcode`.

Подставьте имя своей конфигурации вместо `configuration.cf`. Команда выведет дерево справочников и документов.

```sh
yellowcode config metadata tree configuration.cf --kind Справочник,Документ --depth 2 --format text
```

Чтобы извлечь конфигурацию из выгрузки `backup.dt`, выберите имя для нового файла.

```sh
yellowcode convert backup.dt --to cf --output result.cf
```

Выполните запрос на копии файловой базы. Укажите каталог с `1Cv8.1CD` вместо `base-copy` и имя своего справочника вместо `Товары`. Сверяйте итоги, остатки и число строк с 1С. Возможны [расхождения без сообщения об ошибке](https://yellowcode.dev/releases/limitations/).

```sh
yellowcode ib query base-copy --text "ВЫБРАТЬ ПЕРВЫЕ 10 Код, Наименование ИЗ Справочник.Товары" --format json
```

## Установка

Для постоянной установки командной строки выберите один способ.

| Если у вас есть | Команда |
|---|---|
| npm | `npm install -g @belov.ai/yellowcode` |
| pipx | `pipx install yellowcode` |

Проверить версию можно командой `yellowcode --version`. Краткую справку покажет `yellowcode config grep -h`, полную — `yellowcode config grep --help`.

В npm и PyPI входит только консоль. Для `yellowcode open` установите [пакет с приложением](https://yellowcode.dev/start/install/). Доступны Windows x64, macOS на Apple Silicon и Linux x86_64 или ARM64 с glibc 2.36 и новее.

## Другие задачи

| Задача | Где начать |
|---|---|
| Прочитать модули, выгрузить исходники подсистемы, проверить расширение | [Конфигурация и CFE](https://yellowcode.dev/guide/configuration/) |
| Развернуть DT в 1CD, выгрузить базу, разобрать EPF или ERF | [Конвертация](https://yellowcode.dev/guide/convert/) |
| Перевести проект 1C:EDT в XML или обратно | [Проект 1C:EDT и выгрузка XML](https://yellowcode.dev/guide/convert/#проект-1cedt-и-выгрузка-xml) |
| Получить CF, DT или 1CD из резервной копии MS SQL Server | [Работа с BAK](https://yellowcode.dev/guide/bak-convert/) |
| Прочитать таблицы или выполнить запрос | [Файловая база](https://yellowcode.dev/guide/infobase/) |
| Получить отчёт или выгрузку с сервера 1С | [Подключение через remote](https://yellowcode.dev/guide/remote/) |
| Подключить тонкий клиент 1С к копии базы | [Экспериментальный сервер](https://yellowcode.dev/guide/server/) |
| Проверить свою конфигурацию и версию платформы | [Матрица совместимости](https://yellowcode.dev/compatibility/) |

## Что может изменить данные

`yellowcode server` открывает базу монопольно на запись. Для тестов используйте отдельную копию. Установка `YELLOWCODE_READONLY=1` блокирует [перечисленные в справке операции](https://yellowcode.dev/cli/). Открытие удалённой формы и формирование отчёта могут выполнить код конфигурации даже при включённом ограничении.

[Инструкция для ИИ-агента](https://yellowcode.dev/start/quick-start/#ии-агент) · [llms.txt](https://yellowcode.dev/llms.txt) · [Статистика использования и отключение](https://yellowcode.dev/telemetry/)

## Исходники и обратная связь

Публичная ветка `main` обновляется при выпуске версии. Для сборки командной строки из исходников нужны Rust из `rust-toolchain.toml` и компилятор C/C++. Сборка запускается из каталога `desktop`.

```sh
cd desktop
cargo build --release --locked -p yellowcode-cli --bin yellowcode
```

[Сообщить об ошибке](https://github.com/belov38/yellowcode/issues/new) можно на русском. Укажите версию Yellowcode, ОС, команду с обезличенными аргументами, ожидаемый и фактический результат. Не публикуйте базы, пароли, рабочий код и непроверенные журналы.

Лицензия на выбор — [MIT](https://github.com/belov38/yellowcode/blob/main/LICENSE-MIT) или [Apache-2.0](https://github.com/belov38/yellowcode/blob/main/LICENSE-APACHE). Сторонние компоненты перечислены в [NOTICE](https://github.com/belov38/yellowcode/blob/main/NOTICE).
